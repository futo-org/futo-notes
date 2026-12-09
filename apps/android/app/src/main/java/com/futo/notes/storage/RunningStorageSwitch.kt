package com.futo.notes.storage

import kotlinx.coroutines.Job

/**
 * The storage switch running in this process, if any. A switch outlives the
 * activity that started it, so an activity created while it runs (a fold or
 * density change mid-move) waits for it to end before startup recovery or
 * opening a vault: the switch owns the journal and both roots until then. It
 * ends in a restart into the destination, or with the source kept, which
 * that activity then opens as any launch would. Main thread only.
 */
internal object RunningStorageSwitch {
    var job: Job? = null

    suspend fun awaitEnd() {
        job?.join()
    }
}
