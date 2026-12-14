package org.labely.app.engine

import org.json.JSONArray
import org.json.JSONObject

/** Typed views of the engine's JSON results. Only what the shell displays is read. */

data class Template(
    val ref: String,
    val name: String,
    val folder: String,
    val starter: Boolean,
    val widthMm: Double,
    val heightMm: Double,
    /** Starter category (`kitchen`, `office`, `cables`, `shipping`, `events`); null for the library. */
    val category: String? = null,
    /** Fits the loaded roll; null when no roll was recognised. */
    val fits: Boolean? = null,
) {
    companion object {
        fun list(result: JSONObject): List<Template> =
            result.optJSONArray("templates").objects().map {
                Template(
                    ref = it.getString("ref"),
                    name = it.optString("name"),
                    folder = it.optString("folder"),
                    starter = it.optBoolean("starter"),
                    widthMm = it.optDouble("width_mm"),
                    heightMm = it.optDouble("height_mm"),
                    category = it.optString("category").takeIf { c -> c.isNotEmpty() },
                    fits = if (it.has("fits")) it.optBoolean("fits") else null,
                )
            }
    }
}

data class Label(
    val widthMm: Double,
    val heightMm: Double,
    val media: String,
    val printerModel: String?,
    val density: Int?,
    val cornerRadiusMm: Double = 0.0,
    /** The length follows the content on continuous paper (`fit_length`); null when it is fixed. */
    val fit: FitLength? = null,
    /** The cable-label tail (`tail`): blank media at one edge that wraps the cable; null without one. */
    val tail: Tail? = null,
) {
    /** Whether each label is printed as long as its content: the fit is set and the paper is continuous. */
    val fitsLength: Boolean get() = fit != null && media == "continuous"

    /** The tail area in mm as (x0, y0, x1, y1), or null without a tail. */
    val tailRect: List<Double>?
        get() = tail?.let { t ->
            val n = t.lengthMm
            when (t.side) {
                "top" -> listOf(0.0, 0.0, widthMm, n)
                "left" -> listOf(0.0, 0.0, n, heightMm)
                "right" -> listOf(widthMm - n, 0.0, widthMm, heightMm)
                else -> listOf(0.0, heightMm - n, widthMm, heightMm)
            }
        }

    /** Length of a tail switched on in the settings: a third of the height (a new tail is at the bottom), in whole mm when that leaves room. */
    val defaultTailMm: Double
        get() {
            val third = heightMm / 3.0
            val whole = Math.round(third).toDouble()
            return if (whole > 0 && whole < heightMm) whole else third
        }
}

/** The tail of a cable label: [lengthMm] deep at [side] (`top`, `bottom`, `left`, `right`), part of the label size. */
data class Tail(val side: String, val lengthMm: Double) {
    companion object {
        val SIDES = listOf("top", "bottom", "left", "right")

        fun from(o: JSONObject?): Tail? =
            o?.let { Tail(it.optString("side", "bottom"), it.optDouble("length_mm")) }
    }
}

/** How a continuous label follows its content: between [minMm] and [maxMm], [marginMm] after the last printed dot. */
data class FitLength(val minMm: Double, val maxMm: Double, val marginMm: Double) {
    companion object {
        fun from(o: JSONObject?): FitLength? =
            o?.let { FitLength(it.optDouble("min_mm"), it.optDouble("max_mm"), it.optDouble("margin_mm", 0.0)) }
    }
}

/**
 * A serial counter of the document: `prefix + format(start + step × n) + suffix`, where n is
 * the label's job position or, with [restart] `record`, the copy of its record (ADR-0059).
 * [kind] is the engine's `decimal`, `hex_upper`, `hex_lower`, `alpha_upper` or `alpha_lower`.
 */
