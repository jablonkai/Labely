import CoreGraphics
import Foundation
import Testing

@testable import LabelyKit

struct JSONTests {
    @Test func roundTripsAndKeepsIntegers() throws {
        let j: JSON = ["id": 7, "x_mm": 1.5, "name": "a", "ok": true, "none": nil, "list": [1, "b"]]
        #expect(j["none"] == nil)
        let back = try JSON(parsing: j.text)
        #expect(back == j)
        #expect(back["id"]?.int64 == 7)
        // Integers stay integers on the wire: serde rejects `7.0` for a u64.
        #expect(JSON.int(7).text == "7")
        #expect(back["x_mm"]?.double == 1.5)
    }

    @Test func envelopesBecomeResultsOrFailures() throws {
        #expect(try Engine.unwrap(#"{"ok": true, "result": {"a": 1}}"#)["a"]?.int == 1)
        #expect(throws: CommandFailure(code: "bad_params", message: "nope", hint: "try")) {
            try Engine.unwrap(#"{"ok": false, "error": {"code": "bad_params", "message": "nope", "hint": "try"}}"#)
        }
        // The stable reason comes with the failure, so nothing matches on the message.
        #expect(throws: CommandFailure(code: "device_unavailable", message: "gone", hint: nil, reason: "bluetooth_off")) {
            try Engine.unwrap(#"{"ok": false, "error": {"code": "device_unavailable", "message": "gone", "reason": "bluetooth_off"}}"#)
        }
    }
}

struct IconTests {
    @Test func everyIconParses() throws {
        for icon in Icon.allCases {
            let p = try SvgPath.parse(icon.svg)
            #expect(!p.isEmpty, "\(icon)")
            let box = p.boundingBoxOfPath
            #expect(box.minX >= 0 && box.minY >= 0 && box.maxX <= 24 && box.maxY <= 24, "\(icon): \(box)")
        }
    }

    @Test func arcsDrawWholeCircles() throws {
        // `a9 9 0 1 0 0.01 0` from (12, 3) is the clock's circle around (12, 12).
        let box = try SvgPath.parse(Icon.clock.svg).boundingBoxOfPath
        #expect(abs(box.minX - 3) < 0.05 && abs(box.maxX - 21) < 0.05)
        #expect(abs(box.minY - 3) < 0.05 && abs(box.maxY - 21) < 0.05)
    }

    @Test func numbersMaySplitOnSignsAndDots() throws {
        let p = try SvgPath.parse("M0 0l-3.6-3 .5.5h.01")
        #expect(p.currentPoint.x.isApproximately(-3.09) && p.currentPoint.y.isApproximately(-2.5))
        #expect(throws: SvgPath.ParseError.self) { try SvgPath.parse("M0 0 X1") }
    }
}

struct GattTests {
    @Test func matchesAliasesAndFullUuids() {
        #expect(Gatt.uuidMatches("FFE1", "ffe1"))
        #expect(Gatt.uuidMatches("0000FFE1-3C17-D293-8E48-14FE2E4DA212", "ffe1"))
        #expect(Gatt.uuidMatches("E7810A71-73AE-499D-8C15-FAA9AEF0C3F2", Gatt.niimbotService))
        #expect(!Gatt.uuidMatches("FFE2", "ffe1"))
    }

    @Test func scanMatchesByNameOrService() {
        #expect(Gatt.scanMatches(name: "B21_Pro-1234", services: [], prefixes: ["b21"]))
        #expect(Gatt.scanMatches(name: "", services: ["E7810A71-73AE-499D-8C15-FAA9AEF0C3F2"], prefixes: ["b21"]))
        #expect(!Gatt.scanMatches(name: "Speaker", services: ["180F"], prefixes: ["b21"]))
        #expect(Gatt.scanMatches(name: "Speaker", services: [], prefixes: []))
    }

    @Test func picksThePreferredUsableCharacteristic() {
        let candidates: [(service: String, characteristic: String, usable: Bool)] = [
            ("0000E0FF-3C17-D293-8E48-14FE2E4DA212", "FFE1", true),
            (Gatt.niimbotService.uppercased(), "BEF8D6C9-9C21-4C9E-B632-BD58C1009F9F", false),
            (Gatt.niimbotService.uppercased(), "BEF8D6C9-9C21-4C9E-B632-BD58C1009F9F", true),
        ]
        #expect(Gatt.pick(candidates) == 2)
        #expect(Gatt.pick(Array(candidates.prefix(2))) == 0)
        #expect(Gatt.pick([]) == nil)
    }
}

/// The app and editor state against the real engine and the `sim:` B21 Pro, as the Android
/// AppFunction tests drive the engine on the host.
@MainActor
struct StateTests {
    let dir: URL
    let app: AppState

    init() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("labelykit-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let defaults = try #require(UserDefaults(suiteName: "labelykit-\(UUID().uuidString)"))
        app = AppState(
            engine: Engine(dataDir: dir.path, ble: nil),
            labelsDir: dir.appendingPathComponent("labels"),
            defaults: defaults,
            debug: true
        )
    }

