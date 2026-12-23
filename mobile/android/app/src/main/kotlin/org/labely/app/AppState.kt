package org.labely.app

import android.content.Context
import android.content.pm.ApplicationInfo
import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.core.content.edit
import java.io.File
import java.io.InputStream
import java.io.OutputStream
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import org.labely.app.editor.EditorState
import org.labely.app.editor.imageFrame
import org.labely.app.editor.loadImage
import org.labely.app.editor.readShared
import org.labely.app.editor.Units
import org.labely.app.ble.bluetoothProblem
import org.labely.app.net.localNetworkProblem
import org.labely.app.ui.theme.Appearance
import org.labely.app.engine.Detected
import org.labely.app.engine.JobInfo
import org.labely.app.engine.CommandFailure
import org.labely.app.engine.Device
import org.labely.app.engine.DeviceStatus
import org.labely.app.engine.Doc
import org.labely.app.engine.Engine
import org.labely.app.engine.ErrorText
import org.labely.app.engine.HistoryEntry
import org.labely.app.engine.PrinterSettings
import org.labely.app.engine.cutModes
import org.labely.app.engine.json
import org.labely.app.engine.Template
import org.labely.app.engine.objects
import org.labely.app.ui.templates.displayName

enum class Tab { Home, Templates, History, Printers, Settings }

/** A saved label as Home lists it: its file with the name and size last read from it. */
data class Recent(val path: String, val name: String, val widthMm: Double, val heightMm: Double)

/**
 * The Home list after a look at the label folder (#93): the [listed] labels whose file still
 * [exists], in their order, then the [found] files that were not listed.
 */
fun mergeLabels(listed: List<Recent>, found: List<Recent>, exists: (String) -> Boolean): List<Recent> {
    val kept = listed.filter { exists(it.path) }
    val paths = kept.mapTo(HashSet()) { it.path }
    return kept + found.filter { paths.add(it.path) }
}

/** The ending of a picked file's copy until the engine has opened it; never a label. */
const val PART_SUFFIX = ".part"

/** Copy [input] to [out]; false when it holds more than [max] bytes, with the copy cut short. */
fun copyCapped(input: InputStream, out: OutputStream, max: Int): Boolean {
    val buffer = ByteArray(64 * 1024)
    var total = 0L
    while (true) {
        val n = input.read(buffer)
        if (n < 0) return true
        total += n
        if (total > max) return false
        out.write(buffer, 0, n)
    }
}

/** A printer the user connected to before, remembered across launches. */
data class KnownPrinter(val address: String, val name: String)

/** Label sizes offered on the home screen and in the new-label sheet, in millimetres. */
val PRESET_SIZES = listOf(50.0 to 30.0, 40.0 to 30.0, 30.0 to 15.0, 50.0 to 50.0, 40.0 to 12.0, 70.0 to 40.0)

/** The model new labels are made for until a printer is connected. */
const val DEFAULT_MODEL = "niimbot.b21_pro"

/** The B21 Pro simulator, offered in debug builds so the app works without a printer. */
const val SIM_ADDRESS = "sim:niimbot.b21_pro"

/**
 * Everything the screens show, read from the engine. It outlives the activity (it lives in
 * [LabelyApplication]), so rotating the phone keeps the open document.
 */
class AppState(private val context: Context, val engine: Engine, val scope: CoroutineScope) {
    private val prefs = context.getSharedPreferences("labely", Context.MODE_PRIVATE)
    /** Where labels are saved; AppFunctions address labels by their file name here. */
    val labelsDir = File(context.filesDir, "labels")

    /** Inside the engine's data dir, the only place it reads and writes: picked spreadsheets and exports. */
    val importsDir = File(context.filesDir, "imports")
    val exportsDir = File(context.filesDir, "exports")

    /**
     * Makes [labelsDir] and removes the picked files a killed app left half-opened (#112). It is
     * the engine thread's first work, so every save finds the folder; [openPicked] and [importFile]
     * wait for it.
     */
    internal val prepared = scope.launch {
        engine.onWorker {
            labelsDir.mkdirs()
            labelsDir.listFiles { f -> f.name.endsWith(PART_SUFFIX) }?.forEach { it.delete() }
            // Copies a killed app left behind (#277).
            importsDir.deleteRecursively()
        }
    }

    val debug = context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0

    var tab by mutableStateOf(Tab.Home)

    // ---- preferences ----

    private inner class BoolPref(private val key: String, default: Boolean) {
        private var state by mutableStateOf(prefs.getBoolean(key, default))

        operator fun getValue(owner: Any?, p: kotlin.reflect.KProperty<*>): Boolean = state

        operator fun setValue(owner: Any?, p: kotlin.reflect.KProperty<*>, v: Boolean) {
            state = v
            prefs.edit { putBoolean(key, v) }
        }
    }

    /** Lengths are shown in millimetres or inches; the engine always gets millimetres. */
    private var unitsState by mutableStateOf(Units.of(prefs.getString("units", null)))
    var units: Units
        get() = unitsState
        set(u) {
            unitsState = u
            org.labely.app.ui.Lengths.units = u
            prefs.edit { putString("units", u.id) }
        }

    /** Settings → Appearance: follow the system, or always light or dark. */
    private var appearanceState by mutableStateOf(Appearance.of(prefs.getString("appearance", null)))
    var appearance: Appearance
        get() = appearanceState
        set(a) {
            appearanceState = a
            prefs.edit { putString("appearance", a.id) }
        }

