//! Bugs the tester has found that are not fixed yet. A match is counted and
//! printed, and does not fail the run; `KIPAN_FUZZ_STRICT=1` makes it fail.
//!
//! An entry is as narrow as the bug: a predicate wider than its cause hides
//! the next one. `known_issues_still_reproduce` types every `script`: it
//! fails once a bug is gone, and the entry has to go with it, or the tester
//! would sleep through its return.

use crate::rig::{invariant, Violation};

pub struct KnownIssue {
    pub id: &'static str,
    pub what: &'static str,
    /// A shortest sequence for each way it shows, with the invariant it breaks.
    pub scripts: &'static [(&'static str, &'static str)],
    pub matches: fn(&Violation) -> bool,
}

pub const KNOWN_ISSUES: &[KnownIssue] = &[
    KnownIssue {
        id: "full-width-swap",
        what:
            "after an auto space, Hanji-first punctuation goes half width or strays from the word \
               (`intent_executor.rs` PassThrough / `swap_auto_space`, `auto_space.rs` \
               `augment_insert`); a fix is written and waits for the maintainer's device check",
        scripts: &[
            // The swap is handed the typed `,` and not the `，` it maps to.
            (invariant::MARK_WIDTH, "<Set:autospace=on> u1,"),
            (
                invariant::MARK_WIDTH,
                "<Set:both=on> <Set:autospace=on> zu-kian1,",
            ),
            // `'` attaches only as the `、` it maps to, so no swap is tried.
            (invariant::SPACE_BEFORE_MARK, "<Set:autospace=on> u1'"),
            // The swap and the commit-then-insert both put the space after `，`.
            (invariant::SPACE_AFTER_FULL_WIDTH, "<Set:autospace=on> u,"),
            (
                invariant::SPACE_AFTER_FULL_WIDTH,
                "<Set:autospace=on> u<Sym:，>",
            ),
        ],
        matches: |violation| match violation.invariant {
            invariant::MARK_WIDTH => {
                violation.is_full_width
                    && violation.was_swap_open
                    && violation.typed.is_some_and(|c| ",.?!;:)]".contains(c))
            }
            invariant::SPACE_BEFORE_MARK => {
                violation.is_full_width
                    && violation.was_swap_open
                    && matches!(violation.typed, Some('\'' | '}'))
            }
            invariant::SPACE_AFTER_FULL_WIDTH => true,
            _ => false,
        },
    },
    KnownIssue {
        id: "stale-preedit",
        what: "Candidate Display changed mid-word after a pick: the preedit on screen keeps the \
               old joining until the next key (`represent_list` fetches again and draws only the \
               list)",
        scripts: &[(invariant::STALE_PREEDIT, "nzu2 <Set:display=romanOnly>")],
        matches: |violation| violation.invariant == invariant::STALE_PREEDIT,
    },
];

pub fn known_issue(violation: &Violation) -> Option<&'static KnownIssue> {
    KNOWN_ISSUES.iter().find(|issue| (issue.matches)(violation))
}
