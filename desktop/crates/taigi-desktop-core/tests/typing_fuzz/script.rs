//! The key script: what the tester types, as values and as the text a
//! failure prints and `KIPAN_FUZZ_REPLAY` takes back. A character stands for
//! its own key (`zu-kian,`); everything else is in angle brackets
//! (`<Enter>`, `<Set:both=on>`). Blanks between tokens mean nothing: the
//! Space key is `<Space>`.

use std::fmt;

use taigi_desktop_core::keys::{
    ChordField, ComposingAction, ComposingKeyIntent, KeyEventSnapshot, KeyModifiers, LineEdgeKey,
    NavigationKey, ToneInputScheme,
};
use taigi_desktop_core::settings::{
    keys, BracketTemplate, CandidateDisplayMode, InputMode, Lect, SettingChoice, SettingsDocument,
    SyllableSeparator,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// A key that types a character, slot digits and Space included.
    Char(char),
    /// Ctrl + a digit (a tone) or `'` `=` `+` (syllable marks).
    Ctrl(char),
    Named(Named),
    /// A setting changed from the menu or a shortcut, mid-word or not.
    Set(Setting),
    /// A click in the document, at this per mille of its length.
    Click(u16),
    /// The user went to another field and came back to the end of this one.
    Refocus,
    /// A symbol taken from the symbol picker.
    Symbol(char),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named {
    Backspace,
    Enter,
    ShiftEnter,
    Escape,
    Tab,
    ShiftTab,
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    /// The caret chord of the Mac (⌥←, ⌥→).
    AltLeft,
    AltRight,
    Home,
    End,
}

pub const NAMED: [(Named, &str); 16] = [
    (Named::Backspace, "BS"),
    (Named::Enter, "Enter"),
    (Named::ShiftEnter, "S-Enter"),
    (Named::Escape, "Esc"),
    (Named::Tab, "Tab"),
    (Named::ShiftTab, "S-Tab"),
    (Named::Left, "Left"),
    (Named::Right, "Right"),
    (Named::Up, "Up"),
    (Named::Down, "Down"),
    (Named::PageUp, "PgUp"),
    (Named::PageDown, "PgDn"),
    (Named::AltLeft, "A-Left"),
    (Named::AltRight, "A-Right"),
    (Named::Home, "Home"),
    (Named::End, "End"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    HanjiFirst(bool),
    BothScripts(bool),
    AutoSpace(bool),
    LiteralFirst(bool),
    Window(bool),
    Display(CandidateDisplayMode),
    TemplateHanjiFirst(BracketTemplate),
    TemplateRomanFirst(BracketTemplate),
    Separator(SyllableSeparator),
    Lect(Lect),
    Tones(ToneInputScheme),
    Mode(InputMode),
    Keys(KeyPreset),
    /// A word added to the custom dictionary: an index into [`CUSTOM_WORDS`].
    CustomWord(usize),
}

/// Rebound composing shortcuts, as a user could record them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyPreset {
    Shipped,
    /// Enter commits as typed, Shift+Enter confirms.
    EnterSwapped,
    /// Space writes the other script.
    SpaceOtherScript,
    /// `,` and `.` turn pages.
    MarksPage,
    /// Ctrl+digits (which type tones) and Ctrl+N / Ctrl+M drive the list.
    Control,
    /// Every row emptied; the two that commit take their defaults back.
    Cleared,
}

impl KeyPreset {
    pub const ALL: [(Self, &'static str); 6] = [
        (Self::Shipped, "shipped"),
        (Self::EnterSwapped, "enter-swapped"),
        (Self::SpaceOtherScript, "space-other"),
        (Self::MarksPage, "marks-page"),
        (Self::Control, "control"),
        (Self::Cleared, "cleared"),
    ];

    /// The stored values, in the Mac's chord grammar (`ComposingKeyChord::raw_value`).
    fn rows(self) -> Vec<(ComposingAction, ChordField, &'static str)> {
        use ChordField::{First, Second};
        use ComposingAction as Do;
        match self {
            Self::Shipped => vec![],
            Self::EnterSwapped => vec![
                (Do::ConfirmHighlighted, First, "s|000D"),
                (Do::CommitLiteral, First, "|000D"),
            ],
            Self::SpaceOtherScript => vec![
                (Do::ConfirmHighlighted, Second, ""),
                (Do::CommitAlternateScript, First, "|0020"),
            ],
            Self::MarksPage => vec![
                (Do::PageBackward, First, "|002C"),
                (Do::PageForward, First, "|002E"),
            ],
            Self::Control => vec![
                (Do::NextCandidate, First, "c|006E"),
                (Do::PageForward, First, "c|0032"),
                (Do::ConfirmHighlighted, Second, "c|006D"),
            ],
            Self::Cleared => ComposingAction::all_fields()
                .map(|(action, field)| (action, field, ""))
                .collect(),
        }
    }

    fn write(self, document: &mut SettingsDocument) {
        for (action, field) in ComposingAction::all_fields() {
            document.remove(&action.settings_key_name(field));
        }
        for (action, field, raw) in self.rows() {
            document.set_raw_string(&action.settings_key_name(field), raw);
        }
    }
}

/// (romanization, Hanji) rows a user might add: written with and without
/// separators and tones, outside the BMP, holding marks, brackets, a space.
pub const CUSTOM_WORDS: [(&str, &str); 8] = [
    ("zukian", "客源翠"),
    ("zu-kian", "試打"),
    ("ngai2", "𠊎"),
    ("ho", "好，好"),
    ("Gong gong", "講[講]"),
    ("hag-ngin", "👩\u{200D}👩\u{200D}👧"),
    ("toi", "abc"),
    ("van", ""),
];

/// What the shell does with an open list and the composition after a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reaction {
    /// `TaigiInputController.representCandidates(refetch:)`.
    Redraw,
    Refetch,
    /// The list goes, the composition stays (`switchInputMode`).
    CloseList,
    /// Set in the settings window, which takes the focus and so ends the
    /// composition first.
    EndComposition,
}

impl Setting {
    /// Every value the tester can switch to.
    pub fn all() -> Vec<Self> {
        let mut all = Self::usual();
        all.extend(ToneInputScheme::ALL.iter().map(|v| Self::Tones(*v)));
        all.extend([Self::Mode(InputMode::Tl), Self::Mode(InputMode::Poj)]);
        all.extend(KeyPreset::ALL.map(|(preset, _)| Self::Keys(preset)));
        all.extend((0..CUSTOM_WORDS.len()).map(Self::CustomWord));
        all
    }

    /// The ones drawn in every sequence; the rest belong to an `Area`.
    pub fn usual() -> Vec<Self> {
        let mut all = Vec::new();
        for on in [true, false] {
            all.extend([
                Self::HanjiFirst(on),
                Self::BothScripts(on),
                Self::AutoSpace(on),
                Self::LiteralFirst(on),
                Self::Window(on),
            ]);
        }
        all.extend(CandidateDisplayMode::ALL.iter().map(|v| Self::Display(*v)));
        for template in BracketTemplate::ALL {
            all.push(Self::TemplateHanjiFirst(*template));
            all.push(Self::TemplateRomanFirst(*template));
        }
        all.extend(SyllableSeparator::ALL.iter().map(|v| Self::Separator(*v)));
        all.extend(Lect::ALL.iter().map(|v| Self::Lect(*v)));
        all
    }

    pub fn write(self, document: &mut SettingsDocument) {
        match self {
            Self::HanjiFirst(on) => document.set_bool(&keys::IS_HANJI_FIRST, on),
            Self::BothScripts(on) => document.set_bool(&keys::IS_OUTPUT_BOTH_SCRIPTS, on),
            Self::AutoSpace(on) => document.set_bool(&keys::IS_AUTO_SPACE_ENABLED, on),
            Self::LiteralFirst(on) => {
                document.set_bool(&keys::IS_LITERAL_ROMAN_CANDIDATE_ENABLED, on);
            }
            Self::Window(on) => document.set_bool(&keys::IS_CANDIDATE_WINDOW_ENABLED, on),
            Self::Display(mode) => document.set_choice(&keys::CANDIDATE_DISPLAY_MODE, mode),
            Self::TemplateHanjiFirst(template) => {
                document.set_choice(&keys::ANNOTATION_TEMPLATE_HANJI_FIRST, template);
            }
            Self::TemplateRomanFirst(template) => {
                document.set_choice(&keys::ANNOTATION_TEMPLATE_ROMAN_FIRST, template);
            }
            Self::Separator(separator) => {
                document.set_choice(&keys::SYLLABLE_SEPARATOR, separator);
            }
            Self::Lect(lect) => document.set_choice(&keys::LECT, lect),
            Self::Tones(scheme) => document.set_choice(&keys::TONE_INPUT_SCHEME, scheme),
            Self::Mode(mode) => document.set_choice(&keys::INPUT_MODE, mode),
            Self::Keys(preset) => preset.write(document),
            // A row of the engine's store, not of `settings.json` (`Rig::change_setting`).
            Self::CustomWord(_) => {}
        }
    }

    pub fn reaction(self) -> Reaction {
        match self {
            Self::HanjiFirst(_)
            | Self::BothScripts(_)
            | Self::TemplateHanjiFirst(_)
            | Self::TemplateRomanFirst(_) => Reaction::Redraw,
            Self::Display(_) | Self::Lect(_) => Reaction::Refetch,
            Self::Mode(_) => Reaction::CloseList,
            Self::AutoSpace(_)
            | Self::LiteralFirst(_)
            | Self::Window(_)
            | Self::Separator(_)
            | Self::Tones(_)
            | Self::Keys(_)
            | Self::CustomWord(_) => Reaction::EndComposition,
        }
    }

    fn name_and_value(self) -> (&'static str, String) {
        let switch = |on: bool| if on { "on" } else { "off" }.to_owned();
        match self {
            Self::HanjiFirst(on) => ("hanji", switch(on)),
            Self::BothScripts(on) => ("both", switch(on)),
            Self::AutoSpace(on) => ("autospace", switch(on)),
            Self::LiteralFirst(on) => ("literal", switch(on)),
            Self::Window(on) => ("window", switch(on)),
            Self::Display(mode) => ("display", mode.raw().to_owned()),
            Self::TemplateHanjiFirst(template) => ("template-hanji", template.raw().to_owned()),
            Self::TemplateRomanFirst(template) => ("template-roman", template.raw().to_owned()),
            Self::Separator(separator) => ("separator", separator.raw().to_owned()),
            Self::Lect(lect) => ("lect", lect.code().to_string()),
            Self::Tones(scheme) => ("tones", scheme.raw().to_owned()),
            Self::Mode(mode) => ("mode", mode.raw().to_owned()),
            Self::Keys(preset) => {
                let (_, name) = KeyPreset::ALL
                    .iter()
                    .find(|(known, _)| *known == preset)
                    .expect("named");
                ("keys", (*name).to_owned())
            }
            Self::CustomWord(index) => ("custom", index.to_string()),
        }
    }
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Char(' ') => f.write_str("<Space>"),
            Self::Char('<') => f.write_str("<LT>"),
            Self::Char(c) => write!(f, "{c}"),
            Self::Ctrl(c) => write!(f, "<C-{c}>"),
            Self::Named(named) => {
                let (_, name) = NAMED.iter().find(|(key, _)| key == named).expect("named");
                write!(f, "<{name}>")
            }
            Self::Set(setting) => {
                let (name, value) = setting.name_and_value();
                write!(f, "<Set:{name}={value}>")
            }
            Self::Click(per_mille) => write!(f, "<Click:{per_mille}>"),
            Self::Refocus => f.write_str("<Refocus>"),
            Self::Symbol(symbol) => write!(f, "<Sym:{symbol}>"),
        }
    }
}

