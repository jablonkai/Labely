import CoreGraphics
import Foundation
import Observation

public enum AppTab: Sendable, CaseIterable {
    case home, templates, history, printers, settings
}

/// A saved label as Home lists it: its file with the name and size last read from it.
public struct Recent: Sendable, Equatable, Codable, Identifiable {
    public let path: String
    public let name: String
    public let widthMm: Double
    public let heightMm: Double

    public var id: String { path }

    public init(path: String, name: String, widthMm: Double, heightMm: Double) {
        self.path = path
        self.name = name
        self.widthMm = widthMm
        self.heightMm = heightMm
    }
}

/// A printer the user connected to before, remembered across launches.
public struct KnownPrinter: Sendable, Equatable, Codable, Identifiable {
    public let address: String
    public let name: String

    public var id: String { address }

    public init(address: String, name: String) {
        self.address = address
        self.name = name
    }
}

/// A one-line message for the toast. The shell localises the fixed ones.
public enum Notice: Sendable, Equatable {
    case text(String)
    /// A failure, worded by its error code (#101).
    case failure(ErrorText)
    case printerLost
    case calibrated
    /// More than `ImageImport.maxDataImages` pictures were picked (#344).
    case picturesLeftOut
    /// A share link opened as a new label (ADR-0057).
    case linkOpened
}

/// Everything the screens show, read from the engine, as `AppState` on Android (ADR-0027).
/// The SwiftUI views only read it and call its methods.
@MainActor
@Observable
public final class AppState {
    /// Label sizes offered on the home screen and in the new-label sheet, in millimetres.
    public static let presetSizes: [(Double, Double)] = [(50, 30), (40, 30), (30, 15), (50, 50), (40, 12), (70, 40)]
    /// The model new labels are made for until a printer is connected.
    public static let defaultModel = "niimbot.b21_pro"
    /// The B21 Pro simulator, offered in debug builds so the app works without a printer.
    public static let simAddress = "sim:niimbot.b21_pro"
    /// `busy` while scanning.
    public static let scanning = "scan"
    public static let thumbDpi = 203

    /// The prefix of a Bluetooth printer address.
    private static let ble = "ble:"
    private static let scanMs = 5000
    /// Label thumbnails kept in memory; the Home rows load theirs as they come on screen.
    private static let maxLabelThumbs = 64
    private static let maxKnown = 8

    public let engine: Engine
    /// Where labels are saved; App Intents address labels by their file name here (ADR-0033).
    public let labelsDir: URL
    public let debug: Bool
    /// Name of a new blank label, in the user's language.
    public var newLabelName = "Label"
    @ObservationIgnored private let defaults: UserDefaults

    public var tab: AppTab = .home
    public internal(set) var templates: [Template] = []
    public internal(set) var thumbs: [String: CGImage] = [:]
    /// Every label saved in `labelsDir`, most recently used first (#93). The list is stored, so
    /// the name and size of a label are read from its file only once; `syncLabels` keeps it in
    /// step with the folder.
    public internal(set) var recents: [Recent] = []
    /// Paths of the label thumbnails in `thumbs`, least recently shown first.
    @ObservationIgnored private var labelThumbs: [String] = []
    /// The Home rows waiting for their thumbnail, and the last of the loads queued for them.
    @ObservationIgnored private var thumbsWanted: Set<String> = []
    @ObservationIgnored private var thumbQueue: Task<Void, Never>?
    /// Files in `labelsDir` the engine could not open; not tried again in this session.
    @ObservationIgnored private var unreadable: Set<String> = []
    public internal(set) var known: [KnownPrinter] = []
    public internal(set) var history: [HistoryEntry] = []

