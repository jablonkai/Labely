import Foundation
import Testing

@testable import LabelyKit

/// Failures are worded by their stable error code, not by the engine's English message (#101).
struct ErrorTextTests {
    @Test func everyStableCodeHasItsOwnTitle() {
        let codes = [
            "unknown_command", "bad_params", "disabled", "no_document", "not_found", "device_unavailable",
            "device_error", "cancelled", "forbidden", "internal",
        ]
        #expect(Set(codes) == ErrorText.codes)
        for code in codes {
            #expect(ErrorText(code: code, message: "engine text").title == "error_\(code)")
        }
    }

    @Test func theEngineMessageIsTheDetailUnlessTheTitleSaysItAll() {
        #expect(
            ErrorText(code: "bad_params", message: "records must be like 1,3,5-7", hint: "run data.get first")
                == ErrorText(title: "error_bad_params", detail: "records must be like 1,3,5-7"))
        #expect(ErrorText(code: "bad_params", message: "") == ErrorText(title: "error_bad_params"))
        // The same title whatever the engine's wording: disconnected, timed out, not connected.
        for message in ["device unavailable: printer disconnected", "timed out: no answer", "printer ble:AA is not connected"] {
            #expect(ErrorText(code: "device_unavailable", message: message, hint: "run device.scan") == ErrorText(title: "error_device_unavailable"))
        }
        #expect(ErrorText(code: "cancelled", message: "print cancelled") == ErrorText(title: "error_cancelled"))
        #expect(ErrorText(code: "no_document", message: "no document is open", hint: "run doc.new") == ErrorText(title: "error_no_document"))
    }

    @Test func aPrinterErrorKeepsThePrintersHint() {
        #expect(
            ErrorText(code: "device_error", message: "printer error: cover open", hint: "close the cover")
                == ErrorText(title: "error_device_error", detail: "printer error: cover open", hint: "close the cover"))
        #expect(
            ErrorText(code: "device_error", message: "the printer driver panicked: boom", hint: "")
                == ErrorText(title: "error_device_error", detail: "the printer driver panicked: boom"))
    }

    @Test func anUnknownCodeFallsBackToTheEngineMessage() {
        #expect(ErrorText(code: "out_of_tape", message: "the tape ran out", hint: "load a roll") == ErrorText(title: "error_unknown", detail: "the tape ran out"))
        #expect(ErrorText(code: "out_of_tape", message: "") == ErrorText(title: "error_unknown", detail: "out_of_tape"))
        #expect(ErrorText(code: "", message: nil) == ErrorText(title: "error_unknown"))
    }

    @Test func bluetoothExplainsAnUnavailablePrinterOnly() {
        #expect(ErrorText(code: "device_unavailable", message: "x", bluetooth: .denied) == ErrorText(title: "ble_denied"))
        #expect(ErrorText(code: "device_unavailable", message: "x", bluetooth: .off) == ErrorText(title: "error_bluetooth_off"))
        #expect(ErrorText(code: "bad_params", message: "x", bluetooth: .off) == ErrorText(title: "error_bad_params", detail: "x"))
    }

    @Test func thrownFailuresAndJobErrorsUseTheSameMapping() {
        let failure = CommandFailure(code: "device_error", message: "cannot render page 2 of record 3: bad image", hint: nil)
        #expect(ErrorText(failure) == ErrorText(title: "error_device_error", detail: "cannot render page 2 of record 3: bad image"))
        #expect(ErrorText(CocoaError(.fileNoSuchFile)).title == "error_unknown")
        #expect(ErrorText(CocoaError(.fileNoSuchFile)).detail?.isEmpty == false)
        #expect(
            ErrorText(job: ["code": "internal", "message": "the print worker stopped unexpectedly"])
                == ErrorText(title: "error_internal", detail: "the print worker stopped unexpectedly"))
        #expect(ErrorText(job: nil) == nil)
    }

    @MainActor
    @Test func theShellNamesBluetoothForBluetoothPrintersOnly() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("labely-errors-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: dir) }
        let defaults = try #require(UserDefaults(suiteName: "labely-errors-\(UUID().uuidString)"))
        let app = AppState(engine: Engine(dataDir: dir.path, ble: nil), labelsDir: dir.appendingPathComponent("labels"), defaults: defaults, debug: true)
        app.bluetoothProblem = { .off }
        let gone = CommandFailure(code: "device_unavailable", message: "device unavailable: Bluetooth is off", hint: nil)
        #expect(app.errorText(gone, address: "ble:AA:BB").title == "error_bluetooth_off")
        #expect(app.errorText(gone, address: "tcp:192.168.1.50").title == "error_device_unavailable")
        #expect(app.errorText(gone, address: nil).title == "error_device_unavailable")
    }

    /// The catalog is the app's, so the kit cannot ask it for text; every key the mapping can
    /// give must be there, in every language.
    @Test func everyTitleIsInTheStringCatalogInEveryLanguage() throws {
        let catalog = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("Labely/Labely/Localizable.xcstrings")
        let strings = try #require(try JSON(parsing: String(contentsOf: catalog, encoding: .utf8))["strings"])
        let languages = ["en", "de", "es", "fr", "hu", "it", "nl", "pl", "pt-BR", "ru"]
        let keys = ErrorText.codes.map { "error_\($0)" } + [ErrorText.unknown, ErrorText.bluetoothOff, ErrorText.bluetoothDenied, ErrorText.detailFormat, ErrorText.fileTooLarge]
        for key in keys {
            for language in languages {
                let value = strings[key]?["localizations"]?[language]?["stringUnit"]?["value"]?.string
                #expect(value?.isEmpty == false, "\(key) in \(language)")
            }
        }
    }
}
