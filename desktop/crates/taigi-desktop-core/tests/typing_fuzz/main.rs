//! The random typing tester: types words, picks, punctuation, Backspace and
//! setting changes at random into a simulated text field, over the real
//! engine and the real dictionaries, and checks after every key that the
//! document holds what the user is owed. How to run it, read a failure and
//! record a known bug: `docs/hakfa/typing-fuzz.md`.
//!
//! `KIPAN_FUZZ_CASES` / `KIPAN_FUZZ_SECONDS` size a run, `KIPAN_FUZZ_SEED`
//! repeats one, `KIPAN_FUZZ_FOCUS` keeps to one area, `KIPAN_FUZZ_STRICT=1`
//! fails on known issues too and `KIPAN_FUZZ_REPLAY='<script>'` types one script.

mod copy;
mod known_issues;
mod learning;
mod rig;
mod sandbox;
mod script;
mod surface;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use proptest::prelude::*;
use proptest::sample::select;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, RngAlgorithm, TestError, TestRng, TestRunner};
use taigi_desktop_core::keys::ToneInputScheme;
use taigi_desktop_core::settings::{InputMode, Lect, SettingChoice};

use known_issues::{known_issue, FIXED, KNOWN_ISSUES};
use rig::{invariant, Rig, Violation};
use script::{parse, render, Action, KeyPreset, Named, Setting, CUSTOM_WORDS};

/// A run of the short tester: the same sequences every time, so a red CI job
/// is about the change it ran on. Long runs draw their own seed.
const SHORT_RUN_SEED: u64 = 20_261_222;
const SHORT_RUN_CASES: u64 = 256;
/// A long run goes on past a failure; this many different ones end it.
const MAX_FAILURES: usize = 12;

// MARK: - What a person types

/// Syllables of the four lects that have most of the words, tones left off as
/// Kipan is typed: enough of them make words and learned phrases together.
const SYLLABLES: [&str; 30] = [
    "zu", "kian", "ngai", "ho", "toi", "van", "hag", "fa", "ngin", "gong", "mo", "siid", "fan",
    "loi", "hi", "tien", "gab", "voi", "se", "ngid", "sii", "siong", "kieu", "a", "m", "ng",
    "chhu", "thai", "zhung", "iong",
];
const MARKS: [char; 27] = [
    ',', '.', '?', '!', ';', ':', ')', ']', '\'', '}', '(', '[', '{', '<', '>', '/', '~', '@', '#',
    '$', '%', '^', '&', '*', '_', '+', '"',
];
const SYMBOLS: [char; 6] = ['，', '、', '」', '…', '·', '★'];

fn typed(text: &str) -> Vec<Action> {
    text.chars().map(Action::Char).collect()
}

fn usual_chunk() -> impl Strategy<Value = Vec<Action>> {
    let named = |keys: Vec<Named>| select(keys).prop_map(|key| vec![Action::Named(key)]);
    prop_oneof![
        24 => select(&SYLLABLES[..]).prop_map(typed),
        4 => (select(&SYLLABLES[..]), select(&SYLLABLES[..]))
            .prop_map(|(a, b)| typed(&format!("{a}-{b}"))),
        2 => select(&SYLLABLES[..]).prop_map(|word| {
            let mut letters = word.chars();
            let first = letters.next().map(|c| c.to_ascii_uppercase());
            typed(&first.into_iter().chain(letters).collect::<String>())
        }),
        2 => prop::char::range('a', 'z').prop_map(|c| vec![Action::Char(c)]),
        2 => select(vec!['-', '-', ' ', '0']).prop_map(|c| vec![Action::Char(c)]),
        2 => select(vec!['=', '+', '\'', '2', '3', '5', '6', '7'])
            .prop_map(|c| vec![Action::Ctrl(c)]),
        14 => prop::char::range('1', '4').prop_map(|c| vec![Action::Char(c)]),
        2 => prop::char::range('5', '9').prop_map(|c| vec![Action::Char(c)]),
        8 => select(vec![Action::Char(' '), Action::Named(Named::Enter)]).prop_map(|a| vec![a]),
        14 => select(&MARKS[..]).prop_map(|c| vec![Action::Char(c)]),
        8 => (1..4usize).prop_map(|n| vec![Action::Named(Named::Backspace); n]),
        6 => named(vec![
            Named::Tab, Named::ShiftTab, Named::Left, Named::Right, Named::Up, Named::Down,
            Named::PageUp, Named::PageDown, Named::AltLeft, Named::AltRight, Named::Home,
            Named::End,
        ]),
        3 => named(vec![Named::ShiftEnter, Named::Escape]),
        4 => select(Setting::usual()).prop_map(|setting| vec![Action::Set(setting)]),
        1 => (0..=1000u16).prop_map(|at| vec![Action::Click(at)]),
        1 => Just(vec![Action::Refocus]),
        2 => select(&SYMBOLS[..]).prop_map(|c| vec![Action::Symbol(c)]),
    ]
}

