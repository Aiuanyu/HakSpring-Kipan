//! Hakfa fork: 各腔互學 (Obs IME data-ui D3). What was learned in one lect is offered to the
//! others, where the target lect's dictionary reads the same Hanji in exactly one way.
//!
//! The rule is the maintainer's (USER 2026-10-25): take what the source lects hold; if the target
//! lect has no single sure reading for it, skip. Nothing is guessed, so a polyphonic word (the target
//! reads it several ways) is never copied into the wrong reading. A copy counts once and never raises
//! what the target lect learned on its own.
//!
//! What a user learns is what they PICKED, not what the dictionary lists: most learned words are
//! compositions of dictionary words (一下, 一條, 下載), so a word the target dictionary lacks as a
//! whole is composed piece by piece (longest dictionary word first), every piece needing one sure
//! reading. That is the reading typing the word in the target lect would produce, so nothing is
//! guessed. The source reading's toneless face breaks a tie between several readings of a piece.
//!
//! The dictionary lookup is a parameter, so the algorithm runs against a stub in the tests and
//! against `lexicon::api::search_by_hanji` in the engine.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use userdata::{AssociationKey, AssociationPair, UserDataHandle, UserDataStores};

/// How many skipped words the answer lists, for the preview to show why.
const SKIP_EXAMPLES: usize = 12;

/// Why a word was not copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SkipReason {
    Missing,
    Ambiguous,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SyncReport {
    pub added_phrases: u32,
    pub added_words: u32,
    pub added_associations: u32,
    /// How many of the additions (words, phrases, and associations) were composed from several
    /// dictionary words.
    pub composed: u32,
    pub already_present: u32,
    pub skipped_missing: u32,
    pub skipped_ambiguous: u32,
    pub skipped_examples: Vec<(String, u32, SkipReason)>,
}

impl SyncReport {
    fn skip(&mut self, hanji: &str, target: u32, reason: SkipReason) {
        match reason {
            SkipReason::Missing => self.skipped_missing += 1,
            SkipReason::Ambiguous => self.skipped_ambiguous += 1,
        }
        if self.skipped_examples.len() < SKIP_EXAMPLES {
            self.skipped_examples
                .push((hanji.to_owned(), target, reason));
        }
    }
}

/// What a lect's dictionary says about a Hanji: its distinct readings there.
pub(crate) type Readings<'a> = dyn Fn(&str, u32) -> Vec<String> + 'a;

/// What the target lect would do with one source row.
enum Outcome {
    /// The reading to write, and whether it was composed from several dictionary words.
    Copy {
        tl: String,
        composed: bool,
    },
    Skip(SkipReason),
}

fn is_hanji_char(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{2FFFF}')
}

fn distinct(mut readings: Vec<String>) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    readings.retain(|reading| {
        if seen.contains(reading) {
            false
        } else {
            seen.push(reading.clone());
            true
        }
    });
    readings
}

/// The reading of `piece` that is sure: the only one, or, of several, the only one whose
/// toneless face is the source reading's for the same characters (`hint`).
fn sure_reading(
    readings: &Readings<'_>,
    piece: &str,
    target: u32,
    hint: Option<&str>,
) -> Option<String> {
    let mut found = distinct(readings(piece, target));
    if found.len() > 1 {
        let hint = hint?;
        found.retain(|reading| phonetics::api::toneless_reading_key(reading) == hint);
    }
    (found.len() == 1).then(|| found.remove(0))
}

/// The toneless face of the source reading's syllables `from..to`, when the reading has one
/// syllable per character (otherwise there is no sure alignment, so no hint).
fn source_hint(
    source_syllables: &[String],
    chars: usize,
    from: usize,
    to: usize,
) -> Option<String> {
    (source_syllables.len() == chars)
        .then(|| phonetics::api::toneless_reading_key(&source_syllables[from..to].join("-")))
}

