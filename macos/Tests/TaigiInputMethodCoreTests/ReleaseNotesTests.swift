// Hakfa fork: tests for release notes decoding and upgrade banner state.

@testable import TaigiInputMethodCore
import XCTest

final class ReleaseNotesTests: XCTestCase {
    private var suiteName = ""
    private var userDefaults = UserDefaults.standard

    override func setUpWithError() throws {
        try super.setUpWithError()
        suiteName = "ReleaseNotesTests.\(UUID().uuidString)"
        userDefaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
    }

    override func tearDown() {
        userDefaults.removePersistentDomain(forName: suiteName)
        super.tearDown()
    }

    func testDecodeBundledReleaseNotesSchema() throws {
        let json = """
        {
          "schema_version": 1,
          "releases": [
            {
              "version": "0.0.7",
              "date": "2026-11-30",
              "title": "腔頭快速鍵改為 ⌘⌃K",
              "sections": [
                {
                  "kind": "new",
                  "items": ["切換腔頭改為 ⌘⌃K"]
                }
              ]
            }
          ]
        }
        """
        let data = try XCTUnwrap(json.data(using: .utf8))
        let entries = try XCTUnwrap(ReleaseNotesStore.decode(data: data))
        XCTAssertEqual(entries.count, 1)
        XCTAssertEqual(entries[0].version, "0.0.7")
        XCTAssertEqual(entries[0].sections[0].kind, "new")
        XCTAssertEqual(entries[0].sections[0].items, ["切換腔頭改為 ⌘⌃K"])
    }

    func testBaseVersionStripsDevMetadata() {
        XCTAssertEqual(ReleaseNotesStore.baseVersion(of: "0.0.7+dev-20261130-1800"), "0.0.7")
        XCTAssertEqual(ReleaseNotesStore.baseVersion(of: "0.0.6"), "0.0.6")
    }

    func testFreshInstallRecordsVersionSilentlyWithoutBanner() {
        let shouldShow = ReleaseNotesBannerState.shouldShowBanner(
            installedVersion: "0.0.7+dev-20261130",
            userDefaults: userDefaults,
        )
        XCTAssertFalse(shouldShow)
        XCTAssertEqual(userDefaults.string(forKey: ReleaseNotesBannerState.lastSeenVersionKey), "0.0.7")
    }

    func testUpgradeShowsBannerUntilMarkedSeen() {
        userDefaults.set("0.0.6", forKey: ReleaseNotesBannerState.lastSeenVersionKey)

        XCTAssertTrue(
            ReleaseNotesBannerState.shouldShowBanner(
                installedVersion: "0.0.7+dev-20261130",
                userDefaults: userDefaults,
            ),
        )

        ReleaseNotesBannerState.markSeen(
            installedVersion: "0.0.7+dev-20261130",
            userDefaults: userDefaults,
        )

        XCTAssertFalse(
            ReleaseNotesBannerState.shouldShowBanner(
                installedVersion: "0.0.7+dev-20261130",
                userDefaults: userDefaults,
            ),
        )
    }
}
