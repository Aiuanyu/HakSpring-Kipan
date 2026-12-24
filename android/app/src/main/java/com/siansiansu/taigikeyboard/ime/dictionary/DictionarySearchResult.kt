// region Shared-Core Candidate
// Pure logic, Kotlin stdlib only. Eligible for cross-platform extraction.
// endregion

package com.siansiansu.taigikeyboard.ime.dictionary

/**
 * Search result with source information for dictionary exploration.
 *
 * [hakspringUrl] delegates to [ExternalLookupURLBuilder] so that URL-formatting
 * logic has one home.
 */
data class DictionarySearchResult(
    val id: Int,
    val roman: String, // Display form (input mode + Syllable Separator)
    val tl: String, // Raw reading from database (looked up when there is no Hanji)
    val hanji: String?,
    val sources: List<DictionarySource>,
    val lect: Int, // Hakfa fork: the lect searched in (`ActiveLect` code)
) {
    companion object {
        /** Sentinel id for rows synthesised from the user's custom dictionary. Mirrors iOS `customDictMarkerId`. */
        const val CUSTOM_DICT_MARKER_ID = -2
    }

    /** The word's HakSpring page in the lect it was found in, by Hanji, else by reading. */
    fun hakspringUrl(): String? {
        val word = hanji?.takeIf { it.isNotBlank() } ?: tl
        return if (word.isBlank()) null else ExternalLookupURLBuilder.hakspringURL(word, lect)
    }
}
