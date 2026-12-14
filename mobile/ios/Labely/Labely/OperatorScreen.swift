import LabelyKit
import SwiftUI

/// A label opened for printing (ADR-0058): the print sheet's form on a screen of its own, with
/// no canvas, inspector, undo or document menu. "Edit template" leaves it for the editor after
/// a confirmation. The design has no screen for it, so it reuses the editor's top bar and the
/// print sheet's styles.
struct OperatorScreen: View {
    @Bindable var ed: EditorState
    let onClose: () -> Void
    @State private var confirming = false

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                IconButton(.chevLeft, tint: Palette.text, label: L("cancel")) {
                    endEditing()
                    ed.clearProgress()
                    onClose()
                }
                VStack(alignment: .leading, spacing: 0) {
                    Text(ed.doc?.name ?? "").style(.nav).lineLimit(1)
                    Text(L("operator_title")).style(.small)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                Button { confirming = true } label: {
                    Text(L("operator_edit")).style(.body.with(weight: .semibold, color: Palette.primary))
                }
                .buttonStyle(.plain)
                .padding(.trailing, 12)
            }
            .frame(height: 56)
            .padding(.horizontal, 8)
            Divider().overlay(Palette.border)
            PrintSheet(ed: ed, onDismiss: onClose, forPrinting: true)
                .frame(maxHeight: .infinity)
        }
        .background(Palette.surface)
        .alert(L("operator_edit_title"), isPresented: $confirming) {
            Button(L("operator_edit_confirm")) { ed.editTemplate() }
            Button(L("cancel"), role: .cancel) {}
        } message: {
            Text(L("operator_edit_text"))
        }
    }
}
