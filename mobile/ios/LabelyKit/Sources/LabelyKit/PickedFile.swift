import Foundation

/// A picked file is over `PickedFile.maxBytes`.
public struct FileTooLarge: Error, Equatable {}

/// Files the user picked or another app handed over. They are untrusted and may sit on a slow
/// provider, so they are read in chunks, off the main thread, and never past `maxBytes`
/// (`copyCapped` on Android). A URL may be security-scoped: it stays accessed until it is read.
enum PickedFile {
    /// Largest file the app takes in, as on Android.
    static let maxBytes = 32 * 1024 * 1024
    private static let chunkBytes = 64 * 1024

    /// Where the engine may read copies of picked files; `AppState` empties it at the start.
    static func importsDir(_ dataDir: URL) -> URL {
        dataDir.appendingPathComponent("imports", isDirectory: true)
    }

    /// Run blocking file work off the caller's actor.
    static func offMain<T: Sendable>(_ work: @escaping @Sendable () throws -> T) async throws -> T {
        try await Task.detached(priority: .userInitiated, operation: work).value
    }

    /// Copy `url` to the new file `target`; a failure leaves no file there.
    static func copy(_ url: URL, to target: URL) async throws {
        try await offMain { try copyNow(url, to: target) }
    }

    /// Have each of `files` written under its name into a new folder of `importsDir`, one after
    /// the other, all or none. `discard` one of the copies when the engine is done with them.
    static func stage(_ files: [(name: String, write: @Sendable (URL) throws -> Void)], in dataDir: URL) async throws -> [URL] {
        try await offMain {
            let folder = importsDir(dataDir).appendingPathComponent(UUID().uuidString, isDirectory: true)
            do {
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                return try files.map { file in
                    let copy = folder.appendingPathComponent(file.name)
                    try autoreleasepool { try file.write(copy) }
                    return copy
                }
            } catch {
                try? FileManager.default.removeItem(at: folder)
                throw error
            }
        }
    }

    static func stage(_ url: URL, in dataDir: URL) async throws -> URL {
        try await stage([(url.lastPathComponent, { @Sendable copy in try copyNow(url, to: copy) })], in: dataDir)[0]
    }

    /// Remove the folder `stage` made for `copy`.
    static func discard(_ copy: URL) {
        try? FileManager.default.removeItem(at: copy.deletingLastPathComponent())
    }

    /// All of the file at `url`. Blocks: call it in `offMain`.
    static func read(_ url: URL) throws -> Data {
        var bytes = Data()
        try stream(url) { bytes.append($0) }
        return bytes
    }

    /// Remove the copy of a file that iOS put into the app's `Inbox` to hand it over; a file
    /// anywhere else is not the app's to remove.
    static func discardInboxCopy(_ url: URL, home: URL = URL(fileURLWithPath: NSHomeDirectory())) {
        let file = url.resolvingSymlinksInPath()
        guard file.path.hasPrefix(home.resolvingSymlinksInPath().path + "/"),
              file.deletingLastPathComponent().lastPathComponent.hasSuffix("Inbox") else { return }
        try? FileManager.default.removeItem(at: file)
    }

    private static func copyNow(_ url: URL, to target: URL) throws {
        try Data().write(to: target, options: .withoutOverwriting)
        do {
            let out = try FileHandle(forWritingTo: target)
            defer { try? out.close() }
            try stream(url) { try out.write(contentsOf: $0) }
        } catch {
            try? FileManager.default.removeItem(at: target)
            throw error
        }
    }

    private static func stream(_ url: URL, _ sink: (Data) throws -> Void) throws {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        let input = try FileHandle(forReadingFrom: url)
        defer { try? input.close() }
        var total = 0
        var more = true
        while more {
            try autoreleasepool {
                guard let chunk = try input.read(upToCount: chunkBytes), !chunk.isEmpty else {
                    more = false
                    return
                }
                total += chunk.count
                if total > maxBytes { throw FileTooLarge() }
                try sink(chunk)
            }
        }
    }
}
