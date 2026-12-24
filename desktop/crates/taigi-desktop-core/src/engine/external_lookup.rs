//! Hakfa fork: the web dictionary a search result can be looked up in — HakSpring
//! (客源翠), in the lect the search was made in. Upstream's two Taigi dictionaries
//! (MOE, ChhoeTaigi) are gone: a HagPinPlus reading spells nothing there. Twin of
//! Android `ExternalLookupURLBuilder.kt`.

use crate::settings::Lect;

/// HakSpring's search URL for `word` (Hanji, or a HagPinPlus reading) in `lect`;
/// `None` when there is nothing to look up.
pub fn hakspring_url(word: &str, lect: Lect) -> Option<String> {
    let word = word.trim();
    if word.is_empty() {
        return None;
    }
    Some(format!(
        "https://hakspring.pages.dev/?musiid=hak&ca={}&kiong={}",
        percent_encode(word),
        kiong(lect)
    ))
}

/// The lect code of the site's `kiong` parameter (its `DIALECT_CODE_TO_NAME`).
const fn kiong(lect: Lect) -> &'static str {
    match lect {
        Lect::Xiien => "si",
        Lect::Namxiian => "na",
        Lect::Hoiliug => "ha",
        Lect::Taibu => "da",
        Lect::Ngiaupin => "rh",
        Lect::Zhioon => "zh",
    }
}

/// Percent-encoding for a query value: unreserved characters kept,
/// everything else (including `+`, `/`, `&`, `=` and non-ASCII) encoded as
/// UTF-8.
fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_url_carries_the_word_and_the_lect() {
        for (lect, kiong) in [
            (Lect::Xiien, "si"),
            (Lect::Namxiian, "na"),
            (Lect::Hoiliug, "ha"),
            (Lect::Taibu, "da"),
            (Lect::Ngiaupin, "rh"),
            (Lect::Zhioon, "zh"),
        ] {
            assert_eq!(
                hakspring_url("便當", lect),
                Some(format!(
                    "https://hakspring.pages.dev/?musiid=hak&ca=%E4%BE%BF%E7%95%B6&kiong={kiong}"
                ))
            );
        }
        // Outside the BMP: four UTF-8 bytes.
        assert_eq!(
            hakspring_url("𠊎", Lect::Xiien).as_deref(),
            Some("https://hakspring.pages.dev/?musiid=hak&ca=%F0%A0%8A%8E&kiong=si")
        );
        assert_eq!(hakspring_url(" ", Lect::Xiien), None);
    }
}
