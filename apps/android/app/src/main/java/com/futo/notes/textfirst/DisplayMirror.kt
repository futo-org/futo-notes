package com.futo.notes.textfirst

import java.text.BreakIterator
import uniffi.futo_notes_ffi.EditorByteRange
import uniffi.futo_notes_ffi.EditorDisplayMirror
import uniffi.futo_notes_ffi.EditorViewChange

/**
 * The editor thread's copy of the display text, as the keyboard sees it:
 * every accepted engine change plus any marked composition, the selection,
 * and the UTF-16 ⇄ UTF-8 index that converts engine byte ranges. Editor
 * thread only.
 */
internal class DisplayMirror(
    /** Makes the Rust copy of the committed display; null in a JVM test, where no native library loads. */
    private val newRust: ((String) -> EditorDisplayMirror)? = { EditorDisplayMirror(it) },
) {
    /** Marked text over the committed range `[start, start + original.length)`. */
    class Overlay(val start: Int, val original: String, var marked: String)

    val text = StringBuilder()
    private var index = DisplayIndex(text)
    /** Rust's copy of the committed display (never the marked text): slicing and prefix questions are asked of it. */
    private var rust: EditorDisplayMirror? = null
    var selStart = 0
    var selEnd = 0
    var overlay: Overlay? = null
    /** The code block the engine reports selected as one object, while the selection still equals it. */
    var selectedBlock: Pair<Int, Int>? = null
        get() = field?.takeIf { it.first == selStart && it.second == selEnd }

    val composingStart get() = overlay?.start ?: -1
    val composingEnd get() = overlay?.let { it.start + it.marked.length } ?: -1
    val utf8Length: Int get() = index.utf8Length

    fun reset(display: String) {
        text.setLength(0)
        text.append(display)
        index = DisplayIndex(text)
        val held = rust
        if (held != null) held.reset(display) else rust = newRust?.invoke(display)
    }

    /** Where a render slice starting at [from] ends (Rust `slice_end`); the committed display, so never while a composition overlays it. */
    fun sliceEnd(from: Int, chars: Int): Int = checkNotNull(rust).sliceEnd(from.coerceIn(0, text.length).toULong(), chars.toULong()).toInt()

    /** The UTF-16 length of [prefix] when the committed display starts with exactly those bytes, else null. */
    fun beginsWith(prefix: String): Int? = checkNotNull(rust).beginsWith(prefix)?.toInt()

    /** Rust's copy of the committed display, for the session calls that read it (`find_snapshot`). */
    val rustMirror: EditorDisplayMirror get() = checkNotNull(rust)

    /** Debug verification: the text and Rust's copy both equal the engine's [display]. */
    fun matches(display: String): Boolean = display == text.toString() && display == checkNotNull(rust).text()

    /** A closed input connection may outlive its note; keep no document capacity behind it. */
    fun release() {
        text.setLength(0)
        text.trimToSize()
        index = DisplayIndex(text)
        rust?.reset("")
        selStart = 0
        selEnd = 0
        overlay = null
        selectedBlock = null
    }

    fun toUtf16(byte: Int): Int = index.byteToUtf16(text, byte)
    fun toByte(utf16: Int): Int = index.utf16ToByte(text, utf16)

    fun replace(start: Int, end: Int, value: String, edits: MutableList<TextEdit>) {
        text.replace(start, end, value)
        index.replace(text, start, end, value.length)
        if (start != end || value.isNotEmpty()) edits.add(TextEdit(start, end, value))
    }

    /** One engine change's text replacement, applied to the text and to Rust's copy (coordinates in the previous display). */
    fun replaceCommitted(change: EditorViewChange, start: Int, end: Int, edits: MutableList<TextEdit>) {
        replace(start, end, change.inserted, edits)
        checkNotNull(rust).applyChange(
            change.range.start, change.range.end, change.inserted,
            change.selection.start, change.selection.end,
        )
    }

    fun byteRange(start: Int, end: Int) =
        EditorByteRange(toByte(start).toULong(), toByte(end).toULong())

    fun toUtf16Range(range: EditorByteRange): Pair<Int, Int> = toUtf16(range.start.toInt()) to toUtf16(range.end.toInt())

    fun previousGrapheme(offset: Int): Int {
        if (offset == 0) return 0
        val from = maxOf(0, offset - 64)
        val it = BreakIterator.getCharacterInstance()
        it.setText(text.substring(from, offset))
        return from + it.preceding(offset - from).coerceAtLeast(0)
    }

    fun nextGrapheme(offset: Int): Int {
        if (offset >= text.length) return text.length
        val to = minOf(text.length, offset + 64)
        val it = BreakIterator.getCharacterInstance()
        it.setText(text.substring(offset, to))
        val next = it.following(0)
        return if (next == BreakIterator.DONE) to else offset + next
    }
}
