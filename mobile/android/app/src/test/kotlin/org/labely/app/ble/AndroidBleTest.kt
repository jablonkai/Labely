package org.labely.app.ble

import android.app.Application
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothManager
import androidx.test.core.app.ApplicationProvider
import kotlin.concurrent.thread
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class AndroidBleTest {
    @Test
    fun anInterruptedScanIsStopped() {
        val context: Application = ApplicationProvider.getApplicationContext()
        shadowOf(context).grantPermissions(*BlePermissions.required)
        val adapter = context.getSystemService(BluetoothManager::class.java).adapter
        shadowOf(adapter).setState(BluetoothAdapter.STATE_ON)
        shadowOf(adapter).setEnabled(true)
        val scanner = shadowOf(adapter.bluetoothLeScanner)

        val scan = thread { runCatching { AndroidBle(context).scan(60_000uL, listOf("B21")) } }
        val deadline = System.nanoTime() + 10_000_000_000L
        while (scanner.scanCallbacks.isEmpty()) {
            assertTrue("the scan never started", System.nanoTime() < deadline)
            Thread.sleep(1)
        }
        scan.interrupt()
        scan.join(10_000)
        assertFalse(scan.isAlive)
        assertEquals(0, scanner.scanCallbacks.size)
    }
}
