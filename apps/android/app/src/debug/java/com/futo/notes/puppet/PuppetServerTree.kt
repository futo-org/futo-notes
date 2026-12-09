package com.futo.notes.puppet

import android.graphics.Point
import android.os.Build
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.view.inspector.WindowInspector
import android.widget.AdapterView
import android.widget.TextView
import androidx.compose.ui.platform.ViewRootForTest
import androidx.compose.ui.semantics.SemanticsConfiguration
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.roundToIntRect
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import com.futo.notes.puppet.PuppetServer.Binding
import org.json.JSONArray
import org.json.JSONObject

/**
 * Every Compose root on screen as its merged semantics, root windows bottom to top, so a
 * dialog, popup or menu comes after the screen under it. Nodes are clipped to the part of
 * the display a tap reaches the app in — not under the keyboard or a tappable system bar,
 * which are other processes' windows. On the main thread, like the views it reads.
 */
internal fun tree(bound: Binding): PuppetReply = tree(bound.shellView, windows(bound), bound)

/** The tree read from [anchor]'s display, with the shell's rows and controls once there is one. */
internal fun tree(anchor: View, all: List<View>, bound: Binding?): PuppetReply {
    val screen = screenSize(anchor)
    val screenRect = touchableScreen(anchor, screen)
    // A dialog's window is touch-modal: a tap outside its box dismisses it instead of
    // reaching the screen beneath, so nothing below the topmost one is on screen.
    val modal = touchModalAbove(all, null)
    val windows = all.drop(modal.coerceAtLeast(0))
    val seen = mutableListOf<PuppetContract.SeenNode>()
    var index = 0
    for (window in windows) {
        val roots = composeRoots(window)
        for (root in roots) {
            val rootRect = root.view.screenRect()
            walk(root.semanticsOwner.rootSemanticsNode, rootRect.topLeft, rootRect.intersect(screenRect), index++, seen)
        }
        if (roots.isEmpty() && window.isShown && isPopup(window)) walkViews(window, screenRect, index++, seen)
    }
    val rows = bound?.let { PuppetVerbs.listRows(it.navigator.currentScreen) }.orEmpty()
    val controls = bound?.let(::controlLabels) ?: JSONObject()
    val tree = PuppetContract.tree(density(anchor), screen, seen, rows)
    if (bound != null && PuppetVerbs.verb(ACCEPT_COMPLETION, bound.navigator.currentScreen) != null) {
        nameCompletionRows(tree.getJSONArray("nodes"))
    }
    return PuppetReply(200, tree.put("controls", controls).toString())
}

private const val ACCEPT_COMPLETION = "AcceptWikilinkCompletion"

/**
 * A `[[` suggestion is its note's row in the editor's menu, and picking it is one verb: named
 * on the row (`verb`), never in `controls` by the row's label. A label is a note's title there,
 * and a note titled "Close" took the menu's Close button's verb with it.
 */
internal fun nameCompletionRows(nodes: JSONArray) {
    for (node in (0 until nodes.length()).map(nodes::getJSONObject)) {
        if (node.getString("section") == "menu" && node.optString("id").startsWith("note:")) {
            node.put("verb", ACCEPT_COMPLETION)
        }
    }
}

/**
 * What this screen's verbs' controls read now, in the app's language, each with the verbs
 * it stands for: `/tree`'s `controls`, which futo-puppet matches rows against to print
 * `→ Verb`. The verbs are `/actions`' own: the listener's for this screen, and the
 * screen's registered ones (a dialog's alone while one is up).
 */
private fun controlLabels(bound: Binding): JSONObject {
    val localization = bound.localization
    val current = bound.navigator.currentScreen
    val native = if (PuppetVerbs.modalUp()) {
        emptyList()
    } else {
        PuppetContract.nativeNames(current, bound.navigator.canGoBack)
            .map { name -> name to PuppetContract.nativeControls[name].orEmpty() }
    }
    return PuppetContract.controlLabels(
        native + PuppetVerbs.all(current).map { it.name to it.controls },
        { key -> localization.localizedText(key) },
    )
}

internal fun windows(bound: Binding): List<View> = if (Build.VERSION.SDK_INT >= 29) {
    WindowInspector.getGlobalWindowViews()
} else {
    listOf(bound.shellView.rootView) // API 28: the activity's own window, without its dialogs
}

/**
 * The index of the topmost touch-modal window other than the activity's own (a dialog,
 * a focusable popup), or -1; with [above], only one stacked over that window counts.
 */
internal fun touchModalAbove(all: List<View>, above: View?): Int {
    val floor = above?.let(all::indexOf) ?: -1
    return all.indexOfLast { window ->
        val params = window.layoutParams as? WindowManager.LayoutParams
        all.indexOf(window) > floor && params != null && PuppetContract.touchModal(params.type, params.flags)
    }
}

/**
 * Whether a window of the app's own stacked over [above] takes a touch itself, so the
 * activity's window never records it. With the touch's display point [at], a window that holds
 * it: the editor's selection handles, its Cut/Copy/Paste menu, a PopupMenu. Without one, a
 * platform popup with no Compose in it that has a button (the floating text menu, a
 * PopupMenu): a text caret's handle is such a window too, and a touch the app never received
 * must still read as one while it shows.
 */