fn outcome(readings: &Readings<'_>, hanji: &str, target: u32, source_tl: &str) -> Outcome {
    let chars: Vec<char> = hanji.chars().collect();
    let syllables: Vec<String> = phonetics::api::tl_syllables(source_tl)
        .map(str::to_owned)
        .collect();
    let whole_hint = source_hint(&syllables, chars.len(), 0, chars.len());
    // The word as a whole, if the target dictionary has it.
    let whole = distinct(readings(hanji, target));
    if !whole.is_empty() {
        return match sure_reading(readings, hanji, target, whole_hint.as_deref()) {
            Some(tl) => Outcome::Copy {
                tl,
                composed: false,
            },
            None => Outcome::Skip(SkipReason::Ambiguous),
        };
    }
    // Not a dictionary word of the target: compose it from dictionary words, fewest pieces first.
    if chars.len() < 2 || !chars.iter().all(|c| is_hanji_char(*c)) {
        return Outcome::Skip(SkipReason::Missing);
    }
    let n = chars.len();
    let mut best: Vec<Option<Vec<String>>> = vec![None; n + 1];
    best[0] = Some(Vec::new());
    let mut saw_ambiguous_piece = false;
    for i in 0..n {
        let Some(prefix) = best[i].clone() else {
            continue;
        };
        for j in (i + 1..=n).rev() {
            let piece: String = chars[i..j].iter().collect();
            if distinct(readings(&piece, target)).is_empty() {
                continue;
            }
            let hint = source_hint(&syllables, n, i, j);
            let Some(reading) = sure_reading(readings, &piece, target, hint.as_deref()) else {
                saw_ambiguous_piece = true;
                continue;
            };
            let mut candidate = prefix.clone();
            candidate.push(reading);
            if best[j]
                .as_ref()
                .is_none_or(|current| candidate.len() < current.len())
            {
                best[j] = Some(candidate);
            }
        }
    }
    match best[n].take() {
        Some(pieces) => Outcome::Copy {
            tl: pieces.join("-"),
            composed: true,
        },
        None if saw_ambiguous_piece => Outcome::Skip(SkipReason::Ambiguous),
        None => Outcome::Skip(SkipReason::Missing),
    }
}

