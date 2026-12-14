package org.labely.app.editor

import android.content.Context
import android.content.Intent
import java.util.Base64
import org.json.JSONObject

/** A label as a `labely://open#v1.…` link (ADR-0057): what `doc.share_link` answered. */
class ShareLink(
    /** Null when the label is too large for a link: the file is shared instead. */
    val url: String?,
    val bytes: Int,
    val fitsQr: Boolean,
    /** The QR code as PNG, when it was asked for and the link fits one. */
    val qrPng: ByteArray?,
) {
    companion object {
        fun from(r: JSONObject) = ShareLink(
            url = r.optString("url").takeIf { r.has("url") && !r.isNull("url") && it.isNotEmpty() },
            bytes = r.optInt("bytes"),
            fitsQr = r.optBoolean("fits_qr"),
            qrPng = r.optString("qr_png_base64").takeIf { r.has("qr_png_base64") && !r.isNull("qr_png_base64") && it.isNotEmpty() }
                ?.let { Base64.getDecoder().decode(it) },
        )
    }
}

/** Whether [url] is a Labely share link the app opens (scheme `labely`, host `open`). */
fun isShareLink(url: String?): Boolean {
    val s = url?.trim() ?: return false
    return s.length > LINK_HOST.length && s.regionMatches(0, LINK_HOST, 0, LINK_HOST.length, ignoreCase = true)
}

private const val LINK_HOST = "labely://open"

/** Hand a share link to the share sheet as text. */
fun shareText(context: Context, text: String) {
    val intent = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
    context.startActivity(Intent.createChooser(intent, null))
}
