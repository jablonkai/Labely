package org.labely.app.editor

import android.content.Context
import android.os.Looper
import androidx.test.core.app.ApplicationProvider
import java.awt.image.BufferedImage
import java.io.ByteArrayOutputStream
import java.time.Duration
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import javax.imageio.ImageIO
import kotlinx.coroutines.DelicateCoroutinesApi
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.GlobalScope
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.labely.app.LabelyApplication
import org.labely.app.SIM_ADDRESS
import org.labely.app.engine.AskedVariable
import org.labely.app.engine.Paper
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/**
 * The editor's and the printer screen's logic on the real engine (built for the host, loaded
 * through JNA) and the B21 Pro simulator, as in `LabelyFunctionsTest`.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class EditorStateTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val app get() = (context as LabelyApplication).state

    private val csv = "Name;Price;EAN\nApple;649;5998001234561\nPear;899;5998001234562\nBanana;749;5998001234563\n"

    // ---- saving ----

    @Test
    fun rapidFirstEditsSaveOneFile() {
        val before = labelFiles()
        val ed = editor()
        assertNull(ed.doc!!.path)
        onMain { listOf(ed.addText("a"), ed.addText("b"), ed.addText("c")).joinAll() }
        assertEquals(3, ed.doc!!.elements.size)
        assertTrue(ed.saved)
        val path = ed.doc!!.path!!
        assertEquals(setOf(path), labelFiles() - before)
        assertEquals(listOf(path), app.recents.map { it.path }.filter { it !in before })
    }

    @Test
    fun newLabelPathsNeverRepeat() {
        assertEquals(2000, List(2000) { app.newDocPath() }.toSet().size)
    }

    private fun labelFiles() = app.labelsDir.listFiles().orEmpty().map { it.path }.filter { it.endsWith(".labely") }.toSet()

    // ---- data merge ----

    @Test
    fun attachContactsAndVcardFiles() {
        val ed = editor()
        val picked = listOf(
            PickedContact("Ada Lovelace", street = "12 Sample Street", postcode = "N1 1AA", city = "London"),
            PickedContact("Bob", organisation = "Example, Ltd"),
        )
        onMain { ed.attachContactsNow(picked, "Contacts") }
        assertEquals(DataInfo(null, listOf("name", "organisation", "street", "postcode", "city", "region", "country", "phone", "email"), 2), ed.data)
        assertEquals("Contacts", ed.sourceName)
        assertFalse(ed.canReread)
        assertEquals(listOf("Ada Lovelace", "", "12 Sample Street", "N1 1AA", "London"), ed.rows.first())
        assertEquals(listOf("Bob", "Example, Ltd"), ed.rows[1])

        val vcf = "BEGIN:VCARD\nVERSION:3.0\nFN:Cy\nEND:VCARD\n"
        onMain { ed.attachDataNow("friends.vcf", vcf.toByteArray()) }
        assertEquals(1, ed.data?.rowCount)
        assertEquals("friends.vcf", ed.sourceName)
    }

    @Test
    fun attachCsvShowsItsRecords() {
        val ed = editor()
        assertNull(ed.data)
        val plain = ed.preview
        onMain { ed.attachDataNow("products.csv", csv.toByteArray()) }
        assertEquals(DataInfo(null, listOf("Name", "Price", "EAN"), 3), ed.data)
        assertEquals("products.csv", ed.sourceName)
        assertEquals(listOf("Apple", "649", "5998001234561"), ed.rows.first())
        assertEquals(1, ed.record)
        assertNotSame(plain, ed.preview)

        val first = ed.preview
        onMain { ed.showRecord(2).join() }
        assertEquals(2, ed.record)
        assertNotSame(first, ed.preview)
        assertEquals("899", ed.value("Price"))
        onMain { ed.showRecord(99).join() }
        assertEquals(3, ed.record)
        onMain { ed.showRecord(0).join() }
        assertEquals(1, ed.record)

        onMain { ed.detachData().join() }
        assertNull(ed.data)
        assertEquals(0, ed.recordCount)
        assertTrue(ed.rows.isEmpty())
    }

    @Test
    fun rowsAreReadInPages() {
        val ed = editor()
        val big = "n\n" + (1..120).joinToString("\n")
        onMain { ed.attachDataNow("big.csv", big.toByteArray()) }
        assertEquals(120, ed.recordCount)
        assertEquals(EditorState.PAGE, ed.rows.size)
        onMain { ed.loadMoreRows().join() }
        assertEquals(100, ed.rows.size)
        onMain { ed.loadMoreRows().join() }
        onMain { ed.loadMoreRows().join() }
        assertEquals(120, ed.rows.size)
        assertEquals(listOf("120"), ed.rows.last())
    }

    @Test
    fun attachSpreadsheetGoesThroughTheDataDir() {
        val ed = editor()
        onMain { ed.attachDataNow("products.xlsx", xlsx(listOf(listOf("Name", "Price"), listOf("Apple", "649"), listOf("Pear", "899")))) }
        assertEquals(DataInfo("products.xlsx", listOf("Name", "Price"), 2), ed.data)
        assertEquals("products.xlsx", ed.sourceName)
        assertEquals(listOf("Pear", "899"), ed.rows[1])
        // The copy is only needed while the engine reads it.
        assertTrue(app.importsDir.listFiles().orEmpty().isEmpty())
    }

    @Test
    fun bindingIsTheColumnInTheElementsString() {
        val ed = editor()
        onMain {
            ed.attachDataNow("products.csv", csv.toByteArray())
            ed.addText("Text").join()
        }
        val id = ed.selectedId!!
        assertNull(ed.boundColumn(ed.selected!!))
        assertEquals(0, ed.boundCount)

        onMain { ed.bind(id, "Name").join() }
        assertEquals("{{Name}}", ed.selected!!.text)
        assertEquals("Name", ed.boundColumn(ed.selected!!))
        assertEquals(1, ed.boundCount)

        onMain {
            ed.showRecord(2).join()
            ed.unbind(ed.selected!!)!!.join()
        }
        assertEquals("Pear", ed.selected!!.text)
        assertNull(ed.boundColumn(ed.selected!!))
    }

    // ---- export ----

    @Test
    fun exportWritesNamedFilesIntoTheExportsDir() {
        val ed = editor()
        val name = ed.doc!!.name
        val png = onMain { ed.export(ExportFormat.Png, 300, all = false) }.single()
        assertEquals(java.io.File(app.exportsDir, "$name.png"), png)
        assertTrue(png.readBytes().take(4) == listOf<Byte>(0x89.toByte(), 'P'.code.toByte(), 'N'.code.toByte(), 'G'.code.toByte()))

        val pdf = onMain { ed.export(ExportFormat.Pdf, 203, all = true) }.single()
        assertEquals("$name.pdf", pdf.name)
        assertTrue(pdf.readText(Charsets.ISO_8859_1).startsWith("%PDF"))
        // The folder is emptied before each export.
        assertEquals(listOf("$name.pdf"), app.exportsDir.list()!!.toList())
        // What the system picker's answer saves, whatever else is in the folder (#286).
        java.io.File(app.exportsDir, "0.pdf").writeText("x")
        assertEquals(listOf(pdf), ed.exported)
    }

    @Test
    fun exportOfAllRecordsIsOnePngEachOrOnePdf() {
        val ed = editor()
        val name = ed.doc!!.name
        onMain {
            ed.attachDataNow("products.csv", csv.toByteArray())
            ed.addText("Text").join()
            ed.bind(ed.selectedId!!, "Name").join()
            ed.showRecord(2).join()
        }
        val all = onMain { ed.export(ExportFormat.Png, 203, all = true) }
        assertEquals(listOf("$name-1.png", "$name-2.png", "$name-3.png"), all.map { it.name })
        assertTrue(all.all { it.isFile })
        val second = all[1].readBytes()
        assertFalse(all[0].readBytes().contentEquals(second))

        // Current = the previewed record.
        val current = onMain { ed.export(ExportFormat.Png, 203, all = false) }.single()
        assertEquals("$name.png", current.name)
        assertTrue(current.readBytes().contentEquals(second))

        val one = onMain { ed.export(ExportFormat.Pdf, 203, all = false) }.single().length()
        val three = onMain { ed.export(ExportFormat.Pdf, 203, all = true) }.single().length()
        assertTrue("one page $one, three pages $three", three > one)
    }

    @Test
    fun sheetOptionsAreTheSheetOfExportPdf() {
        // What is automatic is left to the engine.
        val plain = SheetOptions().params()
        assertEquals(setOf("page", "gap_x_mm", "gap_y_mm", "start"), plain.keys().asSequence().toSet())
        assertEquals("a4", plain.getString("page"))
        assertEquals(1, plain.getInt("start"))
        val custom = SheetOptions(SheetPage.Custom, 100.0, 150.0, rows = 4, columns = 2, centred = false, marginTopMm = 5.0, marginLeftMm = 7.5, gapXMm = 2.0, start = 3)
        val p = custom.params()
        assertEquals(
            setOf("page", "page_width_mm", "page_height_mm", "rows", "columns", "margin_top_mm", "margin_left_mm", "gap_x_mm", "gap_y_mm", "start"),
            p.keys().asSequence().toSet(),
        )
        assertEquals("custom", p.getString("page"))
        assertEquals(7.5, p.getDouble("margin_left_mm"), 0.0)
        assertEquals(3, p.getInt("start"))
        assertEquals("letter", SheetOptions(SheetPage.Letter).params().getString("page"))
        assertEquals(custom, SheetOptions.fromList(custom.toList()))
    }

    @Test
    fun exportOnASheetPutsTheRecordsOnOnePage() {
        val ed = editor()
        onMain { ed.attachDataNow("products.csv", csv.toByteArray()) }
        fun pages(f: java.io.File) = Regex("/Count (\\d+)").find(f.readText(Charsets.ISO_8859_1))!!.groupValues[1].toInt()
        assertEquals(3, pages(onMain { ed.export(ExportFormat.Pdf, 203, all = true) }.single()))
        val sheet = onMain { ed.export(ExportFormat.Pdf, 203, all = true, sheet = SheetOptions()) }.single()
        assertEquals(1, pages(sheet))
        val text = sheet.readText(Charsets.ISO_8859_1)
        assertTrue(text.contains("/MediaBox [0 0 595.276 841.890]"))
        assertEquals(3, Regex("/Subtype /Image").findAll(text).count())
        // From the last cell of a sheet of two, three labels need a second sheet.
        val l = ed.doc!!.label
        val two = SheetOptions(SheetPage.Custom, l.widthMm * 2, l.heightMm, start = 2)
        assertEquals(2, pages(onMain { ed.export(ExportFormat.Pdf, 203, all = true, sheet = two) }.single()))
        // A grid larger than the page is the engine's error.
        val e = runCatching { onMain { ed.export(ExportFormat.Pdf, 203, all = true, sheet = SheetOptions(columns = 100)) } }.exceptionOrNull()
        assertTrue("$e", e != null)
    }

    // ---- resize ----

    @Test
    fun resizeIsOneCommandAndOneUndoStep() {
        val ed = editor()
        onMain { ed.addRect().join() }
        val before = ed.selected!!.frame
        val after = before.resized(Handle.TopLeft, 2.0, 1.0)
        onMain { ed.resize(ed.selectedId!!, after).join() }
        assertEquals(after, ed.selected!!.frame)
        assertEquals(Frame(before.xMm + 2, before.yMm + 1, before.widthMm - 2, before.heightMm - 1), after)
        onMain { ed.undo().join() }
        assertEquals(before, ed.doc!!.elements.single().frame)
    }

    @Test
    fun handlesFollowTheElement() {
        val ed = editor()
        onMain { ed.addRect().join() }
        assertEquals(8, Handle.of(ed.selected!!).size)
        onMain { ed.setProps(ed.selectedId!!, "rotation_deg" to 30).join() }
        // A rotated element is resized along its own axes.
        assertEquals(8, Handle.of(ed.selected!!).size)
        onMain { ed.addLine().join() }
        assertEquals(listOf(Handle.Left, Handle.Right), Handle.of(ed.selected!!))
        onMain { ed.exec("element.lock", "ids" to org.json.JSONArray(listOf(ed.selectedId!!))).join() }
        assertTrue(Handle.of(ed.selected!!).isEmpty())
    }

    // ---- barcodes ----

    @Test
    fun insertingACodeOpensItsSheet() {
        val ed = editor()
        onMain { ed.addBarcode().join() }
        assertEquals("barcode", ed.selected!!.type)
        assertEquals(ed.selectedId, ed.codeSheet)
    }

    @Test
    fun aValueTheEngineCannotEncodeIsNotApplied() {
        val ed = editor()
        onMain { ed.addBarcode().join() }
        val e = ed.selected!!
        val bad = onMain { ed.applyCode(e, "ean13", "12AB") }
        assertNotNull(bad.error)
        // The issue's detail, not its "element N cannot be encoded: …" sentence.
        assertFalse(bad.error, bad.error!!.contains("cannot be encoded"))
        assertEquals(e.data, ed.selected!!.data)
        assertEquals("code128", ed.selected!!.symbology)

        val good = onMain { ed.applyCode(e, "ean13", "5901234123457") }
        assertEquals(CodeCheck(null, 7), good)
        assertEquals("ean13", ed.selected!!.symbology)
        assertEquals("5901234123457", ed.selected!!.data)

        // One undo step back to the value from before.
        onMain { ed.undo().join() }
        assertEquals(e.data, ed.doc!!.elements.single().data)

        onMain { ed.setProps(e.id, "human_readable" to "above").join() }
        assertEquals("above", ed.doc!!.elements.single().humanReadable)
    }

    @Test
    fun aQrCodeSwitchesAmongTwoDimensionalSymbologies() {
        val ed = editor()
        onMain { ed.addQr().join() }
        val e = ed.selected!!
        assertEquals("qr", e.symbology)
        for ((id, _) in SYMBOLOGIES_2D) {
            val data = if (id.startsWith("gs1_")) "(01)09501101530003" else "LABELY-42"
            assertNull(id, onMain { ed.applyCode(ed.selected!!, id, data) }.error)
            assertEquals(id, ed.selected!!.symbology)
        }
    }

    @Test
    fun qrContentReadsAndBuildsThroughTheEngine() {
        val ed = editor()
        val read = onMain { ed.readQr("WIFI:S:Home;T:SAE;P:secret123;;") }
        assertEquals(QrContent("wifi", mapOf("ssid" to "Home", "password" to "secret123")), read.content)
        assertFalse(read.exact)

        val wifi = QrContent("wifi", mapOf("ssid" to "Café;1", "password" to "pw"), hidden = true)
        val built = onMain { ed.buildQr(wifi) }
        assertEquals("WIFI:T:WPA;S:Café\\;1;P:pw;H:true;;", built.data)
        assertEquals(listOf(QrProblem("password", "password_length")), built.problems)
        assertFalse(built.problems.single().error)
        val back = onMain { ed.readQr(built.data) }
        assertEquals(wifi, back.content)
        assertTrue(back.exact)

        val mail = onMain { ed.buildQr(QrContent("email", mapOf("email" to "nope"))) }
        assertTrue(mail.problems.single().error)
        assertEquals(listOf("name", "organisation", "phone", "email", "address"), QrContent("contact").shown)
        assertEquals(listOf("ssid"), QrContent("wifi", security = "nopass").shown)

        onMain { ed.addQr().join() }
        assertNull(onMain { ed.applyCode(ed.selected!!, "qr", built.data) }.error)
        assertEquals(built.data, ed.selected!!.data)
    }

    @Test
    fun gs1DataIsCheckedPerAi() {
        val ed = editor()
        onMain { ed.addBarcode().join() }
        // The engine names the AI and the rule; the value is not applied.
        val check = onMain { ed.applyCode(ed.selected!!, "gs1_128", "(01)09501101530004") }
        assertEquals("AI (01) check digit should be 3, not 4", check.error)
        assertNull(onMain { ed.applyCode(ed.selected!!, "gs1_128", "(01)09501101530003(10)LOT7") }.error)
        assertEquals("(01)09501101530003(10)LOT7", ed.selected!!.data)
    }

    @Test
    fun everyListedBarcodeSymbologyIsOneOfTheEngines() {
        val ed = editor()
        onMain { ed.addBarcode().join() }
        val samples = mapOf(
            "ean13" to "5901234123457", "ean8" to "96385074", "upc_a" to "036000291452", "upc_e" to "01234565",
            "itf" to "12345678", "gs1_128" to "(01)09501101530003", "code128_c" to "123456", "codabar" to "A1234B",
            "itf14" to "1540014128876", "msi" to "1234567", "msi_1010" to "1234567", "msi_plain" to "1234567",
        )
        for ((id, _) in SYMBOLOGIES_1D) {
            assertNull(id, onMain { ed.applyCode(ed.selected!!, id, samples[id] ?: "ABC-123") }.error)
            assertEquals(id, ed.selected!!.symbology)
        }
    }

    // ---- images ----

    private fun picture(width: Int) =
        ByteArrayOutputStream().also { ImageIO.write(BufferedImage(width, 10, BufferedImage.TYPE_INT_RGB), "png", it) }.toByteArray()

    @Test
    fun picturesAreLoadedOneByOneAndLeaveNoCopies() {
        val ed = editor()
        // Each one is on disk before the next is loaded.
        val onDisk = ArrayList<Int>()
        fun load(i: Int): suspend () -> PickedImage = {
            onDisk += app.importsDir.walk().count { it.isFile }
            PickedImage(picture(10 + i), "image/png", 10 + i, 10)
        }
        onMain { ed.attachImages(List(3, ::load)).join() }
        assertEquals(listOf(0, 1, 2), onDisk)
        assertEquals(3, ed.recordCount)
        assertEquals(listOf("001-image-1.png", "002-image-2.png", "003-image-3.png"), ed.rows.map { it[1] })
        assertNoImports()

        // One that cannot be read: nothing is attached, the copies go and the reason is shown.
        app.message = null
        onMain { ed.attachImages(listOf(load(5), { error("unreadable picture") })).join() }
        assertNotNull(app.message)
        assertEquals(3, ed.recordCount)
        assertNoImports()
    }

    @Test
    fun anImageIsPlacedWithItsAspectRatio() {
        val ed = editor()
        val png = ByteArrayOutputStream().also { ImageIO.write(BufferedImage(200, 100, BufferedImage.TYPE_INT_RGB), "png", it) }.toByteArray()
        onMain { ed.addImage(png, "image/png", 200, 100).join() }
        val e = ed.selected!!
        assertEquals("image", e.type)
        assertEquals(Frame(1.0, 3.0, 48.0, 24.0), e.frame)
        assertNoImports()
        assertEquals(emptyList<FoundCode>(), onMain { ed.decode(png) })
        assertNoImports()
        onMain { ed.setProps(e.id, "dither" to "threshold", "threshold" to 100, "invert" to true).join() }
        val changed = ed.selected!!
        assertEquals("threshold", changed.dither)
        assertEquals(100, changed.threshold)
        assertTrue(changed.invert)
        for (d in DITHERS) onMain { ed.setProps(e.id, "dither" to d).join() }
        assertEquals(DITHERS.last(), ed.selected!!.dither)
    }

    // ---- printing and printer settings on the simulator ----

    @Test
    fun printsTheCurrentRecordOrAll() {
        val ed = editor()
        onMain {
            app.connectNow(SIM_ADDRESS)
            ed.attachDataNow("products.csv", csv.toByteArray())
        }
        ed.print(1, null, all = true)
        onMain { while (ed.progress?.finished != true) delay(10) }
        assertEquals("done", ed.progress!!.state)
        assertEquals(3, ed.progress!!.done)

        ed.print(2, null, all = false)
        onMain { while (ed.progress?.finished != true) delay(10) }
        assertEquals("done", ed.progress!!.state)
        assertEquals(2, ed.progress!!.done)
    }

    /** Issue #275: the print it replaces must not show its cancellation as this print's failure. */
    @Test
    fun aReplacedPrintLeavesTheNewProgressAlone() {
        val ed = editor()
        onMain {
            app.connectNow(SIM_ADDRESS)
            app.engine.call("job.pause")
        }
        val seen = mutableListOf<PrintProgress?>()
        onMain {
            // Replaced while its job is being submitted. The renders run between the two submits
            // and show the progress after the first one has ended.
            ed.print(1, null)
            val renders = List(10) {
                app.scope.launch {
                    app.engine.render(203, ed.docId)
                    seen += ed.progress
                }
            }
            ed.print(2, null)
            renders.joinAll()
        }
        assertTrue(seen.toString(), seen.all { it?.state == "queued" && it.total == 2 })
        onMain {
            app.engine.call("job.resume")
            while (ed.progress?.finished != true) delay(10)
        }
        assertEquals("done", ed.progress!!.state)
        assertEquals(2, ed.progress!!.done)
    }

    /** Issue #275: a caller cancelled at any moment, such as a list row, leaves no document open. */
    @Test
    fun aCancelledThumbnailClosesItsDocument() {
        suspend fun open() = app.engine.call("doc.list").getJSONArray("docs").length()
        onMain {
            for (wait in 0L..20L) {
                // No such icon, so no thumbnail is kept and each turn opens a document.
                val job = app.scope.launch { app.iconThumb("none-$wait") }
                delay(wait)
                job.cancel()
                job.join()
            }
            // The template thumbnails of the app's start come and go; a leaked document stays.
            while (open() > 0) delay(10)
        }
    }

    /** Issue #212: the answers of the print sheet are job parameters, not document edits. */
    @Test
    fun askedVariablesGoToThePreviewAndTheJobOnly() {
        val ed = editor()
        onMain {
            ed.addText("{{lot}}").join()
            ed.exec("variable.set", "name" to "lot", "value" to "A", "ask_at_print" to true, "prompt" to "Lot number").join()
            ed.exec("variable.set", "name" to "who", "value" to "", "ask_at_print" to true).join()
            ed.setVariable("plain", "x").join()
        }
        assertEquals(listOf(AskedVariable("lot", "Lot number", "A"), AskedVariable("who", "who", "")), ed.doc!!.asked)
        suspend fun png(variables: Map<String, String>?) =
            app.engine.call("render.preview", "doc_id" to ed.docId, "variables" to variables?.let { org.json.JSONObject(it) }).getString("png_base64")
        val own = onMain { png(null) }
        val canUndo = ed.doc!!.canUndo
        val variables = ed.doc!!.variables

        val shown = ed.preview
        onMain { ed.answer("lot", "L-42").join() }
        assertNotSame(shown, ed.preview)
        // Only what the document asks for goes into the job.
        onMain { ed.answer("plain", "y").join() }
        assertEquals(mapOf("lot" to "L-42"), ed.jobVariables())
        assertTrue(onMain { png(ed.jobVariables()) } != own)

        onMain { app.connectNow(SIM_ADDRESS) }
        ed.print(PrintOptions(variables = ed.jobVariables()))
        onMain { while (ed.progress?.finished != true) delay(10) }
        assertEquals("done", ed.progress!!.state)

        onMain {
            ed.clearAnswers()?.join()
            ed.refresh()
        }
        assertTrue(ed.jobVariables().isEmpty())
        assertEquals(variables, ed.doc!!.variables)
        assertEquals(canUndo, ed.doc!!.canUndo)
        assertEquals(own, onMain { png(null) })
    }

    /** Issue #222: a label opened for printing takes answers and prints without being edited. */
    @Test
    fun openForPrintingPrintsWithoutEditing() {
        val made = editor()
        onMain {
            made.addText("{{lot}}").join()
            made.exec("variable.set", "name" to "lot", "value" to "", "ask_at_print" to true, "prompt" to "Lot number").join()
        }
        val path = made.doc!!.path!!
        val bytes = java.io.File(path).readBytes()
        val recent = app.recents.first { it.path == path }

        onMain { app.openForPrinting(recent).join() }
        val ed = app.editor!!
        assertNotSame(made, ed)
        assertTrue(ed.operator)
        assertEquals(listOf("lot"), ed.doc!!.asked.map { it.name })
        val shown = ed.preview
        onMain { ed.answer("lot", "L-7").join() }
        assertNotSame(shown, ed.preview)
        onMain { app.connectNow(SIM_ADDRESS) }
        ed.print(PrintOptions(variables = ed.jobVariables()))
        onMain { while (ed.progress?.finished != true) delay(10) }
        assertEquals("done", ed.progress!!.state)
        // The answers never reach the document or its file.
        assertTrue(ed.saved)
        assertFalse(ed.doc!!.canUndo)
        assertEquals("", ed.doc!!.variables["lot"])
        assertTrue(bytes.contentEquals(java.io.File(path).readBytes()))

        onMain { ed.editTemplate()?.join() }
        assertFalse(ed.operator)
        assertTrue(ed.jobVariables().isEmpty())
    }

    /** Issue #260: automatic paper takes each roll once, so a size the user picks stays. */
    @Test
    fun aRollIsAppliedByItselfOnlyOnce() = withLinkedRoll { _ ->
        val ed = editor()
        onMain {
            ed.setLabel(40.0, 20.0, "gap").join()
            ed.detectPaper().join()
        }
        assertEquals(50.0, ed.doc!!.label.widthMm, 0.01)
        assertEquals(30.0, ed.doc!!.label.heightMm, 0.01)
        assertEquals(true, app.detected?.matchesLabel)

        onMain {
            ed.setLabel(40.0, 20.0, "gap").join()
            ed.detectPaper().join()
        }
        assertEquals(40.0, ed.doc!!.label.widthMm, 0.01)
        assertEquals(20.0, ed.doc!!.label.heightMm, 0.01)
        // The mismatch is still shown.
        assertEquals(false, app.detected?.matchesLabel)
    }

    /** Issue #260: a roll that fitted from the start does not undo the first resize either. */
    @Test
    fun aRollThatAlreadyFitsDoesNotRevertAResize() = withLinkedRoll { paper ->
        val ed = editor()
        onMain {
            ed.applyPaper(paper.id).join()
            ed.detectPaper().join()
        }
        assertEquals(true, app.detected?.matchesLabel)
        onMain {
            ed.setLabel(40.0, 20.0, "gap").join()
            ed.detectPaper().join()
        }
        assertEquals(40.0, ed.doc!!.label.widthMm, 0.01)
        assertEquals(20.0, ed.doc!!.label.heightMm, 0.01)
    }

    /** Run [block] with the simulator's roll linked to a 50 × 30 mm paper and automatic paper on. */
    private fun withLinkedRoll(block: (Paper) -> Unit) {
        val auto = app.autoApplyPaper
        val barcode = onMain {
            app.connectNow(SIM_ADDRESS)
            app.detectPaper()!!.barcode!!
        }
        try {
            val paper = onMain {
                Paper.list(app.engine.call("paper.list", "query" to "50x30")).first().also {
                    app.engine.call("paper.link", "barcode" to barcode, "id" to it.id)
                }
            }
            app.autoApplyPaper = true
            block(paper)
        } finally {
            app.autoApplyPaper = auto
            onMain { app.engine.call("paper.unlink", "barcode" to barcode) }
        }
    }

    @Test
    fun printerSettingsAreReadAndWritten() {
        onMain {
            app.connectNow(SIM_ADDRESS)
            app.loadSettings()
        }
        val s = app.printerSettings!!
        assertNotNull(s.autoOffLevel)
        assertNotNull(s.soundPower)
        assertNotNull(s.soundBluetooth)

        val level = if (s.autoOffLevel == 4) 1 else 4
        onMain { app.setSettingsNow("auto_off_level" to level, "sound_power" to !s.soundPower!!) }
        assertEquals(s.copy(autoOffLevel = level, soundPower = !s.soundPower!!), app.printerSettings)
        onMain { app.setSettings("sound_bluetooth" to !s.soundBluetooth!!).join() }
        // Read back from the printer, not only remembered.
        onMain { app.loadSettings() }
        assertEquals(s.copy(autoOffLevel = level, soundPower = !s.soundPower!!, soundBluetooth = !s.soundBluetooth!!), app.printerSettings)
    }

    // ---- PDF import (#217) ----

    @Test
    fun aPdfPageBecomesAnImageCroppedAndFittedToTheLabel() {
        // A two-page PDF from the export: one 50 × 30 mm page per record.
        val ed = editor()
        onMain {
            ed.attachDataNow("products.csv", "Name\nApple\nPear\n".toByteArray())
            ed.addText("Text").join()
        }
        val file = onMain { ed.export(ExportFormat.Pdf, 203, all = true) }.single()
        val pdf = onMain { ed.openPdf { it.write(file.readBytes()) } }
        assertEquals(1, pdf.shown.page)

        val page = onMain { ed.pdfPage(pdf.file, 2) }
        assertEquals(2, page.pages)
        assertEquals(2, page.page)
        assertEquals(50.0, page.widthMm, 0.01)
        assertEquals(30.0, page.heightMm, 0.01)
        assertEquals(PDF_PREVIEW_PX, page.image.width)

        // The left half of page 2: 25 × 30 mm, centred on the 50 × 30 mm label.
        val before = ed.doc!!.elements.size
        onMain {
            // The sheet closes at once; the copy goes when the import has read it.
            pdf.reading = ed.addPdfPage(pdf.file, 2, PageCrop(0.0, 0.0, 0.5, 1.0))
            pdf.discard(app.scope).join()
        }
        assertNoImports()
        val image = ed.selected!!
        assertEquals(before + 1, ed.doc!!.elements.size)
        assertEquals("image", image.type)
        assertEquals(25.0, image.widthMm, 0.01)
        assertEquals(30.0, image.heightMm, 0.01)
        assertEquals(12.5, image.xMm, 0.01)
        assertEquals("threshold", image.dither)

        // A file that is not a PDF is reported, and nothing is added.
        app.message = null
        onMain { app.report { ed.openPdf { it.write("nope".toByteArray()) } } }
        assertNotNull(app.message)
        assertEquals(before + 1, ed.doc!!.elements.size)
        assertNoImports()

        // Nor does a copy that breaks off leave anything.
        onMain {
            app.report {
                ed.openPdf {
                    it.write(1)
                    error("gone")
                }
            }
        }
        assertNoImports()
    }

    /** The copies of picked files are only needed while the engine reads them (#277). */
    private fun assertNoImports() = assertEquals(emptyList<String>(), app.importsDir.list().orEmpty().toList())

    // ---- helpers ----

    /** A new 50 × 30 mm label, open in the editor. */
    // ---- share links (ADR-0057) ----

    @Test
    fun aShareLinkOpensAsANewSavedLabel() {
        val ed = editor()
        onMain { ed.setLabelProps("name" to "Shared").join() }
        val link = onMain { ed.shareLink(qr = true) }
        val url = link.url!!
        assertTrue(url, isShareLink(url))
        assertTrue(link.fitsQr)
        assertTrue(link.qrPng!!.size > 8)
        assertEquals(url.length, link.bytes)

        onMain { app.openLink(url).join() }
        val opened = app.editor!!
        assertNotSame(ed, opened)
        assertEquals("Shared", opened.doc?.name)
        assertEquals(ed.doc?.label, opened.doc?.label)
        val path = opened.doc?.path
        assertNotNull("saved as a new file", path)
        assertTrue(path != ed.doc?.path)

        // A damaged link leaves the open label and says why.
        app.message = null
        onMain { app.openLink("labely://open#v1.AAAA").join() }
        assertEquals(opened, app.editor)
        assertNotNull(app.message)
    }

    @Test
    fun shareLinksAreToldApart() {
        assertTrue(isShareLink("labely://open#v1.abc"))
        assertTrue(isShareLink(" LABELY://Open#v1.abc "))
        assertFalse(isShareLink("labely://open"))
        assertFalse(isShareLink("https://example.com/#v1.abc"))
        assertFalse(isShareLink(null))
    }

    private fun editor(): EditorState {
        onMain { app.newLabel(50.0, 30.0).join() }
        return app.editor!!
    }

    /** A minimal workbook with one sheet of inline strings. */
    private fun xlsx(rows: List<List<String>>): ByteArray {
        val sheet = rows.joinToString("") { r -> "<row>" + r.joinToString("") { """<c t="inlineStr"><is><t>$it</t></is></c>""" } + "</row>" }
        val parts = mapOf(
            "[Content_Types].xml" to """<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>""",
            "_rels/.rels" to """<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>""",
            "xl/workbook.xml" to """<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>""",
            "xl/_rels/workbook.xml.rels" to """<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>""",
            "xl/worksheets/sheet1.xml" to """<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>$sheet</sheetData></worksheet>""",
        )
        val out = ByteArrayOutputStream()
        ZipOutputStream(out).use { zip ->
            for ((name, xml) in parts) {
                zip.putNextEntry(ZipEntry(name))
                zip.write("""<?xml version="1.0" encoding="UTF-8" standalone="yes"?>$xml""".toByteArray())
                zip.closeEntry()
            }
        }
        return out.toByteArray()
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
