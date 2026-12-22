# Batch 1 — two-line converter health check

Scope read: `engine/two-line/src/lib.rs` (full), `engine/two-line-wasm/src/lib.rs`, `engine/hakfa-cli/src/main.rs`, Kotlin/Swift wrappers + tests list, `docs/hakfa/two-line-converter.md`.
Probes were run from a throwaway crate at `/tmp/kipan-hc/probe1` (path-dep on `engine/two-line`; nothing in the repo was touched).
Areas in flux (git log): `--` handling, Arabic-digit joins, attached single hyphen, emoji prefix (last 4 commits).

## Findings

### F1 — HIGH — `extract_convertible_target` panics on U+2028 / U+2029
- `engine/two-line/src/lib.rs:1361-1364`: `rfind(['\n','\r','\u{2028}','\u{2029}'])` then `&text[idx + 1..]`. `idx + 1` is only correct for 1-byte separators; U+2028/2029 are 3 bytes in UTF-8, so the slice start lands mid-char.
- Input: `extract_convertible_target("客 (hak)\u{2028}客 (hak)")` → `panicked at lib.rs:1363:41: start byte index 10 is not a char boundary`. Same for `\u{2029}`. **CONFIRMED** (ran it).
- Impact: `split_text_lines` (line 1259) deliberately treats these as line breaks, so the author clearly meant to support them; a panic across FFI (Android JNI / macOS swift-bridge) aborts the IME process. Text pasted from Word/web commonly carries U+2028.
- Fix: use `rfind` returning the char and advance by its `len_utf8()`:
```rust
let (last_newline, current_paragraph) = match text_before_cursor
    .char_indices().rev().find(|&(_, c)| matches!(c, '\n'|'\r'|'\u{2028}'|'\u{2029}')) {
    Some((idx, c)) => (Some(idx), &text_before_cursor[idx + c.len_utf8()..]),
    None => (None, text_before_cursor),
};
```
- Test:
```rust
#[test]
fn extract_target_handles_unicode_line_separators() {
    for sep in ['\u{2028}', '\u{2029}', '\n', '\r'] {
        let t = extract_convertible_target(&format!("首行{sep}客 (hak)")).unwrap();
        assert_eq!(t.text, "客 (hak)");
        assert_eq!(t.delete_before_utf16_len, "客 (hak)".encode_utf16().count());
    }
}
```

### F2 — HIGH/MEDIUM — super-polynomial time on a long ASCII token in rom-top mode (IME freeze)
- `is_valid_hakfa_syllable_ascii` (549-563) loops every split point and hashes `&s[..i]`, called from `can_segment_hakfa_ascii` (565-581) inside a double loop, called from `is_definitely_neutral_rom_token` (678) per token in `split_rom_neutral_and_core` (749-752). Effective cost ≈ O(n⁴) in token length.
- Input: `"a"×n + " ngai (我)"` (release build): n=200 → 26 ms, n=400 → 325 ms, n=800 → **5.2 s**, n=1600 → **78.8 s**. **CONFIRMED.** Android reads up to 4000 chars before cursor (`getTextBeforeCursor(4000,0)`), so a long unspaced token (URL-less base64, repeated letters, pasted hash) in the current paragraph hangs the keyboard thread / triggers ANR.
- Fix: (a) early-out in `is_definitely_neutral_rom_token`/`can_segment_hakfa_ascii` when `s.len()` exceeds a sane syllable-run bound (e.g. > 64 bytes ⇒ treat as neutral); (b) in `is_valid_hakfa_syllable_ascii` bound `i` by max initial length (2) instead of scanning all `0..=len`, and reject `len > 2 + max_final_len(4)` up front. (b) alone makes the DP O(n·k).
- Test:
```rust
#[test]
fn long_ascii_token_is_fast() {
    let s = format!("{} ngai (我)", "a".repeat(2000));
    let t = std::time::Instant::now();
    let _ = convert_kipan_text(&s, false, "auto");
    assert!(t.elapsed() < std::time::Duration::from_millis(200));
}
```

