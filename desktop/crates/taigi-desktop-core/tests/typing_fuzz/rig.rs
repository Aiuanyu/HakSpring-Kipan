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
use taigi_desktop_core::engine::{self, user_data};
use taigi_desktop_core::keys::{
    CaretDirection, ComposingKeyBindings, ComposingKeyIntent, KeyEventSnapshot, ToneInputScheme,
};
use taigi_desktop_core::platform::DesktopPlatform;
use taigi_desktop_core::policies;
use taigi_desktop_core::settings::{
    keys, CandidateDisplayMode, EngineSettings, InputMode, Lect, SettingsDocument, SettingsProvider,
};

use crate::sandbox;
use crate::script::{
    document_character, key_event, Action, Named, Reaction, Setting, CUSTOM_WORDS,
};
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
    /// A tone key marks the syllable: it adds, drops or changes no letter.
    pub const TONE_LETTERS: &str = "tone-key-edits-letters";
    /// The same for Ctrl+digit with the caret stepped back into the word.
    pub const TONE_AT_CARET: &str = "tone-key-at-the-caret-edits-letters";
    /// The keys `docs/hakfa/tone-input.md` names for a tone type that tone.
    pub const TONE_KEYS: &str = "tone-keys-type-another-tone";
    /// A custom word is offered when its romanization is typed in full.
    pub const CUSTOM_WORD: &str = "custom-word-missing";
    /// No panic, no failed round trip.
    pub const ENGINE_ERROR: &str = "engine-error";
}

#[derive(Clone, Debug)]
pub struct Violation {
    pub invariant: &'static str,
    pub detail: String,
}