/// Evens out the learning data of `lects` (lect codes): every lect's learned phrases and word
/// counts are offered to every other one of them. `dry_run` counts and writes nothing.
pub(crate) fn sync(
    handle: &UserDataHandle,
    lects: &[u32],
    dry_run: bool,
    readings: &Readings<'_>,
) -> Option<SyncReport> {
    let stores: Vec<(u32, Arc<UserDataStores>)> = lects
        .iter()
        .map(|lect| handle.stores_for_lect(*lect).map(|stores| (*lect, stores)))
        .collect::<Option<_>>()?;
    for (_, set) in &stores {
        set.frequency.open_blocking();
        set.learned_phrases.open_blocking();
        set.association.open_blocking();
    }
    // Everything is read before anything is written. The sources are what each lect's user learned:
    // rows the sync itself copied (the stores' sync ledger) are not offered on, so a copy is never
    // taken for the user's own pick and one press reaches the end state. A pair the user deleted in
    // the target lect is not copied back (except wiped associations, which clear without blocking).
    struct Learned {
        phrases: Vec<(String, String)>,
        words: Vec<(String, String)>,
        associations: Vec<AssociationKey>,
    }
    let mut target_have_phrases: HashMap<u32, HashSet<(String, String)>> = HashMap::new();
    let mut target_have_words: HashMap<u32, HashSet<(String, String)>> = HashMap::new();
    let mut target_have_associations: HashMap<u32, HashSet<AssociationKey>> = HashMap::new();

    let learned: Vec<(u32, Learned)> = stores
        .iter()
        .map(|(lect, set)| {
            let copied_phrases = set.learned_phrases.copied_pairs().unwrap_or_default();
            let copied_words = set.frequency.copied_pairs().unwrap_or_default();
            let copied_associations = set.association.copied_pairs().unwrap_or_default();
            let all_phrases: Vec<(String, String)> = set
                .learned_phrases
                .all_rows()
                .unwrap_or_default()
                .into_iter()
                .map(|row| (row.hanji, row.canonical_tl))
                .collect();
            let all_words: Vec<(String, String)> = set
                .frequency
                .all_rows()
                .unwrap_or_default()
                .into_iter()
                .map(|row| (row.word, row.tl))
                .collect();
            let all_associations: Vec<AssociationKey> = set
                .association
                .all_rows()
                .unwrap_or_default()
                .into_iter()
                .map(|row| {
                    (
                        row.pair.previous,
                        row.pair.previous_tl,
                        row.pair.next,
                        row.pair.next_tl,
                    )
                })
                .collect();
            // "Have" counts what the user deleted too: the user already decided about that pair.
            let mut have_phrases: HashSet<(String, String)> = all_phrases.iter().cloned().collect();
            have_phrases.extend(set.learned_phrases.blocked_pairs().unwrap_or_default());
            let mut have_words: HashSet<(String, String)> = all_words.iter().cloned().collect();
            have_words.extend(set.frequency.blocked_pairs().unwrap_or_default());
            let have_associations: HashSet<AssociationKey> =
                all_associations.iter().cloned().collect();
            target_have_phrases.insert(*lect, have_phrases);
            target_have_words.insert(*lect, have_words);
            target_have_associations.insert(*lect, have_associations);
            let phrases = all_phrases
                .into_iter()
                .filter(|pair| !copied_phrases.contains(pair))
                .collect();
            let words = all_words
                .into_iter()
                .filter(|pair| !copied_words.contains(pair))
                .collect();
            let associations = all_associations
                .into_iter()
                .filter(|key| !copied_associations.contains(key))
                .collect();
            (
                *lect,
                Learned {
                    phrases,
                    words,
                    associations,
                },
            )
        })
        .collect();

    let mut pending_phrases: HashMap<u32, Vec<(String, String)>> = HashMap::new();
    let mut pending_words: HashMap<u32, Vec<(String, String)>> = HashMap::new();
    let mut pending_associations: HashMap<u32, Vec<AssociationPair>> = HashMap::new();

    // Cache distinct dictionary readings per (hanji, target_lect) for this sync pass so
    // outcome() / sure_reading() and shared sub-pieces across words do not re-query the lexicon.
    let readings_cache: RefCell<HashMap<(String, u32), Vec<String>>> = RefCell::new(HashMap::new());
    let cached_readings = |hanji: &str, lect: u32| -> Vec<String> {
        let key = (hanji.to_owned(), lect);
        if let Some(hit) = readings_cache.borrow().get(&key) {
            return hit.clone();
        }
        let found = distinct(readings(hanji, lect));
        readings_cache.borrow_mut().insert(key, found.clone());
        found
    };

    let mut report = SyncReport::default();
    for (source, from) in &learned {
        for (target, _) in learned.iter().filter(|(lect, _)| lect != source) {
            let Some(have_phrases) = target_have_phrases.get_mut(target) else {
                continue;
            };
            for (hanji, source_tl) in &from.phrases {
                match outcome(&cached_readings, hanji, *target, source_tl) {
                    Outcome::Skip(reason) => report.skip(hanji, *target, reason),
                    Outcome::Copy { tl, .. }
                        if have_phrases.contains(&(hanji.clone(), tl.clone())) =>
                    {
                        report.already_present += 1;
                    }
                    Outcome::Copy { tl, composed } => {
                        report.added_phrases += 1;
                        report.composed += u32::from(composed);
                        have_phrases.insert((hanji.clone(), tl.clone()));
                        if !dry_run {
                            pending_phrases
                                .entry(*target)
                                .or_default()
                                .push((hanji.clone(), tl));
                        }
                    }
                }
            }

            let Some(have_words) = target_have_words.get_mut(target) else {
                continue;
            };
            for (word, source_tl) in &from.words {
                match outcome(&cached_readings, word, *target, source_tl) {
                    Outcome::Skip(reason) => report.skip(word, *target, reason),
                    Outcome::Copy { tl, .. }
                        if have_words.contains(&(word.clone(), tl.clone())) =>
                    {
                        report.already_present += 1;
                    }
                    Outcome::Copy { tl, composed } => {
                        report.added_words += 1;
                        report.composed += u32::from(composed);
                        have_words.insert((word.clone(), tl.clone()));
                        if !dry_run {
                            pending_words
                                .entry(*target)
                                .or_default()
                                .push((word.clone(), tl));
                        }
                    }
                }
            }

            let Some(have_associations) = target_have_associations.get_mut(target) else {
                continue;
            };
            for (prev_word, prev_tl, next_word, next_tl) in &from.associations {
                let prev_outcome = match outcome(&cached_readings, prev_word, *target, prev_tl) {
                    Outcome::Skip(reason) => {
                        report.skip(prev_word, *target, reason);
                        continue;
                    }
                    Outcome::Copy { tl, composed } => (tl, composed),
                };
                let next_outcome = match outcome(&cached_readings, next_word, *target, next_tl) {
                    Outcome::Skip(reason) => {
                        report.skip(next_word, *target, reason);
                        continue;
                    }
                    Outcome::Copy { tl, composed } => (tl, composed),
                };
                let key = (
                    prev_word.clone(),
                    prev_outcome.0.clone(),
                    next_word.clone(),
                    next_outcome.0.clone(),
                );
                if have_associations.contains(&key) {
                    report.already_present += 1;
                } else {
                    report.added_associations += 1;
                    report.composed += u32::from(prev_outcome.1 || next_outcome.1);
                    have_associations.insert(key);
                    if !dry_run {
                        pending_associations
                            .entry(*target)
                            .or_default()
                            .push(AssociationPair {
                                previous: prev_word.clone(),
                                previous_tl: prev_outcome.0,
                                next: next_word.clone(),
                                next_tl: next_outcome.0,
                            });
                    }
                }
            }
        }
    }

    if !dry_run {
        for (target, target_stores) in &stores {
            if let Some(phrases) = pending_phrases.remove(target) {
                if !phrases.is_empty() {
                    let _ = target_stores.learned_phrases.learn_phrase_copies(&phrases);
                }
            }
            if let Some(words) = pending_words.remove(target) {
                if !words.is_empty() {
                    let _ = target_stores.frequency.record_copies(&words);
                }
            }
            if let Some(associations) = pending_associations.remove(target) {
                if !associations.is_empty() {
                    let _ = target_stores.association.record_copies(&associations);
                }
            }
        }
    }
    Some(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use protos::engine::{user_data_request, OpenUserData, UserDataJournal, UserDataRequest};
    use std::collections::HashMap;

    /// The two lects of the fixture: 1 = 四縣, 2 = 海陸.
    fn dictionary() -> HashMap<(&'static str, u32), Vec<&'static str>> {
        HashMap::from([
            (("海", 1), vec!["hòi"]),
            (("海", 2), vec!["hói"]),
            (("海陸", 2), vec!["hói-liug"]),
            (("行", 1), vec!["hàng", "hâng"]), // polyphonic in 四縣
            (("行", 2), vec!["hàng"]),
            (("四縣", 1), vec!["xi-ien"]),
        ])
    }

    fn readings_from(
        dict: HashMap<(&'static str, u32), Vec<&'static str>>,
    ) -> impl Fn(&str, u32) -> Vec<String> {
        move |hanji, lect| {
            dict.iter()
                .find(|((word, l), _)| *word == hanji && *l == lect)
                .map(|(_, tls)| tls.iter().map(|tl| (*tl).to_owned()).collect())
                .unwrap_or_default()
        }
    }

    fn opened_handle(directory: &std::path::Path) -> UserDataHandle {
        let handle = UserDataHandle::new();
        handle
            .handle(&UserDataRequest {
                method: Some(user_data_request::Method::Open(OpenUserData {
                    directory: directory.display().to_string(),
                    journal: UserDataJournal::Delete as i32,
                    ..OpenUserData::default()
                })),
            })
            .unwrap();
        handle
    }

    #[test]
    fn a_word_goes_across_when_the_target_reads_it_one_way_and_is_skipped_otherwise() {
        let directory = tempfile::tempdir().unwrap();
        let handle = opened_handle(directory.path());
        let sixian = handle.stores_for_lect(1).unwrap();
        sixian.frequency.record("海", "hòi");
        sixian.frequency.record("四縣", "xi-ien"); // 海陸 has no such word
        sixian.frequency.record("行", "hàng"); // 海陸 reads it one way: copied
        sixian.learned_phrases.learn_phrase("海陸", "hòi-liùg");
        let readings = readings_from(dictionary());

        let report = sync(&handle, &[1, 2], false, &readings).unwrap();

        let hailu = handle.stores_for_lect(2).unwrap();
        let words: Vec<_> = hailu
            .frequency
            .all_rows()
            .unwrap()
            .into_iter()
            .map(|r| (r.word, r.tl))
            .collect();
        assert!(
            words.contains(&("海".into(), "hói".into())),
            "海陸 reading, not the 四縣 one: {words:?}"
        );
        assert!(words.contains(&("行".into(), "hàng".into())));
        assert!(
            !words.iter().any(|(word, _)| word == "四縣"),
            "no such word in 海陸"
        );
        let phrases: Vec<_> = hailu
            .learned_phrases
            .all_rows()
            .unwrap()
            .into_iter()
            .map(|r| (r.hanji, r.canonical_tl))
            .collect();
        assert_eq!(phrases, vec![("海陸".to_owned(), "hói-liug".to_owned())]);
        assert_eq!((report.added_words, report.added_phrases), (2, 1));
        assert_eq!(report.skipped_missing, 1);
        assert_eq!(
            report.skipped_examples,
            vec![("四縣".into(), 2, SkipReason::Missing)]
        );
    }

    #[test]
    fn a_polyphonic_target_is_never_guessed() {
        let directory = tempfile::tempdir().unwrap();
        let handle = opened_handle(directory.path());
        let hailu = handle.stores_for_lect(2).unwrap();
        hailu.frequency.record("行", "hàng");
        let readings = readings_from(dictionary());

        // 海陸 → 四縣: 四縣 reads 行 two ways, so it is skipped.
        let report = sync(&handle, &[1, 2], false, &readings).unwrap();

        assert_eq!(report.skipped_ambiguous, 1);
        assert_eq!(report.added_words, 0);
        assert!(handle
            .stores_for_lect(1)
            .unwrap()
            .frequency
            .all_rows()
            .unwrap()
            .is_empty());
    }

    #[test]
    fn a_dry_run_counts_and_writes_nothing() {
        let directory = tempfile::tempdir().unwrap();
        let handle = opened_handle(directory.path());
        handle
            .stores_for_lect(1)
            .unwrap()
            .frequency
            .record("海", "hòi");
        let readings = readings_from(dictionary());

        let preview = sync(&handle, &[1, 2], true, &readings).unwrap();

        assert_eq!(preview.added_words, 1);
        assert!(handle
            .stores_for_lect(2)
            .unwrap()
            .frequency
            .all_rows()
            .unwrap()
            .is_empty());
        // the real run then does what the preview said
        let done = sync(&handle, &[1, 2], false, &readings).unwrap();
        assert_eq!(done.added_words, 1);
        assert_eq!(
            handle
                .stores_for_lect(2)
                .unwrap()
                .frequency
                .all_rows()
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn what_the_target_has_is_left_alone_and_a_second_run_adds_nothing() {
        let directory = tempfile::tempdir().unwrap();
        let handle = opened_handle(directory.path());
        handle
            .stores_for_lect(1)
            .unwrap()
            .frequency
            .record("海", "hòi");
        let hailu = handle.stores_for_lect(2).unwrap();
        for _ in 0..5 {
            hailu.frequency.record("海", "hói");
        }
        let readings = readings_from(dictionary());

        let first = sync(&handle, &[1, 2], false, &readings).unwrap();
        let second = sync(&handle, &[1, 2], false, &readings).unwrap();

        assert_eq!(first.added_words, 0);
        assert!(first.already_present >= 1);
        assert_eq!(second.added_words, 0);
        let row = hailu
            .frequency
            .all_rows()
            .unwrap()
            .into_iter()
            .find(|r| r.word == "海")
            .unwrap();
        assert_eq!(row.count, 5, "the target's own count is not raised");
    }

    /// A pure lookup over a small table, for the composition cases.
    fn table(
        entries: &[(&'static str, u32, &[&'static str])],
    ) -> impl Fn(&str, u32) -> Vec<String> {
        let entries: Vec<(&'static str, u32, Vec<&'static str>)> = entries
            .iter()
            .map(|(w, l, tls)| (*w, *l, tls.to_vec()))
            .collect();
        move |hanji, lect| {
            entries
                .iter()
                .find(|(word, l, _)| *word == hanji && *l == lect)
                .map(|(_, _, tls)| tls.iter().map(|tl| (*tl).to_owned()).collect())
                .unwrap_or_default()
        }
    }

    fn copied(outcome: Outcome) -> Option<(String, bool)> {
        match outcome {
            Outcome::Copy { tl, composed } => Some((tl, composed)),
            Outcome::Skip(_) => None,
        }
    }

    #[test]
    fn a_word_the_target_lacks_is_composed_from_its_dictionary_words() {
        // 一下 is not a headword in 海陸, but 一 and 下 are: typing it there gives rhid-hā.
        let readings = table(&[("一", 2, &["rhid"]), ("下", 2, &["hā"])]);
        assert_eq!(
            copied(outcome(&readings, "一下", 2, "ìd-ha")),
            Some(("rhid-hā".into(), true))
        );
    }

    #[test]
    fn the_longest_dictionary_word_comes_first_and_a_whole_word_is_not_called_composed() {
        let readings = table(&[
            ("一下", 2, &["rhid-hā"]),
            ("一", 2, &["rhid"]),
            ("下", 2, &["hā"]),
            ("一下子", 2, &["rhid-hā-zii"]),
            ("子", 2, &["zii"]),
        ]);
        assert_eq!(
            copied(outcome(&readings, "一下", 2, "ìd-ha")),
            Some(("rhid-hā".into(), false))
        );
        // 一下子 is a headword itself, taken whole rather than as 一下 + 子
        assert_eq!(
            copied(outcome(&readings, "一下子", 2, "ìd-ha-zii")),
            Some(("rhid-hā-zii".into(), false))
        );
    }

    #[test]
    fn a_piece_with_no_sure_reading_stops_the_composition() {
        // 條 has two readings in 海陸 and nothing tells them apart: skipped as ambiguous, not guessed.
        let readings = table(&[("一", 2, &["rhid"]), ("條", 2, &["tiau", "tiàu"])]);
        assert!(matches!(
            outcome(&readings, "一條", 2, "ìd-tiǎu"),
            Outcome::Skip(SkipReason::Ambiguous)
        ));
        // a character no dictionary word of the target covers: missing
        let readings = table(&[("一", 2, &["rhid"])]);
        assert!(matches!(
            outcome(&readings, "一鬱", 2, "ìd-rhud"),
            Outcome::Skip(SkipReason::Missing)
        ));
    }

    #[test]
    fn the_source_readings_toneless_face_picks_among_several_readings() {
        // 長 reads chòng or zhóng in 海陸. The word was learned as zhong in 四縣, so it is zhóng.
        let readings = table(&[("長", 2, &["chòng", "zhóng"])]);
        assert_eq!(
            copied(outcome(&readings, "長", 2, "zhòng")),
            Some(("zhóng".into(), false))
        );
        // with no matching face, still ambiguous
        assert!(matches!(
            outcome(&readings, "長", 2, "tiòng"),
            Outcome::Skip(SkipReason::Ambiguous)
        ));
    }

    #[test]
    fn what_is_not_hanji_is_never_composed() {
        let readings = table(&[("一", 2, &["rhid"])]);
        assert!(matches!(
            outcome(&readings, "一Gemini", 2, "ìd"),
            Outcome::Skip(SkipReason::Missing)
        ));
        assert!(matches!(
            outcome(&readings, "一1", 2, "ìd"),
            Outcome::Skip(SkipReason::Missing)
        ));
    }

    #[test]
    fn composed_words_are_counted_in_the_report() {
        let directory = tempfile::tempdir().unwrap();
        let handle = opened_handle(directory.path());
        handle
            .stores_for_lect(1)
            .unwrap()
            .frequency
            .record("一下", "ìd-ha");
        let readings = table(&[("一", 2, &["rhid"]), ("下", 2, &["hā"])]);

        let report = sync(&handle, &[1, 2], false, &readings).unwrap();

        assert_eq!((report.added_words, report.composed), (1, 1), "{report:?}");
        let rows = handle
            .stores_for_lect(2)
            .unwrap()
            .frequency
            .all_rows()
            .unwrap();
        assert_eq!(
            (rows[0].word.as_str(), rows[0].tl.as_str()),
            ("一下", "rhid-hā")
        );
    }

    #[test]
    fn multi_source_sync_does_not_duplicate_and_second_run_is_idempotent() {
        let directory = tempfile::tempdir().unwrap();
        let handle = opened_handle(directory.path());
        // Lect 1 and Lect 2 both learned "海"; Lect 3 has not.
        handle
            .stores_for_lect(1)
            .unwrap()
            .frequency
            .record("海", "hòi");
        handle
            .stores_for_lect(2)
            .unwrap()
            .frequency
            .record("海", "hói");
        let dict = HashMap::from([
            (("海", 1), vec!["hòi"]),
            (("海", 2), vec!["hói"]),
            (("海", 3), vec!["hoi"]),
        ]);
        let readings = readings_from(dict);

        // First sync among [1, 2, 3]: Lect 3 should receive "海" exactly once!
        let first = sync(&handle, &[1, 2, 3], false, &readings).unwrap();
        assert_eq!(
            first.added_words, 1,
            "Lect 3 receives 海 once, not twice from both 1 and 2: {first:?}"
        );

        // Second sync immediately after: must add 0 words (strictly idempotent).
        let second = sync(&handle, &[1, 2, 3], false, &readings).unwrap();
        assert_eq!(
            second.added_words, 0,
            "Second sync must add nothing: {second:?}"
        );
    }

    #[test]
    fn a_copy_is_never_offered_on_so_one_sync_is_the_end_state() {
        // 1 = 四縣 learned 行 as `hen`; 2 reads it one way (`hóng`); 3 reads it two ways, `hàng` /
        // `hóng`. `hen` settles nothing in 3. 2's copy `hóng` WOULD settle it, but a copy is not the
        // user's evidence: it is not offered on, so 3 stays without it and a second sync finds
        // nothing new either.
        let dict = HashMap::from([(("行", 2), vec!["hóng"]), (("行", 3), vec!["hàng", "hóng"])]);
        let readings = readings_from(dict);
        let directory = tempfile::tempdir().unwrap();
        let handle = opened_handle(directory.path());
        handle
            .stores_for_lect(1)
            .unwrap()
            .frequency
            .record("行", "hen");

        sync(&handle, &[1, 2, 3], false, &readings).unwrap();
        let second = sync(&handle, &[1, 2, 3], false, &readings).unwrap();
        assert_eq!(
            (second.added_words, second.added_phrases),
            (0, 0),
            "{second:?}"
        );

        let second_lect = handle.stores_for_lect(2).unwrap();
        second_lect.frequency.open_blocking();
        assert_eq!(
            second_lect.frequency.copied_pairs().unwrap(),
            std::collections::HashSet::from([("行".to_owned(), "hóng".to_owned())])
        );
        let third = handle.stores_for_lect(3).unwrap();
        third.frequency.open_blocking();
        assert!(
            third.frequency.all_rows().unwrap().is_empty(),
            "no chained copy into 3"
        );
    }

    #[test]
    fn a_pair_the_user_deleted_is_not_copied_back_until_they_learn_it_again() {
        let directory = tempfile::tempdir().unwrap();
        let handle = opened_handle(directory.path());
        let readings = readings_from(dictionary());
        let sixian = handle.stores_for_lect(1).unwrap();
        let hailu = handle.stores_for_lect(2).unwrap();
        sixian.frequency.record("海", "hòi");

        sync(&handle, &[1, 2], false, &readings).unwrap();
        assert_eq!(hailu.frequency.all_rows().unwrap().len(), 1);

        // The user forgets everything in 海陸; the next sync does not bring 海 back.
        hailu.frequency.delete_all().unwrap();
        let again = sync(&handle, &[1, 2], false, &readings).unwrap();
        assert!(hailu.frequency.all_rows().unwrap().is_empty(), "{again:?}");
        assert_eq!(again.added_words, 0);

        // Typing 海 in 海陸 and picking it makes it theirs again.
        hailu.frequency.record("海", "hói");
        assert!(hailu.frequency.blocked_pairs().unwrap().is_empty());
        assert!(hailu.frequency.copied_pairs().unwrap().is_empty());
    }

    #[test]
    fn a_pair_the_user_picked_themselves_is_a_source_even_if_it_was_copied_before() {
        let directory = tempfile::tempdir().unwrap();
        let handle = opened_handle(directory.path());
        let readings = readings_from(dictionary());
        let sixian = handle.stores_for_lect(1).unwrap();
        let hailu = handle.stores_for_lect(2).unwrap();
        sixian.frequency.record("海", "hòi");
        sync(&handle, &[1, 2], false, &readings).unwrap();
        assert_eq!(hailu.frequency.copied_pairs().unwrap().len(), 1);

        hailu.frequency.record("海", "hói"); // the user's own pick of the copied pair
        assert!(
            hailu.frequency.copied_pairs().unwrap().is_empty(),
            "now theirs"
        );
    }

    #[test]
    fn associations_sync_when_both_sides_have_sure_readings_and_relearn_after_wipe() {
        let directory = tempfile::tempdir().unwrap();
        let handle = opened_handle(directory.path());
        let dict = HashMap::from([
            (("海", 1), vec!["hòi"]),
            (("海", 2), vec!["hói"]),
            (("海", 3), vec!["hói"]),
            (("行", 1), vec!["hàng"]),
            (("行", 2), vec!["hàng"]),
            (("行", 3), vec!["hàng"]),
            (("四縣", 1), vec!["xi-ien"]),
        ]);
        let readings = readings_from(dict);
        let sixian = handle.stores_for_lect(1).unwrap();
        sixian.association.record(&[
            AssociationPair {
                previous: "海".into(),
                previous_tl: "hòi".into(),
                next: "行".into(),
                next_tl: "hàng".into(),
            },
            AssociationPair {
                previous: "四縣".into(),
                previous_tl: "xi-ien".into(),
                next: "海".into(),
                next_tl: "hòi".into(),
            },
        ]);

        // Only 海→行 has sure readings in 海陸; 四縣→海 is skipped because 四縣 is missing in 海陸.
        let report = sync(&handle, &[1, 2], false, &readings).unwrap();
        assert_eq!(report.added_associations, 1);
        assert_eq!(report.skipped_missing, 1);

        let hailu = handle.stores_for_lect(2).unwrap();
        let rows = hailu.association.all_rows().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].pair.previous, "海");
        assert_eq!(rows[0].pair.previous_tl, "hói");
        assert_eq!(rows[0].pair.next, "行");
        assert_eq!(rows[0].pair.next_tl, "hàng");
        assert_eq!(rows[0].count, 1);

        // Copied association in 海陸 does not echo into 大埔 when syncing 2 → 3.
        let echo = sync(&handle, &[2, 3], false, &readings).unwrap();
        assert_eq!(echo.added_associations, 0);
        let dapu = handle.stores_for_lect(3).unwrap();
        assert!(dapu.association.all_rows().unwrap().is_empty());

        // Wiping 海陸 does not block the pair: re-syncing from 四縣 brings it back.
        hailu.association.delete_all().unwrap();
        assert!(hailu.association.all_rows().unwrap().is_empty());
        let resync = sync(&handle, &[1, 2], false, &readings).unwrap();
        assert_eq!(resync.added_associations, 1);
        assert_eq!(hailu.association.all_rows().unwrap().len(), 1);

        // Picking the association in 海陸 claims it as the user's own, so 2 → 3 now offers it.
        hailu.association.record(&[AssociationPair {
            previous: "海".into(),
            previous_tl: "hói".into(),
            next: "行".into(),
            next_tl: "hàng".into(),
        }]);
        assert!(hailu.association.copied_pairs().unwrap().is_empty());
        let onward = sync(&handle, &[2, 3], false, &readings).unwrap();
        assert_eq!(onward.added_associations, 1);
        assert_eq!(dapu.association.all_rows().unwrap().len(), 1);
    }
}