### F3 — MEDIUM — doc drift: `combinedText` separator
- `docs/hakfa/two-line-converter.md:21` says "a single `\n` separating the top block and bottom block (`topText + "\n" + bottomText`)". Code `lib.rs:1337-1341` uses `\n\n` when there is more than one line (`top\n\nbottom`), `\n` only for a single line. **CONFIRMED** by reading; macOS tests only assert the single-line form (`KipanConverterTests.swift:107,124`) and there is no Rust/Kotlin/Swift test pinning the multi-line combined output.
- Fix: update the doc (and say what the blank line is for); add a test:
```rust
#[test]
fn combined_text_multiline_has_blank_separator() {
    let r = convert_kipan_text("我 (ngai)\n你 (ngi)", false, "auto");
    assert_eq!(r.combined_text, "我\n你\n\nngai\nngi");
}
```

### F4 — MEDIUM — Android: surrounding-text fallback can rewrite the whole 4000-char lookbehind
- `lib.rs:1376-1385`: when the cursor is on an empty line (text before cursor ends in a newline) or the last paragraph has no annotations, the function falls back to the *entire* `text_before_cursor` and returns it as the target; the caller then `deleteSurroundingText` + `commitText`s it. Two consequences: (1) unrelated earlier paragraphs are re-flowed (annotation-free lines get duplicated into top/bottom blocks and the `\n\n` layout), (2) the 4000-char window can begin mid-line (and potentially mid-surrogate), so a truncated first line is converted as if complete. SUSPECTED for (2) (depends on host editor); (1) traced from code. The doc (line 42) states this fallback as intended, so this is a design risk rather than a bug — **needs maintainer** decision.
- Suggest: only fall back to multi-paragraph when the user has a selection; otherwise return None, or cut the window at the first `\n` inside it.

### F5 — MEDIUM/LOW — redundant fallback in both platform wrappers (AGENTS.md "No redundant fallback")
- `HakfaKipanConverter.kt` `convertKipanText` (`?: return ConversionResult(topText = text, bottomText = text, combinedText = "$text\n$text", …)`) and `KipanConverter.swift:~78-89` do the same when the bridge returns null. This silently shows the *unconverted* text duplicated on two lines as if it were a successful conversion (and `topLines = text.split("\n")` ignores `\r`, U+2028 that the engine splits on).
- Fix: surface failure (return nullable / `Result`) so UI can show an error toast instead of replacing the user's text with a doubled copy. Test: Kotlin test with a fake `Backend` returning null asserting the caller does not commit.

### F6 — LOW — nested/unbalanced brackets drop characters
- `BRACKET_REGEX` (line 53-55) excludes nested brackets, so `客 ((hag))` matches only the inner `(hag)`; the outer `(` sits in `between` as trailing space-then-open and is discarded by `split_between` (`trailing_space`). Output: han `客）`, rom `hag)` — an opening bracket lost, a stray close kept. **CONFIRMED.** Similarly `A.B.C. (客)` → `A.B.C` (final abbreviation dot lost) and `我 ( ) 你` → han `我 你`, rom `你` (rows misaligned).
- Suggest: preserve unmatched openers/trailing_space in the output; test inputs above.

### F7 — LOW — invisible chars get spaces inserted into the Hanji line
- BOM / ZWSP are not whitespace nor punct: `"\u{feff}我 (ngai)"` → han `"\u{feff} 我"`; `"我 (ngai)\u{200b}你 (ngi)"` → han `"我 \u{200b} 你"` (spaces inside a Hanji line). **CONFIRMED.** Strip `\u{feff}`, `\u{200b}`, `\u{200d}` (not ZWJ inside emoji!) at entry or treat as zero-width in `emit_neutral_segment`. Care: ZWJ is part of emoji sequences — only strip BOM/ZWSP.

### F8 — LOW — trailing whitespace of the converted selection is silently removed
- `"𠊎 (Ngǎi) 識 (sii)   "` → output trimmed (`han_line.trim()` at 1226-1227), and Android deletes `current_paragraph.encode_utf16().count()` including those spaces, so the user's trailing space/newline before the cursor is eaten. Minor UX; confirm intended.

### F9 — LOW — `_auto_space_romance` is a dead parameter end-to-end
- `parse_kipan_line_with_default(…, _auto_space_romance, …)` (1016) ignores it; it is plumbed through `convert_kipan_text`, wasm ABI (`auto_space_romance: u8`), Swift (`autoSpaceRomance`), Kotlin (always `false`). Either implement or remove (the wasm ABI change needs a coordinated web update — mark deprecated first).

