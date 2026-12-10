package com.futo.notes.puppet

import android.content.ClipData
import android.content.ClipboardManager
import com.futo.notes.puppet.PuppetServer.Binding
import org.json.JSONObject

/**
 * The clipboard the `clipboard` query reads and fills. On Android it is the device's own:
 * the editor's Copy, Cut and Paste (its text menu, a keyboard's keys) go through the system
 * clipboard, and puppet has no Copy verb with a buffer of its own, as iOS and desktop do.
 */
internal interface PuppetClipboardAccess {
    /** The clip's plain text and HTML (`""` when it has none), or null when it is empty. */
    fun read(): Pair<String, String>?
    fun clear()
    fun write(text: String, html: String)
}

/**
 * `clipboard`: `{"clipboard": {"text","html"} | null}`, the shape iOS and desktop answer.
 * `{"clear":true}` empties it, then `{"text","html"?}` fills it as copying from another app
 * would, for the editor's Paste. Desktop's `image` is refused, not ignored.
 */
internal fun puppetClipboard(args: JSONObject, access: PuppetClipboardAccess): PuppetReply {
    if (args.has("image")) {
        return PuppetContract.refusal(400, "clipboard takes no \"image\" on Android: only {\"clear\"}, {\"text\",\"html\"?}")
    }
    if (args.has("text") && args.opt("text") !is String) {
        return PuppetContract.refusal(400, "clipboard's \"text\" is a string")
    }
    if (args.optBoolean("clear")) access.clear()
    if (args.has("text")) access.write(args.getString("text"), args.optString("html", ""))
    val clip = access.read()?.let { (text, html) -> JSONObject().put("text", text).put("html", html) }
    return PuppetReply(200, JSONObject().put("clipboard", clip ?: JSONObject.NULL).toString())
}

/**
 * [puppetClipboard] on the device's clipboard. Android lets only the app with window focus
 * read it and answers anyone else an empty clip, so that is refused rather than read as empty.
 * Main thread.
 */
internal fun puppetClipboard(bound: Binding, body: String): PuppetReply {
    if (windows(bound).none { it.hasWindowFocus() }) {
        return PuppetContract.refusal(
            409,
            "the app does not have window focus (another window, such as the system's clipboard " +
                "preview, took it), and Android shows the clipboard only to the focused app",
        )
    }
    val context = bound.shellView.context
    val manager = context.getSystemService(ClipboardManager::class.java)
    return puppetClipboard(
        arguments(body),
        object : PuppetClipboardAccess {
            override fun read(): Pair<String, String>? {
                val item = manager.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0) ?: return null
                return item.coerceToText(context).toString() to item.htmlText.orEmpty()
            }

            override fun clear() = manager.clearPrimaryClip()

            override fun write(text: String, html: String) = manager.setPrimaryClip(
                if (html.isEmpty()) ClipData.newPlainText("futo-puppet", text)
                else ClipData.newHtmlText("futo-puppet", text, html),
            )
        },
    )
}
