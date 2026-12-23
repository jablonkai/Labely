package org.labely.app

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Before
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * Overlapping connections (#366), on the real engine and simulators: the answer of a call that
 * began on one connection does not change the printer that replaced it.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class PrinterConnectionTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val engine get() = (context as LabelyApplication).state.engine

    /** Runs coroutines only when the test says so, so a resumption can be held back. */
    private val steps = Steps()
    private val scope = CoroutineScope(SupervisorJob() + steps)

    // Not started, so no device event reaches it: only its own calls change the printer.
    private lateinit var state: AppState

    @Before
    fun setUp() {
        state = AppState(context, engine, scope)
        // What the constructor starts runs first, so the queue holds only the test's own steps.
        steps.await(state.prepared)
        steps.drain()
    }

    @After
    fun tearDown() {
        scope.cancel()
        steps.drain()
        for (a in listOf(SIM_ADDRESS, OTHER)) runCatching { runBlocking { engine.call("device.disconnect", "address" to a) } }
    }

    /** A disconnect that ends after another printer was connected leaves that printer (#366). */
    @Test
    fun aDisconnectThatEndsLateKeepsThePrinterConnectedMeanwhile() {
        steps.await(scope.async { state.connectNow(SIM_ADDRESS, "Sim") })
        val disconnecting = state.disconnect()
        // Up to `device.disconnect`; its answer waits.
        steps.next().run()
        val answer = steps.next()
        val other = steps.await(scope.async { state.connectNow(OTHER) })
        answer.run()
        steps.await(disconnecting)
        assertEquals(other, state.printer)
        assertNotNull(state.printerStatus)
    }

    /** Two connects at once: the printer that comes last does not show the other one's roll or settings. */
    @Test
    fun aPrinterConnectedMeanwhileLeavesNothingBehind() {
        val connecting = scope.async { state.connectNow(OTHER) }
        // Up to `device.connect`; its answer waits.
        steps.next().run()
        val answer = steps.next()
        steps.await(
            scope.async {
                state.connectNow(SIM_ADDRESS, "Sim")
                state.detectPaper()
                state.loadSettings()
            },
        )
        assertNotNull(state.detected)
        assertNotNull(state.printerSettings)
        answer.run()
        val second = steps.await(connecting)
        assertEquals(second, state.printer)
        assertEquals(null, state.detected)
        assertEquals(null, state.printerSettings)
    }

    private class Steps : CoroutineDispatcher() {
        private val queue = LinkedBlockingQueue<Runnable>()

        override fun dispatch(context: CoroutineContext, block: Runnable) {
            queue.add(block)
        }

        /** The next resumption; waits for an engine call to answer. */
        fun next(): Runnable = queue.poll(60, TimeUnit.SECONDS) ?: throw AssertionError("nothing to run in 60 s")

        fun await(job: Job) {
            while (!job.isCompleted) next().run()
        }

        fun <T> await(job: Deferred<T>): T {
            await(job as Job)
            @OptIn(ExperimentalCoroutinesApi::class)
            return job.getCompleted()
        }

        fun drain() {
            while (true) (queue.poll() ?: return).run()
        }
    }

    private companion object {
        const val OTHER = "sim:niimbot.d110"
    }
}