    /// The connected printer and its last status.
    public internal(set) var printer: Device? {
        didSet {
            connection += 1
            printerSettings = nil
            if let m = printer?.model { rememberModel(m) }
        }
    }
    /// Counts the changes of `printer`. A reconnect to the same address is a new connection too, so
    /// an answer of the printer is kept only while this is what it was when the call began (#343).
    @ObservationIgnored private(set) var connection = 0
    public internal(set) var printerStatus: DeviceStatus?
    /// The connected printer's own settings, once `loadPrinterSettings` has read them.
    public internal(set) var printerSettings: PrinterSettings?

    /// Address being connected, or `scanning` while scanning.
    public internal(set) var busy: String?
    public internal(set) var scanResults: [Device]?

    public var message: Notice?
    /// Why Bluetooth cannot be used now, or nil when it can. The app sets it from `CoreBle`;
    /// it explains a `device_unavailable` of a Bluetooth printer (#101).
    @ObservationIgnored public var bluetoothProblem: @MainActor () -> BluetoothProblem? = { nil }

    public internal(set) var editor: EditorState?

    /// Whether App Intents may print (ADR-0033). Off until the user turns it on, like the
    /// studio's "Allow agents to print".
    public var allowAgentPrint = false {
        didSet { defaults.set(allowAgentPrint, forKey: "allow_agent_print") }
    }

    /// Addresses the last assistant scan found (`listPrinters`). An assistant may connect to
    /// these and to the printers the app knows, to no other address (#246).
    @ObservationIgnored var agentFound: Set<String> = []

    /// Whether an assistant may name `address` as its printer.
    func agentMayUse(_ address: String) -> Bool {
        address == printer?.address || known.contains { $0.address == address } || agentFound.contains(address)
            || (debug && address == Self.simAddress)
    }

    /// Units, grid, snapping and the paper behaviour, kept across launches.
    public var prefs = Prefs() {
        didSet {
            CurrentUnit.value = prefs.unit
            if prefs != oldValue { save(prefs, "prefs") }
        }
    }

    /// The print offset last used with the printer at `address`, in mm.
    public func printOffset(_ address: String) -> (x: Double, y: Double) {
        (defaults.double(forKey: "offset_x:\(address)"), defaults.double(forKey: "offset_y:\(address)"))
    }

    public func setPrintOffset(_ address: String, x: Double, y: Double) {
        defaults.set(x, forKey: "offset_x:\(address)")
        defaults.set(y, forKey: "offset_y:\(address)")
    }

    // MARK: Library state (`AppLibrary.swift`)

    /// The printer models the engine knows (cached from earlier runs until they load), with their
    /// resolution and head width.
    public internal(set) var models: [Model] = []
    /// Folders of the template library besides the default one.
    public internal(set) var templateFolders: [String] = []
    /// The paper library as last listed.
    public internal(set) var papers: [Paper] = []
    /// The roll in the connected printer, once read with `detectPaper`.
    public internal(set) var detected: PaperDetect?
    /// The print queue: queued, printing and recently finished jobs, oldest first.
    public internal(set) var jobs: [PrintJob] = []
    public internal(set) var queuePaused = false
    /// Whether a job is printing or about to (#74): the app keeps the phone awake for it. A
    /// paused queue starts no job, so its waiting jobs do not count.
    public var printing: Bool { PrintJob.active(jobs, paused: queuePaused) }
    /// The connect that failed last, for the tips and Try again.
    public internal(set) var connectFailure: ConnectFailure?
    /// Font families the engine has (`font.list`).
    public internal(set) var fonts: [String] = []
    /// The engine's pictograms (`icon.list`) and their thumbnails by name.
    public internal(set) var icons: [IconInfo] = []
    public internal(set) var iconThumbs: [String: CGImage] = [:]
    /// The history entry being printed again: the editor opens its print sheet for it.
    public var reprint: HistoryEntry?

    /// The elements copied last (`EditorArrange.swift`).
    @ObservationIgnored var clip: Clip?

    /// The model new documents and checks use.
    public var modelId: String { printer?.model?.id ?? Self.defaultModel }