### F10 — LOW — wasm crate
- `engine/two-line-wasm/src/lib.rs:20-23` `dealloc` rebuilds `Vec::from_raw_parts(ptr, 0, len)` assuming capacity == requested len; `Vec::with_capacity` only guarantees `>= len`. Works today for `u8` but is technically UB-adjacent; store `Box<[u8]>`/`into_boxed_slice` instead. `pack_output` packs `ptr << 32`, valid only on wasm32 (add `#[cfg(target_arch = "wasm32")]` or a `compile_error!`). `serde_json::to_vec(..).unwrap_or_default()` returns an empty payload on failure with no signal. `read_utf8` uses lossy decoding (fine). No tests exist for this crate.

### F11 — NIT — `hakfa-cli` is unrelated to two-line and has stale defaults
- `engine/hakfa-cli/src/main.rs:40`: default dict dir `repo_root/output/hakfa` does not exist in the repo (`ls output/hakfa` → no such directory; shipped dictionaries are in `assets/dictionaries/`; `dictionary/output/` has only `dictionary.csv`). The default invocation therefore errors with "無法開啟 FST 索引". The comment at line 9 says "Hakka self-name" (violates the project's `hakfa`-only rule; use "Hakfa"). `lect_name` returns "（未建）" for lects 3–7 while `:l` accepts 0..=7 and the project lect codes (AGENTS.md) are 1,6,2,3,4,5 — 6 (南四縣) is mislabelled/unnamed. `println!("%d")`-style `io::stdout().flush().unwrap()` panics on closed pipe (nit). No tests, not in docs/Makefile. Suggest default `assets/dictionaries` + lect names per AGENTS.md "Lect order" (**needs maintainer** for lect-code→name table).

### F12 — NIT — stale test header
- `KipanConverterTests.swift:2` still says "（KipanConverter Swift 移植版）" but the Swift code is now a thin wrapper over Rust; the tests are effectively integration tests of the engine through the bridge. Also `docs/hakfa/two-line-converter.md` doesn't mention: WASM entry, `--`/`---` rules, Arabic-digit entries joined with `-`, document-level order detection, `\n\n` layout, and its Platform sections omit that the Rust crate `engine/two-line` is the single implementation (lines 27 & 36 label Swift/Kotlin files as "Core").

## Checked and found OK
- `tokenize_line`/`split_between`/`split_text_lines` use char/`char_indices` with proper `len_utf8`; no byte-vs-char bug other than F1. `starts/ends_with_attached_single_hyphen` slice at ASCII `-` only (safe).
- `delete_before_utf16_len` correct for supplementary-plane Hanji and emoji (tested: `𠊎 (Ngǎi) 識 (sii)   ` → 20, emoji → 12).
- Empty / whitespace-only / punctuation-only / `--` / `---` / `[]` / `()` / lone `(` inputs: no panic, pass-through. CRLF, lone CR handled. Full-width Latin `ｈａｇ (客)` passes through unconverted (no pairs) — arguably expected.
- No `/Users/…` paths or personal data found in scoped files.

## Test gaps (top 5, ready to paste into `engine/two-line/src/lib.rs` tests)
1. `extract_convertible_target` with U+2028/2029 (F1 sketch).
2. Long-token performance guard (F2 sketch).
3. Multi-line `combined_text` layout (F3 sketch).
4. Nested bracket / unbalanced input must not lose characters:
```rust
#[test]
fn nested_brackets_do_not_drop_characters() {
    let r = convert_kipan_text("客 ((hag))", false, "auto");
    let all = format!("{}{}", r.top_text, r.bottom_text);
    assert_eq!(all.matches(['(', '（']).count(), all.matches([')', '）']).count());
}
```
5. Idempotence-ish / no-annotation inputs, plus invisible chars:
```rust
#[test]
fn bom_and_zwsp_do_not_add_spaces_to_hanji_line() {
    let r = convert_kipan_text("\u{feff}我 (ngai)\u{200b}你 (ngi)", false, "auto");
    assert!(!r.top_text.contains(' '));
}
```
Also missing entirely: any test for `two-line-wasm`, `hakfa-cli`, and Kotlin/Swift multi-line / null-backend paths; `convert_punct_to_romance` ordering (e.g. `"……"` vs `"…"` and `"——"` vs `"—"` are order-dependent in the REPLACEMENTS table — currently correct, but un-pinned).
