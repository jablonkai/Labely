import LabelyKit
import SwiftUI
import UniformTypeIdentifiers

@main
struct LabelyApp: App {
    @State private var state: AppState = Shared.state
    /// The language picked in Settings (`AppLanguage`); a change redraws every screen in it.
    @AppStorage(AppLanguage.key) private var lang = ""
    @Environment(\.scenePhase) private var phase
    @State private var awake = PrintAwake()

    var body: some Scene {
        WindowGroup {
            RootView(state: state)
                .id(lang)
                .environment(\.locale, AppLanguage.locale)
                // System (nil), light or dark, from Settings.
                .preferredColorScheme(state.prefs.appearance.colorScheme)
                .tint(Palette.primary)
                .onChange(of: state.printing, initial: true) { _, printing in
                    awake.update(printing: printing, phase: phase)
                }
                .onChange(of: phase) { _, phase in
                    awake.update(printing: state.printing, phase: phase)
                    if phase == .active { state.foregrounded() }
                }
        }
    }
}

/// Keeps a print job running when the phone would lock or the app leaves the screen (#74,
/// ADR-0045). While a job prints the screen does not lock itself. In the background the
/// `bluetooth-central` mode of `Info.plist` wakes the app for every answer of the printer, and
/// a background task covers the time until the first one (and the end of a short job on a
/// network printer, which has no such mode).
@MainActor
final class PrintAwake {
    private var task = UIBackgroundTaskIdentifier.invalid

    func update(printing: Bool, phase: ScenePhase) {
        UIApplication.shared.isIdleTimerDisabled = printing
        if printing, phase == .background {
            begin()
        } else if !printing || phase == .active {
            end()
        }
    }

    private func begin() {
        guard task == .invalid else { return }
        task = UIApplication.shared.beginBackgroundTask(withName: "print") { [weak self] in
            // Out of time: iOS suspends the app unless the printer keeps it awake.
            // swiftlint:disable:next unsafe_concurrency - UIKit calls the handler on the main thread
            MainActor.assumeIsolated { self?.end() }
        }
    }

    private func end() {
        guard task != .invalid else { return }
        UIApplication.shared.endBackgroundTask(task)
        task = .invalid
    }
}

/// The engine and the UI state for the life of the process (ADR-0032), shared by the screens
/// and the App Intents (ADR-0033), which may run before any scene exists.
@MainActor
enum Shared {
    static let state = makeState()
    static let assistant = Assistant(app: state, simulatorName: L("simulator"), templateName: displayName)

    /// The engine's data lives in Application Support; labels are saved in its `labels` folder.
    private static func makeState() -> AppState {
        let fm = FileManager.default
        let support = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        try? fm.createDirectory(at: support, withIntermediateDirectories: true)
        #if DEBUG
            let debug = true
        #else
            let debug = false
        #endif
        let ble = CoreBle()
        let state = AppState(
            engine: Engine(dataDir: support.path, ble: ble),
            labelsDir: support.appendingPathComponent("labels", isDirectory: true),
            debug: debug
        )
        state.bluetoothProblem = { ble.problem }
        state.newLabelName = L("new_label_name")
        state.start()
        return state
    }
}

struct RootView: View {
    @Bindable var state: AppState
    @State private var newLabel = false
    @State private var importing = false
    @State private var importingData = false

