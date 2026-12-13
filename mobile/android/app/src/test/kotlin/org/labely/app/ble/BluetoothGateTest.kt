package org.labely.app.ble

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.labely.app.engine.BluetoothProblem

/** The steps before a Bluetooth scan or connection, so none of them is a dead end (#111). */
class BluetoothGateTest {
    private fun step(granted: Boolean = true, bluetoothOn: Boolean = true, scanning: Boolean = true, locationOn: Boolean = true, sdk: Int = 30) =
        gateStep(granted, bluetoothOn, scanning, locationOn, sdk)

    @Test
    fun aMissingPermissionIsAskedForFirst() {
        assertEquals(GateStep.ASK_PERMISSION, step(granted = false, bluetoothOn = false, locationOn = false))
        assertEquals(GateStep.ASK_PERMISSION, step(granted = false, sdk = 36))
    }

    @Test
    fun bluetoothIsSwitchedOnBeforeLocation() {
        assertEquals(GateStep.TURN_ON_BLUETOOTH, step(bluetoothOn = false, locationOn = false))
        assertEquals(GateStep.TURN_ON_BLUETOOTH, step(bluetoothOn = false, scanning = false, sdk = 36))
    }

    @Test
    fun aScanBelowAndroid12NeedsLocationOn() {
        for (sdk in 26..30) assertEquals("API $sdk", GateStep.TURN_ON_LOCATION, step(locationOn = false, sdk = sdk))
        assertEquals(GateStep.READY, step(locationOn = true, sdk = 26))
    }

    @Test
    fun locationDoesNotMatterFromAndroid12() {
        for (sdk in listOf(31, 33, 36)) assertEquals("API $sdk", GateStep.READY, step(locationOn = false, sdk = sdk))
    }

    @Test
    fun aConnectionDoesNotNeedLocation() {
        assertEquals(GateStep.READY, step(scanning = false, locationOn = false, sdk = 26))
    }

    @Test
    fun onlyARefusalAndroidWillNotAskAgainNeedsTheAppSettings() {
        assertTrue(needsAppSettings(showRationale = false))
        assertFalse(needsAppSettings(showRationale = true))
    }

    @Test
    fun aRefusedPermissionNamesTheOneAndroidAskedFor() {
        for (sdk in 26..30) assertEquals("API $sdk", BluetoothProblem.LOCATION_DENIED, refusal(GateStep.ASK_PERMISSION, sdk))
        for (sdk in listOf(31, 33, 36)) assertEquals("API $sdk", BluetoothProblem.DENIED, refusal(GateStep.ASK_PERMISSION, sdk))
    }

    @Test
    fun aRefusalToSwitchBluetoothOnSaysItIsOff() {
        for (sdk in listOf(26, 30, 31, 36)) assertEquals("API $sdk", BluetoothProblem.OFF, refusal(GateStep.TURN_ON_BLUETOOTH, sdk))
    }

    @Test
    fun theOtherStepsAreNotRefusals() {
        assertNull(refusal(GateStep.TURN_ON_LOCATION, 30))
        assertNull(refusal(GateStep.READY, 36))
    }
}
