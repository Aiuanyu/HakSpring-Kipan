//! The engine lock and the two dictionaries these suites type against.
//!
//! Upstream's tests type Taigi words, which Kipan's shipped dictionary does not
//! hold: they run on a small Taigi fixture, so what they pin about the key path
//! stays pinned. The `hakfa_*` tests run on the dictionary Kipan ships.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use taigi_desktop_core::dictionary_artifacts::DictionaryArtifacts;
use taigi_desktop_core::engine;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dictionary {
    /// `desktop/fixtures/taigi-dictionaries`, built by
    /// `dictionary/tools/build_taigi_fixture.py`.
    TaigiFixture,
    /// `assets/dictionaries`, the files the installers ship.
    Shipped,
}

impl Dictionary {
    fn directory(self) -> PathBuf {
        let from_crate = match self {
            Self::TaigiFixture => "../../fixtures/taigi-dictionaries",
            Self::Shipped => "../../../assets/dictionaries",
        };
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(from_crate)
    }
}

/// The engine is one per process: a test holds this lock for as long as it
/// composes. The value is the dictionary the engine has open.
static ENGINE: Mutex<Option<Dictionary>> = Mutex::new(None);

pub type EngineGuard = MutexGuard<'static, Option<Dictionary>>;

/// The engine over the Taigi fixture.
pub fn engine_lock() -> EngineGuard {
    engine_over(Dictionary::TaigiFixture)
}

/// The engine over the dictionary Kipan ships.
pub fn hakfa_engine_lock() -> EngineGuard {
    engine_over(Dictionary::Shipped)
}

fn engine_over(dictionary: Dictionary) -> EngineGuard {
    let mut open = ENGINE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if *open != Some(dictionary) {
        let artifacts =
            DictionaryArtifacts::locate(&dictionary.directory()).expect("dictionaries present");
        let stats = engine::lexicon_install(&artifacts, 1).expect("lexicon installs");
        if dictionary == Dictionary::Shipped {
            assert!(stats.dictionary_record_count > 20_000, "{stats:?}");
        }
        *open = Some(dictionary);
    }
    open
}
