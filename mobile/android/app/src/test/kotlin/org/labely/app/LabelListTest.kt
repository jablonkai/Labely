package org.labely.app

import android.content.Context
import android.os.Looper
import androidx.test.core.app.ApplicationProvider
import java.io.File
import java.time.Duration
import kotlinx.coroutines.DelicateCoroutinesApi
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.GlobalScope
import kotlinx.coroutines.async
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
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