    public init(engine: Engine, labelsDir: URL, defaults: UserDefaults = .standard, debug: Bool) {
        self.engine = engine
        self.labelsDir = labelsDir
        self.defaults = defaults
        self.debug = debug
        try? FileManager.default.createDirectory(at: labelsDir, withIntermediateDirectories: true)
        // Picked files a killed app left half-opened (#112); nothing reads them this early.
        for name in (try? FileManager.default.contentsOfDirectory(atPath: labelsDir.path)) ?? [] where name.hasSuffix(Self.partSuffix) {
            try? FileManager.default.removeItem(at: labelsDir.appendingPathComponent(name))
        }
        try? FileManager.default.removeItem(at: PickedFile.importsDir(engine.dataDir))
        recents = loadRecents()
        known = load([KnownPrinter].self, "known") ?? []
        allowAgentPrint = defaults.bool(forKey: "allow_agent_print")
        prefs = load(Prefs.self, "prefs") ?? Prefs()
        CurrentUnit.value = prefs.unit
        models = load([Model].self, "models") ?? []
    }

    /// Follow the engine's printer events and load the lists. Returns the loading task.
    @discardableResult
    public func start() -> Task<Void, Never> {
        let events = engine.devices
        Task { [weak self] in
            for await e in events {
                self?.onDeviceEvent(e)
            }
        }
        let jobEvents = engine.jobEvents
        Task { [weak self] in
            for await _ in jobEvents {
                await self?.refreshJobs()
            }
        }
        return Task {
            await loadModels()
            await loadFonts()
            await loadTemplates()
            await refreshHistory()
            await syncLabels()
        }
    }

    /// A printer event pushed by the engine (ADR-0031): a dropped link or a new status.
    func onDeviceEvent(_ e: JSON) {
        guard let p = printer, e["address"]?.string == p.address else { return }
        if e["connected"]?.bool != true {
            if dropPrinter() { Task { await loadTemplates() } }
            if e["lost"]?.bool == true { message = .printerLost }
        } else if e["status"] != nil {
            printerStatus = DeviceStatus.from(e)
        }
    }

    // MARK: - Templates

    /// Counts `loadTemplates` calls, so the list of an older one never replaces a newer one's.
    @ObservationIgnored private var templatesLoad = 0

    public func loadTemplates() async {
        templatesLoad += 1
        let load = templatesLoad
        await report {
            // With the loaded roll, the templates that fit it come first (`fits`).
            var params: JSON = [:]
            if let id = detected?.paper?.id { params = ["paper": JSON(id)] }
            let r = try await engine.call("template.list", params)
            guard load == templatesLoad else { return }
            templates = Template.list(r)
            templateFolders = (r["folders"]?.array ?? []).compactMap(\.string)
            for t in templates where thumbs[t.ref] == nil {
                await thumbnail(t.ref) { try await self.engine.call("template.new", ["ref": .string(t.ref)]) }
            }
        }
    }

    /// Open a document with `open`, render it small, close it. Failures leave no thumbnail.
    func thumbnail(_ key: String, open: () async throws -> JSON) async {
        guard let docId = try? await open()["doc_id"]?.string else { return }
        if let image = try? await engine.render(dpi: Self.thumbDpi, docId: docId) {
            thumbs[key] = image
        }
        _ = try? await engine.call("doc.close", ["doc_id": .string(docId)])
    }

    /// Load the thumbnail of `r` for a Home row that came on screen. One at a time, and a row
    /// that scrolled away before its turn (a cancelled task) gives it up, so a long list
    /// renders only what is shown.
    public func loadThumb(_ r: Recent) async {
        let path = r.path
        if thumbs[path] != nil { return keepThumb(path, nil) }
        let previous = thumbQueue
        thumbsWanted.insert(path)
        let load = Task {
            await previous?.value
            guard thumbsWanted.contains(path), thumbs[path] == nil else { return }
            await thumbnail(path) { try await self.engine.call("doc.open", ["path": .string(path)]) }
            keepThumb(path, nil)
        }
        thumbQueue = load
        await withTaskCancellationHandler {
            await load.value
        } onCancel: {
            Task { @MainActor in self.thumbsWanted.remove(path) }
        }
        thumbsWanted.remove(path)
    }

