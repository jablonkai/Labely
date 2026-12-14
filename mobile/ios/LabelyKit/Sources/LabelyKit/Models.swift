import CoreGraphics
import Foundation

// Typed views of the engine's JSON results, as `Models.kt` on Android. Only what the shell
// displays is read.

public struct Template: Sendable, Equatable, Identifiable {
    public let ref: String
    public let name: String
    public let folder: String
    public let starter: Bool
    public let widthMm: Double
    public let heightMm: Double
    /// Starter category (`kitchen`, `office`, `cables`, `shipping`, `events`); nil for the library.
    public var category: String?
    /// Fits the loaded roll; nil when no roll was recognised.
    public var fits: Bool?

    public var id: String { ref }

    static func list(_ r: JSON) -> [Template] {
        (r["templates"]?.objects ?? []).compactMap { t in
            guard let ref = t["ref"]?.string else { return nil }
            return Template(
                ref: ref,
                name: t["name"]?.string ?? "",
                folder: t["folder"]?.string ?? "",
                starter: t["starter"]?.bool ?? false,
                widthMm: t["width_mm"]?.double ?? 0,
                heightMm: t["height_mm"]?.double ?? 0,
                category: t["category"]?.string,
                fits: t["fits"]?.bool
            )
        }
    }
}

public struct LabelInfo: Sendable, Equatable {
    public let widthMm: Double
    public let heightMm: Double
    public let media: String
    public let printerModel: String?
    public let density: Int?
    public var cornerRadiusMm = 0.0
    /// The length follows the content on continuous paper (`fit_length`); nil when it is fixed.
    public var fit: FitLength?

    /// Whether each label is printed as long as its content: the fit is set and the paper is
    /// continuous.
    public var fitsLength: Bool { fit != nil && media == "continuous" }
    /// The cable-label tail (`tail`): blank media at one edge that wraps the cable; nil
    /// without one.
    public var tail: Tail?

    /// The tail area in mm, or nil without a tail.
    public var tailRect: CGRect? {
        guard let t = tail else { return nil }
        let n = t.lengthMm
        switch t.side {
        case "top": return CGRect(x: 0, y: 0, width: widthMm, height: n)
        case "left": return CGRect(x: 0, y: 0, width: n, height: heightMm)
        case "right": return CGRect(x: widthMm - n, y: 0, width: n, height: heightMm)
        default: return CGRect(x: 0, y: heightMm - n, width: widthMm, height: n)
        }
    }

    /// Length of a tail switched on in the settings: a third of the height (a new tail is at
    /// the bottom), in whole mm when that leaves room.
    public var defaultTailMm: Double {
        let third = heightMm / 3
        let whole = third.rounded()
        return whole > 0 && whole < heightMm ? whole : third
    }
}

/// The tail of a cable label: `lengthMm` deep at `side` (`top`, `bottom`, `left`, `right`),
/// part of the label size.
public struct Tail: Sendable, Equatable {
    public static let sides = ["top", "bottom", "left", "right"]

    public let side: String
    public let lengthMm: Double

    public init(side: String, lengthMm: Double) {
        self.side = side
        self.lengthMm = lengthMm
    }

    static func from(_ j: JSON?) -> Tail? {
        guard let j, let n = j["length_mm"]?.double else { return nil }
        return Tail(side: j["side"]?.string ?? "bottom", lengthMm: n)
    }
}

/// How a continuous label follows its content: between `minMm` and `maxMm`, `marginMm` after
/// the last printed dot.
public struct FitLength: Sendable, Equatable {
    public let minMm: Double
    public let maxMm: Double
    public let marginMm: Double

    public init(minMm: Double, maxMm: Double, marginMm: Double) {
        self.minMm = minMm
        self.maxMm = maxMm
        self.marginMm = marginMm
    }