    /** Canvas aids, kept across documents like the studio's view settings. */
    var showGrid by BoolPref("grid", false)
    var showRulers by BoolPref("rulers", false)
    var snap by BoolPref("snap", true)
    var rotateSnap by BoolPref("rotate_snap", true)

    /** Use the paper the printer detects for the open label without asking. */
    var autoApplyPaper by BoolPref("auto_apply_paper", false)

    private var gridState by mutableStateOf(prefs.getFloat("grid_mm", 1f).toDouble())
    var gridMm: Double
        get() = gridState
        set(v) {
            gridState = v.coerceIn(0.1, 50.0)
            prefs.edit { putFloat("grid_mm", gridState.toFloat()) }
        }

    /** The colour the label is shown in on screen (ARGB); printing is not affected. */
    private var labelColorState by mutableStateOf(prefs.getInt("label_color", -1))
    var labelColor: Int
        get() = labelColorState
        set(v) {
            labelColorState = v
            prefs.edit { putInt("label_color", v) }
        }

    /** The print offset last used with a printer, in mm (x, y). */
    fun printOffset(address: String): Pair<Double, Double> =
        prefs.getFloat("offset_x:$address", 0f).toDouble() to prefs.getFloat("offset_y:$address", 0f).toDouble()

    fun setPrintOffset(address: String, x: Double, y: Double) {
        prefs.edit {
            putFloat("offset_x:$address", x.toFloat())
            putFloat("offset_y:$address", y.toFloat())
        }
    }

    /** Elements copied in an editor (`{elements, assets}`), pasted with `element.paste` into any document. */
    var clip by mutableStateOf<JSONObject?>(null)

    /** Plain text on the system clipboard, if any. */
    fun systemClipboard(): String? =
        runCatching {
            context.getSystemService(android.content.ClipboardManager::class.java)?.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString()
        }.getOrNull()?.takeIf { it.isNotBlank() }

    fun setSystemClipboard(text: String) {
        runCatching {
            context.getSystemService(android.content.ClipboardManager::class.java)?.setPrimaryClip(android.content.ClipData.newPlainText("Labely", text))
        }
    }

    /** Set when a document should open with the print sheet showing ("Print again"). */
    var printOnOpen by mutableStateOf(false)

    /** For "Continue": labels already printed, labels in all and copies of the job that stopped. */
    var resume by mutableStateOf<Triple<Int, Int, Int>?>(null)

    /** Set when a new label should open with the data panel showing ("Labels from data"). */
    var dataOnOpen by mutableStateOf(false)

    /** Library folders besides the default one. */
    var folders by mutableStateOf<List<String>>(emptyList())
        private set

    /** Font families the engine can draw. */
    var fonts by mutableStateOf<List<String>>(emptyList())
        private set
    private val fontsDir = File(context.filesDir, "fonts")

    /** Printer model ids the engine knows; see [loadModels]. */
    var modelIds by mutableStateOf<List<String>>(emptyList())
        private set

    /** The print queue: queued, running and finished jobs of this session, oldest first. */
    var jobs by mutableStateOf<List<JobInfo>>(emptyList())
        private set
    var queuePaused by mutableStateOf(false)
        private set

    /** The print the phone stays awake for (#74), or null: [PrintService] and the screen follow it. */
    val printActivity: StateFlow<PrintActivity?> get() = activity
    private val activity = MutableStateFlow<PrintActivity?>(null)

    private fun jobsChanged() {
        activity.value = PrintActivity.of(jobs, queuePaused)
    }

    /** What the connected printer's RFID reader says about the loaded roll; null until read. */
    var detected by mutableStateOf<Detected?>(null)
        private set

    /** The last connection that failed: address, name and what went wrong. */
    var connectError by mutableStateOf<Triple<String, String, ErrorText>?>(null)
    var templates by mutableStateOf<List<Template>>(emptyList())
        private set
    val thumbs = mutableStateMapOf<String, ImageBitmap>()

    /**
     * Every label saved in [labelsDir], most recently used first (#93). The list is stored, so
     * the name and size of a label are read from its file only once; [syncLabels] keeps it in
     * step with the folder.
     */
    var recents by mutableStateOf(loadRecents())
        private set

    /** Paths of the label thumbnails in [thumbs], least recently shown first. */
    private val labelThumbs = LinkedHashSet<String>()
    private val thumbLock = Mutex()

    /** Files in [labelsDir] the engine could not open; not tried again in this session. */
    private val unreadable = HashSet<String>()
    var known by mutableStateOf(loadKnown())
        private set
    var history by mutableStateOf<List<HistoryEntry>>(emptyList())
        private set

    /**
     * The connected printer and its last status. Each connection is a new [Device] object, also a
     * reconnect to the same address, so `printer === p` after a call tells that the connection
     * the call began on still holds (#366).
     */
    var printer by mutableStateOf<Device?>(null)
        private set
    var printerStatus by mutableStateOf<DeviceStatus?>(null)
        private set

    /** What the connected printer reports of its settings; null until read. */
    var printerSettings by mutableStateOf<PrinterSettings?>(null)
        private set

    /** Address being connected, or [SCANNING] while scanning. */
    var busy by mutableStateOf<String?>(null)
        private set
    var scanResults by mutableStateOf<List<Device>?>(null)
        private set

