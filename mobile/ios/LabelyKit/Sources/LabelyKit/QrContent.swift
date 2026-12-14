import Foundation

/// The content of a 2D code as `qr.parse` reads it and `qr.build` writes it (ADR-0060): the
/// kind, its text fields by name, and the Wi-Fi security and hidden flag. Android:
/// `QrContent` in `EditorLogic.kt`.
public struct QrContent: Equatable, Sendable {
    /// The 2D symbologies with the content helper; the GS1 codes have their own rules.
    public static let symbologies: Set<String> = ["qr", "data_matrix", "aztec"]
    /// The content types, in the order the sheet offers them.
    public static let kinds = ["text", "url", "wifi", "contact", "email", "phone", "sms"]
    /// Wi-Fi security values.
    public static let security = ["wpa", "wep", "nopass"]
    /// The fields that span lines.
    public static let multiline: Set<String> = ["text", "address", "message"]

    /// The text fields of each content type, in order.
    public static func fields(_ kind: String) -> [String] {
        switch kind {
        case "text": ["text"]
        case "url": ["url"]
        case "wifi": ["ssid", "password"]
        case "contact": ["name", "organisation", "phone", "email", "address"]
        case "email": ["email", "subject", "message"]
        case "phone": ["phone"]
        case "sms": ["phone", "message"]
        default: []
        }
    }

    public var kind: String
    public var fields: [String: String]
    public var security: String
    public var hidden: Bool

    public init(kind: String = "text", fields: [String: String] = [:], security: String = "wpa", hidden: Bool = false) {
        self.kind = kind
        self.fields = fields
        self.security = security
        self.hidden = hidden
    }

    public subscript(field: String) -> String {
        get { fields[field] ?? "" }
        set { fields[field] = newValue.isEmpty ? nil : newValue }
    }

    /// The fields shown for `kind`: an open network has no password.
    public var shown: [String] {
        Self.fields(kind).filter { !(kind == "wifi" && $0 == "password" && security == "nopass") }
    }

    /// The params of `qr.build`.
    var params: JSON {
        var o: [String: JSON] = ["kind": JSON(kind)]
        for f in Self.fields(kind) { o[f] = JSON(self[f]) }
        if kind == "wifi" {
            o["security"] = JSON(security)
            o["hidden"] = .bool(hidden)
        }
        return .object(o)
    }

    init(json c: JSON) {
        let names = Set(Self.kinds.flatMap(Self.fields))
        var fields: [String: String] = [:]
        for n in names { if let v = c[n]?.string, !v.isEmpty { fields[n] = v } }
        self.init(kind: c["kind"]?.string ?? "text", fields: fields, security: c["security"]?.string ?? "wpa", hidden: c["hidden"]?.bool ?? false)
    }
}

/// A field problem of `qr.parse` or `qr.build`; errors are `empty`, `email` and `phone`.
public struct QrProblem: Equatable, Sendable {
    public let field: String
    public let kind: String
    public var isError: Bool { ["empty", "email", "phone"].contains(kind) }

    public init(field: String, kind: String) {
        self.field = field
        self.kind = kind
    }

    static func list(_ r: JSON) -> [QrProblem] {
        r["problems"]?.objects.compactMap { p in
            guard let f = p["field"]?.string, let k = p["kind"]?.string else { return nil }
            return QrProblem(field: f, kind: k)
        } ?? []
    }
}

/// A 2D code's data read as content: `exact` when building `content` gives the data back, so
/// the sheet rewrites the data only when a field is edited.
public struct QrRead: Equatable, Sendable {
    public var content: QrContent
    public var exact: Bool
    public var problems: [QrProblem]

    public init(content: QrContent, exact: Bool, problems: [QrProblem]) {
        self.content = content
        self.exact = exact
        self.problems = problems
    }
}

extension EditorState {
    /// Read a 2D code's `data` as Wi-Fi, contact, e-mail, phone, SMS, link or text.
    public func readQr(_ data: String) async -> QrRead? {
        guard let r = try? await engine.call("qr.parse", ["data": JSON(data)]),
              let c = r["content"] else { return nil }
        return QrRead(content: QrContent(json: c), exact: r["exact"]?.bool ?? false, problems: QrProblem.list(r))
    }

    /// The escaped data of `content` and the problems of its fields; the element is not changed.
    public func buildQr(_ content: QrContent) async -> (data: String, problems: [QrProblem])? {
        guard let r = try? await engine.call("qr.build", content.params),
              let data = r["data"]?.string else { return nil }
        return (data, QrProblem.list(r))
    }
}
