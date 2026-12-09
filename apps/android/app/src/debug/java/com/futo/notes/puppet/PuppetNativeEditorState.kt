package com.futo.notes.puppet

import android.view.View
import android.view.ViewGroup
import com.futo.notes.textfirst.TextFirstEditText
import com.futo.notes.textfirst.ListMarker
import com.futo.notes.textfirst.TfCodeBlock
import com.futo.notes.textfirst.TfDivider
import com.futo.notes.textfirst.TfHeading
import com.futo.notes.textfirst.TfInline
import com.futo.notes.textfirst.TfList
import com.futo.notes.textfirst.TfMetadata
import com.futo.notes.textfirst.TfQuote
import com.futo.notes.textfirst.TfTableRow
import com.futo.notes.textfirst.maxScrollY
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONArray
import org.json.JSONObject
import kotlin.coroutines.resume

/** Read existing native state only; never select, commit composition, or checkpoint. */
internal suspend fun nativeEditorState(root: View): JSONObject? {
    val view = findNativeEditor(root) ?: return null
    val engine = view.engine ?: return null
    val editable = view.text
    val viewState = JSONObject()
        .put("text", editable?.take(8192)?.toString().orEmpty())
        .put("truncated", (editable?.length ?: 0) > 8192)
        .put("from", view.selectionStart).put("to", view.selectionEnd)
        .put("appliedSeq", view.appliedSeq)
        .put("drag", blockDragState(view))
        .put("runs", JSONArray().apply {
            editable?.getSpans(0, minOf(editable.length, 8192), TfInline::class.java)?.forEach { span ->
                put(JSONObject().put("from", editable.getSpanStart(span)).put("to", editable.getSpanEnd(span))
                    .put("bold", span.bold).put("italic", span.italic)
                    .put("strike", span.strike).put("code", span.code))
            }
        })
    val focused = view.hasFocus()
    val onScreen = onScreenLines(view)
    return withTimeoutOrNull(3000) {
        suspendCancellableCoroutine<JSONObject> { continuation ->
            val posted = engine.handler.post {
                val result = try {
                    val toolbar = engine.session?.toolbarState()
                    val from = engine.selStart
                    val to = engine.selEnd
                    val display = engine.text
                    JSONObject().put("renderer", "native-text-first").put("note", engine.noteId)
                        .put("focused", focused).put("ready", engine.session != null)
                        .put("source", engine.session?.sourceText() ?: "")
                        .put("docVersion", engine.rev.toString()).put("seq", engine.seq)
                        .put("onScreen", onScreen ?: JSONObject.NULL)
                        .put("display", display.take(8192).toString()).put("truncated", display.length > 8192)
                        .put("view", viewState)
                        .put("selection", JSONObject().put("from", from).put("to", to)
                            .put("text", display.subSequence(from, minOf(to, from + 8192)).toString())
                            .put("formats", JSONArray(toolbar?.formats?.map { it.name.lowercase() }.orEmpty())))
                        .put("composition", JSONObject().put("from", engine.mirror.composingStart)
                            .put("to", engine.mirror.composingEnd))
                        .put("toolbar", toolbar?.let {
                            JSONObject().put("heading", it.heading?.toInt() ?: 0).put("quote", it.quote)
                                .put("list", it.list?.name?.lowercase() ?: JSONObject.NULL).put("code", it.code)
                                .put("mixed", it.mixed).put("inlineAllowed", it.inlineAllowed)
                                .put("canIndent", it.canIndent).put("canOutdent", it.canOutdent)
                                .put("canUndo", it.canUndo).put("canRedo", it.canRedo)
                        } ?: JSONObject.NULL)
                } catch (e: Exception) {
                    JSONObject().put("error", e.message ?: e.javaClass.simpleName)
                }
                if (continuation.isActive) continuation.resume(result)
            }
            // Navigation can close the editor between finding its view and posting.
            if (!posted && continuation.isActive) {
                continuation.resume(JSONObject().put("ready", false).put("closed", true))
            }
        }
    } ?: JSONObject().put("error", "native editor state did not answer within 3 s")
}

/**
 * The display lines the editor shows, 1-based `{first, last}` as iOS reports them, so a receipt
 * says a swipe scrolled the note; null before it has laid out any text. A wrapped line counts
 * once; the trailing caret placeholder after the last newline is no line.
 */
internal fun onScreenLines(view: TextFirstEditText): JSONObject? {
    val layout = view.layout ?: return null
    val text = view.text ?: return null
    if (text.isEmpty() || view.height <= 0) return null
    val top = (view.scrollY - view.totalPaddingTop).coerceAtLeast(0)
    val bottom = (view.scrollY + view.height - view.totalPaddingTop - 1).coerceAtLeast(top)
    fun number(visual: Int): Int {
        val end = layout.getLineStart(visual).coerceIn(0, text.length)
        return 1 + (0 until end).count { text[it] == '\n' }
    }
    val tail = text.substring(text.lastIndexOf('\n') + 1)
    val lines = 1 + text.count { it == '\n' } - if (tail.isBlank() || tail == "\u200b") 1 else 0
    val first = number(layout.getLineForVertical(top)).coerceAtMost(lines.coerceAtLeast(1))
    val last = number(layout.getLineForVertical(bottom)).coerceIn(first, lines.coerceAtLeast(first))
    return JSONObject().put("first", first).put("last", last)
}

