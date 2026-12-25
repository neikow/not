package dev.lysen.not

import dev.lysen.not.ui.IconButton
import dev.lysen.not.core.textLinks
import dev.lysen.not.ui.clay
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.ImeAction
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
import dev.lysen.not.ui.Sheet
import dev.lysen.not.ui.Text
import dev.lysen.not.ui.ToastHost
import dev.lysen.not.ui.ToastState
import dev.lysen.not.ui.pressable
import androidx.compose.runtime.key
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import kotlinx.coroutines.delay
import java.time.LocalDate

/** What a dialog over the sheet is changing. */
private enum class Editing { When, Deadline, Tags, Parent, Place, Issue }

/**
 * Everything about one task: its two dates up front, what else is set as chips, the rest behind
 * Tag and More. The note shows once there is one; Enter in the title starts it. Edits save as you go.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun TaskDetailSheet(task: TaskItem, state: UiState, viewModel: TasksViewModel, toasts: ToastState, onDismiss: () -> Unit) {
    // GitHub names a linked one, also while this is open.
    val linked = task.link != null
    var title by remember(task.id, linked) { mutableStateOf(task.title) }
    var notes by remember(task.id) { mutableStateOf(task.notes) }
    var subtaskDraft by remember(task.id) { mutableStateOf("") }
    // The subtask whose title is being changed in place, and what it says so far.
    var renaming by remember(task.id) { mutableStateOf<Pair<String, String>?>(null) }
    var editing by remember(task.id) { mutableStateOf<Editing?>(null) }
    val colors = Not.colors
    val places = (LocalContext.current.applicationContext as NotApp).places
    var placed by remember { mutableIntStateOf(0) }
    val place = remember(task.id, placed) { places.labelFor(task.id) }
    val parent = remember(task.parentId) { task.parentId?.let(viewModel::taskById) }

    // Asked for from the title or More: the note's field shows, empty, with the cursor in it.
    var noteAsked by remember(task.id) { mutableIntStateOf(0) }
    val noteFocus = remember { FocusRequester() }
    LaunchedEffect(task.id, noteAsked) { if (noteAsked > 0) noteFocus.requestFocus() }

    // Notes save once typing pauses; each save is one undo step.
    LaunchedEffect(task.id, notes) {
        if (notes != task.notes) {
            delay(500)
            viewModel.setNotes(task.id, notes)
        }
    }

    fun saveTitle() {
        if (!linked && title.isNotBlank() && title != task.title) viewModel.rename(task.id, title)
    }
    fun writeNote() {
        saveTitle()
        noteAsked++
    }

    fun saveRenamed() {
        val (id, text) = renaming ?: return
        renaming = null
        if (text.isNotBlank() && state.openSubtasks.any { it.id == id && it.link == null && it.title != text.trim() }) viewModel.rename(id, text)
    }
    fun addDraft() {
        if (subtaskDraft.isNotBlank()) viewModel.addSubtask(subtaskDraft, parentId = task.id)
        subtaskDraft = ""
    }
    // Whatever was typed counts, also without Enter.
    fun saveAll() {
        saveTitle()
        if (notes != task.notes) viewModel.setNotes(task.id, notes)
        saveRenamed()
        addDraft()
    }

    Sheet(onDismiss = {
        saveAll()
        onDismiss()
    }) { close -> Box {
        Column(
            Modifier
                .verticalScroll(rememberScrollState())
                .padding(bottom = 20.dp),
        ) {
            Row(Modifier.padding(start = 12.dp, end = 20.dp)) {
                TaskCheck(task, viewModel, ring = colors.priority(task.priority))
                val titleModifier = Modifier.weight(1f).padding(start = 4.dp, top = 4.dp)
                if (linked) Text(task.title, style = Not.type.title, color = colors.ink, modifier = titleModifier.padding(vertical = 4.dp)) else Field(
                    title,
                    // A title is one line, however many it wraps to: a keyboard's Enter goes on to the note.
                    {
                        val entered = it.length == title.length + 1 && it.count { c -> c == '\n' } == 1
                        if (entered) writeNote() else title = it.replace('\n', ' ')
                    },
                    "Title",
                    style = Not.type.title,
                    singleLine = false,
                    imeAction = ImeAction.Next,
                    onDone = ::writeNote,
                    modifier = titleModifier,
                )
            }
            if (notes.isNotEmpty() || noteAsked > 0) {
                Field(
                    notes,
                    { notes = it },
                    "Note",
                    style = Not.type.body.merge(color = colors.inkMuted),
                    singleLine = false,
                    modifier = Modifier.fillMaxWidth().padding(start = 60.dp, end = 20.dp).focusRequester(noteFocus),
                )
            }

            // The note is a field to type in, so its links go under it.
            val links = remember(notes) { textLinks(notes).distinctBy { it.url } }
            if (links.isNotEmpty()) {
                val context = LocalContext.current
                FlowRow(
                    Modifier.padding(start = 60.dp, end = 20.dp, top = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    links.forEach { link -> Chip(R.drawable.ic_open_in_new, link.host, onClick = { Links.open(context, link.url) }) }
                }
            }

            Column(Modifier.padding(horizontal = 20.dp).padding(top = 12.dp)) {
                TaskDates(task, onWhen = { editing = Editing.When }, onDeadline = { editing = Editing.Deadline })

                val prioritized = task.priority > 0u
                // A linked one's is in its GitHub line, and GitHub's to say.
                val repo = task.repo.takeIf { !linked }
                if (prioritized || task.tags.isNotEmpty() || repo != null || place != null || parent != null) {
                    FlowRow(
                        Modifier.padding(top = 14.dp),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        if (prioritized) PriorityPill(task, viewModel)
                        if (task.tags.isNotEmpty()) Chip(R.drawable.ic_tag, task.tags.joinToString(" ") { "#$it" }, onClick = { editing = Editing.Tags })
                        if (repo != null) {
                            Chip(R.drawable.ic_github, repo, onClick = null, onRemove = { viewModel.removeRepo(task) }, removeLabel = "Take out of $repo")
                        }
                        if (place != null) Chip(R.drawable.ic_place, place, onClick = { editing = Editing.Place })
                        if (parent != null) {
                            Chip(
                                R.drawable.ic_indent,
                                "Under “${parent.title}”",
                                onClick = { editing = Editing.Parent },
                                onRemove = { viewModel.moveOut(task) },
                                removeLabel = "Move out of “${parent.title}”",
                            )
                        }
                    }
                }
                task.issue?.let { issue ->
                    val says = issue.why ?: "${issue.label}: the server opens it in ${task.repo}"
                    Text(says, Modifier.padding(top = 10.dp), style = Not.type.caption, color = colors.inkMuted)
                }

                // Subtasks sit in a soft card, like a checklist inside the task.
                Column(
                    Modifier
                        .padding(top = 14.dp)
                        .fillMaxWidth()
                        .clay(colors.clay.well, RoundedCornerShape(22.dp))
                        .padding(vertical = 4.dp),
                ) {
                    state.openSubtasks.forEachIndexed { index, subtask ->
                        key(subtask.id) {
                            SubtaskRow(
                                subtask,
                                state.openSubtasks,
                                index,
                                viewModel,
                                draft = renaming?.takeIf { it.first == subtask.id }?.second,
                                onDraft = { renaming = subtask.id to it },
                                onRename = {
                                    saveRenamed()
                                    renaming = subtask.id to subtask.title
                                },
                                // Only its own: by now another one may be in the middle of it.
                                onRenamed = { if (renaming?.first == subtask.id) saveRenamed() },
                                onOpen = {
                                    saveAll()
                                    viewModel.openTask(subtask.id)
                                },
                            )
                        }
                    }
                    Row(Modifier.padding(start = 16.dp, end = 12.dp).heightIn(min = 44.dp), verticalAlignment = Alignment.CenterVertically) {
                        Icon(R.drawable.ic_add, null, tint = colors.accentInk, size = 20.dp)
                        Field(
                            subtaskDraft,
                            { subtaskDraft = it },
                            "Add subtask",
                            onDone = ::addDraft,
                            modifier = Modifier.weight(1f).padding(start = 12.dp),
                        )
                    }
                }

                // As in Process Inbox; their words, not their touch areas, line up with the card.
                Row(Modifier.fillMaxWidth().padding(top = 12.dp)) {
                    Row(Modifier.weight(1f).offset(x = -QUIET_INSET)) {
                        Button("Tag", { editing = Editing.Tags }, kind = ButtonKind.Quiet, icon = R.drawable.ic_tag, ink = colors.inkMuted)
                        Button("Delete", {
                            subtaskDraft = ""
                            renaming = null
                            close()
                            viewModel.delete(task)
                        }, kind = ButtonKind.Quiet, icon = R.drawable.ic_delete, ink = colors.danger)
                    }
                    MoreButton(
                        task,
                        viewModel,
                        Modifier.offset(x = QUIET_INSET),
                        onNote = if (notes.isEmpty()) ::writeNote else null,
                        onPlace = if (place == null) ({ editing = Editing.Place }) else null,
                        onParent = if (parent == null) ({ editing = Editing.Parent }) else null,
                        onIssue = if (state.syncInfo != null && canBecomeIssue(task)) ({
                            // What was just typed is part of it.
                            saveAll()
                            editing = Editing.Issue
                        }) else null,
                    )
                }
            }
        }
        // Undo for what's done in here, over the sheet instead of behind it.
        ToastHost(toasts, Modifier.align(Alignment.BottomCenter).padding(bottom = 8.dp))
    } }

    val done = { editing = null }
    when (editing) {
        Editing.When -> ScheduleDialog(task, viewModel, onDismiss = done)
        Editing.Deadline -> DeadlineDialog(task, viewModel, onDismiss = done)
        Editing.Tags -> TagsDialog(task.tags, state, onSave = { viewModel.setTags(task.id, it) }, onDismiss = done)
        Editing.Place -> PlaceDialog(task, places, onChanged = { placed++ }, onDismiss = done)
        Editing.Parent -> ParentPicker(task, state, viewModel, onPick = {
            done()
            viewModel.nest(task, it.id, null, say = true)
        }, onDismiss = done)
        Editing.Issue -> IssueDialog(task.id, viewModel, onDismiss = done)
        null -> {}
    }
}

/**
 * A subtask: tap its title to change it in place ([draft] is what it says meanwhile; a linked one opens), ⋮ or holding it for
 * the rest. [index] is its place among its [siblings].
 */
