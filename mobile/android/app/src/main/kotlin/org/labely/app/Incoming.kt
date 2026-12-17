package org.labely.app

import android.content.Intent
import android.net.Uri
import androidx.core.content.IntentCompat
import org.labely.app.editor.isShareLink

/**
 * What another app handed to Labely through an intent: a `labely://open#…` share link
 * (ADR-0057), a `.labely` file to open (#225) or a picture to start a label with (#225).
 */
sealed interface Incoming {
    data class Link(val url: String) : Incoming

    data class Document(val uri: Uri) : Incoming

    data class Image(val uri: Uri) : Incoming

    companion object {
        /** Set on an intent once it was handled, so a recreated activity does not handle it again. */
        const val HANDLED = "org.labely.app.extra.HANDLED"

        /**
         * What [intent] carries, or null when it is nothing to open: not one of ours, already
         * handled, or re-delivered from the recent-apps list after the app was closed.
         */
        fun of(intent: Intent?): Incoming? {
            if (intent == null || intent.getBooleanExtra(HANDLED, false)) return null
            if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return null
            return when (intent.action) {
                Intent.ACTION_VIEW -> {
                    val data = intent.data ?: return null
                    when {
                        isShareLink(intent.dataString) -> Link(intent.dataString.orEmpty())
                        data.scheme == "content" || data.scheme == "file" -> Document(data)
                        else -> null
                    }
                }
                Intent.ACTION_SEND -> {
                    if (intent.type?.startsWith("image/") != true) return null
                    val uri = IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java)
                        ?: intent.clipData?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.uri
                    uri?.takeIf { it.scheme == "content" }?.let(::Image)
                }
                else -> null
            }
        }

        /** What [intent] carries, as [of]; the intent is marked so it is not taken again. */
        fun take(intent: Intent?): Incoming? = of(intent)?.also { intent?.putExtra(HANDLED, true) }
    }
}
