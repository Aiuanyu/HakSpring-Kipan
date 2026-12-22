#![forbid(unsafe_code)]
//! Unified dual-script two-line converter for HakSpring-Kipan and HakSpring Web.
//!
//! Converts inline dual-script annotations (e.g. `字詞 (拼音)`, `拼音 (字詞)`,
//! `[...]`, `{...}`, `（...）`, `<ruby>字<rt>im</rt></ruby>`) into clean
//! parallel two-line output (Hanji line + Romanization line), while preserving
//! unannotated English/alphanumeric tokens on both lines and maintaining
//! bidirectional full-width / half-width punctuation alignment.

use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pair {
    pub han: String,
    pub rom: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedLine {
    pub order: String,
    pub han_line: String,
    pub rom_line: String,
    pub top: String,
    pub bottom: String,
    pub pairs: Vec<Pair>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversionResult {
    pub top_text: String,
    pub bottom_text: String,
    pub combined_text: String,
    pub top_lines: Vec<String>,
    pub bottom_lines: Vec<String>,
    pub pairs: Vec<Pair>,
    pub detected_order: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetSlice {
    /// Length in UTF-16 code units (for Android `InputConnection.deleteSurroundingText`).
    pub delete_before_utf16_len: usize,
    pub text: String,
}

static HAN_REGEX: Lazy<Regex> = Lazy::new(|| Regex::new(r"\p{Script=Han}").unwrap());
static LATIN_REGEX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"[a-zA-Z\u{00C0}-\u{024F}\u{1E00}-\u{1EFF}]").unwrap());
static BRACKET_REGEX: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"([\(（\[［\{｛])([^\(\)（）\[\]［］\{\}｛\}\r\n]+?)([\)）\]］\}｝])").unwrap()
});
static HAN_NEUTRAL_REGEX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^([\s\S]*?[^\p{Script=Han}\s])\s*([\p{Script=Han}]+)$").unwrap());
static HAN_DIGIT_NEUTRAL_REGEX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^([\s\S]*?(?:\S\s+|[^\x00-\x7F]|[)\]\}]))([0-9]+)$").unwrap());
static ROM_PUNCT_SPACE_REGEX: Lazy<Regex> = Lazy::new(|| Regex::new(r"[,.!?;:]").unwrap());

static FULL_RUBY_REGEX: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)<ruby[^>]*>(?:<rb>)?([^<]+?)(?:</rb>)?(?:\s*<rp>[^<]*</rp>\s*)?<rt[^>]*>([^<]+?)</rt>(?:\s*<rp>[^<]*</rp>\s*)?</ruby>",
    )
    .unwrap()
});
static SHORT_RUBY_REGEX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)([^<>\s]+)<rt[^>]*>([^<]+?)</rt>").unwrap());
static LEFTOVER_RUBY_REGEX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)</?(?:ruby|rb|rt|rp)[^>]*>").unwrap());

const PUNCT_CHARS: &str = "，。、；：？！…⋯‥—–―～〜·‧・／＼＋＝＜＞＆％＃＠＊＿｜｀＄＾＇＂－「」『』“”‘’《》〈〉（）〔〕【】［］｛｝〖〗〘〙〚〛〝〞﹁﹂﹃﹄﹒﹑﹐﹗﹖﹔﹕︰﹙﹚﹛﹜．｡､,.?!;:\"'()[]{}~/\\+&%#@*_|$^";

const OPEN_PUNCT: &[char] = &[
    '「', '『', '“', '‘', '《', '〈', '（', '〔', '【', '［', '｛', '〖', '〘', '〚', '〝', '﹁',
    '﹃', '﹙', '﹛', '(', '[', '{',
];

const CLOSE_PUNCT: &[char] = &[
    '」', '』', '”', '’', '》', '〉', '）', '〕', '】', '］', '｝', '〗', '〙', '〛', '〞', '﹂',
    '﹄', '﹚', '﹜', ')', ']', '}',
];

static HAKFA_INITIALS: Lazy<HashSet<&'static str>> = Lazy::new(|| {
    [
        "b", "p", "m", "f", "v", "d", "t", "n", "l", "g", "k", "ng", "h", "z", "c", "s", "j", "q",
        "x", "zh", "ch", "sh", "rh", "bb", "",
    ]
    .into_iter()
    .collect()
});

static HAKFA_FINALS: Lazy<HashSet<&'static str>> = Lazy::new(|| {
    [
        "a", "e", "i", "o", "u", "ii", "er", "oo", "ee", "ai", "au", "eu", "ia", "ie", "io", "iu",
        "oi", "ua", "ue", "ui", "iau", "ieu", "uai", "am", "an", "ang", "em", "en", "eng", "im",
        "in", "ing", "on", "ong", "um", "un", "ung", "iam", "ian", "ien", "iang", "iong", "iun",
        "uan", "uang", "uen", "iim", "iin", "iing", "m", "ng", "ann", "enn", "inn", "onn", "unn",
        "iinn", "ab", "ad", "ag", "eb", "ed", "eg", "ib", "id", "ig", "ob", "od", "og", "ub", "ud",
        "ug", "iab", "iad", "iag", "ieb", "ied", "ieg", "iog", "uab", "uad", "uag", "iib", "iid",
        "iig", "ap", "at", "ak", "ep", "et", "ek", "ip", "it", "ik", "op", "ot", "ok", "up", "ut",
        "uk", "iap", "iat", "iak", "iep", "iet", "iek", "iok", "uap", "uat", "uak", "iip", "iit",
        "iik",
    ]
    .into_iter()
    .collect()
});

fn is_punct_char(c: char) -> bool {
    PUNCT_CHARS.contains(c)
}

fn is_punct_or_space(c: char) -> bool {
    c.is_whitespace() || is_punct_char(c)
}

fn is_open_punct_char(c: char) -> bool {
    OPEN_PUNCT.contains(&c)
}

fn is_close_punct_char(c: char) -> bool {
    CLOSE_PUNCT.contains(&c)
}

fn ends_with_space_or_open_punct(s: &str) -> bool {
    match s.chars().last() {
        None => true,
        Some(c) => c.is_whitespace() || is_open_punct_char(c),
    }
}

fn ends_with_cjk_punct(s: &str) -> bool {
    match s.chars().last() {
        None => false,
        Some(c) => {
            matches!(
                c,
                '，' | '。'
                    | '、'
                    | '；'
                    | '：'
                    | '？'
                    | '！'
                    | '…'
                    | '—'
                    | '～'
                    | '·'
                    | '「'
                    | '」'
                    | '『'
                    | '』'
                    | '《'
                    | '》'
                    | '〈'
                    | '〉'
                    | '（'
                    | '）'
                    | '【'
                    | '】'
                    | '［'
                    | '］'
                    | '｛'
                    | '｝'
            )
        }
    }
}

pub fn has_han(s: &str) -> bool {
    HAN_REGEX.is_match(s)
}

pub fn has_latin(s: &str) -> bool {
    LATIN_REGEX.is_match(s)
}

fn count_han(s: &str) -> usize {
    HAN_REGEX.find_iter(s).count()
}

fn is_arabic_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn ends_with_han(s: &str) -> bool {
    s.chars().last().is_some_and(|c| {
        let mut buf = [0u8; 4];
        has_han(c.encode_utf8(&mut buf))
    })
}

fn starts_with_han(s: &str) -> bool {
    s.chars().next().is_some_and(|c| {
        let mut buf = [0u8; 4];
        has_han(c.encode_utf8(&mut buf))
    })
}

fn ends_with_ascii_digit(s: &str) -> bool {
    s.bytes().last().is_some_and(|b| b.is_ascii_digit())
}

/// Converts CJK full-width punctuation to half-width romance punctuation.
pub fn convert_punct_to_romance(p: &str) -> String {
    if p.is_empty() {
        return String::new();
    }
    const REPLACEMENTS: &[(&str, &str)] = &[
        ("……", "..."),
        ("…", "..."),
        ("⋯⋯", "..."),
        ("⋯", "..."),
        ("‥", ".."),
        ("——", "--"),
        ("—", "-"),
        ("–", "-"),
        ("―", "-"),
        ("－", "-"),
        ("～", "~"),
        ("〜", "~"),
        ("·", "."),
        ("‧", "."),
        ("・", "."),
        ("、", ","),
        ("﹑", ","),
        ("､", ","),
        ("，", ","),
        ("﹐", ","),
        ("。", "."),
        ("．", "."),
        ("﹒", "."),
        ("｡", "."),
        ("！", "!"),
        ("﹗", "!"),
        ("？", "?"),
        ("﹖", "?"),
        ("；", ";"),
        ("﹔", ";"),
        ("：", ":"),
        ("﹕", ":"),
        ("︰", ":"),
        ("（", "("),
        ("﹙", "("),
        ("）", ")"),
        ("﹚", ")"),
        ("【", "["),
        ("〔", "["),
        ("［", "["),
        ("〖", "["),
        ("〘", "["),
        ("〚", "["),
        ("】", "]"),
        ("〕", "]"),
        ("］", "]"),
        ("〗", "]"),
        ("〙", "]"),
        ("〛", "]"),
        ("｛", "{"),
        ("﹛", "{"),
        ("｝", "}"),
        ("﹜", "}"),
        ("「", "\""),
        ("“", "\""),
        ("《", "\""),
        ("〝", "\""),
        ("＂", "\""),
        ("﹁", "\""),
        ("」", "\""),
        ("”", "\""),
        ("》", "\""),
        ("〞", "\""),
        ("﹂", "\""),
        ("『", "'"),
        ("‘", "'"),
        ("〈", "'"),
        ("＇", "'"),
        ("﹃", "'"),
        ("』", "'"),
        ("’", "'"),
        ("〉", "'"),
        ("﹄", "'"),
        ("／", "/"),
        ("＼", "\\"),
        ("＋", "+"),
        ("＝", "="),
        ("＜", "<"),
        ("＞", ">"),
        ("＆", "&"),
        ("％", "%"),
        ("＃", "#"),
        ("＠", "@"),
        ("＊", "*"),
        ("＿", "_"),
        ("｜", "|"),
        ("｀", "`"),
        ("＄", "$"),
        ("＾", "^"),
    ];
    let mut result = p.to_string();
    for (target, rep) in REPLACEMENTS {
        if result.contains(target) {
            result = result.replace(target, rep);
        }
    }
    result
}

