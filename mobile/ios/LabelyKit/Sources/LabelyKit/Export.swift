import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

public enum ExportFormat: String, Sendable, CaseIterable {
    case png, pdf
}

/// Export file naming. The engine writes PNG and PDF only, as the 1-bit print raster.
public enum Export {
    public static let dpis = [203, 300, 600]
    public static let defaultDpi = 300

    /// The document name as a file name: path separators and control characters become `-`.
    public static func baseName(_ docName: String) -> String {
        let bad = CharacterSet(charactersIn: "/\\:*?\"<>|").union(.controlCharacters).union(.newlines)
        let name = String(docName.unicodeScalars.map { bad.contains($0) ? "-" : Character($0) })
            .trimmingCharacters(in: .whitespaces.union(CharacterSet(charactersIn: ".")))
        return name.isEmpty ? "label" : name
    }

    /// `<doc name>.<ext>`, or `<doc name>-<record>.<ext>` for one file of a record series.
    public static func fileName(docName: String, record: Int? = nil, format: ExportFormat) -> String {
        baseName(docName) + (record.map { "-\($0)" } ?? "") + "." + format.rawValue
    }
}

/// Page of a label sheet: the `page` of the `sheet` of `export.pdf`.
public enum SheetPage: String, Sendable, CaseIterable {
    case a4, letter, custom
}

/// A PDF export multi-up on sheets, for an office printer: the `sheet` of `export.pdf`. A cell
/// is as large as the label and the engine refuses a grid that does not fit the page. `rows`
/// and `columns` of 0 mean as many as fit; `centred` leaves the margins to the engine, which
/// centres the grid. `start` is the first cell filled on the first sheet, counted row by row.
public struct SheetOptions: Sendable, Equatable {
    /// Most rows or columns the engine takes.
    public static let maxCells = 100

    public var page = SheetPage.a4
    public var pageWidthMm = 210.0
    public var pageHeightMm = 297.0
    public var rows = 0
    public var columns = 0
    public var centred = true
    public var marginTopMm = 10.0
    public var marginLeftMm = 10.0
    public var gapXMm = 0.0
    public var gapYMm = 0.0
    public var start = 1

    public init() {}

    public var params: JSON {
        var p: [String: JSON] = [
            "page": JSON(page.rawValue), "gap_x_mm": JSON(gapXMm), "gap_y_mm": JSON(gapYMm), "start": JSON(start),
        ]
        if page == .custom {
            p["page_width_mm"] = JSON(pageWidthMm)
            p["page_height_mm"] = JSON(pageHeightMm)
        }
        if rows > 0 { p["rows"] = JSON(rows) }
        if columns > 0 { p["columns"] = JSON(columns) }
        if !centred {
            p["margin_top_mm"] = JSON(marginTopMm)
            p["margin_left_mm"] = JSON(marginLeftMm)
        }
        return .object(p)
    }
}

extension EditorState {
    /// Records an export of everything writes: the rows of the data, 1 without data.
    public var recordCount: Int { max(data?.rowCount ?? 1, 1) }

    /// Write the label into `<data dir>/exports` (emptied first; the engine may write only
    /// below its data directory) and return the files, for the share sheet or the save picker.
    /// PDF is one file with a page per record; PNG with `allRecords` is one file per record.
    /// With `sheet` a PDF has its labels multi-up on sheets.
    /// A failure becomes the toast message and gives no files.
    public func export(format: ExportFormat, dpi: Int, allRecords: Bool, sheet: SheetOptions? = nil) async -> [URL] {
        guard let doc, !exporting else { return [] }
        exporting = true
        defer { exporting = false }
        let fm = FileManager.default
        let dir = engine.dataDir.appendingPathComponent("exports", isDirectory: true)
        let hasData = (data?.rowCount ?? 0) > 0
        var files: [URL] = []
        await app.report {
            try? fm.removeItem(at: dir)
            try fm.createDirectory(at: dir, withIntermediateDirectories: true)
            switch format {
            case .pdf:
                let url = dir.appendingPathComponent(Export.fileName(docName: doc.name, format: .pdf))
                try await engine.call("export.pdf", [
                    "doc_id": JSON(docId), "path": JSON(url.path), "dpi": JSON(dpi),
                    "records": JSON(recordsParam(all: allRecords)), "count": hasData ? nil : 1,
                    "sheet": sheet?.params ?? .null,
                ])
                files = [url]
            case .png:
                let series = allRecords && hasData
                var out: [URL] = []
                for n in series ? Array(1...recordCount) : [record] {
                    let url = dir.appendingPathComponent(Export.fileName(docName: doc.name, record: series ? n : nil, format: .png))
                    try await engine.call("export.png", [
                        "doc_id": JSON(docId), "path": JSON(url.path), "dpi": JSON(dpi), "record": hasData ? JSON(n) : nil,
                    ])
                    out.append(url)
                }
                files = out
            }
        }
        return files
    }
}

