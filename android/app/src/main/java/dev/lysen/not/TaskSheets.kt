package dev.lysen.not

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.lysen.not.core.FilterPicks
import dev.lysen.not.core.FilterWhen
import dev.lysen.not.core.Snooze
import dev.lysen.not.core.TaskItem
import dev.lysen.not.core.normalizeTag
import dev.lysen.not.core.picksFromQuery
import dev.lysen.not.core.picksQuery
import dev.lysen.not.core.picksTitle
import dev.lysen.not.ui.Button
import dev.lysen.not.ui.ButtonKind
import dev.lysen.not.ui.CardDialog
import dev.lysen.not.ui.Field
import dev.lysen.not.ui.Menu
import dev.lysen.not.ui.MenuItem
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.Sheet
import dev.lysen.not.ui.Text

/** A smart list being made (no [id]) or edited. */
data class ViewDraft(val id: String? = null, val title: String = "", val query: String = "")

/**
 * Makes or edits a smart list by tapping what it shows: tags (any or all of them), one date, and a few
 * switches. The name follows the choices until one is typed. A filter can also be typed, which is
 * how one that the choices can't say opens.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ViewEditor(draft: ViewDraft, state: UiState, viewModel: TasksViewModel, onDone: () -> Unit, onDismiss: () -> Unit) {
    var title by remember { mutableStateOf(draft.title) }
    var query by remember { mutableStateOf(draft.query) }
    val picks = remember(query) { picksFromQuery(query) }
    var typing by remember { mutableStateOf(picks == null) }
    // Create was tapped with nothing to show yet: the line under the name says what's missing.
    var missing by remember { mutableStateOf(false) }
    val problem = remember(query) { if (query.isBlank()) null else viewModel.checkQuery(query) }
    val count = remember(query, problem) { if (query.isBlank() || problem != null) null else viewModel.countQuery(query) }
    val repos = remember { viewModel.repos() }
    val suggested = picks?.let(::picksTitle)?.ifEmpty { null } ?: query.trim()
    fun save() {
        if (query.isBlank() || problem != null) {
            missing = true
            return
        }
        val name = title.ifBlank { suggested }
        if (draft.id == null) viewModel.createView(name, query) else viewModel.updateView(draft.id, name, query)
        onDone()
    }
    fun change(to: String) {
        query = to
        missing = false
    }
    Sheet(onDismiss) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 20.dp).padding(bottom = 16.dp)) {
            // The button is up here to stay in reach whatever the sheet's height, and over the keyboard.
            Row(Modifier.fillMaxWidth().padding(bottom = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(if (draft.id == null) "New smart list" else "Edit smart list", style = Not.type.title, modifier = Modifier.weight(1f))
                Button(if (draft.id == null) "Create" else "Save", ::save)
            }
            Field(title, { title = it }, suggested.ifEmpty { "Name" }, filled = true, onDone = ::save, modifier = Modifier.fillMaxWidth())
            if (typing) {
                Field(query, ::change, "Filter: #work !1, #home or #errands", filled = true, onDone = ::save, modifier = Modifier.fillMaxWidth().padding(top = 10.dp))
            }
            // Always as tall, whatever it says: nothing below moves.
            Box(Modifier.fillMaxWidth().padding(horizontal = 4.dp).height(if (typing) 48.dp else 32.dp), contentAlignment = Alignment.CenterStart) {
                val wrong = missing || (problem != null && typing)
                Text(
                    when {
                        problem != null -> problem
                        query.isBlank() && missing -> if (typing) "Type a filter first" else "Pick at least one below first"
                        query.isBlank() -> if (typing) "Tasks matching every word show. “or” joins alternatives, “-” leaves out." else "Pick what it shows"
                        count == 1 -> "1 task now"
                        else -> "$count tasks now"
                    },
                    style = Not.type.caption,
                    color = if (wrong) Not.colors.danger else Not.colors.inkMuted,
                    maxLines = if (typing) 2 else 1,
                )
            }
            if (typing && repos.isNotEmpty()) {
                val found = remember(query) { viewModel.completeRepo(query) }
                // As tall without any: nothing below moves while typing.
                Row(
                    Modifier.fillMaxWidth().height(48.dp).horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    found.forEach { repo -> Chip("@${repo.name}", false, { change(repo.query + " ") }) }
                }
            }
            if (!typing && picks != null) {
                PickGroups(picks, state.tags.map { it.name }, repos, onChange = { change(picksQuery(it)) })
            }
            // Back to the choices only when they can say what's typed.
            if (!typing || picks != null) {
                Button(
                    if (typing) "Pick from choices" else "Type a filter instead",
                    { typing = !typing },
                    kind = ButtonKind.Quiet,
                    modifier = Modifier.align(Alignment.CenterHorizontally).padding(top = 8.dp),
                )
            }
        }
    }
}

/** Tags and repositories shown before "All tags" and "All repositories". */
private const val FIRST_TAGS = 8

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun PickGroups(picks: FilterPicks, tags: List<String>, repos: List<String>, onChange: (FilterPicks) -> Unit) {
    var allTags by remember { mutableStateOf(tags.size <= FIRST_TAGS + 1) }
    // Those picked when it opened come along, even far down the list or no longer on any task.
    val opened = remember { picks.tags }
    val shown = (if (allTags) tags else tags.take(FIRST_TAGS)).let { it + (opened + picks.tags).distinct().filter { tag -> tag !in it } }
    // Kept while fewer than two are picked, when the filter can't say it: swapping a tag doesn't lose it.
    var needsAll by remember { mutableStateOf(picks.allTags) }
    val several = picks.tags.size > 1
    PickGroup("Tags", hint = if (several) null else "any of", choice = {
        if (several) {
            for ((label, all) in listOf("Any of" to false, "All of" to true)) {
                Chip(label, picks.allTags == all, {
                    needsAll = all
                    onChange(picks.copy(allTags = all))
                })
            }
        }
    }) {
        shown.forEach { tag ->
            val on = tag in picks.tags
            Chip("#$tag", on, { onChange(picks.copy(tags = if (on) picks.tags - tag else picks.tags + tag, allTags = needsAll, untagged = false)) })
        }
        if (!allTags) Chip("All ${tags.size} tags", false, { allTags = true }, quiet = true)
        Chip("No tag", picks.untagged, { onChange(picks.copy(tags = emptyList(), untagged = !picks.untagged)) })
    }
    var allRepos by remember { mutableStateOf(repos.size <= FIRST_TAGS + 1) }
    // As with tags, the one picked when it opened comes along.
    val openedRepo = remember { picks.repo }
    val shownRepos = (if (allRepos) repos else repos.take(FIRST_TAGS)).let { some ->
        some + listOfNotNull(openedRepo, picks.repo).filter { repo -> some.none { it.equals(repo, ignoreCase = true) } }.distinctBy { it.lowercase() }
    }
    if (shownRepos.isNotEmpty()) {
        PickGroup("Repository", hint = "one") {
            shownRepos.forEach { repo ->
                val on = repo.equals(picks.repo, ignoreCase = true)
                Chip("@$repo", on, { onChange(picks.copy(repo = if (on) null else repo)) })
            }
            if (!allRepos) Chip("All ${repos.size} repositories", false, { allRepos = true }, quiet = true)
        }
    }
    PickGroup("When", hint = "one") {
        for ((label, at) in WHENS) {
            val on = picks.`when` == at
            Chip(label, on, { onChange(picks.copy(`when` = if (on) null else at)) })
        }
    }
    PickGroup("Only") {
        Chip("High priority", picks.highPriority, { onChange(picks.copy(highPriority = !picks.highPriority)) })
        Chip("Has a deadline", picks.deadline, { onChange(picks.copy(deadline = !picks.deadline)) })
        Chip("Repeating", picks.repeating, { onChange(picks.copy(repeating = !picks.repeating)) })
        Chip("Completed", picks.done, { onChange(picks.copy(done = !picks.done)) })
    }
}

