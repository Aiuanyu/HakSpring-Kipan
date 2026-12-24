package com.siansiansu.taigikeyboard.ime.dictionary

import com.siansiansu.taigikeyboard.engine.ActiveLect
import java.net.URLEncoder

/**
 * Hakfa fork: builds the HakSpring (客源翠) web lookup URL. Upstream's two Taigi
 * dictionaries (MOE, Chhoe Taigi) are gone: a HagPinPlus reading spells nothing there.
 * Twin of the desktops' `external_lookup.rs`.
 */
object ExternalLookupURLBuilder {
    /** HakSpring web lookup URL to play audio and view full examples; [lectId] is a `gloss.db` lect id. */
    fun hakspringURL(
        word: String,
        lectId: String? = null,
    ): String =
        hakspringURL(
            word,
            when (lectId) {
                "namxiian" -> ActiveLect.NAMXIIAN
                "hoiliug" -> ActiveLect.HOILIUG
                "taibu" -> ActiveLect.TAIBU
                "ngiaupin" -> ActiveLect.NGIAUPIN
                "zhioon" -> ActiveLect.ZHIOON
                else -> ActiveLect.XIIEN
            },
        )

    /** The same page for a lect code ([ActiveLect]); `kiong` takes the site's own lect codes. */
    fun hakspringURL(
        word: String,
        lect: Int,
    ): String {
        // `URLEncoder` is form encoding (space = `+`); a plain query value wants `%20`.
        val encodedWord = URLEncoder.encode(word, "UTF-8").replace("+", "%20")
        val kiongParam =
            when (lect) {
                ActiveLect.NAMXIIAN -> "na"
                ActiveLect.HOILIUG -> "ha"
                ActiveLect.TAIBU -> "da"
                ActiveLect.NGIAUPIN -> "rh"
                ActiveLect.ZHIOON -> "zh"
                else -> "si"
            }
        return "https://hakspring.pages.dev/?musiid=hak&ca=$encodedWord&kiong=$kiongParam"
    }
}
