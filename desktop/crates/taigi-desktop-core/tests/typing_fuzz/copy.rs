//! Copy typing: types a real text from its own romanization and says how far
//! the candidate list got. A measurement, not a gate: it runs only when
//! `KIPAN_COPY_PLAN` names a plan `tools/hakfa/copy-typing/plan.py` wrote, and
//! what it finds goes to `KIPAN_COPY_OUT` for `report.py`. `KIPAN_COPY_WAY`
//! keeps to one way of typing, `KIPAN_COPY_LEARN=1` keeps what is learned.
//!
//! A plan is a text file of tab-separated lines:
//!
//! ```text
//! L  <lect code>
//! W  <Hanji>  <syllables, toneless, blank between>
//! T  <text between words: marks, digits, Latin>
//! ```

use std::collections::BTreeSet;
use std::fmt::Write as _;

use taigi_desktop_core::policies;
use taigi_desktop_core::settings::{Lect, SettingChoice};

use crate::rig::{Offer, Rig};
use crate::sandbox;
use crate::script::{Action, Named, Setting};

/// Cells one page of the window shows, all with a digit.
const PAGE: usize = 9;

/// One Hanji and the letters typed for it.
#[derive(Clone, Debug)]
struct Glyph {
    hanji: char,
    letters: String,
}

enum Token {
    Word(Vec<Glyph>),
    Text(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    /// A word at a time, the word picked wherever the list has it.
    Word,
    /// To the next mark in one go, then whatever leads the list.
    Leader,
    /// To the next mark in one go, picking the longest cell that is right.
    Guided,
}

impl Way {
    const ALL: [(Self, &'static str); 3] = [
        (Self::Word, "word"),
        (Self::Leader, "leader"),
        (Self::Guided, "guided"),
    ];
}

/// What it took to write one unit.
#[derive(Default)]
struct Written {
    /// Where the list first shown had the whole unit, from 0.
    rank: Option<usize>,
    offered: Vec<String>,
    picks: usize,
    /// Glyphs no list had, not even typed alone.
    untyped: String,
}

#[test]
fn copy_typing_from_a_plan() {
    let Ok(plan) = std::env::var("KIPAN_COPY_PLAN") else {
        return;
    };
    let out = std::env::var("KIPAN_COPY_OUT").expect("KIPAN_COPY_OUT: where the results go");
    let keeps_learning = std::env::var("KIPAN_COPY_LEARN").is_ok_and(|value| value == "1");
    let _engine = sandbox::engine_lock();
    let plan = std::fs::read_to_string(&plan).expect("the plan");
    let (lect, tokens) = read_plan(&plan);
    let only = std::env::var("KIPAN_COPY_WAY").ok();
    for (way, name) in Way::ALL {
        if only.as_deref().is_some_and(|only| only != name) {
            continue;
        }
        let mut typist = Typist::new(lect, keeps_learning);
        typist.type_all(&tokens, way);
        std::fs::write(format!("{out}.{name}.txt"), typist.rig.document()).expect("the document");
        std::fs::write(format!("{out}.{name}.tsv"), &typist.log).expect("the log");
        println!("copy-typing: {name}: {} keys", typist.rig.key_count);
    }
}

fn read_plan(plan: &str) -> (Lect, Vec<Token>) {
    let mut lect = Lect::DEFAULT;
    let mut tokens = Vec::new();
    for line in plan.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields[..] {
            ["L", code] => {
                lect = *Lect::ALL
                    .iter()
                    .find(|lect| lect.code().to_string() == code)
                    .expect("a lect code");
            }
            ["W", hanji, letters] => {
                let glyphs: Vec<Glyph> = hanji
                    .chars()
                    .zip(letters.split(' '))
                    .map(|(hanji, letters)| Glyph {
                        hanji,
                        letters: letters.to_owned(),
                    })
                    .collect();
                assert_eq!(glyphs.len(), hanji.chars().count(), "{line:?}");
                tokens.push(Token::Word(glyphs));
            }
            ["T", text] => tokens.push(Token::Text(text.to_owned())),
            _ => panic!("not a plan line: {line:?}"),
        }
    }
    (lect, tokens)
}

fn hanji_of(glyphs: &[Glyph]) -> String {
    glyphs.iter().map(|glyph| glyph.hanji).collect()
}

struct Typist {
    rig: Rig,
    lect: Lect,
    keeps_learning: bool,
    log: String,
}

impl Typist {
    fn new(lect: Lect, keeps_learning: bool) -> Self {
        let mut rig = Rig::new(&BTreeSet::from([lect.code()]));
        rig.step(&Action::Set(Setting::Lect(lect)));
        Self {
            rig,
            lect,
            keeps_learning,
            log: String::new(),
        }
    }

    fn type_all(&mut self, tokens: &[Token], way: Way) {
        let mut at = 0;
        while at < tokens.len() {
            match &tokens[at] {
                Token::Text(text) => {
                    self.type_text(text);
                    at += 1;
                }
                Token::Word(word) => {
                    let mut unit = word.clone();
                    at += 1;
                    if way != Way::Word {
                        while let Some(Token::Word(next)) = tokens.get(at) {
                            unit.extend(next.iter().cloned());
                            at += 1;
                        }
                    }
                    if !self.keeps_learning {
                        sandbox::forget_everything_learned(&[self.lect.code()]);
                    }
                    self.type_unit(&unit, way);
                }
            }
        }
    }

