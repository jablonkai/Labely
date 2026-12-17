package org.labely.app.editor

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.ExifInterface
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import android.system.ErrnoException
import android.system.Os
import android.system.OsConstants
import androidx.core.content.FileProvider
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.nio.file.Files
import kotlin.math.max
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.labely.app.R
import org.labely.app.copyCapped

/** Files in and out of the editor through the system pickers and the share sheet. */

/** MIME types offered when picking a data file: delimited text, vCard (`text/vcard`) and spreadsheets. */
val DATA_MIME_TYPES = arrayOf(
    "text/*",
    "application/csv",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "application/vnd.ms-excel",
    "application/vnd.oasis.opendocument.spreadsheet",
)

/** Largest picked file the app takes in: a data file, or a label to open. */
const val MAX_DATA_BYTES = 32 * 1024 * 1024

/** Name and content of a picked document. */
suspend fun readPicked(context: Context, uri: Uri): Pair<String, ByteArray> = withContext(Dispatchers.IO) {
    val resolver = context.contentResolver
    val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
        ?.use { c -> if (c.moveToFirst()) c.getString(0) else null }
        ?: uri.lastPathSegment?.substringAfterLast('/')
        ?: "data"
    val bytes = resolver.openInputStream(uri)?.use { input ->
        val out = ByteArrayOutputStream()
        val buffer = ByteArray(64 * 1024)
        while (true) {
            val n = input.read(buffer)
            if (n < 0) break
            out.write(buffer, 0, n)
            if (out.size() > MAX_DATA_BYTES) error(context.getString(R.string.file_too_large))
        }
        out.toByteArray()
    } ?: error("cannot read $uri")
    name to bytes
}

/** A picked picture, scaled down and encoded for `element.add_image`. */
class PickedImage(val bytes: ByteArray, val mime: String, val width: Int, val height: Int)

/**
 * Decode a picked picture upright, scale it so the longer side is at most [MAX_IMAGE_PX], and
 * encode it as PNG when it has transparency, else as JPEG (a photo stays small in the document).
 */
suspend fun loadImage(context: Context, uri: Uri): PickedImage = decodeImage(context) { context.contentResolver.openInputStream(uri) }

/** A picture another app shared (#225), copied to [file], decoded and encoded as [loadImage] does. */
suspend fun loadImage(context: Context, file: File): PickedImage = decodeImage(context) { file.inputStream() }

/** Decode the picture that [open] reads from its start, a few times over. */
private suspend fun decodeImage(context: Context, open: () -> InputStream?): PickedImage = withContext(Dispatchers.IO) {
    val unreadable = context.getString(R.string.image_unreadable)
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    open()?.use { BitmapFactory.decodeStream(it, null, bounds) }
    if (bounds.outWidth <= 0 || bounds.outHeight <= 0) error(unreadable)
    var sample = 1
    while (max(bounds.outWidth, bounds.outHeight) / (sample * 2) >= MAX_IMAGE_PX) sample *= 2
    val decoded = open()?.use { BitmapFactory.decodeStream(it, null, BitmapFactory.Options().apply { inSampleSize = sample }) }
        ?: error(unreadable)
    val degrees = runCatching { open()?.use(::exifDegrees) }.getOrNull() ?: 0f
    upright(decoded, degrees)
}

/** The rotation the EXIF orientation of the picture in [input] asks for. */
private fun exifDegrees(input: InputStream): Float =
    when (ExifInterface(input).getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)) {
        ExifInterface.ORIENTATION_ROTATE_90 -> 90f
        ExifInterface.ORIENTATION_ROTATE_180 -> 180f
        ExifInterface.ORIENTATION_ROTATE_270 -> 270f
        else -> 0f
    }

/** [decoded] turned by [degrees], scaled to at most [MAX_IMAGE_PX] and encoded for the document. */
private fun upright(decoded: Bitmap, degrees: Float): PickedImage {
    val (w, h) = scaledSize(decoded.width, decoded.height)
    val matrix = Matrix().apply {
        postScale(w.toFloat() / decoded.width, h.toFloat() / decoded.height)
        postRotate(degrees)
    }
    val bitmap = Bitmap.createBitmap(decoded, 0, 0, decoded.width, decoded.height, matrix, true)
    val alpha = bitmap.hasAlpha()
    val out = ByteArrayOutputStream()
    bitmap.compress(if (alpha) Bitmap.CompressFormat.PNG else Bitmap.CompressFormat.JPEG, 90, out)
    return PickedImage(out.toByteArray(), if (alpha) "image/png" else "image/jpeg", bitmap.width, bitmap.height)
}

