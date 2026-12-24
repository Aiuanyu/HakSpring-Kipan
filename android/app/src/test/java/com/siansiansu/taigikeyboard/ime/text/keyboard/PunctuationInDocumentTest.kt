package com.siansiansu.taigikeyboard.ime.text.keyboard

import android.view.inputmethod.InputConnection
import org.junit.Assert.assertEquals
import org.junit.Test
import java.lang.reflect.Proxy

/**
 * The shortest key sequences the random typing tester found on the desktop
 * (`docs/hakfa/typing-fuzz.md`), as the Android key handler writes them.
 *
 * The engine does not load in a JVM test, so a script begins at what the engine
 * answers — the committed text and whether it earned an auto space — and the
 * soft keyboard types the full-width mark itself.
 */
class PunctuationInDocumentTest {
    @Test
    fun `a full-width mark after an auto space touches the word`() {
        // u1, · u1' · u1} · u1,,
        assertEquals("u，", Field().pick("u").key("，").document)
        assertEquals("u、", Field().pick("u").key("、").document)
        assertEquals("u』", Field().pick("u").key("』").document)
        assertEquals(
            "u，，",
            Field()
                .pick("u")
                .key("，")
                .key("，")
                .document,
        )
    }

    @Test
    fun `a full-width mark that ends the sentence takes no space on either side`() {
        // <Set:both=on> zu-kian, — the sentence is dual-script, so it earns a space.
        assertEquals("主權 [zùkiǎn]，", Field().sentence("主權 [zùkiǎn]", "，").document)
        assertEquals("主權 [zùkiǎn]，，", Field().sentence("主權 [zùkiǎn]", "，").key("，").document)
        assertEquals("主權 [zùkiǎn] （", Field().sentence("主權 [zùkiǎn]", "（").document)
        assertEquals("主權，", Field().sentence("主權", "，", earnsAutoSpace = false).document)
    }

    @Test
    fun `half-width marks keep the space after them, chains included`() {
        // <Set:hanji=off> u1?! · u?!
        assertEquals(
            "u?! ",
            Field()
                .pick("u")
                .key("?")
                .key("!")
                .document,
        )
        assertEquals("u?! ", Field().sentence("u", "?").key("!").document)
    }

    @Test
    fun `a space the user typed is never swapped away`() {
        assertEquals(
            "u ，",
            Field()
                .pick("u", earnsAutoSpace = false)
                .key(" ")
                .key("，")
                .document,
        )
        // The letter in between used the arm up.
        assertEquals(
            "u a ，",
            Field()
                .pick("u")
                .key("a")
                .key(" ")
                .key("，")
                .document,
        )
    }

    @Test
    fun `a selection is replaced, not swapped`() {
        assertEquals(
            "u ，",
            Field()
                .pick("u")
                .select("ab")
                .key("，")
                .document,
        )
    }

    /** A text field at the end of its text, with the arm `TaigiKeyboard` keeps between events. */
    private class Field {
        var document = ""
            private set
        private var selected = ""
        private var isArmed = false

        private val connection =
            Proxy.newProxyInstance(
                InputConnection::class.java.classLoader,
                arrayOf(InputConnection::class.java),
            ) { _, method, arguments ->
                when (method.name) {
                    "commitText" -> {
                        document += arguments[0]
                        selected = ""
                        true
                    }

                    "deleteSurroundingText" -> {
                        document = document.dropLast(arguments[0] as Int)
                        true
                    }

                    "getTextBeforeCursor" -> document.takeLast(arguments[0] as Int)
                    "getSelectedText" -> selected.ifEmpty { null }
                    else -> error("unexpected ${method.name}")
                }
            } as InputConnection

        /** A candidate tap that ends the composition (`appendAutoSpace`). */
        fun pick(
            text: String,
            earnsAutoSpace: Boolean = true,
        ) = apply {
            document += if (earnsAutoSpace) "$text " else text
            isArmed = earnsAutoSpace
        }

        /** [mark] typed mid-composition: the engine commits [text], then the mark follows. */
        fun sentence(
            text: String,
            mark: String,
            earnsAutoSpace: Boolean = true,
        ) = apply {
            document += text
            val action = punctuationAfterSentenceCommit(mark, mark in ATTACHING, earnsAutoSpace)
            connection.commitText(action.text, 1)
            isArmed = action.shouldArmSwap
        }

        /** A key outside a composition; every one uses the arm up (`beginInputEvent`). */
        fun key(char: String) =
            apply {
                val wasArmed = isArmed
                isArmed = writeNonComposingCharacter(connection, char, wasArmed) { it in ATTACHING }
            }

        fun select(text: String) = apply { selected = text }
    }

    private companion object {
        /** `ATTACHING` of `engine/phonetics/src/punctuation.rs`, which production asks over the bridge. */
        val ATTACHING = "。！？.!?，,、；;：:)）]】」』".map(Char::toString).toSet()
    }
}
