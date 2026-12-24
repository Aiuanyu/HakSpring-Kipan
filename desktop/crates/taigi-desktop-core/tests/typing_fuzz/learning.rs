//! What the engine learned, asked for again: a phrase picked in pieces, and a
//! phrase deleted on the Learning Records page.
//!
//! The word is 哀記得, which nobody says: the dictionary composes `oigided` as
//! 愛記得, so 哀記得 in the list can only come from what was learned.

use std::collections::BTreeSet;

use protos::engine::LearningRecordKind;
use taigi_desktop_core::engine::user_data::delete_learning_record;
use taigi_desktop_core::settings::{Lect, SettingChoice};

use crate::rig::Rig;
use crate::sandbox;
use crate::script::{Action, Named};

const PIECES: [&str; 2] = ["哀", "記得"];
const PHRASE: &str = "哀記得";

struct Learner(Rig);

impl Learner {
    fn new() -> Self {
        Self(Rig::new(&BTreeSet::from([Lect::DEFAULT.code()])))
    }

    fn type_letters(&mut self, letters: &str) {
        for letter in letters.chars() {
            self.0.step(&Action::Char(letter));
        }
    }

    /// Types `letters` and picks 哀, then 記得.
    fn learn(&mut self, letters: &str) {
        self.type_letters(letters);
        for piece in PIECES {
            let cell = self.cell_of(piece).expect("a piece the dictionary has");
            let digit = self.0.digit_of(cell).expect("a cell on the first page");
            self.0.step(&Action::Char(digit));
        }
        assert!(!self.0.is_composing(), "both pieces picked");
        sandbox::settle_learning(Lect::DEFAULT.code());
    }

    fn cell_of(&self, hanji: &str) -> Option<usize> {
        self.0
            .offers()
            .iter()
            .find(|offer| offer.hanji.as_deref() == Some(hanji))
            .map(|offer| offer.cell)
    }

    /// The list for `letters`, nothing picked from it.
    fn offered(&mut self, letters: &str) -> Vec<String> {
        self.type_letters(letters);
        let hanji = self.0.offers().into_iter().filter_map(|offer| offer.hanji);
        let hanji = hanji.collect();
        while self.0.is_composing() {
            self.0.step(&Action::Named(Named::Escape));
        }
        hanji
    }

    fn offers_phrase(&mut self, letters: &str) -> bool {
        self.offered(letters).iter().any(|hanji| hanji == PHRASE)
    }
}

/// Deletes the rows of `kind` that read `text`, as the page's button does.
fn delete_rows(kind: LearningRecordKind, text: &str) {
    for record in sandbox::records(kind) {
        if record.text == text {
            assert_eq!(delete_learning_record(record), Ok(true));
        }
    }
}

#[test]
fn a_phrase_picked_in_pieces_answers_to_its_abbreviation() {
    let _engine = sandbox::engine_lock();
    let mut learner = Learner::new();
    // `og` is a syllable, so before anything is learned its characters lead.
    assert!(!learner.offers_phrase("ogd"));
    learner.learn("oigided");
    assert_eq!(learner.offered("ogd")[0], PHRASE);
}

/// KNOWN, NOT FIXED: the page has a row for each spelling the phrase was
/// typed in (`UNIQUE(hanzi, roman)`, `engine/userdata/src/learned_phrases.rs`)
/// and the candidate list draws them as one, so deleting the row in view
/// leaves the phrase where it was. Turn the marked line round with the fix.
#[test]
fn a_deleted_phrase_comes_back_from_its_other_spellings() {
    let _engine = sandbox::engine_lock();
    let mut learner = Learner::new();
    learner.learn("oigided");
    learner.learn("oi-gided");
    learner.learn("Oigided");
    let rows = sandbox::records(LearningRecordKind::LearnedPhrase);
    let spellings: BTreeSet<&str> = rows.iter().map(|row| row.tl.as_str()).collect();
    assert_eq!(
        spellings,
        BTreeSet::from(["ói gi-dèd", "ói-gi-dèd", "Ói gi-dèd"])
    );
    assert!(rows.iter().all(|row| row.text == PHRASE));

    assert_eq!(delete_learning_record(rows[0].clone()), Ok(true));
    assert!(learner.offers_phrase("ogd")); // the bug

    delete_rows(LearningRecordKind::LearnedPhrase, PHRASE);
    assert!(!learner.offers_phrase("ogd"), "no spelling left");
}

/// KNOWN, NOT FIXED: with every phrase row gone, the whole letters still give
/// the phrase, composed from its pieces: picking 哀 once counted it in the
/// frequency store, and that count puts it before 愛 in the composed
/// sentence. Turn the marked line round with the fix.
#[test]
fn a_deleted_phrase_comes_back_from_the_counts_of_its_pieces() {
    let _engine = sandbox::engine_lock();
    let mut learner = Learner::new();
    assert_eq!(learner.offered("oigided")[0], "愛記得");
    learner.learn("oigided");
    delete_rows(LearningRecordKind::LearnedPhrase, PHRASE);
    assert!(sandbox::records(LearningRecordKind::LearnedPhrase).is_empty());
    assert_eq!(learner.offered("oigided")[0], PHRASE); // the bug

    delete_rows(LearningRecordKind::Frequency, PIECES[0]);
    assert_eq!(learner.offered("oigided")[0], "愛記得");
}
