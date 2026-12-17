package org.labely.app.engine

import android.graphics.BitmapFactory
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import java.io.File
import java.util.Base64
import java.util.concurrent.Executors
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.mapNotNull
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.withContext
import org.json.JSONObject
import org.labely.ffi.DeviceEvents
import org.labely.ffi.EngineConfig
import org.labely.ffi.LabelyEngine
import org.labely.ffi.NativeBle

/**
 * A command that came back with `ok: false`. [code] is the stable error code and [reason],
 * when the engine gives one, the stable cause within it (`bluetooth_off`, `template_exists`).
 */
class CommandFailure(
    val code: String,
    message: String,
    val hint: String?,
    val accepted: List<String> = emptyList(),
    val reason: String? = null,
) : Exception(message)

/**
 * The Rust engine behind a single worker thread (ADR-0027). Every edit is a command, so the
 * shell holds no editing logic: it calls [call] and re-reads the document.
 *
 * Printer commands take seconds, so scans and connects run on a second thread, commands to
 * the connected printer on a third, and the engine serves edits and renders meanwhile.
 *
 * The engine pushes job and printer changes (ADR-0031): [job] follows one job and [devices]
 * carries the printer events, so nothing polls.
 */
class Engine(dataDir: String, ble: NativeBle?) : AutoCloseable {
    private val raw = LabelyEngine(EngineConfig(dataDir, emptyList(), allowPrint = true), ble)
    private val worker = Executors.newSingleThreadExecutor { Thread(it, "labely-engine") }
    private val dispatcher = worker.asCoroutineDispatcher()
    private val deviceWorker = Executors.newSingleThreadExecutor { Thread(it, "labely-device") }
    private val deviceDispatcher = deviceWorker.asCoroutineDispatcher()
    private val printerWorker = Executors.newSingleThreadExecutor { Thread(it, "labely-printer") }
    private val printerDispatcher = printerWorker.asCoroutineDispatcher()