/// Converts half-width romance punctuation to CJK full-width punctuation.
pub fn convert_punct_to_han(p: &str) -> String {
    if p.is_empty() {
        return String::new();
    }
    const REPLACEMENTS: &[(&str, &str)] = &[
        ("...", "……"),
        ("--", "——"),
        ("~", "～"),
        (",", "，"),
        (".", "。"),
        ("!", "！"),
        ("?", "？"),
        (";", "；"),
        (":", "："),
        ("(", "（"),
        (")", "）"),
        ("[", "［"),
        ("]", "］"),
        ("{", "｛"),
        ("}", "｝"),
        ("/", "／"),
        ("\\", "＼"),
        ("+", "＋"),
        ("=", "＝"),
        ("&", "＆"),
        ("%", "％"),
        ("#", "＃"),
        ("@", "＠"),
        ("*", "＊"),
        ("_", "＿"),
        ("|", "｜"),
        ("$", "＄"),
        ("^", "＾"),
    ];
    let mut result = p.to_string();
    for (target, rep) in REPLACEMENTS {
        if result.contains(target) {
            result = result.replace(target, rep);
        }
    }
    result
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SplitBetweenResult {
    prev_punct: String,
    curr_open: String,
    core: String,
    curr_close: String,
    trailing_space: String,
}

fn split_between(between: &str) -> SplitBetweenResult {
    if between.is_empty() {
        return SplitBetweenResult {
            prev_punct: String::new(),
            curr_open: String::new(),
            core: String::new(),
            curr_close: String::new(),
            trailing_space: String::new(),
        };
    }

    let chars: Vec<char> = between.chars().collect();
    let mut start = 0;
    while start < chars.len() && is_punct_or_space(chars[start]) {
        start += 1;
    }

    let mut end = chars.len();
    while end > start && is_punct_or_space(chars[end - 1]) {
        end -= 1;
    }

    let leading = &chars[..start];
    let core: String = chars[start..end].iter().collect();
    let trailing = &chars[end..];

    let mut open_idx = leading.len();
    while open_idx > 0 && is_open_punct_char(leading[open_idx - 1]) {
        open_idx -= 1;
    }
    let prev_punct: String = leading[..open_idx].iter().collect();
    let curr_open: String = leading[open_idx..].iter().collect();

    let mut close_idx = 0;
    while close_idx < trailing.len() && is_close_punct_char(trailing[close_idx]) {
        close_idx += 1;
    }
    let curr_close: String = trailing[..close_idx].iter().collect();
    let trailing_space: String = trailing[close_idx..].iter().collect();

    SplitBetweenResult {
        prev_punct,
        curr_open,
        core,
        curr_close,
        trailing_space,
    }
}

/// Normalizes HTML `<ruby>` and `<rt>` tags into `word (reading)` bracket format.
pub fn normalize_ruby(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    if !lower.contains("<rt") && !lower.contains("<ruby") {
        return text.to_string();
    }
    let step1 = FULL_RUBY_REGEX.replace_all(text, "$1 ($2)");
    let step2 = SHORT_RUBY_REGEX.replace_all(&step1, "$1 ($2)");
    let step3 = LEFTOVER_RUBY_REGEX.replace_all(&step2, "");
    step3.into_owned()
}

struct RawToken {
    between: String,
    open_bracket: String,
    inside: String,
    close_bracket: String,
}

struct TokenItem {
    between: String,
    inside: String,
}

fn tokenize_line(line: &str) -> (Vec<RawToken>, String) {
    let mut tokens = Vec::new();
    let mut last_end = 0;
    for cap in BRACKET_REGEX.captures_iter(line) {
        let full = cap.get(0).unwrap();
        let open_bracket = cap.get(1).unwrap().as_str().to_string();
        let inside = cap.get(2).unwrap().as_str().to_string();
        let close_bracket = cap.get(3).unwrap().as_str().to_string();
        let between = line[last_end..full.start()].to_string();
        tokens.push(RawToken {
            between,
            open_bracket,
            inside,
            close_bracket,
        });
        last_end = full.end();
    }
    let trailing = line[last_end..].to_string();
    (tokens, trailing)
}

fn is_non_annotation_bracket(tok: &RawToken, is_han_outside: bool) -> bool {
    if is_han_outside {
        if has_han(&tok.inside) {
            return true;
        }
        if !has_latin(&tok.inside) && split_between(&tok.between).core.is_empty() {
            return true;
        }
        false
    } else {
        split_between(&tok.between).core.is_empty()
    }
}

fn filter_annotation_tokens(
    raw_tokens: Vec<RawToken>,
    trailing: String,
    is_han_outside: bool,
) -> (Vec<TokenItem>, String) {
    let mut tokens = Vec::with_capacity(raw_tokens.len());
    let mut pending_prefix = String::new();

    for tok in raw_tokens {
        if is_non_annotation_bracket(&tok, is_han_outside) {
            pending_prefix.push_str(&tok.between);
            pending_prefix.push_str(&tok.open_bracket);
            pending_prefix.push_str(&tok.inside);
            pending_prefix.push_str(&tok.close_bracket);
        } else {
            let between = if pending_prefix.is_empty() {
                tok.between
            } else {
                let mut combined = std::mem::take(&mut pending_prefix);
                combined.push_str(&tok.between);
                combined
            };
            tokens.push(TokenItem {
                between,
                inside: tok.inside,
            });
        }
    }

    let final_trailing = if pending_prefix.is_empty() {
        trailing
    } else {
        pending_prefix.push_str(&trailing);
        pending_prefix
    };

    (tokens, final_trailing)
}

/// Scores tokens to determine whether Hanji is outside brackets (`true`) or inside (`false`).
/// Returns `Some(true/false)` when unambiguous, or `None` if all tokens are script-neutral.
fn score_is_han_outside(tokens: &[RawToken]) -> Option<bool> {
    let mut han_outside_votes: i32 = 0;
    let mut rom_outside_votes: i32 = 0;

    for tok in tokens {
        let between_han = has_han(&tok.between);
        let between_latin = has_latin(&tok.between);
        let inside_han = has_han(&tok.inside);
        let inside_latin = has_latin(&tok.inside);

        if inside_han && !inside_latin && between_latin {
            rom_outside_votes += 2;
        } else if between_han && !inside_han && inside_latin {
            han_outside_votes += 2;
        } else if is_arabic_digits(tok.inside.trim()) && between_latin {
            rom_outside_votes += 1;
        } else if between_han && !inside_han {
            han_outside_votes += 1;
        } else if between_latin && inside_han {
            rom_outside_votes += 1;
        } else if !inside_han && inside_latin {
            let core = split_between(&tok.between).core;
            let last_tok = core.split_whitespace().last().unwrap_or("");
            if is_arabic_digits(last_tok) {
                han_outside_votes += 1;
            }
        }
    }

    if han_outside_votes > rom_outside_votes {
        Some(true)
    } else if rom_outside_votes > han_outside_votes {
        Some(false)
    } else {
        None
    }
}

/// Longest initial / final in the tables above; a longer span can never be one syllable.
static HAKFA_MAX_INITIAL_LEN: Lazy<usize> =
    Lazy::new(|| HAKFA_INITIALS.iter().map(|s| s.len()).max().unwrap_or(0));
static HAKFA_MAX_SYLLABLE_LEN: Lazy<usize> =
    Lazy::new(|| *HAKFA_MAX_INITIAL_LEN + HAKFA_FINALS.iter().map(|s| s.len()).max().unwrap_or(0));

fn is_valid_hakfa_syllable_ascii(lower_ascii: &str) -> bool {
    if lower_ascii.len() > *HAKFA_MAX_SYLLABLE_LEN {
        return false;
    }
    for i in 0..=lower_ascii.len().min(*HAKFA_MAX_INITIAL_LEN) {
        if !lower_ascii.is_char_boundary(i) {
            continue;
        }
        let initial = &lower_ascii[..i];
        if HAKFA_INITIALS.contains(initial) {
            let final_str = &lower_ascii[i..];
            if HAKFA_FINALS.contains(final_str) {
                return true;
            }
        }
    }
    false
}

fn can_segment_hakfa_ascii(s: &str) -> bool {
    if s.is_empty() || !s.is_ascii() {
        return false;
    }
    let n = s.len();
    let mut dp = vec![false; n + 1];
    dp[0] = true;
    for i in 1..=n {
        // Only the last `HAKFA_MAX_SYLLABLE_LEN` bytes can form the final syllable; scanning
        // every `j` made a long unspaced token (a pasted hash, `aaaa…`) super-polynomial.
        for j in i.saturating_sub(*HAKFA_MAX_SYLLABLE_LEN)..i {
            if dp[j] && is_valid_hakfa_syllable_ascii(&s[j..i]) {
                dp[i] = true;
                break;
            }
        }
    }
    dp[n]
}

fn strip_tone_to_ascii(s: &str) -> (String, bool) {
    let mut out = String::with_capacity(s.len());
    let mut has_tone = false;
    for c in s.nfd() {
        if ('\u{0300}'..='\u{036F}').contains(&c) {
            has_tone = true;
        } else {
            out.push(c);
        }
    }
    (out, has_tone)
}

fn has_internal_uppercase(word: &str) -> bool {
    let mut chars = word.chars();
    let Some(_first) = chars.next() else {
        return false;
    };
    chars.any(|c| c.is_ascii_uppercase())
}

fn is_all_uppercase_ascii(word: &str) -> bool {
    let letters: Vec<char> = word.chars().filter(|c| c.is_ascii_alphabetic()).collect();
    letters.len() >= 2 && letters.iter().all(|c| c.is_ascii_uppercase())
}

fn count_approx_hakfa_syllables(token: &str) -> usize {
    let clean = token.trim_matches(|c: char| is_punct_char(c) || c.is_whitespace());
    if clean.is_empty() {
        return 0;
    }
    let parts: Vec<&str> = clean
        .split(['-', '\'', '’'])
        .filter(|p| !p.is_empty())
        .collect();
    let mut count = 0;
    for part in parts {
        let (ascii_part, _) = strip_tone_to_ascii(part);
        let lower = ascii_part.to_ascii_lowercase();
        if is_valid_hakfa_syllable_ascii(&lower) {
            count += 1;
        } else {
            // Connected multi-syllable word (e.g. `cǐifi`, `dídù`): estimate by vowel groups.
            let mut in_vowel = false;
            let mut groups = 0;
            for ch in lower.chars() {
                let is_v = matches!(ch, 'a' | 'e' | 'i' | 'o' | 'u');
                if is_v && !in_vowel {
                    groups += 1;
                }
                in_vowel = is_v;
            }
            count += groups.max(1);
        }
    }
    count
}

fn is_definitely_neutral_rom_token(token: &str) -> bool {
    let trimmed = token.trim_matches(|c: char| is_punct_char(c) || c.is_whitespace());
    if trimmed.is_empty() {
        return false;
    }
    if has_han(trimmed) {
        return true;
    }
    if trimmed.chars().any(|c| {
        c.is_ascii_digit()
            || matches!(
                c,
                '.' | '/' | '+' | '=' | '@' | '#' | '$' | '%' | '&' | '*' | '_' | '\\' | '|'
            )
    }) {
        return true;
    }

    let (ascii_word, has_tone) = strip_tone_to_ascii(trimmed);
    if has_tone {
        // Tone diacritics indicate Hakfa romanization.
        return false;
    }

    if has_internal_uppercase(&ascii_word) || is_all_uppercase_ascii(&ascii_word) {
        return true;
    }

    let parts: Vec<&str> = ascii_word
        .split(['-', '\'', '’'])
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return true;
    }
    for part in parts {
        let lower = part.to_ascii_lowercase();
        if !can_segment_hakfa_ascii(&lower) {
            return true;
        }
    }
    false
}