    var body: some View {
        ZStack(alignment: .bottom) {
            if let editor = state.editor {
                EditorScreen(ed: editor, onClose: { state.closeEditor() })
                    // A file opened over this label starts with a screen of its own.
                    .id(editor.docId)
                    .transition(.move(edge: .trailing))
            } else {
                VStack(spacing: 0) {
                    ZStack {
                        switch state.tab {
                        case .home:
                            HomeScreen(
                                state: state, onNewLabel: { newLabel = true }, onOpenFile: { importing = true },
                                onFromData: { importingData = true }
                            )
                        case .templates: TemplatesScreen(state: state, onNewLabel: { newLabel = true })
                        case .history: HistoryScreen(state: state)
                        case .printers: PrintersScreen(state: state)
                        case .settings: SettingsScreen(state: state)
                        }
                    }
                    .frame(maxHeight: .infinity)
                    TabBar(current: $state.tab)
                }
                .background(Palette.bg)
            }
            Toast(state: state).padding(.bottom, 80)
        }
        .animation(.easeInOut(duration: 0.25), value: state.editor?.docId)
        .sheet(isPresented: $newLabel) {
            NewLabelSheet(state: state, onDismiss: { newLabel = false }) { w, h, media, radius in
                newLabel = false
                state.newLabel(widthMm: w, heightMm: h, media: media, cornerRadiusMm: radius)
            }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: labelFileTypes) { result in
            switch result {
            case .success(let url): state.openFile(url)
            case .failure: state.message = .text(L("open_failed"))
            }
        }
        // A separate importer: two on one view would replace each other.
        .background {
            Color.clear.fileImporter(isPresented: $importingData, allowedContentTypes: dataFileTypes) { result in
                if case .success(let url) = result { state.newLabelFromData(url) }
            }
        }
        // A .labely file or a picture opened from Files, Mail or another app, or a labely:// share link
        // (ADR-0057) from a message, a browser or the camera.
        .onOpenURL { url in
            if LabelLink.accepts(url) {
                state.openLink(url.absoluteString)
                return
            }
            guard url.isFileURL else { return }
            if ImageImport.accepts(url) { state.openImage(url) } else { state.openFile(url) }
        }
    }
}

/// `.labely` documents, and any file for those saved without the extension's type.
let labelFileTypes: [UTType] = [UTType("org.labely.document"), UTType(filenameExtension: "labely"), .data].compactMap { $0 }

/// What a data file picker offers: CSV, TSV, TXT, spreadsheets and vCard files (contacts).
let dataFileTypes: [UTType] =
    [.commaSeparatedText, .tabSeparatedText, .plainText, .spreadsheet, .vCard]
        + ["csv", "tsv", "txt", "xlsx", "xls", "ods", "vcf"].compactMap { UTType(filenameExtension: $0) }

private struct TabBar: View {
    @Binding var current: AppTab

    var body: some View {
        VStack(spacing: 0) {
            Rectangle().fill(Palette.border).frame(height: 1)
            HStack(spacing: 0) {
                item(.home, .home, "tab_home")
                item(.templates, .templates, "tab_templates")
                item(.history, .clock, "tab_history")
                item(.printers, .printer, "tab_printers")
                item(.settings, .settings, "tab_settings")
            }
            .frame(height: 56)
        }
        .background(Palette.surface.ignoresSafeArea(edges: .bottom))
    }

    private func item(_ tab: AppTab, _ icon: Icon, _ key: String) -> some View {
        let on = current == tab
        return Button {
            current = tab
        } label: {
            VStack(spacing: 3) {
                LIcon(icon, on ? Palette.primary : Palette.muted, size: 24)
                Text(L(key))
                    .style(.small.with(weight: on ? .semibold : .medium, color: on ? Palette.primaryDark : Palette.muted))
                    .lineLimit(1)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

/// The one-line message, shown for a few seconds above the tab bar.
private struct Toast: View {
    @Bindable var state: AppState

    var body: some View {
        if let notice = state.message {
            Text(text(notice))
                .style(.bodyStrong.with(color: Palette.surface))
                .padding(.horizontal, 16)
                .padding(.vertical, 12)
                .background(Palette.text.opacity(0.92), in: RoundedRectangle(cornerRadius: 12))
                .padding(.horizontal, 16)
                .transition(.move(edge: .bottom).combined(with: .opacity))
                .onTapGesture { state.message = nil }
                .task(id: notice) {
                    try? await Task.sleep(for: .seconds(3.5))
                    if state.message == notice { state.message = nil }
                }
        }
    }

    private func text(_ n: Notice) -> String {
        switch n {
        case .text(let t): t
        case .failure(let e): L(e)
        case .printerLost: L("printer_lost")
        case .calibrated: L("calibrated")
        case .picturesLeftOut: L("data_images_limit", ImageImport.maxDataImages)
        case .linkOpened: L("share_opened")
        }
    }
}
