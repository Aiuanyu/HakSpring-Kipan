//! Automated regression tests over `tests/data/golden_corpus.json` against the
//! shipped production dictionary (`assets/dictionaries`).
//!
//! Runs purely in memory without opening any user-data SQLite database, so it
//! never reads or writes anything outside the repository.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use serde::Deserialize;
use taigi_desktop_core::dictionary_artifacts::DictionaryArtifacts;
use taigi_desktop_core::engine;
use taigi_desktop_core::settings::{
    CandidateDisplayMode, DictionarySourceToggles, EngineSettings, Lect, SettingChoice,
    SyllableSeparator,
};

#[derive(Debug, Deserialize)]
struct GoldenCase {
    id: String,
    category: String,
    input: String,
    expected_hanji: String,
    expected_roman: String,
    #[serde(default)]
    lect: Option<String>,
}

fn corpus_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/golden_corpus.json")
}

fn dictionaries_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../assets/dictionaries")
}

fn load_corpus() -> Vec<GoldenCase> {
    let raw = std::fs::read_to_string(corpus_path()).expect("golden_corpus.json readable");
    serde_json::from_str(&raw).expect("golden_corpus.json valid JSON")
}

fn engine_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    static INSTALLED: OnceLock<engine::LexiconInstallStats> = OnceLock::new();
    let guard = LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    INSTALLED.get_or_init(|| {
        let artifacts =
            DictionaryArtifacts::locate(&dictionaries_dir()).expect("repo dictionaries present");
        let stats = engine::lexicon_install(&artifacts, 1).expect("lexicon installs");
        assert!(stats.dictionary_record_count > 20_000, "{stats:?}");
        stats
    });
    guard
}

fn fresh_generation() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(9000);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn is_personal_case(case: &GoldenCase) -> bool {
    case.category == "custom_word" || case.category == "personal_name"
}

fn strip_roman_to_ascii(roman: &str) -> String {
    let mut out = String::new();
    for ch in roman.chars() {
        let base = match ch {
            'á' | 'à' | 'ǎ' | 'â' | 'ā' | 'Á' | 'À' | 'Ǎ' | 'Â' | 'Ā' => Some('a'),
            'é' | 'è' | 'ě' | 'ê' | 'ē' | 'É' | 'È' | 'Ě' | 'Ê' | 'Ē' => Some('e'),
            'í' | 'ì' | 'ǐ' | 'î' | 'ī' | 'Í' | 'Ì' | 'Ǐ' | 'Î' | 'Ī' => Some('i'),
            'ó' | 'ò' | 'ǒ' | 'ô' | 'ō' | 'Ó' | 'Ò' | 'Ǒ' | 'Ô' | 'Ō' => Some('o'),
            'ú' | 'ù' | 'ǔ' | 'û' | 'ū' | 'Ú' | 'Ù' | 'Ǔ' | 'Û' | 'Ū' => Some('u'),
            'ḿ' | 'm' if ch == 'ḿ' => Some('m'),
            'ń' | 'ǹ' | 'ň' | 'Ň' => Some('n'),
            c if c.is_ascii_alphabetic() => Some(c.to_ascii_lowercase()),
            _ => None,
        };
        if let Some(letter) = base {
            out.push(letter);
        }
    }
    out
}

