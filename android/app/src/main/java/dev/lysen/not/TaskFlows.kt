package dev.lysen.not

import dev.lysen.not.ui.clay
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.lysen.not.core.Snooze
import dev.lysen.not.core.TaskItem
import dev.lysen.not.ui.Button
import dev.lysen.not.ui.ButtonKind
import dev.lysen.not.ui.EmptyState
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.RoundCheck
import dev.lysen.not.ui.Sheet
import dev.lysen.not.ui.Text
import dev.lysen.not.ui.Tile
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

/** What was done with a task of the Inbox: left where it is, or not, and whether that changed anything. */
private data class Choice(val skipped: Boolean, val changed: Boolean)

/**
 * The Inbox one task at a time: give it a day, a tag, park it, finish it or let it go. Each choice
 * moves on to the next; Undo takes the last choice back and returns to its task.
 */
@Composable
fun InboxFlow(viewModel: TasksViewModel, onDismiss: () -> Unit) {
    val state by viewModel.state.collectAsStateWithLifecycle()
    // Taken once, so tasks sorted away don't shift what's next.
    val queue = remember { viewModel.viewTasks(INBOX_ID) }
    var at by remember { mutableIntStateOf(0) }
    var tagging by remember { mutableStateOf(false) }
    // The choices made, to go back through.
    var made by remember { mutableStateOf(emptyList<Choice>()) }
    var edits by remember { mutableStateOf(viewModel.edits()) }
    fun choose(skip: Boolean = false, change: () -> Unit) {
        val before = viewModel.edits()
        change()
        edits = viewModel.edits()
        made = made + Choice(skip, edits != before)
        at++
    }
    fun back() {
        // Something else changed since (a widget, a notification): that isn't this sheet's to undo.
        if (made.last().changed && viewModel.edits() == edits) viewModel.undo()
        edits = viewModel.edits()
        made = made.dropLast(1)
        at--
    }
    val backButton: @Composable () -> Unit = {
        made.lastOrNull()?.let {
            Button(if (it.changed) "Undo" else "Back", ::back, kind = ButtonKind.Quiet, icon = R.drawable.ic_undo)
        }
    }
    Sheet(onDismiss) { close ->
        AnimatedContent(at < queue.size, label = "inbox") { sorting ->
            if (!sorting) {
                InboxSorted(skipped = made.count { it.skipped }, backButton, close)
                return@AnimatedContent
            }
            Column(Modifier.padding(horizontal = 20.dp).padding(bottom = 20.dp)) {
                Row(Modifier.fillMaxWidth().heightIn(min = 44.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text("Process Inbox", style = Not.type.title, modifier = Modifier.weight(1f))
                    backButton()
                }
                // The last task stays while this page fades out.
                val shown = at.coerceAtMost(queue.lastIndex)
                InboxProgress(shown, queue.size)
                AnimatedContent(shown, label = "inbox task") { index -> InboxTask(queue[index]) }
                val task = queue[shown]
                TileGrid(
                    listOf(
                        { m -> Tile("Today", R.drawable.ic_today, { choose { viewModel.moveToToday(listOf(task)) } }, m) },
                        { m -> Tile("Tomorrow", R.drawable.ic_calendar, { choose { viewModel.snooze(listOf(task), Snooze.TOMORROW) } }, m) },
                        { m -> Tile("Weekend", R.drawable.ic_calendar, { choose { viewModel.snooze(listOf(task), Snooze.WEEKEND) } }, m) },
                        { m -> Tile("Someday", R.drawable.ic_someday, { choose { viewModel.setSomeday(task) } }, m) },
                        { m -> Tile("Tag…", R.drawable.ic_tag, { tagging = true }, m) },
                        { m -> Tile("Done", R.drawable.ic_check, { choose { viewModel.toggle(task) } }, m) },
                        { m -> Tile("Delete", R.drawable.ic_delete, { choose { viewModel.delete(task) } }, m, danger = true) },
                        { m -> Tile("Skip", R.drawable.ic_arrow_forward, { choose(skip = true) {} }, m) },
                    ),
                    Modifier.padding(top = 16.dp),
                )
                if (tagging) {
                    TagsDialog(task.tags, state, onSave = {
                        choose { viewModel.setTags(task.id, it) }
                    }, onDismiss = { tagging = false })
                }
            }
        }
    }
}

/** How far along: a bar that fills, and the same in words. */
@Composable
private fun InboxProgress(at: Int, count: Int) {
    val filled by animateFloatAsState((at + 1f) / count, label = "inbox progress")
    Row(Modifier.padding(top = 4.dp, bottom = 16.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f).height(6.dp).clip(CircleShape).background(Not.colors.accentSoft)) {
            Box(Modifier.fillMaxWidth(filled).height(6.dp).clip(CircleShape).background(Not.colors.accent))
        }
        Text("${at + 1} of $count", style = Not.type.caption, color = Not.colors.inkMuted, modifier = Modifier.padding(start = 12.dp))
    }
}

