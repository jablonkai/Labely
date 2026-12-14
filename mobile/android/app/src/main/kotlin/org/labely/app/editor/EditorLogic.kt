package org.labely.app.editor

import androidx.compose.ui.geometry.Offset
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import org.labely.app.engine.Element

/** The editor's arithmetic, free of UI and engine so it can be unit-tested. */

/** An element frame in millimetres. */
data class Frame(val xMm: Double, val yMm: Double, val widthMm: Double, val heightMm: Double)

val Element.frame: Frame get() = Frame(xMm, yMm, widthMm, heightMm)

/** Positions are sent to the engine in tenths of a millimetre. */
fun round1(v: Double): Double = (v * 10).roundToInt() / 10.0

// ---- zoom ----

/** Zoom of the canvas: [scale] times the fitted size, moved by [pan] pixels from the centre. */
data class Zoom(val scale: Float = 1f, val pan: Offset = Offset.Zero) {
    val percent: Int get() = (scale * 100).roundToInt()
}

/**
 * The canvas area ([viewW] × [viewH] px) and the label fitted into it ([labelW] × [labelH] px
 * at 100 %). Converts between screen pixels and label millimetres and keeps a [Zoom] in range.
 */
data class CanvasFit(val viewW: Float, val viewH: Float, val labelW: Float, val labelH: Float, val pxPerMm: Float, val slack: Float = 0f) {
    /** Scale within 100 %–800 %, and the pan limited so the label cannot leave the view. */
    fun clamp(z: Zoom): Zoom {
        val s = z.scale.coerceIn(MIN_ZOOM, MAX_ZOOM)
        if (s == MIN_ZOOM) return Zoom()
        val mx = panLimit(viewW, labelW * s)
        val my = panLimit(viewH, labelH * s)
        return Zoom(s, Offset(z.pan.x.coerceIn(-mx, mx), z.pan.y.coerceIn(-my, my)))
    }

    /** A label smaller than the view stays inside it; a larger one keeps covering it, plus [slack]. */
    private fun panLimit(view: Float, label: Float): Float = if (label <= view) (view - label) / 2 else (label - view) / 2 + slack

    /** Pinch by [factor] around [centroid] (the point under the fingers stays there) and move by [pan]. */
    fun transform(z: Zoom, centroid: Offset, pan: Offset, factor: Float): Zoom {
        val s = (z.scale * factor).coerceIn(MIN_ZOOM, MAX_ZOOM)
        val fromCentre = centroid - Offset(viewW / 2, viewH / 2)
        val moved = fromCentre - (fromCentre - z.pan) * (s / z.scale) + pan
        return clamp(Zoom(s, moved))
    }

    /** Top-left corner of the label on screen. */
    fun origin(z: Zoom): Offset = Offset(viewW / 2 + z.pan.x - labelW * z.scale / 2, viewH / 2 + z.pan.y - labelH * z.scale / 2)

    /** Screen pixels per millimetre at [z]. */
    fun scaleOf(z: Zoom): Float = pxPerMm * z.scale

    /** A screen point in label millimetres. */
    fun toMm(z: Zoom, p: Offset): Offset = (p - origin(z)) / scaleOf(z)

    /** A label point (mm) on screen. */
    fun toPx(z: Zoom, xMm: Double, yMm: Double): Offset = origin(z) + Offset(xMm.toFloat(), yMm.toFloat()) * scaleOf(z)

    companion object {
        const val MIN_ZOOM = 1f
        const val MAX_ZOOM = 8f

        /** Fit a [widthMm] × [heightMm] label into the view, leaving [padding] px around it. */
        fun of(viewW: Float, viewH: Float, widthMm: Double, heightMm: Double, padding: Float): CanvasFit {
            val ratio = (widthMm / heightMm).toFloat()
            val w = min(viewW - 2 * padding, (viewH - 2 * padding) * ratio).coerceAtLeast(1f)
            return CanvasFit(viewW, viewH, w, w / ratio, w / widthMm.toFloat(), padding)
        }
    }
}

// ---- resize handles ----

/** A resize handle at ([fx], [fy]) of the frame: 0 is the left or top edge, 1 the right or bottom. */
enum class Handle(val fx: Float, val fy: Float) {
    TopLeft(0f, 0f), Top(0.5f, 0f), TopRight(1f, 0f),
    Left(0f, 0.5f), Right(1f, 0.5f),
    BottomLeft(0f, 1f), Bottom(0.5f, 1f), BottomRight(1f, 1f),
    ;

