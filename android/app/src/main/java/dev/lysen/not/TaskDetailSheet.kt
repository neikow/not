package dev.lysen.not

import dev.lysen.not.ui.clay
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import dev.lysen.not.core.TaskItem
import dev.lysen.not.ui.Button
import dev.lysen.not.ui.ButtonKind
import dev.lysen.not.ui.Field
import dev.lysen.not.ui.Icon
import dev.lysen.not.ui.Menu
import dev.lysen.not.ui.MenuItem
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.RoundCheck
import dev.lysen.not.ui.Sheet
import dev.lysen.not.ui.Text
import dev.lysen.not.ui.pressable
import kotlinx.coroutines.delay
import java.time.LocalDate

/** Everything about one task: title, notes, dates, tags, subtasks, delete. Edits save as you go. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun TaskDetailSheet(task: TaskItem, state: UiState, viewModel: TasksViewModel, onDismiss: () -> Unit) {
    var title by remember(task.id) { mutableStateOf(task.title) }
    var notes by remember(task.id) { mutableStateOf(task.notes) }
    var subtaskDraft by remember(task.id) { mutableStateOf("") }
    val colors = Not.colors

    // Notes save once typing pauses; each save is one undo step.
    LaunchedEffect(task.id, notes) {
        if (notes != task.notes) {
            delay(500)
            viewModel.setNotes(task.id, notes)
        }
    }

    fun saveTitle() {
        if (title.isNotBlank() && title != task.title) viewModel.rename(task.id, title)
    }

    Sheet(onDismiss = {
        saveTitle()
        if (notes != task.notes) viewModel.setNotes(task.id, notes)
        onDismiss()
    }) { close ->
        Column(
            Modifier
                .verticalScroll(rememberScrollState())
                .padding(start = 12.dp, end = 24.dp, bottom = 20.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                RoundCheck(task.completedAt != null, { viewModel.toggle(task) }, ring = colors.priority(task.priority), contentDescription = checkLabel(task))
                Field(
                    title,
                    { title = it },
                    "Title",
                    style = Not.type.title,
                    onDone = ::saveTitle,
                    modifier = Modifier.weight(1f).padding(start = 4.dp),
                )
            }
            Field(
                notes,
                { notes = it },
                "Notes",
                style = Not.type.body.merge(color = colors.inkMuted),
                singleLine = false,
                minLines = 2,
                modifier = Modifier.fillMaxWidth().padding(start = 48.dp, top = 4.dp, bottom = 12.dp),
            )
            FlowRow(
                Modifier.padding(start = 48.dp, bottom = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                SchedulePill(task, viewModel)
                DeadlinePill(task, viewModel)
                PriorityPill(task, viewModel)
                TagsPill(task, state, viewModel)
                ParentPill(task, state, viewModel)
                PlacePill(task)
            }

            // Subtasks sit in a soft card, like a checklist inside the task.
            Column(
                Modifier
                    .padding(start = 12.dp)
                    .fillMaxWidth()
                    .clay(colors.clay.well, RoundedCornerShape(22.dp))
                    .padding(vertical = 6.dp),
            ) {
                Text("Subtasks", style = Not.type.label, color = colors.inkMuted, modifier = Modifier.padding(start = 16.dp, top = 8.dp, bottom = 2.dp))
                state.openSubtasks.forEach { subtask ->
                    val done = subtask.completedAt != null
                    Row(Modifier.padding(start = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                        RoundCheck(done, { viewModel.toggle(subtask) }, size = 20.dp, contentDescription = checkLabel(subtask))
                        Text(
                            subtask.title,
                            style = Not.type.body,
                            color = if (done) colors.inkFaint else colors.ink,
                            textDecoration = if (done) TextDecoration.LineThrough else null,
                            modifier = Modifier.weight(1f).padding(end = 12.dp),
                        )
                    }
                }
                Row(Modifier.padding(start = 16.dp, end = 12.dp).heightIn(min = 44.dp), verticalAlignment = Alignment.CenterVertically) {
                    Icon(R.drawable.ic_add, null, tint = colors.accentInk, size = 20.dp)
                    Spacer(Modifier.size(14.dp))
                    Field(
                        subtaskDraft,
                        { subtaskDraft = it },
                        "Add subtask",
                        onDone = {
                            if (subtaskDraft.isNotBlank()) viewModel.addSubtask(subtaskDraft, parentId = task.id)
                            subtaskDraft = ""
                        },
                        modifier = Modifier.weight(1f),
                    )
                }
            }

            Row(
                Modifier.fillMaxWidth().padding(start = 12.dp, top = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Spacer(Modifier.weight(1f))
                Button("Delete", {
                    close()
                    viewModel.delete(task)
                }, kind = ButtonKind.Danger, icon = R.drawable.ic_delete)
            }
        }
    }
}

/** When the task is planned for: tap to change it in words ("fri 9am", "every mon", "someday"). */
@Composable
private fun SchedulePill(task: TaskItem, viewModel: TasksViewModel) {
    var editing by remember { mutableStateOf(false) }
    val label = when {
        task.someday -> "Someday"
        else -> scheduleLabel(task.start, task.time, task.repeat.takeIf { task.start != null })
    }
    val colors = Not.colors
    Chip(
        when {
            task.someday -> R.drawable.ic_someday
            task.repeat != null && task.start != null -> R.drawable.ic_repeat
            else -> R.drawable.ic_calendar
        },
        label ?: "When",
        quiet = task.start == null && !task.someday,
        onClick = { editing = true },
    )
    if (editing) ScheduleDialog(task, viewModel, onDismiss = { editing = false })
}

