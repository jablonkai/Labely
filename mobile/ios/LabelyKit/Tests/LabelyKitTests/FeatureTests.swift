import CoreGraphics
import Foundation
import Observation
import Testing

@testable import LabelyKit

/// Every print progress an editor shows.
@MainActor
private final class ProgressLog {
    private(set) var seen: [PrintProgress] = []
    private let ed: EditorState

    init(_ ed: EditorState) {
        self.ed = ed
        watch()
    }

    private func watch() {
        withObservationTracking { _ = ed.progress } onChange: {
            Task { @MainActor in
                if let p = self.ed.progress { self.seen.append(p) }
                self.watch()
            }
        }
    }
}

/// The further element kinds, tables, serials, papers, templates, the queue and the history
/// against the real engine and the `sim:` printer.
@MainActor
struct FeatureTests {
    let dir: URL
    let app: AppState

    init() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("labelykit-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let defaults = try #require(UserDefaults(suiteName: "labelykit-\(UUID().uuidString)"))
        app = AppState(engine: Engine(dataDir: dir.path, ble: nil), labelsDir: dir.appendingPathComponent("labels"), defaults: defaults, debug: true)
    }

    private func editor(_ w: Double = 50, _ h: Double = 30) async throws -> EditorState {
        await app.newLabel(widthMm: w, heightMm: h).value
        return try #require(app.editor)
    }

    @Test func insertsTablesIconsBordersAndBoundTexts() async throws {
        let ed = try await editor()
        await ed.addTable(rows: 2, columns: 3).value
        let table = try #require(ed.selected)
        var info = try #require(TableInfo.of(table))
        #expect(info.rows == 2 && info.columns == 3)

        await ed.tableEdit(table.id, ["op": "set_cell", "row": 0, "col": 1, "text": "Hi", "bold": true, "align": "left", "invert": true]).value
        await ed.tableEdit(table.id, ["op": "insert_row", "at": 2]).value
        await ed.tableEdit(table.id, ["op": "merge", "row": 0, "col": 0, "rows": 1, "cols": 2]).value
        await ed.tableEdit(table.id, ["op": "resize_column", "at": 2, "width": 2.0]).value
        info = try #require(ed.selected.flatMap(TableInfo.of))
        #expect(info.rows == 3 && info.cell(0, 1).text == "Hi" && info.cell(0, 1).bold && info.cell(0, 1).invert)
        #expect(info.merge(at: 0, 1) != nil && info.isCovered(0, 1) && !info.isCovered(0, 0) && info.columnWidths[2] == 2)
        await ed.tableEdit(table.id, ["op": "split", "row": 0, "col": 0]).value
        await ed.tableEdit(table.id, ["op": "delete_column", "at": 0]).value
        await ed.tableEdit(table.id, ["op": "clear"]).value
        info = try #require(ed.selected.flatMap(TableInfo.of))
        #expect(info.merges.isEmpty && info.columns == 2 && info.cell(0, 0).text.isEmpty)

        await app.loadIcons()
        let icon = try #require(app.icons.first)
        await app.loadIconThumbs(category: icon.category)
        #expect(app.iconThumbs[icon.name]?.width == 60)
        await ed.addIcon(icon.name).value
        #expect(ed.selected?.type == "icon" && ed.selected?.iconName == icon.name)

        for style in BorderStyles.all {
            await ed.addBorder(style).value
            #expect(ed.selected?.borderStyle == style && ed.selected?.widthMm == 50)
        }

        await ed.addBoundText(BoundText.serial).value
        #expect(ed.selected?.text == "{{serial}}" && ed.serials.map(\.name) == ["serial"])
        await ed.setSerial(Serial(name: "serial", start: 7, step: 2, digits: 3, prefix: "A", suffix: "!")).value
        #expect(ed.serials.first == Serial(name: "serial", start: 7, step: 2, digits: 3, prefix: "A", suffix: "!"))
        #expect(ed.freeSerialName == "serial2")
        await ed.setSerial(Serial(name: "serial", start: 2, digits: 3, kind: .alphaUpper, restart: .record)).value
        #expect(ed.serials.first == Serial(name: "serial", start: 2, kind: .alphaUpper, restart: .record))
        #expect(ed.serials.first?.value(0) == "B" && app.message == nil)
        await ed.addBoundText(BoundText.date).value
        #expect(ed.selected?.text == BoundText.date)
        await ed.removeSerial("serial").value
        #expect(ed.serials.isEmpty && app.message == nil)
    }