/// A cell of the candidate list a digit can pick.
pub struct Offer {
    /// Its place in the list, the literal romanization included.
    pub cell: usize,
    pub hanji: Option<String>,
    /// How many of the pending letters it stands for.
    pub span_end: usize,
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
    /// The syllable the caret stood after and the Ctrl digits typed on it since.
    tone_keys: Option<(String, String)>,
    /// A key moved the caret inside the word, and none put it back at the end.
    has_moved_caret: bool,
    /// The custom words saved, with the lect each was saved under.
    custom_words: Vec<(usize, u32)>,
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
            tone_keys: None,
            has_moved_caret: false,
            custom_words: Vec::new(),
            preedit_writes_at_setting: None,
            key_count: 0,
            commit_count: 0,
            slowest_key: Duration::ZERO,
        }
    }

    pub fn picture(&self) -> String {
        self.surface.picture()
    }

    pub fn document(&self) -> &str {
        self.surface.document()
    }

    pub fn is_composing(&self) -> bool {
        self.manager.is_composing()
    }

    /// The list on screen, the typed romanization that leads it aside.
    pub fn offers(&self) -> Vec<Offer> {
        (usize::from(self.list.leads_with_literal_roman())..self.list.len())
            .filter_map(|cell| {
                let (candidate, _) = self.list.resolve(cell, false)?;
                Some(Offer {
                    cell,
                    hanji: candidate.nonempty_hanji().map(str::to_owned),
                    span_end: candidate.consumed_span_end as usize,
                })
            })
            .collect()
    }

    /// The digit that picks `cell` on the page in view.
    pub fn digit_of(&self, cell: usize) -> Option<char> {
        ('1'..='9')
            .zip(0..)
            .find(|(_, slot)| self.surface.index_for_key_slot(*slot) == Some(cell))
            .map(|(digit, _)| digit)
    }

    /// Text that reaches the field past the input method.
    pub fn host_writes(&mut self, text: &str) {
        self.surface.host_types(text);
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
        self.check_custom_words();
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
        let is_caret_at_end = self.is_caret_at_end();
        let is_handled = self.perform(&intent, &key, &settings);
        if !is_handled {
            self.host_takes(action, &key);
        }
        self.check_writes(&before, picked.is_some());
        self.check_intent(&intent, &before);
        self.check_tone(&intent, &before, is_caret_at_end, &settings);
        match intent {
            ComposingKeyIntent::MoveCaret(CaretDirection::End) => self.has_moved_caret = false,
            ComposingKeyIntent::MoveCaret(_) => self.has_moved_caret = true,
            _ => {}
        }
        self.has_moved_caret &= self.manager.is_composing();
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
        self.tone_keys = None;
        let reaction = setting.reaction();
        if reaction == Reaction::EndComposition {
            // The settings window took the focus: the composition ends, and
            // the swap armed in the field left behind is gone with it.
            self.finish_composition();
            self.surface.begin_key();
        }
        self.settings.change(setting);
        self.preedit_writes_at_setting = Some(self.surface.preedit_writes());
        if let Setting::CustomWord(index) = setting {
            let (roman, hanji) = CUSTOM_WORDS[index];
            let lect = self.settings.current().effective_lect().code();
            match user_data::save_custom_entry_with_lect("", roman, hanji, lect) {
                Ok(_) => self.custom_words.push((index, lect)),
                Err(refusal) => self.violate(invariant::CUSTOM_WORD, format!("{refusal:?}")),
            }
        }
        if self.list.is_empty() {
            return;
        }
        match reaction {
            Reaction::Redraw | Reaction::Refetch => {
                let settings = self.settings.current();
                let refetch = reaction == Reaction::Refetch;
                represent_list(&settings, &mut self.manager, &mut self.list, refetch);
                self.surface.list_changed(&mut self.list);
            }
            Reaction::CloseList => {
                self.list.clear();
                self.surface.list_closed();
            }
            Reaction::EndComposition => {}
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
        self.violations.push(Violation { invariant, detail });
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
            let detail = format!("typed {typed:?}, owed {mark:?}: {:?}", tail(&text));
            self.violate(invariant, detail);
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
                | Intent::TelexKey(_)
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

    fn is_caret_at_end(&self) -> bool {
        let preedit = self.surface.preedit();
        preedit.caret_utf16 as usize == preedit.text.encode_utf16().count()
    }

    fn check_tone(
        &mut self,
        intent: &ComposingKeyIntent,
        before: &Before,
        was_caret_at_end: bool,
        settings: &SettingsDocument,
    ) {
        let marks_a_tone = match intent {
            ComposingKeyIntent::ToneDigit(_) => true,
            // Not `z` (an initial) nor `f` (the hyphen).
            ComposingKeyIntent::TelexKey(key) => !matches!(key.as_str(), "z" | "Z" | "f" | "F"),
            _ => false,
        };
        let raw = self.manager.raw_input().to_owned();
        if marks_a_tone && without_tones(&raw) != without_tones(&before.raw_input) {
            let detail = format!("{:?} became {raw:?}", before.raw_input);
            let is_at_caret =
                self.has_moved_caret && matches!(intent, ComposingKeyIntent::ToneDigit(_));
            self.violate(
                if is_at_caret {
                    invariant::TONE_AT_CARET
                } else {
                    invariant::TONE_LETTERS
                },
                detail,
            );
        }
        let ComposingKeyIntent::ToneDigit(digit) = intent else {
            self.tone_keys = None;
            return;
        };
        let (syllable, mut digits) = self.tone_keys.take().unwrap_or_else(|| {
            let letters = before
                .raw_input
                .rfind(|c: char| !c.is_ascii_alphabetic())
                .map_or(before.raw_input.as_str(), |at| &before.raw_input[at + 1..]);
            // `zukian|2` shows the caret at the end as well.
            let marked = if was_caret_at_end && !self.has_moved_caret {
                letters
            } else {
                ""
            };
            (marked.to_owned(), String::new())
        });
        digits.push(*digit);
        let owed = if syllable.is_empty() {
            None
        } else if settings.choice(&keys::TONE_INPUT_SCHEME) == ToneInputScheme::Scale {
            owed_scale_tone(settings.choice(&keys::LECT), &syllable, &digits)
        } else {
            owed_symbol_tone(&syllable, *digit)
        };
        if let Some(owed) = owed.filter(|owed| !raw.ends_with(*owed)) {
            let detail = format!("{syllable:?} and Ctrl {digits}: owed tone {owed}, got {raw:?}");
            self.violate(invariant::TONE_KEYS, detail);
        }
        self.tone_keys = Some((syllable, digits));
    }

    /// Asked where the answer is plain: one untoned reading, typed to its
    /// end, nothing picked yet, a list that shows Hanji.
    fn check_custom_words(&mut self) {
        let settings = self.settings.current();
        let raw = self.manager.raw_input();
        let is_plain = self.manager.is_composing()
            && self.nailed.is_empty()
            && !self.list.is_empty()
            && self.is_caret_at_end()
            && raw.chars().all(|c| c.is_ascii_alphabetic())
            && settings.choice(&keys::CANDIDATE_DISPLAY_MODE) != CandidateDisplayMode::RomanOnly;
        if !is_plain {
            return;
        }
        let lect = settings.effective_lect().code();
        let missing: Vec<String> = self
            .custom_words
            .iter()
            .filter(|(_, saved_under)| *saved_under == lect)
            .map(|(index, _)| CUSTOM_WORDS[*index])
            .filter(|(roman, hanji)| {
                !hanji.is_empty() && letters(&without_tones(roman)) == raw.to_lowercase()
            })
            .filter(|(_, hanji)| {
                !(0..self.list.len()).any(|cell| {
                    self.list
                        .resolve(cell, false)
                        .is_some_and(|(candidate, _)| candidate.nonempty_hanji() == Some(hanji))
                })
            })
            .map(|(roman, hanji)| format!("{raw:?} does not offer {hanji:?} ({roman})"))
            .collect();
        for detail in missing {
            self.violate(invariant::CUSTOM_WORD, detail);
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

fn without_tones(raw: &str) -> String {
    raw.chars().filter(|c| !c.is_ascii_digit()).collect()
}

fn is_checked(syllable: &str) -> bool {
    let syllable = syllable.to_ascii_lowercase();
    syllable.ends_with(['b', 'd', 'g', 'p', 't', 'k']) && !syllable.ends_with("ng")
}

/// `docs/hakfa/tone-input.md` § 1.
fn owed_symbol_tone(syllable: &str, digit: char) -> Option<char> {
    match digit {
        '2' | '3' | '5' | '6' | '7' => Some(digit),
        '1' | '4' => Some(if is_checked(syllable) { '4' } else { '1' }),
        _ => None,
    }
}

/// `docs/hakfa/tone-input.md` § 2, for one tone typed on an unmarked
/// syllable. Written out from the page, not asked of `resolve_scale_tone`.
fn owed_scale_tone(lect: Lect, syllable: &str, digits: &str) -> Option<char> {
    let mut found = None;
    if is_checked(syllable) {
        found = match (lect, digits) {
            (Lect::Xiien | Lect::Namxiian | Lect::Ngiaupin | Lect::Hoiliug, "2") => Some('3'),
            (Lect::Xiien | Lect::Namxiian | Lect::Ngiaupin | Lect::Hoiliug, "5") => Some('4'),
            (Lect::Taibu, "21") => Some('5'),
            (Lect::Taibu, "54") => Some('3'),
            _ => None,
        };
    } else {
        for (lects, pair, tone) in [
            (&[Lect::Xiien, Lect::Namxiian][..], "24", '2'),
            (&[Lect::Xiien, Lect::Namxiian], "31", '3'),
            (&[Lect::Xiien, Lect::Namxiian], "11", '6'),
            (&[Lect::Xiien, Lect::Namxiian], "55", '1'),
            (&[Lect::Hoiliug], "53", '3'),
            (&[Lect::Hoiliug], "24", '2'),
            (&[Lect::Hoiliug], "11", '6'),
            (&[Lect::Hoiliug], "55", '1'),
            (&[Lect::Hoiliug], "33", '7'),
            (&[Lect::Taibu], "33", '7'),
            (&[Lect::Taibu], "13", '6'),
            (&[Lect::Taibu], "11", '6'),
            (&[Lect::Taibu], "31", '5'),
            (&[Lect::Taibu], "53", '3'),
            (&[Lect::Taibu], "35", '2'),
            (&[Lect::Ngiaupin], "11", '6'),
            (&[Lect::Ngiaupin], "53", '3'),
            (&[Lect::Ngiaupin], "24", '2'),
            (&[Lect::Ngiaupin], "55", '1'),
            (&[Lect::Ngiaupin], "31", '5'),
            (&[Lect::Zhioon], "11", '6'),
            (&[Lect::Zhioon], "31", '5'),
            (&[Lect::Zhioon], "53", '3'),
            (&[Lect::Zhioon], "55", '1'),
        ] {
            if lects.contains(&lect) && pair == digits {
                found = Some(tone);
            }
        }
    }
    // Its checked syllables may end in a vowel (`bbú`).
    if lect == Lect::Zhioon {
        found = match digits {
            "24" => Some('2'),
            "43" => Some('3'),
            _ => found,
        };
    }
    found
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
