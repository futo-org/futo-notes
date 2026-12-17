package com.futo.notes.ui

import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.puppet.PuppetVerb
import com.futo.notes.puppet.PuppetVerbScope
import com.futo.notes.ui.theme.FutoTheme
import com.futo.notes.ui.theme.FutoType
import com.futo.notes.FullResetRefused
import uniffi.futo_notes_ffi.NoteException

/**
 * Why a Full reset failed, as its dialog tells it. [Incomplete] is the reset that removed what
 * it could: the dialog counts the notes left (null when a folder left could not be read) and
 * says what to do.
 */
sealed interface FullResetFailure {
    data object Failed : FullResetFailure
    data class Incomplete(val notesLeft: Long?) : FullResetFailure
    /** The check before a reset refused the folder: nothing was removed or disconnected. */
    data object Refused : FullResetFailure

    companion object {
        /** A wipe that refused the folder ([NoteException.ResetRefused]) is [Failed]:
         *  sync was already disconnected by then. */
        fun from(error: Exception): FullResetFailure = when (error) {
            is NoteException.ResetIncomplete -> Incomplete(error.notesLeft?.toLong())
            is FullResetRefused -> Refused
            else -> Failed
        }
    }
}

/** The dialog a failed Full reset leaves up until it is closed [settings.md]. */
@Composable
internal fun FullResetFailureDialog(failure: FullResetFailure, onDismiss: () -> Unit) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    // While it is up it is all a person can reach.
    PuppetVerbScope(modal = true) {
        listOf(PuppetVerb("DismissDialog", controls = listOf("common.actions.close")) { onDismiss() })
    }
    val title = when (failure) {
        FullResetFailure.Failed -> localization.localizedText("settings.danger.failed")
        is FullResetFailure.Incomplete -> localization.localizedText("settings.danger.incomplete.title")
        FullResetFailure.Refused -> localization.localizedText("settings.danger.refused.title")
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = c.surface,
        title = { Text(title, style = FutoType.title, color = c.textPrimary) },
        text = if (failure is FullResetFailure.Incomplete) {
            {
                Text(
                    listOf(
                        localization.localizedText(
                            "settings.danger.incomplete.notesLeft",
                            // An unknown count reads as the =0 line, which names no number.
                            mapOf("count" to (failure.notesLeft ?: 0L)),
                        ),
                        localization.localizedText("settings.danger.incomplete.android.cause"),
                        localization.localizedText("settings.danger.incomplete.android.steps"),
                    ).joinToString("\n\n"),
                    style = FutoType.body,
                    color = c.textSecondary,
                )
            }
        } else if (failure == FullResetFailure.Refused) {
            {
                Text(
                    localization.localizedText("settings.danger.refused.cause"),
                    style = FutoType.body,
                    color = c.textSecondary,
                )
            }
        } else {
            null
        },
        confirmButton = {
            TextButton(onClick = onDismiss) {
                Text(localization.localizedText("common.actions.close"), color = c.accent)
            }
        },
    )
}