/// Splits `core` into `(neutral_prefix, effective_core)` when `is_han_outside == false`.
fn split_rom_neutral_and_core(core: &str, inside_han: &str) -> (String, String) {
    let han_count = count_han(inside_han);

    // Peel off a leading non-Latin neutral prefix before the first Latin character
    // (e.g. `試驗：Ngǎi`, `😀hò`, `😀，hò`, `👍🏽hò`, `👨‍👩‍👧‍👦，hò`), while preserving
    // attached romanization prefixes (`-`, `--`, `'`, `’`) and alphanumeric/symbol
    // prefixes of a single ASCII token (e.g. `5G`, `@user`, `.env`).
    let mut prefix_offset = 0;
    if let Some(m) = LATIN_REGEX.find(core) {
        if m.start() > 0 {
            let mut cut = m.start();
            while cut > 0 {
                let Some(prev) = core[..cut].chars().next_back() else {
                    break;
                };
                if matches!(prev, '-' | '\'' | '’') {
                    cut -= prev.len_utf8();
                } else {
                    break;
                }
            }
            let leading = &core[..cut];
            let has_substantive = leading
                .chars()
                .any(|c| !c.is_whitespace() && !matches!(c, '-' | '\'' | '’'));
            let ends_at_boundary = leading.chars().next_back().is_some_and(|c| {
                c.is_whitespace()
                    || !c.is_ascii()
                    || matches!(c, ',' | '!' | '?' | ';' | ':' | ')' | ']' | '}' | '"')
                    || (c == '.' && leading.len() > 1)
            });
            if has_substantive && ends_at_boundary {
                prefix_offset = cut;
            }
        }
    }
    let prefix_from_han = core[..prefix_offset].trim();
    let rest = &core[prefix_offset..];

    // Collect whitespace-separated token byte ranges (start, end) in `rest`.
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut in_tok = false;
    let mut tok_start = 0;
    for (idx, ch) in rest.char_indices() {
        if ch.is_whitespace() {
            if in_tok {
                spans.push((tok_start, idx));
                in_tok = false;
            }
        } else if !in_tok {
            tok_start = idx;
            in_tok = true;
        }
    }
    if in_tok {
        spans.push((tok_start, rest.len()));
    }

    if spans.len() <= 1 {
        return (prefix_from_han.to_string(), rest.to_string());
    }

    let mut split_idx = 0;
    for i in 0..(spans.len() - 1) {
        let tok = &rest[spans[i].0..spans[i].1];
        if is_definitely_neutral_rom_token(tok) {
            split_idx = i + 1;
            continue;
        }

        // Handle coincidental ASCII English words (e.g. `Go`, `Note`, `Code`) when
        // the remaining tokens already cover `han_count` syllables and `tok` has no tone mark.
        let (_, has_tone) = strip_tone_to_ascii(tok);
        if !has_tone && han_count > 0 {
            let remaining_syllables: usize = spans[(i + 1)..]
                .iter()
                .map(|&(s, e)| count_approx_hakfa_syllables(&rest[s..e]))
                .sum();
            if remaining_syllables >= han_count {
                split_idx = i + 1;
                continue;
            }
        }

        break;
    }

    if split_idx == 0 {
        (prefix_from_han.to_string(), rest.to_string())
    } else {
        let neutral_end = spans[split_idx - 1].1;
        let core_start = spans[split_idx].0;
        let combined_neutral = if prefix_from_han.is_empty() {
            rest[..neutral_end].trim().to_string()
        } else {
            format!("{} {}", prefix_from_han, rest[..neutral_end].trim())
        };
        (combined_neutral, rest[core_start..].to_string())
    }
}

fn is_internal_token_punct(chars: &[char], idx: usize) -> bool {
    let c = chars[idx];
    if !matches!(c, '.' | '-' | '_' | '/' | '+' | ':' | '@') {
        return false;
    }
    let prev_alnum = idx > 0 && chars[idx - 1].is_ascii_alphanumeric();
    let next_alnum = idx + 1 < chars.len() && chars[idx + 1].is_ascii_alphanumeric();
    prev_alnum && next_alnum
}

fn is_abbreviation_dot(chars: &[char], idx: usize) -> bool {
    if chars[idx] != '.' {
        return false;
    }
    if idx + 1 < chars.len() && (chars[idx + 1].is_ascii_alphanumeric() || chars[idx + 1] == '.') {
        return false;
    }
    if idx == 0 || !chars[idx - 1].is_ascii_alphabetic() {
        return false;
    }

    let mut word_start = idx;
    while word_start > 0
        && (chars[word_start - 1].is_ascii_alphabetic() || chars[word_start - 1] == '.')
    {
        word_start -= 1;
    }
    if word_start > 0 && chars[word_start - 1].is_ascii_digit() {
        return false;
    }

    let stem: String = chars[word_start..idx].iter().collect();
    if stem.contains('.')
        && stem
            .split('.')
            .all(|seg| !seg.is_empty() && seg.chars().all(|c| c.is_ascii_alphabetic()))
    {
        return true;
    }

    matches!(
        stem.to_ascii_lowercase().as_str(),
        "vs" | "etc"
            | "cf"
            | "ca"
            | "dr"
            | "mr"
            | "mrs"
            | "ms"
            | "prof"
            | "fig"
            | "vol"
            | "no"
            | "st"
            | "jr"
            | "sr"
            | "inc"
            | "ltd"
            | "corp"
    )
}

fn is_token_part_punct(chars: &[char], idx: usize) -> bool {
    is_internal_token_punct(chars, idx) || is_abbreviation_dot(chars, idx)
}

/// Emits a neutral/unannotated segment (which may contain English words, numbers, spaces,
/// and punctuation) into both `han_line` and `rom_line`.
fn emit_neutral_segment(seg: &str, han_line: &mut String, rom_line: &mut String) {
    let trimmed = seg.trim();
    if trimmed.is_empty() {
        return;
    }

    let chars: Vec<char> = trimmed.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }

        if is_punct_char(c) && !is_token_part_punct(&chars, i) {
            let start = i;
            let mut prev_was_close = is_close_punct_char(chars[i]);
            i += 1;
            while i < chars.len() && is_punct_char(chars[i]) && !is_token_part_punct(&chars, i) {
                if prev_was_close && is_open_punct_char(chars[i]) {
                    break;
                }
                prev_was_close = is_close_punct_char(chars[i]);
                i += 1;
            }
            let p: String = chars[start..i].iter().collect();
            han_line.push_str(&convert_punct_to_han(&p));
            let rom_p = convert_punct_to_romance(&p);
            if starts_with_exact_double_hyphen(&rom_p) {
                trim_trailing_horizontal_spaces(rom_line);
            }
            rom_line.push_str(&rom_p);
            let has_more_non_close = chars[i..]
                .iter()
                .any(|&ch| !ch.is_whitespace() && !is_close_punct_char(ch));
            if has_more_non_close
                && !rom_line.ends_with(' ')
                && !ends_with_exact_double_hyphen(rom_line)
                && (ROM_PUNCT_SPACE_REGEX.is_match(&rom_p)
                    || rom_p.ends_with(['"', '\'', ')', ']', '}']))
            {
                rom_line.push(' ');
            }
        } else {
            let start = i;
            while i < chars.len()
                && !chars[i].is_whitespace()
                && (!is_punct_char(chars[i]) || is_token_part_punct(&chars, i))
            {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            if starts_with_exact_double_hyphen(&word) {
                trim_trailing_horizontal_spaces(han_line);
                trim_trailing_horizontal_spaces(rom_line);
            } else {
                if !ends_with_space_or_open_punct(han_line)
                    && !ends_with_cjk_punct(han_line)
                    && !ends_with_exact_double_hyphen(han_line)
                {
                    han_line.push(' ');
                }
                if !ends_with_space_or_open_punct(rom_line)
                    && !ends_with_exact_double_hyphen(rom_line)
                {
                    rom_line.push(' ');
                }
            }
            han_line.push_str(&word);
            rom_line.push_str(&word);
        }
    }
}

fn is_horizontal_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\u{00A0}' | '\u{3000}')
}

fn trim_trailing_horizontal_spaces(s: &mut String) {
    while s.ends_with(is_horizontal_space) {
        s.pop();
    }
}

fn starts_with_exact_double_hyphen(s: &str) -> bool {
    s.starts_with("--") && !s.starts_with("---")
}

fn ends_with_exact_double_hyphen(s: &str) -> bool {
    s.ends_with("--") && !s.ends_with("---")
}

fn starts_with_attached_single_hyphen(s: &str) -> bool {
    let trimmed = s.trim_start();
    trimmed.starts_with('-')
        && !trimmed.starts_with("--")
        && trimmed.len() > 1
        && !trimmed[1..].starts_with(char::is_whitespace)
}

fn ends_with_attached_single_hyphen(s: &str) -> bool {
    let trimmed = s.trim_end();
    if !trimmed.ends_with('-') || trimmed.ends_with("--") || trimmed.len() <= 1 {
        return false;
    }
    let before = &trimmed[..trimmed.len() - 1];
    before
        .chars()
        .last()
        .is_some_and(|c| !c.is_whitespace() && !is_open_punct_char(c))
}