#[test]
fn golden_corpus_schema_and_six_lect_coverage() {
    let cases = load_corpus();
    assert!(
        cases.len() >= 80,
        "expected expanded corpus with >= 80 cases, got {}",
        cases.len()
    );

    let mut seen_ids = HashSet::new();
    let mut lect_counts: BTreeMap<&str, usize> = BTreeMap::new();

    for case in &cases {
        assert!(
            seen_ids.insert(case.id.as_str()),
            "duplicate golden case id: {}",
            case.id
        );
        assert!(
            !case.input.is_empty() && case.input.chars().all(|c| c.is_ascii_lowercase()),
            "{}: input must be non-empty lowercase ASCII letters, got {:?}",
            case.id,
            case.input
        );
        assert!(
            !case.expected_hanji.is_empty(),
            "{}: expected_hanji empty",
            case.id
        );
        assert!(
            !case.expected_roman.is_empty(),
            "{}: expected_roman empty",
            case.id
        );

        let lect = match case.lect.as_deref() {
            Some(raw) => {
                Lect::from_raw(raw).unwrap_or_else(|| panic!("{}: unknown lect {raw:?}", case.id))
            }
            None => Lect::DEFAULT,
        };
        *lect_counts.entry(lect.raw()).or_insert(0) += 1;

        if case.id.starts_with("b2_") {
            let derived = strip_roman_to_ascii(&case.expected_roman);
            assert_eq!(
                case.input, derived,
                "{}: input must match toneless expected_roman",
                case.id
            );
        }
    }

    // All six lects in 四南海大平安 order must have representative cases.
    for lect in Lect::ALL {
        let count = lect_counts.get(lect.raw()).copied().unwrap_or(0);
        assert!(
            count >= 5,
            "lect {} ({}) needs at least 5 golden cases, found {count}",
            lect.display_name(),
            lect.raw()
        );
    }
}

#[test]
fn golden_corpus_pure_lexicon_and_batch2_multi_lect_regression() {
    let _engine = engine_lock();
    let cases = load_corpus();

    let base_settings = EngineSettings {
        is_hanji_first: true,
        candidate_display_mode: CandidateDisplayMode::SideBySide,
        syllable_separator: SyllableSeparator::None,
        is_literal_roman_candidate_enabled: false,
        ..EngineSettings::default()
    };

    let mut pure_total = 0usize;
    let mut pure_exact = 0usize;
    let mut batch2_total = 0usize;
    let mut batch2_exact = 0usize;
    let mut batch2_exact_by_lect: BTreeMap<&str, usize> = BTreeMap::new();

    for case in cases.iter().filter(|c| !is_personal_case(c)) {
        let lect = case
            .lect
            .as_deref()
            .and_then(Lect::from_raw)
            .unwrap_or(Lect::DEFAULT);
        let settings = EngineSettings {
            dictionary_sources: DictionarySourceToggles {
                lect,
                ..base_settings.dictionary_sources.clone()
            },
            ..base_settings.clone()
        };

        let generation = fresh_generation();
        for ch in case.input.chars() {
            engine::append(&ch.to_string(), &settings, generation).expect("append succeeds");
        }
        let cands = engine::fetch_at_pos(&settings, generation, 0)
            .expect("fetch succeeds")
            .candidates
            .expect("continuous candidates");
        engine::reset(generation);

        assert!(
            !cands.is_empty(),
            "{}: engine returned no candidates for {:?}",
            case.id,
            case.input
        );

        let actual_hanji = cands[0].hanji.as_deref().unwrap_or("");
        let exact = actual_hanji == case.expected_hanji;

        pure_total += 1;
        if exact {
            pure_exact += 1;
        }
        if case.id.starts_with("b2_") {
            batch2_total += 1;
            if exact {
                batch2_exact += 1;
                *batch2_exact_by_lect.entry(lect.raw()).or_insert(0) += 1;
            }
        }
    }

    assert_eq!(batch2_total, 30, "batch 2 has 30 six-lect cases");
    assert!(
        batch2_exact >= 26,
        "batch 2 exact sentence matches regressed: {batch2_exact}/{batch2_total}"
    );
    for lect in Lect::ALL {
        let hits = batch2_exact_by_lect.get(lect.raw()).copied().unwrap_or(0);
        assert!(
            hits >= 3,
            "lect {} ({}) batch 2 exact matches regressed: {hits}/5",
            lect.display_name(),
            lect.raw()
        );
    }
    // Pure lexicon (no user-data SQLite): 26/45 original + 26/30 batch 2 = 52/75.
    assert!(
        pure_exact >= 52,
        "overall pure-lexicon exact matches regressed: {pure_exact}/{pure_total}"
    );
}