    @Test func textShapeAndImagePropertiesRoundTrip() async throws {
        let ed = try await editor()
        await app.loadFonts()
        #expect(app.fonts.contains("Noto Sans"))
        await ed.addText("Hello world").value
        let t = try #require(ed.selected)
        await ed.setProps(t.id, [
            "italic": true, "underline": true, "align": "justify", "valign": "middle", "fit": "fill", "line_spacing": 1.5,
            "letter_spacing_mm": 0.2, "wrap": false, "invert": true, "direction": "vertical", "max_length_mm": 30.0,
            "spans": .array(TextSpans.applying([], range: 0..<5) { $0.bold = true }.map(\.json)),
        ]).value
        let e = try #require(ed.selected)
        #expect(e.italic && e.underline && e.align == "justify" && e.valign == "middle" && e.fit == "fill")
        #expect(e.lineSpacing == 1.5 && e.letterSpacingMm == 0.2 && !e.wrap && e.invert && e.direction == "vertical" && e.maxLengthMm == 30)
        #expect(TextSpans.of(e) == [TextSpan(start: 0, end: 5, bold: true)])

        await ed.addLine().value
        let line = try #require(ed.selected)
        await ed.setProps(line.id, ["dash_mm": .array(LineStyle.dashed.dash(strokeMm: 0.4)!.map { JSON($0) })]).value
        #expect(LineStyle.of(ed.selected?.dashMm) == .dashed)
        await ed.setProps(line.id, .object(["dash_mm": .null])).value
        #expect(LineStyle.of(ed.selected?.dashMm) == .solid && LineStyle.of(LineStyle.dotted.dash(strokeMm: 0.3)) == .dotted)

        await ed.addRect().value
        let rect = try #require(ed.selected)
        await ed.setProps(rect.id, ["fill": true, "corner_radius_mm": 2.0, "stroke_mm": 1.0]).value
        #expect(ed.selected?.fill == true && ed.selected?.cornerRadiusMm == 2 && ed.selected?.strokeMm == 1)

        await ed.addBarcode().value
        let barcode = try #require(ed.selected)
        await ed.setProps(barcode.id, ["text_size_pt": 6.0]).value
        #expect(ed.selected?.textSizePt == 6)
        await ed.addQr().value
        let qr = try #require(ed.selected)
        await ed.setProps(qr.id, ["ecc": "H"]).value
        #expect(ed.selected?.ecc == "H" && app.message == nil)
    }

    /// Issue #214: the label settings fit the length to the content on continuous paper.
    @Test func labelLengthFollowsTheContentOnContinuousPaper() async throws {
        let ed = try await editor()
        #expect(ed.doc?.label.fit == nil)
        await ed.addRect().value
        let fixed = try await app.engine.preview(dpi: 203, docId: ed.docId, record: nil)
        // Die-cut labels have a fixed length: the engine refuses, and nothing changes.
        await ed.setLabelProps(["fit_length": true]).value
        #expect(ed.doc?.label.fit == nil)
        app.message = nil
        await ed.setLabelProps(["media": "continuous", "fit_length": true]).value
        #expect(ed.doc?.label.fit == FitLength(minMm: 10, maxMm: 300, marginMm: 2))
        await ed.setLabelProps(["fit_max_mm": 120.0]).value
        await ed.setLabelProps(["fit_margin_mm": 0.0]).value
        #expect(ed.doc?.label.fit == FitLength(minMm: 10, maxMm: 120, marginMm: 0))
        // The design keeps its length; only what is printed follows the content.
        let designed = try #require(ed.doc?.label.heightMm)
        let fitted = try await app.engine.preview(dpi: 203, docId: ed.docId, record: nil)
        #expect(fitted.width == fixed.width && fitted.height < fixed.height)
        #expect(ed.doc?.label.heightMm == designed && app.message == nil)
        // The canvas draws the design, the print sheet the label at its own length.
        #expect(ed.preview?.height == fixed.height && ed.printed?.height == fitted.height)
        // Gap paper keeps the setting and ignores it.
        await ed.setLabelProps(["media": "gap"]).value
        #expect(ed.doc?.label.fit != nil && ed.doc?.label.fitsLength == false && ed.printed == nil)
        await ed.setLabelProps(["media": "continuous", "fit_length": false]).value
        #expect(ed.doc?.label.fit == nil && ed.printed == nil)
    }

    /// Issue #218: the label settings give a cable label a tail, which the canvas shades.
    @Test func cableLabelTailIsSetMovedAndRemoved() async throws {
        let ed = try await editor()
        let label = try #require(ed.doc?.label)
        #expect(label.tail == nil && label.tailRect == nil)
        let (w, h) = (label.widthMm, label.heightMm)
        await ed.setLabelProps(["tail_length_mm": JSON(label.defaultTailMm)]).value
        let tail = try #require(ed.doc?.label.tail)
        #expect(tail.side == "bottom" && tail.lengthMm == (h / 3).rounded())
        #expect(ed.doc?.label.tailRect == CGRect(x: 0, y: h - tail.lengthMm, width: w, height: tail.lengthMm))
        await ed.setLabelProps(["tail_side": "right"]).value
        #expect(ed.doc?.label.tailRect == CGRect(x: w - tail.lengthMm, y: 0, width: tail.lengthMm, height: h))
        // A tail as long as the label is refused and the old one stays.
        await ed.setLabelProps(["tail_length_mm": JSON(w)]).value
        #expect(ed.doc?.label.tail == Tail(side: "right", lengthMm: tail.lengthMm))
        app.message = nil
        // The tail is part of the label: the canvas keeps its size.
        #expect(ed.doc?.label.widthMm == w && ed.doc?.label.heightMm == h)
        await ed.setLabelProps(["tail_length_mm": 0.0]).value
        #expect(ed.doc?.label.tail == nil && app.message == nil)
    }

