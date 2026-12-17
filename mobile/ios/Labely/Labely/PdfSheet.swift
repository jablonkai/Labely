import LabelyKit
import SwiftUI

/// Import a PDF page as an image (`element.add_pdf_page`, ADR-0053): step through the pages,
/// drag on the preview to crop, import. The design file has no screen for it; the sheet, the
/// stepper and the buttons are the existing ones.
struct PdfSheet: View {
    let ed: EditorState
    let onDismiss: () -> Void
    @State private var shown: PdfPage
    @State private var crop = PageCrop.whole

    init(ed: EditorState, first: PdfPage, onDismiss: @escaping () -> Void) {
        self.ed = ed
        self.onDismiss = onDismiss
        _shown = State(initialValue: first)
    }

    var body: some View {
        SheetBody(title: L("pdf_import_title"), onClose: onDismiss) {
            if shown.pages > 1 {
                HStack {
                    Text(L("pdf_page_of", shown.page, shown.pages)).style(.bodyStrong)
                    Spacer()
                    CountStepper(value: "\(shown.page)", onMinus: { show(shown.page - 1) }, onPlus: { show(shown.page + 1) })
                }
            }
            PdfPreview(page: shown, crop: $crop)
                .frame(maxWidth: .infinity)
            Text(L("pdf_crop_hint")).style(.caption)
            HStack {
                Text(sizeText(shown.widthMm * crop.width, shown.heightMm * crop.height)).style(.bodyStrong.with(color: Palette.text2))
                Spacer()
                Button(L("crop_reset")) { crop = .whole }
                    .font(.system(size: 15, weight: .semibold))
                    .tint(Palette.primary)
                    .disabled(crop.isWhole)
            }
            PrimaryButton(text: L("pdf_import"), icon: .file) {
                ed.addPdfPage(shown, crop: crop)
                onDismiss()
            }
        }
        .presentationDetents([.large])
    }

    private func show(_ page: Int) {
        guard (1...shown.pages).contains(page), page != shown.page else { return }
        Task {
            if let next = await ed.pdfPage(shown.file, page: page) {
                shown = next
                crop = .whole
            }
        }
    }
}

/// The page with the crop on it: what is left out is dimmed, and a drag draws a new crop.
private struct PdfPreview: View {
    let page: PdfPage
    @Binding var crop: PageCrop

    var body: some View {
        let ratio = min(max(page.widthMm / max(page.heightMm, 0.1), 0.2), 5)
        Image(decorative: page.image, scale: 1)
            .resizable()
            .interpolation(.medium)
            .aspectRatio(ratio, contentMode: .fit)
            .frame(maxHeight: 360)
            .background(Color.white)
            .overlay {
                GeometryReader { geo in
                    let size = geo.size
                    let rect = CGRect(
                        x: crop.left * size.width, y: crop.top * size.height,
                        width: crop.width * size.width, height: crop.height * size.height
                    )
                    ZStack {
                        // Everything but the crop, dimmed.
                        Path { p in
                            p.addRect(CGRect(origin: .zero, size: size))
                            p.addRect(rect)
                        }
                        .fill(Color.black.opacity(0.45), style: FillStyle(eoFill: true))
                        Path { $0.addRect(rect) }.stroke(Palette.primary, lineWidth: 2)
                        Path { $0.addRect(CGRect(origin: .zero, size: size)) }.stroke(Palette.border, lineWidth: 1)
                    }
                    .contentShape(Rectangle())
                    .gesture(
                        DragGesture(minimumDistance: 4).onChanged { drag in
                            if let next = PageCrop.fromDrag(drag.startLocation, drag.location, in: size) { crop = next }
                        }
                    )
                }
            }
            .accessibilityLabel(L("pdf_crop_hint"))
    }
}