data class Serial(
    val name: String,
    val start: Long,
    val step: Long,
    val digits: Int,
    val prefix: String,
    val suffix: String,
    val kind: String = DECIMAL,
    val restart: String = JOB,
) {
    val isAlpha: Boolean get() = kind == ALPHA_UPPER || kind == ALPHA_LOWER

    /** The value at counter position [n] (0-based), as the engine computes it. */
    fun value(n: Long): String {
        // Saturating, as the engine: no overflow at the ends of Long.
        val bound = { neg: Boolean -> if (neg) Long.MIN_VALUE else Long.MAX_VALUE }
        val mul = try { Math.multiplyExact(step, n) } catch (_: ArithmeticException) { bound(step < 0) }
        val v = try { Math.addExact(start, mul) } catch (_: ArithmeticException) { bound(mul < 0) }
        return prefix + format(v) + suffix
    }

    /** [v] written in [kind], as the engine's `SerialKind::format`. */
    fun format(v: Long): String {
        val sign = if (v < 0) "-" else ""
        // The magnitude as an unsigned number: Long.MIN_VALUE has no positive Long.
        val abs = if (v < 0) v.toULong().inv() + 1u else v.toULong()
        return when (kind) {
            HEX_UPPER -> sign + abs.toString(16).uppercase().padStart(digits, '0')
            HEX_LOWER -> sign + abs.toString(16).padStart(digits, '0')
            ALPHA_UPPER, ALPHA_LOWER -> {
                if (v < 1) return ""
                val base = if (kind == ALPHA_UPPER) 'A' else 'a'
                val out = StringBuilder()
                var x = abs
                while (x > 0u) {
                    x -= 1u
                    out.append(base + (x % 26u).toInt())
                    x /= 26u
                }
                out.reverse().toString()
            }
            else -> sign + abs.toString().padStart(digits, '0')
        }
    }

    companion object {
        const val DECIMAL = "decimal"
        const val HEX_UPPER = "hex_upper"
        const val HEX_LOWER = "hex_lower"
        const val ALPHA_UPPER = "alpha_upper"
        const val ALPHA_LOWER = "alpha_lower"
        val KINDS = listOf(DECIMAL, HEX_UPPER, HEX_LOWER, ALPHA_UPPER, ALPHA_LOWER)
        const val JOB = "job"
        const val RECORD = "record"

        fun map(o: JSONObject?): List<Serial> =
            if (o == null) emptyList() else o.keys().asSequence().toList().sorted().mapNotNull { name ->
                o.optJSONObject(name)?.let {
                    Serial(
                        name, it.optLong("start", 1), it.optLong("step", 1), it.optInt("digits"), it.optString("prefix"), it.optString("suffix"),
                        it.optString("kind", DECIMAL), it.optString("restart", JOB),
                    )
                }
            }
    }
}

/** One element of the document, with the raw JSON for kind-specific properties. */
data class Element(
    val id: Long,
    val type: String,
    val name: String?,
    val xMm: Double,
    val yMm: Double,
    val widthMm: Double,
    val heightMm: Double,
    val locked: Boolean,
    val hidden: Boolean,
    val raw: JSONObject,
) {
    val text: String? get() = raw.optString("text").takeIf { raw.has("text") }
    val data: String? get() = raw.optString("data").takeIf { raw.has("data") }
    val fontSizePt: Double get() = raw.optDouble("font_size_pt", if (type == "table") 8.0 else 12.0)
    val group: Long? get() = if (raw.has("group") && !raw.isNull("group")) raw.optLong("group") else null
    val flipH: Boolean get() = raw.optBoolean("flip_h")
    val flipV: Boolean get() = raw.optBoolean("flip_v")

    /** Left out of a label on which all its `{{bindings}}` are empty. */
    val hideWhenEmpty: Boolean get() = raw.optBoolean("hide_when_empty")

    /** Prints red on a two-colour printer (`color` is `red`). */
    val red: Boolean get() = raw.optString("color") == "red"

    /** The source element of a linked mirror copy. */
    val mirrorOf: Long? get() = raw.optJSONObject("mirror")?.optLong("of")
    val italic: Boolean get() = raw.optBoolean("italic")
    val underline: Boolean get() = raw.optBoolean("underline")
    val fontFamily: String get() = raw.optString("font_family", "Noto Sans")
    val valign: String get() = raw.optString("valign", "top")
    val fit: String get() = raw.optString("fit", "none")
    val wrap: Boolean get() = raw.optBoolean("wrap", true)
    val lineSpacing: Double get() = raw.optDouble("line_spacing", 1.0)
    val letterSpacingMm: Double get() = raw.optDouble("letter_spacing_mm", 0.0)
    val direction: String get() = raw.optString("direction", "horizontal")
    val maxLengthMm: Double? get() = if (raw.has("max_length_mm") && !raw.isNull("max_length_mm")) raw.optDouble("max_length_mm") else null
    val strokeMm: Double get() = raw.optDouble("stroke_mm", if (type == "border") 0.5 else 0.3)
    val fill: Boolean get() = raw.optBoolean("fill")
    val cornerRadiusMm: Double get() = raw.optDouble("corner_radius_mm", 0.0)
    val bold: Boolean get() = raw.optBoolean("bold")
    val align: String get() = raw.optString("align", "left")
    val rotationDeg: Double get() = raw.optDouble("rotation_deg", 0.0)
    val symbology: String get() = raw.optString("symbology", if (type == "code2d") "qr" else "code128")
    val humanReadable: String get() = raw.optString("human_readable", "below")
    val dither: String get() = raw.optString("dither", "floyd_steinberg")
    val threshold: Int get() = raw.optInt("threshold", 128)
    val invert: Boolean get() = raw.optBoolean("invert")

    /** The string a binding lives in: a text's `text`, a barcode's or 2D code's `data`. */
    val content: String? get() = if (type == "text") text else if (type == "barcode" || type == "code2d") data else null

    fun contains(xMm: Double, yMm: Double): Boolean =
        xMm in this.xMm..(this.xMm + widthMm) && yMm in this.yMm..(this.yMm + heightMm)

    companion object {
        fun from(o: JSONObject) = Element(
            id = o.getLong("id"),
            type = o.optString("type"),
            name = o.optString("name").ifEmpty { null },
            xMm = o.optDouble("x_mm"),
            yMm = o.optDouble("y_mm"),
            widthMm = o.optDouble("width_mm"),
            heightMm = o.optDouble("height_mm"),
            locked = o.optBoolean("locked"),
            hidden = o.optBoolean("hidden"),
            raw = o,
        )
    }
}

