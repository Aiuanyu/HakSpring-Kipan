// Phonetics + TPS ops — extensions on RustEngineBridge.
// Mirrors iOS RustEngineBridge+Phonetics.swift (TPS merged into same file per simplify decision).
// Sends through RustEngineBridge.dispatch(op) { … } — shared JNI hop, exception boundary, recordFailure sink.

package com.siansiansu.taigikeyboard.engine

import com.siansiansu.taigikeyboard.engine.proto.BoolResult
import com.siansiansu.taigikeyboard.engine.proto.ConvertKipanTwoLines
import com.siansiansu.taigikeyboard.engine.proto.ConvertPunctToHan
import com.siansiansu.taigikeyboard.engine.proto.ConvertPunctToRomance
import com.siansiansu.taigikeyboard.engine.proto.ConvertibleTargetResult
import com.siansiansu.taigikeyboard.engine.proto.ExternalLookupDigitForm
import com.siansiansu.taigikeyboard.engine.proto.ExtractConvertibleTarget
import com.siansiansu.taigikeyboard.engine.proto.IsAttachingPunctuation
import com.siansiansu.taigikeyboard.engine.proto.IsTpsToneMark
import com.siansiansu.taigikeyboard.engine.proto.KipanTwoLinesResult
import com.siansiansu.taigikeyboard.engine.proto.PhoneticsRequest
import com.siansiansu.taigikeyboard.engine.proto.PhoneticsResponse
import com.siansiansu.taigikeyboard.engine.proto.StringResult
import com.siansiansu.taigikeyboard.engine.proto.SyllableJoinerDisplay
import com.siansiansu.taigikeyboard.engine.proto.TlDisplayToTps
import com.siansiansu.taigikeyboard.engine.proto.TlToPoj
import com.siansiansu.taigikeyboard.engine.proto.TpsAdjustResult
import com.siansiansu.taigikeyboard.engine.proto.TpsInputAdjust

// region Phonetics core

fun RustEngineBridge.tlToPoj(input: String): String {
    val payload = TlToPoj.newBuilder().setInput(input).build()
    return stringDispatch({ it.tlToPoj = payload }, input, "tlToPoj")
}

// endregion
// region TPS

fun RustEngineBridge.tlDisplayToTps(
    text: String,
    orMapsToER: Boolean,
): String {
    val payload = TlDisplayToTps
        .newBuilder()
        .setText(text)
        .setOrMapsToEr(orMapsToER)
        .build()
    return stringDispatch({ it.tlDisplayToTps = payload }, text, "tlDisplayToTps")
}

fun RustEngineBridge.isTpsToneMark(char: Char): Boolean {
    val payload = IsTpsToneMark.newBuilder().setChar(char.toString()).build()
    return boolDispatch({ it.isTpsToneMark = payload }, "isTpsToneMark")
}

// Key-level TPS adjust: when replaceLast is non-empty the caller must replace the previous char with it.
fun RustEngineBridge.tpsInputAdjust(
    incoming: String,
    rawInput: String,
): TpsAdjustOutcome {
    val payload = TpsInputAdjust
        .newBuilder()
        .setIncoming(incoming)
        .setRawInput(rawInput)
        .build()
    val resp = phoneticsDispatch({ it.tpsInputAdjust = payload }, "tpsInputAdjust")
        ?: return TpsAdjustOutcome(incoming, null)
    if (!resp.hasTpsAdjustResult()) {
        RustEngineBridge.recordFailure("tpsInputAdjust", "missing TpsAdjustResult")
        return TpsAdjustOutcome(incoming, null)
    }
    val r: TpsAdjustResult = resp.tpsAdjustResult
    val replace = if (r.hasReplaceLast() && r.replaceLast.present) r.replaceLast.output else null
    return TpsAdjustOutcome(r.adjusted, replace)
}

// endregion
// region Platform text helpers

/**
 * Whether [text] is a single punctuation character that attaches to the
 * preceding word under auto-space (`guá ` + `?` → `guá? `) — the engine's
 * set, the one every platform asks. False when the engine fails: no swap,
 * the space stays where it is.
 */
fun RustEngineBridge.isAttachingPunctuation(text: String): Boolean {
    val payload = IsAttachingPunctuation.newBuilder().setText(text).build()
    return boolDispatch({ it.isAttachingPunctuation = payload }, "isAttachingPunctuation")
}

