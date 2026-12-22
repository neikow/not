package dev.lysen.not

import dev.lysen.not.ui.clay
import androidx.compose.animation.AnimatedContent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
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
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.lysen.not.core.Snooze
import dev.lysen.not.ui.Button
import dev.lysen.not.ui.ButtonKind
import dev.lysen.not.ui.EmptyState
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.RoundCheck
import dev.lysen.not.ui.Sheet
import dev.lysen.not.ui.Text
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

/**
 * The Inbox one task at a time: give it a day, a tag, park it, finish it or let it go. Each choice
 * moves on to the next; Undo, at the top, takes the last choice back and returns to its task.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun InboxFlow(viewModel: TasksViewModel, onDismiss: () -> Unit) {
    val state by viewModel.state.collectAsStateWithLifecycle()
    // Taken once, so tasks sorted away don't shift what's next.
    val queue = remember { viewModel.viewTasks(INBOX_ID) }
    var at by remember { mutableIntStateOf(0) }
    var tagging by remember { mutableStateOf(false) }
    // The choices made, to go back through: whether each changed something (a skip doesn't).
    var made by remember { mutableStateOf(emptyList<Boolean>()) }
    var edits by remember { mutableStateOf(viewModel.edits()) }
    fun choose(change: () -> Unit) {
        val before = viewModel.edits()
        change()
        edits = viewModel.edits()
        made = made + (edits != before)
        at++
    }
    fun back() {
        // Something else changed since (a widget, a notification): that isn't this sheet's to undo.
        if (made.last() && viewModel.edits() == edits) viewModel.undo()
        edits = viewModel.edits()
        made = made.dropLast(1)
        at--
    }
    Sheet(onDismiss) { close ->
        Column(Modifier.padding(horizontal = 20.dp).padding(bottom = 20.dp)) {
            Row(Modifier.fillMaxWidth().heightIn(min = 44.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("Process Inbox", style = Not.type.title, modifier = Modifier.weight(1f))
                made.lastOrNull()?.let { changed ->
                    Button(if (changed) "Undo" else "Back", ::back, kind = ButtonKind.Quiet, icon = R.drawable.ic_undo)
                }
            }
            Text(
                if (at < queue.size) "${at + 1} of ${queue.size}" else "Done",
                style = Not.type.caption,
                color = Not.colors.inkMuted,
                modifier = Modifier.padding(bottom = 16.dp),
            )
            AnimatedContent(at, label = "inbox task") { index ->
                val task = queue.getOrNull(index)
                if (task == null) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally, modifier = Modifier.fillMaxWidth()) {
                        EmptyState(R.drawable.ic_inbox, "All sorted", "Everything in the Inbox has a place now.")
                        Button("Close", close)
                    }
                    return@AnimatedContent
                }
                Column {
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
                    Spacer(Modifier.height(16.dp))
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button("Today", { choose { viewModel.moveToToday(listOf(task)) } }, kind = ButtonKind.Secondary, icon = R.drawable.ic_today)
                        Button("Tomorrow", { choose { viewModel.snooze(listOf(task), Snooze.TOMORROW) } }, kind = ButtonKind.Secondary, icon = R.drawable.ic_calendar)
                        Button("Weekend", { choose { viewModel.snooze(listOf(task), Snooze.WEEKEND) } }, kind = ButtonKind.Secondary, icon = R.drawable.ic_calendar)
                        Button("Someday", { choose { viewModel.setSomeday(task) } }, kind = ButtonKind.Secondary, icon = R.drawable.ic_someday)
                        Button("Tag…", { tagging = true }, kind = ButtonKind.Secondary, icon = R.drawable.ic_tag)
                        Button("Done", { choose { viewModel.toggle(task) } }, kind = ButtonKind.Secondary, icon = R.drawable.ic_check)
                        Button("Delete", { choose { viewModel.delete(task) } }, kind = ButtonKind.Danger, icon = R.drawable.ic_delete)
                        Button("Skip", { choose {} }, kind = ButtonKind.Quiet)
                    }
                    if (tagging) {
                        TagsDialog(task.tags, state, onSave = {
                            choose { viewModel.setTags(task.id, it) }
                        }, onDismiss = { tagging = false })
                    }
                }
            }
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
