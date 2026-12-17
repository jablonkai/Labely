package org.labely.app

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.system.OsConstants
import android.system.StructStat
import androidx.test.core.app.ApplicationProvider
import java.awt.image.BufferedImage
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileDescriptor
import java.io.InputStream
import java.nio.file.Files
import java.time.Duration
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit
import javax.imageio.ImageIO
import kotlinx.coroutines.DelicateCoroutinesApi
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.GlobalScope
import kotlinx.coroutines.async
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.labely.app.editor.MAX_DATA_BYTES
import org.labely.app.editor.readShared
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.shadows.ShadowLinux
import org.robolectric.shadows.ShadowParcelFileDescriptor

/**
 * Files on the JVM with what Robolectric lacks: the path behind a descriptor. [onOpen] runs
 * just before an open, where another app could swap the file.
 */
@Implements(className = "libcore.io.Linux", isInAndroidSdk = false)
class DescriptorLinux : ShadowLinux() {
    @Implementation
    override fun open(path: String, flags: Int, mode: Int): FileDescriptor {
        onOpen()
        openFlags = flags
        opened = File(path).canonicalPath
        return super.open(path, flags, mode)
    }

    @Implementation
    override fun fstat(fd: FileDescriptor): StructStat = fifo ?: stat(checkNotNull(opened))

    @Implementation
    fun readlink(path: String): String {
        check(path.startsWith("/proc/self/fd/")) { path }
        return checkNotNull(opened)
    }

    companion object {
        var onOpen: () -> Unit = {}
        var openFlags = 0

        /** Set to report the opened file as a FIFO: the JVM cannot open a real one without waiting. */
        var fifo: StructStat? = null
        private var opened: String? = null

        fun reset() {
            onOpen = {}
            openFlags = 0
            fifo = null
            opened = null
        }
    }
}

/** Robolectric cannot tell the number of a duplicated descriptor; [DescriptorLinux] needs none. */
@Implements(ParcelFileDescriptor::class)
class NumberedDescriptor : ShadowParcelFileDescriptor() {
    @Implementation
    override fun getFd(): Int = 0
}

