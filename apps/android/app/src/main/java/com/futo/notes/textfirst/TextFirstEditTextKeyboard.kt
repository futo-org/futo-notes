package com.futo.notes.textfirst

import android.view.inputmethod.InputMethodManager

internal fun TextFirstEditText.showKeyboard() {
    requestFocus()
    context.getSystemService(InputMethodManager::class.java).showSoftInput(this, InputMethodManager.SHOW_IMPLICIT)
}

internal fun TextFirstEditText.hideKeyboard() {
    keyboardHides++
    context.getSystemService(InputMethodManager::class.java).hideSoftInputFromWindow(windowToken, 0)
    clearFocus()
}

internal fun TextFirstEditText.restartKeyboard() {
    context.getSystemService(InputMethodManager::class.java).restartInput(this)
}

/** The keyboard goes away but the note keeps focus and its caret: the table size picker stands in its place. */
internal fun TextFirstEditText.hideKeyboardKeepingFocus() {
    keyboardHides++
    context.getSystemService(InputMethodManager::class.java).hideSoftInputFromWindow(windowToken, 0)
}
