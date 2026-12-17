package org.labely.app

import android.Manifest
import android.app.Application
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.Looper
import androidx.test.core.app.ApplicationProvider
import java.time.Duration
import kotlinx.coroutines.DelicateCoroutinesApi
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.GlobalScope
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.labely.app.engine.JobInfo
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.util.ReflectionHelpers

/** A print job keeps the phone awake and ends with the right state (#74), on the simulator. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class PrintServiceTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val app get() = (context as LabelyApplication).state

    private fun job(state: String, done: Int = 0, total: Int = 5) = JobInfo(state, state, SIM_ADDRESS, "Label", done, total, "", null)

    @Test
    fun onlyAJobThatCanPrintKeepsThePhoneAwake() {
        assertNull(PrintActivity.of(emptyList(), paused = false))
        assertNull(PrintActivity.of(listOf(job("done", 5), job("failed", 2), job("cancelled")), paused = false))
        assertEquals(PrintActivity(0, 5, SIM_ADDRESS), PrintActivity.of(listOf(job("done", 5), job("queued")), paused = false))
        // The job being printed is the one shown, not the ones waiting behind it.
        assertEquals(PrintActivity(3, 5, SIM_ADDRESS), PrintActivity.of(listOf(job("queued", total = 9), job("printing", 3)), paused = false))
        // A paused queue finishes the running job and starts no new one.
        assertEquals(PrintActivity(3, 5, SIM_ADDRESS), PrintActivity.of(listOf(job("printing", 3), job("queued")), paused = true))
        assertNull(PrintActivity.of(listOf(job("queued")), paused = true))
    }

    @Test
    fun aFinishedJobLeavesNothingRunning() {
        onMain {
            app.newLabel(50.0, 30.0).join()
            app.connectNow(SIM_ADDRESS)
        }
        val ed = app.editor!!
        ed.print(3, null)
        onMain { while (ed.progress?.finished != true || app.printActivity.value != null) delay(10) }
        assertEquals("done", ed.progress!!.state)

        // Back on screen: the queue and the history are read again.
        onMain { app.foregrounded().join() }
        assertNull(app.printActivity.value)
        assertTrue(app.jobs.isNotEmpty() && app.jobs.all { it.finished })
        assertEquals(3, app.history.first().pages)
        assertNotNull(app.printer)
    }

    @Test
    fun aBluetoothJobStartsTheServiceOnlyWithABluetoothPermission() {
        val address = "ble:AA:BB:CC:DD:EE:FF"
        assertFalse(PrintService.allowed(context, address))
        assertFalse(PrintService.start(context, address))
        assertFalse(PrintService.allowed(context, SIM_ADDRESS))
        assertFalse(startedServices().contains(PrintService::class.java.name))

        shadowOf(context as Application).grantPermissions(Manifest.permission.BLUETOOTH_CONNECT)
        assertTrue(PrintService.start(context, address))
        assertTrue(startedServices().contains(PrintService::class.java.name))
    }

    /** Issue #288: a network printer needs no Bluetooth permission, only Android 17's for the local network. */
    @Test
    fun aNetworkJobStartsTheServiceWithoutBluetooth() {
        val address = "tcp:192.168.1.50"
        // What lets Android 14+ start a connectedDevice service without Bluetooth.
        val declared = context.packageManager.getPackageInfo(context.packageName, PackageManager.GET_PERMISSIONS).requestedPermissions.orEmpty()
        assertTrue(Manifest.permission.CHANGE_NETWORK_STATE in declared)
        assertTrue(PrintService.start(context, address))
        assertTrue(startedServices().contains(PrintService::class.java.name))

        val sdk = Build.VERSION.SDK_INT
        ReflectionHelpers.setStaticField(Build.VERSION::class.java, "SDK_INT", 37)
        try {
            assertFalse(PrintService.start(context, address))
            shadowOf(context as Application).grantPermissions(Manifest.permission.ACCESS_LOCAL_NETWORK)
            assertTrue(PrintService.allowed(context, address))
        } finally {
            ReflectionHelpers.setStaticField(Build.VERSION::class.java, "SDK_INT", sdk)
        }
    }

    @Test
    fun theServiceStopsItselfWhenNothingPrints() {
        val controller = Robolectric.buildService(PrintService::class.java).create().startCommand(0, 1)
        shadowOf(Looper.getMainLooper()).idle()
        val shadow = shadowOf(controller.get())
        assertNotNull(shadow.lastForegroundNotification)
        assertTrue(shadow.isStoppedBySelf)
        controller.destroy()
    }

    private fun startedServices(): List<String?> =
        generateSequence { shadowOf(context as Application).nextStartedService }.map { it.component?.className }.toList()

    /** Run [block] on the main thread, where the app's state lives, and run the main looper until it is done. */
    @OptIn(DelicateCoroutinesApi::class, ExperimentalCoroutinesApi::class)
    private fun <T> onMain(block: suspend () -> T): T {
        val job = GlobalScope.async(Dispatchers.Main) { block() }
        val looper = shadowOf(Looper.getMainLooper())
        val deadline = System.nanoTime() + 60_000_000_000L
        while (!job.isCompleted) {
            if (System.nanoTime() > deadline) throw AssertionError("call did not finish in 60 s")
            looper.idleFor(Duration.ofMillis(10))
            Thread.sleep(1)
        }
        job.getCompletionExceptionOrNull()?.let { throw it }
        return job.getCompleted()
    }
}