    @Test func loadsStarterTemplatesWithThumbnails() async {
        await app.start().value
        #expect(app.templates.filter(\.starter).count == 51)
        #expect(app.templates.filter(\.starter).allSatisfy { $0.category != nil && $0.fits == nil })
        #expect(app.templates.allSatisfy { app.thumbs[$0.ref] != nil })
        #expect(app.message == nil)
    }

    @Test func rapidFirstEditsSaveOneFile() async throws {
        await app.newLabel(widthMm: 50, heightMm: 30).value
        let ed = try #require(app.editor)
        #expect(ed.doc?.path == nil)
        let edits = ["a", "b", "c"].map { ed.addText($0) }
        for edit in edits { await edit.value }
        #expect(ed.doc?.elements.count == 3 && ed.saved)
        let path = try #require(ed.doc?.path)
        let files = try FileManager.default.contentsOfDirectory(atPath: app.labelsDir.path).filter { $0.hasSuffix(".labely") }
        #expect(files == [URL(fileURLWithPath: path).lastPathComponent])
        #expect(app.recents.map(\.path) == [path])
    }

    @Test func newLabelPathsNeverRepeat() {
        #expect(Set((0..<2000).map { _ in app.newDocURL() }).count == 2000)
    }

    @Test func editsSaveAsTheyHappen() async throws {
        await app.newLabel(widthMm: 50, heightMm: 30).value
        let ed = try #require(app.editor)
        #expect(ed.doc?.label.widthMm == 50)
        #expect(ed.preview?.width == 400) // 50 mm at 203 dpi

        await ed.addText("Labely").value
        let text = try #require(ed.selected)
        #expect(text.type == "text" && text.text == "Labely")
        #expect(ed.saved)
        let path = try #require(ed.doc?.path)
        #expect(FileManager.default.fileExists(atPath: path))
        #expect(app.recents.first?.path == path)

        await ed.setProps(text.id, ["text": "Changed", "bold": true]).value
        #expect(ed.selected?.text == "Changed" && ed.selected?.bold == true)
        await ed.undo().value
        #expect(ed.selected?.text == "Labely")

        await ed.exec("element.delete", ["ids": [.int(text.id)]]).value
        #expect(ed.selectedId == nil && ed.doc?.elements.isEmpty == true)

        await app.closeEditor().value
        #expect(app.editor == nil && app.message == nil)
    }

    @Test func printsOnTheSimulatorWithPushedProgress() async throws {
        await app.connect(AppState.simAddress, name: "Sim").value
        #expect(app.printer?.model?.id == "niimbot.b21_pro")
        #expect(app.known.first == KnownPrinter(address: AppState.simAddress, name: "Sim"))

        await app.newLabel(widthMm: 40, heightMm: 12).value
        let ed = try #require(app.editor)
        await ed.addQr().value
        await ed.check().value
        #expect(ed.issues?.contains { $0.severity == "error" } == false)

        await ed.print(copies: 2, density: 3)?.value
        #expect(ed.progress == PrintProgress(done: 2, total: 2, state: "done", error: nil))
        #expect(app.history.first?.state == "done")

        // A disconnect event clears the printer.
        await app.disconnect().value
        #expect(app.printer == nil)
    }

    @Test func deviceEventsUpdateTheConnectedPrinter() async throws {
        await app.connect(AppState.simAddress, name: "Sim").value
        #expect(app.printer != nil)

        // Events for other printers are ignored.
        app.onDeviceEvent(["address": .string("sim:other"), "connected": .bool(false), "lost": .bool(true)])
        #expect(app.printer != nil && app.message == nil)

        app.onDeviceEvent([
            "address": .string(AppState.simAddress), "connected": .bool(true),
            "status": ["battery_percent": .int(42), "paper_present": .bool(true)],
        ])
        #expect(app.printerStatus == DeviceStatus(batteryPercent: 42, paperPresent: true))

        // A dropped link clears the printer and tells the user.
        app.onDeviceEvent(["address": .string(AppState.simAddress), "connected": .bool(false), "lost": .bool(true)])
        #expect(app.printer == nil && app.printerStatus == nil)
        #expect(app.message == .printerLost)
    }

