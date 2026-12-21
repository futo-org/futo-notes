package com.futo.notes.textfirst

import java.text.BreakIterator
import uniffi.futo_notes_ffi.EditorByteRange
import uniffi.futo_notes_ffi.EditorDisplayMirror
import uniffi.futo_notes_ffi.EditorMirrorEdit
import uniffi.futo_notes_ffi.EditorViewChange

/**
 * The editor thread's copy of the display text, as the keyboard sees it:
 * every accepted engine change plus any marked composition, and the selection.
 * Rust's copy of the committed display (`EditorDisplayMirror`) converts engine
 * byte ranges to UTF-16 and back, slices and checks revisions. Editor thread only.
 */
internal class DisplayMirror(
    /** Makes the Rust copy of the committed display; null in a JVM test, where no native library loads. */
    private val newRust: ((String) -> EditorDisplayMirror)? = { EditorDisplayMirror(it) },
) {
    /** Marked text over the committed range `[start, start + original.length)`. */
    class Overlay(val start: Int, val original: String, var marked: String)

    val text = StringBuilder()
    /** Rust's copy of the committed display (never the marked text): offsets, slicing and prefix questions are asked of it. */
    private var rust: EditorDisplayMirror? = null
    var selStart = 0
    var selEnd = 0
    var overlay: Overlay? = null
    /** Rust's selected code block; a provisional composition can hide it while the keyboard leads. */
    var selectedBlock: Pair<Int, Int>? = null
        get() = if (overlay == null) field else field?.takeIf { it.first == selStart && it.second == selEnd }

    val composingStart get() = overlay?.start ?: -1
    val composingEnd get() = overlay?.let { it.start + it.marked.length } ?: -1
    val utf8Length: Int get() = checkNotNull(rust).byteLen().toInt()

    /** The engine revision the display is at: Rust refuses a change made against any other (`StaleRevision`). */
    var revision: ULong
        get() = at
        set(value) { if (value != at) { at = value; rust?.setRevision(value) } }
    private var at: ULong = 0u

    fun reset(display: String) {
        text.setLength(0)
        text.append(display)
        val held = rust
        if (held != null) held.reset(display) else rust = newRust?.invoke(display)
        rust?.setRevision(at)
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
        rust?.reset("")
        selStart = 0
        selEnd = 0
        overlay = null
        selectedBlock = null
    }

    fun toUtf16(byte: Int): Int = checkNotNull(rust).byteToUtf16(byte.toULong()).toInt()
    /** [toUtf16] of each of [bytes], in one call across the FFI. */
    fun toUtf16All(bytes: List<ULong>): List<Int> = checkNotNull(rust).bytesToUtf16(bytes).map { it.toInt() }
    fun toByte(utf16: Int): Int = checkNotNull(rust).utf16ToByte(utf16.toULong()).toInt()

    fun replace(start: Int, end: Int, value: String, edits: MutableList<TextEdit>) {
        text.replace(start, end, value)
        if (start != end || value.isNotEmpty()) edits.add(TextEdit(start, end, value))
    }

    /**
     * Take one engine change into Rust's copy: its replaced range and resulting selection in UTF-16 units of the
     * previous and new display, refused unless the display is at the change's previous revision. The text follows
     * with [replace], once the caller has read what it needs of the old text.
     */
    fun applyChange(change: EditorViewChange): EditorMirrorEdit {
        val edit = checkNotNull(rust).applyChangeAt(
            change.previousRevision, change.revision, change.range.start, change.range.end, change.inserted,
            change.selection.start, change.selection.end,
        )
        at = change.revision
        return edit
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
