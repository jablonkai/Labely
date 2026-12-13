package org.labely.app.engine

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import java.io.IOException
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.labely.app.R
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Failures are worded by their stable error code, not by the engine's English message (#101). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class ErrorTextTest {
    private val context: Context = ApplicationProvider.getApplicationContext()

    @Test
    fun everyStableCodeHasItsOwnTitle() {
        val titles = mapOf(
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
        for ((code, title) in titles) assertEquals(code, title, ErrorText.of(code, "engine text").title)
        assertEquals(titles.size, titles.values.toSet().size)
    }

    @Test
    fun theEngineMessageIsTheDetailUnlessTheTitleSaysItAll() {
        assertEquals(
            ErrorText(R.string.error_bad_params, "records must be like 1,3,5-7"),
            ErrorText.of("bad_params", "records must be like 1,3,5-7", hint = "run data.get first"),
        )
        assertEquals(ErrorText(R.string.error_bad_params), ErrorText.of("bad_params", ""))
        // The same title whatever the engine's wording: disconnected, timed out, not connected.
        for (message in listOf("device unavailable: printer disconnected", "timed out: no answer", "printer ble:AA is not connected")) {
            assertEquals(ErrorText(R.string.error_device_unavailable), ErrorText.of("device_unavailable", message, hint = "run device.scan"))
        }
        assertEquals(ErrorText(R.string.error_cancelled), ErrorText.of("cancelled", "print cancelled"))
        assertEquals(ErrorText(R.string.error_no_document), ErrorText.of("no_document", "no document is open", hint = "run doc.new or doc.open first"))
    }

    @Test
    fun aPrinterErrorKeepsThePrintersHint() {
        assertEquals(
            ErrorText(R.string.error_device_error, "printer error: cover open", "close the cover"),
            ErrorText.of("device_error", "printer error: cover open", hint = "close the cover"),
        )
        assertEquals(
            ErrorText(R.string.error_device_error, "the printer driver panicked: boom"),
            ErrorText.of("device_error", "the printer driver panicked: boom", hint = ""),
        )
    }

    @Test
    fun anUnknownCodeFallsBackToTheEngineMessage() {
        assertEquals(ErrorText(R.string.error_unknown, "the tape ran out"), ErrorText.of("out_of_tape", "the tape ran out", hint = "load a roll"))
        assertEquals(ErrorText(R.string.error_unknown, "out_of_tape"), ErrorText.of("out_of_tape", ""))
        assertEquals(ErrorText(R.string.error_unknown), ErrorText.of("", null))
    }

    @Test
    fun bluetoothExplainsAnUnavailablePrinterOnly() {
        assertEquals(ErrorText(R.string.ble_denied), ErrorText.of("device_unavailable", "x", bluetooth = BluetoothProblem.DENIED))
        assertEquals(ErrorText(R.string.ble_denied_location), ErrorText.of("device_unavailable", "x", bluetooth = BluetoothProblem.LOCATION_DENIED))
        assertEquals(ErrorText(R.string.error_bluetooth_off), ErrorText.of("device_unavailable", "x", bluetooth = BluetoothProblem.OFF))
        assertEquals(ErrorText(R.string.error_bad_params, "x"), ErrorText.of("bad_params", "x", bluetooth = BluetoothProblem.OFF))
    }

    @Test
    fun theLocalNetworkExplainsAnUnavailablePrinterOnly() {
        assertEquals(ErrorText(R.string.local_network_denied), ErrorText.of("device_unavailable", "x", network = NetworkProblem.DENIED))
        assertEquals(ErrorText(R.string.error_bad_params, "x"), ErrorText.of("bad_params", "x", network = NetworkProblem.DENIED))
        assertEquals(
            ErrorText(R.string.local_network_denied),
            ErrorText.of(CommandFailure("device_unavailable", "connection timed out", null), network = NetworkProblem.DENIED),
        )
    }

    @Test
    fun thrownFailuresAndJobErrorsUseTheSameMapping() {
        assertEquals(
            ErrorText(R.string.error_device_error, "cannot render page 2 of record 3: bad image"),
            ErrorText.of(CommandFailure("device_error", "cannot render page 2 of record 3: bad image", null)),
        )
        assertEquals(ErrorText(R.string.error_unknown, "cannot read file"), ErrorText.of(IOException("cannot read file")))
        assertEquals(ErrorText(R.string.error_unknown, "IllegalStateException"), ErrorText.of(IllegalStateException()))
        assertEquals(
            ErrorText(R.string.error_internal, "the print worker stopped unexpectedly"),
            ErrorText.of(JSONObject().put("code", "internal").put("message", "the print worker stopped unexpectedly")),
        )
        assertNull(ErrorText.of(null as JSONObject?))
    }

    @Test
    fun theTextIsEnglishByDefault() {
        assertEquals("Printer unavailable", ErrorText.of("device_unavailable", "device unavailable: printer disconnected").text(context))
        assertEquals("Invalid parameters: copies must be 1–999", ErrorText.of("bad_params", "copies must be 1–999").text(context))
        assertEquals(
            "Printer error: printer error: cover open · close the cover",
            ErrorText.of("device_error", "printer error: cover open", "close the cover").text(context),
        )
        assertEquals("Something went wrong: the tape ran out", ErrorText.of("out_of_tape", "the tape ran out").text(context))
    }

    @Test
    @Config(qualifiers = "hu")
    fun theTextFollowsTheLanguage() {
        assertEquals("A nyomtató nem érhető el", ErrorText.of("device_unavailable", "device unavailable: printer disconnected").text(context))
        assertEquals("A Bluetooth ki van kapcsolva", ErrorText.of("device_unavailable", "x", bluetooth = BluetoothProblem.OFF).text(context))
        assertEquals("Megszakítva", ErrorText.of("cancelled", "print cancelled").text(context))
        assertEquals("Valami hiba történt: the tape ran out", ErrorText.of("out_of_tape", "the tape ran out").text(context))
    }

    @Test
    fun belowAndroid12TheRefusedPermissionIsLocation() {
        val text = ErrorText.of("device_unavailable", "x", bluetooth = BluetoothProblem.LOCATION_DENIED).text(context)
        assertEquals("Labely needs the Location permission to find Bluetooth printers on this Android version", text)
    }

    @Test
    @Config(qualifiers = "fr")
    fun frenchPutsANoBreakSpaceBeforeTheColon() {
        assertEquals("Paramètres non valides : x", ErrorText.of("bad_params", "x").text(context))
    }
}
