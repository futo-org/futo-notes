package com.futo.notes.puppet

import com.futo.notes.puppet.PuppetServer.Binding
import com.futo.notes.textfirst.imeReplace
import com.futo.notes.ui.navigation.Screen
import kotlinx.coroutines.TimeoutCancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeout
import org.json.JSONObject
import kotlin.coroutines.resume

internal suspend fun forward(
    bound: Binding,
    command: String,
    argsJson: String,
): PuppetReply {
    val view = findNativeEditor(bound.shellView.rootView)
        ?: return PuppetContract.refusal(503, "native editor is not on screen")
    if (command == "do") {
        val request = JSONObject(argsJson)
        val args = request.optJSONObject("args") ?: JSONObject()
        when (val verb = request.getString("verb")) {
            "FocusEditor" -> {
                view.requestFocus()
                view.context.getSystemService(android.view.inputmethod.InputMethodManager::class.java)
                    .showSoftInput(view, android.view.inputmethod.InputMethodManager.SHOW_IMPLICIT)
            }
            "BlurEditor" -> {
                view.clearFocus()
                view.context.getSystemService(android.view.inputmethod.InputMethodManager::class.java)
                    .hideSoftInputFromWindow(view.windowToken, 0)
            }
            "Select" -> {
                val from = args.getInt("from")
                val to = args.optInt("to", from)
                if (from < 0 || to < from || to > (view.text?.length ?: 0))
                    return PuppetContract.refusal(409, "selection is outside the current native display")
                view.setSelection(from, to)
            }
            "Replace" -> {
                val engine = view.engine
                    ?: return PuppetContract.refusal(503, "native editor engine unavailable")
                // Matched and replaced in one task on the editor's thread, where keyboard input
                // lands too (EngineInputConnection.getHandler): no input can move the text in
                // between. A literal replacement, as a keyboard's correction is: no paired
                // typing or input rule, so `*` replaces rather than wraps.
                val refusal = suspendCancellableCoroutine<PuppetVerbRefusal?> { continuation ->
                    val posted = engine.handler.post {
                        val outcome = try {
                            val range = replaceRange(args, engine.mirror.text.toString())
                            engine.imeReplace(range.first, range.last + 1, args.getString("text"))
                            null
                        } catch (refused: PuppetVerbRefusal) {
                            refused
                        }
                        if (continuation.isActive) continuation.resume(outcome)
                    }
                    if (!posted && continuation.isActive) {
                        continuation.resume(PuppetVerbRefusal(503, "native editor thread unavailable"))
                    }
                }
                if (refusal != null) return PuppetContract.refusal(refusal.status, refusal.message)
            }
            "Insert", "Type" -> {
                val input = view.onCreateInputConnection(android.view.inputmethod.EditorInfo())
                    ?: return PuppetContract.refusal(503, "native input connection unavailable")
                if (!input.commitText(args.getString("text"), 1))
                    return PuppetContract.refusal(409, "native input refused the edit")
            }
            "MoveBlock" -> return moveBlockVerb(view, args)
            else -> return PuppetContract.refusal(404, "unknown native editor verb: $verb")
        }
        return PuppetReply(200, JSONObject().put("ok", true).toString())
    }
    if (command == "actions") {
        return PuppetReply(200, JSONObject().put("actions", nativeEditorActions()).toString())
    }
    if (command == "doc") {
        if (argsJson.isNotBlank() && JSONObject(argsJson).length() > 0) {
            return PuppetContract.refusal(400, "doc takes no arguments on Android: it reads the lines on screen")
        }
        return PuppetReply(200, nativeDoc(view).toString())
    }
    return PuppetContract.refusal(404, "unknown native editor query: $command")
}

/**
 * The display range `Replace {find, text}` selects: `find` must occur exactly once in the
 * editor's display text (what `state.editor.display` shows), so a stale or ambiguous
 * target refuses instead of editing the wrong place. An empty range is never returned.
 */
internal fun replaceRange(args: JSONObject, display: String): IntRange {
    val find = args.optString("find", "")
    if (find.isEmpty()) throw PuppetVerbRefusal(400, "Replace takes a non-empty \"find\" and a \"text\"")
    if (!args.has("text")) throw PuppetVerbRefusal(400, "Replace takes a \"text\" to put in place of \"find\"")
    val first = display.indexOf(find)
    if (first < 0) throw PuppetVerbRefusal(409, "\"$find\" is not in the note's display text")
    if (display.indexOf(find, first + 1) >= 0) {
        throw PuppetVerbRefusal(409, "\"$find\" occurs more than once in the note's display text; make it longer to name one place")
    }
    return first until first + find.length
}

/** The native editor's answer to [command] as an object, or null when it gave none. */
internal suspend fun forwardedObject(bound: Binding, command: String): JSONObject? {
    val forwarded = forward(bound, command, "{}")
    return if (forwarded.status == 200) runCatching { JSONObject(forwarded.body) }.getOrNull() else null
}

/** Off the editor, a name this screen did not register is another screen's verb or the editor's. */
internal fun requireOpenEditor(screen: Screen, action: String): PuppetReply? =
    if (screen is Screen.Editor) {
        null
    } else {
        PuppetContract.refusal(
            404,
            PuppetContract.offScreen(action, screen) +
                " (an editor verb needs an open editor; none is on the navigation stack)",
        )
    }

/**
 * The editor on top of the stack has read its note from disk — before that, a
 * write would be overwritten by the load. Waits
 * up to three seconds; null when the editor is loaded or no note is open, a
 * refusal when the editor on top changed during the wait.
 */
internal suspend fun awaitEditorLoaded(bound: Binding, action: String): PuppetReply? {
    val screen = bound.navigator.currentScreen as? Screen.Editor ?: return null
    val deadline = System.nanoTime() + 3_000_000_000L
    while (PuppetVerbs.openNote == null || !PuppetVerbs.openNoteLoaded) {
        if (System.nanoTime() >= deadline) {
            return PuppetContract.refusal(
                503, "$action: the editor has not finished loading ${PuppetVerbs.openNote ?: screen.noteId}",
            )
        }
        delay(50)
    }
    // One more turn so the recomposition that pushes the body reaches the
    // editor before the caller writes into it.
    delay(50)
    // The request was for the editor on top when it arrived: if another took its place while
    // waiting (that note failed to open, navigation moved on), its lines name other text.
    if (bound.navigator.currentScreen !== screen) {
        return PuppetContract.refusal(409, "$action: the note on screen changed from ${screen.noteId} while it loaded; nothing was done")
    }
    return null
}


internal fun nativeEditorActions(): org.json.JSONArray = org.json.JSONArray().apply {
    for (name in listOf("FocusEditor", "BlurEditor", "Select", "Insert", "Replace", "Type", "MoveBlock")) {
        val schema = when (name) {
            "MoveBlock" -> PuppetContract.schema(listOf("line"), listOf("column", "before", "after"), integers = listOf("line", "column", "before", "after"))
            "Select" -> PuppetContract.schema(listOf("from"), listOf("to"), integers = listOf("from", "to"))
            "Insert", "Type" -> PuppetContract.schema(listOf("text"))
            "Replace" -> PuppetContract.schema(listOf("find", "text"))
            else -> PuppetContract.schema(emptyList())
        }
        put(JSONObject().put("name", name).put("schema", schema))
    }
}
