// What the settings screens ask of the user's data, which the engine owns
// (docs/architecture/user-data-engine-roadmap.md P8b). Mirrors macOS
// UserDataClient.swift.

package com.siansiansu.taigikeyboard.ime.dictionary

import com.siansiansu.taigikeyboard.engine.RustEngineBridge
import com.siansiansu.taigikeyboard.engine.backupExport
import com.siansiansu.taigikeyboard.engine.backupImport
import com.siansiansu.taigikeyboard.engine.customDictionaryDelete
import com.siansiansu.taigikeyboard.engine.customDictionaryExportCsv
import com.siansiansu.taigikeyboard.engine.customDictionaryImportCsv
import com.siansiansu.taigikeyboard.engine.customDictionaryList
import com.siansiansu.taigikeyboard.engine.customDictionarySave
import com.siansiansu.taigikeyboard.engine.customDictionarySearch
import com.siansiansu.taigikeyboard.engine.learningRecordAddToCustomDictionary
import com.siansiansu.taigikeyboard.engine.learningRecordDelete
import com.siansiansu.taigikeyboard.engine.learningRecordSetCount
import com.siansiansu.taigikeyboard.engine.learningRecordsList
import com.siansiansu.taigikeyboard.engine.proto.BackupRefusal
import com.siansiansu.taigikeyboard.engine.proto.CustomDictionaryEntry
import com.siansiansu.taigikeyboard.engine.proto.CustomDictionaryRefusal
import com.siansiansu.taigikeyboard.engine.proto.LearningRecord
import com.siansiansu.taigikeyboard.engine.proto.LearningRecordKind
import com.siansiansu.taigikeyboard.engine.proto.LearningRecordOrder
import com.siansiansu.taigikeyboard.engine.proto.LearningRecords
import com.siansiansu.taigikeyboard.engine.proto.LectsSynced
import com.siansiansu.taigikeyboard.engine.proto.ResetUserData
import com.siansiansu.taigikeyboard.engine.syncLects
import com.siansiansu.taigikeyboard.engine.userDataReset
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.util.UUID

/** One word in the user's own dictionary, as the screens show and edit it. */
data class CustomDictionaryWord(
    /** Stable across edits: the engine stores an edit under the same id. */
    val id: String = UUID.randomUUID().toString(),
    val roman: String,
    val hanji: String,
    /** Hakfa fork: the lect the word is typed in (1 四縣, 2 海陸, 6 南四縣). 0 = unspecified: the engine files it under 四縣. */
    val lect: Int = 0,
)

data class CustomDictionaryImportResult(
    val imported: Int,
    val skipped: Int,
)

/** Rows a `.taigi` restore merged, per store. */
data class BackupImportResult(
    val customDict: Int,
    val frequency: Int,
    val association: Int,
    /** Hakfa fork: learned phrases merged (bundle files only). */
    val learnedPhrases: Int = 0,
    /** Hakfa fork: lect sections the file carried (bundle files only; 0 = an older single-lect file). */
    val lects: Int = 0,
)

/** Why a user-data request did nothing. */
sealed class UserDataException(
    message: String,
) : Exception(message) {
    /** The round-trip failed or the engine refused the request; the bridge logged why. */
    class EngineUnavailable(
        op: String,
    ) : UserDataException("the engine did not answer $op")

    /** Something the user can be told — a full dictionary, an unusable file — in the engine's words. */
    class Refused(
        val refusal: CustomDictionaryRefusal,
        detail: String,
    ) : UserDataException(detail)

    /** Not a `.taigi` file, or one from before version 1. */
    class BackupRefused(
        val refusal: BackupRefusal,
    ) : UserDataException("backup refused: $refusal")

    /** A reset that emptied some stores and not others, one line per store that failed. */
    class NotEmptied(
        val failures: List<String>,
    ) : UserDataException(failures.joinToString("\n"))
}

/**
 * The user-data requests the settings screens make. Every call is an engine
 * round-trip that may wait on SQLite — and right after launch on the engine
 * finishing its takeover of the old files — so the shipped client runs each
 * on `Dispatchers.IO`. An interface so view models can be driven from JVM
 * tests, which cannot load the engine.
 */
