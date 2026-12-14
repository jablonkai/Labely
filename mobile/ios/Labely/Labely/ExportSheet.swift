import LabelyKit
import SwiftUI

/// The files of one export, for the share sheet or the save picker.
private struct ExportedFiles: Identifiable {
    let id = UUID()
    let urls: [URL]
}

/// What the share sheet gets: exported files or a share link's text.
private struct ShareItems: Identifiable {
    let id = UUID()
    let items: [Any]
}

/// M12 · Exportálás: format, resolution and records, then Share or Export. The engine writes
/// PNG and PDF as the 1-bit print raster, so the design's SVG, transparency and 1-bit switches
/// are left out. "Share as link" sends the label as a `labely://` link, "Share as QR code" shows
/// the link's QR code in the sheet (ADR-0057).
struct ExportSheet: View {
    let ed: EditorState
    let onDismiss: () -> Void
    @State private var format = ExportFormat.png
    @State private var dpi = Export.defaultDpi
    @State private var all = false
    @State private var sheetOn = false
    @State private var sheet = SheetOptions()
    @State private var sharing: ShareItems?
    @State private var qr: UIImage?
    @State private var linking = false
    @State private var saving: ExportedFiles?

    var body: some View {
        let records = ed.data.map(\.rowCount) ?? 0
        let series = all && records > 0
        SheetBody(title: L("export"), onClose: onDismiss) {
            HStack(spacing: 12) {
                formatCard(.png, .image, "PNG")
                formatCard(.pdf, .file, "PDF")
            }
            ListGroup {
                ListRow(title: L("export_resolution")) {
                    Picker(L("export_resolution"), selection: $dpi) {
                        ForEach(Export.dpis, id: \.self) { Text($0 == Export.dpis.last ? "\($0) dpi" : "\($0)").tag($0) }
                    }
                    .pickerStyle(.segmented)
                    .fixedSize()
                }
                if records > 0 {
                    RowDivider()
                    ListRow(title: L("records")) {
                        Picker(L("records"), selection: $all) {
                            Text(L("records_current")).tag(false)
                            Text(L("records_all", records)).tag(true)
                        }
                        .pickerStyle(.segmented)
                        .fixedSize()
                    }
                }
            }
            if format == .pdf { sheetGroup }
            if let doc = ed.doc {
                VStack(alignment: .leading, spacing: 4) {
                    Text(Export.fileName(docName: doc.name, record: series && format == .png ? ed.record : nil, format: format))
                        .style(.body).lineLimit(1).truncationMode(.middle)
                    Text(format == .pdf ? L("export_pages", series ? records : 1) : L("export_files", series ? records : 1)).style(.caption)
                }
            }
            HStack(spacing: 12) {
                SecondaryButton(text: L("share_link"), icon: .link, enabled: !linking, height: 52) {
                    shareLink(qr: false) { sharing = ShareItems(items: [$0.url ?? ""]) }
                }
                SecondaryButton(text: L("share_qr"), icon: .qr, enabled: !linking, height: 52) {
                    shareLink(qr: true) { link in qr = link.qrPng.flatMap { UIImage(data: $0) } }
                }
            }
            if let qr {
                VStack(spacing: 8) {
                    Image(uiImage: qr)
                        .interpolation(.none)
                        .resizable()
                        .scaledToFit()
                        .frame(width: 240, height: 240)
                        .clipShape(RoundedRectangle(cornerRadius: 12))
                        .accessibilityLabel(L("share_qr"))
                    Text(L("share_qr_sub")).style(.caption).multilineTextAlignment(.center)
                }
                .frame(maxWidth: .infinity)
            }
            HStack(spacing: 12) {
                SecondaryButton(text: L("share"), icon: .share, enabled: !ed.exporting, height: 52) {
                    run { sharing = ShareItems(items: $0) }
                }
                PrimaryButton(text: L("export"), icon: .download, enabled: !ed.exporting) {
                    run { saving = ExportedFiles(urls: $0) }
                }
            }
            if ed.exporting { ProgressView().frame(maxWidth: .infinity) }
        }
        .presentationDetents([.fraction(0.65), .large])
        .sheet(item: $sharing) { shared in
            ShareView(items: shared.items).presentationDetents([.medium, .large])
        }
        .sheet(item: $saving) { files in
            // One file asks where to save it; several ask for a folder.
            SaveView(urls: files.urls).ignoresSafeArea()
        }
    }

    /// Encode the label as a link and hand it to `then`, unless it is too large for one (or,
    /// for `qr`, for a QR code): then the toast says to share the file or the link instead.
    private func shareLink(qr withQr: Bool, _ then: @escaping (LabelLink) -> Void) {
        endEditing()
        linking = true
        Task {
            defer { linking = false }
            guard let link = await ed.shareLink(qr: withQr) else { return }
            if link.url == nil {
                ed.app.message = .text(L("share_too_large"))
            } else if withQr, link.qrPng == nil {
                ed.app.message = .text(L("share_no_qr"))
            } else {
                then(link)
            }
        }
    }