/// Removes horizontal whitespace (space, tab, U+00A0, U+3000) immediately before and after
/// exact `--` runs (two consecutive ASCII hyphens, neither preceded nor followed by `-`),
/// so both lines have no surrounding spaces around `--` while preserving `-` and `---`.
fn strip_spaces_around_double_hyphen(s: &str) -> String {
    if !s.contains("--") {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '-' {
            let start = i;
            while i < chars.len() && chars[i] == '-' {
                i += 1;
            }
            let run_len = i - start;
            if run_len == 2 {
                trim_trailing_horizontal_spaces(&mut out);
                out.push_str("--");
                while i < chars.len() && is_horizontal_space(chars[i]) {
                    i += 1;
                }
            } else {
                for _ in 0..run_len {
                    out.push('-');
                }
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Parses a single line of inline dual-script Kipan text.
pub fn parse_kipan_line(raw_line: &str, auto_space_romance: bool, force_order: &str) -> ParsedLine {
    parse_kipan_line_with_default(raw_line, auto_space_romance, force_order, true)
}

fn parse_kipan_line_with_default(
    raw_line: &str,
    _auto_space_romance: bool,
    force_order: &str,
    default_han_outside: bool,
) -> ParsedLine {
    let line = normalize_ruby(raw_line);
    let (raw_tokens, raw_trailing) = tokenize_line(&line);
    let is_han_outside = score_is_han_outside(&raw_tokens).unwrap_or(default_han_outside);
    let (tokens, trailing) = filter_annotation_tokens(raw_tokens, raw_trailing, is_han_outside);

    if tokens.is_empty() {
        let cleaned = strip_spaces_around_double_hyphen(&line);
        let final_order = if force_order == "auto" {
            if default_han_outside {
                "han-top".to_string()
            } else {
                "rom-top".to_string()
            }
        } else {
            force_order.to_string()
        };
        return ParsedLine {
            order: final_order,
            han_line: cleaned.clone(),
            rom_line: cleaned.clone(),
            top: cleaned.clone(),
            bottom: cleaned,
            pairs: Vec::new(),
        };
    }

    let mut han_line = String::new();
    let mut rom_line = String::new();
    let mut pairs = Vec::with_capacity(tokens.len());
    let mut prev_was_arabic_digit = false;

    for (i, tok) in tokens.iter().enumerate() {
        let split = split_between(&tok.between);
        let inside = &tok.inside;
        let mut has_prev_punct = false;

        // 1. Previous punctuation (prev_punct) and inter-word spacing
        if !split.prev_punct.is_empty() {
            let p: String = split
                .prev_punct
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect();
            if !p.is_empty() {
                has_prev_punct = true;
                han_line.push_str(&convert_punct_to_han(&p));
                let rom_p = convert_punct_to_romance(&p);
                if starts_with_exact_double_hyphen(&rom_p) {
                    trim_trailing_horizontal_spaces(&mut rom_line);
                }
                rom_line.push_str(&rom_p);
                if !rom_line.ends_with(' ')
                    && !ends_with_exact_double_hyphen(&rom_line)
                    && (ROM_PUNCT_SPACE_REGEX.is_match(&rom_p)
                        || rom_p.ends_with(['"', '\'', ')', ']', '}']))
                {
                    rom_line.push(' ');
                }
            } else if i > 0
                && !rom_line.ends_with(' ')
                && !ends_with_exact_double_hyphen(&rom_line)
                && (!ends_with_attached_single_hyphen(&rom_line) || !split.curr_open.is_empty())
            {
                rom_line.push(' ');
            }
        } else if i > 0
            && !rom_line.ends_with(' ')
            && !ends_with_exact_double_hyphen(&rom_line)
            && (!ends_with_attached_single_hyphen(&rom_line) || !split.curr_open.is_empty())
        {
            rom_line.push(' ');
        }

        // 2. Opening punctuation/brackets for this token (curr_open)
        if !split.curr_open.is_empty() {
            han_line.push_str(&convert_punct_to_han(&split.curr_open));
            rom_line.push_str(&convert_punct_to_romance(&split.curr_open));
        }

        // 3. Separate unannotated neutral prefix (English/alphanumeric/version) from annotated core
        let (mut neutral, mut effective_core) = if is_han_outside {
            if let Some(caps) = HAN_NEUTRAL_REGEX.captures(&split.core) {
                let neutral_part = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
                let core_part = caps.get(2).map(|m| m.as_str()).unwrap_or("");
                if !neutral_part.is_empty() {
                    (neutral_part.to_string(), core_part.to_string())
                } else {
                    (String::new(), split.core.clone())
                }
            } else if let Some(caps) = HAN_DIGIT_NEUTRAL_REGEX.captures(&split.core) {
                let neutral_part = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
                let core_part = caps.get(2).map(|m| m.as_str()).unwrap_or("");
                if !neutral_part.is_empty() {
                    (neutral_part.to_string(), core_part.to_string())
                } else {
                    (String::new(), split.core.clone())
                }
            } else {
                (String::new(), split.core.clone())
            }
        } else {
            split_rom_neutral_and_core(&split.core, inside)
        };

        // Avoid duplicating `--` into `----` when both outside and inside carry a leading `--`
        // (e.g. `了解 (liáu-kái) --矣 (--ah)` or `liáu-kái (了解) -- ah (--矣)`).
        if ends_with_exact_double_hyphen(&neutral)
            && starts_with_exact_double_hyphen(inside.trim_start())
            && !starts_with_exact_double_hyphen(effective_core.trim_start())
        {
            let stripped = neutral[..neutral.len() - 2].trim_end();
            neutral = stripped.to_string();
            effective_core = format!("--{}", effective_core.trim_start());
        }

        if !neutral.is_empty() {
            emit_neutral_segment(&neutral, &mut han_line, &mut rom_line);
        }

        let (han_word, rom_word) = if is_han_outside {
            (effective_core, inside.clone())
        } else {
            (inside.clone(), effective_core)
        };

        let curr_is_arabic_digit = is_arabic_digits(&han_word);
        let curr_is_arabic_digit_entry = curr_is_arabic_digit && has_latin(&rom_word);
        let join_adjacent_arabic = prev_was_arabic_digit
            && !has_prev_punct
            && split.curr_open.is_empty()
            && neutral.is_empty()
            && curr_is_arabic_digit_entry;

        // Ensure clean spacing before `han_word` and `rom_word`, without leaving spaces adjacent to `--`.
        if !han_word.is_empty() {
            if starts_with_exact_double_hyphen(han_word.trim_start()) {
                trim_trailing_horizontal_spaces(&mut han_line);
            } else if !ends_with_space_or_open_punct(&han_line)
                && !ends_with_cjk_punct(&han_line)
                && !ends_with_exact_double_hyphen(&han_line)
                && (!neutral.is_empty()
                    || (!has_han(&han_word) && has_latin(&han_word))
                    || (curr_is_arabic_digit
                        && (ends_with_han(&han_line)
                            || han_line
                                .bytes()
                                .last()
                                .is_some_and(|b| b.is_ascii_alphabetic())))
                    || (ends_with_ascii_digit(&han_line) && starts_with_han(&han_word)))
            {
                han_line.push(' ');
            }
        }
        if !rom_word.is_empty() {
            if starts_with_exact_double_hyphen(rom_word.trim_start())
                || (starts_with_attached_single_hyphen(&rom_word)
                    && !has_prev_punct
                    && split.curr_open.is_empty()
                    && neutral.is_empty())
            {
                trim_trailing_horizontal_spaces(&mut rom_line);
            } else if join_adjacent_arabic {
                trim_trailing_horizontal_spaces(&mut rom_line);
                if !rom_line.is_empty() && !rom_line.ends_with('-') && !rom_word.starts_with('-') {
                    rom_line.push('-');
                }
            } else if !ends_with_space_or_open_punct(&rom_line)
                && !ends_with_exact_double_hyphen(&rom_line)
                && !neutral.is_empty()
            {
                rom_line.push(' ');
            }
        }

        han_line.push_str(&han_word);
        rom_line.push_str(&rom_word);

        // 4. Closing punctuation/brackets for this token (curr_close)
        if !split.curr_close.is_empty() {
            han_line.push_str(&convert_punct_to_han(&split.curr_close));
            rom_line.push_str(&convert_punct_to_romance(&split.curr_close));
        }

        prev_was_arabic_digit = curr_is_arabic_digit_entry && split.curr_close.is_empty();

        pairs.push(Pair {
            han: han_word,
            rom: rom_word,
        });
    }

    // 5. Trailing punctuation and unannotated words (e.g. sentence-final English words / version strings)
    if !trailing.is_empty() {
        emit_neutral_segment(&trailing, &mut han_line, &mut rom_line);
    }

    let final_order = if force_order == "auto" {
        if is_han_outside {
            "han-top".to_string()
        } else {
            "rom-top".to_string()
        }
    } else {
        force_order.to_string()
    };

    let han_trimmed = strip_spaces_around_double_hyphen(han_line.trim());
    let rom_trimmed = strip_spaces_around_double_hyphen(rom_line.trim());
    let (top, bottom) = if final_order == "han-top" {
        (han_trimmed.clone(), rom_trimmed.clone())
    } else {
        (rom_trimmed.clone(), han_trimmed.clone())
    };

    ParsedLine {
        order: final_order,
        han_line: han_trimmed,
        rom_line: rom_trimmed,
        top,
        bottom,
        pairs,
    }
}

fn split_text_lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        match ch {
            '\r' => {
                lines.push(&text[start..idx]);
                if let Some(&(_, '\n')) = chars.peek() {
                    chars.next();
                    start = idx + 2;
                } else {
                    start = idx + 1;
                }
            }
            '\n' | '\u{2028}' | '\u{2029}' => {
                lines.push(&text[start..idx]);
                start = idx + ch.len_utf8();
            }
            _ => {}
        }
    }
    lines.push(&text[start..]);
    lines
}

/// Converts multi-line Kipan inline-annotated text into parallel two-line output.
pub fn convert_kipan_text(
    text: &str,
    auto_space_romance: bool,
    force_order: &str,
) -> ConversionResult {
    if text.is_empty() {
        return ConversionResult {
            top_text: String::new(),
            bottom_text: String::new(),
            combined_text: String::new(),
            top_lines: Vec::new(),
            bottom_lines: Vec::new(),
            pairs: Vec::new(),
            detected_order: "han-top".to_string(),
        };
    }

    let lines = split_text_lines(text);

    // Determine document-level `default_han_outside` from the first line with an unambiguous script order.
    let mut doc_han_outside = true;
    for line in &lines {
        if line.trim().is_empty() {
            continue;
        }
        let normalized = normalize_ruby(line);
        let (tokens, _) = tokenize_line(&normalized);
        if let Some(han_out) = score_is_han_outside(&tokens) {
            doc_han_outside = han_out;
            break;
        }
    }

    let mut top_lines = Vec::with_capacity(lines.len());
    let mut bottom_lines = Vec::with_capacity(lines.len());
    let mut detected_order = if force_order == "auto" {
        if doc_han_outside {
            "han-top".to_string()
        } else {
            "rom-top".to_string()
        }
    } else {
        force_order.to_string()
    };
    let mut all_pairs = Vec::new();
    let mut first_non_empty_seen = false;

    for line in lines {
        if line.trim().is_empty() {
            top_lines.push(String::new());
            bottom_lines.push(String::new());
            continue;
        }

        let res =
            parse_kipan_line_with_default(line, auto_space_romance, force_order, doc_han_outside);
        if !first_non_empty_seen {
            detected_order = res.order.clone();
            first_non_empty_seen = true;
        }
        top_lines.push(res.top);
        bottom_lines.push(res.bottom);
        all_pairs.extend(res.pairs);
    }

    let top_text = top_lines.join("\n");
    let bottom_text = bottom_lines.join("\n");
    let combined_text = if top_lines.len() > 1 {
        format!("{top_text}\n\n{bottom_text}")
    } else {
        format!("{top_text}\n{bottom_text}")
    };

    ConversionResult {
        top_text,
        bottom_text,
        combined_text,
        top_lines,
        bottom_lines,
        pairs: all_pairs,
        detected_order,
    }
}

/// Picks the best target slice from text before the cursor when no text is selected:
/// prefers the current paragraph (after the last newline) if it contains inline annotations,
/// otherwise falls back to the full `text_before_cursor` if it contains inline annotations.
pub fn extract_convertible_target(text_before_cursor: &str) -> Option<TargetSlice> {
    if text_before_cursor.is_empty() {
        return None;
    }
    // U+2028 / U+2029 are 3 bytes: slice after the whole separator, not `idx + 1`.
    let last_newline = text_before_cursor
        .char_indices()
        .rev()
        .find(|&(_, c)| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}'))
        .map(|(idx, c)| idx + c.len_utf8());
    let current_paragraph = match last_newline {
        Some(start) => &text_before_cursor[start..],
        None => text_before_cursor,
    };
    if !current_paragraph.is_empty()
        && !convert_kipan_text(current_paragraph, false, "auto")
            .pairs
            .is_empty()
    {
        return Some(TargetSlice {
            delete_before_utf16_len: current_paragraph.encode_utf16().count(),
            text: current_paragraph.to_string(),
        });
    }
    if last_newline.is_some()
        && !convert_kipan_text(text_before_cursor, false, "auto")
            .pairs
            .is_empty()
    {
        return Some(TargetSlice {
            delete_before_utf16_len: text_before_cursor.encode_utf16().count(),
            text: text_before_cursor.to_string(),
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parenthetical_hanji_note_preserved_on_both_lines() {
        let input = "哈哈 [Hàhà] ，你 [ngi] 敢有需要 [gám rhiù sìrhǎu] 客源翠 [Hagngiencǔi] 裡背 [dìbǒi] 乜 [mě] 來 [loi] 一 [rhid] 隻 [zhag] 「張人鳥 [diòngngindiàu] 」（情勒鳥）陪你 [poi ngi] 哪 [nà] 😆";
        let res = convert_kipan_text(input, false, "auto");
        assert_eq!(res.detected_order, "han-top");
        assert_eq!(
            res.top_text,
            "哈哈，你敢有需要客源翠裡背乜來一隻「張人鳥」（情勒鳥）陪你哪 😆"
        );
        assert_eq!(
            res.bottom_text,
            "Hàhà, ngi gám rhiù sìrhǎu Hagngiencǔi dìbǒi mě loi rhid zhag \"diòngngindiàu\" (情勒鳥) poi ngi nà 😆"
        );

        // Sentence-final parenthetical note after closing quote
        let trailing_note = "「張人鳥 [diòngngindiàu] 」（情勒鳥）。";
        let res_trailing = convert_kipan_text(trailing_note, false, "auto");
        assert_eq!(res_trailing.top_text, "「張人鳥」（情勒鳥）。");
        assert_eq!(res_trailing.bottom_text, "\"diòngngindiàu\" (情勒鳥).");

        // Parenthetical note in rom-top mode
        let rom_top = "diòngngindiàu [張人鳥] (情勒鳥) poi ngi [陪你]";
        let res_rom = convert_kipan_text(rom_top, false, "auto");
        assert_eq!(res_rom.detected_order, "rom-top");
        assert_eq!(res_rom.top_text, "diòngngindiàu (情勒鳥) poi ngi");
        assert_eq!(res_rom.bottom_text, "張人鳥（情勒鳥）陪你");
    }

    #[test]
    fn standard_example_han_top() {
        let input = "𠊎 (Ngǎi) 無 (mǒ) 幾愛 (gì oi) 客委會 (Hàg-Ví-Fi) 認 (ngin) 證辭彙 (ziin cǐifi)裡肚 (dídù)有兜仔 (iúdéu'è)个 (ge)例 (li) 句 (gi)會 (voi)講 (gòng)體 (tì) 罰 (fad)、權 (kiǎn) 威 (ví)教育 (gau'iùg)个 (ge)感覺 (gàmgòg)";
        let res = convert_kipan_text(input, false, "auto");
        assert_eq!(res.detected_order, "han-top");
        assert_eq!(
            res.top_text,
            "𠊎無幾愛客委會認證辭彙裡肚有兜仔个例句會講體罰、權威教育个感覺"
        );
        assert_eq!(
            res.bottom_text,
            "Ngǎi mǒ gì oi Hàg-Ví-Fi ngin ziin cǐifi dídù iúdéu'è ge li gi voi gòng tì fad, kiǎn ví gau'iùg ge gàmgòg"
        );
    }

    #[test]
    fn manual_force_order_swaps_rows() {
        let input = "𠊎 (Ngǎi) 無 (mǒ) 幾愛 (gì oi) 客委會 (Hàg-Ví-Fi)";
        let res_rom = convert_kipan_text(input, false, "rom-top");
        assert_eq!(res_rom.detected_order, "rom-top");
        assert_eq!(res_rom.top_text, "Ngǎi mǒ gì oi Hàg-Ví-Fi");
        assert_eq!(res_rom.bottom_text, "𠊎無幾愛客委會");

        let res_han = convert_kipan_text(input, false, "han-top");
        assert_eq!(res_han.detected_order, "han-top");
        assert_eq!(res_han.top_text, "𠊎無幾愛客委會");
        assert_eq!(res_han.bottom_text, "Ngǎi mǒ gì oi Hàg-Ví-Fi");
    }

    #[test]
    fn punctuation_bidirectional_conversion() {
        let han_punct = "「食飽、無，恁好。敢係？當好！」（四縣）【美濃】｛註｝";
        assert_eq!(
            convert_punct_to_romance(han_punct),
            "\"食飽,無,恁好.敢係?當好!\"(四縣)[美濃]{註}"
        );

        let rom_punct = "Ngǎi, ngi. he? ho! (Sixian) [Meinung] {Note}";
        assert_eq!(
            convert_punct_to_han(rom_punct),
            "Ngǎi， ngi。 he？ ho！ （Sixian） ［Meinung］ ｛Note｝"
        );

        let input = "試驗 (Cii-ngiàm)：好 (hò)！【認證】 (Ngin-ziin)……";
        let res = convert_kipan_text(input, false, "auto");
        assert_eq!(res.top_text, "試驗：好！【認證】……");
        assert_eq!(res.bottom_text, "Cii-ngiàm: hò! [Ngin-ziin]...");
    }

    #[test]
    fn extended_punctuation_bidirectional_conversion() {
        assert_eq!(
            convert_punct_to_romance("—～〜·‧・‥⋯⋯⋯／＼＋＝＜＞＆％＃＠＊＿｜｀＄＾"),
            "-~~.........../\\+=<>&%#@*_|`$^"
        );
        assert_eq!(
            convert_punct_to_romance("《客話》〈四縣〉〔註〕〖補〗〝引〞．﹗﹖﹔﹕︰"),
            "\"客話\"'四縣'[註][補]\"引\".!?;::"
        );
        assert_eq!(
            convert_punct_to_han("~/\\+=&%#@*_|$^"),
            "～／＼＋＝＆％＃＠＊＿｜＄＾"
        );

        let input =
            "《客話 (Hakfa)》 ～ 〈四縣 (Sixian)〉 — 試驗 (Cii-ngiàm)／對照 (Dui-zàu)·註 (Zi)";
        let res = convert_kipan_text(input, false, "auto");
        assert_eq!(res.top_text, "《客話》～〈四縣〉—試驗／對照·註");
        assert_eq!(res.bottom_text, "\"Hakfa\"~'Sixian'-Cii-ngiàm/Dui-zàu. Zi");
    }

    #[test]
    fn reverse_case_roman_first_automatically_rom_top() {
        let input = "Ngǎi (𠊎) mǒ (無) gì oi (幾愛) Hàg-Ví-Fi (客委會)！";
        let res = convert_kipan_text(input, false, "auto");
        assert_eq!(res.detected_order, "rom-top");
        assert_eq!(res.top_text, "Ngǎi mǒ gì oi Hàg-Ví-Fi!");
        assert_eq!(res.bottom_text, "𠊎無幾愛客委會！");
    }

    #[test]
    fn brackets_and_ruby_compatibility() {
        let full = convert_kipan_text("客源翠（Hàg-Ngiǎn-Cui） 企盤（Kì-Pǎn）", false, "auto");
        assert_eq!(full.top_text, "客源翠企盤");
        assert_eq!(full.bottom_text, "Hàg-Ngiǎn-Cui Kì-Pǎn");

        let sq = convert_kipan_text("無成功 [mǒ sǐin'gúng] 無反應 [mǒ fàn'in]", false, "auto");
        assert_eq!(sq.combined_text, "無成功無反應\nmǒ sǐin'gúng mǒ fàn'in");

        let curly = convert_kipan_text("試驗 {Cii-ngiàm} 好 {hò}", false, "auto");
        assert_eq!(curly.top_text, "試驗好");
        assert_eq!(curly.bottom_text, "Cii-ngiàm hò");

        let ruby = convert_kipan_text(
            "<ruby>𠊎<rt>Ngǎi</rt></ruby><ruby>識<rt>sii</rt></ruby><ruby>講<rt>gòng</rt></ruby><ruby>客<rt>Hàg</rt></ruby>。",
            false,
            "auto",
        );
        assert_eq!(ruby.combined_text, "𠊎識講客。\nNgǎi sii gòng Hàg.");
    }

    #[test]
    fn neutral_version_preserved_in_both_lines() {
        let input = "這幾下日 (ià giá ngìd) 做到恁仔 (zo do àn'é)，有想愛 (iú xiòng'oi) 推到 (túi do) v0.0.5 吔 (ě)";
        let res = convert_kipan_text(input, false, "auto");
        assert_eq!(res.top_text, "這幾下日做到恁仔，有想愛推到 v0.0.5 吔");
        assert_eq!(
            res.bottom_text,
            "ià giá ngìd zo do àn'é, iú xiòng'oi túi do v0.0.5 ě"
        );
    }

    #[test]
    fn english_words_preserved_in_han_outside_all_positions() {
        // Start, middle, with punctuation, and sentence end
        let input = "Python 係 (he) 𠊎 (Ngǎi) 用 (iung) Rust，寫 (xià) HakSpring-Kipan。";
        let res = convert_kipan_text(input, false, "auto");
        assert_eq!(res.detected_order, "han-top");
        assert_eq!(res.top_text, "Python 係𠊎用 Rust，寫 HakSpring-Kipan。");
        assert_eq!(
            res.bottom_text,
            "Python he Ngǎi iung Rust, xià HakSpring-Kipan."
        );

        // Sentence end without punctuation
        let tail = convert_kipan_text("推到 (túi do) v0.0.5", false, "auto");
        assert_eq!(tail.top_text, "推到 v0.0.5");
        assert_eq!(tail.bottom_text, "túi do v0.0.5");
    }

    #[test]
    fn english_abbreviations_preserve_period_on_both_lines() {
        let input = "e.g. English 用 [iung] 个 [ge] ";
        let res = convert_kipan_text(input, false, "auto");
        assert_eq!(res.detected_order, "han-top");
        assert_eq!(res.top_text, "e.g. English 用个");
        assert_eq!(res.bottom_text, "e.g. English iung ge");

        // Multi-dot and common single-dot abbreviations before Hanji, in rom-top, and with comma
        let mixed = convert_kipan_text("i.e. 用 [iung] Dr. Lin 講 [gòng] etc.", false, "auto");
        assert_eq!(mixed.top_text, "i.e. 用 Dr. Lin 講 etc.");
        assert_eq!(mixed.bottom_text, "i.e. iung Dr. Lin gòng etc.");

        let rom_top = convert_kipan_text("e.g. English iung [用] ge [个]", false, "auto");
        assert_eq!(rom_top.detected_order, "rom-top");
        assert_eq!(rom_top.top_text, "e.g. English iung ge");
        assert_eq!(rom_top.bottom_text, "e.g. English 用个");
    }

    #[test]
    fn english_words_preserved_in_rom_outside_all_positions() {
        // Start, middle, end, numbers, and coincidental ASCII English words (`Go`)
        let input = "Python he (係) Ngǎi (𠊎) iung (用) Rust, xià (寫) iPhone 16 hò (好) v0.0.5!";
        let res = convert_kipan_text(input, false, "auto");
        assert_eq!(res.detected_order, "rom-top");
        assert_eq!(
            res.top_text,
            "Python he Ngǎi iung Rust, xià iPhone 16 hò v0.0.5!"
        );
        assert_eq!(
            res.bottom_text,
            "Python 係𠊎用 Rust，寫 iPhone 16 好 v0.0.5！"
        );

        // Ensure normal Hakfa multi-word romanization is NOT split
        let hakfa_multi = convert_kipan_text(
            "Ngǎi (𠊎) mǒ (無) gì oi (幾愛) ziin cǐifi (證辭彙) túi do (推到) v0.0.5 ě (吔)",
            false,
            "auto",
        );
        assert_eq!(hakfa_multi.detected_order, "rom-top");
        assert_eq!(
            hakfa_multi.top_text,
            "Ngǎi mǒ gì oi ziin cǐifi túi do v0.0.5 ě"
        );
        assert_eq!(hakfa_multi.bottom_text, "𠊎無幾愛證辭彙推到 v0.0.5 吔");
    }

    #[test]
    fn punctuation_alignment_not_misdetected_by_prefix_or_previous_line() {
        // Prefix Hanji before `Rom (Han)` must not flip `is_han_outside` to true
        let prefix_han = convert_kipan_text("試驗：Ngǎi (𠊎) mǒ (無)。", false, "auto");
        assert_eq!(prefix_han.detected_order, "rom-top");
        assert_eq!(prefix_han.top_text, "試驗: Ngǎi mǒ.");
        assert_eq!(prefix_han.bottom_text, "試驗：𠊎無。");

        // Multi-line `rom-top` followed by neutral-only line keeps rom-top punctuation alignment
        let multi_rom = convert_kipan_text("Ngǎi (𠊎)。\nOK (OK)。", false, "auto");
        assert_eq!(multi_rom.detected_order, "rom-top");
        assert_eq!(multi_rom.top_text, "Ngǎi.\nOK.");
        assert_eq!(multi_rom.bottom_text, "𠊎。\nOK。");
    }

    #[test]
    fn multi_paragraphs_preserves_line_breaks() {
        let input = "𠊎 (Ngǎi) 識 (sii) 講 (gòng) 客 (Hàg)。\n汝 (Ngi) 呢 (nē)？";
        let res = convert_kipan_text(input, false, "auto");
        assert_eq!(res.top_text, "𠊎識講客。\n汝呢？");
        assert_eq!(res.bottom_text, "Ngǎi sii gòng Hàg.\nNgi nē?");
    }

    #[test]
    fn extract_target_utf16_length_handles_supplementary_hanji() {
        let before = "第一行無標註\n𠊎 (Ngǎi) 講 (gòng) 客 (Hàg)";
        let target = extract_convertible_target(before).expect("should find target");
        assert_eq!(target.text, "𠊎 (Ngǎi) 講 (gòng) 客 (Hàg)");
        assert_eq!(
            target.delete_before_utf16_len,
            "𠊎 (Ngǎi) 講 (gòng) 客 (Hàg)".encode_utf16().count()
        );

        let trailing_nl = "𠊎 (Ngǎi) 講 (gòng) 客 (Hàg)\n";
        let target2 = extract_convertible_target(trailing_nl).expect("should fallback");
        assert_eq!(target2.text, trailing_nl);
        assert_eq!(
            target2.delete_before_utf16_len,
            trailing_nl.encode_utf16().count()
        );

        assert!(extract_convertible_target("").is_none());
        assert!(extract_convertible_target("純粹漢字無標註").is_none());
    }

    #[test]
    fn multiline_cr_and_email_at_preserved() {
        let input_lf = "Ngaigǎi [𠊎个] sǐnsiòng [信箱] hě [係] aiuanyu777@gmail.com,\n\
m [毋]dì [知] sìnsàng [先生] gám [敢] zǒded [做得] gǐ [寄] sǐn'er [信仔] ,\n\
ngai [𠊎] dǒ shi [到時] zǒded [做得] rhàuciáng [邀請] ngi [你] zedchǐ [測試] zhónvōn [轉換] háugó [效果] ~";

        let expected_top = "Ngaigǎi sǐnsiòng hě aiuanyu777@gmail.com,\n\
m dì sìnsàng gám zǒded gǐ sǐn'er,\n\
ngai dǒ shi zǒded rhàuciáng ngi zedchǐ zhónvōn háugó~";
        let expected_bottom = "𠊎个信箱係 aiuanyu777@gmail.com，\n\
毋知先生敢做得寄信仔，\n\
𠊎到時做得邀請你測試轉換效果～";
        let expected_combined = format!("{expected_top}\n\n{expected_bottom}");

        for sep in ["\n", "\r\n", "\r", "\u{2028}", "\u{2029}"] {
            let input = input_lf.replace('\n', sep);
            let res = convert_kipan_text(&input, false, "auto");
            assert_eq!(
                res.top_text, expected_top,
                "top_text failed for sep {:?}",
                sep
            );
            assert_eq!(
                res.bottom_text, expected_bottom,
                "bottom_text failed for sep {:?}",
                sep
            );
            assert_eq!(
                res.combined_text, expected_combined,
                "combined_text failed for sep {:?}",
                sep
            );
        }
    }

    #[test]
    fn neutral_tone_double_hyphen_has_no_leading_space_in_rom_line() {
        // 1. Upstream Taigi rom-top sentence with neutral tone `--kèr`
        let input = "Guá (我) ū (有) khuànn (看) liáu (了), li̍k-sú (歷史) kèr-tîng (過程) lóng (攏) bat (捌) tha̍k (讀) --kèr (--過)";
        let res = convert_kipan_text(input, true, "auto");
        assert_eq!(res.detected_order, "rom-top");
        assert_eq!(
            res.top_text,
            "Guá ū khuànn liáu, li̍k-sú kèr-tîng lóng bat tha̍k--kèr"
        );
        assert_eq!(res.bottom_text, "我有看了，歷史過程攏捌讀--過");

        // 2. han-top with neutral tone token
        let han_top = convert_kipan_text("讀 (tha̍k) 過 (--kèr)", true, "auto");
        assert_eq!(han_top.detected_order, "han-top");
        assert_eq!(han_top.top_text, "讀過");
        assert_eq!(han_top.bottom_text, "tha̍k--kèr");

        // 3. Consecutive and multiple neutral tones across clauses
        let multi = convert_kipan_text(
            "Guá (我) tha̍k (讀) --kèr (--過) --ah (--矣), kóng (講) --tshut-lâi (--出來)",
            true,
            "auto",
        );
        assert_eq!(multi.top_text, "Guá tha̍k--kèr--ah, kóng--tshut-lâi");
        assert_eq!(multi.bottom_text, "我讀--過--矣，講--出來");

        // 4. Already no space & internal space inside a single token
        let tight = convert_kipan_text("讀過 (tha̍k--kèr)", true, "auto");
        assert_eq!(tight.top_text, "讀過");
        assert_eq!(tight.bottom_text, "tha̍k--kèr");

        let spaced_inside = convert_kipan_text("讀過 (tha̍k --kèr)", true, "auto");
        assert_eq!(spaced_inside.top_text, "讀過");
        assert_eq!(spaced_inside.bottom_text, "tha̍k--kèr");

        let spaced_rom_top = convert_kipan_text("tha̍k --kèr (讀--過)", true, "auto");
        assert_eq!(spaced_rom_top.top_text, "tha̍k--kèr");
        assert_eq!(spaced_rom_top.bottom_text, "讀--過");

        // 5. Sentence-initial and standalone `--`
        let leading = convert_kipan_text("--kèr (--過) tha̍k (讀)", true, "auto");
        assert_eq!(leading.top_text, "--kèr tha̍k");
        assert_eq!(leading.bottom_text, "--過讀");

        let solo_leading = convert_kipan_text("過 (--kèr)", true, "auto");
        assert_eq!(solo_leading.top_text, "過");
        assert_eq!(solo_leading.bottom_text, "--kèr");

        let standalone = convert_kipan_text("讀 (tha̍k) -- (--) 過 (kèr)", true, "auto");
        assert_eq!(standalone.top_text, "讀--過");
        assert_eq!(standalone.bottom_text, "tha̍k--kèr");

        let bare = convert_kipan_text("-- (--)", true, "auto");
        assert_eq!(bare.top_text, "--");
        assert_eq!(bare.bottom_text, "--");

        // 6. After closing quote
        let quoted = convert_kipan_text("「讀 (tha̍k)」過 (--kèr)", true, "auto");
        assert_eq!(quoted.top_text, "「讀」過");
        assert_eq!(quoted.bottom_text, "\"tha̍k\"--kèr");

        // 7. Chinese em-dash `——` converted to `--` has no surrounding spaces on either line
        let dash = convert_kipan_text("好 (hò) —— 壞 (fài)", true, "auto");
        assert_eq!(dash.top_text, "好——壞");
        assert_eq!(dash.bottom_text, "hò--fài");

        let dash_after_note = convert_kipan_text("好 (hò)（註） —— 壞 (fài)", true, "auto");
        assert_eq!(dash_after_note.top_text, "好（註）——壞");
        assert_eq!(dash_after_note.bottom_text, "hò (註)--fài");

        let dash_rom_top = convert_kipan_text("hò (好) —— fài (壞)", true, "auto");
        assert_eq!(dash_rom_top.detected_order, "rom-top");
        assert_eq!(dash_rom_top.top_text, "hò--fài");
        assert_eq!(dash_rom_top.bottom_text, "好——壞");

        // 8. Neutral ASCII text before `--` also removes spaces around `--` on both lines
        let neutral_han = convert_kipan_text("v0.0.5 --kèr (--過)", true, "auto");
        assert_eq!(neutral_han.top_text, "v0.0.5--kèr");
        assert_eq!(neutral_han.bottom_text, "v0.0.5--過");
    }

    #[test]
    fn double_hyphen_strips_both_sides_on_both_lines_and_plain_text() {
        // 1. Han-top neutral `--` with spaces around it or attached to Hanji
        let spaced = convert_kipan_text("了解 (liáu-kái) -- 矣 (ah)", true, "auto");
        assert_eq!(spaced.detected_order, "han-top");
        assert_eq!(spaced.top_text, "了解--矣");
        assert_eq!(spaced.bottom_text, "liáu-kái--ah");

        let attached = convert_kipan_text("了解 (liáu-kái) --矣 (ah)", true, "auto");
        assert_eq!(attached.detected_order, "han-top");
        assert_eq!(attached.top_text, "了解--矣");
        assert_eq!(attached.bottom_text, "liáu-kái--ah");

        // 2. Avoid `----` when both outside Hanji and inside romanization start with `--`
        let both_marked = convert_kipan_text("了解 (liáu-kái) --矣 (--ah)", true, "auto");
        assert_eq!(both_marked.detected_order, "han-top");
        assert_eq!(both_marked.top_text, "了解--矣");
        assert_eq!(both_marked.bottom_text, "liáu-kái--ah");

        let both_marked_spaced = convert_kipan_text("了解 (liáu-kái) -- 矣 (--ah)", true, "auto");
        assert_eq!(both_marked_spaced.top_text, "了解--矣");
        assert_eq!(both_marked_spaced.bottom_text, "liáu-kái--ah");

        // 3. Rom-top standalone `-- (--)` and attached `--kèr (--過)` / `-- ah (--矣)`
        let rom_standalone = convert_kipan_text("tha̍k (讀) -- (--) kèr (過)", true, "auto");
        assert_eq!(rom_standalone.detected_order, "rom-top");
        assert_eq!(rom_standalone.top_text, "tha̍k--kèr");
        assert_eq!(rom_standalone.bottom_text, "讀--過");

        let rom_attached = convert_kipan_text("tha̍k (讀) --kèr (--過)", true, "auto");
        assert_eq!(rom_attached.detected_order, "rom-top");
        assert_eq!(rom_attached.top_text, "tha̍k--kèr");
        assert_eq!(rom_attached.bottom_text, "讀--過");

        let rom_neutral = convert_kipan_text("liáu-kái (了解) -- ah (矣)", true, "auto");
        assert_eq!(rom_neutral.detected_order, "rom-top");
        assert_eq!(rom_neutral.top_text, "liáu-kái--ah");
        assert_eq!(rom_neutral.bottom_text, "了解--矣");

        let rom_both_marked = convert_kipan_text("liáu-kái (了解) -- ah (--矣)", true, "auto");
        assert_eq!(rom_both_marked.detected_order, "rom-top");
        assert_eq!(rom_both_marked.top_text, "liáu-kái--ah");
        assert_eq!(rom_both_marked.bottom_text, "了解--矣");

        // 4. Plain text lines without brackets also strip horizontal spaces around exact `--`
        let plain_taigi = convert_kipan_text(
            "Guá ū khuànn liáu, li̍k-sú kèr-tîng lóng bat tha̍k --kèr",
            true,
            "auto",
        );
        assert_eq!(
            plain_taigi.top_text,
            "Guá ū khuànn liáu, li̍k-sú kèr-tîng lóng bat tha̍k--kèr"
        );
        assert_eq!(
            plain_taigi.bottom_text,
            "Guá ū khuànn liáu, li̍k-sú kèr-tîng lóng bat tha̍k--kèr"
        );

        let plain_ws = convert_kipan_text("了解\u{3000}--\t矣\u{00A0}-- 過", true, "auto");
        assert_eq!(plain_ws.top_text, "了解--矣--過");
        assert_eq!(plain_ws.bottom_text, "了解--矣--過");

        // 5. Triple hyphens `---` and single hyphens `-` keep surrounding spaces untouched
        let plain_triple = convert_kipan_text("a --- b - c", true, "auto");
        assert_eq!(plain_triple.top_text, "a --- b - c");
        assert_eq!(plain_triple.bottom_text, "a --- b - c");

        let han_triple = convert_kipan_text("讀 (tha̍k) --- 過 (kèr)", true, "auto");
        assert_eq!(han_triple.top_text, "讀 --- 過");
        assert_eq!(han_triple.bottom_text, "tha̍k --- kèr");

        let rom_triple = convert_kipan_text("tha̍k (讀) --- kèr (過)", true, "auto");
        assert_eq!(rom_triple.detected_order, "rom-top");
        assert_eq!(rom_triple.top_text, "tha̍k --- kèr");
        assert_eq!(rom_triple.bottom_text, "讀 --- 過");
    }

    #[test]
    fn arabic_digit_entries_spacing_and_adjacent_hyphenation() {
        // 1. Single Arabic digit between Hanji (all bracket styles, ruby, and rom-top)
        for input in [
            "第 [tì] 1 [ìd] 個 [ge]",
            "第 (tì) 1 (ìd) 個 (ge)",
            "第 {tì} 1 {ìd} 個 {ge}",
            "<ruby>第<rt>tì</rt></ruby><ruby>1<rt>ìd</rt></ruby><ruby>個<rt>ge</rt></ruby>",
        ] {
            let res = convert_kipan_text(input, false, "auto");
            assert_eq!(res.detected_order, "han-top", "input: {input}");
            assert_eq!(res.top_text, "第 1 個", "input: {input}");
            assert_eq!(res.bottom_text, "tì ìd ge", "input: {input}");
        }

        let rom_single = convert_kipan_text("tì [第] ìd [1] ge [個]", false, "auto");
        assert_eq!(rom_single.detected_order, "rom-top");
        assert_eq!(rom_single.top_text, "tì ìd ge");
        assert_eq!(rom_single.bottom_text, "第 1 個");

        // 2. Adjacent Arabic-digit entries concatenate digits and hyphenate romanization
        for input in [
            "1 [ìd] 8 [bàd] 5 [ǹg] 9 [giù]",
            "1 (ìd) 8 (bàd) 5 (ǹg) 9 (giù)",
        ] {
            let res = convert_kipan_text(input, false, "auto");
            assert_eq!(res.detected_order, "han-top", "input: {input}");
            assert_eq!(res.top_text, "1859", "input: {input}");
            assert_eq!(res.bottom_text, "ìd-bàd-ǹg-giù", "input: {input}");
        }

        let rom_digits = convert_kipan_text("ìd [1] bàd [8] ǹg [5] giù [9]", false, "auto");
        assert_eq!(rom_digits.detected_order, "rom-top");
        assert_eq!(rom_digits.top_text, "ìd-bàd-ǹg-giù");
        assert_eq!(rom_digits.bottom_text, "1859");

        let three_digits = convert_kipan_text("1 [ìd] 2 [ngi] 3 [sám]", false, "auto");
        assert_eq!(three_digits.detected_order, "han-top");
        assert_eq!(three_digits.top_text, "123");
        assert_eq!(three_digits.bottom_text, "ìd-ngi-sám");

        // 3. Adjacent Arabic digits surrounded by Hanji (both directions)
        let han_wrap = convert_kipan_text("第 [tì] 1 [ìd] 2 [ngi] 3 [sám] 個 [ge]", false, "auto");
        assert_eq!(han_wrap.detected_order, "han-top");
        assert_eq!(han_wrap.top_text, "第 123 個");
        assert_eq!(han_wrap.bottom_text, "tì ìd-ngi-sám ge");

        let rom_wrap = convert_kipan_text(
            "tì [第] ìd [1] bàd [8] ǹg [5] giù [9] ge [個]",
            false,
            "auto",
        );
        assert_eq!(rom_wrap.detected_order, "rom-top");
        assert_eq!(rom_wrap.top_text, "tì ìd-bàd-ǹg-giù ge");
        assert_eq!(rom_wrap.bottom_text, "第 1859 個");

        // 4. Punctuation and quotes adjacent to Arabic digits (no extra spaces, no hyphen)
        let comma = convert_kipan_text("1 [ìd]，2 [ngi]，3 [sám]", false, "auto");
        assert_eq!(comma.top_text, "1，2，3");
        assert_eq!(comma.bottom_text, "ìd, ngi, sám");

        let dunhao = convert_kipan_text("1 [ìd] 、 2 [ngi]", false, "auto");
        assert_eq!(dunhao.top_text, "1、2");
        assert_eq!(dunhao.bottom_text, "ìd, ngi");

        let quoted_mid = convert_kipan_text("第 [tì]「1 [ìd]」個 [ge]", false, "auto");
        assert_eq!(quoted_mid.top_text, "第「1」個");
        assert_eq!(quoted_mid.bottom_text, "tì \"ìd\" ge");

        let quoted_adj = convert_kipan_text("「1 [ìd]」2 [ngi]", false, "auto");
        assert_eq!(quoted_adj.top_text, "「1」2");
        assert_eq!(quoted_adj.bottom_text, "\"ìd\" ngi");

        let open_quote_adj = convert_kipan_text("1 [ìd]「2 [ngi]」", false, "auto");
        assert_eq!(open_quote_adj.top_text, "1「2」");
        assert_eq!(open_quote_adj.bottom_text, "ìd \"ngi\"");

        let tilde = convert_kipan_text("1 [ìd] ～ 2 [ngi]", false, "auto");
        assert_eq!(tilde.top_text, "1～2");
        assert_eq!(tilde.bottom_text, "ìd~ngi");

        let slash = convert_kipan_text("1 [ìd] / 2 [ngi]", false, "auto");
        assert_eq!(slash.top_text, "1／2");
        assert_eq!(slash.bottom_text, "ìd/ngi");

        // 5. Multi-digit Arabic entries
        let multi_adj = convert_kipan_text("12 [siib-ngi] 3 [sám]", false, "auto");
        assert_eq!(multi_adj.top_text, "123");
        assert_eq!(multi_adj.bottom_text, "siib-ngi-sám");

        let year_only = convert_kipan_text("2026 [ngi-lǎng-ngi-liùg]", false, "auto");
        assert_eq!(year_only.top_text, "2026");
        assert_eq!(year_only.bottom_text, "ngi-lǎng-ngi-liùg");

        let year_month = convert_kipan_text(
            "2026 [ngi-lǎng-ngi-liùg] 年 [ngiǎn] 12 [siib-ngi] 月 [ngièd]",
            false,
            "auto",
        );
        assert_eq!(year_month.top_text, "2026 年 12 月");
        assert_eq!(
            year_month.bottom_text,
            "ngi-lǎng-ngi-liùg ngiǎn siib-ngi ngièd"
        );

        // 6. Neutral prefixes, parenthetical notes, and `--` before Arabic-digit entries
        let py = convert_kipan_text("Python 1 [ìd] 個 [ge]", false, "auto");
        assert_eq!(py.top_text, "Python 1 個");
        assert_eq!(py.bottom_text, "Python ìd ge");

        let iphone_ann = convert_kipan_text("iPhone 16 [siib-liùg] 好 [hò]", false, "auto");
        assert_eq!(iphone_ann.top_text, "iPhone 16 好");
        assert_eq!(iphone_ann.bottom_text, "iPhone siib-liùg hò");

        let note_between = convert_kipan_text("1 [ìd] (註) 2 [ngi]", false, "auto");
        assert_eq!(note_between.top_text, "1（註）2");
        assert_eq!(note_between.bottom_text, "ìd (註) ngi");

        let double_hyphen_between = convert_kipan_text("1 [ìd] -- 2 [ngi]", false, "auto");
        assert_eq!(double_hyphen_between.top_text, "1--2");
        assert_eq!(double_hyphen_between.bottom_text, "ìd--ngi");

        // 7. Negative controls: Hanji numerals, unannotated neutral numbers, dates/times, toneless rom-top
        let han_num = convert_kipan_text("一 [ìd] 八 [bàd]", false, "auto");
        assert_eq!(han_num.top_text, "一八");
        assert_eq!(han_num.bottom_text, "ìd bàd");

        let neutral_nums = convert_kipan_text("第 [tì] 1 2 個 [ge]", false, "auto");
        assert_eq!(neutral_nums.top_text, "第 1 2 個");
        assert_eq!(neutral_nums.bottom_text, "tì 1 2 ge");

        let date_time = convert_kipan_text("2026-12-20 好 [hò] 12:30 食 [siid]", false, "auto");
        assert_eq!(date_time.top_text, "2026-12-20 好 12:30 食");
        assert_eq!(date_time.bottom_text, "2026-12-20 hò 12:30 siid");

        let toneless_rom_multi = convert_kipan_text("siib ngi [12]", false, "auto");
        assert_eq!(toneless_rom_multi.detected_order, "rom-top");
        assert_eq!(toneless_rom_multi.top_text, "siib ngi");
        assert_eq!(toneless_rom_multi.bottom_text, "12");

        // 8. Prefixed rom-top and multiline mixed-script order safety
        let prefixed_rom = convert_kipan_text("試驗：ìd [1] bàd [8]", false, "auto");
        assert_eq!(prefixed_rom.detected_order, "rom-top");
        assert_eq!(prefixed_rom.top_text, "試驗: ìd-bàd");
        assert_eq!(prefixed_rom.bottom_text, "試驗：18");

        let multiline =
            convert_kipan_text("Ngǎi (𠊎)。\n1 [ìd] 8 [bàd] 5 [ǹg] 9 [giù]", false, "auto");
        assert_eq!(multiline.top_lines, vec!["Ngǎi.", "1859"]);
        assert_eq!(multiline.bottom_lines, vec!["𠊎。", "ìd-bàd-ǹg-giù"]);
    }

    #[test]
    fn attached_single_hyphen_and_rom_top_emoji_prefix() {
        // 1. Attached leading/trailing single hyphen on rom_line (rom-top & han-top, () and [])
        for input in [
            "Fàblí (法理) -Gian'guèd (建國) -Pai (派) me (乜) iú (有) Hàgngǐn (客人) 😀",
            "Fàblí [法理] -Gian'guèd [建國] -Pai [派] me [乜] iú [有] Hàgngǐn [客人] 😀",
            "Fàblí (法理)-Gian'guèd (建國)-Pai (派) me (乜) iú (有) Hàgngǐn (客人) 😀",
            "Fàblí- (法理) Gian'guèd- (建國) Pai (派) me (乜) iú (有) Hàgngǐn (客人) 😀",
        ] {
            let res = convert_kipan_text(input, false, "auto");
            assert_eq!(res.detected_order, "rom-top", "input: {input}");
            assert_eq!(
                res.top_text, "Fàblí-Gian'guèd-Pai me iú Hàgngǐn 😀",
                "input: {input}"
            );
            assert_eq!(res.bottom_text, "法理建國派乜有客人 😀", "input: {input}");
        }

        for input in [
            "法理 (Fàblí) 建國 (-Gian'guèd) 派 (-Pai) 乜 (me) 有 (iú) 客人 (Hàgngǐn) 😀",
            "法理 (Fàblí-) 建國 (Gian'guèd-) 派 (Pai) 乜 (me) 有 (iú) 客人 (Hàgngǐn) 😀",
        ] {
            let res = convert_kipan_text(input, false, "auto");
            assert_eq!(res.detected_order, "han-top", "input: {input}");
            assert_eq!(res.top_text, "法理建國派乜有客人 😀", "input: {input}");
            assert_eq!(
                res.bottom_text, "Fàblí-Gian'guèd-Pai me iú Hàgngǐn 😀",
                "input: {input}"
            );
        }

        // 2. Negative controls: standalone ` - `, ` --- `, and neutral-tone `--kèr` remain intact
        let standalone_dash = convert_kipan_text("Fàblí (法理) - Gian'guèd (建國)", false, "auto");
        assert_eq!(standalone_dash.top_text, "Fàblí - Gian'guèd");
        assert_eq!(standalone_dash.bottom_text, "法理 - 建國");

        let standalone_ann =
            convert_kipan_text("Fàblí (法理) - (—) Gian'guèd (建國)", false, "auto");
        assert_eq!(standalone_ann.top_text, "Fàblí - Gian'guèd");
        assert_eq!(standalone_ann.bottom_text, "法理—建國");

        let triple_dash = convert_kipan_text("tha̍k (讀) --- kèr (過)", false, "auto");
        assert_eq!(triple_dash.top_text, "tha̍k --- kèr");
        assert_eq!(triple_dash.bottom_text, "讀 --- 過");

        let neutral_tone = convert_kipan_text("tha̍k (讀) --kèr (--過)", true, "auto");
        assert_eq!(neutral_tone.top_text, "tha̍k--kèr");
        assert_eq!(neutral_tone.bottom_text, "讀--過");

        // 3. rom-top mid-sentence and sentence-start emojis without trailing whitespace (Bug #2)
        let no_space_mid = convert_kipan_text(
            "Fàblí-Gian'guèd-Pai (法理建國派) me (乜) iú (有) Hàgngǐn (客人)😀hò (好)",
            false,
            "auto",
        );
        assert_eq!(
            no_space_mid.top_text,
            "Fàblí-Gian'guèd-Pai me iú Hàgngǐn 😀 hò"
        );
        assert_eq!(no_space_mid.bottom_text, "法理建國派乜有客人 😀 好");

        let emoji_full_comma = convert_kipan_text(
            "Fàblí-Gian'guèd-Pai (法理建國派) me (乜) iú (有) Hàgngǐn (客人) 😀，hò (好)",
            false,
            "auto",
        );
        assert_eq!(
            emoji_full_comma.top_text,
            "Fàblí-Gian'guèd-Pai me iú Hàgngǐn 😀, hò"
        );
        assert_eq!(emoji_full_comma.bottom_text, "法理建國派乜有客人 😀，好");

        for (input, exp_top, exp_bottom) in [
            ("Hàgngǐn (客人) 😀,hò (好)", "Hàgngǐn 😀, hò", "客人 😀，好"),
            (
                "Hàgngǐn (客人) 😀。hò (好)",
                "Hàgngǐn 😀. hò",
                "客人 😀。好",
            ),
            (
                "Hàgngǐn (客人) 😀！hò (好)",
                "Hàgngǐn 😀! hò",
                "客人 😀！好",
            ),
            ("😀hò (好)", "😀 hò", "😀 好"),
            (
                "Hàgngǐn (客人) 😀，-Gian'guèd (建國)",
                "Hàgngǐn 😀, -Gian'guèd",
                "客人 😀，建國",
            ),
            ("me (乜) 👍🏽hò (好)", "me 👍🏽 hò", "乜 👍🏽 好"),
            ("me (乜) ❤️hò (好)", "me ❤️ hò", "乜 ❤️ 好"),
            ("me (乜) 🇹🇼hò (好)", "me 🇹🇼 hò", "乜 🇹🇼 好"),
            ("me (乜) 👨‍👩‍👧‍👦，hò (好)", "me 👨‍👩‍👧‍👦, hò", "乜 👨‍👩‍👧‍👦，好"),
        ] {
            let res = convert_kipan_text(input, false, "auto");
            assert_eq!(res.detected_order, "rom-top", "input: {input}");
            assert_eq!(res.top_text, exp_top, "input: {input}");
            assert_eq!(res.bottom_text, exp_bottom, "input: {input}");
        }

        // 4. Alphanumeric neutral tokens (5G, 3C, v0.0.5) must not be split in rom-top
        let ascii_tok = convert_kipan_text("5G hò (好) 3C hò (好) v0.0.5 hò (好)", false, "auto");
        assert_eq!(ascii_tok.detected_order, "rom-top");
        assert_eq!(ascii_tok.top_text, "5G hò 3C hò v0.0.5 hò");
        assert_eq!(ascii_tok.bottom_text, "5G 好 3C 好 v0.0.5 好");
    }

    #[test]
    fn extract_target_after_unicode_line_separators_does_not_panic() {
        for sep in ['\u{2028}', '\u{2029}'] {
            let text = format!("前一段{sep}我 (ngai)");
            let target = extract_convertible_target(&text).expect("annotated paragraph");
            assert_eq!(target.text, "我 (ngai)");
            assert_eq!(
                target.delete_before_utf16_len,
                "我 (ngai)".encode_utf16().count()
            );
            // Ending on the separator itself leaves an empty paragraph, also without a panic.
            let _ = extract_convertible_target(&format!("我 (ngai){sep}"));
        }
    }

    #[test]
    fn long_unspaced_ascii_token_converts_in_linear_time() {
        // Was super-polynomial: 800 letters took seconds, enough to freeze the keyboard.
        let input = format!("{} ngai (我)", "a".repeat(4000));
        let started = std::time::Instant::now();
        let _ = convert_kipan_text(&input, false, "auto");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn syllable_segmentation_unchanged_by_length_bound() {
        assert!(can_segment_hakfa_ascii("ngai"));
        assert!(can_segment_hakfa_ascii("hagngin"));
        assert!(can_segment_hakfa_ascii("ngiongbboi"));
        assert!(!can_segment_hakfa_ascii("xyzq"));
        assert!(!can_segment_hakfa_ascii(""));
    }
    #[test]
    fn combined_text_separates_multi_line_blocks_with_a_blank_line() {
        let single = convert_kipan_text("我 (ngai)", false, "auto");
        assert_eq!(
            single.combined_text,
            format!("{}\n{}", single.top_text, single.bottom_text)
        );
        let multi = convert_kipan_text("我 (ngai)\n你 (ngi)", false, "auto");
        assert_eq!(multi.top_lines.len(), 2);
        assert_eq!(
            multi.combined_text,
            format!("{}\n\n{}", multi.top_text, multi.bottom_text)
        );
    }
}