    /// Count `path` as the label thumbnail shown last, with `image` if given, and drop the
    /// oldest over `maxLabelThumbs`.
    func keepThumb(_ path: String, _ image: CGImage?) {
        if let image { thumbs[path] = image }
        guard thumbs[path] != nil else { return }
        labelThumbs.removeAll { $0 == path }
        labelThumbs.append(path)
        while labelThumbs.count > Self.maxLabelThumbs {
            thumbs[labelThumbs.removeFirst()] = nil
        }
    }

    func dropThumb(_ path: String) {
        labelThumbs.removeAll { $0 == path }
        thumbs[path] = nil
    }

    @discardableResult
    public func deleteTemplate(_ t: Template) -> Task<Void, Never> {
        Task {
            await report {
                try await engine.call("template.delete", ["ref": .string(t.ref)])
                thumbs[t.ref] = nil
                await loadTemplates()
            }
        }
    }

    // MARK: - Documents

    @discardableResult
    public func newLabel(widthMm: Double, heightMm: Double, media: String = "gap", cornerRadiusMm: Double = 0) -> Task<Void, Never> {
        openWith {
            try await self.engine.call("doc.new", [
                "width_mm": JSON(widthMm),
                "height_mm": JSON(heightMm),
                "media": JSON(media),
                "corner_radius_mm": cornerRadiusMm > 0 ? JSON(cornerRadiusMm) : nil,
                "printer_model": JSON(self.modelId),
                "name": JSON(self.newLabelName),
            ])
        }
    }

    /// Open a template as a new document named `name` (starter names are translated).
    @discardableResult
    public func fromTemplate(_ t: Template, name: String) -> Task<Void, Never> {
        openWith { try await self.engine.call("template.new", ["ref": JSON(t.ref), "name": JSON(name)]) }
    }

    @discardableResult
    public func openRecent(_ r: Recent) -> Task<Void, Never> {
        openWith { try await self.engine.call("doc.open", ["path": JSON(r.path)]) }
    }

    /// Open `r` for printing (ADR-0058): fill in, count and print, with editing locked.
    @discardableResult
    public func openForPrinting(_ r: Recent) -> Task<Void, Never> {
        openWith(forPrinting: true) { try await self.engine.call("doc.open", ["path": JSON(r.path)]) }
    }

    @discardableResult
    public func openHistory(_ h: HistoryEntry) -> Task<Void, Never> {
        openWith { try await self.engine.call("job.history_open", ["id": JSON(h.id)]) }
    }

    /// Open a `.labely` file the user picked, as a copy in app storage (#112). `url` may be
    /// security-scoped (from the file importer). The copy is made under a `.part` name, which
    /// the Home list does not show, and the engine opens that. Only a file that opened is saved
    /// as a label in `labelsDir` and listed in `recents`; the `.part` file is removed either
    /// way, as the engine holds the document in memory once it is open.
    @discardableResult
    public func openFile(_ url: URL) -> Task<Void, Never> {
        openWith {
            let fm = FileManager.default
            let part = self.labelsDir.appendingPathComponent(UUID().uuidString + Self.partSuffix)
            defer { try? fm.removeItem(at: part) }
            try await PickedFile.copy(url, to: part)
            let opened = try await self.engine.call("doc.open", ["path": JSON(part.path)])
            guard let docId = opened["doc_id"]?.string else { return opened }
            let path = self.newDocURL().path
            do {
                try await self.engine.call("doc.save", ["doc_id": JSON(docId), "path": JSON(path)])
                let d = try Doc.from(try await self.engine.call("doc.get", ["doc_id": JSON(docId)]))
                self.remember(Recent(path: path, name: d.name, widthMm: d.label.widthMm, heightMm: d.label.heightMm), preview: nil)
            } catch {
                _ = try? await self.engine.call("doc.close", ["doc_id": JSON(docId)])
                try? fm.removeItem(atPath: path)
                throw error
            }
            return opened
        }
    }