@Composable
private fun SubtaskRow(
    subtask: TaskItem,
    siblings: List<TaskItem>,
    index: Int,
    viewModel: TasksViewModel,
    draft: String?,
    onDraft: (String) -> Unit,
    onRename: () -> Unit,
    onRenamed: () -> Unit,
    onOpen: () -> Unit,
) {
    val colors = Not.colors
    val haptics = LocalHapticFeedback.current
    val done = subtask.completedAt != null
    var menu by remember { mutableStateOf(false) }
    fun then(action: () -> Unit) = {
        menu = false
        action()
    }
    Row(Modifier.padding(start = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        TaskCheck(subtask, viewModel, size = 20.dp)
        if (draft != null) {
            val focus = remember { FocusRequester() }
            var focused by remember { mutableStateOf(false) }
            LaunchedEffect(Unit) { focus.requestFocus() }
            Field(
                draft,
                // One line, however many it wraps to: Enter is done.
                { if (it.length == draft.length + 1 && it.count { c -> c == '\n' } == 1) onRenamed() else onDraft(it.replace('\n', ' ')) },
                "Subtask",
                style = Not.type.taskTitle,
                singleLine = false,
                imeAction = ImeAction.Done,
                onDone = onRenamed,
                modifier = Modifier.weight(1f).padding(end = 12.dp).focusRequester(focus).onFocusChanged {
                    if (focused && !it.isFocused) onRenamed()
                    focused = it.isFocused
                },
            )
        } else {
            Box(Modifier.weight(1f)) {
                Text(
                    subtask.title,
                    style = Not.type.taskTitle,
                    color = if (done) colors.inkFaint else colors.ink,
                    textDecoration = if (done) TextDecoration.LineThrough else null,
                    modifier = Modifier
                        .fillMaxWidth()
                        .pressable(
                            if (subtask.link == null) onRename else onOpen,
                            pressedScale = 0.985f,
                            onClickLabel = if (subtask.link == null) "Rename" else "Open",
                            onLongClick = {
                                haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                                menu = true
                            },
                            onLongClickLabel = "Subtask options",
                        )
                        .padding(top = 4.dp, bottom = 4.dp, end = 12.dp),
                )
                Menu(menu, onDismiss = { menu = false }) {
                    MenuItem("Open", then(onOpen), icon = R.drawable.ic_open_in_new)
                    if (index > 0) MenuItem("Move up", then { viewModel.moveSubtask(subtask, siblings[index - 1].id) }, icon = R.drawable.ic_arrow_up)
                    if (index < siblings.lastIndex) {
                        MenuItem("Move down", then { viewModel.moveSubtask(subtask, siblings.getOrNull(index + 2)?.id) }, icon = R.drawable.ic_expand_more)
                    }
                    MenuItem("Delete", then { viewModel.delete(subtask) }, icon = R.drawable.ic_delete, danger = true)
                }
            }
            IconButton(R.drawable.ic_more_vert, "Options for ${subtask.title}", { menu = true }, tint = colors.inkFaint)
        }
    }
}

/** When it's planned for and when it must be done by; the first in mint once it's set. */
@Composable
private fun TaskDates(task: TaskItem, onWhen: () -> Unit, onDeadline: () -> Unit) {
    val planned = when {
        task.someday -> "Someday"
        else -> scheduleLabel(task.start, task.time, task.repeat.takeIf { task.start != null })
    }
    val due = task.deadline?.let { "Due " + (scheduleLabel(it, null, task.repeat.takeIf { task.start == null }) ?: it) }
    val late = task.deadline?.let { it < today() } == true && task.completedAt == null
    ButtonPair(
        long = listOfNotNull(planned, due).any { it.length > 16 },
        first = {
            Button(
                planned ?: "When",
                onWhen,
                it,
                kind = if (planned == null) ButtonKind.Secondary else ButtonKind.Primary,
                icon = when {
                    task.someday -> R.drawable.ic_someday
                    task.repeat != null && task.start != null -> R.drawable.ic_repeat
                    else -> R.drawable.ic_calendar
                },
            )
        },
        second = { Button(due ?: "Deadline", onDeadline, it, kind = if (late) ButtonKind.Danger else ButtonKind.Secondary, icon = R.drawable.ic_deadline) },
    )
}

/** What isn't set yet and is wanted less often; what is set shows as a chip instead. */
@Composable
private fun MoreButton(
    task: TaskItem,
    viewModel: TasksViewModel,
    modifier: Modifier,
    onNote: (() -> Unit)?,
    onPlace: (() -> Unit)?,
    onParent: (() -> Unit)?,
    onIssue: (() -> Unit)?,
) {
    var open by remember { mutableStateOf(false) }
    var priorities by remember { mutableStateOf(false) }
    if (onNote == null && onPlace == null && onParent == null && onIssue == null && task.priority > 0u) return
    fun then(action: () -> Unit) = {
        open = false
        action()
    }
    Box(modifier) {
        Button("More", {
            priorities = false
            open = true
        }, kind = ButtonKind.Quiet, icon = R.drawable.ic_more_vert, ink = Not.colors.inkMuted)
        Menu(open, onDismiss = { open = false }) {
            if (priorities) {
                PriorityItems(task, viewModel, onDone = { open = false })
            } else {
                if (onNote != null) MenuItem("Add a note", then(onNote), icon = R.drawable.ic_note)
                if (task.priority == 0u.toUByte()) MenuItem("Priority", { priorities = true }, icon = R.drawable.ic_flag)
                if (onPlace != null) MenuItem("Place", then(onPlace), icon = R.drawable.ic_place)
                if (onParent != null) MenuItem("Make subtask", then(onParent), icon = R.drawable.ic_indent)
                if (onIssue != null) MenuItem("Create GitHub issue", then(onIssue), icon = R.drawable.ic_github)
            }
        }
    }
}

/** The day it must be done by. */
@Composable
private fun DeadlineDialog(task: TaskItem, viewModel: TasksViewModel, onDismiss: () -> Unit) {
    val deadline = task.deadline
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
        onDismiss = onDismiss,
    )
}