    static func from(_ j: JSON?) -> FitLength? {
        guard let j, let min = j["min_mm"]?.double, let max = j["max_mm"]?.double else { return nil }
        return FitLength(minMm: min, maxMm: max, marginMm: j["margin_mm"]?.double ?? 0)
    }
}

/// One element of the document, with the raw JSON for kind-specific properties.
public struct Element: Sendable, Equatable, Identifiable {
    public let id: Int64
    public let type: String
    public let name: String?
    public let xMm: Double
    public let yMm: Double
    public let widthMm: Double
    public let heightMm: Double
    public let locked: Bool
    public let hidden: Bool
    public let raw: JSON

    public var text: String? { raw["text"]?.string }
    public var data: String? { raw["data"]?.string }
    public var fontSizePt: Double { raw["font_size_pt"]?.double ?? 10 }
    public var bold: Bool { raw["bold"]?.bool ?? false }
    public var align: String { raw["align"]?.string ?? "left" }
    /// Left out of a label on which all its `{{bindings}}` are empty.
    public var hideWhenEmpty: Bool { raw["hide_when_empty"]?.bool ?? false }
    /// Whether its strings can hold a `{{binding}}` (core `binding::bindable_strings`).
    public var isBindable: Bool { ["text", "barcode", "code2d", "image", "table"].contains(type) }

    public func contains(xMm x: Double, yMm y: Double, slop: Double = 0) -> Bool {
        if type != "line", abs(raw["rotation_deg"]?.double ?? 0) > 0.01 {
            return rotated.contains(CGPoint(x: x, y: y), slop: slop)
        }
        // A line's width and height may be negative.
        let (x0, x1) = (min(xMm, xMm + widthMm), max(xMm, xMm + widthMm))
        let (y0, y1) = (min(yMm, yMm + heightMm), max(yMm, yMm + heightMm))
        return x >= x0 - slop && x <= x1 + slop && y >= y0 - slop && y <= y1 + slop
    }

    static func from(_ o: JSON) -> Element? {
        guard let id = o["id"]?.int64 else { return nil }
        let name = o["name"]?.string
        return Element(
            id: id,
            type: o["type"]?.string ?? "",
            name: name?.isEmpty == false ? name : nil,
            xMm: o["x_mm"]?.double ?? 0,
            yMm: o["y_mm"]?.double ?? 0,
            widthMm: o["width_mm"]?.double ?? 0,
            heightMm: o["height_mm"]?.double ?? 0,
            locked: o["locked"]?.bool ?? false,
            hidden: o["hidden"]?.bool ?? false,
            raw: o
        )
    }
}

/// `doc.get` result. Elements are bottom-first, as drawn.
public struct Doc: Sendable, Equatable {
    public let docId: String
    public let name: String
    public var path: String?
    public let dirty: Bool
    public let canUndo: Bool
    public let canRedo: Bool
    public let label: LabelInfo
    public let elements: [Element]
    /// `{{name}}` variables of the document.
    public var variables: [String: String] = [:]
    /// The variables asked for at print time (`ask_at_print`), by name.
    public var asked: [AskedVariable] = []
    /// The embedded image assets by key, as `element.paste` takes them.
    public var assets: [String: JSON] = [:]

    static func from(_ r: JSON) throws -> Doc {
        guard let docId = r["doc_id"]?.string, let d = r["document"], let l = d["label"] else {
            throw CommandFailure(code: "internal", message: "doc.get returned no document", hint: nil)
        }
        let page = d["pages"]?.objects.first
        let path = r["path"]?.string
        let model = l["printer_model"]?.string
        let variables = (d["variables"]?.object ?? [:]).compactMapValues(\.string)
        return Doc(
            docId: docId,
            name: d["name"]?.string ?? "",
            path: path?.isEmpty == false ? path : nil,
            dirty: r["dirty"]?.bool ?? false,
            canUndo: r["can_undo"]?.bool ?? false,
            canRedo: r["can_redo"]?.bool ?? false,
            label: LabelInfo(
                widthMm: l["width_mm"]?.double ?? 0,
                heightMm: l["height_mm"]?.double ?? 0,
                media: l["media"]?.string ?? "gap",
                printerModel: model?.isEmpty == false ? model : nil,
                density: l["density"]?.int,
                cornerRadiusMm: l["corner_radius_mm"]?.double ?? 0,
                fit: FitLength.from(l["fit_length"]),
                tail: Tail.from(l["tail"])
            ),
            elements: (page?["elements"]?.objects ?? []).compactMap(Element.from),
            variables: variables,
            asked: AskedVariable.list(d["ask_at_print"]?.object ?? [:], variables),
            assets: d["assets"]?.object ?? [:]
        )
    }
}

