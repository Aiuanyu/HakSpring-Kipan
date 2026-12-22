//! One typist at one text field: runs each action the way a desktop shell
//! does (`macos/crates/taigi-macos-ffi/src/session.rs`) and checks after it
//! that what stands in the document is what the user is owed.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use taigi_desktop_core::composing::{
    insert_symbol, perform_intent, represent_list, CandidateScript, CandidateSource, Clock,
    ComposingManager, EngineNextWord, IntentSurface,
};
use taigi_desktop_core::engine;
use taigi_desktop_core::keys::{ComposingKeyBindings, ComposingKeyIntent, KeyEventSnapshot};
use taigi_desktop_core::platform::DesktopPlatform;
use taigi_desktop_core::policies;
use taigi_desktop_core::settings::{EngineSettings, InputMode, SettingsDocument, SettingsProvider};

use crate::sandbox;
use crate::script::{document_character, key_event, Action, Named, Setting};
use crate::surface::{Preedit, SimulatedDocumentSurface, Write};

/// The Mac: Kipan's proof of concept, and the platform the maintainer types on.
const PLATFORM: DesktopPlatform = DesktopPlatform::MacOS;

/// What the tester holds every key to. The name is what a failure is known
/// by: shrinking keeps to it, and `known_issues.rs` matches on it.
pub mod invariant {
    /// Full width under Hanji-first, half width otherwise, whichever path wrote the mark.
    pub const MARK_WIDTH: &str = "mark-width";
    /// A typed or picked mark, digit or space is in the document, at the caret.
    pub const TEXT_LOST: &str = "text-lost";
    /// An auto space never stays in front of a mark that attaches to the word.
    pub const SPACE_BEFORE_MARK: &str = "space-before-mark";
    /// A full-width mark takes no auto space after it.
    pub const SPACE_AFTER_FULL_WIDTH: &str = "space-after-full-width-mark";
    /// The input method never writes its space beside one that is there.
    pub const DOUBLE_SPACE: &str = "double-space";
    /// The swap is armed only on a space.
    pub const ARM: &str = "arm-without-space";
    /// Keys that edit the composition leave the document alone.
    pub const DOCUMENT_TOUCHED: &str = "document-touched-while-composing";
    /// The preedit on screen, the manager's mirror and the list agree.
    pub const STATE: &str = "state-disagrees";
    /// A setting changed mid-word shows in the preedit at once.
    pub const STALE_PREEDIT: &str = "preedit-behind-the-settings";
    /// A pick writes the word its cell showed, after the ones picked before it.
    pub const PICK: &str = "pick-writes-another-word";
    /// Backspace right after a letter leaves what was there before the letter.
    pub const UNDO: &str = "backspace-does-not-undo-a-letter";
    /// Brackets of a dual-script commit are whole and not empty.
    pub const BRACKETS: &str = "broken-brackets";
    /// Commit, Cancel and Backspace end a composition.
    pub const NEVER_ENDS: &str = "composition-never-ends";
    /// No panic, no failed round trip.
    pub const ENGINE_ERROR: &str = "engine-error";
}

#[derive(Clone, Debug)]
pub struct Violation {
    pub invariant: &'static str,
    pub detail: String,
    /// The character the key types, for the invariants about marks.
    pub typed: Option<char>,
    /// Whether the key found an auto space it could swap with.
    pub was_swap_open: bool,
    pub is_full_width: bool,
}

/// Settings that change under the manager's feet, as `settings.json` does.
#[derive(Default)]
struct LiveSettings(Mutex<Arc<SettingsDocument>>);

impl LiveSettings {
    fn change(&self, setting: Setting) {
        setting.write(Arc::make_mut(&mut self.0.lock().expect("settings")));
    }
}

impl SettingsProvider for LiveSettings {
    fn current(&self) -> Arc<SettingsDocument> {
        Arc::clone(&self.0.lock().expect("settings"))
    }
}

/// A clock of the tester's own: 200 ms a key, so what the engine learns
/// within its time window does not depend on how fast the machine is.
struct TypingClock(AtomicI64);

impl Clock for TypingClock {
    fn now_ms(&self) -> i64 {
        self.0.load(Ordering::Relaxed)
    }
}

pub struct Rig {
    settings: Arc<LiveSettings>,
    clock: Arc<TypingClock>,
    manager: ComposingManager,
    list: CandidateSource,
    surface: SimulatedDocumentSurface,
    /// The words picked so far in the composition in flight.
    nailed: Vec<String>,
    violations: Vec<Violation>,
    /// The pending input before the letter just typed, while nothing else has run.
    before_letter: Option<String>,
    /// `preedit_writes` when a setting last changed.
    preedit_writes_at_setting: Option<u64>,
    pub key_count: u64,
    pub commit_count: u64,
    pub slowest_key: Duration,
}