private val WHENS = listOf(
    "Today" to FilterWhen.TODAY,
    "This week" to FilterWhen.WEEK,
    "Overdue" to FilterWhen.OVERDUE,
    "Upcoming" to FilterWhen.UPCOMING,
    "No date" to FilterWhen.NO_DATE,
    "Someday" to FilterWhen.SOMEDAY,
)

/** [choice] goes beside the label, in a line as tall with it as without: nothing below moves when it shows. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun PickGroup(label: String, hint: String? = null, choice: (@Composable () -> Unit)? = null, chips: @Composable () -> Unit) {
    Row(
        Modifier.padding(start = 4.dp, top = 10.dp, bottom = 8.dp).then(if (choice != null) Modifier.height(40.dp) else Modifier),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, style = Not.type.label, color = Not.colors.inkMuted)
        if (hint != null) Text(hint, style = Not.type.label, color = Not.colors.inkFaint)
        choice?.invoke()
    }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) { chips() }
}

/**
 * Holding a task: the days it's most often moved to, the others one step further ("Another day…"),
 * its tags and place, and Delete. Goes inside the task's row, which it opens next to. Everything
 * confirms with Undo afterwards.
 */
@Composable
fun TaskMenu(task: TaskItem, open: Boolean, viewModel: TasksViewModel, onTags: () -> Unit, onSubtask: () -> Unit, onDismiss: () -> Unit) {
    Menu(open, onDismiss) {
        // Forgotten when the menu closes: it opens on the first choices again.
        var otherDays by remember { mutableStateOf(false) }
        val parent = remember(task.parentId) { task.parentId?.let(viewModel::taskById) }

        @Composable
        fun Item(icon: Int, label: String, danger: Boolean = false, act: () -> Unit) = MenuItem(label, icon = icon, danger = danger, onClick = {
            onDismiss()
            act()
        })
        if (otherDays) {
            for ((label, to) in SNOOZES) if (to != Snooze.TOMORROW) Item(R.drawable.ic_snooze, label) { viewModel.snooze(listOf(task), to) }
            if (!task.someday) Item(R.drawable.ic_someday, "Someday") { viewModel.setSomeday(task) }
        } else {
            if (task.start == null || task.start!! < today()) Item(R.drawable.ic_today, "Today") { viewModel.moveToToday(listOf(task)) }
            Item(R.drawable.ic_snooze, "Tomorrow") { viewModel.snooze(listOf(task), Snooze.TOMORROW) }
            MenuItem("Another day…", icon = R.drawable.ic_calendar, onClick = { otherDays = true })
            Item(R.drawable.ic_tag, "Tags…", act = onTags)
            Item(R.drawable.ic_indent, "Make subtask of…", act = onSubtask)
            parent?.let { Item(R.drawable.ic_outdent, "Move out of “${it.title}”") { viewModel.moveOut(task) } }
            Item(R.drawable.ic_delete, "Delete", danger = true) { viewModel.delete(task) }
        }
    }
}