    func openWith(forPrinting: Bool = false, _ open: @escaping () async throws -> JSON) -> Task<Void, Never> {
        Task {
            await report {
                guard let docId = try await open()["doc_id"]?.string else { return }
                let ed = EditorState(app: self, docId: docId)
                ed.forPrinting = forPrinting
                try await ed.refresh()
                // Only now, so a file that does not open leaves the open label as it is. The new
                // editor takes over at once; the old document is saved and closed behind it.
                let closing = editor == nil ? nil : closeEditor()
                editor = ed
                await closing?.value
            }
        }
    }

    /// Close the editor's document. Edits were saved as they happened; an untouched one is dropped.
    @discardableResult
    public func closeEditor() -> Task<Void, Never> {
        guard let ed = editor else { return Task {} }
        editor = nil
        reprint = nil
        return Task {
            await report {
                ed.cleanUp()
                if !ed.saved { try await ed.save() }
                try await engine.call("doc.close", ["doc_id": JSON(ed.docId)])
            }
        }
    }

    /// The ending of a picked file's copy until the engine has opened it; never a label.
    nonisolated static let partSuffix = ".part"

    /// Where a document without a path is saved.
    func newDocURL() -> URL {
        labelsDir.appendingPathComponent("\(Self.stamp()).labely")
    }

    /// Put `r` first in the Home list: it was just saved.
    func remember(_ r: Recent, preview: CGImage?) {
        if let preview { keepThumb(r.path, preview) }
        // Every edit saves: write the list only when it changed.
        if recents.first == r { return }
        recents = [r] + recents.filter { $0.path != r.path }
        saveRecents()
    }

    /// The Home list after a look at the label folder (#93): the `listed` labels whose file
    /// still `exists`, in their order, then the `found` files that were not listed.
    nonisolated static func mergeLabels(_ listed: [Recent], found: [Recent], exists: (String) -> Bool) -> [Recent] {
        let kept = listed.filter { exists($0.path) }
        var paths = Set(kept.map(\.path))
        return kept + found.filter { paths.insert($0.path).inserted }
    }

