package com.siansiansu.taigikeyboard.engine

import android.content.Context
import android.content.SharedPreferences
import org.json.JSONObject

/**
 * Hakfa fork: bundled release notes loader (`assets/changelog/kipan-releases.json`)
 * and post-upgrade banner state.
 */
data class ReleaseNoteSection(
    val kind: String,
    val items: List<String>,
)

data class ReleaseNoteEntry(
    val version: String,
    val date: String,
    val title: String,
    val sections: List<ReleaseNoteSection>,
)

object ReleaseNotesStore {
    private const val ASSET_NAME = "kipan-releases.json"

    @Volatile
    private var cached: List<ReleaseNoteEntry>? = null

    fun load(context: Context): List<ReleaseNoteEntry> {
        cached?.let { return it }
        val entries = try {
            context.assets.open(ASSET_NAME).bufferedReader().use { reader ->
                decode(reader.readText())
            }
        } catch (_: Exception) {
            emptyList()
        }
        cached = entries
        return entries
    }

    fun decode(jsonText: String): List<ReleaseNoteEntry> {
        val root = JSONObject(jsonText)
        val releases = root.optJSONArray("releases") ?: return emptyList()
        return buildList {
            for (i in 0 until releases.length()) {
                val obj = releases.optJSONObject(i) ?: continue
                val version = obj.optString("version", "").trim()
                if (version.isEmpty()) continue
                val date = obj.optString("date", "")
                val title = obj.optString("title", "")
                val sectionsArray = obj.optJSONArray("sections")
                val sections = buildList {
                    if (sectionsArray != null) {
                        for (j in 0 until sectionsArray.length()) {
                            val secObj = sectionsArray.optJSONObject(j) ?: continue
                            val kind = secObj.optString("kind", "fixed")
                            val itemsArray = secObj.optJSONArray("items") ?: continue
                            val items = buildList {
                                for (k in 0 until itemsArray.length()) {
                                    val item = itemsArray.optString(k, "").trim()
                                    if (item.isNotEmpty()) add(item)
                                }
                            }
                            if (items.isNotEmpty()) {
                                add(ReleaseNoteSection(kind = kind, items = items))
                            }
                        }
                    }
                }
                add(ReleaseNoteEntry(version = version, date = date, title = title, sections = sections))
            }
        }
    }

    /** Strips SemVer build metadata (`+dev-...`) so `0.0.7+dev-20261130` matches `0.0.7`. */
    fun baseVersion(version: String): String =
        version.substringBefore('+').trim()
}

object ReleaseNotesBannerState {
    private const val PREFS_NAME = "kipan_release_notes"
    const val KEY_LAST_SEEN_VERSION = "lastSeenChangelogVersion"

    fun shouldShowBanner(context: Context, installedVersion: String): Boolean {
        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        return shouldShowBanner(
            installedVersion = installedVersion,
            lastSeenVersion = prefs.getString(KEY_LAST_SEEN_VERSION, null),
            writeVersion = { prefs.edit().putString(KEY_LAST_SEEN_VERSION, it).apply() },
        )
    }

    fun markSeen(context: Context, installedVersion: String) {
        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val base = ReleaseNotesStore.baseVersion(installedVersion)
        if (base.isNotEmpty()) {
            prefs.edit().putString(KEY_LAST_SEEN_VERSION, base).apply()
        }
    }

    internal fun shouldShowBanner(
        installedVersion: String,
        lastSeenVersion: String?,
        writeVersion: (String) -> Unit,
    ): Boolean {
        val currentBase = ReleaseNotesStore.baseVersion(installedVersion)
        if (currentBase.isEmpty()) return false
        if (lastSeenVersion.isNullOrEmpty()) {
            writeVersion(currentBase)
            return false
        }
        return lastSeenVersion != currentBase
    }
}
