package com.futo.notes.sync.hosted

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * A store purchase reached the server outside the wizard — on start, or as
 * Play reported it — so an open hosted screen reads the account again.
 */
object HostedStoreEvents {
    private val changes = MutableStateFlow(0L)
    val changed: StateFlow<Long> = changes.asStateFlow()

    fun billingChanged() {
        changes.value += 1
    }
}
