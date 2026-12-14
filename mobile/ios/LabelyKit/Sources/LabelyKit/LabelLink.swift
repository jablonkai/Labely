import Foundation

/// A label as a `labely://open#v1.…` link (ADR-0057): what `doc.share_link` answered.
public struct LabelLink: Sendable, Equatable {
    /// Nil when the label is too large for a link: the file is shared instead.
    public let url: String?
    public let bytes: Int
    public let fitsQr: Bool
    /// The QR code as PNG, when it was asked for and the link fits one.
    public let qrPng: Data?

    init(_ r: JSON) {
        url = r["url"]?.string.flatMap { $0.isEmpty ? nil : $0 }
        bytes = r["bytes"]?.int ?? 0
        fitsQr = r["fits_qr"]?.bool ?? false
        qrPng = r["qr_png_base64"]?.string.flatMap { Data(base64Encoded: $0) }
    }

    /// Whether `url` is a Labely share link the app opens (scheme `labely`, host `open`).
    public static func accepts(_ url: URL) -> Bool {
        url.scheme?.lowercased() == "labely" && url.host?.lowercased() == "open" && url.fragment?.isEmpty == false
    }
}

extension EditorState {
    /// The label as a share link, with its QR code when `qr`. A failure becomes the toast
    /// message and gives nil.
    public func shareLink(qr: Bool) async -> LabelLink? {
        var link: LabelLink?
        await app.report {
            link = LabelLink(try await engine.call("doc.share_link", ["doc_id": JSON(docId), "qr_png": JSON(qr)]))
        }
        return link
    }
}

extension AppState {
    /// Open a share link as a new label (`doc.open_link`). Like a picked file, it is saved at
    /// once as a new file of its own in app storage, never over an existing one. The open
    /// editor is closed (and saved) once the link opened; a bad link leaves it as it is and
    /// becomes the toast message.
    @discardableResult
    public func openLink(_ url: String) -> Task<Void, Never> {
        Task {
            await report {
                let opened = try await engine.call("doc.open_link", ["url": JSON(url.trimmingCharacters(in: .whitespacesAndNewlines))])
                guard let docId = opened["doc_id"]?.string else { return }
                let ed = EditorState(app: self, docId: docId)
                try await ed.refresh()
                try await ed.save()
                if editor != nil { await closeEditor().value }
                editor = ed
                message = .linkOpened
            }
        }
    }
}