/// A picked photo made ready for `element.add_image`.
public enum ImageImport {
    /// The longer side of an embedded image, in pixels.
    public static let maxPixels = 1024
    /// Most pictures attached as data at once, as on Android.
    public static let maxDataImages = 100

    public struct Prepared: Sendable, Equatable {
        public let png: Data
        public let width: Int
        public let height: Int
    }

    /// Decode `data` (any format ImageIO reads), apply its orientation, scale it down so the
    /// longer side is at most `maxPixels`, and encode it as PNG.
    public static func prepare(_ data: Data) throws -> Prepared {
        let image = try thumbnail(CGImageSourceCreateWithData(data as CFData, nil))
        return Prepared(png: try encode(image, as: .png), width: image.width, height: image.height)
    }

    /// `data` ready for `data.attach_images`: a small upright picture that the engine reads stays
    /// as it is; any other is scaled as in `prepare` and encoded as PNG when it has transparency,
    /// else as JPEG (a photo stays small in the document).
    static func dataImage(_ data: Data) throws -> Data {
        let src = CGImageSourceCreateWithData(data as CFData, nil)
        if let src, fitsAsIs(src, bytes: data.count) { return data }
        let image = try thumbnail(src)
        let opaque = [.none, .noneSkipFirst, .noneSkipLast].contains(image.alphaInfo)
        return try encode(image, as: opaque ? .jpeg : .png)
    }

    private static func fitsAsIs(_ src: CGImageSource, bytes: Int) -> Bool {
        guard let type = CGImageSourceGetType(src) as String?,
              [UTType.png, .jpeg, .bmp, .webP].contains(where: { $0.identifier == type }),
              let props = CGImageSourceCopyPropertiesAtIndex(src, 0, nil) as? [CFString: Any],
              let width = props[kCGImagePropertyPixelWidth] as? Int,
              let height = props[kCGImagePropertyPixelHeight] as? Int
        else { return false }
        // No larger than its raw pixels may be: metadata can outweigh a small picture.
        return max(width, height) <= maxPixels && (props[kCGImagePropertyOrientation] as? Int ?? 1) == 1
            && bytes <= maxPixels * maxPixels * 4
    }

    /// The picture upright, its longer side at most `maxPixels`.
    private static func thumbnail(_ src: CGImageSource?) throws -> CGImage {
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: maxPixels,
        ]
        guard let src,
              let image = CGImageSourceCreateThumbnailAtIndex(src, 0, options as CFDictionary)
        else { throw CommandFailure(code: "bad_params", message: "cannot read the image", hint: nil) }
        return image
    }

    private static func encode(_ image: CGImage, as type: UTType) throws -> Data {
        let out = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(out, type.identifier as CFString, 1, nil) else {
            throw CommandFailure(code: "internal", message: "cannot encode the image", hint: nil)
        }
        // The quality counts for JPEG only.
        CGImageDestinationAddImage(dest, image, [kCGImageDestinationLossyCompressionQuality: 0.9] as CFDictionary)
        guard CGImageDestinationFinalize(dest) else {
            throw CommandFailure(code: "internal", message: "cannot encode the image", hint: nil)
        }
        return out as Data
    }

    /// The largest frame with the picture's aspect ratio inside the label, 1 mm from its edges,
    /// centred.
    public static func frame(pixelWidth: Int, pixelHeight: Int, labelWidthMm: Double, labelHeightMm: Double) -> FrameMm {
        let maxW = max(labelWidthMm - 2, Handle.minMm)
        let maxH = max(labelHeightMm - 2, Handle.minMm)
        let ratio = Double(max(pixelWidth, 1)) / Double(max(pixelHeight, 1))
        var w = maxW
        var h = w / ratio
        if h > maxH {
            h = maxH
            w = h * ratio
        }
        w = max(round1(w), 0.1)
        h = max(round1(h), 0.1)
        return FrameMm(x: round1((labelWidthMm - w) / 2), y: round1((labelHeightMm - h) / 2), width: w, height: h)
    }
}

