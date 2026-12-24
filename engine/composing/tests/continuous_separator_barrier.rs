//! Barrier correctness for `'`, `+`, `=` syllable-split markers with three
//! or more segments. Regression suite for the coordinate-mapping bug in
//! `shadow::separator_layers` where the barrier position `b` from the
//! stripped shadow was used as an index into the pre-stripping map,
//! shifting barriers left by the number of previously-stripped markers.

use composing::api::Engine;
use composing::requests;
use protos::engine::composing_request::Method;
use protos::engine::{
    AppConfig, CommitContinuous, CommitScript, ComposingResponse, FetchAtPos, Start,
    SyllableSeparator,
};

use crate::common::{
    build_dictionary_fst, build_tkdb_v4, commit_text, config, empty_association_bin,
    install_lexicon, req, Fetch, Row,
};
use test_support::{engine_install_lock, write_fst_set, write_temp};

fn hakfa_rows() -> Vec<Row> {
    vec![
        Row {
            toneless_key: "ngid",
            hanji: "日",
            tl: "ngìd",
            syll: 1,
            freq: 5000,
        },
        Row {
            toneless_key: "xin",
            hanji: "新",
            tl: "xīn",
            syll: 1,
            freq: 5000,
        },
        Row {
            toneless_key: "xin",
            hanji: "先",
            tl: "xīn",
            syll: 1,
            freq: 4000,
        },
        Row {
            toneless_key: "ngiad",
            hanji: "月",
            tl: "ngiàd",
            syll: 1,
            freq: 5000,
        },
        Row {
            toneless_key: "i",
            hanji: "異",
            tl: "ì",
            syll: 1,
            freq: 3000,
        },
        Row {
            toneless_key: "xi",
            hanji: "細",
            tl: "xì",
            syll: 1,
            freq: 2000,
        },
        Row {
            toneless_key: "ngi",
            hanji: "你",
            tl: "ngì",
            syll: 1,
            freq: 2000,
        },
        Row {
            toneless_key: "a",
            hanji: "仔",
            tl: "à",
            syll: 1,
            freq: 2000,
        },
        Row {
            toneless_key: "di",
            hanji: "在",
            tl: "dì",
            syll: 1,
            freq: 2000,
        },
        Row {
            toneless_key: "n",
            hanji: "恩",
            tl: "ǹ",
            syll: 1,
            freq: 1000,
        },
    ]
}

fn build_hakfa_syllables_fst() -> std::path::PathBuf {
    let keys: Vec<Vec<u8>> = [
        "tl:ngid4",
        "tl:ngid",
        "tl:xin1",
        "tl:xin",
        "tl:ngiad4",
        "tl:ngiad",
        "tl:i4",
        "tl:i",
        "tl:xi4",
        "tl:xi",
        "tl:ngi4",
        "tl:ngi",
        "tl:a4",
        "tl:a",
        "tl:di4",
        "tl:di",
        "tl:n4",
        "tl:n",
    ]
    .iter()
    .map(|s| s.as_bytes().to_vec())
    .collect();
    write_fst_set("syllables.fst", keys)
}

fn install() {
    let rows = hakfa_rows();
    let dict_path = write_temp("dictionary.bin", &build_tkdb_v4(&rows));
    let fst_path = build_dictionary_fst(&rows);
    let association_path = write_temp("association.bin", &empty_association_bin());
    let syllables_path = build_hakfa_syllables_fst();
    install_lexicon(&fst_path, &dict_path, &association_path, &syllables_path);
}

fn fetch_first_hanji(raw: &str, cfg: &AppConfig) -> Option<(String, u32)> {
    let mut engine = Engine::new();
    requests::handle(
        &req(Method::Start(Start { text: raw.into() })),
        &mut engine,
        cfg,
    )
    .expect("Start");
    let resp = requests::handle(
        &req(Method::FetchAtPos(FetchAtPos::default())),
        &mut engine,
        cfg,
    )
    .expect("FetchAtPos");
    resp.continuous.and_then(|c| {
        c.candidates
            .into_iter()
            .find(|cand| cand.hanji.is_some() && cand.consumed_span_end == raw.len() as u32)
            .map(|cand| (cand.hanji.unwrap(), cand.syllable_count))
    })
}