/**
 * The start: a day and maybe a time. Picking them keeps the deadline and the repeat. What is set goes
 * through [save], for a caller that has more to do then.
 */
@Composable
internal fun ScheduleDialog(task: TaskItem, viewModel: TasksViewModel, save: (() -> Unit) -> Unit = { it() }, onDismiss: () -> Unit) {
    DateDialog(
        title = "When",
        placeholder = if (task.link == null) "fri 9am, every last fri, in 2 hours…" else "fri 9am, next month, in 2 hours…",
        chips = listOf("Today" to "today", "This evening" to "tonight", "Tomorrow" to "tomorrow", "This weekend" to "this weekend", "Next week" to "next week", "Someday" to "someday"),
        day = task.start?.let(LocalDate::parse),
        time = task.time,
        timed = true,
        says = { day, time, typed ->
            when {
                task.link != null && typed?.repeat != null -> "Follows GitHub: it can't repeat"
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

/** The priority a task has; tap for another, or none. */
@Composable
private fun PriorityPill(task: TaskItem, viewModel: TasksViewModel) {
    var open by remember { mutableStateOf(false) }
    Box {
        Chip(R.drawable.ic_flag, priorityName(task.priority), tint = Not.colors.priority(task.priority), onClick = { open = true })
        Menu(open, onDismiss = { open = false }) { PriorityItems(task, viewModel, onDone = { open = false }) }
    }
}

@Composable
private fun PriorityItems(task: TaskItem, viewModel: TasksViewModel, onDone: () -> Unit) {
    for (p in listOf<UByte>(3u, 2u, 1u, 0u)) {
        MenuItem(priorityName(p), icon = R.drawable.ic_flag, enabled = p != task.priority, onClick = {
            viewModel.setPriority(task.id, p)
            onDone()
        })
    }
}