@Composable
private fun InboxTask(task: TaskItem) {
    Column(
        Modifier
            .fillMaxWidth()
            .clay(Not.colors.clay.well, RoundedCornerShape(20.dp))
            .heightIn(min = 96.dp)
            .padding(18.dp),
    ) {
        Text(task.title, style = Not.type.title)
        TaskMeta(task, done = false)
        task.notes.lineSequence().firstOrNull { it.isNotBlank() }?.let {
            Text(it, style = Not.type.body, color = Not.colors.inkMuted, maxLines = 3, modifier = Modifier.padding(top = 6.dp))
        }
    }
}

/** Equal tiles, always in the same places: four a row, or two with large text. */
@Composable
private fun TileGrid(tiles: List<@Composable (Modifier) -> Unit>, modifier: Modifier = Modifier) {
    val perRow = if (LocalDensity.current.fontScale > 1.2f) 2 else 4
    Column(modifier, verticalArrangement = Arrangement.spacedBy(10.dp)) {
        tiles.chunked(perRow).forEach { row ->
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) { row.forEach { it(Modifier.weight(1f)) } }
        }
    }
}

/** The end of the Inbox, which says so when tasks were left in it. */
@Composable
private fun InboxSorted(skipped: Int, backButton: @Composable () -> Unit, close: () -> Unit) {
    Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp).padding(bottom = 20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        EmptyState(
            R.drawable.ic_inbox,
            if (skipped == 0) "All sorted" else "That's all of them",
            when (skipped) {
                0 -> "Every task has its place."
                1 -> "The one you skipped is still here."
                else -> "The $skipped you skipped are still here."
            },
            top = 20.dp,
        )
        Row(Modifier.padding(top = 28.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            backButton()
            Button("Close", close)
        }
    }
}

/** Everything completed, by day, latest first; tapping the check reopens one. */
@Composable
fun LogbookSheet(viewModel: TasksViewModel, onDismiss: () -> Unit) {
    val app = LocalContext.current.applicationContext as NotApp
    val version by app.changes.collectAsStateWithLifecycle()
    val done = remember(version) { viewModel.logbook() }
    val zone = ZoneId.systemDefault()
    val today = LocalDate.now()
    val days = done.groupBy { Instant.ofEpochMilli(it.completedAt ?: 0).atZone(zone).toLocalDate() }
    Sheet(onDismiss) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 12.dp).padding(bottom = 20.dp)) {
            Text("Logbook", style = Not.type.title, modifier = Modifier.padding(start = 14.dp, top = 4.dp, bottom = 8.dp))
            if (done.isEmpty()) EmptyState(R.drawable.ic_history, "Nothing yet", "Tasks you complete are kept here, by day.")
            days.forEach { (day, tasks) ->
                val label = when (day) {
                    today -> "Today"
                    today.minusDays(1) -> "Yesterday"
                    else -> day.format(DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM))
                }
                Row(Modifier.padding(start = 14.dp, top = 14.dp, bottom = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(label, style = Not.type.label, color = Not.colors.inkMuted)
                    Text("  ${tasks.size}", style = Not.type.label, color = Not.colors.inkFaint)
                }
                tasks.forEach { task ->
                    Row(Modifier.fillMaxWidth().heightIn(min = 44.dp), verticalAlignment = Alignment.CenterVertically) {
                        RoundCheck(true, { viewModel.restore(task) }, size = 20.dp, contentDescription = task.title)
                        Column(Modifier.weight(1f).padding(start = 4.dp)) {
                            Text(task.title, style = Not.type.body, color = Not.colors.inkMuted, textDecoration = TextDecoration.LineThrough, maxLines = 1)
                            if (task.tags.isNotEmpty()) Text(task.tags.joinToString(" ") { "#$it" }, style = Not.type.caption, color = Not.colors.inkFaint)
                        }
                    }
                }
            }
        }
    }
}