internal fun popupCovers(all: List<View>, above: View, at: Pair<Double, Double>?): Boolean =
    all.drop(all.indexOf(above) + 1).any { window ->
        window.isShown && if (at != null) {
            window.screenRect().let { rect ->
                at.first >= rect.left && at.first < rect.right && at.second >= rect.top && at.second < rect.bottom
            }
        } else {
            isPopup(window) && composeRoots(window).isEmpty() &&
                mutableListOf<PuppetContract.SeenNode>().also { walkViews(window, window.screenRect(), 0, it) }.size > 1
        }
    }

/** A window over the activity's own: a popup, menu or dialog, not the screen. */
private fun isPopup(window: View) =
    (window.layoutParams as? WindowManager.LayoutParams)?.type != WindowManager.LayoutParams.TYPE_BASE_APPLICATION

/** Pre-order, each node clipped to its ancestors; an unplaced node (a list's prefetch) is not on screen. */
private fun walk(
    node: SemanticsNode,
    origin: IntOffset,
    clip: IntRect,
    window: Int,
    into: MutableList<PuppetContract.SeenNode>,
) {
    if (!node.layoutInfo.isPlaced) return
    val rect = node.boundsInRoot.roundToIntRect().translate(origin).intersect(clip)
    if (rect.width <= 0 || rect.height <= 0) return
    val seen = PuppetContract.SeenNode(node.config, rect, window)
    into.add(seen)
    for (child in node.children) walk(child, origin, rect, window, into)
    seen.end = into.size
}

/**
 * A window with no Compose in it is a platform popup the app opened: the editor's floating
 * text menu (Cut, Copy, Paste) or a PopupMenu (a table grip's Add above, Delete row). It has
 * no semantics, so its views stand in: the window is a popup (its section reads `menu`), and
 * each shown view that takes a click and reads as text, or a list's item, is a button.
 */
private fun walkViews(window: View, clip: IntRect, index: Int, into: MutableList<PuppetContract.SeenNode>) {
    val windowRect = window.screenRect().intersect(clip)
    if (windowRect.width <= 0 || windowRect.height <= 0) return
    val popup = PuppetContract.SeenNode(SemanticsConfiguration().apply { set(SemanticsProperties.IsPopup, Unit) }, windowRect, index)
    into.add(popup)
    fun visit(view: View) {
        if (!view.isShown) return
        val rect = view.screenRect().intersect(windowRect)
        if (rect.width <= 0 || rect.height <= 0) return
        // A PopupMenu's rows are a list's items: the list takes the click, not the row.
        val list = view.parent as? AdapterView<*>
        val label = (if (list != null) texts(view).joinToString(" ") else (view as? TextView)?.text ?: view.contentDescription)
            ?.toString()?.trim().orEmpty()
        if ((view.isClickable || list != null) && view.isEnabled && label.isNotEmpty()) {
            val click = if (list != null) {
                { list.getPositionForView(view).let { list.performItemClick(view, it, list.getItemIdAtPosition(it)) } }
            } else {
                { view.performClick() }
            }
            into.add(PuppetContract.SeenNode(PuppetContract.popupControl(label, click), rect, index).also { it.end = into.size + 1 })
            return
        }
        if (view is ViewGroup) for (child in 0 until view.childCount) visit(view.getChildAt(child))
    }
    visit(window)
    popup.end = into.size
}

private fun texts(view: View): List<CharSequence> = when {
    !view.isShown -> emptyList()
    view is TextView -> listOfNotNull(view.text?.takeIf { it.isNotBlank() })
    view is ViewGroup -> (0 until view.childCount).flatMap { texts(view.getChildAt(it)) }
    else -> emptyList()
}

private fun composeRoots(view: View): List<ViewRootForTest> = when {
    !view.isShown -> emptyList()
    view is ViewRootForTest -> listOf(view)
    view is ViewGroup -> (0 until view.childCount).flatMap { composeRoots(view.getChildAt(it)) }
    else -> emptyList()
}

/**
 * `ponytail:` the shell window's insets, read as display coordinates because the window
 * is the whole display edge to edge; a split-screen window would need its own origin.
 */
private fun touchableScreen(view: View, screen: IntSize): IntRect {
    val covered = ViewCompat.getRootWindowInsets(view)
        ?.getInsets(WindowInsetsCompat.Type.ime() or WindowInsetsCompat.Type.tappableElement())
        ?: return IntRect(0, 0, screen.width, screen.height)
    return IntRect(covered.left, covered.top, screen.width - covered.right, screen.height - covered.bottom)
}

private fun density(view: View) = view.resources.displayMetrics.density

/** The whole display in its current rotation, system bars included: what `adb shell input` addresses. */
@Suppress("DEPRECATION")
private fun screenSize(view: View): IntSize {
    val size = Point()
    (view.display ?: view.context.getSystemService(WindowManager::class.java).defaultDisplay).getRealSize(size)
    return IntSize(size.x, size.y)
}

private fun View.screenRect(): IntRect {
    val location = IntArray(2).also(::getLocationOnScreen)
    return IntRect(location[0], location[1], location[0] + width, location[1] + height)
}