/// What a key found, before it ran.
struct Before {
    document: String,
    raw_input: String,
    is_composing: bool,
    was_swap_open: bool,
    settings: EngineSettings,
}

impl Rig {
    pub fn new(lects: &BTreeSet<u32>) -> Self {
        sandbox::take_reported_errors();
        sandbox::forget_everything_learned(&lects.iter().copied().collect::<Vec<_>>());
        // Blocks of 10 000 so one rig's session bumps never reach the next.
        static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);
        let generation = NEXT_GENERATION.fetch_add(10_000, Ordering::Relaxed);
        let settings = Arc::new(LiveSettings::default());
        let clock = Arc::new(TypingClock(AtomicI64::new(1_800_000_000_000)));
        let mut manager = ComposingManager::new(
            Arc::clone(&settings) as Arc<dyn SettingsProvider>,
            Box::new(EngineNextWord),
            Box::new(SharedClock(Arc::clone(&clock))),
            generation,
        );
        manager.start_new_session();
        Self {
            settings,
            clock,
            manager,
            list: CandidateSource::default(),
            surface: SimulatedDocumentSurface::default(),
            nailed: Vec::new(),
            violations: Vec::new(),
            before_letter: None,
            preedit_writes_at_setting: None,
            key_count: 0,
            commit_count: 0,
            slowest_key: Duration::ZERO,
        }
    }

    pub fn picture(&self) -> String {
        self.surface.picture()
    }

    /// Runs one action and answers every promise it broke.
    pub fn step(&mut self, action: &Action) -> Vec<Violation> {
        self.clock.0.fetch_add(200, Ordering::Relaxed);
        let started = Instant::now();
        match action {
            Action::Set(setting) => self.change_setting(*setting),
            Action::Click(per_mille) => {
                self.finish_composition();
                self.surface.host_moves_to(*per_mille);
            }
            Action::Refocus => {
                self.finish_composition();
                self.surface.begin_key();
                self.manager.start_new_session();
                self.surface.host_moves_to(1000);
            }
            Action::Symbol(symbol) => self.pick_symbol(*symbol),
            Action::Char(_) | Action::Ctrl(_) | Action::Named(_) => self.press(action),
        }
        self.slowest_key = self.slowest_key.max(started.elapsed());
        self.check_state();
        for error in sandbox::take_reported_errors() {
            self.violate(invariant::ENGINE_ERROR, error);
        }
        std::mem::take(&mut self.violations)
    }

    /// Backspace, pressed often enough, ends any composition.
    pub fn drain(&mut self) -> Vec<Violation> {
        let shown = self.surface.preedit().text.chars().count();
        let enough = 4 * (self.manager.raw_input().chars().count() + shown) + 8;
        let mut violations = Vec::new();
        if self.manager.is_composing() {
            // With the caret at its start there is nothing before it to delete.
            violations.extend(self.step(&Action::Named(Named::End)));
        }
        for _ in 0..enough {
            if !self.manager.is_composing() {
                return violations;
            }
            violations.extend(self.step(&Action::Named(Named::Backspace)));
        }
        if self.manager.is_composing() {
            self.violate(
                invariant::NEVER_ENDS,
                format!(
                    "{enough} backspaces leave {:?}",
                    self.surface.preedit().text
                ),
            );
        }
        violations.append(&mut self.violations);
        violations
    }

    // MARK: - The shell

    fn press(&mut self, action: &Action) {
        self.key_count += 1;
        let key = key_event(action).expect("a key");
        let settings = self.settings.current();
        let bindings = ComposingKeyBindings::from_document(&settings, PLATFORM);
        self.surface.begin_key();
        let before = self.before(&settings);
        let intent = ComposingKeyIntent::intent(
            &key,
            self.manager.is_composing(),
            !self.list.is_empty(),
            &bindings,
            PLATFORM,
        );
        let picked = self.picked_word(&intent);
        let is_handled = self.perform(&intent, &key, &settings);
        if !is_handled {
            self.host_takes(action, &key);
        }
        self.check_writes(&before, picked.is_some());
        self.check_intent(&intent, &before);
        if let Some(word) = picked {
            self.check_pick(word);
        }
        if let (
            ComposingKeyIntent::PassThrough | ComposingKeyIntent::CommitThenInsert(_),
            Some(typed),
        ) = (&intent, document_character(&key))
        {
            let mark = if before.settings.is_full_width_punctuation {
                policies::full_width_mapped(&typed.to_string())
            } else {
                None
            };
            let mark = mark.map_or(typed, |mark| mark.chars().next().expect("a mark"));
            self.check_mark(typed, mark, &before);
        }
        if !self.surface.writes().is_empty() {
            sandbox::settle_learning(settings.effective_lect().code());
        }
    }

    fn perform(
        &mut self,
        intent: &ComposingKeyIntent,
        key: &KeyEventSnapshot,
        settings: &SettingsDocument,
    ) -> bool {
        perform_intent(
            intent,
            key,
            settings,
            &mut self.manager,
            &mut self.list,
            &mut self.surface,
        )
    }

    /// The text field does with a key what a text field does.
    fn host_takes(&mut self, action: &Action, key: &KeyEventSnapshot) {
        match action {
            Action::Named(named) => match named {
                Named::Backspace => self.surface.host_deletes_backward(),
                Named::Enter | Named::ShiftEnter => self.surface.host_types("\n"),
                Named::Tab => self.surface.host_types("\t"),
                Named::Left | Named::AltLeft => self.surface.host_steps(false),
                Named::Right | Named::AltRight => self.surface.host_steps(true),
                Named::Home => self.surface.host_moves_to(0),
                Named::End => self.surface.host_moves_to(1000),
                _ => {}
            },
            _ => {
                if let Some(typed) = document_character(key) {
                    self.surface.host_types(&typed.to_string());
                }
            }
        }
    }

    fn change_setting(&mut self, setting: Setting) {
        self.before_letter = None;
        let refetches = setting.refetches_open_list();
        if refetches.is_none() {
            // The settings window took the focus: the composition ends, and
            // the swap armed in the field left behind is gone with it.
            self.finish_composition();
            self.surface.begin_key();
        }
        self.settings.change(setting);
        self.preedit_writes_at_setting = Some(self.surface.preedit_writes());
        if let (Some(refetches), false) = (refetches, self.list.is_empty()) {
            let settings = self.settings.current();
            represent_list(&settings, &mut self.manager, &mut self.list, refetches);
            self.surface.list_changed(&mut self.list);
        }
    }

    /// The commit a client asks for when it takes the focus away: as typed,
    /// no auto space.
    fn finish_composition(&mut self) {
        self.before_letter = None;
        if self.manager.is_composing() {
            self.manager.commit_composition(&mut self.surface);
            self.list.clear();
            self.surface.list_closed();
        }
    }

    /// The symbol-picker chord — which commits first — then the pick.
    fn pick_symbol(&mut self, symbol: char) {
        let settings = self.settings.current();
        if self.manager.is_composing() {
            self.surface.begin_key();
            let before = self.before(&settings);
            let intent = ComposingKeyIntent::commit_first(
                self.surface.selected_index().is_some(),
                InputMode::Tl,
            );
            self.perform(&intent, &KeyEventSnapshot::default(), &settings);
            self.check_writes(
                &before,
                intent == ComposingKeyIntent::CommitHighlightedCandidate,
            );
        }
        // A pick of part of the input keeps composing: the picker's symbol
        // then ends the rest as typed, as the shell does when it opens.
        self.finish_composition();
        self.surface.begin_key();
        let before = self.before(&settings);
        insert_symbol(
            &symbol.to_string(),
            &settings,
            &mut self.manager,
            &mut self.surface,
        );
        self.check_writes(&before, false);
        self.check_mark(symbol, symbol, &before);
    }

    // MARK: - The promises

    fn violate(&mut self, invariant: &'static str, detail: String) {
        self.violations.push(Violation {
            invariant,
            detail,
            typed: None,
            was_swap_open: false,
            is_full_width: false,
        });
    }

    fn before(&self, settings: &SettingsDocument) -> Before {
        Before {
            document: self.surface.document().to_owned(),
            raw_input: self.manager.raw_input().to_owned(),
            is_composing: self.manager.is_composing(),
            was_swap_open: self.surface.is_swap_open(),
            settings: settings.engine_settings(),
        }
    }

    /// `mark` is what `typed` had to become; the document now ends with it
    /// at the caret, a space of the input method's own aside.
    fn check_mark(&mut self, typed: char, mark: char, before: &Before) {
        let text = self.surface.before_caret().to_owned();
        let (word, has_space_after) = if mark == ' ' {
            (text.as_str(), false)
        } else {
            let trimmed = text.strip_suffix(' ').unwrap_or(&text);
            (trimmed, trimmed.len() < text.len())
        };
        let mut found = Vec::new();
        if let Some(word) = word.strip_suffix(mark) {
            // An auto space the last commit left, or one this key's own did.
            let has_auto_space = before.was_swap_open
                || self
                    .surface
                    .writes()
                    .iter()
                    .any(|write| matches!(write, Write::Commit(text) if !text.is_empty()));
            if has_auto_space
                && word.ends_with(' ')
                && engine::is_attaching_punctuation(&mark.to_string())
            {
                found.push(invariant::SPACE_BEFORE_MARK);
            }
            if has_space_after && !mark.is_ascii() {
                found.push(invariant::SPACE_AFTER_FULL_WIDTH);
            }
        } else if word.ends_with(typed) || (mark == typed && ends_full_width(word, typed)) {
            found.push(invariant::MARK_WIDTH);
        } else {
            found.push(invariant::TEXT_LOST);
        }
        for invariant in found {
            self.violations.push(Violation {
                invariant,
                detail: format!("typed {typed:?}, owed {mark:?}: {:?}", tail(&text)),
                typed: Some(typed),
                was_swap_open: before.was_swap_open,
                is_full_width: before.settings.is_full_width_punctuation,
            });
        }
    }

    fn check_writes(&mut self, before: &Before, is_pick: bool) {
        let writes = self.surface.writes().to_vec();
        // The document as each write found it: the last one's own text off
        // the end says what stood before the auto space.
        if writes.last() == Some(&Write::Insert(" ".to_owned())) {
            let text = self.surface.before_caret();
            if text.ends_with("  ") {
                let detail = format!("{:?}", tail(text));
                self.violate(invariant::DOUBLE_SPACE, detail);
            }
        }
        for write in &writes {
            match write {
                Write::ArmedWithoutSpace => {
                    let detail = format!("{:?}", tail(self.surface.before_caret()));
                    self.violate(invariant::ARM, detail);
                }
                Write::Commit(text) => {
                    self.commit_count += 1;
                    // The composition as typed, with the key's own mark in the same
                    // write, may well end in a bracket the user typed.
                    let is_as_typed = writes.len() == 1 && !is_pick;
                    if before.settings.is_output_both_scripts
                        && !is_as_typed
                        && has_broken_brackets(text)
                    {
                        self.violate(invariant::BRACKETS, format!("committed {text:?}"));
                    }
                }
                Write::Insert(_) | Write::Swap(_) => {}
            }
        }
    }

    fn check_intent(&mut self, intent: &ComposingKeyIntent, before: &Before) {
        use ComposingKeyIntent as Intent;
        let edits_composition = matches!(
            intent,
            Intent::Input(_)
                | Intent::ToneDigit(_)
                | Intent::DeleteBackward
                | Intent::MoveCaret(_)
                | Intent::Navigate(_)
                | Intent::Cancel
        );
        // A hyphen with no word before it is document text by design
        // (`engine/composing/src/transition.rs`, the leading-hyphen `Start`).
        let is_leading_hyphen = !before.is_composing && *intent == Intent::Input("-".to_owned());
        if edits_composition && !is_leading_hyphen && self.surface.document() != before.document {
            let detail = format!(
                "{intent:?}: {:?} became {:?}",
                tail(&before.document),
                tail(self.surface.document())
            );
            self.violate(invariant::DOCUMENT_TOUCHED, detail);
        }
        let ends_composition = matches!(
            intent,
            Intent::Commit
                | Intent::Cancel
                | Intent::CommitThenInsert(_)
                | Intent::CommitThenPassThrough
        );
        if ends_composition && before.is_composing && self.manager.is_composing() {
            let detail = format!("{intent:?} leaves {:?}", self.surface.preedit().text);
            self.violate(invariant::NEVER_ENDS, detail);
        }
        let letter_undone = self.before_letter.take();
        if let (Intent::DeleteBackward, Some(expected)) = (intent, letter_undone) {
            if self.manager.raw_input() != expected {
                let detail = format!(
                    "{:?} became {:?}, not {expected:?}",
                    before.raw_input,
                    self.manager.raw_input()
                );
                self.violate(invariant::UNDO, detail);
            }
        }
        if matches!(intent, Intent::Input(_)) && self.manager.is_composing() {
            self.before_letter = Some(before.raw_input.clone());
        }
        if matches!(intent, Intent::DeleteBackward) {
            // Backspace takes a picked word back.
            self.nailed.clear();
        }
    }

    /// The word the cell this key picks shows, in the script it writes.
    fn picked_word(&self, intent: &ComposingKeyIntent) -> Option<String> {
        let cell = match intent {
            ComposingKeyIntent::SelectCandidateSlot { slot, flip: false } => {
                self.surface.index_for_key_slot(*slot)
            }
            ComposingKeyIntent::CommitHighlightedCandidate => self.surface.selected_index(),
            _ => None,
        }?;
        let (candidate, script) = self.list.resolve(cell, false)?;
        let shows_hanji = self.settings.current().engine_settings().is_hanji_first;
        Some(match candidate.nonempty_hanji() {
            Some(hanji) if shows_hanji && script == CandidateScript::Primary => hanji.to_owned(),
            _ => candidate.roman.clone(),
        })
    }

    fn check_pick(&mut self, word: String) {
        self.nailed.push(word);
        let is_done = !self.manager.is_composing();
        let written = if is_done {
            self.surface
                .writes()
                .iter()
                .find_map(|write| match write {
                    Write::Commit(text) => Some(text.clone()),
                    _ => None,
                })
                .unwrap_or_default()
        } else {
            self.surface.preedit().text.clone()
        };
        let mut rest = letters(&written);
        for word in &self.nailed {
            // In order: each picked word after the one before it. A dual-script
            // commit gathers the Hanji first, so there only presence is owed.
            let word = letters(word);
            match rest.find(&word) {
                Some(_) if written.contains(['[', '(', '{', '<']) => {}
                Some(at) => rest = rest.split_off(at + word.len()),
                None => {
                    let detail = format!("picked {:?}, written {written:?}", self.nailed);
                    self.violate(invariant::PICK, detail);
                    break;
                }
            }
        }
    }

    fn check_state(&mut self) {
        let is_composing = self.manager.is_composing();
        if !is_composing {
            self.nailed.clear();
        }
        let preedit = self.surface.preedit().clone();
        let mut complaints = Vec::new();
        if is_composing && preedit.text != self.manager.display_text() {
            if self.preedit_writes_at_setting == Some(self.surface.preedit_writes()) {
                let detail = format!(
                    "on screen {:?}, in the engine {:?}",
                    preedit.text,
                    self.manager.display_text()
                );
                self.violate(invariant::STALE_PREEDIT, detail);
                return;
            }
            complaints.push(format!(
                "the mirror reads {:?}",
                self.manager.display_text()
            ));
        }
        if is_composing == preedit.text.is_empty() {
            complaints.push(format!("is_composing = {is_composing}"));
        }
        if !is_composing && !(self.manager.raw_input().is_empty() && self.list.is_empty()) {
            complaints.push(format!(
                "idle with raw input {:?} and {} cells",
                self.manager.raw_input(),
                self.list.len()
            ));
        }
        if !is_utf16_boundary(&preedit) {
            complaints.push(format!("the caret is at UTF-16 {}", preedit.caret_utf16));
        }
        if !complaints.is_empty() {
            let detail = format!("preedit {:?}: {}", preedit.text, complaints.join("; "));
            self.violate(invariant::STATE, detail);
        }
    }
}