    /** The latest state of each job this session, by job id (the `job.get` result). */
    private val jobs = MutableStateFlow<Map<String, JSONObject>>(emptyMap())
    private val deviceEvents = MutableSharedFlow<JSONObject>(extraBufferCapacity = 64, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    /**
     * Printer events: `{"address", "connected", "device"?, "status"?, "lost"?}` after
     * `device.connect`, `device.disconnect`, `device.status`, or when a link drops.
     */
    val devices: SharedFlow<JSONObject> = deviceEvents.asSharedFlow()

    init {
        // Called on the engine's event thread, in order. Must not throw.
        raw.setEvents(object : DeviceEvents {
            override fun jobChanged(jobJson: String) {
                runCatching {
                    val j = JSONObject(jobJson)
                    val id = j.getString("id")
                    jobs.update { m ->
                        LinkedHashMap(m).apply {
                            remove(id)
                            put(id, j)
                            while (size > MAX_JOBS) remove(keys.first())
                        }
                    }
                }
            }

            override fun deviceChanged(eventJson: String) {
                runCatching { deviceEvents.tryEmit(JSONObject(eventJson)) }
            }
        })
    }

    /** Every job of this session by id, oldest first; changes as the engine pushes them. */
    val allJobs: StateFlow<Map<String, JSONObject>> = jobs.asStateFlow()

    /** Every change of job [id], starting with the latest one already seen. */
    fun job(id: String): Flow<JSONObject> = jobs.mapNotNull { it[id] }.distinctUntilChanged { a, b -> a.toString() == b.toString() }

    /** Suspend until job [id] is done, failed or cancelled; returns its last state. */
    suspend fun finished(id: String): JSONObject = job(id).first { it.optString("state") in FINISHED }

    val apiVersion: Int get() = raw.apiVersion().toInt()

    /** Run [id] and return its `result`, or throw [CommandFailure]. */
    suspend fun call(id: String, params: JSONObject = JSONObject()): JSONObject =
        withContext(dispatcherFor(id)) { unwrap(raw.execute(id, params.toString())) }

    /** Run [block], such as file access, on the engine's thread, in order with the commands. */
    suspend fun <T> onWorker(block: () -> T): T = withContext(dispatcher) { block() }

    /**
     * Add the font files in [dir]; one that is not a font is skipped. They are added in one go,
     * so a document command called later is drawn with them.
     */
    suspend fun addFonts(dir: File) = onWorker {
        for (f in dir.listFiles().orEmpty()) runCatching { raw.execute("font.add", json("path" to f.path).toString()) }
    }

    private fun dispatcherFor(id: String) = when (id) {
        in SLOW_DEVICE -> deviceDispatcher
        in PRINTER_IO -> printerDispatcher
        else -> dispatcher
    }

    /** Shorthand for params given as `key to value` pairs. */
    suspend fun call(id: String, vararg params: Pair<String, Any?>): JSONObject =
        call(id, json(*params))

    /** The exact 1-bit print raster of page 0 of the active (or [docId]) document. */
    suspend fun render(dpi: Int, docId: String? = null): ImageBitmap =
        withContext(dispatcher) {
            val png = raw.renderPng(docId, dpi.toUInt(), 0u)
            BitmapFactory.decodeByteArray(png, 0, png.size).asImageBitmap()
        }

    /**
     * The print raster of the document with data record [record] (1-based) filled in, and with
     * [variables] in place of the document's values, as a print with them comes out. Without
     * [fitted], a label whose length follows its content is drawn at the length of the design,
     * as the canvas lays it out.
     */
    suspend fun preview(dpi: Int, docId: String, record: Int?, variables: Map<String, String> = emptyMap(), fitted: Boolean = true): ImageBitmap {
        val b64 = call(
            "render.preview",
            "doc_id" to docId, "dpi" to dpi, "record" to record,
            "variables" to variables.takeIf { it.isNotEmpty() }?.let { JSONObject(it) },
            "fit_length" to false.takeIf { !fitted },
        ).getString("png_base64")
        return withContext(dispatcher) {
            val png = Base64.getDecoder().decode(b64)
            BitmapFactory.decodeByteArray(png, 0, png.size).asImageBitmap()
        }
    }

    /** Several document commands as one undo step (`command.batch`, all or nothing). */
    suspend fun batch(docId: String, steps: List<Pair<String, JSONObject>>, label: String? = null): JSONObject =
        call(
            "command.batch",
            json(
                "steps" to org.json.JSONArray(steps.map { (id, params) -> JSONObject().put("id", id).put("params", params.put("doc_id", docId)) }),
                "label" to label,
                "terse" to true,
            ),
        )

    override fun close() {
        raw.setEvents(null)
        worker.shutdown()
        deviceWorker.shutdown()
        printerWorker.shutdown()
        raw.close()
    }

    private fun unwrap(envelope: String): JSONObject {
        val env = JSONObject(envelope)
        if (env.optBoolean("ok")) return env.optJSONObject("result") ?: JSONObject()
        val err = env.optJSONObject("error") ?: JSONObject()
        throw CommandFailure(
            err.optString("code", "internal"),
            err.optString("message"),
            err.optString("hint").ifEmpty { null },
            err.optJSONArray("accepted").let { a -> if (a == null) emptyList() else (0 until a.length()).map { a.optString(it) } },
            err.optString("reason").ifEmpty { null },
        )
    }

    companion object {
        val FINISHED = setOf("done", "failed", "cancelled")
        private const val MAX_JOBS = 100

        /** Commands that wait for the radio; the engine runs them without its session lock. */
        private val SLOW_DEVICE = setOf("device.scan", "device.connect")

        /** Commands that wait for the connected printer; also run without the session lock. */
        private val PRINTER_IO = setOf(
            "device.disconnect", "device.status", "device.calibrate",
            "device.settings", "device.set_settings", "paper.detect",
        )
    }
}

/** A JSON object from pairs; `null` values are left out. */
fun json(vararg pairs: Pair<String, Any?>): JSONObject =
    JSONObject().apply { for ((k, v) in pairs) if (v != null) put(k, v) }