/** Pictures, `.labely` files and share links handed over by other apps (#225), on the real engine. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], shadows = [DescriptorLinux::class, NumberedDescriptor::class])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class IncomingTest {
    @get:Rule
    val outside = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()
    private val app get() = (context as LabelyApplication).state

    @Before
    fun resetDescriptors() = DescriptorLinux.reset()

    private fun files() = app.labelsDir.listFiles().orEmpty().filter { it.extension == "labely" }.map { it.path }.toSet()

    private fun shared(name: String, bytes: ByteArray): Uri =
        Uri.parse("content://org.example.files/document/$name").also {
            shadowOf(context.contentResolver).registerInputStream(it, bytes.inputStream())
        }

    @Test
    fun intentsAreToldApart() {
        val uri = Uri.parse("content://org.example.files/document/42")
        assertEquals(Incoming.Link("labely://open#v1.abc"), Incoming.of(Intent(Intent.ACTION_VIEW, Uri.parse("labely://open#v1.abc"))))
        assertEquals(Incoming.Document(uri), Incoming.of(Intent(Intent.ACTION_VIEW, uri)))
        assertEquals(Incoming.Image(uri), Incoming.of(Intent(Intent.ACTION_SEND).setType("image/png").putExtra(Intent.EXTRA_STREAM, uri)))
        assertNull(Incoming.of(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_STREAM, uri)))
        assertNull(Incoming.of(Intent(Intent.ACTION_SEND).setType("image/png")))
        // Only a content URI proves that the sender may read the picture (#284).
        val file = Uri.parse("file:///sdcard/Download/photo.png")
        assertNull(Incoming.of(Intent(Intent.ACTION_SEND).setType("image/png").putExtra(Intent.EXTRA_STREAM, file)))
        assertNull(Incoming.of(Intent(Intent.ACTION_SEND).setType("image/png").apply { clipData = ClipData.newRawUri(null, file) }))
        assertEquals(Incoming.Document(file), Incoming.of(Intent(Intent.ACTION_VIEW, file)))
        assertNull(Incoming.of(Intent(Intent.ACTION_VIEW, Uri.parse("https://example.com/a.labely"))))
        assertNull(Incoming.of(Intent(Intent.ACTION_MAIN)))
        assertNull(Incoming.of(null))
        // Re-delivered from the recent-apps list: it was opened when it first came.
        assertNull(Incoming.of(Intent(Intent.ACTION_VIEW, uri).addFlags(Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY)))

        val intent = Intent(Intent.ACTION_VIEW, uri)
        assertEquals(Incoming.Document(uri), Incoming.take(intent))
        assertNull(Incoming.take(intent))
    }

    @Test
    fun aSharedPictureStartsANewLabelWithIt() {
        val before = files()
        val png = ByteArrayOutputStream().also { ImageIO.write(BufferedImage(200, 100, BufferedImage.TYPE_INT_RGB), "png", it) }.toByteArray()
        onMain { app.receive(Incoming.Image(shared("photo.png", png))).join() }
        val ed = checkNotNull(app.editor)
        val doc = ed.doc!!
        assertEquals(PRESET_SIZES[0].first, doc.label.widthMm, 0.0)
        assertEquals(PRESET_SIZES[0].second, doc.label.heightMm, 0.0)
        assertEquals(listOf("image"), doc.elements.map { it.type })
        // Saved at once as a new label.
        assertEquals(setOf(doc.path), files() - before)
        assertTrue(app.importsDir.list().orEmpty().isEmpty())
    }

    @Test
    fun aLabelyFileOpensAsANewFile() {
        onMain { app.newLabel(40.0, 12.0).join() }
        val first = app.editor!!
        onMain { first.save() }
        val original = File(first.doc!!.path!!)
        val before = files()

        // Opened while a label is open: that one is closed and the file opens as a label of its own.
        onMain { app.receive(Incoming.Document(shared("label.labely", original.readBytes()))).join() }
        val added = (files() - before).single()
        val opened = app.editor!!
        assertTrue(opened !== first)
        assertEquals(added, opened.doc!!.path)
        assertEquals(40.0, opened.doc!!.label.widthMm, 0.0)
        assertEquals(added, app.recents.first().path)
    }

    @Test
    fun badContentSaysWhyAndOpensNothing() {
        val before = files()
        val tooLarge = object : InputStream() {
            var left = MAX_DATA_BYTES.toLong() + 1
            override fun read(): Int = if (left-- > 0) 0 else -1
            override fun read(b: ByteArray, off: Int, len: Int): Int {
                if (left <= 0) return -1
                val n = minOf(len.toLong(), left).toInt()
                left -= n
                return n
            }
        }
        val big = Uri.parse("content://org.example.files/document/big").also { shadowOf(context.contentResolver).registerInputStream(it, tooLarge) }
        val denied = Uri.parse("content://org.example.files/document/denied").also {
            shadowOf(context.contentResolver).registerInputStreamSupplier(it) { throw SecurityException("no grant") }
        }
        val cases = listOf(
            Incoming.Image(shared("empty.png", ByteArray(0))) to R.string.file_empty,
            Incoming.Document(shared("empty.labely", ByteArray(0))) to R.string.file_empty,
            Incoming.Document(big) to R.string.file_too_large,
            Incoming.Image(denied) to R.string.file_unreadable,
            Incoming.Image(shared("not-a-picture.png", "hello".toByteArray())) to R.string.image_unreadable,
            Incoming.Document(shared("broken.labely", "not a label".toByteArray())) to null,
        )
        for ((incoming, text) in cases) {
            app.message = null
            onMain { app.receive(incoming).join() }
            val message = checkNotNull(app.message) { incoming.toString() }
            if (text != null) assertTrue(message, message.contains(context.getString(text)))
            assertNull(app.editor)
        }
        assertTrue(app.importsDir.list().orEmpty().isEmpty())
        assertEquals(before, files())
    }

    /** A `file://` URI is read with the app's own access, so it must not reach its private data (#284). */
    @Test
    fun aFileUriOpensOnlyARegularFileOutsideTheAppData() {
        fun read(file: File) = ByteArrayOutputStream().also { readShared(context, Uri.fromFile(file), it) }.toString()
        fun refused(file: File) {
            val e = assertThrows(file.path, IllegalStateException::class.java) { read(file) }
            assertEquals(context.getString(R.string.file_unreadable), e.message)
        }

        val good = outside.newFile("label.labely").apply { writeText("label") }
        assertEquals("label", read(good))

        val private = File(context.filesDir, "secret.labely").apply { writeText("secret") }
        refused(private)
        refused(File(outside.root.canonicalFile, private.canonicalFile.relativeTo(outside.root.canonicalFile).path))
        refused(Files.createSymbolicLink(File(outside.root, "link.labely").toPath(), private.toPath()).toFile())
        refused(Files.createSymbolicLink(File(outside.root, "data").toPath(), context.dataDir.toPath()).toFile().resolve("files/secret.labely"))
        refused(outside.newFolder("folder.labely"))
        refused(File(outside.root, "gone.labely"))
    }

    /** The sender can swap the file after the first check: the opened one is checked again (#346). */
    @Test
    fun aFileSwappedBeforeItIsOpenedIsRefused() {
        val file = outside.newFile("label.labely").apply { writeText("label") }
        val uri = Uri.fromFile(file)
        fun refused() = assertThrows(IllegalStateException::class.java) { readShared(context, uri, ByteArrayOutputStream()) }

        DescriptorLinux.fifo = StructStat(0, 0, OsConstants.S_IFIFO, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)
        refused()
        assertTrue(DescriptorLinux.openFlags and OsConstants.O_NONBLOCK != 0)
        DescriptorLinux.fifo = null

        val private = File(context.filesDir, "secret.labely").apply { writeText("secret") }
        DescriptorLinux.onOpen = {
            file.delete()
            Files.createSymbolicLink(file.toPath(), private.toPath())
        }
        refused()
    }

    /** Opening a FIFO waits for a writer and cannot be interrupted, so the read runs on a thread of its own (#284). */
    @Test
    fun aFifoIsRefused() {
        val fifo = File(outside.root, "fifo.labely")
        val made = runCatching { ProcessBuilder("mkfifo", fifo.path).start().waitFor(10, TimeUnit.SECONDS) }.getOrDefault(false)
        assumeTrue("mkfifo", made && fifo.exists())
        val read = CompletableFuture.supplyAsync { runCatching { readShared(context, Uri.fromFile(fifo), ByteArrayOutputStream()) } }
        assertTrue(read.get(10, TimeUnit.SECONDS).exceptionOrNull() is IllegalStateException)
    }

    @Test
    fun theActivityOpensALinkOnceAndAgainOnANewIntent() {
        onMain { app.newLabel(50.0, 30.0).join() }
        val url = onMain { app.editor!!.shareLink(qr = false) }.url!!
        onMain { app.closeEditor() }
        idle()
        val before = files()
        val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url)).setClass(context, MainActivity::class.java)

        val activity = Robolectric.buildActivity(MainActivity::class.java, intent).setup()
        waitFor { files().size == before.size + 1 && app.editor != null }

        // Turning the phone recreates the activity with the same intent: nothing opens again.
        activity.recreate()
        idle()
        assertEquals(before.size + 1, files().size)

        // A link that comes while the app runs opens as another label.
        activity.newIntent(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
        waitFor { files().size == before.size + 2 }
        activity.pause().stop().destroy()
    }

    private fun idle() = onMain { }

    /** Run the main looper until [done], for at most 60 s. */
    private fun waitFor(done: () -> Boolean) {
        val looper = shadowOf(Looper.getMainLooper())
        val deadline = System.nanoTime() + 60_000_000_000L
        while (!done()) {
            if (System.nanoTime() > deadline) throw AssertionError("not done in 60 s")
            looper.idleFor(Duration.ofMillis(10))
            Thread.sleep(1)
        }
    }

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
