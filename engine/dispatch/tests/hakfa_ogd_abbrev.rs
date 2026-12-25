//! Hakfa fork: zero-initial abbreviation (`ogd` → 愛記得 `oi gi-dèd`) end to end
//! against the production dictionary and real SQLite stores in a temporary
//! directory. Verifies that a vowel-initial phrase learned through piecewise
//! commits (and via the custom dictionary) surfaces when typing `ogd` even
//! though `og` is itself a valid syllable. Its own process (the engine handles
//! are process-wide). Skips when `assets/dictionaries/` is not built.
#![cfg(feature = "user-data")]

mod common;

use std::time::{Duration, Instant};

use protos::engine::{
    composing_request, request, response, user_data_request, AppConfig, Append, CandidateMessage,
    CommitContinuous, CommitOutcome, CommitScript, ComposingRequest, ComposingResponse,
    DictionarySourceToggles, FetchAtPos, ResetUserData, SaveCustomEntry, SyllableSeparator,
};
use userdata::{JournalMode, UserDataPaths, UserDataStores};

fn sixian_config() -> AppConfig {
    AppConfig {
        input_mode: "tl".to_owned(),
        is_hanji_first: true,
        syllable_separator: SyllableSeparator::None as i32,
        lect: 1,
        ..AppConfig::default()
    }
}

fn sixian_toggles() -> DictionarySourceToggles {
    DictionarySourceToggles {
        kautian: true,
        taigitv: true,
        kungge: true,
        lect: 1,
        ..DictionarySourceToggles::default()
    }
}

fn send_composing(
    config: &AppConfig,
    generation: u64,
    method: composing_request::Method,
) -> ComposingResponse {
    match common::roundtrip(
        config.clone(),
        generation,
        request::Payload::Composing(ComposingRequest {
            method: Some(method),
        }),
    )
    .payload
    {
        Some(response::Payload::Composing(composing)) => composing,
        other => panic!("expected composing payload, got {other:?}"),
    }
}

fn type_and_fetch(config: &AppConfig, generation: u64, raw: &str) -> Vec<CandidateMessage> {
    for ch in raw.chars() {
        send_composing(
            config,
            generation,
            composing_request::Method::Append(Append {
                char: ch.to_string(),
            }),
        );
    }
    fetch_candidates(config, generation)
}

fn fetch_candidates(config: &AppConfig, generation: u64) -> Vec<CandidateMessage> {
    send_composing(
        config,
        generation,
        composing_request::Method::FetchAtPos(FetchAtPos {
            toggles: Some(sixian_toggles()),
            ..FetchAtPos::default()
        }),
    )
    .continuous
    .expect("continuous candidates")
    .candidates
}

fn commit_candidate(
    config: &AppConfig,
    generation: u64,
    candidate: &CandidateMessage,
) -> ComposingResponse {
    send_composing(
        config,
        generation,
        composing_request::Method::CommitContinuous(CommitContinuous {
            script: CommitScript::Lead as i32,
            roman: candidate.roman.clone(),
            canonical_text: candidate.display_text.clone(),
            association_tl: candidate.canonical_tl.clone(),
            hanji: candidate.hanji.clone(),
            consumed_bytes: candidate.consumed_span_end,
            syllable_count: candidate.syllable_count,
        }),
    )
}