/**
 * Picks the task [task] goes under: this list's tasks first, or any open task by search. Leaves
 * out the task itself, its subtasks, and its current parent.
 */
@Composable
fun ParentPicker(task: TaskItem, state: UiState, viewModel: TasksViewModel, onPick: (TaskItem) -> Unit, onDismiss: () -> Unit) {
    var query by remember { mutableStateOf("") }
    val shown = state.outline.open.map { it.task }
    val below = remember(task.id, shown) { descendants(task.id, shown) }
    val found = remember(query, shown) {
        (if (query.isBlank()) shown else viewModel.search(query).filter { it.completedAt == null })
            .filter { it.id != task.id && it.id !in below && it.id != task.parentId }
    }
    Sheet(onDismiss) { close ->
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 12.dp).padding(bottom = 16.dp)) {
            Text("Make subtask of…", style = Not.type.title, modifier = Modifier.padding(start = 14.dp, top = 4.dp, bottom = 2.dp))
            Text("“${task.title}” goes under the task you pick.", style = Not.type.caption, color = Not.colors.inkMuted, modifier = Modifier.padding(start = 14.dp, bottom = 10.dp))
            Field(
                query,
                { query = it },
                "Find a task",
                filled = true,
                shape = androidx.compose.foundation.shape.CircleShape,
                leading = { dev.lysen.not.ui.Icon(R.drawable.ic_search, null, tint = Not.colors.inkFaint, size = 20.dp) },
                modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp),
            )
            if (found.isEmpty()) {
                Text(if (query.isBlank()) "No other tasks here: search for one." else "No task matches “${query.trim()}”", style = Not.type.body, color = Not.colors.inkMuted, modifier = Modifier.padding(14.dp))
            }
            found.forEach { candidate ->
                ListRow(R.drawable.ic_indent, candidate.title, onClick = { onPick(candidate) })
            }
        }
    }
}

/** Ids of the tasks under [id] among [tasks] (at any depth). */
internal fun descendants(id: String, tasks: List<TaskItem>): Set<String> {
    val out = mutableSetOf<String>()
    var frontier = setOf(id)
    while (frontier.isNotEmpty()) {
        frontier = tasks.filter { it.parentId in frontier && it.id !in out }.map { it.id }.toSet()
        out += frontier
    }
    return out
}

val SNOOZES = listOf(
    "Later today" to Snooze.LATER_TODAY,
    "This evening" to Snooze.THIS_EVENING,
    "Tomorrow" to Snooze.TOMORROW,
    "This weekend" to Snooze.WEEKEND,
    "Next week" to Snooze.NEXT_WEEK,
)

/** Tags as chips to switch on and off, and a field for a new one. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun TagsDialog(current: List<String>, state: UiState, onSave: (List<String>) -> Unit, onDismiss: () -> Unit) {
    var chosen by remember { mutableStateOf(current) }
    var draft by remember { mutableStateOf("") }
    val all = (state.tags.map { it.name } + current).distinct().sorted()
    fun addDraft() {
        val tag = normalizeTag(draft)
        if (tag.isNotEmpty() && tag !in chosen) chosen = chosen + tag
        draft = ""
    }
    CardDialog(
        title = "Tags",
        onDismiss = onDismiss,
        buttons = {
            Button("Cancel", onDismiss, kind = ButtonKind.Quiet)
            Button("Save", {
                addDraft()
                onSave(chosen)
                onDismiss()
            })
        },
    ) {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            (all + chosen.filter { it !in all }).forEach { tag ->
                val on = tag in chosen
                Chip(
                    R.drawable.ic_tag,
                    tag,
                    quiet = !on,
                    onClick = { chosen = if (on) chosen - tag else chosen + tag },
                )
            }
        }
        Field(draft, { draft = it }, "New tag", filled = true, onDone = ::addDraft, modifier = Modifier.fillMaxWidth().padding(top = 10.dp))
    }
}