/** A variable the print sheet asks for: the [label] of its field and the document's [value] as the default. */
data class AskedVariable(val name: String, val label: String, val value: String) {
    companion object {
        /** The document's `ask_at_print` map; a name without a variable is left out, as the engine does. */
        fun list(ask: JSONObject?, variables: Map<String, String>): List<AskedVariable> =
            ask?.keys()?.asSequence().orEmpty().sorted().mapNotNull { name ->
                val value = variables[name] ?: return@mapNotNull null
                val label = ask?.optJSONObject(name)?.optString("label").orEmpty()
                AskedVariable(name, label.ifEmpty { name }, value)
            }.toList()
    }
}

/** `doc.get` result. Elements are bottom-first, as drawn. */
data class Doc(
    val docId: String,
    val name: String,
    val path: String?,
    val dirty: Boolean,
    val canUndo: Boolean,
    val canRedo: Boolean,
    val label: Label,
    val elements: List<Element>,
    val variables: Map<String, String> = emptyMap(),
    val serials: List<Serial> = emptyList(),
    /** The variables asked for at print time (`ask_at_print`), by name. */
    val asked: List<AskedVariable> = emptyList(),
) {
    companion object {
        fun from(r: JSONObject): Doc {
            val d = r.getJSONObject("document")
            val l = d.getJSONObject("label")
            val page = d.optJSONArray("pages")?.optJSONObject(0)
            val variables = d.optJSONObject("variables").let { v -> if (v == null) emptyMap() else v.keys().asSequence().associateWith { v.optString(it) } }
            return Doc(
                docId = r.getString("doc_id"),
                name = d.optString("name"),
                path = r.optString("path").takeIf { !r.isNull("path") && it.isNotEmpty() },
                dirty = r.optBoolean("dirty"),
                canUndo = r.optBoolean("can_undo"),
                canRedo = r.optBoolean("can_redo"),
                label = Label(
                    widthMm = l.optDouble("width_mm"),
                    heightMm = l.optDouble("height_mm"),
                    media = l.optString("media", "gap"),
                    printerModel = l.optString("printer_model").ifEmpty { null },
                    density = if (l.has("density") && !l.isNull("density")) l.getInt("density") else null,
                    cornerRadiusMm = l.optDouble("corner_radius_mm", 0.0),
                    fit = FitLength.from(l.optJSONObject("fit_length")),
                    tail = Tail.from(l.optJSONObject("tail")),
                ),
                variables = variables,
                asked = AskedVariable.list(d.optJSONObject("ask_at_print"), variables),
                serials = Serial.map(d.optJSONObject("serials")),
                elements = page?.optJSONArray("elements").objects().map(Element::from),
            )
        }
    }
}

