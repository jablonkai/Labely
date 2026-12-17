package org.labely.app.editor

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.labely.app.R
import org.labely.app.ui.PrimaryButton
import org.labely.app.ui.Stepper
import org.labely.app.ui.sizeText
import org.labely.app.ui.theme.Ic
import org.labely.app.ui.theme.Palette
import org.labely.app.ui.theme.Type

/** A copy of a picked PDF in the app's storage, and the page the import sheet shows first. */
class PdfImport(val file: File, val shown: PdfPage) {
    /** The last call that reads [file]; the engine runs them in order. */
    var reading: Job? = null

    /** Delete the copy, once nothing reads it any more. */
    fun discard(scope: CoroutineScope) = scope.launch {
        reading?.join()
        withContext(Dispatchers.IO) { file.delete() }
    }
}

/**
 * Import a PDF page as an image (`element.add_pdf_page`, ADR-0053): step through the pages,
 * drag on the preview to crop, import. The design file has no screen for it; the sheet, the
 * stepper and the button are the existing ones.
 */
@Composable
fun PdfSheet(ed: EditorState, pdf: PdfImport, onDismiss: () -> Unit) {
    val app = ed.app
    var shown by remember { mutableStateOf(pdf.shown) }
    var crop by remember { mutableStateOf(PageCrop.Whole) }
    fun show(page: Int) {
        if (page !in 1..shown.pages || page == shown.page) return
        pdf.reading = app.scope.launch {
            app.report {
                shown = ed.pdfPage(pdf.file, page)
                crop = PageCrop.Whole
            }
        }
    }
    // Closed, imported or gone with the screen: the copy is not needed any more.
    DisposableEffect(pdf) { onDispose { pdf.discard(app.scope) } }
    Sheet(stringResource(R.string.pdf_import_title), onDismiss) {
        if (shown.pages > 1) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(stringResource(R.string.pdf_page_of, shown.page, shown.pages), style = Type.bodyStrong, modifier = Modifier.weight(1f))
                Stepper(shown.page.toString(), onMinus = { show(shown.page - 1) }, onPlus = { show(shown.page + 1) })
            }
        }
        Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
            PdfPreview(shown.image, shown.widthMm, shown.heightMm, crop, stringResource(R.string.pdf_crop_hint)) { crop = it }
        }
        Text(stringResource(R.string.pdf_crop_hint), style = Type.caption)
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(sizeText(shown.widthMm * crop.width, shown.heightMm * crop.height), style = Type.bodyStrong.copy(color = Palette.text2), modifier = Modifier.weight(1f))
            Text(
                stringResource(R.string.image_crop_reset),
                style = Type.bodyStrong.copy(color = if (crop.whole) Palette.muted else Palette.primary),
                modifier = Modifier.clickable(enabled = !crop.whole) { crop = PageCrop.Whole }.padding(4.dp),
            )
        }
        PrimaryButton(stringResource(R.string.pdf_import), {
            pdf.reading = ed.addPdfPage(pdf.file, shown.page, crop)
            onDismiss()
        }, Modifier.fillMaxWidth(), icon = Ic.File)
    }
}

/** The page with the crop on it: what is left out is dimmed, and a drag draws a new crop. */
@Composable
private fun PdfPreview(image: ImageBitmap, widthMm: Double, heightMm: Double, crop: PageCrop, description: String, onCrop: (PageCrop) -> Unit) {
    val ratio = (widthMm / heightMm).toFloat().coerceIn(0.2f, 5f)
    var from by remember { mutableStateOf(Offset.Zero) }
    var to by remember { mutableStateOf(Offset.Zero) }
    // The palette is read in composition; the canvas below draws outside it.
    val (edge, frame) = Palette.primary to Palette.border
    Box(
        Modifier.heightIn(max = 360.dp).aspectRatio(ratio, matchHeightConstraintsFirst = ratio < 1f).background(Color.White)
            .semantics { contentDescription = description }
            .pointerInput(Unit) {
                detectDragGestures(
                    onDragStart = {
                        from = it
                        to = it
                    },
                ) { change, _ ->
                    change.consume()
                    to = change.position
                    cropFromDrag(from.x, from.y, to.x, to.y, size.width.toFloat(), size.height.toFloat())?.let(onCrop)
                }
            },
    ) {
        Image(image, null, Modifier.fillMaxSize(), contentScale = ContentScale.FillBounds, filterQuality = FilterQuality.Medium)
        Canvas(Modifier.fillMaxSize()) {
            val (w, h) = size
            val left = crop.left.toFloat() * w
            val top = crop.top.toFloat() * h
            val right = crop.right.toFloat() * w
            val bottom = crop.bottom.toFloat() * h
            val shade = Color.Black.copy(alpha = 0.45f)
            drawRect(shade, Offset.Zero, Size(w, top))
            drawRect(shade, Offset(0f, bottom), Size(w, h - bottom))
            drawRect(shade, Offset(0f, top), Size(left, bottom - top))
            drawRect(shade, Offset(right, top), Size(w - right, bottom - top))
            drawRect(edge, Offset(left, top), Size(right - left, bottom - top), style = Stroke(2.dp.toPx()))
            drawRect(frame, Offset.Zero, size, style = Stroke(1.dp.toPx()))
        }
    }
}
