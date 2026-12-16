import Foundation
import Testing

@testable import LabelyKit

/// Settings of the app target that the package cannot import, read from its sources.
struct AppTargetTests {
    private func source(_ path: String) throws -> String {
        let ios = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        return try String(contentsOf: ios.appendingPathComponent("Labely/\(path)"), encoding: .utf8)
    }

    /// The default policy would run the intents from the lock screen.
    @Test func intentsAndEntitiesNeedAnUnlockedDevice() throws {
        let blocks = try source("Labely/Intents.swift").components(separatedBy: "\nstruct ").dropFirst()
        let exposed = blocks.filter { block in
            let head = block.prefix { $0 != "{" }
            return head.contains(": AppIntent ") || head.contains(": AppEntity ")
        }
        #expect(exposed.count == 9)
        for block in exposed {
            let name = block.prefix { $0 != ":" }
            #expect(block.contains("static let authenticationPolicy = IntentAuthenticationPolicy.requiresAuthentication"), "\(name)")
        }
    }

    /// `tcp:` printers need the local network text, in Debug and Release and in the catalog.
    @Test func localNetworkUsageIsDescribed() throws {
        let project = try source("Labely.xcodeproj/project.pbxproj")
        #expect(project.components(separatedBy: "INFOPLIST_KEY_NSLocalNetworkUsageDescription = \"").count == 3)
        let strings = try #require(try JSON(parsing: source("Labely/InfoPlist.xcstrings"))["strings"])
        #expect(strings["NSLocalNetworkUsageDescription"] != nil)
    }
}