/// A variable the print sheet asks for: the `label` of its field and the document's `value`
/// as the default.
public struct AskedVariable: Sendable, Equatable {
    public let name: String
    public let label: String
    public let value: String

    public init(name: String, label: String, value: String) {
        self.name = name
        self.label = label
        self.value = value
    }

    /// The document's `ask_at_print` map; a name without a variable is left out, as the engine
    /// does.
    static func list(_ ask: [String: JSON], _ variables: [String: String]) -> [AskedVariable] {
        ask.keys.sorted().compactMap { name in
            guard let value = variables[name] else { return nil }
            let label = ask[name]?["label"]?.string ?? ""
            return AskedVariable(name: name, label: label.isEmpty ? name : label, value: value)
        }
    }
}

public struct Model: Sendable, Equatable, Codable {
    public let id: String
    public let name: String
    public let densityMin: Int
    public let densityMax: Int
    public let densityDefault: Int
    public var dpi = 203
    /// Dots of the printhead; with `dpi`, the widest line it prints.
    public var headDots = 0
    public var maxWidthMm = 0.0
    /// Prints 16 gray levels (`grayscale` in print.submit). Optional so models saved
    /// before it still decode.
    public var gray: Bool?

    /// The model prints gray levels.
    public var printsGray: Bool { gray == true }

    /// Prints red and black: elements whose `color` is red print red. Optional so models
    /// saved before it still decode.
    public var red: Bool?

    /// The model prints red.
    public var printsRed: Bool { red == true }

    /// Cuts the cutter makes (`cut` in print.submit): `partial`, `full`, `half`. Optional so
    /// models saved before it still decode.
    public var cut: [String]?

    /// The cuts the model offers; empty without a cutter.
    public var cuts: [String] { cut ?? [] }

    /// Width the printhead covers, in millimetres; 0 when unknown.
    public var headMm: Double { dpi > 0 ? Double(headDots) * 25.4 / Double(dpi) : 0 }

    static func from(_ m: JSON) -> Model? {
        guard m.object != nil else { return nil }
        return Model(
            id: m["id"]?.string ?? "",
            name: m["name"]?.string ?? "",
            densityMin: m["density_min"]?.int ?? 1,
            densityMax: m["density_max"]?.int ?? 5,
            densityDefault: m["density_default"]?.int ?? 3,
            dpi: m["dpi"]?.int ?? 203,
            headDots: m["head_dots"]?.int ?? 0,
            maxWidthMm: m["max_width_mm"]?.double ?? 0,
            gray: m["gray"]?.bool ?? false,
            red: m["red"]?.bool ?? false,
            cut: m["cut"]?.array?.compactMap(\.string)
        )
    }
}

/// `device.connect` / `device.list` entry.
public struct Device: Sendable, Equatable {
    public let address: String
    public let name: String
    public let connected: Bool
    public let model: Model?
    public let firmware: String?
    public let serial: String?

    static func from(_ o: JSON) -> Device? {
        guard let address = o["address"]?.string else { return nil }
        let model = o["model"].flatMap(Model.from)
        let firmware = o["firmware"]?.string
        let serial = o["serial"]?.string
        return Device(
            address: address,
            name: o["name"]?.string ?? "",
            connected: o["connected"]?.bool ?? false,
            model: model,
            firmware: firmware?.isEmpty == false ? firmware : nil,
            serial: serial?.isEmpty == false ? serial : nil
        )
    }
}

