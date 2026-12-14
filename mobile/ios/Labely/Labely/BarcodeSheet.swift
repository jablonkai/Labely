import LabelyKit
import SwiftUI

/// M6 · Vonalkód: symbology, value with its validity, the human-readable text and the binding
/// of the selected barcode or 2D code.
struct BarcodeSheet: View {
    let ed: EditorState
    let onDismiss: () -> Void
    @State private var value = ""
    /// The engine's reason when it cannot encode the value.
    @State private var problem: String?
    @FocusState private var focused: Bool
    @State private var scanning = false
    /// The content helper (ADR-0060): the fields read from the data the sheet last saw.
    @State private var qr: QrRead?
    @State private var seen: String?

    var body: some View {
        let e = isCode(ed.selected) ? ed.selected : nil
        SheetBody(title: L(e?.type == "code2d" ? "kind_code2d" : "kind_barcode"), onClose: close) {
            if let e {
                symbologies(e)
                let q = QrContent.symbologies.contains(e.symbology) ? qr : nil
                if let q {
                    Text(L("qr_section")).style(.bodyStrong.with(color: Palette.text2))
                    kinds(q)
                }
                if let q, q.content.kind != "text" {
                    qrFields(e, q)
                    validity(e)
                } else {
                    Text(L("code_value")).style(.bodyStrong.with(color: Palette.text2))
                    VStack(alignment: .leading, spacing: 8) {
                        field(e)
                        validity(e)
                    }
                }
                ListGroup {
                    if e.type == "barcode" {
                        let shown = e.humanReadable != "none"
                        ListRow(title: L("human_readable"), subtitle: L("human_readable_sub")) {
                            Toggle("", isOn: Binding(
                                get: { shown },
                                set: { ed.setProps(e.id, ["human_readable": $0 ? "below" : "none"]) }
                            ))
                            .labelsHidden()
                            .tint(Palette.primary)
                        }
                        if ed.canBind(e) {
                            RowDivider()
                            binding(e)
                        }
                        if shown {
                            RowDivider()
                            ListRow(title: L("text_position")) {
                                Picker(L("text_position"), selection: Binding(
                                    get: { e.humanReadable },
                                    set: { ed.setProps(e.id, ["human_readable": JSON($0)]) }
                                )) {
                                    Text(L("position_below")).tag("below")
                                    Text(L("position_above")).tag("above")
                                }
                                .pickerStyle(.segmented)
                                .fixedSize()
                            }
                        }
                    } else if ed.canBind(e) {
                        binding(e)
                    }
                }
            }
        }
        .presentationDetents([.fraction(0.65), .large])
        .task(id: e?.id) {
            guard let e else { return onDismiss() }
            value = e.data ?? ""
            problem = await ed.codeIssue(e.id)
        }
        // A binding or an undo changed the value underneath.
        .onChange(of: e?.data) { if !focused, let data = e?.data { value = data } }
        .task(id: "\(e?.id ?? 0)|\(e?.symbology ?? "")|\(e?.data ?? "")") { await readQr(e) }
        .fullScreenCover(isPresented: $scanning) {
            ScanSheet(onDismiss: { scanning = false }) { code in
                scanning = false
                scanned(code)
            }
        }
    }

    /// Read the data into the helper's fields unless the helper wrote it itself.
    private func readQr(_ e: Element?) async {
        guard let e, QrContent.symbologies.contains(e.symbology) else { return }
        let data = e.data ?? ""
        if qr != nil && data == seen { return }
        seen = data
        qr = await ed.readQr(data)
    }

