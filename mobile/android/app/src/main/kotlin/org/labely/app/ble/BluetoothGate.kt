package org.labely.app.ble

import android.os.Build

/** What stands between the user and a Bluetooth [action][GateStep.READY], in the order it is asked for. */
enum class GateStep {
    /** The runtime permissions are missing: ask for them. */
    ASK_PERMISSION,

    /** The Bluetooth radio is off: ask to switch it on. */
    TURN_ON_BLUETOOTH,

    /** Location is off, and below Android 12 a scan then finds nothing: send the user to its switch. */
    TURN_ON_LOCATION,

    /** Nothing: run the action. */
    READY,
}

/**
 * The next step before a Bluetooth action (#111). Only a scan ([scanning]) needs Location on,
 * and only below Android 12 ([sdk] < 31), where scan results count as location data.
 */
fun gateStep(granted: Boolean, bluetoothOn: Boolean, scanning: Boolean, locationOn: Boolean, sdk: Int = Build.VERSION.SDK_INT): GateStep =
    when {
        !granted -> GateStep.ASK_PERMISSION
        !bluetoothOn -> GateStep.TURN_ON_BLUETOOTH
        scanning && sdk < Build.VERSION_CODES.S && !locationOn -> GateStep.TURN_ON_LOCATION
        else -> GateStep.READY
    }

/**
 * Whether a refusal just given can only be undone in the app's system settings. Android says
 * a rationale should be shown ([showRationale]) while it would still show its own prompt; once
 * it stops asking ("Don't ask again", or the second refusal on Android 11+), it does not.
 */
fun needsAppSettings(showRationale: Boolean): Boolean = !showRationale
