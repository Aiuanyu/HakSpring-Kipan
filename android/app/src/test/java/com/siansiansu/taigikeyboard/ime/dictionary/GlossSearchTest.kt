package com.siansiansu.taigikeyboard.ime.dictionary

import com.siansiansu.taigikeyboard.locateMainSourceRoot
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.sql.Connection
import java.sql.DriverManager

/**
 * Runs the real SQL on `dictionary/tests/fixtures/gloss-fixture.sql`, a few real words of
 * `gloss.db`. macOS `GlossRepositoryTests` asks the same questions of the same fixture.
 */
class GlossSearchTest {
    private lateinit var connection: Connection
    private lateinit var search: GlossSearch

    @Before
    fun openFixture() {
        // <repo>/android/app/src/main/java
        val fixture = locateMainSourceRoot().resolve("../../../../../dictionary/tests/fixtures/gloss-fixture.sql")
        connection = DriverManager.getConnection("jdbc:sqlite::memory:")
        connection.createStatement().use { it.executeUpdate(fixture.readText()) }
        search =
            GlossSearch { sql, args ->
                connection.prepareStatement(sql).use { statement ->
                    args.forEachIndexed { index, arg -> statement.setString(index + 1, arg) }
                    statement.executeQuery().use { rows ->
                        buildList {
                            while (rows.next()) add(List(rows.metaData.columnCount) { rows.getString(it + 1) })
                        }
                    }
                }
            }
    }

    @After
    fun closeFixture() = connection.close()

    private fun readings(
        query: String,
        lect: String,
    ) = search.search(query).filter { it.word == query && it.lectId == lect }.map { it.reading }

    @Test
    fun polyphone_returnsEveryReadingOfEachLect() {
        assertEquals(listOf("hǎng", "hǒng", "hen"), readings("行", "xiien"))
        assertEquals(listOf("hau", "hò"), readings("好", "xiien"))
        assertEquals(listOf("cúng", "cǔng", "qiǔng", "cung", "dong"), readings("重", "xiien"))
        assertEquals(listOf("chùng", "chung", "chiung", "chūng", "diǒng"), readings("重", "hoiliug"))
        assertEquals(listOf("cún"), readings("春", "xiien"))
        assertEquals(listOf("kiěn těu"), readings("拳頭", "xiien"))
        assertEquals(listOf("kiěn těu", "kiǔn těu"), readings("拳頭", "taibu"))
    }

    @Test
    fun regionalReadings_followTheGeneralOnesAndCarryTheirPlace() {
        val entries = search.search("行").filter { it.word == "行" && it.lectId == "ngiaupin" }
        assertEquals(listOf("hang", "hong", "hén", "hàng", "hòng", "hen"), entries.map { it.reading })
        assertEquals(
            listOf("", "", "", "卓蘭　桃園　平鎮", "卓蘭　桃園　平鎮", "卓蘭　平鎮　竹北"),
            entries.map { it.dialectTags },
        )
    }

    @Test
    fun headwordQuery_ordersResultsByLect() {
        val headwords = search.search("飯包").filter { !it.isSynonymHit }
        assertEquals(
            listOf("xiien", "namxiian", "hoiliug", "taibu", "ngiaupin", "zhioon"),
            headwords.map { it.lectId }.distinct(),
        )
        assertEquals("飯包", headwords.first().word)
    }

    @Test
    fun synonymQuery_findsAssociatedHeadwords() {
        val entry = search.search("便當").first()
        assertEquals("飯包", entry.word)
        assertTrue(entry.isSynonymHit)
        assertEquals("便當", entry.matchedKeyword)
    }

    @Test
    fun synonymQuery_returnsOnlyTheReadingWithThatMeaning() {
        assertEquals(listOf("hò"), search.search("良好").filter { it.lectId == "xiien" }.map { it.reading })
    }

    @Test
    fun prefixQuery_keepsEveryReadingOfTheLongerWord() {
        val entries = search.search("尞天").filter { it.lectId == "zhioon" }
        assertEquals(listOf("尞天穿", "尞天穿"), entries.map { it.word })
        assertEquals(listOf("leeu těen chěen", "leeu těen chǒn"), entries.map { it.reading })
        assertTrue(entries.none { it.isSynonymHit })
        assertTrue("one character is too short for a prefix query", search.search("尞").isEmpty())
    }

    @Test
    fun lectFilter_bringsFilteredLectToFirst() {
        val entries = search.search("行", lectFilter = "hoiliug")
        assertEquals(listOf("hang", "hong", "hēn"), entries.take(3).map { it.reading })
        assertTrue(entries.take(3).all { it.lectId == "hoiliug" })
        assertEquals("xiien", entries[3].lectId)
    }

    @Test
    fun blankQuery_returnsNothing() {
        assertTrue(search.search("  ").isEmpty())
    }
}