interface UserDataClient {
    /** Every word, newest edit first. */
    suspend fun listAll(): List<CustomDictionaryWord>

    suspend fun save(word: CustomDictionaryWord)

    suspend fun delete(id: String)

    /** Empties the custom dictionary. */
    suspend fun deleteAll()

    suspend fun exportCsv(): ByteArray

    /** A `roman,hanji` CSV file's bytes, at most [MAX_IMPORT_FILE_BYTES]. */
    suspend fun importCsv(csv: ByteArray): CustomDictionaryImportResult

    /** Empties what the keyboard learned — counts, bigrams, learned phrases — and leaves the custom dictionary alone. */
    suspend fun clearLearningRecords()

    /** Hakfa fork (各腔互學): copies what one lect learned to the others; [dryRun] only counts what it would copy. */
    suspend fun syncLects(dryRun: Boolean): LectsSynced

    /**
     * The dictionary search's lookup, by the key [query] derives under the
     * settings [inputMode] (`poj` / `tl` / `tps`); empty when nothing matches
     * or the engine did not answer.
     */
    suspend fun search(
        query: String,
        inputMode: String,
        limit: Int,
    ): List<CustomDictionaryWord>

    suspend fun exportBackup(appVersion: String): ByteArray

    suspend fun importBackup(backup: ByteArray): BackupImportResult

    /**
     * One page of what the keyboard learned: the rows of [kind] in [order]
     * whose text or TL holds [filter], [limit] (at least 1) from [offset].
     * The answer's `offset` is the one served — pulled back to the last page
     * that exists when the matches shrank under it.
     */
    suspend fun listLearningRecords(
        kind: LearningRecordKind,
        order: LearningRecordOrder,
        filter: String,
        limit: Int,
        offset: Int,
        lect: Int = 0,
    ): LearningRecords

    /**
     * Sets the listed [record]'s count (the engine clamps it to 1..1 000 000
     * and keeps the last-used time). The row as stored now, or `null` when it
     * is gone — deleted, evicted, or its id taken by another word.
     */
    suspend fun setLearningRecordCount(
        record: LearningRecord,
        count: Long,
        lect: Int = 0,
    ): LearningRecord?

    /** Forgets the listed [record]; `false` when it was already gone. */
    suspend fun deleteLearningRecord(
        record: LearningRecord,
        lect: Int = 0,
    ): Boolean

    /**
     * Adds the listed row [record]'s word to the custom dictionary (TL as
     * roman, text as Hanji; nothing added when the word is already there);
     * the engine then forgets a learned phrase and keeps a frequency row. A refusal — a full dictionary, a reading it cannot
     * store — throws [UserDataException.Refused] and keeps the row.
     */
    suspend fun addLearningRecordToCustomDictionary(
        record: LearningRecord,
        lect: Int = 0,
    )

    companion object {
        /**
         * The largest file an import reads. CROSS-PLATFORM INVARIANT — the
         * engine refuses the same size (`engine/userdata/src/csv.rs`); checked
         * on this side too so a huge file is refused before it is read.
         */
        const val MAX_IMPORT_FILE_BYTES: Long = 5L * 1024 * 1024
    }
}

/** The shipped client: the engine's user-data ops, each on `Dispatchers.IO`. */
object EngineUserDataClient : UserDataClient {
    override suspend fun listAll(): List<CustomDictionaryWord> =
        engine("customDictionaryList") { RustEngineBridge.customDictionaryList(filter = "", limit = 0, offset = 0) }
            .entriesList
            .map(::word)

    override suspend fun save(word: CustomDictionaryWord) {
        val saved = engine("customDictionarySave") { RustEngineBridge.customDictionarySave(word.id, word.roman, word.hanji, word.lect) }
        if (saved.refusal != CustomDictionaryRefusal.CUSTOM_DICTIONARY_REFUSAL_NONE) {
            throw UserDataException.Refused(saved.refusal, saved.detail)
        }
    }

    override suspend fun delete(id: String) {
        engine("customDictionaryDelete") { RustEngineBridge.customDictionaryDelete(id) }
    }

    override suspend fun deleteAll() = reset(ResetUserData.newBuilder().setCustomDictionary(true).build())

