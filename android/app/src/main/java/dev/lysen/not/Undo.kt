package dev.lysen.not

import dev.lysen.not.ui.ToastState
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/**
 * Says what was just done, with Undo. The offer is for that change only: the next one made on this
 * phone takes it away, so Undo never reverts something newer than what the toast says.
 */
suspend fun ToastState.offerUndo(app: NotApp, message: String, undo: () -> Unit) = coroutineScope {
    val made = app.store.edits()
    val newer = launch {
        app.changes.first { app.store.edits() != made }
        dismiss()
    }
    val tapped = show(message, action = "Undo")
    newer.cancel()
    if (tapped && app.store.edits() == made) undo()
}