/**
 * `doc`: the note's display lines on screen, each with its offsets (`at`-`end`, as `Select`
 * takes them), the kind of block it draws as and its text, under `onScreen` and `more`, the
 * shape iOS answers with. Read from the spans the editor drew, so `kind` is what shows; the
 * saved markdown is `file`. Main thread; it changes nothing.
 */
internal fun nativeDoc(view: TextFirstEditText): JSONObject {
    val text = view.text?.toString().orEmpty()
    val shown = onScreenLines(view)
    val first = shown?.getInt("first") ?: 1
    val last = shown?.getInt("last") ?: 0
    val lines = JSONArray()
    var at = 0
    var number = 1
    while (at <= text.length && number <= last) {
        val newline = text.indexOf('\n', at).let { if (it < 0) text.length else it }
        if (number >= first) {
            val spans = view.text!!
            // A span over the line's first unit (an empty line's is its newline), not one ending there.
            fun <T> span(type: Class<T>) = spans.getSpans(at, at + 1, type)
                .firstOrNull { spans.getSpanStart(it) <= at && spans.getSpanEnd(it) > at }
            val list = span(TfList::class.java)
            val kind = when {
                span(TfMetadata::class.java) != null -> "frontmatter"
                span(TfHeading::class.java) != null -> "heading${span(TfHeading::class.java)!!.level}"
                span(TfCodeBlock::class.java) != null -> "code"
                span(TfDivider::class.java) != null -> "divider"
                span(TfTableRow::class.java) != null -> "table"
                list?.marker == ListMarker.Task -> if (list.checked) "task ☑" else "task ☐"
                list?.marker == ListMarker.Ordered -> "ordered"
                list != null -> "bullet"
                span(TfQuote::class.java) != null -> "quote"
                else -> "paragraph"
            }
            // The caret placeholder that ends the text is no part of the last line.
            val end = if (newline == text.length && newline > at && text[newline - 1] == '\u200B') newline - 1 else newline
            val line = JSONObject().put("line", number).put("at", at).put("end", end).put("kind", kind)
                // A list item's marker is the line's first unit, drawn, not text.
                .put("text", text.substring(if (list != null) minOf(at + 1, newline) else at, newline)
                    .replace("\uFFFC", "").replace("\u200B", ""))
            if (list != null && list.depth > 0) line.put("indent", list.depth)
            lines.put(line)
        }
        at = newline + 1
        number++
    }
    return JSONObject().put("docVersion", view.engine?.rev?.toLong() ?: JSONObject.NULL)
        .put("onScreen", shown ?: JSONObject.NULL)
        .put("more", JSONObject().put("above", view.scrollY > 0).put("below", view.scrollY < view.maxScrollY()))
        .put("lines", lines)
}

internal fun findNativeEditor(view: View): TextFirstEditText? {
    if (!view.isShown) return null
    if (view is TextFirstEditText) return view
    if (view is ViewGroup) for (index in 0 until view.childCount) {
        findNativeEditor(view.getChildAt(index))?.let { return it }
    }
    return null
}

/**
 * The block drag on screen (#444, #450), or null: whether it reflows or shows a drop line, the
 * slot its gap is at (null at home: nothing would move) and where the dimmed copy is drawn, in
 * window px, so a test can show the drop lands where the preview drew it.
 */
private fun blockDragState(view: TextFirstEditText): Any {
    val drag = view.blockLift.drag ?: return JSONObject.NULL
    val text = view.text ?: ""
    fun slot(s: com.futo.notes.textfirst.BlockSlot?): Any = s?.let {
        JSONObject().put("offset", it.offset).put("end", it.end)
            .put("line", 1 + (0 until minOf(it.offset, text.length)).count { i -> text[i] == '\n' } + if (it.end) 1 else 0)
    } ?: JSONObject.NULL
    val state = JSONObject().put("mode", if (drag.reflow != null) "reflow" else "dropLine")
    val reflow = drag.reflow?.report()
    if (reflow == null) return state.put("slot", slot(drag.slot)).put("dropLineY", drag.dropLineInWindow() ?: JSONObject.NULL)
    return state.put("gap", slot(reflow.gap)).put("opened", reflow.opened).put("landing", reflow.landing)
        .put("copy", reflow.copy?.let { JSONObject().put("left", it.left).put("top", it.top).put("right", it.right).put("bottom", it.bottom) } ?: JSONObject.NULL)
}
