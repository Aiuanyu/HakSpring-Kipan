// User-data slice of the engine bridge: the engine owns the four stores
// (`docs/architecture/user-data-engine-roadmap.md` P6) and counts the picks
// itself (R5, `composingCommitContinuous`); the desktop core opens them at
// launch (`DesktopCoreRuntime.prepare`) and this side drives the Custom
// Dictionary and Learning Records pages.

import Foundation

extension RustEngineBridge {
    /// Empties the selected stores in place; `nil` when the engine could not.
    static func userDataReset(_ reset: Taigi_Engine_ResetUserData) -> Taigi_Engine_UserDataReset? {
        guard case let .reset(removed)? = userDataResult(.reset(reset), op: "userDataReset") else {
            return nil
        }
        return removed
    }

    // MARK: - Custom dictionary

    static func customDictionaryList(
        filter: String,
        limit: Int,
        offset: Int,
        lect: UInt32 = 0,
    ) -> Taigi_Engine_CustomEntries? {
        var list = Taigi_Engine_ListCustomEntries()
        list.filter = filter
        list.limit = UInt32(clamping: limit)
        list.offset = UInt32(clamping: offset)
        list.lect = lect
        guard case let .customEntries(entries)? = userDataResult(
            .listCustomEntries(list),
            op: "customDictionaryList",
        ) else { return nil }
        return entries
    }

    /// A new word (`id` nil) or an edit.
    static func customDictionarySave(
        id: String?,
        roman: String,
        hanji: String,
        lect: UInt32 = 1,
    ) -> Taigi_Engine_CustomEntrySaved? {
        var save = Taigi_Engine_SaveCustomEntry()
        if let id {
            save.id = id
        }
        save.roman = roman
        save.hanji = hanji
        save.lect = lect
        guard case let .customEntrySaved(saved)? = userDataResult(
            .saveCustomEntry(save),
            op: "customDictionarySave",
        ) else { return nil }
        return saved
    }

    static func customDictionaryDelete(id: String) -> Bool? {
        var delete = Taigi_Engine_DeleteCustomEntry()
        delete.id = id
        guard case let .customEntryDeleted(deleted)? = userDataResult(
            .deleteCustomEntry(delete),
            op: "customDictionaryDelete",
        ) else { return nil }
        return deleted.removed
    }

    static func customDictionaryImportCSV(_ csv: Data) -> Taigi_Engine_CustomCsvImported? {
        var importing = Taigi_Engine_ImportCustomCsv()
        importing.csv = csv
        guard case let .customCsvImported(imported)? = userDataResult(
            .importCustomCsv(importing),
            op: "customDictionaryImportCSV",
        ) else { return nil }
        return imported
    }

    static func customDictionaryExportCSV() -> Data? {
        guard case let .customCsvExported(exported)? = userDataResult(
            .exportCustomCsv(Taigi_Engine_ExportCustomCsv()),
            op: "customDictionaryExportCSV",
        ) else { return nil }
        return exported.csv
    }

    // MARK: - Learning records

    static func learningRecordsList(
        kind: Taigi_Engine_LearningRecordKind,
        order: Taigi_Engine_LearningRecordOrder,
        filter: String,
        limit: Int,
        offset: Int,
        lect: UInt32 = 0,
    ) -> Taigi_Engine_LearningRecords? {
        var list = Taigi_Engine_ListLearningRecords()
        list.lect = lect
        list.kind = kind
        list.order = order
        list.filter = filter
        list.limit = UInt32(clamping: limit)
        list.offset = UInt32(clamping: offset)
        guard case let .learningRecords(records)? = userDataResult(
            .listLearningRecords(list),
            op: "learningRecordsList",
        ) else { return nil }
        return records
    }

    /// `record` is the row as listed; the answer carries no record when the
    /// row is gone.
    static func learningRecordSetCount(
        _ record: Taigi_Engine_LearningRecord,
        count: Int,
        lect: UInt32 = 0,
    ) -> Taigi_Engine_LearningRecordSaved? {
        var set = Taigi_Engine_SetLearningRecordCount()
        set.lect = lect
        set.record = record
        set.count = Int64(count)
        guard case let .learningRecordSaved(saved)? = userDataResult(
            .setLearningRecordCount(set),
            op: "learningRecordSetCount",
        ) else { return nil }
        return saved
    }