data class Model(
    val id: String,
    val name: String,
    val densityMin: Int,
    val densityMax: Int,
    val densityDefault: Int,
    val dpi: Int = 203,
    val headDots: Int = 0,
    val maxWidthMm: Double = 0.0,
    /** Prints 16 gray levels (`grayscale` in print.submit). */
    val gray: Boolean = false,
    /** Prints red and black: elements whose `color` is red print red. */
    val red: Boolean = false,
    /** Cuts the cutter makes (`cut` in print.submit): `partial`, `full`, `half`. Empty without a cutter. */
    val cut: List<String> = emptyList(),
) {
    /** Width the printhead covers, mm. */
    val headMm: Double get() = if (dpi > 0) headDots * 25.4 / dpi else 0.0
}

/** The `cut` list of a model object. */
fun JSONObject.cutModes(): List<String> = optJSONArray("cut")?.let { a -> List(a.length()) { a.getString(it) } }.orEmpty()

/** `device.connect` / `device.list` entry. */
data class Device(
    val address: String,
    val name: String,
    val connected: Boolean,
    val model: Model?,
    val firmware: String?,
    val serial: String?,
) {
    companion object {
        fun from(o: JSONObject) = Device(
            address = o.getString("address"),
            name = o.optString("name"),
            connected = o.optBoolean("connected"),
            model = o.optJSONObject("model")?.let {
                Model(
                    id = it.optString("id"),
                    name = it.optString("name"),
                    densityMin = it.optInt("density_min", 1),
                    densityMax = it.optInt("density_max", 5),
                    densityDefault = it.optInt("density_default", 3),
                    dpi = it.optInt("dpi", 203),
                    headDots = it.optInt("head_dots"),
                    maxWidthMm = it.optDouble("max_width_mm", 0.0),
                    gray = it.optBoolean("gray"),
                    red = it.optBoolean("red"),
                    cut = it.cutModes(),
                )
            },
            firmware = o.optString("firmware").ifEmpty { null },
            serial = o.optString("serial").ifEmpty { null },
        )
    }
}

/** The roll's RFID tag: its barcode and how many labels it had and has used. */
data class RollInfo(val barcode: String, val total: Int, val used: Int, val media: String?) {
    val remaining: Int get() = (total - used).coerceAtLeast(0)
}

data class DeviceStatus(val batteryPercent: Int?, val paperPresent: Boolean?, val lidClosed: Boolean? = null, val roll: RollInfo? = null) {
    companion object {
        fun from(r: JSONObject): DeviceStatus {
            val s = r.optJSONObject("status") ?: JSONObject()
            return DeviceStatus(
                batteryPercent = if (s.isNull("battery_percent")) null else s.optInt("battery_percent"),
                paperPresent = if (s.isNull("paper_present")) null else s.optBoolean("paper_present"),
                lidClosed = if (s.isNull("lid_closed")) null else s.optBoolean("lid_closed"),
                roll = s.optJSONObject("paper")?.let { RollInfo(it.optString("barcode"), it.optInt("total"), it.optInt("used"), it.optString("media").ifEmpty { null }) },
            )
        }
    }
}

/** `device.settings`: only what the printer reports is set. */
data class PrinterSettings(val autoOffLevel: Int?, val soundPower: Boolean?, val soundBluetooth: Boolean?) {
    val empty: Boolean get() = autoOffLevel == null && soundPower == null && soundBluetooth == null

    companion object {
        fun from(r: JSONObject): PrinterSettings {
            val s = r.optJSONObject("settings") ?: JSONObject()
            return PrinterSettings(
                autoOffLevel = if (s.isNull("auto_off_level")) null else s.optInt("auto_off_level"),
                soundPower = if (s.isNull("sound_power")) null else s.optBoolean("sound_power"),
                soundBluetooth = if (s.isNull("sound_bluetooth")) null else s.optBoolean("sound_bluetooth"),
            )
        }
    }
}

/** `data.get` result: the data source and one page of its rows. */
data class DataPage(
    val attached: Boolean,
    val origin: String?,
    val columns: List<String>,
    val rowCount: Int,
    val from: Int,
    val rows: List<List<String>>,
) {
    companion object {
        fun from(r: JSONObject) = DataPage(
            attached = r.optBoolean("attached"),
            origin = r.optString("origin").ifEmpty { null },
            columns = r.optJSONArray("columns").strings(),
            rowCount = r.optInt("row_count"),
            from = r.optInt("from", 1),
            rows = r.optJSONArray("rows").let { a -> if (a == null) emptyList() else (0 until a.length()).map { a.optJSONArray(it).strings() } },
        )
    }
}