    override suspend fun exportCsv(): ByteArray = engine("customDictionaryExportCsv") { RustEngineBridge.customDictionaryExportCsv() }

    override suspend fun importCsv(csv: ByteArray): CustomDictionaryImportResult {
        val imported = engine("customDictionaryImportCsv") { RustEngineBridge.customDictionaryImportCsv(csv) }
        if (imported.refusal != CustomDictionaryRefusal.CUSTOM_DICTIONARY_REFUSAL_NONE) {
            throw UserDataException.Refused(imported.refusal, imported.detail)
        }
        return CustomDictionaryImportResult(imported = imported.imported, skipped = imported.skipped)
    }

    override suspend fun clearLearningRecords() =
        reset(
            ResetUserData
                .newBuilder()
                .setFrequency(true)
                .setAssociation(true)
                .setLearnedPhrases(true)
                .build(),
        )

    override suspend fun search(
        query: String,
        inputMode: String,
        limit: Int,
    ): List<CustomDictionaryWord> =
        withContext(Dispatchers.IO) {
            RustEngineBridge.customDictionarySearch(query, inputMode, limit)?.map(::word) ?: emptyList()
        }

    override suspend fun exportBackup(appVersion: String): ByteArray = engine("backupExport") { RustEngineBridge.backupExport(appVersion) }

    override suspend fun importBackup(backup: ByteArray): BackupImportResult {
        val imported = engine("backupImport") { RustEngineBridge.backupImport(backup) }
        if (imported.refusal != BackupRefusal.BACKUP_REFUSAL_NONE) {
            throw UserDataException.BackupRefused(imported.refusal)
        }
        return BackupImportResult(
            customDict = imported.customDictionary,
            frequency = imported.frequency,
            association = imported.association,
            learnedPhrases = imported.learnedPhrases,
            lects = imported.lects,
        )
    }

    override suspend fun listLearningRecords(
        kind: LearningRecordKind,
        order: LearningRecordOrder,
        filter: String,
        limit: Int,
        offset: Int,
        lect: Int,
    ): LearningRecords = engine("learningRecordsList") { RustEngineBridge.learningRecordsList(kind, order, filter, limit, offset, lect) }

    override suspend fun setLearningRecordCount(
        record: LearningRecord,
        count: Long,
        lect: Int,
    ): LearningRecord? =
        engine("learningRecordSetCount") { RustEngineBridge.learningRecordSetCount(record, count, lect) }
            .takeIf { it.hasRecord() }
            ?.record

    override suspend fun deleteLearningRecord(
        record: LearningRecord,
        lect: Int,
    ): Boolean = engine("learningRecordDelete") { RustEngineBridge.learningRecordDelete(record, lect) }.removed

    override suspend fun syncLects(dryRun: Boolean): LectsSynced = engine("userDataSyncLects") { RustEngineBridge.syncLects(dryRun = dryRun) }

    override suspend fun addLearningRecordToCustomDictionary(
        record: LearningRecord,
        lect: Int,
    ) {
        val added = engine("learningRecordAddToCustomDictionary") { RustEngineBridge.learningRecordAddToCustomDictionary(record, lect) }
        if (added.refusal != CustomDictionaryRefusal.CUSTOM_DICTIONARY_REFUSAL_NONE) {
            throw UserDataException.Refused(added.refusal, added.detail)
        }
    }

    /** Empties the stores [request] selects; every one is attempted, and the ones that could not be emptied are reported together. */
    private suspend fun reset(request: ResetUserData) {
        val removed = engine("userDataReset") { RustEngineBridge.userDataReset(request) }
        if (removed.failuresCount > 0) throw UserDataException.NotEmptied(removed.failuresList)
    }

    /** One request on IO; `null` (a failed or refused round-trip, logged by the bridge) throws. */
    private suspend fun <T : Any> engine(
        op: String,
        request: () -> T?,
    ): T = withContext(Dispatchers.IO) { request() } ?: throw UserDataException.EngineUnavailable(op)

    private fun word(entry: CustomDictionaryEntry) = CustomDictionaryWord(id = entry.id, roman = entry.roman, hanji = entry.hanji, lect = entry.lect)
}
