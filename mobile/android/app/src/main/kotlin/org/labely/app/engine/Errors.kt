package org.labely.app.engine

import android.content.Context
import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import org.labely.app.R

/**
 * Why Bluetooth cannot be used now, with the [text] that says so. The shell knows this itself;
 * the engine only says `device_unavailable`.
 */
enum class BluetoothProblem(@param:StringRes val text: Int) {
    /** The Bluetooth permissions of Android 12 and later are missing. */
    DENIED(R.string.ble_denied),

    /** The location permission is missing, which is what Bluetooth needs below Android 12 (#181). */
    LOCATION_DENIED(R.string.ble_denied_location),

    /** The Bluetooth radio is off. */
    OFF(R.string.error_bluetooth_off),
}

/** Why a network printer cannot be reached now, with the [text] that says so (#185). */
enum class NetworkProblem(@param:StringRes val text: Int) {
    /** The local-network permission of Android 17 and later is missing. */
    DENIED(R.string.local_network_denied),
}

/**
 * What a failure shows (#101): a [title] in the user's language, picked by the stable error
 * code and never by the engine's English message; that message as [detail] where the title
 * does not say it all; and the printer's own advice as [hint].
 */
data class ErrorText(@param:StringRes val title: Int, val detail: String? = null, val hint: String? = null) {
    /** The one-line text, in the language of the composition. */
    @Composable
    fun text(): String = join(stringResource(title)) { t, d -> stringResource(R.string.error_detail, t, d) }

    /** The one-line text, in the language of [context]. */
    fun text(context: Context): String = join(context.getString(title)) { t, d -> context.getString(R.string.error_detail, t, d) }

    private inline fun join(title: String, withDetail: (String, String) -> String): String {
        val base = if (detail == null) title else withDetail(title, detail)
        return if (hint == null) base else "$base · $hint"
    }

    companion object {
        /** The title of each stable error code (docs/agents/usage.md), worded as in the studio. */
        private val TITLES = mapOf(
            "unknown_command" to R.string.error_unknown_command,
            "bad_params" to R.string.error_bad_params,
            "disabled" to R.string.error_disabled,
            "no_document" to R.string.error_no_document,
            "not_found" to R.string.error_not_found,
            "device_unavailable" to R.string.error_device_unavailable,
            "device_error" to R.string.error_device_error,
            "cancelled" to R.string.error_cancelled,
            "forbidden" to R.string.error_forbidden,
            "internal" to R.string.error_internal,
        )

        /** Codes whose title says it all: the engine's English message would add nothing. */
        private val PLAIN = setOf("device_unavailable", "cancelled", "no_document")

        /**
         * The text for an error of the engine envelope. [bluetooth] is what the shell knows
         * about Bluetooth when the call needed it, and [network] what it knows about the local
         * network; either explains a `device_unavailable`. A code this version does not know
         * shows the engine's [message] under a general title.
         */
        fun of(
            code: String,
            message: String?,
            hint: String? = null,
            bluetooth: BluetoothProblem? = null,
            network: NetworkProblem? = null,
        ): ErrorText {
            val detail = message?.ifBlank { null }
            if (code == "device_unavailable" && bluetooth != null) return ErrorText(bluetooth.text)
            if (code == "device_unavailable" && network != null) return ErrorText(network.text)
            val title = TITLES[code] ?: return ErrorText(R.string.error_unknown, detail ?: code.ifBlank { null })
            if (code in PLAIN) return ErrorText(title)
            // Only a printer's hint is for the user; the others tell an agent which command to run.
            return ErrorText(title, detail, hint?.ifBlank { null }.takeIf { code == "device_error" })
        }

        /** The text for anything thrown: a [CommandFailure] by its code, the rest with its own message. */
        fun of(e: Throwable, bluetooth: BluetoothProblem? = null, network: NetworkProblem? = null): ErrorText =
            if (e is CommandFailure) {
                of(e.code, e.message, e.hint, bluetooth, network)
            } else {
                ErrorText(R.string.error_unknown, e.localizedMessage?.ifBlank { null } ?: e.javaClass.simpleName)
            }

        /** The text for the `error` object of a job, or null when it has none. */
        fun of(error: org.json.JSONObject?): ErrorText? =
            error?.let { of(it.optString("code", "internal"), it.optString("message"), it.optString("hint")) }
    }
}