    @Test func labelSettingsCheckAndSaveACopy() async throws {
        let ed = try await editor()
        await ed.setLabelProps(["name": "Shelf", "corner_radius_mm": 2.0, "density": 4]).value
        #expect(ed.doc?.name == "Shelf" && ed.doc?.label.cornerRadiusMm == 2 && ed.doc?.label.density == 4)
        #expect(app.recents.first?.name == "Shelf")
        await ed.setLabelProps(["density": 0]).value
        #expect(ed.doc?.label.density == nil)

        // An element outside the label is a problem that names its element.
        await ed.addRect().value
        let rect = try #require(ed.selected)
        await ed.exec("element.move", ["id": .int(rect.id), "x_mm": 45.0, "y_mm": 5.0]).value
        await ed.check().value
        #expect(ed.issues?.contains { $0.rule == "out_of_bounds" && $0.elementId == rect.id } == true)

        let copy = try #require(await ed.exportCopy())
        #expect(copy.lastPathComponent == "Shelf.labely" && FileManager.default.fileExists(atPath: copy.path))

        // Recents: rename, duplicate, delete.
        await app.closeEditor().value
        let recent = try #require(app.recents.first)
        await app.renameRecent(recent, to: "Bin").value
        #expect(app.recents.first?.name == "Bin")
        await app.duplicateRecent(try #require(app.recents.first), name: "Bin 2").value
        #expect(app.recents.map(\.name) == ["Bin 2", "Bin"])
        await app.openRecent(try #require(app.recents.first)).value
        #expect(app.editor?.doc?.name == "Bin 2" && app.editor?.doc?.elements.count == 1)
        await app.closeEditor().value
        app.deleteRecent(try #require(app.recents.first))
        #expect(app.recents.map(\.name) == ["Bin"] && app.message == nil)
    }

    @Test func templatesHaveFolders() async throws {
        let ed = try await editor()
        await ed.addText("T").value
        await ed.saveTemplate("Mine", folder: "Shop").value
        #expect(app.templateFolders == ["Shop"] && app.templateExists(name: "mine", folder: "Shop"))
        #expect(!app.templateExists(name: "Mine", folder: ""))
        let t = try #require(app.templates.first { $0.name == "Mine" })
        await app.duplicateTemplate(t, name: "Copy").value
        #expect(app.templates.contains { $0.name == "Copy" && $0.folder == "Shop" })
        await app.moveTemplate(t, name: "Renamed", folder: "").value
        #expect(app.templates.contains { $0.name == "Renamed" && $0.folder.isEmpty })
        await app.createFolder("Empty").value
        await app.renameFolder("Empty", to: "Later").value
        #expect(app.templateFolders == ["Later", "Shop"])
        await app.deleteFolder("Shop").value
        #expect(app.templateFolders == ["Later"] && !app.templates.contains { $0.name == "Copy" })
        // A starter can be copied into the library.
        let starter = try #require(app.templates.first { $0.starter })
        await app.duplicateTemplate(starter, folder: "Later").value
        #expect(app.templates.contains { !$0.starter && $0.folder == "Later" } && app.message == nil)
    }

    @Test func papersAreListedAddedAndApplied() async throws {
        await app.loadPapers()
        #expect(!app.papers.isEmpty && app.papers.allSatisfy { !$0.custom })
        await app.loadPapers(query: "50x30")
        #expect(app.papers.contains { $0.widthMm == 50 && $0.heightMm == 30 })
        await app.addPaper(name: "My roll", widthMm: 33, heightMm: 22, cornerRadiusMm: 1, media: "gap").value
        let mine = try #require(app.papers.first { $0.custom })
        #expect(mine.id.hasPrefix("my:") && mine.name == "My roll")

        let ed = try await editor()
        await ed.applyPaper(mine.id).value
        #expect(ed.doc?.label.widthMm == 33 && ed.doc?.label.heightMm == 22 && ed.doc?.label.cornerRadiusMm == 1)

        // The simulator's roll: read it, link it, and the label matches after applying it.
        await app.connect(AppState.simAddress, name: "Sim").value
        #expect(app.model("niimbot.b21_pro")?.dpi == 300 && (app.model("niimbot.b21_pro")?.headMm ?? 0) > 49)
        await ed.refreshLoadedPaper()
        if let barcode = ed.loadedPaper?.barcode {
            await app.linkPaper(barcode: barcode, to: mine).value
            #expect(ed.loadedPaper?.paper?.id == mine.id && ed.loadedPaper?.matchesLabel == true)
            #expect(app.detected?.paper?.id == mine.id)
            await app.unlinkPaper(barcode: barcode).value
            #expect(ed.loadedPaper?.paper?.id != mine.id)
        }
        await app.deletePaper(mine).value
        #expect(!app.papers.contains(where: \.custom) && app.message == nil)
    }

    /// Issue #212: the answers of the print sheet are job parameters, not document edits.
    @Test func askedVariablesGoToThePreviewAndTheJobOnly() async throws {
        await app.start().value
        await app.connect(AppState.simAddress, name: "Sim").value
        let ed = try await editor(40, 12)
        await ed.addText("{{lot}}").value
        await ed.exec("variable.set", ["name": "lot", "value": "A", "ask_at_print": true, "prompt": "Lot number"]).value
        await ed.exec("variable.set", ["name": "who", "value": "", "ask_at_print": true]).value
        await ed.setVariable("plain", "x").value
        #expect(ed.doc?.asked == [
            AskedVariable(name: "lot", label: "Lot number", value: "A"),
            AskedVariable(name: "who", label: "who", value: ""),
        ])
        func png(_ variables: [String: String]) async throws -> String? {
            try await app.engine.call("render.preview", [
                "doc_id": JSON(ed.docId), "variables": .object(variables.mapValues { JSON($0) }),
            ])["png_base64"]?.string
        }
        let own = try await png([:])
        let before = try #require(ed.doc)

        await ed.answer("lot", "L-42").value
        // Only what the document asks for goes into the job.
        await ed.answer("plain", "y").value
        #expect(ed.jobVariables == ["lot": "L-42"])
        #expect(try await png(ed.jobVariables) != own)

        var o = PrintOptions()
        o.variables = ed.jobVariables
        await ed.print(o)?.value
        #expect(ed.progress?.state == "done" && app.message == nil)

        await ed.clearAnswers().value
        try await ed.refresh()
        #expect(ed.jobVariables.isEmpty)
        #expect(ed.doc?.variables == before.variables)
        #expect(ed.doc?.canUndo == before.canUndo)
        // The label is saved after every change: its file has the flag and not the answer.
        let file = try String(contentsOfFile: try #require(ed.doc?.path), encoding: .utf8)
        #expect(file.contains("\"ask_at_print\"") && !file.contains("L-42"))
        #expect(try await png([:]) == own)
    }

    /// Issue #222: a label opened for printing takes answers and prints without being edited.
    @Test func openForPrintingPrintsWithoutEditing() async throws {
        await app.start().value
        await app.connect(AppState.simAddress, name: "Sim").value
        let made = try await editor(40, 12)
        await made.addText("{{lot}}").value
        await made.exec("variable.set", ["name": "lot", "value": "", "ask_at_print": true, "prompt": "Lot number"]).value
        let path = try #require(made.doc?.path)
        let bytes = try Data(contentsOf: URL(fileURLWithPath: path))
        let recent = try #require(app.recents.first { $0.path == path })

        await app.openForPrinting(recent).value
        let ed = try #require(app.editor)
        #expect(ed !== made)
        #expect(ed.forPrinting)
        #expect(ed.doc?.asked.map(\.name) == ["lot"])
        await ed.answer("lot", "L-7").value
        var o = PrintOptions()
        o.variables = ed.jobVariables
        await ed.print(o)?.value
        #expect(ed.progress?.state == "done" && app.message == nil)
        // The answers never reach the document or its file.
        #expect(ed.saved)
        #expect(ed.doc?.canUndo == false)
        #expect(ed.doc?.variables["lot"] == "")
        #expect(try Data(contentsOf: URL(fileURLWithPath: path)) == bytes)

        await ed.editTemplate().value
        #expect(!ed.forPrinting)
        #expect(ed.jobVariables.isEmpty)
    }

    @Test func printsRangesWithOptionsAndKeepsTheQueueAndHistory() async throws {
        await app.start().value
        await app.connect(AppState.simAddress, name: "Sim").value
        let ed = try await editor(40, 12)
        await ed.attachCsv("Name,Qty\nApple,2\nPear,0\nPlum,1\nFig,1\n").value
        #expect(ed.dataHeader == true)
        await ed.addBound(column: "Name").value
        #expect(ed.selected?.text == "{{Name}}")

        var o = PrintOptions()
        o.records = "1,3-4"
        o.copies = 2
        o.rotate180 = true
        o.mirror = true
        o.offsetXMm = 1
        #expect(ed.labelCount(o) == 6)
        o.records = "9"
        #expect(ed.labelCount(o) == nil)
        o.records = "1,3-4"
        await ed.print(o)?.value
        #expect(ed.progress == PrintProgress(done: 6, total: 6, state: "done", error: nil) && ed.jobId == nil)

        // Copies from a column: 2 + 0 + 1 + 1.
        var c = PrintOptions()
        c.copiesColumn = "Qty"
        #expect(ed.labelCount(c) == nil)
        await ed.print(c)?.value
        #expect(ed.progress?.done == 4 && ed.progress?.state == "done")

        // The simulated B21 Pro prints gray levels.
        #expect(app.printer?.model?.printsGray == true)
        var g = PrintOptions()
        g.records = "1"
        g.grayscale = true
        await ed.print(g)?.value
        #expect(ed.progress?.done == 1 && ed.progress?.state == "done")

        // It has no cutter; leaving the label uncut needs none.
        #expect(app.printer?.model?.cuts.isEmpty == true)
        var u = PrintOptions()
        u.records = "1"
        u.cut = "none"
        await ed.print(u)?.value
        #expect(ed.progress?.done == 1 && ed.progress?.state == "done")

        await app.refreshJobs()
        #expect(app.jobs.count == 4 && app.jobs.allSatisfy(\.finished) && !app.queuePaused)
        await app.pauseQueue().value
        #expect(app.queuePaused)
        await app.resumeQueue().value
        await app.clearJobs().value
        #expect(app.jobs.isEmpty && !app.queuePaused)

        #expect(app.history.count == 4 && app.history.allSatisfy { $0.hasFile && $0.address == AppState.simAddress })
        await app.closeEditor().value
        await app.printAgain(try #require(app.history.first)).value
        #expect(app.editor != nil && app.reprint?.id == app.history.first?.id)
        await app.closeEditor().value
        await app.deleteHistory(try #require(app.history.last)).value
        #expect(app.history.count == 3)
        await app.clearHistory().value
        #expect(app.history.isEmpty && app.message == nil)

        // The header row can be turned off: the first row becomes a record.
        let again = try await editor()
        await again.attachCsv("Name\nApple\n").value
        #expect(again.data?.rowCount == 1)
        await again.reattachData(header: false).value
        #expect(again.data?.rowCount == 2 && again.dataHeader == false && app.message == nil)
    }

    @Test func onlyAJobThatCanPrintKeepsThePhoneAwake() async throws {
        func job(_ state: String) -> PrintJob {
            PrintJob(id: state, state: state, address: AppState.simAddress, docName: "Label", pagesDone: 0, pagesTotal: 5, error: nil)
        }
        #expect(!PrintJob.active([], paused: false))
        #expect(!PrintJob.active([job("done"), job("failed"), job("cancelled")], paused: false))
        #expect(PrintJob.active([job("done"), job("queued")], paused: false))
        // A paused queue finishes the running job and starts no new one.
        #expect(PrintJob.active([job("printing"), job("queued")], paused: true))
        #expect(!PrintJob.active([job("queued")], paused: true))

        // On the simulator: a job waiting in a paused queue does not count, a released one does
        // until it is done, and coming back on screen reads the queue and the history again.
        await app.start().value
        await app.connect(AppState.simAddress, name: "Sim").value
        let ed = try await editor()
        #expect(!app.printing)
        await app.pauseQueue().value
        let print = try #require(ed.print(copies: 2, density: nil))
        while !app.jobs.contains(where: { $0.state == "queued" }) { try await Task.sleep(for: .milliseconds(10)) }
        #expect(!app.printing)
        await app.resumeQueue().value
        await print.value
        #expect(ed.progress?.state == "done")

        await app.foregrounded().value
        #expect(!app.printing && app.jobs.count == 1 && app.jobs.allSatisfy(\.finished))
        #expect(app.history.count == 1 && app.printer != nil && app.message == nil)
    }

    @Test func manualAddressesAndFailedConnects() async {
        #expect(PrinterAddress.normalise(" 192.168.1.50 ") == "tcp:192.168.1.50")
        #expect(PrinterAddress.normalise("printer.local:9100") == "tcp:printer.local:9100")
        #expect(PrinterAddress.normalise("192.168.1.50", model: "generic.zpl_203") == "tcp:192.168.1.50?model=generic.zpl_203")
        #expect(PrinterAddress.normalise("usb:COM3?model=a.b", model: "c.d") == "usb:COM3?model=a.b")
        #expect(PrinterAddress.normalise("sim:niimbot.d110", model: "c.d") == "sim:niimbot.d110")
        #expect(PrinterAddress.normalise("sim:niimbot.b21_pro") == "sim:niimbot.b21_pro")
        #expect(PrinterAddress.normalise("") == nil && PrinterAddress.normalise("tcp:") == nil && PrinterAddress.normalise("a b") == nil)

        await app.connect("sim:no.such_model", name: "Ghost").value
        #expect(app.connectFailure?.address == "sim:no.such_model" && app.connectFailure?.name == "Ghost")
        await app.connectManual(AppState.simAddress).value
        #expect(app.printer != nil && app.connectFailure == nil)
        #expect(app.printerStatus?.lidClosed != nil || app.printerStatus?.batteryPercent != nil)
    }

    @Test func prefsPersist() throws {
        let defaults = try #require(UserDefaults(suiteName: "labelykit-\(UUID().uuidString)"))
        let a = AppState(engine: app.engine, labelsDir: dir.appendingPathComponent("labels"), defaults: defaults, debug: true)
        #expect(a.prefs == Prefs() && a.prefs.snap && !a.prefs.showGrid)
        a.prefs.unit = .inch
        a.prefs.gridMm = 2
        a.prefs.showGrid = true
        #expect(CurrentUnit.value == .inch)
        let b = AppState(engine: app.engine, labelsDir: dir.appendingPathComponent("labels"), defaults: defaults, debug: true)
        #expect(b.prefs.unit == .inch && b.prefs.gridMm == 2 && b.prefs.showGrid)
        b.prefs.unit = .mm
    }

    /// Issue #288: the print offset is kept per printer, as on Android.
    @Test func printOffsetsPersistPerPrinter() throws {
        let defaults = try #require(UserDefaults(suiteName: "labelykit-\(UUID().uuidString)"))
        func state() -> AppState {
            AppState(engine: app.engine, labelsDir: dir.appendingPathComponent("labels"), defaults: defaults, debug: true)
        }
        let a = state()
        #expect(a.printOffset(AppState.simAddress) == (0, 0))
        a.setPrintOffset(AppState.simAddress, x: 1.5, y: -0.5)
        a.setPrintOffset("tcp:192.168.1.50", x: 0, y: 2)
        let b = state()
        #expect(b.printOffset(AppState.simAddress) == (1.5, -0.5))
        #expect(b.printOffset("tcp:192.168.1.50") == (0, 2))
        #expect(b.printOffset("ble:other") == (0, 0))
    }

    /// The app's container path changes on an app update or a device restore: recents are stored
    /// by file name and found again in the new `labelsDir` (#75).
    @Test func recentsSurviveAMovedContainer() async throws {
        let defaults = try #require(UserDefaults(suiteName: "labelykit-\(UUID().uuidString)"))
        let oldLabels = dir.appendingPathComponent("old-container/labels")
        let a = AppState(engine: app.engine, labelsDir: oldLabels, defaults: defaults, debug: true)
        await a.newLabel(widthMm: 50, heightMm: 30).value
        let ed = try #require(a.editor)
        await ed.setLabelProps(["name": "Shelf"]).value
        await a.closeEditor().value
        let saved = try #require(a.recents.first)
        #expect(saved.name == "Shelf")
        let file = URL(fileURLWithPath: saved.path).lastPathComponent
        let stored = try JSONDecoder().decode([Recent].self, from: try #require(defaults.data(forKey: "recents")))
        #expect(stored.map(\.path) == [file])

        let newLabels = dir.appendingPathComponent("new-container/labels")
        try FileManager.default.createDirectory(at: newLabels.deletingLastPathComponent(), withIntermediateDirectories: true)
        try FileManager.default.moveItem(at: oldLabels, to: newLabels)
        let b = AppState(engine: app.engine, labelsDir: newLabels, defaults: defaults, debug: true)
        #expect(b.recents.map(\.name) == ["Shelf"])
        #expect(b.recents.first?.path == newLabels.appendingPathComponent(file).path)
        await b.openRecent(try #require(b.recents.first)).value
        #expect(b.editor?.doc?.name == "Shelf" && b.message == nil)
        await b.closeEditor().value

        // Entries stored with the old container's absolute path migrate by their file name.
        let legacy = [Recent(path: oldLabels.appendingPathComponent(file).path, name: "Shelf", widthMm: 50, heightMm: 30)]
        defaults.set(try JSONEncoder().encode(legacy), forKey: "recents")
        let c = AppState(engine: app.engine, labelsDir: newLabels, defaults: defaults, debug: true)
        #expect(c.recents.map(\.path) == [newLabels.appendingPathComponent(file).path])
        // A recent whose file is gone is still dropped.
        try FileManager.default.removeItem(at: newLabels.appendingPathComponent(file))
        let d = AppState(engine: app.engine, labelsDir: newLabels, defaults: defaults, debug: true)
        #expect(d.recents.isEmpty)
    }

    @Test func mergeKeepsTheOrderDropsMissingFilesAndAppendsNewOnes() {
        let r = { (p: String) in Recent(path: p, name: p.uppercased(), widthMm: 50, heightMm: 30) }
        #expect(AppState.mergeLabels([r("a"), r("b")], found: [r("c"), r("b"), r("d"), r("c")]) { $0 != "a" } == [r("b"), r("c"), r("d")])
        #expect(AppState.mergeLabels([r("a"), r("b")], found: []) { _ in true } == [r("a"), r("b")])
        #expect(AppState.mergeLabels([r("a")], found: []) { _ in false }.isEmpty)
    }

    /// A share link (ADR-0057) opens as a new label in a file of its own; a damaged one leaves
    /// the open label and says why.
    @Test func aShareLinkOpensAsANewSavedLabel() async throws {
        let ed = try await editor()
        await ed.setLabelProps(["name": "Shared"]).value
        let link = try #require(await ed.shareLink(qr: true))
        let url = try #require(link.url)
        #expect(url.hasPrefix("labely://open#v1.") && link.fitsQr && link.bytes == url.utf8.count)
        #expect((link.qrPng?.count ?? 0) > 8)
        #expect(LabelLink.accepts(try #require(URL(string: url))))
        #expect(!LabelLink.accepts(try #require(URL(string: "https://example.com/#v1.abc"))))
        #expect(!LabelLink.accepts(try #require(URL(string: "labely://open"))))

        await app.openLink(url).value
        let opened = try #require(app.editor)
        #expect(opened.docId != ed.docId && opened.doc?.name == "Shared")
        #expect(opened.doc?.label.widthMm == 50 && opened.doc?.label.heightMm == 30)
        let path = try #require(opened.doc?.path)
        #expect(path != ed.doc?.path && app.recents.first?.path == path)
        #expect(app.message == .linkOpened)

        app.message = nil
        await app.openLink("labely://open#v1.AAAA").value
        #expect(app.editor === opened && app.message != nil)
    }

    /// A file opened over a label replaces it only once it opened, and closes that document (#275).
    @Test func openingAnotherLabelClosesTheOpenOne() async throws {
        let docs = { Set(try await self.app.engine.call("doc.list")["docs"]?.objects.compactMap { $0["doc_id"]?.string } ?? []) }
        let first = try await editor()
        await first.setLabelProps(["name": "First"]).value
        let picked = dir.appendingPathComponent("picked.labely")
        try FileManager.default.copyItem(atPath: try #require(first.doc?.path), toPath: picked.path)

        let broken = dir.appendingPathComponent("broken.labely")
        try Data("not a label".utf8).write(to: broken)
        await app.openFile(broken).value
        #expect(app.editor === first && app.message != nil)
        #expect(try await docs().contains(first.docId))

        app.message = nil
        await app.openFile(picked).value
        let second = try #require(app.editor)
        #expect(second !== first && second.doc?.name == "First" && app.message == nil)
        #expect(try await docs() == [second.docId])
    }

    /// A print that was replaced by another one leaves that one's progress alone (#275).
    @Test func aReplacedPrintLeavesTheNewProgressAlone() async throws {
        await app.connect(AppState.simAddress, name: "Sim").value
        let ed = try await editor()
        // The engine refuses the first one, after the second has taken its place.
        let first = ed.print(copies: 1, density: 99)
        let second = ed.print(copies: 2, density: 3)
        let log = ProgressLog(ed)
        await first?.value
        await second?.value
        #expect(!log.seen.contains { $0.state == "failed" })
        #expect(ed.progress == PrintProgress(done: 2, total: 2, state: "done", error: nil))
        #expect(ed.jobId == nil && app.message == nil)
    }

    /// A picked file becomes a label only once it opened, and a failed open leaves no file (#112).
    @Test func aPickedFileIsKeptOnlyWhenItOpens() async throws {
        let ed = try await editor()
        await ed.setLabelProps(["name": "Shelf"]).value
        await app.closeEditor().value
        let first = try #require(app.recents.first)
        let fm = FileManager.default
        let picked = dir.appendingPathComponent("picked.labely")
        try fm.copyItem(atPath: first.path, toPath: picked.path)
        let files = { Set(try fm.contentsOfDirectory(atPath: app.labelsDir.path)) }
        let before = try files()

        // A file that opens becomes one new label, first in the list, though nothing was edited.
        await app.openFile(picked).value
        let added = try #require(try files().subtracting(before).first)
        #expect(try files().count == before.count + 1 && added.hasSuffix(".labely"))
        let path = app.labelsDir.appendingPathComponent(added).path
        #expect(app.recents.first == Recent(path: path, name: "Shelf", widthMm: 50, heightMm: 30))
        #expect(app.editor?.doc?.path == path && app.message == nil)
        await app.closeEditor().value

        // The same file picked again is a label of its own.
        await app.openFile(picked).value
        await app.closeEditor().value
        #expect(try files().count == before.count + 2)
        let kept = try files()
        let listed = app.recents

        // A file the engine does not open, or one that is not there, leaves nothing behind.
        let broken = dir.appendingPathComponent("broken.labely")
        try Data("not a label".utf8).write(to: broken)
        await app.openFile(broken).value
        #expect(app.message != nil && app.editor == nil)
        await app.openFile(dir.appendingPathComponent("missing.labely")).value
        #expect(try files() == kept && app.recents == listed)

        // What a killed app left half-opened is removed at the next start; labels stay.
        let part = app.labelsDir.appendingPathComponent("left-behind" + AppState.partSuffix)
        try Data("x".utf8).write(to: part)
        let defaults = try #require(UserDefaults(suiteName: "labelykit-\(UUID().uuidString)"))
        _ = AppState(engine: app.engine, labelsDir: app.labelsDir, defaults: defaults, debug: true)
        #expect(try files() == kept)
    }

    /// Home lists every label of the label folder, not only the 12 used last (#93).
    @Test func listsEveryLabelOfTheFolder() async throws {
        let ed = try await editor()
        await ed.setLabelProps(["name": "Shelf"]).value
        await app.closeEditor().value
        let first = try #require(app.recents.first)
        #expect(app.recents.count == 1 && first.name == "Shelf")

        // More labels than the list used to keep: copies of the file, as left on disk.
        let fm = FileManager.default
        var copies: [String] = []
        for i in 1...14 {
            let url = app.labelsDir.appendingPathComponent(String(format: "copy-%02d.labely", i))
            try fm.copyItem(atPath: first.path, toPath: url.path)
            try fm.setAttributes([.modificationDate: Date(timeIntervalSince1970: 1_700_000_000 + Double(i))], ofItemAtPath: url.path)
            copies.append(url.path)
        }
        try Data("not a label".utf8).write(to: app.labelsDir.appendingPathComponent("broken.labely"))
        try Data("x".utf8).write(to: app.labelsDir.appendingPathComponent("notes.txt"))

        await app.syncLabels()
        #expect(app.recents.count == 15 && app.recents.first == first && app.message == nil)
        // Files the list did not know come after it, newest first, with the file's name and size.
        #expect(app.recents.dropFirst().map(\.path) == copies.reversed())
        #expect(app.recents.allSatisfy { $0.name == "Shelf" && $0.widthMm == 50 && $0.heightMm == 30 })

        // Using a label moves it to the front and drops none.
        let last = try #require(app.recents.last)
        await app.openRecent(last).value
        let opened = try #require(app.editor)
        await opened.setLabelProps(["name": "Bin"]).value
        await app.closeEditor().value
        #expect(app.recents.count == 15 && app.recents.first?.path == last.path && app.recents.first?.name == "Bin")

        // Thumbnails load when a row asks for one.
        let row = app.recents[5]
        #expect(app.thumbs[row.path] == nil)
        await app.loadThumb(row)
        #expect(app.thumbs[row.path] != nil)

        // A file that is gone leaves the list; the others stay in order.
        let order = app.recents.map(\.path)
        try fm.removeItem(atPath: copies[3])
        await app.syncLabels()
        #expect(app.recents.map(\.path) == order.filter { $0 != copies[3] })
        #expect(app.thumbs[copies[3]] == nil)
    }

    @Test func appearancePersists() throws {
        let defaults = try #require(UserDefaults(suiteName: "labelykit-\(UUID().uuidString)"))
        let a = AppState(engine: app.engine, labelsDir: dir.appendingPathComponent("labels"), defaults: defaults, debug: true)
        #expect(a.prefs.appearance == .system)
        a.prefs.appearance = .dark
        let b = AppState(engine: app.engine, labelsDir: dir.appendingPathComponent("labels"), defaults: defaults, debug: true)
        #expect(b.prefs.appearance == .dark)
        // Prefs saved before the setting existed read as the system's scheme.
        let old = try JSONDecoder().decode(Prefs.self, from: Data(#"{"unit":"inch"}"#.utf8))
        #expect(old.appearance == .system && old.unit == .inch)
    }

    @Test func scannedCodesBecomeElements() async throws {
        #expect(ScannedCode.of(.ean13, text: "5901234123457") == ScannedCode(kind: "barcode", symbology: "ean13", text: "5901234123457"))
        #expect(ScannedCode.of(.itf14, text: "15400141288763")?.symbology == "itf14")
        #expect(ScannedCode.of(.i2of5, text: "123456")?.symbology == "itf")
        #expect(ScannedCode.of(.code39FullASCII, text: "A")?.symbology == "code39")
        #expect(ScannedCode.of(.qr, text: "https://labely.org")?.kind == "code2d")
        // Labely prints neither, and an empty read is no code.
        #expect(ScannedCode.of(.microQR, text: "x") == nil)
        #expect(ScannedCode.of(.qr, text: "") == nil)
        #expect(ScannedCode.symbologies.allSatisfy { ScannedCode.of($0, text: "1") != nil })

        let ed = try await editor()
        await ed.addCode(scanned: try #require(ScannedCode.of(.qr, text: "https://labely.org")))
        let qr = try #require(ed.selected)
        #expect(qr.type == "code2d" && qr.symbology == "qr" && qr.data == "https://labely.org")
        await ed.addCode(scanned: try #require(ScannedCode.of(.ean8, text: "96385074")))
        let ean = try #require(ed.selected)
        #expect(ean.type == "barcode" && ean.symbology == "ean8" && ean.data == "96385074")
    }
}