/// The script as one line, bracketed tokens set off by blanks.
pub fn render(actions: &[Action]) -> String {
    let mut line = String::new();
    for action in actions {
        let token = action.to_string();
        let is_bracketed = token.chars().count() > 1;
        if is_bracketed && !line.is_empty() && !line.ends_with(' ') {
            line.push(' ');
        }
        line.push_str(&token);
        if is_bracketed {
            line.push(' ');
        }
    }
    line.trim_end().to_owned()
}

/// Reads `render`'s line back.
pub fn parse(script: &str) -> Result<Vec<Action>, String> {
    let mut actions = Vec::new();
    let mut rest = script;
    while let Some(first) = rest.chars().next() {
        if first == '<' {
            // From the second character on: `<Sym:>>` closes on its last `>`.
            let body_start = if rest.starts_with("<Sym:") { 6 } else { 1 };
            let end = rest
                .char_indices()
                .find(|(at, c)| *at >= body_start && *c == '>')
                .map(|(at, _)| at)
                .ok_or_else(|| format!("no closing `>` in {rest:?}"))?;
            actions.push(parse_token(&rest[1..end])?);
            rest = &rest[end + 1..];
        } else {
            if !first.is_whitespace() {
                actions.push(Action::Char(first));
            }
            rest = &rest[first.len_utf8()..];
        }
    }
    Ok(actions)
}