    companion object {
        /** Eight handles; a line gets its two ends; a locked or hidden element none. */
        fun of(e: Element): List<Handle> = when {
            e.locked || e.hidden -> emptyList()
            e.type == "line" && e.heightMm == 0.0 -> listOf(Left, Right)
            e.type == "line" && e.widthMm == 0.0 -> listOf(Top, Bottom)
            e.type == "line" -> listOf(TopLeft, BottomRight)
            else -> entries
        }
    }
}

/** Smallest side a handle can drag an element to, in millimetres. */
const val MIN_SIZE_MM = 1.0

/**
 * The frame after dragging [handle] by ([dxMm], [dyMm]): the opposite edge stays, no side gets
 * under [MIN_SIZE_MM], values are rounded to 0.1 mm. A side of zero (a line) stays zero.
 */
fun Frame.resized(handle: Handle, dxMm: Double, dyMm: Double): Frame {
    var left = xMm
    var top = yMm
    var right = xMm + widthMm
    var bottom = yMm + heightMm
    if (widthMm > 0) {
        if (handle.fx == 0f) left = min(left + dxMm, right - MIN_SIZE_MM)
        if (handle.fx == 1f) right = max(right + dxMm, left + MIN_SIZE_MM)
    }
    if (heightMm > 0) {
        if (handle.fy == 0f) top = min(top + dyMm, bottom - MIN_SIZE_MM)
        if (handle.fy == 1f) bottom = max(bottom + dyMm, top + MIN_SIZE_MM)
    }
    val side = { v: Double, old: Double -> if (old > 0) round1(v).coerceAtLeast(min(MIN_SIZE_MM, old)) else 0.0 }
    return Frame(round1(left), round1(top), side(right - left, widthMm), side(bottom - top, heightMm))
}

/**
 * The handle under [p]. The frame is at [topLeft] with [size], in pixels. Each handle has a
 * [target] px wide touch area; on a small element it moves outwards, so the middle still drags.
 */
fun hitHandle(p: Offset, topLeft: Offset, size: Offset, handles: List<Handle>, target: Float): Handle? {
    fun distance(f: Float, v: Float, start: Float, side: Float): Float? {
        val inside = if (side < 1f) target / 2 else min(target / 2, side / 4)
        val (lo, hi) = when (f) {
            0f -> (start - (target - inside)) to (start + inside)
            1f -> (start + side - inside) to (start + side + (target - inside))
            else -> (start + side / 2 - inside) to (start + side / 2 + inside)
        }
        return if (v in lo..hi) abs(v - (start + side * f)) else null
    }
    return handles.mapNotNull { h ->
        val dx = distance(h.fx, p.x, topLeft.x, size.x) ?: return@mapNotNull null
        val dy = distance(h.fy, p.y, topLeft.y, size.y) ?: return@mapNotNull null
        h to dx + dy
    }.minByOrNull { it.second }?.first
}

// ---- images ----

/** [w] × [h] scaled down so the longer side is at most [max]; never scaled up. */
fun scaledSize(w: Int, h: Int, max: Int = MAX_IMAGE_PX): Pair<Int, Int> {
    val longer = max(w, h)
    if (longer <= max) return w to h
    val k = max.toDouble() / longer
    return (w * k).roundToInt().coerceAtLeast(1) to (h * k).roundToInt().coerceAtLeast(1)
}

const val MAX_IMAGE_PX = 1024

/** 1-bit conversions of an image (`dither`), in the engine's order. */
val DITHERS = listOf("threshold", "floyd_steinberg", "atkinson", "bayer")

/** A centred frame with the picture's aspect ratio, inside the label with a 1 mm margin. */
fun imageFrame(labelW: Double, labelH: Double, widthPx: Int, heightPx: Int): Frame {
    val maxW = (labelW - 2).coerceAtLeast(MIN_SIZE_MM)
    val maxH = (labelH - 2).coerceAtLeast(MIN_SIZE_MM)
    val k = min(maxW / widthPx, maxH / heightPx)
    val w = round1(widthPx * k).coerceAtLeast(0.1)
    val h = round1(heightPx * k).coerceAtLeast(0.1)
    return Frame(round1((labelW - w) / 2), round1((labelH - h) / 2), w, h)
}