/**
 * The digit-tone spelling of a TL reading that the web dictionaries search
 * by (`tāi-tsì` → `tai7-tsi3`) — the engine's fold, the one every platform
 * asks. The reading as written when the engine fails.
 */
fun RustEngineBridge.externalLookupDigitForm(reading: String): String {
    val payload = ExternalLookupDigitForm.newBuilder().setReading(reading).build()
    return stringDispatch({ it.externalLookupDigitForm = payload }, reading, "externalLookupDigitForm")
}

/**
 * Hakfa fork: a dictionary reading with its syllable hyphens written as [joiner] (`""` = 連寫
 * with an apostrophe where it would misread, `" "`). The reading as stored when the engine fails.
 */
fun RustEngineBridge.syllableJoinerDisplay(
    roman: String,
    joiner: String,
): String {
    val payload = SyllableJoinerDisplay
        .newBuilder()
        .setRoman(roman)
        .setJoiner(joiner)
        .build()
    return stringDispatch({ it.syllableJoinerDisplay = payload }, roman, "syllableJoinerDisplay")
}

fun RustEngineBridge.convertPunctToRomance(text: String): String {
    val payload = ConvertPunctToRomance.newBuilder().setText(text).build()
    return stringDispatch({ it.convertPunctToRomance = payload }, text, "convertPunctToRomance")
}

fun RustEngineBridge.convertPunctToHan(text: String): String {
    val payload = ConvertPunctToHan.newBuilder().setText(text).build()
    return stringDispatch({ it.convertPunctToHan = payload }, text, "convertPunctToHan")
}

fun RustEngineBridge.convertKipanTwoLines(
    text: String,
    autoSpaceRomance: Boolean = false,
    forceOrder: String = "auto",
): KipanTwoLinesResult? {
    val payload = ConvertKipanTwoLines
        .newBuilder()
        .setText(text)
        .setAutoSpaceRomance(autoSpaceRomance)
        .setForceOrder(forceOrder)
        .build()
    val resp = phoneticsDispatch({ it.convertKipanTwoLines = payload }, "convertKipanTwoLines")
        ?: return null
    if (!resp.hasKipanTwoLinesResult()) {
        RustEngineBridge.recordFailure("convertKipanTwoLines", "missing KipanTwoLinesResult")
        return null
    }
    return resp.kipanTwoLinesResult
}

fun RustEngineBridge.extractConvertibleTarget(textBeforeCursor: String): ConvertibleTargetResult? {
    val payload = ExtractConvertibleTarget
        .newBuilder()
        .setTextBeforeCursor(textBeforeCursor)
        .build()
    val resp = phoneticsDispatch({ it.extractConvertibleTarget = payload }, "extractConvertibleTarget")
        ?: return null
    if (!resp.hasConvertibleTargetResult()) {
        RustEngineBridge.recordFailure("extractConvertibleTarget", "missing ConvertibleTargetResult")
        return null
    }
    return resp.convertibleTargetResult
}

// endregion
// region Private dispatch

private inline fun phoneticsDispatch(
    methodSetter: (PhoneticsRequest.Builder) -> Unit,
    op: String,
): PhoneticsResponse? {
    val phoneticsBuilder = PhoneticsRequest.newBuilder()
    methodSetter(phoneticsBuilder)
    val phoneticsRequest = phoneticsBuilder.build()
    val response = RustEngineBridge.dispatch(op) {
        setPhonetics(phoneticsRequest)
    } ?: return null
    if (!response.hasPhonetics()) {
        RustEngineBridge.recordFailure(op, "missing phonetics payload")
        return null
    }
    return response.phonetics
}

private inline fun stringDispatch(
    methodSetter: (PhoneticsRequest.Builder) -> Unit,
    input: String,
    op: String,
): String {
    val resp = phoneticsDispatch(methodSetter, op) ?: return input
    if (!resp.hasStringResult()) {
        RustEngineBridge.recordFailure(op, "expected StringResult")
        return input
    }
    val r: StringResult = resp.stringResult
    return r.output
}

private inline fun boolDispatch(
    methodSetter: (PhoneticsRequest.Builder) -> Unit,
    op: String,
): Boolean {
    val resp = phoneticsDispatch(methodSetter, op) ?: return false
    if (!resp.hasBoolResult()) {
        RustEngineBridge.recordFailure(op, "expected BoolResult")
        return false
    }
    val r: BoolResult = resp.boolResult
    return r.value
}

// endregion
