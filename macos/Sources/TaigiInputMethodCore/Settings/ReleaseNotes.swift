// Hakfa fork: bundled release notes loader & post-upgrade banner state.

import Foundation

struct ReleaseNoteSection: Decodable, Sendable, Equatable {
    let kind: String
    let items: [String]
}

struct ReleaseNoteEntry: Decodable, Sendable, Equatable, Identifiable {
    let version: String
    let date: String
    let title: String
    let sections: [ReleaseNoteSection]

    var id: String {
        version
    }
}

private struct ReleaseNotesManifest: Decodable {
    let schemaVersion: Int
    let releases: [ReleaseNoteEntry]

    enum CodingKeys: String, CodingKey {
        case schemaVersion = "schema_version"
        case releases
    }
}

enum ReleaseNotesStore {
    static let bundled: [ReleaseNoteEntry] = load()

    static func load(from urls: [URL]? = nil) -> [ReleaseNoteEntry] {
        let candidateURLs = urls ?? [
            Bundle.main.url(forResource: "kipan-releases", withExtension: "json"),
            Bundle.main.resourceURL?.appendingPathComponent("kipan-releases.json"),
            URL(fileURLWithPath: "assets/changelog/kipan-releases.json"),
            URL(fileURLWithPath: "../assets/changelog/kipan-releases.json"),
            URL(fileURLWithPath: "../../assets/changelog/kipan-releases.json"),
            URL(fileURLWithPath: "../../../assets/changelog/kipan-releases.json"),
        ].compactMap(\.self)

        for url in candidateURLs {
            if let data = try? Data(contentsOf: url),
               let entries = decode(data: data)
            {
                return entries
            }
        }
        return []
    }

    static func decode(data: Data) -> [ReleaseNoteEntry]? {
        try? JSONDecoder().decode(ReleaseNotesManifest.self, from: data).releases
    }

    /// Strips SemVer build metadata (`+dev-...`) so `0.0.7+dev-20261130` matches `0.0.7`.
    static func baseVersion(of version: String) -> String {
        version.split(separator: "+", maxSplits: 1).first.map(String.init) ?? version
    }
}

enum ReleaseNotesBannerState {
    static let lastSeenVersionKey = "lastSeenChangelogVersion"

    /// Returns true only when upgrading from a previously recorded base version
    /// that differs from the currently installed base version.
    /// A fresh install records the current version silently and returns false.
    static func shouldShowBanner(
        installedVersion: String = AppVersion.installed,
        userDefaults: UserDefaults = .standard,
    ) -> Bool {
        let currentBase = ReleaseNotesStore.baseVersion(of: installedVersion)
        guard !currentBase.isEmpty else { return false }

        guard let lastSeen = userDefaults.string(forKey: lastSeenVersionKey),
              !lastSeen.isEmpty
        else {
            userDefaults.set(currentBase, forKey: lastSeenVersionKey)
            return false
        }
        return lastSeen != currentBase
    }

    static func markSeen(
        installedVersion: String = AppVersion.installed,
        userDefaults: UserDefaults = .standard,
    ) {
        let currentBase = ReleaseNotesStore.baseVersion(of: installedVersion)
        guard !currentBase.isEmpty else { return }
        userDefaults.set(currentBase, forKey: lastSeenVersionKey)
    }
}