fn eventually(mut predicate: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if predicate() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

#[test]
fn ogd_surfaces_learned_and_custom_zero_initial_phrase_in_isolated_tempdir() {
    if !common::production_lexicon_ready() {
        eprintln!("skip: no production dictionary");
        return;
    }

    let directory = tempfile::tempdir().expect("temp user-data directory");
    common::open_user_data(directory.path());
    let reader = UserDataStores::at(
        UserDataPaths::in_directory(directory.path()),
        JournalMode::Delete,
    );
    reader.open_blocking();

    let config = sixian_config();

    // 1. Dictionary zero-initial abbreviations work out of the box.
    for (abbrev, expected_hanji) in [("ox", "愛心"), ("ii", "醫院"), ("abt", "暗晡頭")] {
        let cands = type_and_fetch(&config, 10, abbrev);
        assert!(
            cands
                .iter()
                .any(|c| c.hanji.as_deref() == Some(expected_hanji)
                    && c.consumed_span_end as usize == abbrev.len()),
            "zero-initial dictionary abbrev {abbrev:?} should surface {expected_hanji}: {cands:?}"
        );
        send_composing(
            &config,
            10,
            composing_request::Method::Reset(protos::engine::Reset {}),
        );
    }

    // 2. Before learning, `ogd` only matches the `og` syllable prefix and does not
    //    offer 愛記得 (which is not a dictionary headword).
    let before = type_and_fetch(&config, 20, "ogd");
    assert!(
        before
            .iter()
            .any(|c| c.consumed_span_end == 2 && c.hanji.is_some()),
        "`og` is a valid syllable prefix in `ogd`: {before:?}"
    );
    assert!(
        !before.iter().any(|c| c.hanji.as_deref() == Some("愛記得")),
        "unlearned 愛記得 must not appear under `ogd`: {before:?}"
    );

    // 3. Compose `oigided` and pick `愛` then `記得` to teach 愛記得 (`oi gi-dèd`).
    let step1 = type_and_fetch(&config, 30, "oigided");
    let oi = step1
        .iter()
        .find(|c| c.hanji.as_deref() == Some("愛") && c.consumed_span_end == 2)
        .unwrap_or_else(|| panic!("愛 spanning `oi` in {step1:?}"))
        .clone();
    let nailed = commit_candidate(&config, 30, &oi);
    assert_eq!(
        nailed.commit.as_ref().map(|c| c.outcome),
        Some(CommitOutcome::Nailed as i32)
    );

    let step2 = fetch_candidates(&config, 30);
    let gided = step2
        .iter()
        .find(|c| c.hanji.as_deref() == Some("記得") && c.consumed_span_end == 5)
        .unwrap_or_else(|| panic!("記得 spanning `gided` in {step2:?}"))
        .clone();
    let finalized = commit_candidate(&config, 30, &gided);
    assert_eq!(
        finalized.commit.as_ref().map(|c| c.outcome),
        Some(CommitOutcome::Finalized as i32)
    );

    assert!(
        eventually(|| reader.learned_phrases.all_rows().is_some_and(|rows| {
            rows.iter()
                .any(|row| row.hanji == "愛記得" && row.canonical_tl == "oi gi-dèd")
        })),
        "learned_phrases should record 愛記得 (oi gi-dèd): {:?}",
        reader.learned_phrases.all_rows()
    );

    // 4. Typing `ogd` now surfaces the learned phrase 愛記得 covering the full 3-byte span.
    let after_learn = type_and_fetch(&config, 40, "ogd");
    let learned_hit = after_learn
        .iter()
        .find(|c| c.hanji.as_deref() == Some("愛記得"))
        .unwrap_or_else(|| panic!("learned 愛記得 missing under `ogd`: {after_learn:?}"));
    assert_eq!(learned_hit.consumed_span_end, 3);
    assert_eq!(learned_hit.canonical_tl, "oi gi-dèd");
    let hanji_rank = after_learn
        .iter()
        .filter(|c| c.hanji.is_some())
        .position(|c| c.hanji.as_deref() == Some("愛記得"));
    assert_eq!(
        hanji_rank,
        Some(0),
        "learned whole-buffer abbrev 愛記得 should outrank `og`-only prefix rows: {after_learn:?}"
    );

    // 5. Clear learned phrases and verify the custom dictionary path also answers `ogd`.
    common::user_data(user_data_request::Method::Reset(ResetUserData {
        learned_phrases: true,
        frequency: true,
        association: true,
        ..ResetUserData::default()
    }));
    let cleared = type_and_fetch(&config, 50, "ogd");
    assert!(
        !cleared.iter().any(|c| c.hanji.as_deref() == Some("愛記得")),
        "愛記得 should disappear after clearing learned phrases: {cleared:?}"
    );

    common::user_data(user_data_request::Method::SaveCustomEntry(
        SaveCustomEntry {
            id: None,
            roman: "oi gi-dèd".to_owned(),
            hanji: "愛記得".to_owned(),
            lect: 1,
        },
    ));
    let after_custom = type_and_fetch(&config, 60, "ogd");
    let custom_hit = after_custom
        .iter()
        .find(|c| c.hanji.as_deref() == Some("愛記得"))
        .unwrap_or_else(|| panic!("custom 愛記得 missing under `ogd`: {after_custom:?}"));
    assert_eq!(custom_hit.consumed_span_end, 3);
}