/// The RFID tag of the loaded roll, as the printer reports it.
public struct PaperTag: Sendable, Equatable {
    public let barcode: String
    public let total: Int
    public let used: Int
    public let media: String?

    public var remaining: Int { max(total - used, 0) }

    static func from(_ p: JSON?) -> PaperTag? {
        guard let p, let barcode = p["barcode"]?.string else { return nil }
        return PaperTag(barcode: barcode, total: p["total"]?.int ?? 0, used: p["used"]?.int ?? 0, media: p["media"]?.string)
    }
}

public struct DeviceStatus: Sendable, Equatable {
    public let batteryPercent: Int?
    public let paperPresent: Bool?
    public var lidClosed: Bool?
    public var paper: PaperTag?

    static func from(_ r: JSON) -> DeviceStatus {
        let s = r["status"] ?? [:]
        return DeviceStatus(
            batteryPercent: s["battery_percent"]?.int, paperPresent: s["paper_present"]?.bool,
            lidClosed: s["lid_closed"]?.bool, paper: PaperTag.from(s["paper"])
        )
    }
}

/// `device.settings`: only what the printer reports is set.
public struct PrinterSettings: Sendable, Equatable {
    /// Auto power-off level 1–4 (NIIMBOT: 15, 30, 45, 60 minutes).
    public let autoOffLevel: Int?
    public let soundPower: Bool?
    public let soundBluetooth: Bool?

    public static let autoOffLevels = 1...4

    public var isEmpty: Bool { autoOffLevel == nil && soundPower == nil && soundBluetooth == nil }

    static func from(_ r: JSON) -> PrinterSettings {
        let s = r["settings"] ?? [:]
        return PrinterSettings(
            autoOffLevel: s["auto_off_level"]?.int, soundPower: s["sound_power"]?.bool, soundBluetooth: s["sound_bluetooth"]?.bool
        )
    }
}

/// `data.get` without its rows: the attached data source.
public struct DataInfo: Sendable, Equatable {
    /// File name the data came from; none for CSV attached as text.
    public let origin: String?
    public let columns: [String]
    public let rowCount: Int

    static func from(_ r: JSON) -> DataInfo? {
        guard r["attached"]?.bool == true else { return nil }
        let origin = r["origin"]?.string
        return DataInfo(
            origin: origin?.isEmpty == false ? origin : nil,
            columns: (r["columns"]?.array ?? []).compactMap(\.string),
            rowCount: r["row_count"]?.int ?? 0
        )
    }

    static func rows(_ r: JSON) -> [[String]] {
        (r["rows"]?.array ?? []).map { ($0.array ?? []).map { $0.string ?? "" } }
    }
}

/// `doc.check` issue.
public struct CheckIssue: Sendable, Equatable {
    public let rule: String
    public let severity: String
    public let message: String
    public let elementId: Int64?
    public var hint = ""
    /// The cause on its own; `encode_failed` has it.
    public var detail: String?

    /// The code is not encoded: `encode_failed`, or GS1 data that breaks the AI table
    /// (`gs1_data` as an error; an AI outside the table is only a warning, ADR-0056).
    public var blocksEncoding: Bool {
        rule == "encode_failed" || (rule == "gs1_data" && severity == "error")
    }

    static func list(_ r: JSON) -> [CheckIssue] {
        (r["issues"]?.objects ?? []).map {
            CheckIssue(
                rule: $0["rule"]?.string ?? "", severity: $0["severity"]?.string ?? "", message: $0["message"]?.string ?? "",
                elementId: $0["element_id"]?.int64, hint: $0["hint"]?.string ?? "", detail: $0["detail"]?.string
            )
        }
    }
}

