//! The process-wide half of the tester: the one engine, the repository's
//! dictionaries, the user's stores in a throwaway directory, and what the
//! engine says went wrong.
//!
//! Nothing here reads or writes the user's own data: the settings live in
//! memory, and the stores open under `CARGO_TARGET_TMPDIR` (inside `target/`).

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use prost::Message;
use protos::engine::{
    request, user_data_request, ErrorCode, LearningRecord, LearningRecordKind, LearningRecordOrder,
    ListLearningRecords, Request, ResetUserData, Response, UserDataRequest,
};
use taigi_desktop_core::dictionary_artifacts::DictionaryArtifacts;
use taigi_desktop_core::engine::{self, user_data};
use taigi_desktop_core::platform::DesktopPlatform;

const DIRECTORY_PREFIX: &str = "typing-fuzz-";
const LOCK_FILE: &str = "in-use.lock";

/// The engine is one per process, so one rig types at a time.
pub fn engine_lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    static OPENED: OnceLock<()> = OnceLock::new();
    let guard = LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    OPENED.get_or_init(|| {
        log::set_logger(&EngineErrors).expect("the only logger of this test binary");
        log::set_max_level(log::LevelFilter::Error);
        std::panic::set_hook(Box::new(|panic| {
            if IS_TYPING.load(Ordering::Relaxed) {
                report(format!("panic: {panic}"));
            } else {
                // A failed assertion of a test's own.
                eprintln!("{panic}");
            }
        }));
        let dictionaries =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/dictionaries");
        let artifacts = DictionaryArtifacts::locate(&dictionaries).expect("repo dictionaries");
        engine::lexicon_install(&artifacts, 1).expect("lexicon installs");
        // Windows' and Linux's journal (WAL), not the Mac's: under a rollback
        // journal a read that meets a commit gives up after 20 ms and that key
        // ranks without learned data, by design
        // (`engine/userdata/src/database.rs`, `reader_busy_timeout`). On a slow
        // disk that is an error a replay does not bring back.
        assert!(
            user_data::open(&fresh_directory(), DesktopPlatform::Linux),
            "the user's stores open in the sandbox"
        );
    });
    guard
}

/// A directory of this run's own. The engine keeps its files open until the
/// process ends, so a run cannot remove its directory: it holds a lock in it,
/// and removes the ones whose lock nobody holds any more.
fn fresh_directory() -> PathBuf {
    static LOCK: OnceLock<File> = OnceLock::new();
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"));
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let is_ours = entry
            .file_name()
            .to_string_lossy()
            .starts_with(DIRECTORY_PREFIX);
        // One without the file is a run just starting.
        let is_left =
            File::open(entry.path().join(LOCK_FILE)).is_ok_and(|file| file.try_lock().is_ok());
        if is_ours && is_left {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    let directory = tempfile::Builder::new()
        .prefix(DIRECTORY_PREFIX)
        .tempdir_in(root)
        .expect("a sandbox directory")
        .keep();
    // Locked before it has the name the others look for.
    let unnamed = directory.join("lock.new");
    let lock = File::create(&unnamed).expect("a lock file");
    lock.lock().expect("the lock");
    std::fs::rename(&unnamed, directory.join(LOCK_FILE)).expect("the lock's name");
    LOCK.set(lock).expect("one sandbox a process");
    directory
}

/// Empties what `lects` learned, so every sequence starts as a fresh install
/// and a failure depends on its own keys alone. Asked of the engine directly:
/// `user_data::clear_learning_records` names no lect.
pub fn forget_everything_learned(lects: &[u32]) {
    for lect in lects {
        user_data_page(user_data_request::Method::Reset(ResetUserData {
            frequency: true,
            association: true,
            learned_phrases: true,
            custom_dictionary: true,
            lect: *lect,
        }));
    }
}

/// Waits until what a pick taught `lect` is on file. The engine learns on a
/// worker thread; a tester that types faster than a person would otherwise
/// find a word learned in one run and not yet in the next.
pub fn settle_learning(lect: u32) {
    for kind in [
        LearningRecordKind::Frequency,
        LearningRecordKind::LearnedPhrase,
    ] {
        user_data_page(user_data_request::Method::ListLearningRecords(
            ListLearningRecords {
                kind: kind as i32,
                filter: String::new(),
                limit: 1,
                offset: 0,
                order: LearningRecordOrder::default() as i32,
                lect,
            },
        ));
    }
}

/// What is on file of `kind`, under the lect a fresh install types.
pub fn records(kind: LearningRecordKind) -> Vec<LearningRecord> {
    user_data::list_learning_page(kind, LearningRecordOrder::default(), "", 0, 50)
        .expect("the learning records page")
        .rows
}

fn user_data_page(method: user_data_request::Method) {
    let request = Request {
        id: 1,
        payload: Some(request::Payload::UserData(UserDataRequest {
            method: Some(method),
        })),
        ..Request::default()
    };
    let answer = dispatch::process_request(&request.encode_to_vec());
    let answer = Response::decode(answer.as_slice()).expect("the engine answers a Response");
    assert_eq!(answer.error, ErrorCode::Ok as i32, "user data request");
}

/// Whether a sequence is being typed: a panic then is a finding.
pub static IS_TYPING: AtomicBool = AtomicBool::new(false);

static REPORTED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn report(line: String) {
    REPORTED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(line);
}

/// What the engine logged as an error, and every panic (the FFI envelope
/// catches those), since the last call.
pub fn take_reported_errors() -> Vec<String> {
    std::mem::take(
        &mut *REPORTED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    )
}

/// A round trip that failed leaves the composition as it was and says so only
/// in the log (`engine::bridge::record_failure`): without this the tester
/// would take a crashed engine for one that had nothing to do.
struct EngineErrors;

impl log::Log for EngineErrors {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() == log::Level::Error
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            report(record.args().to_string());
        }
    }

    fn flush(&self) {}
}