    /// The roll read from a printer goes with its connection (#110), however it ends.
    @Test func theDetectedRollIsClearedWhenThePrinterDisconnects() async throws {
        let other = "sim:niimbot.d110"
        func connectAndDetect() async throws {
            await app.connect(AppState.simAddress, name: "Sim").value
            _ = await app.detectPaper()
            try #require(app.printer != nil && app.detected != nil)
        }

        // The user disconnects.
        try await connectAndDetect()
        await app.disconnect().value
        #expect(app.printer == nil && app.detected == nil)

        // The link drops, or the engine evicts the connection.
        try await connectAndDetect()
        app.onDeviceEvent(["address": .string("sim:other"), "connected": .bool(false)])
        #expect(app.detected != nil)
        app.onDeviceEvent(["address": .string(AppState.simAddress), "connected": .bool(false), "lost": .bool(true)])
        #expect(app.printer == nil && app.detected == nil)

        // Another printer is connected: the roll of the first one is not offered for it.
        try await connectAndDetect()
        await app.connect(other, name: "").value
        #expect(app.printer?.address == other && app.detected == nil)
        await app.disconnect().value

        // The connect to another printer fails: the first one is disconnected all the same.
        try await connectAndDetect()
        await app.connect("sim:no.such_model", name: "").value
        #expect(app.printer == nil && app.detected == nil)

        // A status read finds the printer gone.
        try await connectAndDetect()
        _ = try await app.engine.call("device.disconnect", ["address": JSON(AppState.simAddress)])
        await app.refreshStatus()
        #expect(app.printer == nil && app.detected == nil)
    }

    /// An answer that comes after the printer changed is not the new printer's (#343), also when
    /// the new one has the same address: a reconnect is a new connection.
    @Test(arguments: ["sim:niimbot.d110", "sim:niimbot.b21_pro"])
    func answersOfAnEarlierConnectionAreIgnored(next: String) async throws {
        app.prefs.autoApplyPaper = false
        await app.newLabel(widthMm: 50, heightMm: 30).value
        let ed = try #require(app.editor)
        await app.connect(next, name: "").value
        let new = try #require(app.printer)
        await app.disconnect().value
        await app.connect(AppState.simAddress, name: "Sim").value
        let old = try #require(app.printer)

        /// Start `read` on the old connection and replace that before the answer: tasks of the main
        /// actor start in order, so the second runs while `read` waits for its engine call.
        func replaced(during read: @escaping @MainActor () async -> Void) async {
            app.printer = old
            let reading = Task { await read() }
            let replacing = Task {
                app.onDeviceEvent(["address": JSON(old.address), "connected": false])
                app.printer = new
            }
            await replacing.value
            await reading.value
        }

        let app = app
        await replaced { await app.refreshStatus() }
        #expect(app.printerStatus == nil)
        await replaced { _ = await app.detectPaper() }
        #expect(app.detected == nil)
        await replaced { await ed.refreshLoadedPaper() }
        #expect(ed.loadedPaper == nil)
        await replaced { await app.loadPrinterSettings().value }
        #expect(app.printerSettings == nil)
        await replaced { await app.setPrinterSettings(autoOffLevel: 2).value }
        #expect(app.printerSettings == nil)
        #expect(app.message == nil)

        // The old connection is gone in the engine: neither that answer nor the end of the
        // disconnect drops the new printer.
        await replaced { await app.disconnectQuietly(old.address) }
        #expect(app.printer == new)
        await replaced { await app.refreshStatus() }
        #expect(app.printer == new)
        let roll = PaperDetect.from(["rfid": true, "barcode": "new"])
        app.printer = old
        let reading = Task { await app.detectPaper() }
        let replacing = Task {
            app.printer = new
            app.detected = roll
        }
        await replacing.value
        #expect(await reading.value == nil)
        #expect(app.detected == roll)
    }

    /// Two connects at once: the printer that comes last does not show the roll of the other.
    @Test func aPrinterConnectedMeanwhileLeavesNothingBehind() async throws {
        await app.connect(AppState.simAddress, name: "Sim").value
        let first = try #require(app.printer)
        await app.disconnect().value
        let connecting = Task { try await app.connectNow("sim:niimbot.d110") }
        let other = Task {
            app.printer = first
            app.detected = PaperDetect.from(["rfid": true, "barcode": "first"])
        }
        await other.value
        let second = try await connecting.value
        #expect(app.printer == second && app.detected == nil)
    }

    /// The template list for a roll that is no longer loaded does not come after the newer one.
    @Test func anOlderTemplateListIsIgnored() async {
        let older = Task { await app.loadTemplates() }
        // The newer list fails, so only the older one could fill `templates`.
        let newer = Task {
            app.detected = PaperDetect.from(["rfid": true, "paper": ["id": "no-such-paper"]])
            await app.loadTemplates()
        }
        await older.value
        await newer.value
        #expect(app.templates.isEmpty && app.message != nil)
    }

    @Test func failuresBecomeMessages() async {
        await app.connect("sim:no.such_model", name: "").value
        #expect(app.printer == nil)
        guard case .failure(let e) = app.message else {
            Testing.Issue.record("no message: \(String(describing: app.message))")
            return
        }
        // Worded by the engine's error code, with the same text on the connect card (#101).
        #expect(e.title.hasPrefix("error_") && e.title != ErrorText.unknown)
        #expect(app.connectFailure?.error == e)
    }
}

extension CGFloat {
    func isApproximately(_ v: Double) -> Bool { abs(Double(self) - v) < 1e-6 }
}
