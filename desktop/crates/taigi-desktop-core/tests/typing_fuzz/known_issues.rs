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
        id: "tone-at-moved-caret",
        what: "Ctrl+digit with the caret stepped back into a word that ends in a tone deletes the \
               letter before the caret (`apply_tone_digit` looks at the last character of the \
               word, `delete_backward` deletes at the caret)",
        scripts: &[
            (invariant::TONE_AT_CARET, "zukian<C-2><A-Left><C-3>"),
            (
                invariant::TONE_AT_CARET,
                "u<C-2>zu<C-3><Home><A-Right><C-2>",
            ),
        ],
        matches: |violation| violation.invariant == invariant::TONE_AT_CARET,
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

/// Bugs the tester found that are fixed: the shortest sequence, and the
/// end of the document it owes. An entry leaves `KNOWN_ISSUES` for here.
pub const FIXED: &[(&str, &str)] = &[
    // Punctuation after an auto space went half width, or strayed from the word.
    ("<Set:autospace=on> u1,", "u，"),
    ("<Set:autospace=on> u1'", "u、"),
    ("<Set:autospace=on> u1}", "u』"),
    ("<Set:autospace=on> u1,,", "u，，"),
    ("<Set:autospace=on> u,", "u，"),
    ("<Set:autospace=on> u<Sym:，>", "u，"),
    ("<Set:both=on> <Set:autospace=on> zu-kian1,", "]，"),
    // Roman-first keeps the half width and its space, chains included.
    ("<Set:autospace=on> <Set:hanji=off> u1?!", "u?! "),
    // Contours the tone guide names that typed no tone, or lost a key.
    ("<Set:tones=scale> <Set:lect=3> u<C-1><C-3><S-Enter>", "ǔ"),
    (
        "<Set:tones=scale> <Set:lect=3> u<C-1><C-3><C-3><C-1><S-Enter>",
        "û",
    ),
    (
        "<Set:tones=scale> <Set:lect=5> bbu<C-2><C-4><S-Enter>",
        "bbú",
    ),
];
