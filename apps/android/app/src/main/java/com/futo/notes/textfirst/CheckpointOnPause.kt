package com.futo.notes.textfirst

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** Save on pause, ahead of the debounce: the process may not come back. */
@Composable
internal fun CheckpointOnPause(lifecycle: Lifecycle, controller: TextFirstController, scope: CoroutineScope) {
    DisposableEffect(lifecycle, controller) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_PAUSE) scope.launch { controller.checkpoint() }
        }
        lifecycle.addObserver(observer)
        onDispose { lifecycle.removeObserver(observer) }
    }
}