    fn type_unit(&mut self, unit: &[Glyph], way: Way) {
        let keys = self.rig.key_count;
        let start = self.rig.document().len();
        let written = if way == Way::Leader {
            self.take_leaders(unit)
        } else {
            self.pick_through(unit)
        };
        let syllables: Vec<&str> = unit.iter().map(|glyph| glyph.letters.as_str()).collect();
        let rank = written.rank.map_or("-".to_owned(), |at| at.to_string());
        writeln!(
            self.log,
            "W\t{}\t{}\t{}\t{rank}\t{}\t{}\t{}\t{}",
            hanji_of(unit),
            syllables.join(" "),
            &self.rig.document()[start..],
            written.picks,
            self.rig.key_count - keys,
            written.untyped,
            written.offered.join(" "),
        )
        .expect("a string takes it");
    }

    /// Types `unit` in one go, then picks the longest cell that is right,
    /// again and again. Where none is, the next glyph is typed alone.
    fn pick_through(&mut self, unit: &[Glyph]) -> Written {
        let mut written = Written::default();
        let mut at = 0;
        while at < unit.len() {
            self.type_letters(&unit[at..]);
            if at == 0 {
                let offers = self.rig.offers();
                written.rank = right_cell(&offers, unit, true).map(|(rank, _, _)| rank);
                written.offered = offers
                    .iter()
                    .filter_map(|offer| offer.hanji.clone())
                    .take(5)
                    .collect();
            }
            while at < unit.len() && self.rig.is_composing() {
                let Some((_, cell, length)) = right_cell(&self.rig.offers(), &unit[at..], false)
                else {
                    break;
                };
                self.pick(cell);
                written.picks += 1;
                at += length;
            }
            self.drop_composition();
            if at >= unit.len() {
                break;
            }
            let glyph = &unit[at..=at];
            self.type_letters(glyph);
            match right_cell(&self.rig.offers(), glyph, true) {
                Some((_, cell, _)) => {
                    self.pick(cell);
                    written.picks += 1;
                }
                None => {
                    self.drop_composition();
                    written.untyped.push(glyph[0].hanji);
                    self.rig.host_writes(&hanji_of(glyph));
                }
            }
            self.drop_composition();
            at += 1;
        }
        written
    }

    fn take_leaders(&mut self, unit: &[Glyph]) -> Written {
        let mut written = Written::default();
        self.type_letters(unit);
        let offers = self.rig.offers();
        written.rank = right_cell(&offers, unit, true).map(|(rank, _, _)| rank);
        for _ in 0..4 * unit.len() {
            if !self.rig.is_composing() {
                return written;
            }
            self.press(Action::Char('1'));
            written.picks += 1;
        }
        self.drop_composition();
        written
    }

    fn type_letters(&mut self, unit: &[Glyph]) {
        for letter in unit.iter().flat_map(|glyph| glyph.letters.chars()) {
            self.press(Action::Char(letter));
        }
    }

    /// Pages down to `cell` and presses its digit.
    fn pick(&mut self, cell: usize) {
        for _ in 0..cell / PAGE {
            self.press(Action::Named(Named::PageDown));
        }
        let digit = self.rig.digit_of(cell).expect("a cell on this page");
        self.press(Action::Char(digit));
    }

    fn drop_composition(&mut self) {
        for _ in 0..3 {
            if self.rig.is_composing() {
                self.press(Action::Named(Named::Escape));
            }
        }
        assert!(!self.rig.is_composing(), "Escape ends a composition");
    }

    /// Marks by the key that gives them, digits as they are. Latin is typed in
    /// the English mode, which never reaches the input method.
    fn type_text(&mut self, text: &str) {
        for character in text.chars() {
            let start = self.rig.document().len();
            let keys = self.rig.key_count;
            if character.is_ascii_alphabetic() {
                self.rig.host_writes(&character.to_string());
                continue;
            }
            let Some(key) = key_of(character) else {
                self.press(Action::Symbol(character));
                writeln!(self.log, "S\t{character}").expect("a string takes it");
                continue;
            };
            self.press(Action::Char(key));
            let got = &self.rig.document()[start..];
            writeln!(
                self.log,
                "T\t{character}\t{got}\t{}",
                self.rig.key_count - keys
            )
            .expect("a string takes it");
        }
    }

    fn press(&mut self, action: Action) {
        for violation in self.rig.step(&action) {
            let (invariant, detail) = (violation.invariant, violation.detail);
            writeln!(self.log, "X\t{action}\t{invariant}\t{detail}").expect("a string takes it");
        }
    }
}

/// The key that types `character` with no composition open.
fn key_of(character: char) -> Option<char> {
    if character == '\u{3000}' {
        return Some(' ');
    }
    if character.is_ascii() {
        return Some(character);
    }
    ('!'..='~').find(|key| {
        policies::full_width_mapped(&key.to_string()).as_deref()
            == Some(character.to_string().as_str())
    })
}

/// The first cell writing the longest run of glyphs `unit` starts with, over
/// exactly the letters typed for them: its rank among the keyed cells, its
/// place in the list and the length of the run.
fn right_cell(offers: &[Offer], unit: &[Glyph], is_whole: bool) -> Option<(usize, usize, usize)> {
    let least = if is_whole { unit.len() } else { 1 };
    (least..=unit.len()).rev().find_map(|length| {
        let hanji = hanji_of(&unit[..length]);
        let letters: usize = unit[..length].iter().map(|glyph| glyph.letters.len()).sum();
        let at = offers.iter().position(|offer| {
            offer.hanji.as_deref() == Some(hanji.as_str()) && offer.span_end == letters
        })?;
        Some((at, offers[at].cell, length))
    })
}
