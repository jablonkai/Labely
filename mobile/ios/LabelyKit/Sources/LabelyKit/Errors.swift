import Foundation

/// Why Bluetooth cannot be used now. The shell knows this itself; the engine only says
/// `device_unavailable`.
public enum BluetoothProblem: Sendable, Equatable {
    case denied
    case off
}

/// What a failure shows (#101), as `ErrorText` on Android: a title in the user's language,
/// picked by the stable error code and never by the engine's English message; that message as
/// `detail` where the title does not say it all; and the printer's own advice as `hint`. The
/// app turns it into text, because the string catalog is the app's.
public struct ErrorText: Sendable, Equatable {
    /// The `Localizable.xcstrings` key of the title; the Android string name (ADR-0032).
    public let title: String
    public let detail: String?
    public let hint: String?

    public init(title: String, detail: String? = nil, hint: String? = nil) {
        self.title = title
        self.detail = detail
        self.hint = hint
    }

    /// The stable error codes (docs/agents/usage.md); each has the title `error_<code>`.
    public static let codes: Set<String> = [
        "unknown_command", "bad_params", "disabled", "no_document", "not_found", "device_unavailable",
        "device_error", "cancelled", "forbidden", "internal",
    ]
    /// The title of a code this version does not know, and of a failure that is not the engine's.
    public static let unknown = "error_unknown"
    public static let bluetoothOff = "error_bluetooth_off"
    public static let bluetoothDenied = "ble_denied"
    /// A picked file over the app's limit.
    public static let fileTooLarge = "file_too_large"
    /// The format that joins a title and its detail.
    public static let detailFormat = "error_detail"

    /// Codes whose title says it all: the engine's English message would add nothing.
    private static let plain: Set<String> = ["device_unavailable", "cancelled", "no_document"]

    /// The text for an error of the engine envelope. `bluetooth` is what the shell knows about
    /// Bluetooth when the call needed it; it explains a `device_unavailable`. A code this
    /// version does not know shows the engine's `message` under a general title.
    public init(code: String, message: String?, hint: String? = nil, bluetooth: BluetoothProblem? = nil) {
        let detail = message.flatMap { $0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : $0 }
        if code == "device_unavailable", let bluetooth {
            self.init(title: bluetooth == .denied ? Self.bluetoothDenied : Self.bluetoothOff)
        } else if !Self.codes.contains(code) {
            self.init(title: Self.unknown, detail: detail ?? (code.isEmpty ? nil : code))
        } else if Self.plain.contains(code) {
            self.init(title: "error_\(code)")
        } else {
            // Only a printer's hint is for the user; the others tell an agent which command to run.
            let advice = code == "device_error" ? hint.flatMap { $0.isEmpty ? nil : $0 } : nil
            self.init(title: "error_\(code)", detail: detail, hint: advice)
        }
    }

    /// The text for anything thrown: a `CommandFailure` by its code, the rest with its own message.
    public init(_ error: any Error, bluetooth: BluetoothProblem? = nil) {
        if let e = error as? CommandFailure {
            self.init(code: e.code, message: e.message, hint: e.hint, bluetooth: bluetooth)
        } else if error is FileTooLarge {
            self.init(title: Self.fileTooLarge)
        } else {
            self.init(title: Self.unknown, detail: error.localizedDescription)
        }
    }

    /// The text for the `error` object of a job, or nil when it has none.
    public init?(job error: JSON?) {
        guard let error, error["code"] != nil || error["message"] != nil else { return nil }
        self.init(code: error["code"]?.string ?? "internal", message: error["message"]?.string, hint: error["hint"]?.string)
    }
}