    /** Whether assistants may print through AppFunctions (ADR-0028). Off until the user allows it. */
    private var agentPrint by mutableStateOf(prefs.getBoolean("allow_agent_print", false))
    var allowAgentPrint: Boolean
        get() = agentPrint
        set(allow) {
            agentPrint = allow
            prefs.edit { putBoolean("allow_agent_print", allow) }
        }

    /**
     * Addresses the last assistant scan found (`listPrinters`). An assistant may connect to
     * these and to the printers the app knows, to no other address (#246).
     */
    internal var agentFound: Set<String> = emptySet()

    /** Whether an assistant may name [address] as its printer. */
    fun agentMayUse(address: String): Boolean =
        address == printer?.address || known.any { it.address == address } || address in agentFound || (debug && address == SIM_ADDRESS)

    /** One-line message for the snackbar. */
    var message by mutableStateOf<String?>(null)

    /** The button on the snackbar of [message], as its label and what it does; shown once. */
    var messageAction: Pair<String, () -> Unit>? = null

    /** Show [text] on the snackbar with a button, for a problem the user fixes elsewhere. */
    fun notify(text: String, actionLabel: String, action: () -> Unit) {
        messageAction = actionLabel to action
        message = text
    }

    var editor by mutableStateOf<EditorState?>(null)
        private set

    /** The model new documents and checks use. */
    val modelId: String get() = printer?.model?.id ?: DEFAULT_MODEL

    /** Known models by id: all of the engine's once [loadModels] ran, before that the ones connected so far. */
    private var seenModels by mutableStateOf(loadModelsSeen())

    /** What is known of model [id]: its name, resolution and printhead width. */
    fun model(id: String?): org.labely.app.engine.Model? = if (id == null) null else printer?.model?.takeIf { it.id == id } ?: seenModels[id]

    private fun sawModel(m: org.labely.app.engine.Model) {
        if (seenModels[m.id] == m) return
        seenModels = seenModels + (m.id to m)
        prefs.edit {
            putString(
                "models",
                JSONArray(
                    seenModels.values.map {
                        JSONObject().put("id", it.id).put("name", it.name).put("density_min", it.densityMin).put("density_max", it.densityMax)
                            .put("density_default", it.densityDefault).put("dpi", it.dpi).put("head_dots", it.headDots).put("max_width_mm", it.maxWidthMm)
                            .put("gray", it.gray).put("red", it.red).put("cut", JSONArray(it.cut))
                    },
                ).toString(),
            )
        }
    }

    private fun loadModelsSeen(): Map<String, org.labely.app.engine.Model> =
        runCatching {
            JSONArray(prefs.getString("models", "[]")).objects().associate {
                it.getString("id") to org.labely.app.engine.Model(
                    it.getString("id"), it.optString("name"), it.optInt("density_min", 1), it.optInt("density_max", 5), it.optInt("density_default", 3),
                    it.optInt("dpi", 203), it.optInt("head_dots"), it.optDouble("max_width_mm", 0.0), it.optBoolean("gray"), it.optBoolean("red"), it.cutModes(),
                )
            }
        }.getOrDefault(emptyMap())

    fun start() {
        org.labely.app.ui.Lengths.units = units
        scope.launch { engine.devices.collect(::onDeviceEvent) }
        scope.launch {
            engine.allJobs.collect { m ->
                jobs = m.values.map(JobInfo::from)
                jobsChanged()
            }
        }
        // A job that begins starts the service that keeps it running in the background; so does
        // the next job in the queue when the service may run only for its printer.
        scope.launch {
            activity.map { a -> a?.address?.takeIf { PrintService.allowed(context, it) } }
                .distinctUntilChanged { old, new -> (old == null) == (new == null) }
                .collect { if (it != null) PrintService.start(context, it) }
        }
        scope.launch { loadFonts() }
        scope.launch {
            val gone = missing(recents)
            relist(mergeLabels(recents, emptyList()) { it !in gone })
        }
        scope.launch {
            loadTemplates()
            refreshHistory()
            syncLabels()
        }
    }

    /** A printer event pushed by the engine (ADR-0031): a dropped link or a new status. */
    private fun onDeviceEvent(e: JSONObject) {
        val p = printer ?: return
        if (e.optString("address") != p.address) return
        if (!e.optBoolean("connected")) {
            if (dropPrinter()) scope.launch { loadTemplates() }
            if (e.optBoolean("lost")) message = context.getString(R.string.printer_lost)
        } else if (e.has("status")) {
            printerStatus = DeviceStatus.from(e)
        }
    }

    // ---- templates ----

    /** Counts [loadTemplates] calls, so the list of an older one never replaces a newer one's. */
    private var templatesLoad = 0

    suspend fun loadTemplates() {
        val load = ++templatesLoad
        report {
            // With the loaded roll, the templates that fit it come first (`fits`).
            val r = engine.call("template.list", "paper" to detected?.paper?.id)
            if (load != templatesLoad) return@report
            templates = Template.list(r)
            folders = r.optJSONArray("folders").let { a -> if (a == null) emptyList() else (0 until a.length()).map { a.optString(it) } }
            for (t in templates) if (t.ref !in thumbs) thumbnail(t.ref) { engine.call("template.new", "ref" to t.ref) }
        }
    }

    /** Open a document with [open], render it small, close it. Failures leave no thumbnail. */
    private suspend fun thumbnail(key: String, open: suspend () -> JSONObject) {
        runCatching {
            withDoc(open) { docId -> thumbs[key] = engine.render(THUMB_DPI, docId) }
        }
    }

