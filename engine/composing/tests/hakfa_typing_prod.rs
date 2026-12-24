//! Hakfa fork: what a user types every day, over the shipped lexicon with one
//! lect's filter: a common word leads its list in every lect, a typed tone keeps
//! only that tone, and dual-script annotation commits both scripts. The readings
//! are those of the MOE Hakfa dictionary and the certification word lists.

use composing::api::Engine;
use composing::{requests, Intent};
use protos::engine::composing_request::Method;
use protos::engine::{
    AnnotationTemplate, AppConfig, CommitContinuous, CommitScript, SyllableSeparator,
};

use crate::common::{commit_text, config_tl, fetch_cells, production_lexicon_ready, req, Fetch};

/// Lect codes (`docs/hakfa/lect.md`), in 四南海大平安 order.
const SIXIAN: u32 = 1;
const SOUTH_SIXIAN: u32 = 6;
const HAILU: u32 = 2;
const DAPU: u32 = 3;
const RAOPING: u32 = 4;
const ZHAOAN: u32 = 5;

/// A fresh install's filter for `lect` (wire bits 27-29): 教典, 認證, 補字典.
fn in_lect(lect: u32) -> Fetch {
    Fetch {
        enabled_sources_bitmask: (lect << 27) | 0x43,
        literal_roman_candidate_disabled: true,
        ..Fetch::default()
    }
}

/// `(hanji, canonical reading)` of each candidate, in display order.
fn words(lect: u32, raw: &str) -> Vec<(String, String)> {
    fetch_cells(&config_tl(), raw, in_lect(lect))
        .into_iter()
        .filter_map(|(hanji, _, _, canonical)| Some((hanji?, canonical)))
        .collect()
}

fn word(hanji: &str, reading: &str) -> (String, String) {
    (hanji.to_owned(), reading.to_owned())
}

#[test]
fn a_common_word_leads_its_list_in_every_lect() {
    if !production_lexicon_ready() {
        return;
    }
    let cases = [
        (SIXIAN, "ngai", "𠊎", "ngǎi"),
        (SIXIAN, "hagfa", "客話", "hàg-fa"),
        (SIXIAN, "anziise", "恁仔細", "àn-zìi-se"),
        (SIXIAN, "siidfan", "食飯", "siid-fan"),
        (SOUTH_SIXIAN, "siidfan", "食飯", "siid-fan"),
        (HAILU, "shidpon", "食飯", "shìd-pōn"),
        (DAPU, "shidpon", "食飯", "shìd-pòn"),
        (RAOPING, "shedpon", "食飯", "shed-pón"),
        (ZHAOAN, "shiedpon", "食飯", "shièd-pon"),
    ];
    for (lect, raw, hanji, reading) in cases {
        let listed = words(lect, raw);
        assert_eq!(
            listed.first(),
            Some(&word(hanji, reading)),
            "lect {lect} `{raw}`: {listed:?}"
        );
    }
}

// 打 is `dà` in 四縣 and `dá` in 海陸: the same key and the same digit answer
// differently, and the other tone's digit does not list the word.
#[test]
fn a_typed_tone_keeps_only_that_tone() {
    if !production_lexicon_ready() {
        return;
    }
    for (lect, tone, other_tone, reading) in
        [(SIXIAN, "da3", "da2", "dà"), (HAILU, "da2", "da3", "dá")]
    {
        let listed = words(lect, tone);
        assert_eq!(
            listed.first(),
            Some(&word("打", reading)),
            "lect {lect} `{tone}`: {listed:?}"
        );
        assert!(
            listed
                .iter()
                .all(|(_, listed_reading)| listed_reading == reading),
            "lect {lect} `{tone}`: {listed:?}"
        );
        let listed = words(lect, other_tone);
        assert!(
            listed.iter().all(|(hanji, _)| hanji != "打"),
            "lect {lect} `{other_tone}`: {listed:?}"
        );
    }
}

#[test]
fn dual_script_annotation_commits_the_word_with_its_reading() {
    if !production_lexicon_ready() {
        return;
    }
    for (is_hanji_first, committed) in [(true, "客話 [hàgfa]"), (false, "hàgfa [客話]")] {
        // The desktop defaults: square brackets, HagPinPlus without separators.
        let config = AppConfig {
            is_hanji_first,
            output_both_scripts: true,
            syllable_separator: SyllableSeparator::None as i32,
            annotation_template_hanji_first: AnnotationTemplate::Square as i32,
            annotation_template_roman_first: AnnotationTemplate::Square as i32,
            ..config_tl()
        };
        let mut engine = Engine::new();
        engine.apply(
            Intent::Start {
                text: "hagfa".to_owned(),
            },
            &config,
        );
        let picked = requests::apply(in_lect(SIXIAN).intent(), &mut engine, &config)
            .continuous
            .expect("a list")
            .candidates
            .into_iter()
            .find(|candidate| candidate.hanji.as_deref() == Some("客話"))
            .expect("客話 listed");
        let response = requests::handle(
            &req(Method::CommitContinuous(CommitContinuous {
                script: CommitScript::Lead as i32,
                roman: picked.roman,
                canonical_text: picked.display_text,
                association_tl: picked.canonical_tl,
                hanji: picked.hanji,
                consumed_bytes: picked.consumed_span_end,
                syllable_count: picked.syllable_count,
            })),
            &mut engine,
            &config,
        )
        .expect("CommitContinuous");
        assert_eq!(commit_text(&response).as_deref(), Some(committed));
    }
}