/// A part of the keyboard only some users turn on. Half the sequences stay
/// off all of them; `KIPAN_FUZZ_FOCUS` keeps a run on one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Area {
    Scale,
    Telex,
    Poj,
    Keys,
    Custom,
}

impl Area {
    const ALL: [(Self, &'static str); 5] = [
        (Self::Scale, "scale"),
        (Self::Telex, "telex"),
        (Self::Poj, "poj"),
        (Self::Keys, "keys"),
        (Self::Custom, "custom"),
    ];

    fn start(self) -> Vec<Setting> {
        match self {
            Self::Scale => vec![Setting::Tones(ToneInputScheme::Scale)],
            Self::Telex => vec![Setting::Tones(ToneInputScheme::Telex)],
            Self::Poj => vec![Setting::Mode(InputMode::Poj)],
            Self::Keys | Self::Custom => vec![],
        }
    }

    fn settings(self) -> Vec<Setting> {
        match self {
            Self::Scale => Lect::ALL.iter().map(|lect| Setting::Lect(*lect)).collect(),
            Self::Telex => ToneInputScheme::ALL
                .iter()
                .map(|v| Setting::Tones(*v))
                .collect(),
            Self::Poj => vec![Setting::Mode(InputMode::Tl), Setting::Mode(InputMode::Poj)],
            Self::Keys => KeyPreset::ALL
                .map(|(preset, _)| Setting::Keys(preset))
                .to_vec(),
            Self::Custom => (0..CUSTOM_WORDS.len()).map(Setting::CustomWord).collect(),
        }
    }

    /// What is typed there and nowhere else.
    fn chunk(self) -> BoxedStrategy<Vec<Action>> {
        let ctrl = |digits: &str| digits.chars().map(Action::Ctrl).collect::<Vec<_>>();
        let setting = select(self.settings()).prop_map(|setting| vec![Action::Set(setting)]);
        let keys = match self {
            Self::Scale => (
                select(&["zu", "kian", "ngai", "fad", "hag", "gab", "bbu", "tien", "sii"][..]),
                prop_oneof![
                    8 => select(&[
                        "24", "31", "11", "55", "53", "33", "13", "113", "35", "21", "54", "43", "2", "5",
                    ][..]).prop_map(str::to_owned),
                    1 => "[1-9]{1,3}",
                ],
            )
                .prop_flat_map(move |(word, digits)| {
                    let marked = [typed(word), ctrl(&digits)].concat();
                    // Now and then the tone comes after a look back.
                    prop::option::weighted(0.1, (0..3usize, select(vec!["24", "31", "2"])))
                        .prop_map(move |back| {
                            let mut keys = marked.clone();
                            if let Some((steps, digits)) = back {
                                keys.extend(vec![Action::Named(Named::AltLeft); steps]);
                                keys.extend(ctrl(digits));
                            }
                            keys
                        })
                })
                .boxed(),
            Self::Telex => (
                select(&["ngai", "ho", "toi", "kian", "sin", "mo", "loi", "hi", "ta", "hak", ""][..]),
                select(&["v", "y", "d", "w", "x", "q", "z", "f", "vy", "xx", "zh", "V", "ff"][..]),
            )
                .prop_map(|(word, keys)| [typed(word), typed(keys)].concat())
                .boxed(),
            Self::Poj => select(
                &["chhoan", "oa", "eng", "chiah", "goa2", "ou", "hoat", "thau-ke", "so-chai", "onn"][..],
            )
            .prop_map(typed)
            .boxed(),
            Self::Keys => select(vec![
                Action::Named(Named::Enter),
                Action::Named(Named::ShiftEnter),
                Action::Char(' '),
                Action::Char(','),
                Action::Char('.'),
                Action::Char('['),
                Action::Char(']'),
                Action::Named(Named::Tab),
                Action::Ctrl('n'),
                Action::Ctrl('m'),
                Action::Ctrl('2'),
            ])
            .prop_map(|key| vec![key])
            .boxed(),
            Self::Custom => (select(&CUSTOM_WORDS[..]), any::<bool>())
                .prop_map(|((roman, _), is_plain)| {
                    typed(&if is_plain {
                        roman.to_lowercase().replace(['-', ' ', '2'], "")
                    } else {
                        roman.replace(' ', "-")
                    })
                })
                .boxed(),
        };
        prop_oneof![4 => keys, 1 => setting].boxed()
    }
}

/// The settings a sequence starts under are its first actions, so shrinking
/// drops the ones a failure does not need.
fn sequence(focus: Option<Area>) -> impl Strategy<Value = Vec<Action>> {
    let area = match focus {
        Some(area) => Just(Some(area)).boxed(),
        None => {
            prop::option::weighted(0.5, select(Area::ALL.map(|(area, _)| area).to_vec())).boxed()
        }
    };
    area.prop_flat_map(|area| {
        let start = (
            Just(area.map(Area::start).unwrap_or_default()),
            prop::option::weighted(0.7, Just(Setting::AutoSpace(true))),
            prop::option::weighted(0.5, Just(Setting::BothScripts(true))),
            prop::collection::vec(select(Setting::usual()), 0..4),
        );
        let chunk = match area {
            Some(area) => prop_oneof![5 => usual_chunk(), 4 => area.chunk()].boxed(),
            None => usual_chunk().boxed(),
        };
        (start, prop::collection::vec(chunk, 4..28))
    })
    .prop_map(|((area, space, both, more), chunks)| {
        let settings = area.into_iter().chain(space).chain(both).chain(more);
        settings
            .map(Action::Set)
            .chain(chunks.into_iter().flatten())
            .collect()
    })
}

fn focus() -> Option<Area> {
    let name = std::env::var("KIPAN_FUZZ_FOCUS")
        .ok()
        .filter(|name| !name.is_empty())?;
    let area = Area::ALL.iter().find(|(_, known)| *known == name);
    Some(
        area.unwrap_or_else(|| panic!("KIPAN_FUZZ_FOCUS={name:?} is none of {:?}", Area::ALL))
            .0,
    )
}

// MARK: - One sequence

#[derive(Default)]
struct Typed {
    /// The first promise broken that no known issue explains.
    failure: Option<Violation>,
    known: BTreeMap<&'static str, u64>,
    keys: u64,
    commits: u64,
    slowest_key: Duration,
    trace: Vec<String>,
    /// What stands in the document at the end.
    document: String,
}

/// Types `script` as on a fresh install. `only` keeps to one invariant, so a
/// failure being shrunk does not turn into another.
fn type_out(script: &[Action], is_strict: bool, only: Option<&str>) -> Typed {
    let lects: BTreeSet<u32> = script
        .iter()
        .filter_map(|action| match action {
            Action::Set(Setting::Lect(lect)) => Some(lect.code()),
            _ => None,
        })
        .chain([Lect::DEFAULT.code()])
        .collect();
    let mut out = Typed::default();
    let mut rig = Rig::new(&lects);
    sandbox::IS_TYPING.store(true, Ordering::Relaxed);
    let ran = catch_unwind(AssertUnwindSafe(|| {
        for at in 0..=script.len() {
            let broken = match script.get(at) {
                Some(action) => rig.step(action),
                None => rig.drain(),
            };
            let key = script
                .get(at)
                .map_or_else(|| "(then <BS>…)".to_owned(), Action::to_string);
            out.trace.push(format!("{key:<16} {}", rig.picture()));
            for violation in broken {
                out.trace.push(format!(
                    "  !! {} — {}",
                    violation.invariant, violation.detail
                ));
                if only.is_some_and(|only| only != violation.invariant) {
                    continue;
                }
                match known_issue(&violation) {
                    Some(issue) if !is_strict => *out.known.entry(issue.id).or_default() += 1,
                    _ => {
                        out.failure = Some(violation);
                        return;
                    }
                }
            }
        }
    }));
    sandbox::IS_TYPING.store(false, Ordering::Relaxed);
    if ran.is_err() {
        out.failure = Some(Violation {
            invariant: invariant::ENGINE_ERROR,
            detail: sandbox::take_reported_errors().join("; "),
        });
    }
    out.document = rig.document().to_owned();
    out.keys = rig.key_count;
    out.commits = rig.commit_count;
    out.slowest_key = rig.slowest_key;
    out
}

/// Drops single keys while the same promise stays broken. proptest shrinks by
/// the chunks the sequence was drawn in; this gets inside them.
fn drop_needless_keys(mut script: Vec<Action>, is_strict: bool, invariant: &str) -> Vec<Action> {
    loop {
        let length = script.len();
        let mut at = 0;
        while at < script.len() {
            let mut shorter = script.clone();
            shorter.remove(at);
            if type_out(&shorter, is_strict, Some(invariant))
                .failure
                .is_some()
            {
                script = shorter;
            } else {
                at += 1;
            }
        }
        if script.len() == length {
            return script;
        }
    }
}

// MARK: - A run

struct Failure {
    seed: u64,
    script: Vec<Action>,
    violation: Violation,
    /// Whether the shrunk script failed again when typed once more. One that
    /// did not depends on timing, not on its keys alone.
    comes_back: bool,
}

/// Draws, types and, when it fails, shrinks the one sequence `seed` names.
fn run_seed(seed: u64, is_strict: bool) -> (Typed, Option<Failure>) {
    let mut bytes = [0; 32];
    bytes[..8].copy_from_slice(&seed.to_le_bytes());
    let config = Config {
        failure_persistence: None,
        max_shrink_iters: 2_000,
        max_shrink_time: 20_000,
        ..Config::default()
    };
    let mut runner =
        TestRunner::new_with_rng(config, TestRng::from_seed(RngAlgorithm::ChaCha, &bytes));
    let tree = sequence(focus()).new_tree(&mut runner).expect("a sequence");
    let drawn = tree.current();
    let first: RefCell<Option<Typed>> = RefCell::new(None);
    let broken: Cell<Option<&'static str>> = Cell::new(None);
    let result = runner.run_one(tree, |script| {
        let typed = type_out(&script, is_strict, broken.get());
        let failure = typed.failure.clone();
        if first.borrow().is_none() {
            broken.set(failure.as_ref().map(|violation| violation.invariant));
            *first.borrow_mut() = Some(typed);
        }
        match failure {
            Some(violation) => Err(TestCaseError::fail(violation.invariant)),
            None => Ok(()),
        }
    });
    let first = first.into_inner().expect("typed once");
    let failure = broken.get().map(|invariant| {
        let shrunk = match result {
            Err(TestError::Fail(_, shrunk)) => shrunk,
            _ => drawn,
        };
        let script = drop_needless_keys(shrunk, is_strict, invariant);
        let again = type_out(&script, is_strict, Some(invariant)).failure;
        let comes_back = again.is_some();
        Failure {
            seed,
            script,
            violation: again
                .or_else(|| first.failure.clone())
                .expect("a failing sequence fails"),
            comes_back,
        }
    });
    (first, failure)
}

fn number(name: &str) -> Option<u64> {
    let text = std::env::var(name).ok().filter(|text| !text.is_empty())?;
    Some(
        text.parse()
            .unwrap_or_else(|_| panic!("{name}={text:?} is not a number")),
    )
}

#[test]
fn random_typing_keeps_every_promise() {
    let _engine = sandbox::engine_lock();
    let is_strict = std::env::var("KIPAN_FUZZ_STRICT").is_ok_and(|value| value == "1");
    if let Ok(script) = std::env::var("KIPAN_FUZZ_REPLAY") {
        return replay(&script, is_strict);
    }
    let seconds = number("KIPAN_FUZZ_SECONDS").map(Duration::from_secs);
    let cases = number("KIPAN_FUZZ_CASES").or(seconds.is_none().then_some(SHORT_RUN_CASES));
    let base = number("KIPAN_FUZZ_SEED").unwrap_or_else(|| match seconds {
        None => SHORT_RUN_SEED,
        Some(_) => std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("a clock")
            .as_secs(),
    });
    println!(
        "typing-fuzz: seed {base}, cases {cases:?}, time {seconds:?}, strict {is_strict}, focus {:?}",
        focus()
    );

    let started = Instant::now();
    let mut last_said = started;
    let (mut typed_cases, mut keys, mut commits) = (0u64, 0u64, 0u64);
    let mut slowest = (Duration::ZERO, base);
    let mut known: BTreeMap<&str, u64> = BTreeMap::new();
    let mut failures: Vec<Failure> = Vec::new();
    let mut repeats: BTreeMap<String, u64> = BTreeMap::new();
    let is_over = |typed_cases: u64| {
        cases.is_some_and(|cases| typed_cases >= cases)
            || seconds.is_some_and(|seconds| started.elapsed() >= seconds)
    };
    while !is_over(typed_cases) && failures.len() < MAX_FAILURES {
        let seed = base.wrapping_add(typed_cases);
        let (typed, failure) = run_seed(seed, is_strict);
        typed_cases += 1;
        keys += typed.keys;
        commits += typed.commits;
        slowest = slowest.max((typed.slowest_key, seed));
        for (id, count) in typed.known {
            *known.entry(id).or_default() += count;
        }
        if let Some(failure) = failure {
            // One bug, one report: the same promise broken by the same kinds of keys.
            let count = repeats.entry(signature(&failure)).or_default();
            *count += 1;
            if *count == 1 {
                print_failure(&failure, is_strict);
                failures.push(failure);
            }
        }
        if last_said.elapsed() >= Duration::from_secs(30) {
            last_said = Instant::now();
            println!(
                "typing-fuzz: {:>4} s, {typed_cases} sequences, {keys} keys, {} failures",
                started.elapsed().as_secs(),
                failures.len()
            );
        }
    }
    println!(
        "typing-fuzz: typed {typed_cases} sequences, {keys} keys, {commits} commits in {:.1} s; \
         slowest key {} ms (seed {})",
        started.elapsed().as_secs_f32(),
        slowest.0.as_millis(),
        slowest.1
    );
    for issue in KNOWN_ISSUES {
        println!(
            "typing-fuzz: KNOWN, NOT FIXED {}: {} times — {}",
            issue.id,
            known.get(issue.id).unwrap_or(&0),
            issue.what
        );
    }
    for (signature, count) in &repeats {
        println!("typing-fuzz: FAILED {count} times: {signature}");
    }
    assert!(
        failures.is_empty(),
        "{} different failures, printed above",
        failures.len()
    );
}

fn signature(failure: &Failure) -> String {
    let kinds: BTreeSet<String> = failure
        .script
        .iter()
        .map(|action| match action {
            Action::Char(c) if c.is_ascii_alphabetic() => "letter".to_owned(),
            Action::Char(c) if c.is_ascii_digit() => "digit".to_owned(),
            Action::Char('-') => "hyphen".to_owned(),
            Action::Char(' ') => "space".to_owned(),
            Action::Char(_) => "mark".to_owned(),
            Action::Click(_) => "click".to_owned(),
            Action::Symbol(_) => "symbol".to_owned(),
            other => other.to_string(),
        })
        .collect();
    let kinds: Vec<_> = kinds.into_iter().collect();
    format!("{} [{}]", failure.violation.invariant, kinds.join(" "))
}

fn print_failure(failure: &Failure, is_strict: bool) {
    let script = render(&failure.script);
    println!("\n---- typing-fuzz: {} ----", failure.violation.invariant);
    println!("{}", failure.violation.detail);
    if !failure.comes_back {
        println!("NOT REPEATABLE: typed again, it passed, so the script below may not be shortest");
    }
    println!(
        "shortest sequence ({} actions): {script}",
        failure.script.len()
    );
    println!(
        "type it again:  KIPAN_FUZZ_REPLAY='{}' make typing-fuzz",
        script.replace('\'', "'\\''")
    );
    println!(
        "draw it again:  make typing-fuzz SEED={} CASES=1",
        failure.seed
    );
    for line in type_out(&failure.script, is_strict, None).trace {
        println!("    {line}");
    }
    println!();
}

/// Types one script and says what the document held after each key.
fn replay(script: &str, is_strict: bool) {
    let actions = parse(script).expect("a script");
    let typed = type_out(&actions, is_strict, None);
    println!("typing-fuzz: replay {}", render(&actions));
    for line in &typed.trace {
        println!("    {line}");
    }
    for (id, count) in &typed.known {
        println!("typing-fuzz: KNOWN, NOT FIXED {id}: {count} times");
    }
    if let Some(violation) = typed.failure {
        panic!("{}: {}", violation.invariant, violation.detail);
    }
}

// MARK: - The tester itself

#[test]
fn a_script_reads_back_as_it_was_printed() {
    let every: Vec<Action> = SYLLABLES
        .iter()
        .flat_map(|word| typed(word))
        .chain(MARKS.map(Action::Char))
        .chain(SYMBOLS.map(Action::Symbol))
        .chain(script::NAMED.map(|(named, _)| Action::Named(named)))
        .chain(Setting::all().into_iter().map(Action::Set))
        .chain([
            Action::Char(' '),
            Action::Ctrl('='),
            Action::Ctrl('3'),
            Action::Click(250),
            Action::Refocus,
            Action::Symbol('>'),
        ])
        .collect();
    assert_eq!(parse(&render(&every)).as_ref(), Ok(&every));
    assert!(parse("<Nope>").is_err());
    assert!(parse("<BS").is_err());
}

/// A failure is worth printing only if it comes back: the same keys leave the
/// same document, whatever was typed and learned before them.
#[test]
fn the_same_keys_leave_the_same_document() {
    let _engine = sandbox::engine_lock();
    let script = parse("<Set:both=on> <Set:autospace=on> zu-kian11,ngaiho1<Space>zukian1").unwrap();
    let first = type_out(&script, false, None);
    type_out(&parse("zu-kian22 zukian3").unwrap(), false, None);
    let again = type_out(&script, false, None);
    assert!(first.commits > 0, "{:?}", first.trace);
    assert_eq!(first.trace, again.trace);
}

#[test]
fn fixed_bugs_stay_fixed() {
    let _engine = sandbox::engine_lock();
    for (script, ending) in FIXED {
        let typed = type_out(&parse(script).unwrap(), true, None);
        assert!(typed.failure.is_none(), "{script}: {:?}", typed.trace);
        assert!(
            typed.document.ends_with(ending),
            "{script}: owed …{ending:?}: {:?}",
            typed.trace
        );
    }
}

#[test]
fn known_issues_still_reproduce() {
    let _engine = sandbox::engine_lock();
    for issue in KNOWN_ISSUES {
        for (invariant, script) in issue.scripts {
            let typed = type_out(&parse(script).unwrap(), true, Some(invariant));
            let violation = typed.failure.unwrap_or_else(|| {
                panic!(
                    "{} no longer happens for {script:?}: if it is fixed, remove its entry from \
                     known_issues.rs so the tester guards it.\n{}",
                    issue.id,
                    typed.trace.join("\n")
                )
            });
            assert!((issue.matches)(&violation), "{}: {violation:?}", issue.id);
        }
    }
}