fn both_scripts_cfg() -> AppConfig {
    AppConfig {
        is_hanji_first: true,
        output_both_scripts: true,
        syllable_separator: SyllableSeparator::None as i32,
        annotation_template_hanji_first: protos::engine::AnnotationTemplate::Square as i32,
        ..config("tl")
    }
}

fn started(raw: &str, cfg: &AppConfig) -> Engine {
    let mut engine = Engine::new();
    requests::handle(
        &req(Method::Start(Start { text: raw.into() })),
        &mut engine,
        cfg,
    )
    .expect("Start");
    engine
}

fn single(engine: &mut Engine, cfg: &AppConfig, hanji: &str) -> protos::engine::CandidateMessage {
    let resp = requests::handle(&req(Method::FetchAtPos(FetchAtPos::default())), engine, cfg)
        .expect("FetchAtPos");
    let cands = resp.continuous.expect("continuous").candidates;
    cands
        .iter()
        .find(|c| c.hanji.as_deref() == Some(hanji) && c.syllable_count == 1)
        .cloned()
        .unwrap_or_else(|| panic!("no single {hanji}; got {cands:?}"))
}

fn pick_lead(engine: &mut Engine, cfg: &AppConfig, hanji: &str) -> ComposingResponse {
    let c = single(engine, cfg, hanji);
    requests::handle(
        &req(Method::CommitContinuous(CommitContinuous {
            script: CommitScript::Lead as i32,
            roman: c.roman.clone(),
            canonical_text: c.display_text.clone(),
            association_tl: c.canonical_tl.clone(),
            hanji: c.hanji.clone(),
            consumed_bytes: c.consumed_span_end,
            syllable_count: c.syllable_count,
        })),
        engine,
        cfg,
    )
    .expect("CommitContinuous")
}

// ---- Barrier correctness: `=` -------------------------------------------------

#[test]
fn three_segments_joined_by_equals_segments_correctly() {
    let _lock = engine_install_lock();
    install();
    let cfg = config("tl");
    let result = fetch_first_hanji("ngid=xin=ngiad", &cfg);
    assert_eq!(
        result,
        Some(("日新月".into(), 3)),
        "three segments joined by = must produce a 3-syllable candidate, \
         not 4+ syllables from mis-split barriers"
    );
}

#[test]
fn four_segments_joined_by_equals_segments_correctly() {
    let _lock = engine_install_lock();
    install();
    let cfg = config("tl");
    let result = fetch_first_hanji("ngid=xin=ngiad=i", &cfg);
    assert_eq!(
        result,
        Some(("日新月異".into(), 4)),
        "four segments joined by = must produce a 4-syllable candidate"
    );
}

#[test]
fn four_segments_both_scripts_pick_and_commit() {
    let _lock = engine_install_lock();
    install();
    let cfg = both_scripts_cfg();
    let mut engine = started("ngid=xin=ngiad=i", &cfg);

    pick_lead(&mut engine, &cfg, "日");
    pick_lead(&mut engine, &cfg, "新");
    pick_lead(&mut engine, &cfg, "月");
    let fin = pick_lead(&mut engine, &cfg, "異");

    let text = commit_text(&fin).expect("final commit text");
    assert_eq!(
        text, "日新月異 [ngìd-xīn-ngiàd-ì]",
        "both-scripts commit of 4 segments joined by ="
    );
}

// ---- Barrier correctness: `+` -------------------------------------------------

#[test]
fn three_segments_joined_by_plus_segments_correctly() {
    let _lock = engine_install_lock();
    install();
    let cfg = config("tl");
    let result = fetch_first_hanji("ngid+xin+ngiad", &cfg);
    assert_eq!(
        result,
        Some(("日新月".into(), 3)),
        "three segments joined by + must produce a 3-syllable candidate"
    );
}

