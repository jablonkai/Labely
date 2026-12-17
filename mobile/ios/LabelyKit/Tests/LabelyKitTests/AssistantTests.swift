import Foundation
import Testing

@testable import LabelyKit

/// The App Intents logic against the real engine and the `sim:` B21 Pro, as the Android
/// AppFunction tests (ADR-0028).
@MainActor
struct AssistantTests {
    let app: AppState
    let assistant: Assistant

    init() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("labelykit-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let defaults = try #require(UserDefaults(suiteName: "labelykit-\(UUID().uuidString)"))
        app = AppState(
            engine: Engine(dataDir: dir.path, ble: nil),
            labelsDir: dir.appendingPathComponent("labels"),
            defaults: defaults,
            debug: true
        )
        assistant = Assistant(app: app, simulatorName: "Sim") { $0.name }
    }

    private func file(_ label: SavedLabel) -> URL {
        app.labelsDir.appendingPathComponent(label.labelId)
    }

    @Test func listTemplatesGivesStartersWithTheirFields() async throws {
        let templates = try await assistant.listTemplates()
        #expect(templates.count >= 10)
        let price = try #require(templates.first { $0.templateId == "starter:price-tag" })
        #expect(price.fields.map(\.kind) == ["text", "text", "barcode"])
        #expect(price.fields.contains { $0.name == "Product name" })
        #expect(try await assistant.listTemplates(query: "price").map(\.templateId) == ["starter:price-tag"])
    }

    @Test func createLabelFromTextSavesALabelTheAppLists() async throws {
        let label = try await assistant.createLabelFromText("Spices\nCumin")
        #expect(label.widthMm == 50 && label.heightMm == 30)
        #expect(label.name == "Spices")
        #expect(label.warnings.isEmpty)
        #expect(try String(contentsOf: file(label), encoding: .utf8).contains("Cumin"))
        #expect(app.recents.first?.path == file(label).path)
        #expect(assistant.savedLabels().map(\.labelId) == [label.labelId])
        #expect(assistant.savedLabels().first?.name == "Spices")
    }