extension ImageImport {
    /// Whether `url` is a picture, by its type.
    public static func accepts(_ url: URL) -> Bool {
        let type = (try? url.resourceValues(forKeys: [.contentTypeKey]))?.contentType ?? UTType(filenameExtension: url.pathExtension)
        return type?.conforms(to: .image) == true
    }

    /// The `element.add_image` parameters that fit `p` into a label of that size.
    static func params(_ p: Prepared, labelWidthMm: Double, labelHeightMm: Double) -> JSON {
        frame(pixelWidth: p.width, pixelHeight: p.height, labelWidthMm: labelWidthMm, labelHeightMm: labelHeightMm)
            .props.with("data_base64", JSON(p.png.base64EncodedString())).with("mime", "image/png")
    }
}

extension AppState {
    /// A picture another app handed over (#288), as on Android: a new label of the first preset
    /// size with the picture fitted in, saved at once. A picture that cannot be read, or that
    /// the engine refuses, leaves no label and the open editor as it is.
    @discardableResult
    public func openImage(_ url: URL) -> Task<Void, Never> {
        Task {
            await report {
                let image = try await PickedFile.offMain {
                    defer { PickedFile.discardInboxCopy(url) }
                    return try ImageImport.prepare(PickedFile.read(url))
                }
                let (w, h) = Self.presetSizes[0]
                let created = try await engine.call("doc.new", [
                    "width_mm": JSON(w), "height_mm": JSON(h), "printer_model": JSON(modelId), "name": JSON(newLabelName),
                ])
                guard let docId = created["doc_id"]?.string else { return }
                let ed = EditorState(app: self, docId: docId)
                do {
                    try await engine.call("element.add_image", ImageImport.params(image, labelWidthMm: w, labelHeightMm: h).with("doc_id", JSON(docId)))
                    try await ed.refresh()
                    try await ed.save()
                } catch {
                    _ = try? await engine.call("doc.close", ["doc_id": JSON(docId)])
                    throw error
                }
                if editor != nil { await closeEditor().value }
                editor = ed
            }
        }
    }
}

extension EditorState {
    /// Add a picked image: scaled down, embedded as PNG, selected.
    @discardableResult
    public func addImage(_ data: Data) -> Task<Void, Never> {
        Task {
            guard let label = doc?.label else { return }
            var prepared: ImageImport.Prepared?
            // Decoding a photo takes a moment: off the main actor.
            await app.report { prepared = try await Task.detached { try ImageImport.prepare(data) }.value }
            guard let p = prepared else { return }
            await exec("element.add_image", ImageImport.params(p, labelWidthMm: label.widthMm, labelHeightMm: label.heightMm), select: true).value
        }
    }
}

extension EditorState {
    /// A copy of the document as `<name>.labely` in `<data dir>/exports`, for the system's
    /// "save to" picker or the share sheet (Save a copy / Save As). `nil` after a failure.
    public func exportCopy() async -> URL? {
        guard let doc else { return nil }
        var out: URL?
        await app.report {
            if !saved || doc.path == nil { try await save() }
            guard let path = self.doc?.path else { return }
            let fm = FileManager.default
            let dir = engine.dataDir.appendingPathComponent("exports", isDirectory: true)
            try? fm.removeItem(at: dir)
            try fm.createDirectory(at: dir, withIntermediateDirectories: true)
            let url = dir.appendingPathComponent(Export.baseName(doc.name) + ".labely")
            try fm.copyItem(atPath: path, toPath: url.path)
            out = url
        }
        return out
    }
}
