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
import androidx.compose.foundation.layout.offset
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
import dev.lysen.not.core.TaskItem
import dev.lysen.not.ui.Button
import dev.lysen.not.ui.ButtonKind
import dev.lysen.not.ui.EmptyState
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.Sheet
import dev.lysen.not.ui.Text
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

/** The room a quiet [Button] keeps beside its words. */
internal val QUIET_INSET = 18.dp

/** What was done with a task of the Inbox: left where it is, or not, and whether that changed anything. */
private data class Choice(val skipped: Boolean, val changed: Boolean)

/**
 * The Inbox one task at a time: give it a day, a tag, park it, finish it or let it go. Each choice
 * moves on to the next; Undo takes the last choice back and returns to its task.
 */
@Composable
fun InboxFlow(viewModel: TasksViewModel, onDismiss: () -> Unit) {
    val app = LocalContext.current.applicationContext as NotApp
    val state by viewModel.state.collectAsStateWithLifecycle()
    // Taken once, so tasks sorted away don't shift what's next.
    val queue = remember { viewModel.viewTasks(INBOX_ID) }
    var at by remember { mutableIntStateOf(0) }
    var tagging by remember { mutableStateOf(false) }
    var scheduling by remember { mutableStateOf(false) }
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
    val backButton: @Composable (Modifier) -> Unit = { modifier ->
        made.lastOrNull()?.let {
            Button(if (it.changed) "Undo" else "Back", ::back, modifier, kind = ButtonKind.Quiet, icon = R.drawable.ic_undo)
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
                    backButton(Modifier.offset(x = QUIET_INSET))
                }
                // The last task stays while this page fades out.
                val shown = at.coerceAtMost(queue.lastIndex)
                InboxProgress(shown, queue.size)
                AnimatedContent(shown, label = "inbox task") { index ->
                    val version by app.changes.collectAsStateWithLifecycle()
                    // Unlinking it here changes its check.
                    val task = remember(version, index) { viewModel.taskById(queue[index].id) ?: queue[index] }
                    // A task on its way out is no longer the one to act on.
                    InboxTask(task, viewModel, onDone = { if (index == at) choose { viewModel.toggle(task) } })
                }
                val task = queue[shown]
                ButtonPair(
                    Modifier.padding(top = 16.dp, bottom = 12.dp),
                    first = { Button("Today", { choose { viewModel.moveToToday(listOf(task)) } }, it, icon = R.drawable.ic_today) },
                    second = { Button("Pick a day…", { scheduling = true }, it, kind = ButtonKind.Secondary, icon = R.drawable.ic_calendar) },
                )
                Row(Modifier.fillMaxWidth()) {
                    val muted = Not.colors.inkMuted
                    // Their words, not their touch areas, line up with the card.
                    Row(Modifier.weight(1f).offset(x = -QUIET_INSET)) {
                        Button("Tag", { tagging = true }, kind = ButtonKind.Quiet, icon = R.drawable.ic_tag, ink = muted)
                        Button("Delete", { choose { viewModel.delete(task) } }, kind = ButtonKind.Quiet, icon = R.drawable.ic_delete, ink = Not.colors.danger)
                    }
                    Button("Skip", { choose(skip = true) {} }, Modifier.offset(x = QUIET_INSET), kind = ButtonKind.Quiet, icon = R.drawable.ic_arrow_forward, ink = muted, iconLast = true)
                }
                if (scheduling) {
                    ScheduleDialog(task, viewModel, save = { choose(change = it) }, onDismiss = { scheduling = false })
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

/** How far along: a bar of what is behind, and in words the task it's at. */
@Composable
private fun InboxProgress(at: Int, count: Int) {
    val filled by animateFloatAsState(at.toFloat() / count, label = "inbox progress")
    Row(Modifier.padding(top = 4.dp, bottom = 16.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f).height(6.dp).clip(CircleShape).background(Not.colors.accentSoft)) {
            Box(Modifier.fillMaxWidth(filled).height(6.dp).clip(CircleShape).background(Not.colors.accent))
        }
        Text("${at + 1} of $count", style = Not.type.caption, color = Not.colors.inkMuted, modifier = Modifier.padding(start = 12.dp))
    }
}

/** The task to sort, with its check as in the lists. */
@Composable
private fun InboxTask(task: TaskItem, viewModel: TasksViewModel, onDone: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .clay(Not.colors.clay.well, RoundedCornerShape(20.dp))
            .heightIn(min = 84.dp)
            .padding(start = 6.dp, end = 18.dp, top = 14.dp, bottom = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TaskCheck(task, viewModel, ring = Not.colors.priority(task.priority), onToggle = onDone)
        Column(Modifier.weight(1f).padding(start = 6.dp)) {
            Text(task.title, style = Not.type.title)
            TaskMeta(task, done = false)
            task.notes.lineSequence().firstOrNull { it.isNotBlank() }?.let {
                Text(it, style = Not.type.body, color = Not.colors.inkMuted, maxLines = 3, modifier = Modifier.padding(top = 6.dp))
            }
        }
    }
}

/** Two main choices, side by side, or stacked when their words need the width. */
@Composable
internal fun ButtonPair(modifier: Modifier = Modifier, long: Boolean = false, first: @Composable (Modifier) -> Unit, second: @Composable (Modifier) -> Unit) {
    if (long || LocalDensity.current.fontScale > 1.3f) {
        Column(modifier, verticalArrangement = Arrangement.spacedBy(10.dp)) {
            first(Modifier.fillMaxWidth().height(56.dp))
            second(Modifier.fillMaxWidth().height(56.dp))
        }
    } else {
        Row(modifier, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            first(Modifier.weight(1f).height(56.dp))
            second(Modifier.weight(1f).height(56.dp))
        }
    }
}

/** The end of the Inbox, which says so when tasks were left in it. */
@Composable
private fun InboxSorted(skipped: Int, backButton: @Composable (Modifier) -> Unit, close: () -> Unit) {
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
            backButton(Modifier)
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
                        TaskCheck(task, viewModel, size = 20.dp, label = task.title, onToggle = { viewModel.restore(task) })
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