    @Test func createLabelFromTextRejectsEmptyTextAndBadSizes() async {
        await #expect(throws: AssistantError.emptyText) { try await assistant.createLabelFromText("  \n") }
        await #expect(throws: AssistantError.sizeOutOfRange(widthMm: 500, heightMm: 30)) {
            try await assistant.createLabelFromText("x", widthMm: 500)
        }
    }

    @Test func createLabelFromTemplateFillsFields() async throws {
        let label = try await assistant.createLabelFromTemplate("starter:price-tag", fields: [
            FieldValue(name: "Product name", value: "Apples"), FieldValue(name: "9.99", value: "2.49"),
        ])
        let json = try String(contentsOf: file(label), encoding: .utf8)
        #expect(json.contains("Apples") && json.contains("2.49"))
        #expect(!json.contains("Product name"))
    }

    @Test func createLabelFromTemplateNamesTheFieldsOnAWrongField() async throws {
        do {
            _ = try await assistant.createLabelFromTemplate("starter:price-tag", fields: [FieldValue(name: "Price", value: "1")])
            Testing.Issue.record("no error")
        } catch AssistantError.noField(let field, let fields) {
            #expect(field == "Price" && fields.contains("Product name"))
        }
        await #expect(throws: AssistantError.noTemplate("starter:nope")) {
            try await assistant.createLabelFromTemplate("starter:nope")
        }
    }

    @Test func twoDCodeFieldsAreListedAsQrAndFilled() async throws {
        let qr = try #require(try await assistant.listTemplates().first { $0.templateId == "starter:qr-link" })
        #expect(qr.fields.map(\.kind) == ["qr", "text"])
        #expect(qr.fields.first == TemplateField(name: "https://example.org", kind: "qr", value: "https://example.org"))
        let label = try await assistant.createLabelFromTemplate("starter:qr-link", fields: [
            FieldValue(name: "https://example.org", value: "https://labely.test/a"),
        ])
        let json = try String(contentsOf: file(label), encoding: .utf8)
        #expect(json.contains("https://labely.test/a") && !json.contains("https://example.org"))
    }

    @Test func onlyTextAndCodeElementsAreFields() async throws {
        let docId = try #require(try await app.engine.call("doc.new", ["width_mm": 40, "height_mm": 30])["doc_id"]?.string)
        let frame: [String: JSON] = ["doc_id": JSON(docId), "x_mm": 2, "y_mm": 2, "width_mm": 12, "height_mm": 12]
        try await app.engine.call("element.add_rect", .object(frame.merging(["name": "Frame"]) { $1 }))
        try await app.engine.call("element.add_code2d", .object(frame.merging(["name": "Link", "data": "https://example.org"]) { $1 }))
        let ref = try #require(try await app.engine.call("template.save", ["doc_id": JSON(docId), "name": "Shapes"])["ref"]?.string)
        try await app.engine.call("doc.close", ["doc_id": JSON(docId)])

        let template = try #require(try await assistant.listTemplates().first { $0.templateId == ref })
        #expect(template.fields == [TemplateField(name: "Link", kind: "qr", value: "https://example.org")])
        await #expect(throws: AssistantError.noField(field: "Frame", fields: ["Link"])) {
            try await assistant.createLabelFromTemplate(ref, fields: [FieldValue(name: "Frame", value: "x")])
        }
    }

    @Test func fieldValuesParseFromLines() {
        #expect(FieldValue.parse("Product name = Apples=red") == FieldValue(name: "Product name", value: " Apples=red"))
        #expect(FieldValue.parse("no equals") == nil)
        #expect(FieldValue.parse("=x") == nil)
    }

    @Test func printLabelNeedsTheUsersConsent() async throws {
        let label = try await assistant.createLabelFromText("Hi")
        await #expect(throws: AssistantError.printNotAllowed) {
            try await assistant.printLabel(label.labelId, printerId: AppState.simAddress)
        }
    }

    @Test func printLabelPrintsOnTheSimulator() async throws {
        let label = try await assistant.createLabelFromText("Hi")
        app.allowAgentPrint = true
        let printed = try await assistant.printLabel(label.labelId, printerId: AppState.simAddress, copies: 2)
        #expect(printed.state == "done" && printed.pagesPrinted == 2 && printed.pagesTotal == 2)
        #expect(app.history.count == 1)

        let printers = try await assistant.listPrinters()
        #expect(printers.first?.printerId == AppState.simAddress && printers.first?.connected == true)
        let status = try await assistant.printerStatus(AppState.simAddress)
        #expect(status.model.contains("B21"))
        #expect((0...100).contains(status.batteryPercent ?? 0))

        // No printer given: the connected one.
        #expect(try await assistant.printLabel(label.labelId).state == "done")
    }

    /// A job the user was told did not finish must not print later (#275).
    @Test func printLabelCancelsOnlyItsOwnJobWhenItTimesOut() async throws {
        let label = try await assistant.createLabelFromText("Hi")
        app.allowAgentPrint = true
        _ = try await app.connectNow(AppState.simAddress)
        try await app.engine.call("job.pause")
        let docId = try #require(try await app.engine.call("doc.new", ["width_mm": 50, "height_mm": 30])["doc_id"]?.string)
        let other = try #require(try await app.engine.call("print.submit", [
            "doc_id": JSON(docId), "address": JSON(AppState.simAddress), "wait": false,
        ])["job_id"]?.idString)

        assistant.printTimeout = .milliseconds(200)
        var timedOut: String?
        do {
            _ = try await assistant.printLabel(label.labelId)
        } catch AssistantError.printTimeout(let jobId) {
            timedOut = jobId
        }
        let mine = try #require(timedOut)
        #expect(mine != other)
        #expect(try await app.engine.call("job.get", ["id": JSON(mine)])["state"]?.string == "cancelled")
        #expect(try await app.engine.call("job.get", ["id": JSON(other)])["state"]?.string == "queued")
    }

    @Test func printLabelRejectsUnknownLabelsAndBadCopies() async throws {
        app.allowAgentPrint = true
        for id in ["../secret.labely", "", ".hidden", "missing.labely"] {
            await #expect(throws: AssistantError.noLabel(id)) {
                try await assistant.printLabel(id, printerId: AppState.simAddress)
            }
        }
        let label = try await assistant.createLabelFromText("Hi")
        await #expect(throws: AssistantError.badCopies(max: 999)) {
            try await assistant.printLabel(label.labelId, printerId: AppState.simAddress, copies: 1000)
        }
        await #expect(throws: AssistantError.noPrinter) { try await assistant.printLabel(label.labelId) }
    }

    @Test func listPrintersOffersTheSimulatorInDebugBuilds() async throws {
        let printers = try await assistant.listPrinters()
        #expect(printers == [PrinterInfo(printerId: AppState.simAddress, name: "Sim", connected: false, model: "")])
    }

    /// A listener that fails the test when anything connected to it.
    private final class Port {
        let fd: Int32
        let number: UInt16

        init() throws {
            fd = socket(AF_INET, SOCK_STREAM, 0)
            var a = sockaddr_in()
            a.sin_family = sa_family_t(AF_INET)
            a.sin_addr.s_addr = inet_addr("127.0.0.1")
            var len = socklen_t(MemoryLayout<sockaddr_in>.size)
            let fd = fd
            let ok = withUnsafeMutablePointer(to: &a) { p in
                p.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                    bind(fd, $0, len) == 0 && listen(fd, 4) == 0 && getsockname(fd, $0, &len) == 0
                }
            }
            try #require(ok)
            number = UInt16(bigEndian: a.sin_port)
            _ = fcntl(fd, F_SETFL, O_NONBLOCK)
        }

        var dialled: Bool { accept(fd, nil, nil) >= 0 }

        deinit { close(fd) }
    }

    @Test func anAssistantCannotOpenAnAddressOfItsOwn() async throws {
        let port = try Port()
        let address = "tcp:127.0.0.1:\(port.number)"
        let label = try await assistant.createLabelFromText("Hi")
        app.allowAgentPrint = true
        _ = try await app.connectNow(AppState.simAddress, name: "Mine")
        for id in [address, address + "?model=generic.zpl_203", "TCP:127.0.0.1:\(port.number)", "usb:/dev/null", "ble:new"] {
            await #expect(throws: AssistantError.unknownPrinter(id)) { try await assistant.printerStatus(id) }
            await #expect(throws: AssistantError.unknownPrinter(id)) { try await assistant.printLabel(label.labelId, printerId: id) }
        }
        #expect(!port.dialled)
        #expect(app.printer?.address == AppState.simAddress)
        #expect(app.known == [KnownPrinter(address: AppState.simAddress, name: "Mine")])
    }

    @Test func statusKeepsTheConnectedPrinterAndTheSavedList() async throws {
        let other = "sim:niimbot.d110"
        _ = try await app.connectNow(other, name: "Other")
        _ = try await app.connectNow(AppState.simAddress, name: "Mine")
        let saved = app.known
        #expect(saved.map(\.address) == [AppState.simAddress, other])

        await #expect(throws: AssistantError.otherPrinterConnected(name: try #require(app.printer?.name))) {
            try await assistant.printerStatus(other)
        }
        #expect(app.printer?.address == AppState.simAddress)

        // With nothing connected it connects to a saved printer, and the list keeps its order.
        await app.disconnectQuietly(AppState.simAddress)
        #expect(try await assistant.printerStatus(other).printerId == other)
        #expect(app.known == saved)
    }

    @Test func aPrinterTheAssistantFoundIsUsedButNotSaved() async throws {
        let found = "sim:niimbot.d110"
        app.agentFound = [found]
        #expect(try await assistant.printerStatus(found).printerId == found)
        #expect(app.known.isEmpty)
        // The user connecting to it saves it.
        _ = try await app.connectNow(found, name: "Mine")
        #expect(app.known == [KnownPrinter(address: found, name: "Mine")])
    }

    @Test func consentIsRemembered() throws {
        let defaults = try #require(UserDefaults(suiteName: "labelykit-\(UUID().uuidString)"))
        let a = AppState(engine: app.engine, labelsDir: app.labelsDir, defaults: defaults, debug: false)
        #expect(!a.allowAgentPrint)
        a.allowAgentPrint = true
        #expect(AppState(engine: app.engine, labelsDir: app.labelsDir, defaults: defaults, debug: false).allowAgentPrint)
    }
}