    /// Make `recents` list every label in `labelsDir` (#93): entries whose file is gone are
    /// dropped, and files it does not list yet are read once for their name and size and added
    /// after the listed ones, newest first.
    public func syncLabels() async {
        let fm = FileManager.default
        let files = ((try? fm.contentsOfDirectory(at: labelsDir, includingPropertiesForKeys: [.contentModificationDateKey])) ?? [])
            .filter { $0.pathExtension == "labely" }
            .map { (labelsDir.appendingPathComponent($0.lastPathComponent).path, (try? $0.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast) }
            .sorted { $0.1 > $1.1 }
            .map(\.0)
        let listed = Set(recents.map(\.path))
        var found: [Recent] = []
        for path in files where !listed.contains(path) && !unreadable.contains(path) {
            if let r = await labelInfo(path) { found.append(r) } else { unreadable.insert(path) }
        }
        // A label saved meanwhile is in `recents` but not in `files`: ask the disk about those.
        let onDisk = Set(files)
        let merged = Self.mergeLabels(recents, found: found) { onDisk.contains($0) || fm.fileExists(atPath: $0) }
        guard merged != recents else { return }
        let left = Set(merged.map(\.path))
        for r in recents where !left.contains(r.path) { dropThumb(r.path) }
        recents = merged
        saveRecents()
    }

    /// The name and size stored in the label file at `path`, or nil when it does not open.
    private func labelInfo(_ path: String) async -> Recent? {
        guard let docId = try? await engine.call("doc.open", ["path": JSON(path)])["doc_id"]?.string else { return nil }
        let doc = try? Doc.from(try await engine.call("doc.get", ["doc_id": JSON(docId)]))
        _ = try? await engine.call("doc.close", ["doc_id": JSON(docId)])
        return doc.map { Recent(path: path, name: $0.name, widthMm: $0.label.widthMm, heightMm: $0.label.heightMm) }
    }

    /// Store the recents with the file name as the path: the app's container, and with it the
    /// absolute path of `labelsDir`, changes on an app update or a device restore.
    func saveRecents() {
        save(recents.map { Recent(path: Self.fileName($0.path), name: $0.name, widthMm: $0.widthMm, heightMm: $0.heightMm) }, "recents")
    }

    /// The stored recents, resolved against `labelsDir`. Entries saved with an absolute path
    /// (before only the file name was stored) resolve by their file name too.
    private func loadRecents() -> [Recent] {
        (load([Recent].self, "recents") ?? [])
            .map { Recent(path: labelsDir.appendingPathComponent(Self.fileName($0.path)).path, name: $0.name, widthMm: $0.widthMm, heightMm: $0.heightMm) }
            .filter { FileManager.default.fileExists(atPath: $0.path) }
    }

    private static func fileName(_ path: String) -> String {
        URL(fileURLWithPath: path).lastPathComponent
    }

    // MARK: - History

    public func refreshHistory() async {
        await report { history = HistoryEntry.list(try await engine.call("job.history", ["limit": 100])) }
    }

    // MARK: - Printers

    /// Scan for printers. The view checks the Bluetooth permission first.
    @discardableResult
    public func scan() -> Task<Void, Never> {
        busy = Self.scanning
        return Task {
            defer { busy = nil }
            await report(address: Self.ble) {
                let r = try await engine.call("device.scan", ["timeout_ms": JSON(Self.scanMs)])
                scanResults = (r["devices"]?.objects ?? []).compactMap(Device.from).filter { $0.address.hasPrefix("ble:") }
            }
        }
    }

    @discardableResult
    public func connect(_ address: String, name: String) -> Task<Void, Never> {
        busy = address
        connectFailure = nil
        return Task {
            defer { busy = nil }
            await report(address: address) {
                do {
                    _ = try await connectNow(address, name: name)
                } catch {
                    connectFailure = ConnectFailure(address: address, name: name, error: errorText(error, address: address))
                    throw error
                }
            }
        }
    }

    /// Connect to `address` unless it is already the connected printer, and make it the app's
    /// printer. Throws `CommandFailure`; used by the UI and by App Intents, which pass
    /// `remember` false: the saved printers are the user's list (#246).
    public func connectNow(_ address: String, name: String = "", remember: Bool = true) async throws -> Device {
        if let p = printer {
            if p.address == address {
                // An assistant may have connected it without saving it.
                if remember, !known.contains(where: { $0.address == address }) {
                    rememberPrinter(address, name: name.isEmpty ? p.name : name)
                }
                return p
            }
            await disconnectQuietly(p.address)
        }
        guard let dev = Device.from(try await engine.call("device.connect", ["address": JSON(address)])) else {
            throw CommandFailure(code: "internal", message: "device.connect returned no device", hint: nil)
        }
        // Another connect may have finished meanwhile: what was read from its printer goes.
        let hadRoll = dropPrinter()
        printer = dev
        if remember { rememberPrinter(address, name: name.isEmpty ? dev.name : name) }
        await refreshStatus()
        if hadRoll { await loadTemplates() }
        return dev
    }

    /// Put the printer first in the saved list.
    private func rememberPrinter(_ address: String, name: String) {
        let entry = KnownPrinter(address: address, name: name)
        known = Array(([entry] + known.filter { $0.address != address }).prefix(Self.maxKnown))
        save(known, "known")
    }

    @discardableResult
    public func disconnect() -> Task<Void, Never> {
        Task {
            guard let p = printer else { return }
            await disconnectQuietly(p.address)
        }
    }

    func disconnectQuietly(_ address: String) async {
        let asked = connection
        _ = try? await engine.call("device.disconnect", ["address": JSON(address)])
        if connection == asked, dropPrinter() { await loadTemplates() }
    }

    /// The connection ended: drop the printer and the roll read from it, so the new-label and
    /// paper sheets stop offering that roll (#110). True when the templates were listed for
    /// the roll and need re-reading.
    private func dropPrinter() -> Bool {
        let hadRoll = detected?.paper != nil
        printer = nil
        printerStatus = nil
        detected = nil
        return hadRoll
    }

    public func refreshStatus() async {
        guard let p = printer else { return }
        let asked = connection
        do {
            let status = DeviceStatus.from(try await engine.call("device.status", ["address": JSON(p.address)]))
            if connection == asked { printerStatus = status }
        } catch let e as CommandFailure where e.code == "device_unavailable" || e.code == "not_found" {
            if connection == asked, dropPrinter() { await loadTemplates() }
        } catch {
            // The next refresh asks again.
        }
    }

    @discardableResult
    public func calibrate() -> Task<Void, Never> {
        guard let p = printer else { return Task {} }
        busy = p.address
        return Task {
            defer { busy = nil }
            await report {
                try await engine.call("device.calibrate", ["address": JSON(p.address)])
                message = .calibrated
            }
        }
    }

    /// Read the settings the connected printer reports (`device.settings`).
    @discardableResult
    public func loadPrinterSettings() -> Task<Void, Never> {
        guard let p = printer else { return Task {} }
        let asked = connection
        return Task {
            await report {
                let r = try await engine.call("device.settings", ["address": JSON(p.address)])
                if connection == asked { printerSettings = PrinterSettings.from(r) }
            }
        }
    }

    /// Change the given settings on the connected printer (`device.set_settings`).
    @discardableResult
    public func setPrinterSettings(autoOffLevel: Int? = nil, soundPower: Bool? = nil, soundBluetooth: Bool? = nil) -> Task<Void, Never> {
        guard let p = printer else { return Task {} }
        let asked = connection
        return Task {
            await report {
                let r = try await engine.call("device.set_settings", [
                    "address": JSON(p.address), "auto_off_level": JSON(autoOffLevel),
                    "sound_power": soundPower.map { JSON($0) }, "sound_bluetooth": soundBluetooth.map { JSON($0) },
                ])
                if connection == asked { printerSettings = PrinterSettings.from(r) }
            }
        }
    }

    public func forget(_ k: KnownPrinter) {
        known = known.filter { $0.address != k.address }
        save(known, "known")
    }

    // MARK: - Errors and storage

    /// Run `body`; a failure becomes the toast message instead of a crash. `address` is the
    /// printer the body talks to (the connected one when left out), for `errorText`.
    func report(address: String? = nil, _ body: () async throws -> Void) async {
        do {
            try await body()
        } catch is CancellationError {
            // Cancelled on purpose: nothing to tell the user.
        } catch {
            message = .failure(errorText(error, address: address ?? printer?.address))
        }
    }

    /// What failure `error` shows, by its stable error code (#101). When the call used
    /// Bluetooth (`address` is a `ble:` one), a missing permission or a switched-off radio is
    /// named.
    public func errorText(_ error: any Error, address: String?) -> ErrorText {
        ErrorText(error, bluetooth: address?.hasPrefix(Self.ble) == true ? bluetoothProblem() : nil)
    }

    func save<T: Encodable>(_ value: T, _ key: String) {
        if let data = try? JSONEncoder().encode(value) { defaults.set(data, forKey: key) }
    }

    func load<T: Decodable>(_ type: T.Type, _ key: String) -> T? {
        defaults.data(forKey: key).flatMap { try? JSONDecoder().decode(type, from: $0) }
    }

    /// The time, and a random suffix as two labels can be made in the same millisecond (#259).
    private static func stamp() -> String {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyyMMdd-HHmmss-SSS"
        return "\(f.string(from: Date()))-\(UUID().uuidString.prefix(8).lowercased())"
    }
}