/** The day it must be done by: accent on the day, red after. */
@Composable
private fun DeadlinePill(task: TaskItem, viewModel: TasksViewModel) {
    var editing by remember { mutableStateOf(false) }
    val colors = Not.colors
    val deadline = task.deadline
    val today = today()
    Chip(
        R.drawable.ic_deadline,
        deadline?.let { "Due " + (scheduleLabel(it, null, task.repeat.takeIf { task.start == null }) ?: it) } ?: "Deadline",
        tint = when {
            deadline == null -> null
            deadline < today -> colors.danger
            else -> colors.accentInk
        },
        quiet = deadline == null,
        onClick = { editing = true },
    )
    if (editing) {
        DateDialog(
            title = "Deadline",
            placeholder = "fri, 12 dec, end of month…",
            chips = listOf("Today" to "today", "Tomorrow" to "tomorrow", "Friday" to "fri", "End of month" to "end of month"),
            day = deadline?.let(LocalDate::parse),
            time = null,
            timed = false,
            says = { day, _, _ -> day?.let { "Due " + (scheduleLabel(it.toString(), null, null) ?: it) } ?: "No deadline" },
            canClear = deadline != null,
            onWords = { words, _ -> viewModel.setDeadline(task, words) },
            onPick = { day, _ -> viewModel.setDeadlineDay(task, day.toString()) },
            onDismiss = { editing = false },
        )
    }
}

@Composable
private fun TagsPill(task: TaskItem, state: UiState, viewModel: TasksViewModel) {
    var editing by remember { mutableStateOf(false) }
    Chip(
        R.drawable.ic_tag,
        if (task.tags.isEmpty()) "Tags" else task.tags.joinToString(" ") { "#$it" },
        quiet = task.tags.isEmpty(),
        onClick = { editing = true },
    )
    if (editing) TagsDialog(task.tags, state, onSave = { viewModel.setTags(task.id, it) }, onDismiss = { editing = false })
}

/** "Under Trip" (tap to change, × to move it out), or "Make subtask" to pick a parent. */
@Composable
private fun ParentPill(task: TaskItem, state: UiState, viewModel: TasksViewModel) {
    var picking by remember { mutableStateOf(false) }
    val parent = remember(task.parentId) { task.parentId?.let(viewModel::taskById) }
    if (parent == null) {
        Chip(R.drawable.ic_indent, "Make subtask", quiet = true, onClick = { picking = true })
    } else {
        Chip(
            R.drawable.ic_indent,
            "Under “${parent.title}”",
            onClick = { picking = true },
            onRemove = { viewModel.moveOut(task) },
            removeLabel = "Move out of “${parent.title}”",
        )
    }
    if (picking) {
        ParentPicker(task, state, viewModel, onPick = {
            picking = false
            viewModel.nest(task, it.id, null, say = true)
        }, onDismiss = { picking = false })
    }
}

/**
 * The start: a day and maybe a time. Picking them keeps the deadline and the repeat. What is set goes
 * through [save], for a caller that has more to do then.
 */
@Composable
internal fun ScheduleDialog(task: TaskItem, viewModel: TasksViewModel, save: (() -> Unit) -> Unit = { it() }, onDismiss: () -> Unit) {
    DateDialog(
        title = "When",
        placeholder = "fri 9am, every last fri, in 2 hours…",
        chips = listOf("Today" to "today", "This evening" to "tonight", "Tomorrow" to "tomorrow", "This weekend" to "this weekend", "Next week" to "next week", "Someday" to "someday"),
        day = task.start?.let(LocalDate::parse),
        time = task.time,
        timed = true,
        says = { day, time, typed ->
            when {
                typed?.someday == true || (typed == null && day == null && task.someday) -> "Someday"
                day == null -> typed?.deadline?.let { "Due " + (scheduleLabel(it, null, null) ?: it) } ?: "No date"
                else -> scheduleLabel(day.toString(), time, if (typed != null) typed.repeat else task.repeat).orEmpty()
            }
        },
        canClear = task.start != null || task.someday || task.deadline != null,
        onWords = { words, dismissed -> save { viewModel.setSchedule(task.id, words, dismissed) } },
        onPick = { day, time -> save { viewModel.setStart(task, day.toString(), time) } },
        onDismiss = onDismiss,
    )
}

@Composable
private fun PriorityPill(task: TaskItem, viewModel: TasksViewModel) {
    var open by remember { mutableStateOf(false) }
    val colors = Not.colors
    Box {
        Chip(
            R.drawable.ic_flag,
            if (task.priority > 0u) priorityName(task.priority) else "Priority",
            tint = colors.priority(task.priority),
            quiet = task.priority == 0u.toUByte(),
            onClick = { open = true },
        )
        Menu(open, onDismiss = { open = false }) {
            for (p in listOf<UByte>(3u, 2u, 1u, 0u)) {
                MenuItem(priorityName(p), icon = R.drawable.ic_flag, enabled = p != task.priority, onClick = {
                    viewModel.setPriority(task.id, p)
                    open = false
                })
            }
        }
    }
}