// ---- data ----

private val BINDING = Regex("""\{\{([^{}]+)\}\}""")

/** Element types whose strings can hold a `{{binding}}` (core `binding::bindable_strings`). */
val BINDABLE_TYPES = setOf("text", "barcode", "code2d", "image", "table")

/**
 * The name a binding looks up: [inner] itself when it is one of [columns], else the part
 * before its modifiers (`qty:03|default=1` is `qty`), as core `binding::key` gives it.
 */
fun bindingKey(inner: String, columns: List<String>): String {
    val name = inner.trim()
    return if (name in columns) name else name.substringBefore('|').substringBefore(':').trim()
}

/** The first of [columns] that [content] uses as `{{column}}`, with or without modifiers, or null. */
fun boundColumn(content: String?, columns: List<String>): String? =
    content?.let { c -> BINDING.findAll(c).map { bindingKey(it.groupValues[1], columns) }.firstOrNull { it in columns } }

/** [content] with every `{{column}}`, with or without modifiers, replaced by [value]. */
fun unbound(content: String, column: String, value: String): String =
    BINDING.replace(content) { if (bindingKey(it.groupValues[1], listOf(column)) == column) value else it.value }

/** Whether a picked data file is a spreadsheet (xlsx, xls, ods) rather than delimited text. */
fun isSpreadsheet(name: String, bytes: ByteArray): Boolean {
    if (name.substringAfterLast('.', "").lowercase() in SPREADSHEETS) return true
    val magic = bytes.take(4).map { it.toInt() and 0xFF }
    return magic == listOf(0x50, 0x4B, 0x03, 0x04) || magic == listOf(0xD0, 0xCF, 0x11, 0xE0)
}

private val SPREADSHEETS = setOf("xlsx", "xlsm", "xls", "ods")

/** Whether a picked data file is a vCard file (contacts): by extension, else by its first line. */
fun isVcard(name: String, bytes: ByteArray): Boolean {
    if (name.substringAfterLast('.', "").lowercase() in setOf("vcf", "vcard")) return true
    val head = String(bytes, 0, minOf(bytes.size, 64), Charsets.UTF_8).trimStart('\uFEFF', ' ', '\t', '\r', '\n')
    return head.startsWith("BEGIN:VCARD", ignoreCase = true)
}

/** CSV bytes as text: UTF-8, or Windows-1250 (what Excel writes in Central Europe) when that fails. */
fun decodeText(bytes: ByteArray): String =
    try {
        Charsets.UTF_8.newDecoder().decode(java.nio.ByteBuffer.wrap(bytes)).toString()
    } catch (_: java.nio.charset.CharacterCodingException) {
        String(bytes, runCatching { charset("windows-1250") }.getOrDefault(Charsets.ISO_8859_1))
    }

// ---- export ----

enum class ExportFormat(val ext: String, val mime: String) {
    Png("png", "image/png"),
    Pdf("pdf", "application/pdf"),
}

val EXPORT_DPI = listOf(203, 300, 600)

/** A document name as a file name: path and reserved characters become `_`. */
fun exportBaseName(docName: String): String =
    docName.replace(Regex("""[\\/:*?"<>|\p{Cntrl}]"""), "_").trim().trim('.').ifEmpty { "label" }

/**
 * The files an export writes: one `<name>.<ext>`, or for a PNG of several [records] one
 * `<name>-<record>.png` each. A PDF holds all its records in one file.
 */
fun exportFileNames(docName: String, format: ExportFormat, records: List<Int>?): List<String> {
    val base = exportBaseName(docName)
    return if (format == ExportFormat.Png && records != null) records.map { "$base-$it.png" } else listOf("$base.${format.ext}")
}

/** Page of a label sheet: the `page` of the `sheet` of `export.pdf`. */
enum class SheetPage(val id: String) { A4("a4"), Letter("letter"), Custom("custom") }

/**
 * A PDF export multi-up on sheets, for an office printer: the `sheet` of `export.pdf`. A cell
 * is as large as the label and the engine refuses a grid that does not fit the page. [rows]
 * and [columns] of 0 mean as many as fit; [centred] leaves the margins to the engine, which
 * centres the grid. [start] is the first cell filled on the first sheet, counted row by row.
 */
