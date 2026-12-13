package org.labely.app.net

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.labely.app.ble.GateStep
import org.labely.app.engine.NetworkProblem

/** The local-network permission before a network printer is connected (#185). */
class LocalNetworkGateTest {
    @Test
    fun aNetworkPrinterNeedsThePermissionFromAndroid17() {
        for (sdk in listOf(37, 38)) assertTrue("API $sdk", needsLocalNetwork("tcp:192.168.1.50", sdk))
        assertTrue(needsLocalNetwork("tcp:printer.local:9100?model=generic.zpl_203", 37))
    }

    @Test
    fun olderAndroidHasNoSuchPermission() {
        for (sdk in listOf(26, 30, 34, 36)) {
            assertFalse("API $sdk", needsLocalNetwork("tcp:192.168.1.50", sdk))
            assertEquals("API $sdk", GateStep.READY, localNetworkStep("tcp:192.168.1.50", granted = false, sdk = sdk))
        }
    }

    @Test
    fun theOtherTransportsDoNotNeedIt() {
        for (address in listOf("ble:AA:BB:CC:DD:EE:FF", "usb:1234:5678", "sim:b21pro", "")) {
            assertFalse(address, needsLocalNetwork(address, 37))
            assertEquals(address, GateStep.READY, localNetworkStep(address, granted = false, sdk = 37))
        }
    }

    @Test
    fun aMissingPermissionIsAskedForBeforeConnecting() {
        assertEquals(GateStep.ASK_PERMISSION, localNetworkStep("tcp:192.168.1.50", granted = false, sdk = 37))
        assertEquals(GateStep.READY, localNetworkStep("tcp:192.168.1.50", granted = true, sdk = 37))
    }

    @Test
    fun onlyARefusedPermissionIsAProblem() {
        assertEquals(NetworkProblem.DENIED, localNetworkRefusal(GateStep.ASK_PERMISSION))
        assertNull(localNetworkRefusal(GateStep.READY))
    }
}