    /**
     * Run [block] on the document [open] gives and close it afterwards, whatever happens. Opening
     * and closing also finish when the caller is cancelled: the engine keeps a document until it
     * is closed, and a cancelled call drops its `doc_id`.
     */
    internal suspend fun <T> withDoc(open: suspend () -> JSONObject, block: suspend (String) -> T): T {
        val docId = withContext(NonCancellable) { open() }.getString("doc_id")
        try {
            return block(docId)
        } finally {
            withContext(NonCancellable) { runCatching { engine.call("doc.close", "doc_id" to docId) } }
        }
    }

    /**
     * Load the thumbnail of [r] for a Home row that came on screen. One at a time, and a row
     * that scrolled away before its turn gives it up, so a long list renders only what is shown.
     */
    suspend fun loadThumb(r: Recent) {
        if (r.path in thumbs) return keepThumb(r.path, null)
        thumbLock.withLock {
            if (r.path in thumbs) return
            withContext(NonCancellable) {
                thumbnail(r.path) { engine.call("doc.open", "path" to r.path) }
                keepThumb(r.path, null)
            }
        }
    }

    /** Count [path] as the label thumbnail shown last, with [image] if given, and drop the oldest over [MAX_LABEL_THUMBS]. */
    private fun keepThumb(path: String, image: ImageBitmap?) {
        if (image != null) thumbs[path] = image
        if (path !in thumbs) return
        labelThumbs.remove(path)
        labelThumbs.add(path)
        while (labelThumbs.size > MAX_LABEL_THUMBS) {
            val oldest = labelThumbs.first()
            labelThumbs.remove(oldest)
            thumbs.remove(oldest)
        }
    }

    private fun dropThumb(path: String) {
        labelThumbs.remove(path)
        thumbs.remove(path)
    }

    fun deleteTemplate(t: Template) = scope.launch {
        report {
            engine.call("template.delete", "ref" to t.ref)
            thumbs.remove(t.ref)
            loadTemplates()
        }
    }

    /** Copy [t] (a starter or a library template) into the library as [name] in [folder]. */
    fun duplicateTemplate(t: Template, name: String? = null, folder: String? = null) = scope.launch {
        report {
            engine.call("template.duplicate", "ref" to t.ref, "name" to name, "folder" to folder)
            loadTemplates()
        }
    }

    /** Rename a library template and/or move it to another folder (`""` is the default folder). */
    fun moveTemplate(t: Template, name: String? = null, folder: String? = null) = scope.launch {
        report {
            engine.call("template.move", "ref" to t.ref, "name" to name, "folder" to folder)
            thumbs.remove(t.ref)
            loadTemplates()
        }
    }

    /** `template.folder`: [op] is `create`, `rename` (to [to]) or `delete`. */
    fun templateFolder(op: String, folder: String, to: String? = null, withTemplates: Boolean? = null) = scope.launch {
        report {
            engine.call("template.folder", "op" to op, "folder" to folder, "to" to to, "with_templates" to withTemplates)
            loadTemplates()
        }
    }

    /** Whether the library already has a template [name] in [folder]. */
    fun templateExists(name: String, folder: String): Boolean = templates.any { !it.starter && it.name == name && it.folder == folder }

    // ---- icons ----

    /** The built-in icons (`icon.list`) as name to category; read once. */
    var icons by mutableStateOf<List<Pair<String, String>>>(emptyList())
        private set

    suspend fun loadIcons() {
        if (icons.isNotEmpty()) return
        report { icons = engine.call("icon.list").optJSONArray("icons").objects().map { it.optString("name") to it.optString("category") } }
    }

    /** A small raster of icon [name], drawn by the engine on a scratch label; kept in [thumbs]. */
    suspend fun iconThumb(name: String): ImageBitmap? {
        val key = "icon:$name"
        thumbs[key]?.let { return it }
        return runCatching {
            withDoc({ engine.call("doc.new", "width_mm" to 10.0, "height_mm" to 10.0) }) { docId ->
                engine.call("element.add_icon", "doc_id" to docId, "x_mm" to 0.5, "y_mm" to 0.5, "width_mm" to 9.0, "height_mm" to 9.0, "icon" to name)
                engine.render(THUMB_DPI, docId).also { thumbs[key] = it }
            }
        }.getOrNull()
    }

    // ---- fonts ----

    /** Load the user's font files again (the engine keeps them for one session) and list the families. */
    suspend fun loadFonts() {
        report {
            engine.addFonts(fontsDir)
            fonts = engine.call("font.list").optJSONArray("fonts").let { a -> if (a == null) emptyList() else (0 until a.length()).map { a.optString(it) } }
        }
    }

    /** Add a picked font file; returns the families it brought, empty when it is not a font. */
    suspend fun addFont(name: String, bytes: ByteArray): List<String> {
        val file = File(fontsDir, org.labely.app.editor.exportBaseName(name))
        withContext(Dispatchers.IO) {
            fontsDir.mkdirs()
            file.writeBytes(bytes)
        }
        try {
            val r = engine.call("font.add", "path" to file.path)
            fonts = r.optJSONArray("fonts").let { a -> if (a == null) fonts else (0 until a.length()).map { a.optString(it) } }
            return r.optJSONArray("added").let { a -> if (a == null) emptyList() else (0 until a.length()).map { a.optString(it) } }
        } catch (e: CommandFailure) {
            withContext(Dispatchers.IO) { file.delete() }
            throw e
        }
    }

    // ---- printer models ----

