// The shortest key sequences the random typing tester found, typed into the
// Mac's own controller: the shell seam the tester (Rust) cannot reach.

import InputMethodKit
@testable import TaigiInputMethodCore
import XCTest

/// Each script is the tester's own text (`docs/hakfa/typing-fuzz.md`), so one
/// can be pasted from a failure it printed. The controller, the FFI, the
/// engine and the dictionaries are real; the client is a simulated document.
///
/// Endings rather than whole documents: which word a slot holds is the
/// dictionary's business.
@MainActor
final class ShrunkTypingScriptTests: XCTestCase {
    override func setUp() {
        super.setUp()
        restoreStandardSettingsAtTeardown()
        InstalledLexicon.installOnce()
    }

    /// `FIXED` of `typing_fuzz/known_issues.rs`, and the two faults planted to
    /// prove the tester catches them (`zu <BS>`, `sin1`).
    func testAPunctuationAfterAnAutoSpace_isFullWidthAndTouchesTheWord() throws {
        for (script, ending) in [
            ("<Set:autospace=on>u1,", "u，"),
            ("<Set:autospace=on>u1'", "u、"),
            ("<Set:autospace=on>u1}", "u』"),
            ("<Set:autospace=on>u1,,", "u，，"),
            ("<Set:autospace=on>u,", "u，"),
            ("<Set:both=on><Set:autospace=on>zu-kian1,", "]，"),
            ("<Set:autospace=on><Set:hanji=off>u1?!", "u?! "),
            // Deleted by hand first, the space leaves the same document.
            ("<Set:autospace=on>u1<BS>,", "u，"),
        ] {
            let field = try TypedField(script)
            XCTAssertTrue(field.document.hasSuffix(ending), "\(script): \(field.document)")
            XCTAssertFalse(field.isComposing, script)
        }
    }

    func testBackspace_takesOneLetter() throws {
        XCTAssertEqual(try TypedField("zu<BS>").document, "z")
    }

    func testASlotPick_writesTheScriptItsCellLeadsWith() throws {
        let field = try TypedField("sin")
        let cell = try XCTUnwrap(field.presenter.cells.first)
        try field.type("1")
        XCTAssertFalse(field.isComposing)
        XCTAssertEqual(field.document, cell.text)
        XCTAssertNotEqual(field.document, "sin", "a Hanji, not the reading")
    }

    /// `nzu2 <Set:display=romanOnly>`: `stale-preedit` of `known_issues.rs`,
    /// here as the user meets it. Not fixed: what a display change redraws is
    /// a contract of the core with three shells.
    func testADisplayChangeMidWord_redrawsThePreedit() throws {
        let field = try TypedField("nzu2")
        XCTAssertTrue(field.isComposing, "the pick took part of the input")
        while field.store.candidateDisplayMode != .romanOnly {
            field.controller.performShortcutAction(.cycleCandidateDisplayMode)
        }
        let shown = field.document
        try field.press(TestFixtures.arrowKeyDownEvent(.leftArrow, modifiers: .option))
        XCTExpectFailure("known, not fixed: the preedit waits for the next key") {
            XCTAssertEqual(shown, field.document)
        }
    }
}

/// A text field with the real controller typing into it. A key the controller
/// hands back is typed the way the host would.
@MainActor
private final class TypedField {
    let client = RecordingTextInputClient()
    let presenter = RecordingCandidatePresenter()
    let controller: TaigiInputController
    let store = SettingsStore()

    var document: String {
        client.documentTextForReads ?? ""
    }

    var isComposing: Bool {
        client.markedRangeInDocument != nil
    }

    init(_ script: String) throws {
        controller = try TestFixtures.makeInputController()
        controller.candidatePresenter = presenter
        controller.settings = store
        // What the tester starts from, whatever the case before left.
        store.storedIsHanjiFirst = true
        store.storedIsOutputBothScripts = false
        store.isAutoSpaceEnabled = false
        store.candidateDisplayMode = .sideBySide
        client.documentTextForReads = ""
        client.selectedRangeToReturn = NSRange(location: 0, length: 0)
        client.caretRects = Dictionary(
            uniqueKeysWithValues: (0 ..< 32).map { ($0, CGRect(x: 120, y: 400, width: 1, height: 18)) },
        )
        controller.activateServer(client)
        try type(script)
    }

    func type(_ script: String) throws {
        var rest = Substring(script)
        while let first = rest.first {
            guard first == "<", let end = rest.firstIndex(of: ">") else {
                try press(TestFixtures.keyDownEvent(characters: String(first)))
                rest = rest.dropFirst()
                continue
            }
            try runToken(rest[rest.index(after: rest.startIndex) ..< end])
            rest = rest[rest.index(after: end)...]
        }
    }

    private func runToken(_ token: Substring) throws {
        switch token {
        case "BS": try press(TestFixtures.keyDownEvent(characters: "\u{7F}"))
        case "Set:autospace=on": store.isAutoSpaceEnabled = true
        case "Set:both=on": store.storedIsOutputBothScripts = true
        case "Set:hanji=off": store.storedIsHanjiFirst = false
        default: throw UnknownToken(token: String(token))
        }
    }

    private struct UnknownToken: Error {
        let token: String
    }

    func press(_ event: NSEvent) throws {
        guard !controller.handle(event, client: client), let text = event.characters else { return }
        let caret = client.selectedRangeToReturn
        if text == "\u{7F}" {
            guard caret.location > 0 else { return }
            client.insertText("", replacementRange: NSRange(location: caret.location - 1, length: 1))
        } else {
            client.insertText(text, replacementRange: caret)
        }
    }
}
