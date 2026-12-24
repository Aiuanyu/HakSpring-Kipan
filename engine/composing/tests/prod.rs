//! Integration tests over a pipeline-built lexicon, installed once per process —
//! never next to a hermetic fixture install. Hakfa fork: the shipped lexicon is
//! Hakfa, so these Taigi suites type against the Taigi fixture
//! (`common::taigi_lexicon_ready`); the shipped one is covered by `hakfa_prod.rs`.
//! The `#[ignore]`d dev harnesses still read `assets/dictionaries/`.

mod common;

mod candidate_dump;
mod continuous_context_rerank;
mod cross_mode_parity;
mod one_syllable_segment_prod;
mod tps_glyph_alias;
mod tps_hanji_conversion_prod;
mod walker_fixed_inputs_prod;
mod walker_gold;