    /** Load every printer model the engine knows (`device.models`), with name, dpi and head width. */
    suspend fun loadModels() {
        if (modelIds.isNotEmpty()) return
        val all = runCatching { engine.call("device.models").getJSONArray("models").objects() }.getOrDefault(emptyList()).map {
            org.labely.app.engine.Model(
                it.getString("id"), it.optString("name"), it.optInt("density_min", 1), it.optInt("density_max", 5), it.optInt("density_default", 3),
                it.optInt("dpi", 203), it.optInt("head_dots"), it.optDouble("max_width_mm", 0.0), it.optBoolean("gray"), it.optBoolean("red"), it.cutModes(),
            )
        }
        seenModels = seenModels + all.associateBy { it.id }
        modelIds = all.map { it.id }.sorted()
    }

    // ---- documents ----

    fun newLabel(widthMm: Double, heightMm: Double, media: String = "gap", cornerRadiusMm: Double = 0.0) =
        openWith { createDoc(widthMm, heightMm, media, cornerRadiusMm) }

    private suspend fun createDoc(widthMm: Double, heightMm: Double, media: String = "gap", cornerRadiusMm: Double = 0.0) = engine.call(
        "doc.new",
        "width_mm" to widthMm,
        "height_mm" to heightMm,
        "media" to media,
        "corner_radius_mm" to cornerRadiusMm.takeIf { it > 0 },
        "printer_model" to modelId,
        "name" to context.getString(R.string.new_label_name),
    )

    /** "Labels from data": a new label that opens on the data panel, ready for a file. */
    fun newLabelFromData() = newLabel(PRESET_SIZES[0].first, PRESET_SIZES[0].second).also { dataOnOpen = true }

    fun fromTemplate(t: Template) = openWith { engine.call("template.new", "ref" to t.ref, "name" to t.displayName(context)) }

    fun openRecent(r: Recent) = openWith { engine.call("doc.open", "path" to r.path) }

    /** Open [r] for printing (ADR-0058): fill in, count and print, with editing locked. */
    fun openForPrinting(r: Recent) = openWith(operator = true) { engine.call("doc.open", "path" to r.path) }

    fun openHistory(h: HistoryEntry, print: Boolean = false) = openWith {
        engine.call("job.history_open", "id" to h.id).also {
            printOnOpen = print
            // A job that stopped part-way continues after the labels that came out whole.
            resume = if (print && h.state != "done" && h.copies > 0) Triple(h.pages / h.copies, h.labels, h.copies) else null
        }
    }

    /** Run [edit] on the saved document of [r] and save it to [target]. */
    private suspend fun editFile(r: Recent, target: String, edit: suspend (String) -> Unit): ImageBitmap =
        withDoc({ engine.call("doc.open", "path" to r.path) }) { docId ->
            edit(docId)
            engine.call("doc.save", "doc_id" to docId, "path" to target)
            engine.render(THUMB_DPI, docId)
        }

    /** A copy of a recent label under [name], as a new file. */
    fun duplicateRecent(r: Recent, name: String) = scope.launch {
        report {
            val path = newDocPath()
            val thumb = editFile(r, path) { engine.call("doc.set_label", "doc_id" to it, "name" to name) }
            remember(Recent(path, name, r.widthMm, r.heightMm), thumb)
        }
    }

    fun renameRecent(r: Recent, name: String) = scope.launch {
        report {
            editFile(r, r.path) { engine.call("doc.set_label", "doc_id" to it, "name" to name) }
            recents = recents.map { if (it.path == r.path) it.copy(name = name) else it }
            saveRecents()
        }
    }

    /** Delete a recent label's file. */
    fun deleteRecent(r: Recent) = scope.launch {
        report {
            withContext(Dispatchers.IO) { File(r.path).delete() }
            dropThumb(r.path)
            recents = recents.filter { it.path != r.path }
            saveRecents()
        }
    }

    /** A new label of the paper the printer detected, or of [widthMm] × [heightMm] with data attached later. */
    fun newLabelFromPaper(paperId: String) = openWith {
        val r = engine.call("doc.new", "width_mm" to 50.0, "height_mm" to 30.0, "printer_model" to modelId, "name" to context.getString(R.string.new_label_name))
        engine.call("paper.apply", "doc_id" to r.getString("doc_id"), "id" to paperId)
        r
    }

    /**
     * Open a `labely://open#v1.…` share link (ADR-0057) as a new label. The engine checks the
     * link like a file. Like a picked file, the label is saved at once as a new file of its
     * own in app storage, never over an existing one, so it stays in the Home list. An open
     * editor is closed (and saved) once the link opened; a bad link leaves it as it is.
     */
    fun openLink(url: String) = scope.launch {
        report {
            val docId = engine.call("doc.open_link", "url" to url.trim()).getString("doc_id")
            val ed = EditorState(this@AppState, docId)
            ed.refresh()
            ed.save()
            if (editor != null) closeEditor()
            editor = ed
            message = context.getString(R.string.share_opened)
        }
    }

    /**
     * Open a `.labely` file the user picked or another app handed over (#225), as a copy in app
     * storage. It goes through the engine's document parser like any file.
     */
    fun openUri(uri: Uri) = openPicked { part ->
        part.outputStream().use { readShared(context, uri, it) }
        if (part.length() == 0L) error(context.getString(R.string.file_empty))
    }

