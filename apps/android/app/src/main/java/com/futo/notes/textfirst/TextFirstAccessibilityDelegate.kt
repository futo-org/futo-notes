package com.futo.notes.textfirst

import android.os.Bundle
import android.view.View
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction

/**
 * Accessibility services cannot set the note's text. TextView's own Set text would replace the Editable behind the
 * engine's back (#1881), and the engine has no edit yet that leaves images, tables and code blocks whole when a
 * service rewrites a range of them.
 */
internal class TextFirstAccessibilityDelegate : View.AccessibilityDelegate() {
    override fun performAccessibilityAction(host: View, action: Int, arguments: Bundle?): Boolean {
        if (action == AccessibilityNodeInfo.ACTION_SET_TEXT) return false
        return super.performAccessibilityAction(host, action, arguments)
    }

    override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
        super.onInitializeAccessibilityNodeInfo(host, info)
        info.removeAction(AccessibilityAction.ACTION_SET_TEXT)
    }
}