    /// False when the row is gone.
    static func learningRecordDelete(_ record: Taigi_Engine_LearningRecord, lect: UInt32 = 0) -> Bool? {
        var delete = Taigi_Engine_DeleteLearningRecord()
        delete.lect = lect
        delete.record = record
        guard case let .learningRecordDeleted(deleted)? = userDataResult(
            .deleteLearningRecord(delete),
            op: "learningRecordDelete",
        ) else { return nil }
        return deleted.removed
    }

    /// Files a row's word in the custom dictionary, then forgets a learned
    /// phrase (a frequency row stays); the answer's `refusal` says why it
    /// stayed. `nil` for a row the engine does not add too — it refuses the
    /// request.
    static func learningRecordAddToCustomDictionary(
        _ record: Taigi_Engine_LearningRecord,
        lect: UInt32 = 0,
    ) -> Taigi_Engine_LearningRecordAddedToCustomDictionary? {
        var add = Taigi_Engine_AddLearningRecordToCustomDictionary()
        add.lect = lect
        add.record = record
        guard case let .learningRecordAddedToCustomDictionary(added)? = userDataResult(
            .addLearningRecordToCustomDictionary(add),
            op: "learningRecordAddToCustomDictionary",
        ) else { return nil }
        return added
    }

    /// Hakfa fork: 各腔互學. `dryRun` only counts (the preview). `lects` are lect codes; empty means
    /// every built lect.
    static func syncLects(lects: [UInt32] = [], dryRun: Bool) -> Taigi_Engine_LectsSynced? {
        var sync = Taigi_Engine_SyncLects()
        sync.lects = lects
        sync.dryRun = dryRun
        guard case let .lectsSynced(synced)? = userDataResult(.syncLects(sync), op: "syncLects") else {
            return nil
        }
        return synced
    }

    /// Hakfa fork (D5): how much each lect has learned; empty `lects` means every built lect.
    static func countLearning(lects: [UInt32] = []) -> Taigi_Engine_LearningCounts? {
        var count = Taigi_Engine_CountLearning()
        count.lects = lects
        guard case let .learningCounts(counts)? = userDataResult(.countLearning(count), op: "countLearning") else {
            return nil
        }
        return counts
    }

    /// Hakfa fork: the version-4 `.hakfa` bundle — every lect's learning (learned phrases too) and the
    /// whole custom dictionary — as the file's bytes.
    static func exportBundle(appVersion: String) -> Data? {
        var export = Taigi_Engine_ExportBackup()
        export.platform = "macos"
        export.appVersion = appVersion
        export.allLects = true
        guard case let .backupExported(exported)? = userDataResult(.exportBackup(export), op: "exportBundle") else {
            return nil
        }
        return exported.backup
    }

    /// Hakfa fork: restores a `.hakfa` file (a version-4 bundle, or an older single-lect backup into 四縣).
    ///
    /// Sent in parts of `backupPartBytes`: a bundle can pass the FFI request cap (2 MiB), and the engine
    /// joins the parts (`ImportBackup.part` / `more`). Only the last part's answer carries the counts.
    static func importBackup(_ data: Data) -> Taigi_Engine_BackupImported? {
        var offset = 0
        var part: UInt32 = 0
        while true {
            let end = min(offset + backupPartBytes, data.count)
            var backup = Taigi_Engine_ImportBackup()
            backup.backup = data.subdata(in: offset ..< end)
            backup.part = part
            backup.more = end < data.count
            guard case let .backupImported(imported)? = userDataResult(.importBackup(backup), op: "importBackup") else {
                return nil
            }
            if !backup.more {
                return imported
            }
            offset = end
            part += 1
        }
    }

    /// A part stays well under the FFI request cap (2 MiB), leaving room for the envelope.
    private static let backupPartBytes = 1024 * 1024

    /// `nil` for a failed round-trip, a refusal (a request before the open),
    /// or an answer of the wrong kind — the caller's `case let` rejects the
    /// last, and every one is logged.
    private static func userDataResult(
        _ method: Taigi_Engine_UserDataRequest.OneOf_Method,
        op: String,
    ) -> Taigi_Engine_UserDataResponse.OneOf_Result? {
        var request = Taigi_Engine_UserDataRequest()
        request.method = method
        guard let payload = roundtrip(payload: .userData(request), op: op) else { return nil }
        guard case let .userData(response) = payload else {
            recordFailure(op: op, message: "expected a user-data payload, got \(payload)")
            return nil
        }
        guard let result = response.result else {
            recordFailure(op: op, message: "response carried no user-data result")
            return nil
        }
        return result
    }
}