    /**
     * A picture another app shared (#225): a new label of the new-label sheet's default size
     * (the first of [PRESET_SIZES]) with the picture fitted in, as when one is inserted in the
     * editor. Like a link, the label is saved at once as a new file. A picture that cannot be
     * read, or that the engine refuses, leaves no label and the open editor as it is.
     */
    fun openImage(uri: Uri) = scope.launch {
        report {
            val image = withImport({ readShared(context, uri, it) }) { file ->
                if (file.length() == 0L) error(context.getString(R.string.file_empty))
                loadImage(context, file)
            }
            val (w, h) = PRESET_SIZES[0]
            val docId = createDoc(w, h).getString("doc_id")
            val ed = try {
                val f = imageFrame(w, h, image.width, image.height)
                withImport({ it.write(image.bytes) }) { file ->
                    engine.call(
                        "element.add_image",
                        "doc_id" to docId,
                        "x_mm" to f.xMm,
                        "y_mm" to f.yMm,
                        "width_mm" to f.widthMm,
                        "height_mm" to f.heightMm,
                        "path" to file.path,
                        "mime" to image.mime,
                    )
                }
                EditorState(this@AppState, docId).also {
                    it.refresh()
                    it.save()
                }
            } catch (e: Throwable) {
                withContext(NonCancellable) { runCatching { engine.call("doc.close", "doc_id" to docId) } }
                throw e
            }
            if (editor != null) closeEditor()
            editor = ed
        }
    }

    /** Open what another app handed over: a share link, a `.labely` file or a picture. */
    fun receive(incoming: Incoming) = when (incoming) {
        is Incoming.Link -> openLink(incoming.url)
        is Incoming.Document -> openUri(incoming.uri)
        is Incoming.Image -> openImage(incoming.uri)
    }

    /**
     * Open the picked file that [copy] writes (#112). It is written under a `.part` name, which
     * the Home list does not show, and the engine opens that. Only a file that opened is saved
     * as a label in [labelsDir] and listed in [recents]; the `.part` file is removed either way,
     * as the engine holds the document in memory once it is open.
     */
    internal fun openPicked(copy: (File) -> Unit) = openWith {
        prepared.join()
        val part = File(labelsDir, "${UUID.randomUUID()}$PART_SUFFIX")
        try {
            withContext(Dispatchers.IO) { copy(part) }
            val opened = engine.call("doc.open", "path" to part.path)
            val docId = opened.getString("doc_id")
            val path = newDocPath()
            try {
                engine.call("doc.save", "doc_id" to docId, "path" to path)
                val d = Doc.from(engine.call("doc.get", "doc_id" to docId))
                remember(Recent(path, d.name, d.label.widthMm, d.label.heightMm), null)
            } catch (e: Throwable) {
                withContext(NonCancellable) {
                    runCatching { engine.call("doc.close", "doc_id" to docId) }
                    withContext(Dispatchers.IO) { File(path).delete() }
                }
                throw e
            }
            opened
        } finally {
            withContext(NonCancellable + Dispatchers.IO) { part.delete() }
        }
    }

    /**
     * A new file in [importsDir] with what [write] puts in, so that the engine reads a picked
     * file by its path and it is not held in memory, nor encoded, for the call (#277). The
     * caller deletes it; a [write] that fails leaves none.
     */
    internal suspend fun importFile(write: (OutputStream) -> Unit): File = withContext(Dispatchers.IO) {
        prepared.join()
        importsDir.mkdirs()
        val file = File(importsDir, UUID.randomUUID().toString())
        try {
            file.outputStream().use(write)
            file
        } catch (e: Throwable) {
            file.delete()
            throw e
        }
    }

    /** Run [block] on an [importFile] that [write] fills, and delete it afterwards. */
    internal suspend fun <T> withImport(write: (OutputStream) -> Unit, block: suspend (File) -> T): T {
        val file = importFile(write)
        try {
            return block(file)
        } finally {
            withContext(NonCancellable + Dispatchers.IO) { file.delete() }
        }
    }

    private fun openWith(operator: Boolean = false, open: suspend () -> JSONObject) = scope.launch {
        report {
            val docId = open().getString("doc_id")
            val ed = EditorState(this@AppState, docId)
            ed.operator = operator
            ed.refresh()
            // A file another app handed over can arrive while a label is open (#225).
            if (editor != null) closeEditor()
            editor = ed
        }
    }

    /** Close the editor's document. Edits were saved as they happened; an untouched one is dropped. */
    fun closeEditor() {
        val ed = editor ?: return
        editor = null
        scope.launch {
            report {
                if (!ed.saved) ed.save()
                engine.call("doc.close", "doc_id" to ed.docId)
            }
        }
    }

    /** Where a document without a path is saved. */
    fun newDocPath(): String = File(labelsDir, "${stamp()}.labely").path

    /** Put [r] first in the Home list: it was just saved. */
    fun remember(r: Recent, preview: ImageBitmap?) {
        if (preview != null) keepThumb(r.path, preview)
        // Every edit saves: write the list only when it changed.
        if (recents.firstOrNull() == r) return
        recents = listOf(r) + recents.filter { it.path != r.path }
        saveRecents()
    }