/** `doc.check` issue. */
data class Issue(
    val rule: String,
    val severity: String,
    val message: String,
    val elementId: Long? = null,
    val hint: String = "",
    /** The cause on its own; `encode_failed` has it. */
    val detail: String? = null,
) {
    companion object {
        fun list(r: JSONObject): List<Issue> =
            r.optJSONArray("issues").objects().map {
                Issue(
                    it.optString("rule"),
                    it.optString("severity"),
                    it.optString("message"),
                    if (it.has("element_id") && !it.isNull("element_id")) it.optLong("element_id") else null,
                    it.optString("hint"),
                    it.optString("detail").ifEmpty { null },
                )
            }
    }
}

data class HistoryEntry(
    val id: String,
    val printedAt: String,
    val docName: String,
    val pages: Int,
    val state: String,
    val address: String = "",
    val model: String? = null,
    val labels: Int = 0,
    val copies: Int = 1,
    val error: String? = null,
    val hasFile: Boolean = true,
) {
    /** Pages the job was to print. */
    val pagesTotal: Int get() = labels * copies
    companion object {
        fun list(r: JSONObject): List<HistoryEntry> =
            r.optJSONArray("entries").objects().map {
                HistoryEntry(
                    id = it.opt("id").toString(),
                    printedAt = it.optString("printed_at"),
                    docName = it.optString("doc_name"),
                    pages = it.optInt("pages_printed"),
                    state = it.optString("state"),
                    address = it.optString("address"),
                    model = it.optString("model").ifEmpty { null },
                    labels = it.optInt("labels"),
                    copies = it.optInt("copies", 1),
                    error = it.optString("error").ifEmpty { null },
                    hasFile = it.has("file") && !it.isNull("file"),
                )
            }
    }
}

/** `job.list` entry, also what the engine pushes on a job change. */
data class JobInfo(
    val id: String,
    val state: String,
    val address: String,
    val docName: String,
    val pagesDone: Int,
    val pagesTotal: Int,
    val submittedAt: String,
    val error: ErrorText?,
) {
    val finished: Boolean get() = state == "done" || state == "failed" || state == "cancelled"

    companion object {
        fun from(o: JSONObject) = JobInfo(
            id = o.optString("id"),
            state = o.optString("state"),
            address = o.optString("address"),
            docName = o.optString("doc_name"),
            pagesDone = o.optInt("pages_done"),
            pagesTotal = o.optInt("pages_total"),
            submittedAt = o.optString("submitted_at"),
            error = ErrorText.of(o.optJSONObject("error")),
        )
    }
}

/** `paper.list` entry: a bundled (`std:`) or own (`my:`) paper and the RFID barcodes linked to it. */
data class Paper(
    val id: String,
    val name: String,
    val widthMm: Double,
    val heightMm: Double,
    val cornerRadiusMm: Double,
    val media: String,
    val custom: Boolean,
    val barcodes: List<String>,
) {
    companion object {
        fun from(o: JSONObject) = Paper(
            id = o.optString("id"),
            name = o.optString("name"),
            widthMm = o.optDouble("width_mm"),
            heightMm = o.optDouble("height_mm"),
            cornerRadiusMm = o.optDouble("corner_radius_mm", 0.0),
            media = o.optString("media", "gap"),
            custom = o.optBoolean("custom"),
            barcodes = o.optJSONArray("barcodes").strings(),
        )

        fun list(r: JSONObject): List<Paper> = r.optJSONArray("papers").objects().map(::from)
    }
}

/** `paper.detect` result: what the printer's RFID reader says about the loaded roll. */
data class Detected(
    val rfid: Boolean,
    val barcode: String?,
    val media: String?,
    val remaining: Int?,
    val paper: Paper?,
    val matchesLabel: Boolean?,
) {
    companion object {
        fun from(r: JSONObject) = Detected(
            rfid = r.optBoolean("rfid"),
            barcode = r.optString("barcode").takeIf { !r.isNull("barcode") && it.isNotEmpty() },
            media = r.optString("media").takeIf { !r.isNull("media") && it.isNotEmpty() },
            remaining = if (r.has("remaining") && !r.isNull("remaining")) r.optInt("remaining") else null,
            paper = r.optJSONObject("paper")?.let(Paper::from),
            matchesLabel = if (r.has("matches_label") && !r.isNull("matches_label")) r.optBoolean("matches_label") else null,
        )
    }
}

fun JSONArray?.strings(): List<String> =
    if (this == null) emptyList() else (0 until length()).map { optString(it) }

fun JSONArray?.objects(): List<JSONObject> =
    if (this == null) emptyList() else (0 until length()).mapNotNull { optJSONObject(it) }
