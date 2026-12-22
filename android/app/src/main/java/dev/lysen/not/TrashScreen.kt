package dev.lysen.not

import androidx.compose.ui.semantics.semantics
import dev.lysen.not.ui.swipeActions
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.lysen.not.core.TrashItem
import dev.lysen.not.core.TrashKind
import dev.lysen.not.core.trashDays
import dev.lysen.not.ui.Button
import dev.lysen.not.ui.ButtonKind
import dev.lysen.not.ui.EmptyState
import dev.lysen.not.ui.Icon
import dev.lysen.not.ui.IconButton
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.SwipeAction
import dev.lysen.not.ui.SwipeRow
import dev.lysen.not.ui.Text
import dev.lysen.not.ui.ToastState
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

private fun ToastState.offerUndo(app: NotApp, scope: CoroutineScope, message: String) {
    scope.launch { offerUndo(app, message) { runCatching { app.store.undo() } } }
}

/** Deletes all of the trash for good, with Undo in the toast; nothing while it's empty. */
@Composable
internal fun EmptyTrashButton(items: List<TrashItem>, toasts: ToastState) {
    val app = LocalContext.current.applicationContext as NotApp
    val scope = rememberCoroutineScope()
    if (items.isEmpty()) return
    Button("Empty", {
        val n = runCatching { app.store.emptyTrash() }.getOrDefault(0u).toInt()
        if (n > 0) toasts.offerUndo(app, scope, if (n == 1) "1 item gone for good" else "$n items gone for good")
    }, kind = ButtonKind.Quiet)
}

/**
 * What was deleted, by day: the arrow puts an item back, a swipe deletes it for good (Undo in the
 * toast). Everything goes by itself after 30 days.
 */
internal fun LazyListScope.trashPage(items: List<TrashItem>, toasts: ToastState) {
    if (items.isEmpty()) {
        item(key = "empty") { EmptyState(R.drawable.ic_delete, "Trash is empty", "Deleted things stay here for ${trashDays()} days.") }
        return
    }
    trashByDay(items, LocalDate.now(), ZoneId.systemDefault()).forEach { (day, group) ->
        item(key = day) {
            Text(day, style = Not.type.label, color = Not.colors.inkMuted, modifier = Modifier.animateItem().padding(start = 24.dp, top = 16.dp, bottom = 4.dp))
        }
        items(group, key = { it.id }) { item -> TrashRow(item, toasts, Modifier.animateItem()) }
    }
    item(key = "kept") {
        Text(
            "Kept for ${trashDays()} days",
            style = Not.type.caption,
            color = Not.colors.inkFaint,
            textAlign = TextAlign.Center,
            modifier = Modifier.animateItem().fillMaxWidth().padding(top = 24.dp),
        )
    }
}

@Composable
private fun TrashRow(item: TrashItem, toasts: ToastState, modifier: Modifier) {
    val app = LocalContext.current.applicationContext as NotApp
    // Outlives the row, which goes at once.
    val scope = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycleScope
    val colors = Not.colors
    SwipeRow(
        start = null,
        end = SwipeAction("Delete for good", R.drawable.ic_delete, colors.danger, Color.White, dismisses = true) {
            runCatching { app.store.deleteForever(item.id) }
            toasts.offerUndo(app, scope, "Gone for good")
        },
        modifier = modifier,
    ) {
        Row(
            Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}.swipeActions().heightIn(min = 52.dp).padding(start = 24.dp, end = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(trashIcon(item.kind), trashKindName(item.kind), tint = colors.inkFaint, size = 20.dp)
            Text(item.title.ifEmpty { "Untitled" }, style = Not.type.body, maxLines = 1, modifier = Modifier.weight(1f).padding(horizontal = 14.dp))
            insideText(item)?.let { Text(it, style = Not.type.caption, color = colors.inkFaint, maxLines = 1) }
            IconButton(R.drawable.ic_undo, "Restore", {
                runCatching { app.store.restoreFromTrash(item.id) }
                toasts.offerUndo(app, scope, "Restored")
            }, tint = colors.accentInk)
        }
    }
}

/** Items (latest first) under the day they were deleted: today, yesterday, or earlier. */
internal fun trashByDay(items: List<TrashItem>, today: LocalDate, zone: ZoneId): List<Pair<String, List<TrashItem>>> =
    items.groupBy {
        val day = Instant.ofEpochMilli(it.deletedAt).atZone(zone).toLocalDate()
        if (day >= today) "Today" else if (day == today.minusDays(1)) "Yesterday" else "Earlier"
    }.toList()

private fun trashIcon(kind: TrashKind) = when (kind) {
    TrashKind.TASK -> R.drawable.ic_task_alt
    TrashKind.NOTE -> R.drawable.ic_note
    TrashKind.FOLDER -> R.drawable.ic_folder
    TrashKind.HABIT -> R.drawable.ic_repeat
    TrashKind.WORKOUT, TrashKind.EXERCISE -> R.drawable.ic_fitness
}

private fun trashKindName(kind: TrashKind) = when (kind) {
    TrashKind.TASK -> "Task"
    TrashKind.NOTE -> "Note"
    TrashKind.FOLDER -> "Folder"
    TrashKind.HABIT -> "Habit"
    TrashKind.WORKOUT -> "Workout"
    TrashKind.EXERCISE -> "Exercise"
}

private fun insideText(item: TrashItem): String? {
    val n = item.inside.toInt()
    if (n == 0) return null
    val what = when (item.kind) {
        TrashKind.TASK -> if (n == 1) "subtask" else "subtasks"
        TrashKind.FOLDER -> if (n == 1) "item" else "items"
        TrashKind.WORKOUT -> if (n == 1) "exercise" else "exercises"
        else -> if (n == 1) "item" else "items"
    }
    return "$n $what"
}