    /**
     * Make [recents] list every label in [labelsDir] (#93): entries whose file is gone are
     * dropped, and files it does not list yet are read once for their name and size and added
     * after the listed ones, newest first.
     */
    suspend fun syncLabels() {
        val files = withContext(Dispatchers.IO) {
            labelsDir.listFiles { f -> f.isFile && f.extension == "labely" }.orEmpty().sortedByDescending { it.lastModified() }.map { it.path }
        }
        val listed = recents.mapTo(HashSet()) { it.path }
        val found = files.filter { it !in listed && it !in unreadable }.mapNotNull { path ->
            labelInfo(path).also { if (it == null) unreadable += path }
        }
        // Ask the disk again, as labels were saved and deleted meanwhile. One saved during this
        // look is not in `gone`, so it stays.
        val gone = missing(recents + found)
        relist(mergeLabels(recents, found.filter { it.path !in gone }) { it !in gone })
    }

    /** The paths of [labels] that have no file any more. */
    private suspend fun missing(labels: List<Recent>): Set<String> =
        withContext(Dispatchers.IO) { labels.map { it.path }.filterNotTo(HashSet()) { File(it).exists() } }

    /** Make [list] the Home list, and store it when it changed. */
    private fun relist(list: List<Recent>) {
        if (list == recents) return
        val kept = list.mapTo(HashSet()) { it.path }
        for (r in recents) if (r.path !in kept) dropThumb(r.path)
        recents = list
        saveRecents()
    }

    /** The name and size stored in the label file at [path], or null when it does not open. */
    private suspend fun labelInfo(path: String): Recent? =
        runCatching {
            withDoc({ engine.call("doc.open", "path" to path) }) { docId ->
                val d = Doc.from(engine.call("doc.get", "doc_id" to docId))
                Recent(path, d.name, d.label.widthMm, d.label.heightMm)
            }
        }.getOrNull()

    private fun saveRecents() {
        prefs.edit {
            putString(
                "recents",
                JSONArray(recents.map { JSONObject().put("path", it.path).put("name", it.name).put("w", it.widthMm).put("h", it.heightMm) }).toString(),
            )
        }
    }

    /** The stored list, there from the first frame; [start] then drops entries without a file. */
    private fun loadRecents(): List<Recent> =
        runCatching {
            JSONArray(prefs.getString("recents", "[]")).objects()
                .map { Recent(it.getString("path"), it.optString("name"), it.optDouble("w"), it.optDouble("h")) }
        }.getOrDefault(emptyList())

    // ---- history ----

    suspend fun refreshHistory() {
        report { history = HistoryEntry.list(engine.call("job.history", "limit" to 200)) }
    }

    fun deleteHistory(h: HistoryEntry) = scope.launch {
        report { engine.call("job.history_delete", "ids" to JSONArray(listOf(h.id))) }
        refreshHistory()
    }

    fun clearHistory() = scope.launch {
        report { engine.call("job.history_clear") }
        refreshHistory()
    }

    // ---- print queue ----

    /** Read the queue (`job.list`): whether it is paused, and its jobs. */
    suspend fun refreshJobs() {
        report {
            val r = engine.call("job.list")
            queuePaused = r.optBoolean("paused")
            jobs = r.optJSONArray("jobs").objects().map(JobInfo::from)
            jobsChanged()
        }
    }

    /**
     * The app is on screen again (#74). Without the service the system may have held the
     * process while a job ran, so read the queue, the history and, when nothing prints, the
     * printer again instead of trusting what was shown before.
     */
    fun foregrounded() = scope.launch {
        refreshJobs()
        refreshHistory()
        if (activity.value == null) refreshStatus()
        // The label folder may have changed too (#93).
        syncLabels()
    }

    fun cancelJob(id: String) = scope.launch { report { engine.call("job.cancel", "id" to id) } }

    /** A paused queue finishes the running job and starts no new one. */
    fun pauseQueue(pause: Boolean) = scope.launch {
        report {
            queuePaused = engine.call(if (pause) "job.pause" else "job.resume").optBoolean("paused")
            jobsChanged()
        }
    }

    /** Drop the finished jobs from the queue view. */
    fun clearJobs() = scope.launch {
        report { engine.call("job.clear") }
        refreshJobs()
    }

    // ---- printers ----

    /** Scan for printers. Bluetooth permissions must already be granted. */
    fun scan() = scope.launch {
        busy = SCANNING
        try {
            report(BLE) {
                val found = engine.call("device.scan", "timeout_ms" to SCAN_MS).optJSONArray("devices").objects().map(Device::from)
                scanResults = found.filter { it.address.startsWith("ble:") }
            }
        } finally {
            busy = null
        }
    }

    fun connect(address: String, name: String) = scope.launch {
        busy = address
        connectError = null
        try {
            connectNow(address, name)
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: Exception) {
            // Shown with tips and "Try again" on the printers screen.
            connectError = Triple(address, name, errorText(e, address))
        } finally {
            busy = null
        }
    }

    /**
     * Connect to [address] unless it is already the connected printer, and make it the app's
     * printer. Throws [CommandFailure]; used by the UI and by AppFunctions, which pass
     * [remember] false: the saved printers are the user's list (#246).
     */
    suspend fun connectNow(address: String, name: String = "", remember: Boolean = true): Device {
        printer?.let {
            if (it.address == address) {
                // An assistant may have connected it without saving it.
                if (remember && known.none { k -> k.address == address }) rememberPrinter(address, name.ifEmpty { it.name })
                return it
            }
            disconnectQuietly(it.address)
        }
        val dev = Device.from(engine.call("device.connect", "address" to address))
        // Another connect may have finished meanwhile: what was read from its printer goes.
        val hadRoll = dropPrinter()
        printer = dev
        dev.model?.let(::sawModel)
        if (remember) rememberPrinter(address, name.ifEmpty { dev.name })
        refreshStatus()
        if (hadRoll) loadTemplates()
        return dev
    }

