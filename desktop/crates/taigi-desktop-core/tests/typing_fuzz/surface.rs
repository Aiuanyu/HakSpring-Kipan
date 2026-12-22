//! `SimulatedDocumentSurface`: a text field with a caret, a preedit and a
//! candidate window, held to the rules of the Mac's shell
//! (`TaigiInputController`): the auto-space arm remembers a caret, every key
//! gets one chance at it, and the swap happens only when the caret has not
//! moved and the character before it is still a space.

use taigi_desktop_core::composing::{CandidateSource, ComposingEffectExecutor, IntentSurface};
use taigi_desktop_core::engine::Effect;
use taigi_desktop_core::keys::{CandidateNavigation, TpsKeyCapIndex};

/// Cells on one page of the window; what the digit keys address.
const PAGE: usize = 9;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Preedit {
    pub text: String,
    pub caret_utf16: u32,
}

#[derive(Debug, Default)]
pub struct SimulatedDocumentSurface {
    document: String,
    /// Byte offset of the caret in `document`; a composition draws there.
    caret: usize,
    preedit: Preedit,
    preedit_writes: u64,
    /// The caret right after the auto space, set by `arm_swap`.
    armed_caret: Option<usize>,
    /// The arm the key in hand took over.
    arm_of_this_key: Option<usize>,
    /// What this key wrote, in order.
    writes: Vec<Write>,
    cell_count: usize,
    first_keyed_cell: usize,
    selected: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    /// The engine ended the composition with this text.
    Commit(String),
    /// Text outside a composition; the auto space is one of these.
    Insert(String),
    /// The armed space replaced by this.
    Swap(String),
    /// The swap was armed where no space precedes the caret.
    ArmedWithoutSpace,
}

impl SimulatedDocumentSurface {
    /// Every key consumes the arm before anything else (invariants §23).
    pub fn begin_key(&mut self) {
        self.arm_of_this_key = self.armed_caret.take();
        self.writes.clear();
    }

    pub fn document(&self) -> &str {
        &self.document
    }

    pub fn before_caret(&self) -> &str {
        &self.document[..self.caret]
    }

    pub fn preedit(&self) -> &Preedit {
        &self.preedit
    }

    /// How often the engine has drawn the preedit.
    pub fn preedit_writes(&self) -> u64 {
        self.preedit_writes
    }

    pub fn writes(&self) -> &[Write] {
        &self.writes
    }

    /// Whether this key found an auto space it may swap with.
    pub fn is_swap_open(&self) -> bool {
        self.arm_of_this_key == Some(self.caret) && self.before_caret().ends_with(' ')
    }

    /// The field as the user sees it: `|` the caret, `«…»` the composition.
    pub fn picture(&self) -> String {
        let after = &self.document[self.caret..];
        let preedit = match self.preedit.text.as_str() {
            "" => String::new(),
            text => format!("«{text}»"),
        };
        format!("{}{preedit}|{after}", self.before_caret()).replace('\n', "⏎")
    }

    // What the host does with a key the input method did not take.

    pub fn host_types(&mut self, text: &str) {
        self.document.insert_str(self.caret, text);
        self.caret += text.len();
    }

    pub fn host_deletes_backward(&mut self) {
        if let Some(last) = self.before_caret().chars().next_back() {
            self.caret -= last.len_utf8();
            self.document.remove(self.caret);
        }
    }

    pub fn host_steps(&mut self, is_forward: bool) {
        if is_forward {
            if let Some(next) = self.document[self.caret..].chars().next() {
                self.caret += next.len_utf8();
            }
        } else if let Some(last) = self.before_caret().chars().next_back() {
            self.caret -= last.len_utf8();
        }
    }

    pub fn host_moves_to(&mut self, per_mille: u16) {
        let characters = self.document.chars().count();
        let target = characters * usize::from(per_mille.min(1000)) / 1000;
        self.caret = self
            .document
            .char_indices()
            .nth(target)
            .map_or(self.document.len(), |(at, _)| at);
    }
}

impl ComposingEffectExecutor for SimulatedDocumentSurface {
    fn execute(&mut self, effect: &Effect) {
        match effect {
            Effect::UpdatePreedit { text, caret_utf16 } => {
                self.preedit_writes += 1;
                self.preedit = Preedit {
                    text: text.clone(),
                    caret_utf16: *caret_utf16,
                };
            }
            Effect::ClearPreeditWithoutCommit => self.preedit = Preedit::default(),
            Effect::CommitTextReplacingPreedit(text) => {
                self.preedit = Preedit::default();
                self.host_types(text);
                self.writes.push(Write::Commit(text.clone()));
            }
            // No client sees the rest.
            _ => {}
        }
    }
}

impl IntentSurface for SimulatedDocumentSurface {
    fn insert_external(&mut self, text: &str) {
        self.host_types(text);
        self.writes.push(Write::Insert(text.to_owned()));
    }

    fn swap_preceding_space(&mut self, replacement: &str) -> bool {
        if !self.is_swap_open() {
            return false;
        }
        self.caret -= 1;
        self.document.remove(self.caret);
        self.host_types(replacement);
        self.writes.push(Write::Swap(replacement.to_owned()));
        true
    }

    fn arm_swap(&mut self) {
        if !self.before_caret().ends_with(' ') {
            self.writes.push(Write::ArmedWithoutSpace);
        }
        self.armed_caret = Some(self.caret);
    }

    fn has_write_failed(&self) -> bool {
        false
    }

    fn list_changed(&mut self, list: &mut CandidateSource) {
        self.cell_count = list.len();
        self.first_keyed_cell = usize::from(list.leads_with_literal_roman());
        self.selected = 0;
    }

    fn list_closed(&mut self) {
        self.cell_count = 0;
    }

    fn selected_index(&self) -> Option<usize> {
        (self.selected < self.cell_count).then_some(self.selected)
    }

    fn index_for_key_slot(&self, slot: usize) -> Option<usize> {
        let page = self.selected / PAGE * PAGE;
        let first = if page == 0 {
            self.first_keyed_cell
        } else {
            page
        };
        (first + slot < self.cell_count).then_some(first + slot)
    }

    fn navigate(&mut self, direction: CandidateNavigation) {
        use CandidateNavigation as Go;
        let step = match direction {
            Go::Left | Go::Up | Go::PreviousCandidate => -1,
            Go::Right | Go::Down | Go::NextCandidate => 1,
            Go::PageUp => -(PAGE as isize),
            Go::PageDown => PAGE as isize,
        };
        self.selected = self
            .selected
            .saturating_add_signed(step)
            .min(self.cell_count.saturating_sub(1));
    }

    fn tps_keyboard_cap_typed(&mut self, _: TpsKeyCapIndex) {}
}