struct SharedClock(Arc<TypingClock>);

impl Clock for SharedClock {
    fn now_ms(&self) -> i64 {
        self.0.now_ms()
    }
}

/// Whether `word` ends with the full-width form of `typed`, where the half
/// width was owed.
fn ends_full_width(word: &str, typed: char) -> bool {
    policies::full_width_mapped(&typed.to_string()).is_some_and(|full| word.ends_with(&full))
}

fn is_utf16_boundary(preedit: &Preedit) -> bool {
    let caret = preedit.caret_utf16 as usize;
    let mut at = 0;
    caret == 0
        || preedit.text.chars().any(|c| {
            at += c.len_utf16();
            at == caret
        })
}

/// What a word is compared by: how syllables are joined is a setting.
fn letters(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|c| !matches!(c, '-' | ' '))
        .collect()
}

fn has_broken_brackets(text: &str) -> bool {
    [
        ("[", "]"),
        ("(", ")"),
        ("{", "}"),
        ("<ruby>", "</ruby>"),
        ("<rt>", "</rt>"),
    ]
    .iter()
    .any(|(open, close)| {
        text.matches(open).count() != text.matches(close).count()
            || text.contains(&format!("{open}{close}"))
    })
}

/// The last stretch of a document, enough to see what a key did.
fn tail(text: &str) -> &str {
    let from = text.char_indices().rev().nth(39).map_or(0, |(at, _)| at);
    &text[from..]
}