data class SheetOptions(
    val page: SheetPage = SheetPage.A4,
    val pageWidthMm: Double = 210.0,
    val pageHeightMm: Double = 297.0,
    val rows: Int = 0,
    val columns: Int = 0,
    val centred: Boolean = true,
    val marginTopMm: Double = 10.0,
    val marginLeftMm: Double = 10.0,
    val gapXMm: Double = 0.0,
    val gapYMm: Double = 0.0,
    val start: Int = 1,
) {
    fun params(): org.json.JSONObject = org.json.JSONObject().apply {
        put("page", page.id)
        if (page == SheetPage.Custom) {
            put("page_width_mm", pageWidthMm)
            put("page_height_mm", pageHeightMm)
        }
        if (rows > 0) put("rows", rows)
        if (columns > 0) put("columns", columns)
        if (!centred) {
            put("margin_top_mm", marginTopMm)
            put("margin_left_mm", marginLeftMm)
        }
        put("gap_x_mm", gapXMm)
        put("gap_y_mm", gapYMm)
        put("start", start)
    }

    /** What survives a configuration change, for `rememberSaveable`. */
    fun toList(): List<Any> = listOf(page.ordinal, pageWidthMm, pageHeightMm, rows, columns, centred, marginTopMm, marginLeftMm, gapXMm, gapYMm, start)

    companion object {
        /** Most rows or columns the engine takes. */
        const val MAX_CELLS = 100

        fun fromList(l: List<Any>) = SheetOptions(
            SheetPage.entries[l[0] as Int], l[1] as Double, l[2] as Double, l[3] as Int, l[4] as Int, l[5] as Boolean,
            l[6] as Double, l[7] as Double, l[8] as Double, l[9] as Double, l[10] as Int,
        )
    }
}

// ---- codes ----

val SYMBOLOGIES_1D = listOf(
    "ean13" to "EAN-13", "code128" to "Code 128", "code39" to "Code 39", "ean8" to "EAN-8", "upc_a" to "UPC-A", "upc_e" to "UPC-E",
    "itf" to "ITF", "code93" to "Code 93", "codabar" to "Codabar", "gs1_128" to "GS1-128",
    "code128_a" to "Code 128 A", "code128_b" to "Code 128 B", "code128_c" to "Code 128 C",
    "itf14" to "ITF-14", "msi" to "MSI Mod 10", "msi_1010" to "MSI Mod 10/10", "msi_plain" to "MSI",
)

val SYMBOLOGIES_2D = listOf(
    "qr" to "QR", "data_matrix" to "Data Matrix", "pdf417" to "PDF417", "aztec" to "Aztec",
    "gs1_data_matrix" to "GS1 DataMatrix", "gs1_qr" to "GS1 QR",
)

/** The 2D symbologies with the content helper (ADR-0060); the GS1 codes have their own rules. */
val QR_CONTENT_SYMBOLOGIES = setOf("qr", "data_matrix", "aztec")

/** The content types of `qr.build`, in the order the sheet offers them. */
val QR_KINDS = listOf("text", "url", "wifi", "contact", "email", "phone", "sms")

/** The text fields of each content type, in order; Wi-Fi also has `security` and `hidden`. */
val QR_FIELDS = mapOf(
    "text" to listOf("text"),
    "url" to listOf("url"),
    "wifi" to listOf("ssid", "password"),
    "contact" to listOf("name", "organisation", "phone", "email", "address"),
    "email" to listOf("email", "subject", "message"),
    "phone" to listOf("phone"),
    "sms" to listOf("phone", "message"),
)

/** The fields that span lines. */
val QR_MULTILINE = setOf("text", "address", "message")

/** Wi-Fi security values of `qr.build`. */
val QR_SECURITY = listOf("wpa", "wep", "nopass")

/**
 * The content of a 2D code as `qr.parse` reads it and `qr.build` writes it: the [kind], its
 * text [fields] by name, and the Wi-Fi [security] and [hidden] flag.
 */
