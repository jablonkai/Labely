import CoreGraphics
import Foundation

/// The part of a PDF page to import, as fractions of the page from its top-left corner.
public struct PageCrop: Equatable, Sendable {
    public var left: Double
    public var top: Double
    public var right: Double
    public var bottom: Double

    public init(left: Double, top: Double, right: Double, bottom: Double) {
        self.left = left
        self.top = top
        self.right = right
        self.bottom = bottom
    }

    public static let whole = PageCrop(left: 0, top: 0, right: 1, bottom: 1)
    /// Smallest side of a dragged crop, as a fraction of the page.
    public static let minSide = 0.02

    public var width: Double { right - left }
    public var height: Double { bottom - top }
    public var isWhole: Bool { self == .whole }

    /// The crop a drag from `from` to `to` selects on a preview of `size` points, in any
    /// direction and clamped to the page; `nil` while it is too small to mean one.
    public static func fromDrag(_ from: CGPoint, _ to: CGPoint, in size: CGSize) -> PageCrop? {
        guard size.width > 0, size.height > 0 else { return nil }
        func fraction(_ v: CGFloat, _ full: CGFloat) -> Double { min(max(Double(v / full), 0), 1) }
        let (ax, bx) = (fraction(from.x, size.width), fraction(to.x, size.width))
        let (ay, by) = (fraction(from.y, size.height), fraction(to.y, size.height))
        let crop = PageCrop(left: min(ax, bx), top: min(ay, by), right: max(ax, bx), bottom: max(ay, by))
        return crop.width >= minSide && crop.height >= minSide ? crop : nil
    }

    var json: JSON {
        ["left": JSON(left), "top": JSON(top), "right": JSON(right), "bottom": JSON(bottom)]
    }
}

/// One page of a picked PDF (`pdf.page`): the file's page count, the page's size and its
/// preview. `data` is the file as base64, as the engine takes it.
public struct PdfPage: Identifiable {
    /// Longest side of the preview, pixels.
    public static let previewPixels = 1024

    public let data: String
    public let pages: Int
    public let page: Int
    public let widthMm: Double
    public let heightMm: Double
    public let image: CGImage

    public var id: Int { page }
}

extension EditorState {
    /// Read the picked PDF at `url` and return its first page; a failure (not a PDF, a
    /// password, too large) is reported and gives `nil`.
    public func openPdf(_ url: URL) async -> PdfPage? {
        var bytes: Data?
        await app.report {
            let scoped = url.startAccessingSecurityScopedResource()
            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
            bytes = try Data(contentsOf: url)
        }
        guard let bytes else { return nil }
        return await pdfPage(bytes.base64EncodedString(), page: 1)
    }

    /// Page `page` (1-based) of the PDF `data` (base64); `nil` after a reported failure.
    public func pdfPage(_ data: String, page: Int) async -> PdfPage? {
        var out: PdfPage?
        await app.report {
            let r = try await engine.call("pdf.page", [
                "data_base64": JSON(data), "page": JSON(page), "max_px": JSON(PdfPage.previewPixels),
            ])
            guard let png = r["png_base64"]?.string.flatMap({ Data(base64Encoded: $0) }) else {
                throw CommandFailure(code: "internal", message: "pdf.page returned no preview", hint: nil)
            }
            out = PdfPage(
                data: data,
                pages: r["pages"]?.int ?? 1,
                page: r["page"]?.int ?? page,
                widthMm: r["page_width_mm"]?.double ?? 0,
                heightMm: r["page_height_mm"]?.double ?? 0,
                image: try Engine.image(png)
            )
        }
        return out
    }

    /// Place `page`, or the `crop` part of it, as an image (`element.add_pdf_page`). The
    /// engine rasterises it for the label's printer and fits it into the label.
    @discardableResult
    public func addPdfPage(_ page: PdfPage, crop: PageCrop = .whole) -> Task<Void, Never> {
        let params: JSON = ["data_base64": JSON(page.data), "page": JSON(page.page)]
        return exec("element.add_pdf_page", crop.isWhole ? params : params.with("crop", crop.json), select: true)
    }
}