    /// The content types; switching writes nothing until a field is edited.
    private func kinds(_ q: QrRead) -> some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(QrContent.kinds, id: \.self) { k in
                    Chip(text: Self.kindName(k), selected: q.content.kind == k) {
                        var next = q
                        next.content.kind = k
                        qr = next
                    }
                }
            }
            .padding(.vertical, 1)
        }
    }

    /// The fields of a content type other than text, each with its problem, and the Wi-Fi options.
    @ViewBuilder private func qrFields(_ e: Element, _ q: QrRead) -> some View {
        let c = q.content
        ForEach(c.shown, id: \.self) { f in
            VStack(alignment: .leading, spacing: 6) {
                Text(Self.fieldName(f)).style(.bodyStrong.with(color: Palette.text2))
                CommitField(value: c[f], placeholder: "", axis: QrContent.multiline.contains(f) ? .vertical : .horizontal, plain: ["url", "ssid", "password", "phone", "email"].contains(f)) {
                    var next = c
                    next[f] = $0
                    edit(e, next)
                }
                if let p = q.problems.first(where: { $0.field == f }) {
                    HStack(alignment: .top, spacing: 6) {
                        LIcon(.warn, p.isError ? Palette.red : Palette.amber, size: 16)
                        Text(Self.problemText(p, c)).style(.caption.with(color: p.isError ? Palette.red : Palette.amber))
                    }
                }
            }
        }
        if c.kind == "wifi" {
            ListGroup {
                ListRow(title: L("qr_security")) {
                    Picker(L("qr_security"), selection: Binding(
                        get: { c.security },
                        set: { s in var next = c; next.security = s; edit(e, next) }
                    )) {
                        Text(L("qr_security_wpa")).tag("wpa")
                        Text(L("qr_security_wep")).tag("wep")
                        Text(L("qr_security_nopass")).tag("nopass")
                    }
                    .pickerStyle(.segmented)
                    .fixedSize()
                }
                RowDivider()
                ListRow(title: L("qr_hidden")) {
                    Toggle("", isOn: Binding(
                        get: { c.hidden },
                        set: { h in var next = c; next.hidden = h; edit(e, next) }
                    ))
                    .labelsHidden()
                    .tint(Palette.primary)
                }
            }
        }
        if !q.exact {
            Text(L("qr_rewrite")).style(.caption.with(color: Palette.muted))
        }
    }

    /// Build the escaped data of `c` and apply it; a value the engine cannot encode is not applied.
    private func edit(_ e: Element, _ c: QrContent) {
        Task {
            guard let built = await ed.buildQr(c) else { return }
            qr = QrRead(content: c, exact: true, problems: built.problems)
            seen = built.data
            value = built.data
            if built.data != e.data { problem = await ed.setCode(e.id, ["data": JSON(built.data)]) }
        }
    }

    private static func kindName(_ kind: String) -> String {
        switch kind {
        case "url": L("qr_kind_url")
        case "wifi": L("qr_kind_wifi")
        case "contact": L("qr_kind_contact")
        case "email": L("qr_kind_email")
        case "phone": L("qr_kind_phone")
        case "sms": L("qr_kind_sms")
        default: L("qr_kind_text")
        }
    }

    private static func fieldName(_ field: String) -> String {
        switch field {
        case "url": L("qr_url")
        case "ssid": L("qr_ssid")
        case "password": L("qr_password")
        case "name": L("qr_name")
        case "organisation": L("qr_organisation")
        case "phone": L("qr_phone")
        case "email": L("qr_email")
        case "address": L("qr_address")
        case "subject": L("qr_subject")
        case "message": L("qr_message")
        default: L("qr_text")
        }
    }

    /// The localised text of a field problem; the engine's message stays English (ADR-0009).
    private static func problemText(_ p: QrProblem, _ c: QrContent) -> String {
        switch p.kind {
        case "empty": c.kind == "contact" ? L("qr_problem_contact_empty") : L("qr_problem_empty")
        case "email": L("qr_problem_email")
        case "phone": L("qr_problem_phone")
        case "ssid_length": L("qr_problem_ssid_length")
        default: c.security == "wep" ? L("qr_problem_wep_length") : L("qr_problem_wpa_length")
        }
    }

    private func close() {
        // The field commits when it loses focus.
        endEditing()
        onDismiss()
    }

    /// The symbologies this element may switch to: 1D among 1D, 2D among 2D.
    private func symbologies(_ e: Element) -> some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(Symbology.of(e.type), id: \.self) { s in
                    Chip(text: Symbology.name(s), selected: e.symbology == s) {
                        guard e.symbology != s else { return }
                        Task { problem = await ed.setCode(e.id, ["symbology": JSON(s)]) }
                    }
                }
            }
            .padding(.vertical, 1)
        }
    }

    private func field(_ e: Element) -> some View {
        let shape = RoundedRectangle(cornerRadius: 12)
        return HStack(spacing: 8) {
            TextField("", text: $value, prompt: Text(L("data_hint")).foregroundStyle(Palette.muted))
                .style(.body)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .focused($focused)
                .submitLabel(.done)
                .onSubmit { commit(e) }
            if ed.boundColumn(e) != nil { LIcon(.link, Palette.primary, size: 18) }
            IconButton(.scan, tint: Palette.muted, size: 36, label: L("scan_title")) {
                endEditing()
                scanning = true
            }
        }
        .padding(.horizontal, 12)
        .frame(height: 48)
        .background(Palette.surface, in: shape)
        .overlay(shape.strokeBorder(problem != nil ? Palette.red : focused ? Palette.primary : Palette.border))
        .onChange(of: focused) { if !focused { commit(e) } }
    }

    /// Apply the value; when the engine cannot encode it, the old one stays and its reason shows.
    private func commit(_ e: Element) {
        guard value != e.data else { return }
        let new = value
        Task { problem = await ed.setCode(e.id, ["data": JSON(new)]) }
    }

    /// Apply a scanned code: a code of the element's kind brings its symbology, otherwise only
    /// its value.
    private func scanned(_ code: ScannedCode) {
        guard let e = isCode(ed.selected) ? ed.selected : nil else { return }
        value = code.text
        var props: JSON = ["data": JSON(code.text)]
        if code.kind == e.type { props = props.with("symbology", JSON(code.symbology)) }
        Task { problem = await ed.setCode(e.id, props) }
    }

    @ViewBuilder private func validity(_ e: Element) -> some View {
        if let problem {
            HStack(alignment: .top, spacing: 6) {
                LIcon(.warn, Palette.red, size: 16)
                Text(problem).style(.caption.with(color: Palette.red))
            }
        } else if let column = ed.boundColumn(e) {
            HStack(spacing: 6) {
                LIcon(.link, Palette.muted, size: 16)
                Text(L("code_bound", column)).style(.caption)
            }
        } else {
            HStack(spacing: 6) {
                LIcon(.check, Palette.green, size: 16)
                let digit = Gtin.checkDigit(symbology: e.symbology, data: e.data ?? "")
                Text(digit.map { L("code_valid_check", $0) } ?? L("code_valid")).style(.caption.with(color: Palette.green))
            }
        }
    }

    private func binding(_ e: Element) -> some View {
        BindingMenu(ed: ed, e: e) {
            ListRow(
                title: L("binding"),
                subtitle: ed.boundColumn(e).map { column in
                    [L("binding_column", column), ed.dataSourceName].compactMap { $0 }.joined(separator: " · ")
                } ?? L("binding_none")
            ) {
                IconTile(.link)
            } trailing: {
                LIcon(.chevRight, Palette.muted, size: 18)
            }
        }
    }
}