public struct HistoryEntry: Sendable, Equatable, Identifiable {
    public let id: String
    public let printedAt: String
    public let docName: String
    public let pages: Int
    public let state: String
    public var address = ""
    public var model: String?
    public var error: String?
    /// Distinct labels of the job and copies of each: `labels × copies` pages were asked for.
    public var labels = 0
    public var copies = 1
    /// Whether the printed document was kept, so it can be opened and printed again.
    public var hasFile = false

    /// Pages the job asked for.
    public var pagesTotal: Int { max(labels * copies, pages) }
    /// A job that stopped before its last page can be continued.
    public var partial: Bool { state != "done" && pages > 0 && pages < pagesTotal }

    static func list(_ r: JSON) -> [HistoryEntry] {
        (r["entries"]?.objects ?? []).compactMap { e in
            guard let id = e["id"]?.idString else { return nil }
            return HistoryEntry(
                id: id,
                printedAt: e["printed_at"]?.string ?? "",
                docName: e["doc_name"]?.string ?? "",
                pages: e["pages_printed"]?.int ?? 0,
                state: e["state"]?.string ?? "",
                address: e["address"]?.string ?? "",
                model: e["model"]?.string,
                error: e["error"]?.string,
                labels: e["labels"]?.int ?? 0,
                copies: e["copies"]?.int ?? 1,
                hasFile: e["file"]?.string != nil
            )
        }
    }
}

/// A label paper of the library (`paper.list`): `std:` bundled, `my:` the user's.
public struct Paper: Sendable, Equatable, Identifiable {
    public let id: String
    public let name: String
    public let widthMm: Double
    public let heightMm: Double
    public let cornerRadiusMm: Double
    public let media: String
    public let custom: Bool
    /// RFID barcodes linked to this paper.
    public let barcodes: [String]

    static func from(_ p: JSON?) -> Paper? {
        guard let p, let id = p["id"]?.string else { return nil }
        return Paper(
            id: id,
            name: p["name"]?.string ?? "",
            widthMm: p["width_mm"]?.double ?? 0,
            heightMm: p["height_mm"]?.double ?? 0,
            cornerRadiusMm: p["corner_radius_mm"]?.double ?? 0,
            media: p["media"]?.string ?? "gap",
            custom: p["custom"]?.bool ?? false,
            barcodes: (p["barcodes"]?.array ?? []).compactMap(\.string)
        )
    }

    static func list(_ r: JSON) -> [Paper] {
        (r["papers"]?.objects ?? []).compactMap { from($0) }
    }
}

/// `paper.detect`: the roll in the printer and how it compares with the label.
public struct PaperDetect: Sendable, Equatable {
    public let rfid: Bool
    public let barcode: String?
    public let media: String?
    public let remaining: Int?
    /// The paper the roll's barcode is linked to; none for an unknown roll.
    public let paper: Paper?
    public let matchesLabel: Bool?

    static func from(_ r: JSON) -> PaperDetect {
        PaperDetect(
            rfid: r["rfid"]?.bool ?? false, barcode: r["barcode"]?.string, media: r["media"]?.string,
            remaining: r["remaining"]?.int, paper: Paper.from(r["paper"]), matchesLabel: r["matches_label"]?.bool
        )
    }
}

/// A job of the print queue (`job.list` and the pushed job changes).
public struct PrintJob: Sendable, Equatable, Identifiable {
    public let id: String
    public let state: String
    public let address: String
    public let docName: String
    public let pagesDone: Int
    public let pagesTotal: Int
    public let error: ErrorText?

    public var finished: Bool { Engine.finished.contains(state) }

    /// Whether `jobs` hold one that is printing, or one that will while the queue is not `paused`.
    public static func active(_ jobs: [PrintJob], paused: Bool) -> Bool {
        jobs.contains { $0.state == "printing" || ($0.state == "queued" && !paused) }
    }