    /** Put the printer first in the saved list. */
    private fun rememberPrinter(address: String, name: String) {
        known = (listOf(KnownPrinter(address, name)) + known.filter { it.address != address }).take(MAX_KNOWN)
        saveKnown()
    }

    fun disconnect() = scope.launch {
        val p = printer ?: return@launch
        report { disconnectQuietly(p.address) }
    }

    private suspend fun disconnectQuietly(address: String) {
        val p = printer
        runCatching { engine.call("device.disconnect", "address" to address) }
        // Another printer connected meanwhile stays.
        if (printer === p && dropPrinter()) loadTemplates()
    }

    /**
     * The connection ended: drop the printer, its settings and the roll read from it, so the
     * templates and the new-label flow stop offering that roll (#182). True when the templates
     * were listed for the roll and need re-reading.
     */
    private fun dropPrinter(): Boolean {
        val hadRoll = detected?.paper != null
        printer = null
        printerStatus = null
        printerSettings = null
        detected = null
        return hadRoll
    }

    suspend fun refreshStatus() {
        val p = printer ?: return
        try {
            val status = DeviceStatus.from(engine.call("device.status", "address" to p.address))
            if (printer === p) printerStatus = status
        } catch (e: CommandFailure) {
            if (printer === p && (e.code == "device_unavailable" || e.code == "not_found") && dropPrinter()) loadTemplates()
        }
    }

    /**
     * Ask the printer which roll is loaded (`paper.detect`) and compare it with [docId]'s label.
     * A printer without an RFID reader answers `rfid: false`.
     */
    suspend fun detectPaper(docId: String? = null): Detected? {
        val p = printer ?: return null
        return try {
            val read = Detected.from(engine.call("paper.detect", "address" to p.address, "doc_id" to docId))
            // The connection ended meanwhile: its roll is no longer the loaded one.
            if (printer !== p) return null
            read.also {
                val rollChanged = it.paper?.id != detected?.paper?.id
                detected = it
                if (rollChanged) loadTemplates()
            }
        } catch (e: CommandFailure) {
            if (printer === p) {
                val hadRoll = detected?.paper != null
                detected = null
                if (hadRoll) loadTemplates()
            }
            null
        }
    }

    /** Read the connected printer's settings (`device.settings`). */
    suspend fun loadSettings() {
        printerSettings = null
        val p = printer ?: return
        report {
            val s = PrinterSettings.from(engine.call("device.settings", "address" to p.address))
            if (printer === p) printerSettings = s
        }
    }

    /** Change settings, e.g. `"auto_off_level" to 2`; the printer's answer becomes [printerSettings]. */
    fun setSettings(vararg change: Pair<String, Any?>) = scope.launch { report { setSettingsNow(*change) } }

    suspend fun setSettingsNow(vararg change: Pair<String, Any?>) {
        val p = printer ?: return
        val s = PrinterSettings.from(engine.call("device.set_settings", json("address" to p.address, *change)))
        if (printer === p) printerSettings = s
    }

    fun calibrate() = scope.launch {
        val p = printer ?: return@launch
        busy = p.address
        try {
            report {
                engine.call("device.calibrate", "address" to p.address)
                message = context.getString(R.string.calibrated)
            }
        } finally {
            busy = null
        }
    }

    fun forget(k: KnownPrinter) {
        known = known.filter { it.address != k.address }
        saveKnown()
    }

    private fun saveKnown() {
        prefs.edit {
            putString("known", JSONArray(known.map { JSONObject().put("address", it.address).put("name", it.name) }).toString())
        }
    }

    private fun loadKnown(): List<KnownPrinter> =
        runCatching {
            JSONArray(prefs.getString("known", "[]")).objects().map { KnownPrinter(it.getString("address"), it.optString("name")) }
        }.getOrDefault(emptyList())

    // ---- errors ----

    /**
     * Run [block]; a failure becomes the snackbar message instead of a crash. [address] is the
     * printer the block talks to, for [errorText].
     */
    suspend fun report(address: String? = printer?.address, block: suspend () -> Unit) {
        try {
            block()
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: Exception) {
            message = errorText(e, address).text(context)
        }
    }

    /**
     * What failure [e] shows, by its stable error code (#101). When the call used Bluetooth
     * ([address] is a `ble:` one), a missing permission or a switched-off radio is named; for
     * a network printer, the missing local-network permission of Android 17 (#185).
     */
    fun errorText(e: Throwable, address: String? = printer?.address): ErrorText =
        ErrorText.of(
            e,
            bluetooth = if (address?.startsWith(BLE) == true) bluetoothProblem(context) else null,
            network = address?.let { localNetworkProblem(context, it) },
        )

    companion object {
        const val SCANNING = "scan"
        /** The prefix of a Bluetooth printer address. */
        private const val BLE = "ble:"
        const val THUMB_DPI = 203
        private const val SCAN_MS = 5000
        /** Label thumbnails kept in memory; the Home rows load theirs as they come on screen. */
        private const val MAX_LABEL_THUMBS = 64
        private const val MAX_KNOWN = 8

        /** The time, and a random suffix as two labels can be made in the same millisecond (#259). */
        private fun stamp(): String =
            LocalDateTime.now().format(DateTimeFormatter.ofPattern("yyyyMMdd-HHmmss-SSS")) + "-" + UUID.randomUUID().toString().take(8)
    }
}
