package com.futo.notes.ui

import uniffi.futo_notes_ffi.forbiddenTitleCharacters
import uniffi.futo_notes_ffi.maxTitleLength

/**
 * What the live title filter strips and caps while typing, read once from the Rust title
 * rules (futo-notes-model, through UniFFI): the characters `validateTitle` rejects
 * (`< > : " / \ | ? *` and the C0, DEL and C1 controls) and the length cap. Authoritative
 * validation and its messages still come from `validateTitle`.
 */
object TitleSpec {
    val forbiddenChars: Regex by lazy {
        Regex(forbiddenTitleCharacters().joinToString("", "[", "]") { "\\x{%X}".format(it.toInt()) })
    }

    /** Max title length (UTF-16 units). */
    val maxLength: Int by lazy { maxTitleLength().toInt() }
}