#[test]
fn four_segments_joined_by_plus_segments_correctly() {
    let _lock = engine_install_lock();
    install();
    let cfg = config("tl");
    let result = fetch_first_hanji("ngid+xin+ngiad+i", &cfg);
    assert_eq!(
        result,
        Some(("日新月異".into(), 4)),
        "four segments joined by + must produce a 4-syllable candidate"
    );
}

// ---- Mixed separators ----------------------------------------------------------

#[test]
fn mixed_equals_plus_apostrophe_segments_correctly() {
    let _lock = engine_install_lock();
    install();
    let cfg = config("tl");
    let result = fetch_first_hanji("ngid=xin+ngiad'i", &cfg);
    assert_eq!(
        result,
        Some(("日新月異".into(), 4)),
        "mixed =/+/' must produce a 4-syllable candidate"
    );
}

// ---- 2-segment still correct ---------------------------------------------------

#[test]
fn two_segments_joined_by_equals_still_correct() {
    let _lock = engine_install_lock();
    install();
    let cfg = config("tl");
    let result = fetch_first_hanji("ngid=xin", &cfg);
    assert_eq!(
        result,
        Some(("日新".into(), 2)),
        "two segments joined by = must still work correctly"
    );
}

// ---- `-` and no separator unchanged -------------------------------------------

#[test]
fn hyphen_separator_unchanged() {
    let _lock = engine_install_lock();
    install();
    let cfg = config("tl");
    let result = fetch_first_hanji("ngid-xin-ngiad-i", &cfg);
    assert_eq!(
        result,
        Some(("日新月異".into(), 4)),
        "hyphen separator must still produce 4-syllable candidate"
    );
}

#[test]
fn no_separator_unchanged() {
    let _lock = engine_install_lock();
    install();
    let cfg = config("tl");
    let result = fetch_first_hanji("ngidxinngiadi", &cfg);
    assert_eq!(
        result,
        Some(("日新月異".into(), 4)),
        "no separator must still produce 4-syllable candidate"
    );
}

// ---- Learned phrase: learn then recall -----------------------------------------

#[test]
fn four_segments_equals_learns_and_recalls() {
    use crate::common::fetch_hanji;
    use composing::{CommitScript as CS, Intent};
    use lexicon::LearnedEntry;

    let _lock = engine_install_lock();
    install();
    let cfg = both_scripts_cfg();
    let mut engine = started("ngid=xin=ngiad=i", &cfg);

    // Pick all four segments via apply_learning to capture the learned entry.
    for hanji in ["日", "新", "月"] {
        let c = single(&mut engine, &cfg, hanji);
        engine.apply_learning(
            Intent::CommitContinuous {
                canonical_text: c.display_text.clone(),
                association_tl: c.canonical_tl.clone(),
                hanji: c.hanji.clone(),
                consumed_bytes: c.consumed_span_end as usize,
                syllable_count: c.syllable_count as u8,
                script: Some(CS::Lead),
                roman: c.roman.clone(),
            },
            &cfg,
        );
    }
    let c = single(&mut engine, &cfg, "異");
    let applied = engine.apply_learning(
        Intent::CommitContinuous {
            canonical_text: c.display_text.clone(),
            association_tl: c.canonical_tl.clone(),
            hanji: c.hanji.clone(),
            consumed_bytes: c.consumed_span_end as usize,
            syllable_count: c.syllable_count as u8,
            script: Some(CS::Lead),
            roman: c.roman.clone(),
        },
        &cfg,
    );

    let entry = applied.learned.expect("final commit must learn a phrase");
    assert_eq!(entry.hanji, "日新月異");

    // Recall: feed the learned entry and check it appears as a candidate.
    let recall_fetch = Fetch {
        learned: vec![LearnedEntry {
            hanji: entry.hanji.clone(),
            canonical_tl: entry.canonical_tl.clone(),
        }],
        ..Default::default()
    };
    let hanji = fetch_hanji("ngidxinngiadi", "tl", recall_fetch);
    assert!(
        hanji.contains(&"日新月異".to_string()),
        "learned phrase 日新月異 must appear in candidates when recalled; got {hanji:?}"
    );
}