    static func from(_ j: JSON) -> PrintJob? {
        guard let id = j["id"]?.idString else { return nil }
        return PrintJob(
            id: id, state: j["state"]?.string ?? "", address: j["address"]?.string ?? "",
            docName: j["doc_name"]?.string ?? "", pagesDone: j["pages_done"]?.int ?? 0,
            pagesTotal: j["pages_total"]?.int ?? 0, error: ErrorText(job: j["error"])
        )
    }
}

/// How a serial writes its number (`kind` of `data.set_serial`, ADR-0059).
public enum SerialKind: String, Sendable, CaseIterable {
    case decimal
    case hexUpper = "hex_upper"
    case hexLower = "hex_lower"
    case alphaUpper = "alpha_upper"
    case alphaLower = "alpha_lower"

    /// Letters: 1 = A, 27 = AA; never padded, nothing below A.
    public var isAlpha: Bool { self == .alphaUpper || self == .alphaLower }

    /// `v` written in this kind, as the engine's `SerialKind::format`.
    public func format(_ v: Int, digits: Int) -> String {
        let sign = v < 0 ? "-" : ""
        let mag = v.magnitude
        func pad(_ t: String) -> String { String(repeating: "0", count: max(digits - t.count, 0)) + t }
        switch self {
        case .decimal: return sign + pad(String(mag))
        case .hexUpper: return sign + pad(String(mag, radix: 16, uppercase: true))
        case .hexLower: return sign + pad(String(mag, radix: 16))
        case .alphaUpper, .alphaLower:
            guard v >= 1 else { return "" }
            let base = self == .alphaUpper ? 65 : 97
            var x = mag
            var out: [Character] = []
            while x > 0 {
                x -= 1
                out.append(Character(UnicodeScalar(UInt8(base) + UInt8(x % 26))))
                x /= 26
            }
            return String(out.reversed())
        }
    }
}

/// When a serial starts again (`restart` of `data.set_serial`).
public enum SerialRestart: String, Sendable {
    /// One value per label of the job; the copies of a label are alike.
    case job
    /// The copies of each record count from `start`; the next record starts again.
    case record
}

/// A serial counter of the document (`data.set_serial`).
public struct Serial: Sendable, Equatable, Identifiable {
    public var name: String
    public var start = 1
    public var step = 1
    public var digits = 0
    public var prefix = ""
    public var suffix = ""
    public var kind = SerialKind.decimal
    public var restart = SerialRestart.job

    public var id: String { name }

    public init(
        name: String, start: Int = 1, step: Int = 1, digits: Int = 0, prefix: String = "", suffix: String = "",
        kind: SerialKind = .decimal, restart: SerialRestart = .job
    ) {
        self.name = name
        self.start = start
        self.step = step
        self.digits = digits
        self.prefix = prefix
        self.suffix = suffix
        self.kind = kind
        self.restart = restart
    }

    /// The value at counter position `n` (0-based: the label, or with `restart: record` the
    /// copy of its record), as the engine prints it. Saturates instead of overflowing.
    public func value(_ n: Int) -> String {
        let (mul, o1) = step.multipliedReportingOverflow(by: n)
        let m = o1 ? (step < 0 ? Int.min : Int.max) : mul
        let (sum, o2) = start.addingReportingOverflow(m)
        let v = o2 ? (m < 0 ? Int.min : Int.max) : sum
        return prefix + kind.format(v, digits: kind.isAlpha ? 0 : digits) + suffix
    }

    static func list(_ r: JSON) -> [Serial] {
        (r["serials"]?.object ?? [:]).map { name, s in
            Serial(
                name: name, start: s["start"]?.int ?? 1, step: s["step"]?.int ?? 1, digits: s["digits"]?.int ?? 0,
                prefix: s["prefix"]?.string ?? "", suffix: s["suffix"]?.string ?? "",
                kind: s["kind"]?.string.flatMap(SerialKind.init(rawValue:)) ?? .decimal,
                restart: s["restart"]?.string.flatMap(SerialRestart.init(rawValue:)) ?? .job
            )
        }
        .sorted { $0.name < $1.name }
    }
}