    /// Write the files, then hand them on. A failure shows as the app's message.
    private func run(_ then: @escaping ([URL]) -> Void) {
        // A field still being typed in commits first.
        endEditing()
        Task {
            let urls = await ed.export(format: format, dpi: dpi, allRecords: all, sheet: sheetOn && format == .pdf ? sheet : nil)
            if !urls.isEmpty { then(urls) }
        }
    }

    /// The label sheet of a PDF: page, grid, gaps, margins and the first cell. The design has
    /// no such fields, so they are the list rows of the other sheets. The engine checks the grid.
    private var sheetGroup: some View {
        ListGroup {
            SwitchRow(title: L("export_sheet"), subtitle: L("export_sheet_sub"), isOn: sheetOn) { sheetOn = $0 }
            if sheetOn {
                RowDivider()
                SegmentRow(
                    title: L("export_sheet_page"), value: sheet.page,
                    options: [(.a4, "A4"), (.letter, L("export_sheet_letter")), (.custom, L("export_sheet_custom"))]
                ) { sheet.page = $0 }
                if sheet.page == .custom {
                    lengthRow(L("export_sheet_page_width"), sheet.pageWidthMm) { if $0 > 0 { sheet.pageWidthMm = $0 } }
                    lengthRow(L("export_sheet_page_height"), sheet.pageHeightMm) { if $0 > 0 { sheet.pageHeightMm = $0 } }
                }
                RowDivider()
                StepRow(
                    title: L("export_sheet_columns"), value: Double(sheet.columns), range: 0...Double(SheetOptions.maxCells),
                    text: sheet.columns == 0 ? L("export_sheet_auto") : String(sheet.columns)
                ) { sheet.columns = Int($0) }
                RowDivider()
                StepRow(
                    title: L("export_sheet_rows"), value: Double(sheet.rows), range: 0...Double(SheetOptions.maxCells),
                    text: sheet.rows == 0 ? L("export_sheet_auto") : String(sheet.rows)
                ) { sheet.rows = Int($0) }
                lengthRow(L("export_sheet_gap_x"), sheet.gapXMm) { sheet.gapXMm = max($0, 0) }
                lengthRow(L("export_sheet_gap_y"), sheet.gapYMm) { sheet.gapYMm = max($0, 0) }
                RowDivider()
                SwitchRow(title: L("export_sheet_centre"), isOn: sheet.centred) { sheet.centred = $0 }
                if !sheet.centred {
                    lengthRow(L("export_sheet_margin_left"), sheet.marginLeftMm) { sheet.marginLeftMm = max($0, 0) }
                    lengthRow(L("export_sheet_margin_top"), sheet.marginTopMm) { sheet.marginTopMm = max($0, 0) }
                }
                RowDivider()
                StepRow(
                    title: L("export_sheet_start"), subtitle: L("export_sheet_start_sub"), value: Double(sheet.start),
                    range: 1...Double(SheetOptions.maxCells * SheetOptions.maxCells), text: String(sheet.start)
                ) { sheet.start = Int($0) }
            }
        }
    }

    /// One length of the sheet with its field, after a divider.
    @ViewBuilder
    private func lengthRow(_ title: String, _ value: Double, _ onCommit: @escaping (Double) -> Void) -> some View {
        RowDivider()
        ListRow(title: title) {
            NumberField(label: "", value: value, live: true, onCommit: onCommit).frame(width: 120)
        }
    }

    private func formatCard(_ f: ExportFormat, _ icon: Icon, _ name: String) -> some View {
        let on = format == f
        let shape = RoundedRectangle(cornerRadius: 16)
        return Button { format = f } label: {
            VStack(alignment: .leading, spacing: 10) {
                LIcon(icon, on ? Palette.primary : Palette.text2, size: 24).frame(maxWidth: .infinity)
                Text(name).style(.bodyStrong.with(color: on ? Palette.primaryDark : Palette.text))
            }
            .padding(14)
            .frame(maxWidth: .infinity)
            .background(on ? Palette.primaryTint : Palette.surface, in: shape)
            .overlay(shape.strokeBorder(on ? Palette.primary : Palette.border, lineWidth: on ? 2 : 1))
            .contentShape(shape)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

/// The system share sheet for exported files or a share link.
private struct ShareView: UIViewControllerRepresentable {
    let items: [Any]

    func makeUIViewController(context: Context) -> UIActivityViewController {
        UIActivityViewController(activityItems: items, applicationActivities: nil)
    }

    func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}