fn parse_token(token: &str) -> Result<Action, String> {
    let unknown = || format!("unknown token <{token}>");
    let only_char = |text: &str| {
        let mut chars = text.chars();
        chars.next().filter(|_| chars.next().is_none())
    };
    if let Some((named, _)) = NAMED.iter().find(|(_, name)| *name == token) {
        return Ok(Action::Named(*named));
    }
    match token {
        "Space" => return Ok(Action::Char(' ')),
        "LT" => return Ok(Action::Char('<')),
        "Refocus" => return Ok(Action::Refocus),
        _ => {}
    }
    if let Some(key) = token.strip_prefix("C-") {
        return only_char(key).map(Action::Ctrl).ok_or_else(unknown);
    }
    if let Some(symbol) = token.strip_prefix("Sym:") {
        return only_char(symbol).map(Action::Symbol).ok_or_else(unknown);
    }
    if let Some(at) = token.strip_prefix("Click:") {
        return at.parse().map(Action::Click).map_err(|_| unknown());
    }
    let wanted = token.strip_prefix("Set:").ok_or_else(unknown)?;
    Setting::all()
        .into_iter()
        .find(|setting| {
            let (name, value) = setting.name_and_value();
            format!("{name}={value}") == wanted
        })
        .map(Action::Set)
        .ok_or_else(unknown)
}

