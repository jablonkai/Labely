package org.labely.app

import android.content.Context
import android.os.Looper
import androidx.test.core.app.ApplicationProvider
import java.io.File
import java.time.Duration
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.DelicateCoroutinesApi
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.GlobalScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.withTimeoutOrNull
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.labely.app.engine.Paper
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** The Home list holds every label of the label folder (#93), on the real engine. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class LabelListTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val app get() = (context as LabelyApplication).state

    @Test
    fun mergeKeepsTheOrderDropsMissingFilesAndAppendsNewOnes() {
        val a = Recent("a", "A", 50.0, 30.0)
        val b = Recent("b", "B", 50.0, 30.0)
        val c = Recent("c", "C", 40.0, 12.0)
        val d = Recent("d", "D", 40.0, 12.0)
        assertEquals(listOf(b, c, d), mergeLabels(listOf(a, b), listOf(c, b, d, c)) { it != "a" })
        assertEquals(listOf(a, b), mergeLabels(listOf(a, b), emptyList()) { true })
        assertEquals(emptyList<Recent>(), mergeLabels(listOf(a), emptyList()) { false })
    }

    @Test
    fun listsEveryLabelOfTheFolder() {
        val first = saveLabel()
        // More labels than the 12 the list used to keep: copies of the file, as left on disk.
        val copies = (1..14).map { i -> File(app.labelsDir, "copy-%02d.labely".format(i)).also { File(first.path).copyTo(it) } }
        copies.forEachIndexed { i, f -> f.setLastModified(1_700_000_000_000L + i * 1000L) }
        File(app.labelsDir, "broken.labely").writeText("not a label")
        File(app.labelsDir, "notes.txt").writeText("x")

        onMain { app.syncLabels() }
        assertEquals(15, app.recents.size)
        assertEquals(first, app.recents.first())
        // Files the list did not know come after it, newest first, with the name and size of the file.
        assertEquals(copies.reversed().map { it.path }, app.recents.drop(1).map { it.path })
        assertTrue(app.recents.all { it.name == first.name && it.widthMm == 50.0 && it.heightMm == 30.0 })

        // Using a label moves it to the front and drops none.
        val last = app.recents.last()
        onMain { app.remember(last, null) }
        assertEquals(last, app.recents.first())
        assertEquals(15, app.recents.size)

        // A file that is gone leaves the list; the others stay in order.
        val order = app.recents.map { it.path }
        copies[3].delete()
        onMain { app.syncLabels() }
        assertEquals(order - copies[3].path, app.recents.map { it.path })
    }

    @Test
    fun thumbnailsLoadOnDemand() {
        val first = saveLabel()
        val copy = File(app.labelsDir, "copy.labely").also { File(first.path).copyTo(it) }
        onMain { app.syncLabels() }
        val listed = app.recents.single { it.path == copy.path }
        assertFalse(copy.path in app.thumbs)
        onMain { app.loadThumb(listed) }
        assertNotNull(app.thumbs[copy.path])
    }

    @Test
    fun aPickedFileIsKeptOnlyWhenItOpens() {
        val first = saveLabel()
        onMain { app.closeEditor() }
        val picked = File(context.cacheDir, "picked.labely").also { File(first.path).copyTo(it, overwrite = true) }
        fun files() = app.labelsDir.listFiles().orEmpty().map { it.path }.toSet()
        val before = files()

        // A file that opens becomes one new label, first in the list, though nothing was edited.
        onMain { app.openPicked { picked.copyTo(it) }.join() }
        val added = (files() - before).single()
        assertTrue(added.endsWith(".labely"))
        assertEquals(Recent(added, first.name, 50.0, 30.0), app.recents.first())
        assertEquals(added, app.editor!!.doc!!.path)
        onMain { app.closeEditor() }

        // The same file picked again is a label of its own.
        onMain { app.openPicked { picked.copyTo(it) }.join() }
        assertEquals(2, (files() - before).size)
        onMain { app.closeEditor() }
        val kept = files()
        val listed = app.recents

        // A file the engine does not open, or one that could not be copied whole, leaves nothing.
        app.message = null
        onMain { app.openPicked { it.writeText("not a label") }.join() }
        assertNotNull(app.message)
        assertEquals(kept, files())
        onMain {
            app.openPicked {
                it.writeText("half")
                error("too large")
            }.join()
        }
        assertEquals(kept, files())
        assertEquals(listed, app.recents)
        assertEquals(null, app.editor)
    }

    @Test
    fun copyStopsAtTheSizeLimit() {
        val out = java.io.ByteArrayOutputStream()
        assertTrue(copyCapped(ByteArray(100_000) { 7 }.inputStream(), out, 100_000))
        assertEquals(100_000, out.size())
        assertFalse(copyCapped(ByteArray(100_001).inputStream(), java.io.ByteArrayOutputStream(), 100_000))
    }

    @Test
    fun partFilesOfAKilledAppAreRemovedAtStart() {
        onMain { app.prepared.join() }
        val dir = app.labelsDir
        val part = File(dir, "left-behind$PART_SUFFIX").also { it.writeText("x") }
        val label = File(dir, "keep.labely").also { it.writeText("x") }
        onMain { AppState(context, app.engine, app.scope).prepared.join() }
        assertFalse(part.exists())
        assertTrue(label.exists())
        label.delete()
    }

    /** The clean-up at start runs off the main thread and must not take a file picked meanwhile (#286). */
    @Test
    fun aFilePickedWhileTheAppStartsIsOpened() {
        val first = saveLabel()
        val picked = File(context.cacheDir, "picked.labely").also { File(first.path).copyTo(it, overwrite = true) }
        app.labelsDir.deleteRecursively()
        onMain {
            val state = AppState(context, app.engine, app.scope)
            state.openPicked { picked.copyTo(it) }.join()
            assertEquals(null, state.message)
            assertTrue(File(state.recents.first().path).isFile)
            state.closeEditor()
        }
    }

    /** The stored list is there before anything is read from disk; an entry without a file then goes (#286). */
    @Test
    fun theStoredListShowsAtOnceAndLosesMissingFilesAtStart() {
        val kept = saveLabel()
        val gone = Recent(File(app.labelsDir, "gone.labely").path, "Gone", 40.0, 12.0)
        onMain { app.remember(gone, null) }
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
        try {
            val state = AppState(context, app.engine, scope)
            assertEquals(listOf(gone, kept), state.recents)
            onMain {
                state.start()
                withTimeout(200_000) { while (state.recents != listOf(kept)) delay(20) }
            }
        } finally {
            scope.cancel()
        }
    }

    /** A printer event that ends the connection clears what was read from the printer (#286). */
    @Test
    fun aDisconnectEventClearsTheRollTheSettingsAndTheFits() {
        val barcode = onMain {
            app.connectNow(SIM_ADDRESS, "Sim")
            app.detectPaper()!!.barcode!!
        }
        try {
            onMain {
                val paper = Paper.list(app.engine.call("paper.list", "query" to "50x30")).first()
                app.engine.call("paper.link", "barcode" to barcode, "id" to paper.id)
                app.detectPaper()
                app.loadSettings()
            }
            assertNotNull(app.printerSettings)
            assertTrue(app.templates.isNotEmpty() && app.templates.all { it.fits != null })

            // Not through the app: only the engine's event tells it.
            onMain {
                app.engine.call("device.disconnect", "address" to SIM_ADDRESS)
                withTimeoutOrNull(200_000) { while (app.printer != null || app.templates.any { it.fits != null }) delay(20) }
            }
            assertEquals(null, app.printer)
            assertEquals(null, app.detected)
            assertEquals(null, app.printerSettings)
            assertTrue(app.templates.isNotEmpty() && app.templates.all { it.fits == null })
        } finally {
            onMain {
                runCatching { app.engine.call("device.disconnect", "address" to SIM_ADDRESS) }
                app.engine.call("paper.unlink", "barcode" to barcode)
            }
        }
    }

    /** A status refresh that finds the printer gone drops the roll read from it too (#182). */
    @Test
    fun aStatusRefreshThatLosesThePrinterClearsTheDetectedRoll() {
        // Not started, so no device event reaches it: only `refreshStatus` can notice the loss.
        val state = AppState(context, app.engine, app.scope)
        // The simulator's roll is known once its barcode is linked to a paper.
        val barcode = onMain {
            state.connectNow(SIM_ADDRESS, "Sim")
            state.detectPaper()!!.barcode!!
        }
        try {
            onMain {
                val paper = Paper.list(app.engine.call("paper.list", "query" to "50x30")).first()
                app.engine.call("paper.link", "barcode" to barcode, "id" to paper.id)
                state.detectPaper()
            }
            assertNotNull(state.printer)
            assertNotNull(state.detected?.paper)
            // Listed for the roll: every template says whether it fits.
            assertTrue(state.templates.isNotEmpty() && state.templates.all { it.fits != null })

            // The connection ends behind the app's back; `device.status` then fails.
            onMain { app.engine.call("device.disconnect", "address" to SIM_ADDRESS) }
            assertNotNull(state.printer)
            onMain { state.refreshStatus() }
            assertEquals(null, state.printer)
            assertEquals(null, state.printerStatus)
            assertEquals(null, state.detected)
            // Listed again without the roll.
            assertTrue(state.templates.isNotEmpty() && state.templates.all { it.fits == null })
        } finally {
            onMain {
                runCatching { app.engine.call("device.disconnect", "address" to SIM_ADDRESS) }
                app.engine.call("paper.unlink", "barcode" to barcode)
            }
        }
    }

    private fun saveLabel(): Recent {
        onMain {
            app.newLabel(50.0, 30.0).join()
            app.editor!!.save()
        }
        return app.recents.first()
    }

    @OptIn(ExperimentalCoroutinesApi::class, DelicateCoroutinesApi::class)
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
