import SQLite3
@testable import TaigiInputMethodCore
import XCTest

/// Runs on `dictionary/tests/fixtures/gloss-fixture.sql`, a few real words of `gloss.db`, so the
/// suite never depends on (and never silently skips without) the untracked shipped database.
/// Android's `GlossSearchTest` asks the same questions of the same fixture.
final class GlossRepositoryTests: XCTestCase {
    private var repo: GlossRepository!

    override func setUpWithError() throws {
        let path = NSTemporaryDirectory() + "gloss-fixture-\(UUID().uuidString).db"
        addTeardownBlock { try? FileManager.default.removeItem(atPath: path) }
        let sql = try String(contentsOf: TestFixtures.glossFixture, encoding: .utf8)
        var db: OpaquePointer?
        XCTAssertEqual(sqlite3_open(path, &db), SQLITE_OK)
        XCTAssertEqual(sqlite3_exec(db, sql, nil, nil, nil), SQLITE_OK, String(cString: sqlite3_errmsg(db)))
        sqlite3_close(db)
        repo = GlossRepository(databasePath: path)
    }

    private func readings(_ query: String, _ lect: String) -> [String] {
        repo.search(query: query).filter { $0.word == query && $0.lectId == lect }.map(\.reading)
    }

    func testPolyphone_returnsEveryReadingOfEachLect() {
        XCTAssertEqual(readings("行", "xiien"), ["hǎng", "hǒng", "hen"])
        XCTAssertEqual(readings("好", "xiien"), ["hau", "hò"])
        XCTAssertEqual(readings("重", "xiien"), ["cúng", "cǔng", "qiǔng", "cung", "dong"])
        XCTAssertEqual(readings("重", "hoiliug"), ["chùng", "chung", "chiung", "chūng", "diǒng"])
        XCTAssertEqual(readings("春", "xiien"), ["cún"])
        XCTAssertEqual(readings("拳頭", "xiien"), ["kiěn těu"])
        XCTAssertEqual(readings("拳頭", "taibu"), ["kiěn těu", "kiǔn těu"])
    }

    func testRegionalReadings_followTheGeneralOnesAndCarryTheirPlace() {
        let entries = repo.search(query: "行").filter { $0.word == "行" && $0.lectId == "ngiaupin" }
        XCTAssertEqual(entries.map(\.reading), ["hang", "hong", "hén", "hàng", "hòng", "hen"])
        XCTAssertEqual(
            entries.map(\.dialectTags),
            ["", "", "", "卓蘭　桃園　平鎮", "卓蘭　桃園　平鎮", "卓蘭　平鎮　竹北"],
        )
    }

    func testHeadwordQuery_ordersResultsByLect() {
        let headwords = repo.search(query: "飯包").filter { !$0.isSynonymHit }
        var lects = headwords.map(\.lectId)
        lects = lects.enumerated().filter { $0.offset == 0 || lects[$0.offset - 1] != $0.element }.map(\.element)
        XCTAssertEqual(lects, ["xiien", "namxiian", "hoiliug", "taibu", "ngiaupin", "zhioon"])
        XCTAssertEqual(headwords.first?.word, "飯包")
    }

    func testSynonymQuery_findsAssociatedHeadwords() throws {
        let entry = try XCTUnwrap(repo.search(query: "便當").first)
        XCTAssertEqual(entry.word, "飯包")
        XCTAssertTrue(entry.isSynonymHit)
        XCTAssertEqual(entry.matchedKeyword, "便當")
    }

    func testSynonymQuery_returnsOnlyTheReadingWithThatMeaning() {
        let entries = repo.search(query: "良好").filter { $0.lectId == "xiien" }
        XCTAssertEqual(entries.map(\.reading), ["hò"])
    }

    func testPrefixQuery_keepsEveryReadingOfTheLongerWord() {
        let entries = repo.search(query: "尞天").filter { $0.lectId == "zhioon" }
        XCTAssertEqual(entries.map(\.word), ["尞天穿", "尞天穿"])
        XCTAssertEqual(entries.map(\.reading), ["leeu těen chěen", "leeu těen chǒn"])
        XCTAssertFalse(entries.contains(where: \.isSynonymHit))
    }

    func testLectFilter_bringsFilteredLectToFirst() {
        let entries = repo.search(query: "行", lectFilter: "hoiliug")
        XCTAssertEqual(entries.prefix(3).map(\.reading), ["hang", "hong", "hēn"])
        XCTAssertTrue(entries.prefix(3).allSatisfy { $0.lectId == "hoiliug" })
        XCTAssertEqual(entries.dropFirst(3).first?.lectId, "xiien")
    }

    func testMissingDatabase_returnsNothing() {
        XCTAssertTrue(GlossRepository(databasePath: "/nonexistent/gloss.db").search(query: "行").isEmpty)
    }
}