/**
 * Open [uri], which another app may have chosen. A `file://` one is read with this app's own
 * access, so only a regular file outside the app's private data opens (null otherwise): not a
 * FIFO, which would block, nor the app's own labels and settings.
 */
private fun openShared(context: Context, uri: Uri): InputStream? {
    if (uri.scheme != "file") return context.contentResolver.openInputStream(uri)
    val path = uri.path ?: return null
    if (!File(path).isFile) return null
    try {
        // The sender can swap the file at any time, so what counts is the one that was opened.
        val opened = openWithoutWaiting(path)
        var accepted = false
        try {
            val file = File(Os.readlink("/proc/self/fd/${opened.fd}"))
            accepted = OsConstants.S_ISREG(Os.fstat(opened.fileDescriptor).st_mode) && !isInside(file, context.dataDir)
        } finally {
            if (!accepted) opened.close()
        }
        return if (accepted) ParcelFileDescriptor.AutoCloseInputStream(opened) else null
    } catch (e: ErrnoException) {
        throw IOException(e)
    }
}

/** Open [path] for reading; a FIFO without a writer opens too instead of blocking. */
private fun openWithoutWaiting(path: String): ParcelFileDescriptor {
    val fd = Os.open(path, OsConstants.O_RDONLY or OsConstants.O_NONBLOCK, 0)
    try {
        return ParcelFileDescriptor.dup(fd)
    } finally {
        Os.close(fd)
    }
}

/**
 * Whether the canonical [file] is below [dir]. Folders are compared by identity, not by path:
 * Android mounts the app data at several paths (`/data/data`, `/data/user/0`).
 */
private fun isInside(file: File, dir: File): Boolean {
    val root = dir.canonicalFile
    return generateSequence(file.parentFile) { it.parentFile }.any { parent ->
        parent == root || try {
            Files.isSameFile(parent.toPath(), root.toPath())
        } catch (e: IOException) {
            false // a parent the app may not look at is not its own folder
        } catch (e: SecurityException) {
            false
        }
    }
}

/**
 * Copy the file at [uri] into [out]: a file another app handed over (#225) or the user
 * picked. It is untrusted, so [openShared] opens it and the copy stops past [MAX_DATA_BYTES].
 * A file that is gone, refused, not shared with the app or fails to read, and a too large one
 * each fail with a message in the user's language.
 */
fun readShared(context: Context, uri: Uri, out: OutputStream) {
    val whole = try {
        openShared(context, uri)?.use { copyCapped(it, out, MAX_DATA_BYTES) }
    } catch (e: IOException) {
        null
    } catch (e: SecurityException) {
        null
    } catch (e: IllegalArgumentException) {
        null
    }
    when (whole) {
        null -> error(context.getString(R.string.file_unreadable))
        false -> error(context.getString(R.string.file_too_large))
        true -> Unit
    }
}

/** Hand exported [files] (inside the app's `exports/` folder) to the system share sheet. */
fun shareFiles(context: Context, files: List<File>, mime: String) {
    if (files.isEmpty()) return
    val uris = files.map { FileProvider.getUriForFile(context, "${context.packageName}.files", it) }
    val intent = if (uris.size == 1) {
        Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, uris[0])
    } else {
        Intent(Intent.ACTION_SEND_MULTIPLE).putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(uris))
    }
    intent.type = mime
    // The receiving app reads the files through the clip data's grant.
    intent.clipData = ClipData.newUri(context.contentResolver, files[0].name, uris[0]).apply {
        uris.drop(1).forEach { addItem(ClipData.Item(it)) }
    }
    intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    context.startActivity(Intent.createChooser(intent, null))
}

/** Copy an exported [file] into the document the user created with the system picker. */
suspend fun saveTo(context: Context, file: File, target: Uri) = withContext(Dispatchers.IO) {
    context.contentResolver.openOutputStream(target)?.use { out -> file.inputStream().use { it.copyTo(out) } }
        ?: error("cannot write $target")
}

/** Copy exported [files] into the folder ([tree]) the user picked, one document each. */
suspend fun saveInto(context: Context, files: List<File>, tree: Uri, mime: String) = withContext(Dispatchers.IO) {
    val folder = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
    for (f in files) {
        val doc = DocumentsContract.createDocument(context.contentResolver, folder, mime, f.name) ?: error("cannot create ${f.name}")
        saveTo(context, f, doc)
    }
}

/** Write [bytes] into the document the user created with the system picker. */
suspend fun writeTo(context: Context, bytes: ByteArray, target: Uri) = withContext(Dispatchers.IO) {
    context.contentResolver.openOutputStream(target)?.use { it.write(bytes) } ?: error("cannot write $target")
}

/** Most pictures one "labels from pictures" pick takes; the engine reads up to 500. */
const val MAX_DATA_IMAGES = 100