data class QrContent(
    val kind: String = "text",
    val fields: Map<String, String> = emptyMap(),
    val security: String = "wpa",
    val hidden: Boolean = false,
) {
    operator fun get(field: String): String = fields[field].orEmpty()

    fun with(field: String, value: String) = copy(fields = fields + (field to value))

    /** The fields shown for [kind]: an open network has no password. */
    val shown: List<String>
        get() = QR_FIELDS[kind].orEmpty().filter { !(kind == "wifi" && it == "password" && security == "nopass") }
}

/** A field problem of `qr.parse` or `qr.build`; [error] for `empty`, `email` and `phone`. */
data class QrProblem(val field: String, val kind: String) {
    val error: Boolean get() = kind in setOf("empty", "email", "phone")
}

/**
 * A code the camera read, in Labely's terms: [format] is the zxing-cpp format name and
 * [symbologyId] its AIM identifier (`]C1`, `]d2` and `]Q3` mark GS1-128, GS1 DataMatrix and GS1 QR). Null for a format Labely cannot print
 * or an empty [text].
 */
fun scannedCode(format: String, symbologyId: String?, text: String?): FoundCode? {
    if (text.isNullOrEmpty()) return null
    val symbology = when (format) {
        "EAN_13", "ISBN" -> "ean13"
        "EAN_8" -> "ean8"
        "UPC_A" -> "upc_a"
        "UPC_E" -> "upc_e"
        "CODE_128" -> if (symbologyId == "]C1") "gs1_128" else "code128"
        "CODE_39", "CODE_39_STD", "CODE_39_EXT" -> "code39"
        "CODE_93" -> "code93"
        "ITF" -> "itf"
        "ITF_14" -> "itf14"
        "CODABAR" -> "codabar"
        "QR_CODE", "QR_CODE_MODEL_1", "QR_CODE_MODEL_2" -> if (symbologyId == "]Q3") "gs1_qr" else "qr"
        "DATA_MATRIX" -> if (symbologyId == "]d2") "gs1_data_matrix" else "data_matrix"
        "PDF_417", "COMPACT_PDF_417" -> "pdf417"
        "AZTEC", "AZTEC_CODE" -> "aztec"
        else -> return null
    }
    return FoundCode(if (SYMBOLOGIES_2D.any { it.first == symbology }) "code2d" else "barcode", symbology, text)
}

/**
 * The check digit of EAN-13, EAN-8 or UPC-A [data]: the last digit of a complete number, or the
 * one the printer adds when it is left off. Null for other symbologies and other lengths.
 */
fun gtinCheckDigit(symbology: String, data: String): Int? {
    val len = when (symbology) {
        "ean13" -> 13
        "ean8" -> 8
        "upc_a" -> 12
        else -> return null
    }
    if (data.any { it !in '0'..'9' } || data.length !in (len - 1)..len) return null
    val sum = data.take(len - 1).reversed().withIndex().sumOf { (i, c) -> (c - '0') * if (i % 2 == 0) 3 else 1 }
    return (10 - sum % 10) % 10
}

/** The part of a PDF page to import, as fractions of the page from its top-left corner. */
data class PageCrop(val left: Double, val top: Double, val right: Double, val bottom: Double) {
    val width: Double get() = right - left
    val height: Double get() = bottom - top
    val whole: Boolean get() = this == Whole

    companion object {
        val Whole = PageCrop(0.0, 0.0, 1.0, 1.0)
    }
}

/** Smallest side of a dragged crop, as a fraction of the page. */
const val MIN_PAGE_CROP = 0.02

/**
 * The crop a drag from ([x0], [y0]) to ([x1], [y1]) selects on a preview of [width] × [height]
 * pixels, in any direction and clamped to the page; `null` while it is too small to mean one.
 */
fun cropFromDrag(x0: Float, y0: Float, x1: Float, y1: Float, width: Float, height: Float): PageCrop? {
    if (width <= 0f || height <= 0f) return null
    fun fraction(v: Float, full: Float) = (v / full).toDouble().coerceIn(0.0, 1.0)
    val (ax, bx) = fraction(x0, width) to fraction(x1, width)
    val (ay, by) = fraction(y0, height) to fraction(y1, height)
    val crop = PageCrop(minOf(ax, bx), minOf(ay, by), maxOf(ax, bx), maxOf(ay, by))
    return crop.takeIf { it.width >= MIN_PAGE_CROP && it.height >= MIN_PAGE_CROP }
}
