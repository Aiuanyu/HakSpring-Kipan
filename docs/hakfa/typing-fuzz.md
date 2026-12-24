# The random typing tester (試打機)

`make typing-fuzz` types at random the way a person does — syllables, digit picks, Space / Enter, punctuation, Backspace, arrows, the symbol picker, a click elsewhere, a setting changed mid-word — and checks after **every key** that the document holds what the user is owed. A sequence that breaks a promise is shrunk to the shortest one that still does.

Code: `desktop/crates/taigi-desktop-core/tests/typing_fuzz/`.

## Run it

```sh
make typing-fuzz                       # the short run: 256 sequences, fixed seed (what CI runs)
make typing-fuzz SECONDS=600           # ten minutes, a new seed each time (printed)
make typing-fuzz CASES=5000            # by count
make typing-fuzz SEED=1000104 CASES=1  # draw one sequence again
make typing-fuzz SECONDS=600 FOCUS=scale  # one area only: scale, telex, poj, keys, custom
make typing-fuzz STRICT=1              # known, unfixed bugs fail the run too
KIPAN_FUZZ_REPLAY='<Set:autospace=on> u1,' make typing-fuzz   # type one script, see the field after each key
```

It needs `cargo` and `protoc`, no built app, no `make dict` and no `make build`: the engine is linked from source, the dictionaries are the committed `assets/dictionaries/`. The first run compiles the `fuzz` profile of `desktop/Cargo.toml` (optimised, overflow checks and debug assertions on).

**It never touches your own data.** Settings live in memory. The learning stores open in a new directory under `desktop/target/tmp/typing-fuzz-*` and are emptied before every sequence; the next run removes what a finished one left. It does not install, load or talk to an input method, and opens no window.

**Areas.** Half the sequences stay on what everybody types. The other half each turn on one thing only some users do — `scale` (five-level tones, in all six lects), `telex`, `poj`, `keys` (rebound shortcuts: Enter and Shift+Enter swapped, Space on another action, the page keys on marks, Ctrl combinations, everything unbound) or `custom` (words added to the custom dictionary) — and type what belongs to it. `FOCUS` keeps a run on one. After a change to one of these, give it ten minutes of its own.

## Read a failure

```
---- typing-fuzz: mark-width ----
typed ',', owed '，': "u, "
shortest sequence (4 actions): <Set:autospace=on> u1,
type it again:  KIPAN_FUZZ_REPLAY='<Set:autospace=on> u1,' make typing-fuzz
draw it again:  make typing-fuzz SEED=20261225 CASES=1
    <Set:autospace=on> |
    u                «u»|
    1                u |
    ,                u, |
```

`|` is the caret, `«…»` the composition and `⏎` a line break. `NOT REPEATABLE` marks a failure that did not come back when typed again: look for a race, not for a key. In a script a character is its own key; `<Space>` `<Enter>` `<S-Enter>` `<BS>` `<Esc>` `<A-Left>` are named keys, `<C-=>` is Ctrl with a key, `<Set:name=value>` a setting, `<Sym:，>` a pick from the symbol picker, `<Click:500>` a click halfway through the text, `<Refocus>` a visit to another field. Blanks between tokens mean nothing. Every sequence starts from the shipped settings with nothing learned.

A run goes on past a failure and reports each kind once, with a count; twelve kinds end it.

## What it checks

`rig.rs` `invariant` is the list. In short:

| Name | Promise |
|---|---|
| `mark-width` | a mark is full width under Hanji-first and half width otherwise, whichever path wrote it — so also the same whether the auto space was swapped or deleted by hand first |
| `text-lost` | a typed or picked mark, digit or space is in the document |
| `space-before-mark` / `space-after-full-width-mark` / `double-space` / `arm-without-space` | the auto space (`docs/architecture/behavioral-invariants.md` §23) |
| `document-touched-while-composing` | letters, tones, Backspace, arrows, Escape leave the document alone |
| `state-disagrees` / `preedit-behind-the-settings` | preedit, manager and candidate list agree |
| `pick-writes-another-word` | a pick writes the word its cell showed, after the words picked before it |
| `broken-brackets` | dual-script brackets and ruby tags are whole and not empty |
| `composition-never-ends` | Commit, Cancel and enough Backspaces end a composition |
| `backspace-does-not-undo-a-letter` | Backspace right after a letter restores the pending input |
| `tone-key-edits-letters` / `tone-key-at-the-caret-edits-letters` | a tone key marks the syllable and leaves its letters alone, wherever the caret is |
| `tone-keys-type-another-tone` | the keys [`tone-input.md`](tone-input.md) names for a tone type that tone, in the lect chosen |
| `custom-word-missing` | a custom word, typed to its end, is in the list |
| `engine-error` | no panic (the FFI envelope hides them) and no failed round trip |

**Never loosen one to get a green run.** If it is wrong, say why in the code; if the bug is real and stays for now, record it.

## Known, unfixed bugs

`known_issues.rs` lists them, each with a predicate no wider than its cause and the shortest scripts. A match is counted and printed as `KNOWN, NOT FIXED`, and does not fail the run (`STRICT=1` does). The test `known_issues_still_reproduce` fails once one stops happening: **the change that fixes a bug moves its scripts to `FIXED`**, with the text they owe, and from then on the tester guards it.

`learning.rs` holds two more that a random sequence cannot reach — a phrase deleted on the Learning Records page and offered all the same — as tests that pass while the bug is there; each says which line to turn round with the fix.

## What it cannot see

- **The macOS shell** — `TaigiInputController.swift` and `ComposingBackend.swift` (IMKit events, the client's `selectedRange`, the Swift twin of the swap check). `SimulatedDocumentSurface` follows its rules; it does not run it.
- **Windows and Linux shells**, and any real application, window or font.
- **Android** — its key handling is Kotlin (`TextInputKeyHandler.kt`) and shares only the engine.
- TPS: not typed yet.
- Whether the *right* candidate is ranked first: that is `evaluate_golden`, and, on real articles, [copy typing](../../tools/hakfa/copy-typing/README.md) (`copy.rs`).
