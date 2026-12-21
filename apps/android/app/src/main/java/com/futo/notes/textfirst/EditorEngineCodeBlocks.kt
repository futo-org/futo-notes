package com.futo.notes.textfirst

import uniffi.futo_notes_ffi.EditorBlockCommand
import uniffi.futo_notes_ffi.EditorCodeBlockHeader
import uniffi.futo_notes_ffi.EditorParagraphKey
import uniffi.futo_notes_ffi.EditorSessionException
import uniffi.futo_notes_ffi.EditorStyleSpan
import uniffi.futo_notes_ffi.EditorUtf16Range

/** A tap on a block's header: select the code block whose code shows at [offset] as one object. */
internal fun EditorEngine.selectCodeBlock(offset: Int) = command {
    if (mirror.overlay != null) commitComposition(null)
    val s = session ?: return@command
    applySelectionChange(s.selectCodeBlock(rev, mirror.toByte(offset).toULong()), "selectCodeBlock")
    postUpdate(emptyList(), emptyList())
}

/** An "add a line" press: [side] opens an empty line before or after the block whose code starts at [offset]. */
internal fun EditorEngine.openCodeBlockLine(offset: Int, side: EditorBlockCommand) = command {
    if (mirror.overlay != null) commitComposition(null)
    val s = session ?: return@command
    acceptEngineResult(s.blockCommandUtf16(rev, EditorUtf16Range(offset.toULong(), offset.toULong()), side), "openCodeBlockLine")
}

/** The code of the block from [start] to [end], fences left out, for [deliver] on this thread. */
/** The copy glyph: the code of the block whose code starts at [codeStart], as the engine holds it now. */
internal fun EditorEngine.copyCodeBlock(codeStart: Int, deliver: (String) -> Boolean) = command {
    if (mirror.overlay != null) commitComposition(null)
    val s = session ?: return@command
    val length = mirror.text.length
    val at = codeStart.coerceIn(0, length)
    // The span at the block's first code character: through that whole character, never one UTF-16 unit (half an emoji).
    val after = if (at < length) at + Character.charCount(Character.codePointAt(mirror.text, at)) else at
    val block = s.stylePlan(rev, mirror.byteRange(at, after))
        .filterIsInstance<EditorStyleSpan.CodeBlock>().firstOrNull { it.start.toInt() <= at && at <= it.end.toInt() } ?: return@command
    // An empty block's code is empty: copying its empty range would export the whole selected block, fences and all.
    // So would the range of a selected block's code, which is its selection: the engine copies that as the object, so the
    // code is read from the display, where the fences are not shown.
    val selected = mirror.selectedBlock?.let { (start, end) -> mirror.toUtf16(block.start.toInt()) == start && mirror.toUtf16(block.end.toInt()) == end } == true
    deliver(when {
        block.start == block.end -> ""
        selected -> mirror.text.substring(mirror.toUtf16(block.start.toInt()), mirror.toUtf16(block.end.toInt()))
        else -> s.copyMarkdown(rev, mirror.byteRange(block.start.toInt(), block.end.toInt()))
    })
}

/**
 * A header field's keystroke: write the block's [language] and [name] (fenced-code.md
 * `set_code_block_header`). A value the fence cannot hold is refused and the fence keeps its last good one; the field
 * keeps showing what was typed until it closes, and the drawn label then shows the fence's value.
 */
internal fun EditorEngine.writeCodeBlockHeader(offset: Int, language: String, name: String, seenSeq: Int, onStale: (engineSeq: Int) -> Unit) = command {
    // Written against the view the field last saw: an update still on its way would move the offset under it.
    if (seq != seenSeq) { val engineSeq = seq; ui.post { onStale(engineSeq) }; return@command }
    if (mirror.overlay != null) commitComposition(null)
    val s = session ?: return@command
    val header = EditorCodeBlockHeader(mirror.toByte(offset).toULong(), language, name)
    try {
        acceptEngineResult(s.setCodeBlockHeader(rev, header), "writeCodeBlockHeader")
    } catch (_: EditorSessionException.InvalidText) {
    }
}


/**
 * Ctrl+Enter (below) or Ctrl+Shift+Enter (above) in prose, on the editor thread: the caret goes to the line's end or
 * start and the engine's Enter makes the line; above, the caret then stays on the line it opened. Read from the
 * engine's own text and caret, so a view update in flight cannot move it. Code has the engine's own commands.
 */
internal fun EditorEngine.openLine(above: Boolean) = input {
    if (session == null) return@input
    if (mirror.overlay != null) commitComposition(null)
    val text = mirror.text
    val caret = mirror.selStart
    if (caret != mirror.selEnd) return@input
    var lineStart = caret
    while (lineStart > 0 && text[lineStart - 1] != '\n') lineStart--
    var lineEnd = caret
    while (lineEnd < text.length && text[lineEnd] != '\n') lineEnd++
    val at = if (above) lineStart else lineEnd
    select(at, at, fromView = false)
    key(EditorParagraphKey.ENTER)
    if (above) select(at, at, fromView = false)
}
