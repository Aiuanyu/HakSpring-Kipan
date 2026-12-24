//! The Dictionary Search page's lookup: the custom dictionary first, then the
//! engine's dictionaries under the user's source toggles, in the page's
//! order. One lookup for the Windows and Linux settings windows. Twin of
//! iOS `DictionarySearchService.swift`.

use super::bridge::app_config;
use super::phonetics::syllable_joiner_display;
use super::user_data::search_custom_entries;
use super::{
    dictionary_filters, hakspring_url, is_hanji, search_by_hanji, search_with_sources, tl_to_poj,
    DictionarySource, ALL_SOURCES_ENABLED_SEARCH_BITMASK,
};
use crate::settings::{keys, InputMode, Lect, SettingsDocument};

/// `DictionarySearchService.resultLimit`.
const RESULT_LIMIT: u32 = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResultId {
    System(i64),
    Custom(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DictionarySearchResult {
    pub id: ResultId,
    /// The romanization as the current mode spells it, its syllables
    /// separated as the Syllable Separator setting asks.
    pub roman: String,
    /// The stored reading the web dictionary is asked with when the row has
    /// no Hanji; `None` for a custom entry (no lookup menu).
    pub lookup_tl: Option<String>,
    pub hanji: Option<String>,
    pub sources: Vec<DictionarySource>,
    /// Hakfa fork: the lect the search was made in.
    pub lect: Lect,
}

impl DictionarySearchResult {
    /// A stable identity for the row: a replaced result list must not
    /// reuse the native node — or the menu — of a different word.
    pub fn key(&self) -> String {
        match &self.id {
            ResultId::System(id) => format!("system:{id}"),
            ResultId::Custom(id) => format!("custom:{id}"),
        }
    }

    /// Hakfa fork: the row's HakSpring page, asked by Hanji, else by reading.
    pub fn hakspring_url(&self) -> Option<String> {
        let reading = self.lookup_tl.as_deref()?;
        let word = self.hanji.as_deref().filter(|hanji| !hanji.is_empty());
        hakspring_url(word.unwrap_or(reading), self.lect)
    }
}

/// Every hit for `query`: custom entries (never for a hanji query), then
/// the system rows sorted the page's way.
pub fn search(query: &str, settings: &SettingsDocument) -> Vec<DictionarySearchResult> {
    if query.is_empty() {
        return Vec::new();
    }
    let mode: InputMode = settings.choice(&keys::INPUT_MODE);
    let toggles = settings.dictionary_sources();
    let filters = dictionary_filters(&toggles);
    let is_hanji_query = is_hanji(query);
    let sources_bitmask = filters
        .as_ref()
        .map_or(ALL_SOURCES_ENABLED_SEARCH_BITMASK, |filters| {
            filters.dictionary_filter_bitmask
        });
    let rows = if is_hanji_query {
        search_by_hanji(query, mode, RESULT_LIMIT, sources_bitmask)
    } else {
        search_with_sources(query, mode, RESULT_LIMIT, sources_bitmask)
    };
    // The engine owns the order (corpus order, MOE rows first — `lexicon::search`).
    let system: Vec<DictionarySearchResult> = rows
        .into_iter()
        .map(|row| {
            let mut sources = row.sources;
            // Badges only for sources the user has on.
            if let Some(filters) = &filters {
                sources.retain(|source| filters.enabled_sources.contains(source));
            }
            DictionarySearchResult {
                id: ResultId::System(row.id),
                roman: display_roman(&row.roman, mode),
                lookup_tl: Some(row.roman),
                hanji: row.hanji,
                sources,
                lect: toggles.lect,
            }
        })
        .collect();
    let mut results = if is_hanji_query {
        Vec::new()
    } else {
        custom_results(query, settings, mode, toggles.lect)
    };
    results.extend(system);
    separate_syllables(&mut results, settings);
    results
}

/// Hakfa fork: every row's romanization with the Syllable Separator setting
/// applied, as the candidate window writes it. Display only: the lookup reads
/// `lookup_tl`.
fn separate_syllables(results: &mut [DictionarySearchResult], settings: &SettingsDocument) {
    let config = app_config(&settings.engine_settings());
    let Some(joiner) = config.rendered_syllable_joiner() else {
        return;
    };
    for result in results.iter_mut().filter(|row| row.roman.contains('-')) {
        if let Some(roman) = syllable_joiner_display(&result.roman, joiner) {
            result.roman = roman;
        }
    }
}

fn display_roman(tl: &str, mode: InputMode) -> String {
    match mode {
        InputMode::Poj => tl_to_poj(tl).unwrap_or_else(|| tl.to_owned()),
        // TL under TPS, as iOS shows (`DictionarySearchService.swift`); the
        // search itself still reads the `tps:` family (`wire_input_mode`).
        InputMode::Tl | InputMode::Tps => tl.to_owned(),
    }
}

/// The custom entries the query finds the way the keyboard does (the
/// engine derives the key and prefix-matches it); none when the custom
/// dictionary is off or the engine could not answer.
fn custom_results(
    query: &str,
    settings: &SettingsDocument,
    mode: InputMode,
    lect: Lect,
) -> Vec<DictionarySearchResult> {
    if !settings.bool(&keys::IS_CUSTOM_DICT_ENABLED) {
        return Vec::new();
    }
    search_custom_entries(query, mode, RESULT_LIMIT as usize)
        .unwrap_or_default()
        .into_iter()
        .map(|entry| DictionarySearchResult {
            id: ResultId::Custom(entry.id),
            roman: entry.roman,
            lookup_tl: None,
            hanji: (!entry.hanji.is_empty()).then_some(entry.hanji),
            sources: vec![DictionarySource::Custom],
            lect,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::SyllableSeparator;

    fn row(roman: &str, hanji: Option<&str>) -> DictionarySearchResult {
        DictionarySearchResult {
            id: ResultId::System(1),
            roman: roman.to_owned(),
            lookup_tl: Some(roman.to_owned()),
            hanji: hanji.map(str::to_owned),
            sources: vec![DictionarySource::Kautian],
            lect: Lect::Hoiliug,
        }
    }

    #[test]
    fn the_romanization_follows_the_syllable_separator_and_the_lookup_does_not() {
        for (separator, expected) in [
            (SyllableSeparator::None, "hagfa"),
            (SyllableSeparator::Space, "hag fa"),
            (SyllableSeparator::Hyphen, "hag-fa"),
        ] {
            let mut settings = SettingsDocument::default();
            settings.set_choice(&keys::SYLLABLE_SEPARATOR, separator);
            let mut rows = [row("hag-fa", None)];
            separate_syllables(&mut rows, &settings);
            assert_eq!(rows[0].roman, expected);
            assert_eq!(rows[0].lookup_tl.as_deref(), Some("hag-fa"));
        }
    }

    #[test]
    fn a_row_is_looked_up_by_hanji_then_by_reading_and_a_custom_entry_never() {
        let url = |row: &DictionarySearchResult| row.hakspring_url();
        assert_eq!(
            url(&row("hag-fa", Some("客話"))).as_deref(),
            Some("https://hakspring.pages.dev/?musiid=hak&ca=%E5%AE%A2%E8%A9%B1&kiong=ha")
        );
        assert_eq!(
            url(&row("hag-fa", None)).as_deref(),
            Some("https://hakspring.pages.dev/?musiid=hak&ca=hag-fa&kiong=ha")
        );
        let custom = DictionarySearchResult {
            lookup_tl: None,
            ..row("hag-fa", Some("客話"))
        };
        assert_eq!(url(&custom), None);
    }
}