/// The key event the shell would build for a key action (the Mac's
/// `key_translation.rs`); `None` for an action that is no key.
pub fn key_event(action: &Action) -> Option<KeyEventSnapshot> {
    let text = |characters: &str, modifiers| KeyEventSnapshot::text(characters, modifiers);
    let arrow = |key, modifiers| KeyEventSnapshot::navigation(key, modifiers);
    let (none, shift, alt) = (KeyModifiers::NONE, KeyModifiers::SHIFT, KeyModifiers::ALT);
    Some(match action {
        Action::Char(c) => {
            let shifted = c.is_ascii_uppercase() || "~!@#$%^&*()_+{}|:\"<>?".contains(*c);
            text(&c.to_string(), if shifted { shift } else { none })
        }
        Action::Ctrl(c) => KeyEventSnapshot::chord(None, &c.to_string(), KeyModifiers::CONTROL),
        Action::Named(named) => match named {
            Named::Backspace => text("\u{7F}", none),
            Named::Enter => text("\r", none),
            Named::ShiftEnter => text("\r", shift),
            Named::Escape => text("\u{1B}", none),
            Named::Tab => text("\t", none),
            Named::ShiftTab => text("\t", shift),
            Named::Left => arrow(NavigationKey::LeftArrow, none),
            Named::Right => arrow(NavigationKey::RightArrow, none),
            Named::Up => arrow(NavigationKey::UpArrow, none),
            Named::Down => arrow(NavigationKey::DownArrow, none),
            Named::PageUp => arrow(NavigationKey::PageUp, none),
            Named::PageDown => arrow(NavigationKey::PageDown, none),
            Named::AltLeft => arrow(NavigationKey::LeftArrow, alt),
            Named::AltRight => arrow(NavigationKey::RightArrow, alt),
            Named::Home | Named::End => KeyEventSnapshot {
                is_named_special_key: true,
                line_edge_key: Some(if *named == Named::Home {
                    LineEdgeKey::Home
                } else {
                    LineEdgeKey::End
                }),
                ..KeyEventSnapshot::default()
            },
        },
        Action::Set(_) | Action::Click(_) | Action::Refocus | Action::Symbol(_) => return None,
    })
}

/// What an idle or committed key puts into the document as itself.
pub fn document_character(key: &KeyEventSnapshot) -> Option<char> {
    ComposingKeyIntent::document_text(key, InputMode::Tl)?
        .chars()
        .next()
}
