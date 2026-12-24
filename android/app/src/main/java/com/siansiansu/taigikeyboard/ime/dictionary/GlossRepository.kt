package com.siansiansu.taigikeyboard.ime.dictionary

import android.content.Context
import android.database.sqlite.SQLiteDatabase
import java.io.File
import java.io.FileOutputStream

data class GlossEntry(
    val id: Long,
    val word: String,
    val lectId: String,
    val lectName: String,
    val reading: String,
    val gloss: String,
    val synonyms: List<String>,
    val source: String,
    val dialectTags: String,
    val isSynonymHit: Boolean = false,
    val matchedKeyword: String? = null,
)

/**
 * Hakfa fork: Repository for querying assets/dictionaries/gloss.db (SQLite).
 * Supports exact & prefix matching for Hanji headwords and Chinese/Hakfa synonym keywords.
 */
class GlossRepository(
    private val context: Context,
) {
    private val dbFile = File(context.filesDir, "gloss.db")

    /** Records which install the copy in [dbFile] came from, so an app update re-copies it. */
    private val stampFile = File(context.filesDir, "gloss.db.stamp")

    private val database: SQLiteDatabase? by lazy {
        ensureDatabaseCopied()
        try {
            if (dbFile.exists()) {
                SQLiteDatabase.openDatabase(dbFile.path, null, SQLiteDatabase.OPEN_READONLY)
            } else {
                null
            }
        } catch (e: Exception) {
            null
        }
    }

    /**
     * Copies the bundled `gloss.db` out of the APK when there is no copy yet or the copy
     * came from an earlier install (an update ships a new gloss.db). The copy goes through
     * a temporary file and a rename, so an interrupted copy never leaves a truncated
     * database that would be opened forever after.
     */
    private fun ensureDatabaseCopied() {
        val stamp = installStamp()
        val current = runCatching { stampFile.readText() }.getOrNull()
        if (dbFile.exists() && dbFile.length() > 0 && current == stamp) return
        val partial = File(context.filesDir, "gloss.db.partial")
        try {
            context.assets.open("gloss.db").use { input ->
                FileOutputStream(partial).use { output -> input.copyTo(output) }
            }
            if (partial.length() > 0 && partial.renameTo(dbFile)) {
                stampFile.writeText(stamp)
            }
        } catch (ignored: Exception) {
        } finally {
            partial.delete()
        }
    }

    private fun installStamp(): String =
        runCatching {
            context.packageManager
                .getPackageInfo(context.packageName, 0)
                .lastUpdateTime
                .toString()
        }.getOrDefault("")

    /**
     * Look up headwords and synonyms for a given query text.
     * Orders results by "四南海大平安" or places `lectFilter` first if specified.
     */
    fun search(
        query: String,
        lectFilter: String? = null,
    ): List<GlossEntry> {
        val db = database ?: return emptyList()
        return GlossSearch { sql, args ->
            db.rawQuery(sql, args.toTypedArray()).use { cursor ->
                buildList {
                    while (cursor.moveToNext()) add(List(cursor.columnCount) { cursor.getString(it) })
                }
            }
        }.search(query, lectFilter)
    }
}

/**
 * The queries behind [GlossRepository], apart from Android's cursor so a JVM test can run them on
 * a real SQLite database. [select] returns each row as its columns, in SELECT order.
 *
 * Mirrors macOS `GlossRepository.search`.
 */
internal class GlossSearch(
    private val select: (sql: String, args: List<String>) -> List<List<String?>>,
) {
    fun search(
        query: String,
        lectFilter: String? = null,
    ): List<GlossEntry> {
        val trimmed = query.trim()
        if (trimmed.isEmpty()) return emptyList()

        // A word has one entry per reading: (word, lect, reading) is the identity of a result.
        val results = LinkedHashMap<Triple<String, String, String>, GlossEntry>()

        fun collect(
            sql: String,
            args: List<String>,
            isSynonymHit: Boolean = false,
        ) = select(sql, args).forEach { row ->
            val entry = entryOf(row, isSynonymHit)
            results.putIfAbsent(Triple(entry.word, entry.lectId, entry.reading), entry)
        }

        val lectOrder = lectOrderClause(lectFilter)

        // 1. 同形詞精確比對 (Headword exact match)
        collect("SELECT $COLUMNS FROM entries e WHERE e.word = ? ORDER BY $lectOrder, e.id", listOf(trimmed))

        // 2. 同義詞精確反查 (Synonym keyword exact match). The synonyms table knows only the word;
        // e.synonyms tells which of its readings the keyword belongs to.
        collect(
            """
            SELECT $COLUMNS, s.keyword
            FROM synonyms s
            JOIN entries e ON s.word = e.word AND s.lect_id = e.lect_id
            WHERE s.keyword = ? AND instr(',' || e.synonyms || ',', ',' || s.keyword || ',') > 0
            ORDER BY $lectOrder, e.id
            """.trimIndent(),
            listOf(trimmed),
            isSynonymHit = true,
        )

        // 3. 若結果較少，擴展同形前綴查詢 (Prefix match fallback): up to 20 words, each with all its readings
        if (results.keys.distinctBy { it.first to it.second }.size < 5 && trimmed.length >= 2) {
            collect(
                """
                SELECT $COLUMNS
                FROM entries e
                JOIN (
                    SELECT e.word, e.lect_id, MIN(e.id) AS first_id
                    FROM entries e
                    WHERE e.word LIKE ? AND e.word != ?
                    GROUP BY e.word, e.lect_id
                    ORDER BY $lectOrder, first_id
                    LIMIT 20
                ) p ON p.word = e.word AND p.lect_id = e.lect_id
                ORDER BY $lectOrder, p.first_id, e.id
                """.trimIndent(),
                listOf("$trimmed%", trimmed),
            )
        }

        return results.values.toList()
    }

    private fun entryOf(
        row: List<String?>,
        isSynonymHit: Boolean,
    ): GlossEntry {
        fun text(index: Int) = row[index].orEmpty()
        return GlossEntry(
            id = text(0).toLong(),
            word = text(1),
            lectId = text(2),
            lectName = text(3),
            reading = text(4),
            gloss = text(5),
            synonyms = text(6).split(",").filter { it.isNotEmpty() },
            source = text(7),
            dialectTags = text(8),
            isSynonymHit = isSynonymHit,
            matchedKeyword = if (isSynonymHit) text(9) else null,
        )
    }

    /** "四南海大平安", with [lectFilter] first. */
    private fun lectOrderClause(lectFilter: String?): String {
        val order = listOfNotNull(lectFilter) + LECT_ORDER.filter { it != lectFilter }
        val cases = order.withIndex().joinToString(" ") { (rank, lect) -> "WHEN '$lect' THEN $rank" }
        return "CASE e.lect_id $cases ELSE ${order.size} END"
    }

    private companion object {
        const val COLUMNS =
            "e.id, e.word, e.lect_id, e.lect_name, e.reading, e.gloss, e.synonyms, e.source, e.dialect_tags"
        val LECT_ORDER = listOf("xiien", "namxiian", "hoiliug", "taibu", "ngiaupin", "zhioon")
    }
}
