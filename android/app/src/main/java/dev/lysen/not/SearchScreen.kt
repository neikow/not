package dev.lysen.not

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import dev.lysen.not.core.SearchResults
import dev.lysen.not.core.TaskItem
import dev.lysen.not.ui.EmptyState
import dev.lysen.not.ui.Field
import dev.lysen.not.ui.Icon
import dev.lysen.not.ui.IconButton
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.Text
import dev.lysen.not.ui.pressable
import java.time.LocalDate
import java.time.format.DateTimeFormatter

/** Of each kind, this many show before "Show all". */
private const val FIRST_HITS = 5

/** Of each kind, this many are looked up at all. */
private const val MAX_HITS = 50u

/** One search over tasks, habits, notes and workouts, by kind: [first]'s come first. [onOpen] gets the kind's tab and the id. */
@Composable
fun SearchScreen(first: Tab, onBack: () -> Unit, onOpen: (Tab, String) -> Unit) {
    val app = LocalContext.current.applicationContext as NotApp
    val version by app.changes.collectAsState()
    var query by rememberSaveable { mutableStateOf("") }
    // Kinds shown whole, until the words change.
    var whole by remember(query) { mutableStateOf(emptySet<Tab>()) }
    val found = remember(query, version) { runCatching { app.store.search(query, MAX_HITS) }.getOrNull() }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    val list = rememberLazyListState()
    LaunchedEffect(query) { list.scrollToItem(0) }

    Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().imePadding()) {
        Row(Modifier.fillMaxWidth().padding(start = 8.dp, end = 16.dp, top = 6.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(R.drawable.ic_arrow_back, "Back", onBack)
            Field(
                query,
                { query = it },
                "Search everything",
                filled = true,
                shape = CircleShape,
                leading = { Icon(R.drawable.ic_search, null, tint = Not.colors.inkMuted, size = 20.dp) },
                trailing = if (query.isEmpty()) null else ({
                    // No taller than the text, so the field stays as it is when it appears.
                    Box(Modifier.clip(CircleShape).pressable({ query = "" }, onClickLabel = "Clear").padding(1.dp)) {
                        Icon(R.drawable.ic_close, "Clear", tint = Not.colors.inkMuted, size = 18.dp)
                    }
                }),
                imeAction = ImeAction.Search,
                modifier = Modifier.weight(1f).focusRequester(focus),
            )
        }
        LazyColumn(Modifier.fillMaxSize(), list, contentPadding = PaddingValues(start = 12.dp, end = 12.dp, bottom = 24.dp)) {
            if (query.isBlank()) {
                item(key = "hint") { EmptyState(R.drawable.ic_search, "Find anything", "Words from a task, habit, note or workout, or a #tag.") }
                return@LazyColumn
            }
            val kinds = (listOf(first) + Tab.entries).distinct().filter { (found?.count(it) ?: 0) > 0 }
            if (found == null || kinds.isEmpty()) {
                item(key = "none") { EmptyState(R.drawable.ic_search, "Nothing matches “${query.trim()}”", "Try fewer or other words.") }
                return@LazyColumn
            }
            kinds.forEach { kind ->
                item(key = kind.name) {
                    Text(
                        kind.label,
                        style = Not.type.label,
                        color = Not.colors.inkMuted,
                        modifier = Modifier.padding(start = 14.dp, top = 16.dp, bottom = 4.dp).semantics { heading() },
                    )
                }
                val shown = if (kind in whole || found.count(kind) <= FIRST_HITS + 1) Int.MAX_VALUE else FIRST_HITS
                when (kind) {
                    Tab.Tasks -> items(found.tasks.take(shown), key = { "task-${it.id}" }) { TaskHit(it) { onOpen(kind, it.id) } }
                    Tab.Habits -> items(found.habits.take(shown), key = { "habit-${it.id}" }) { Hit(kind.icon, it.title, null) { onOpen(kind, it.id) } }
                    Tab.Notes -> items(found.notes.take(shown), key = { "note-${it.id}" }) {
                        Hit(kind.icon, it.title.ifEmpty { "New note" }, it.preview.lineSequence().firstOrNull { l -> l.isNotBlank() }) { onOpen(kind, it.id) }
                    }
                    Tab.Workouts -> items(found.workouts.take(shown), key = { "workout-${it.id}" }) {
                        val day = LocalDate.parse(it.date).format(DateTimeFormatter.ofPattern("EEE d MMM yyyy"))
                        Hit(kind.icon, it.title.ifEmpty { "Workout" }, (listOf(day) + it.exerciseNames).joinToString(" · ")) { onOpen(kind, it.id) }
                    }
                }
                if (shown != Int.MAX_VALUE) {
                    item(key = "${kind.name}-all") {
                        val n = found.count(kind)
                        ListRow(R.drawable.ic_expand_more, if (n >= MAX_HITS.toInt()) "Show the first $n" else "Show all $n", onClick = { whole = whole + kind })
                    }
                }
            }
        }
    }
}

private fun SearchResults.count(kind: Tab): Int = when (kind) {
    Tab.Tasks -> tasks.size
    Tab.Habits -> habits.size
    Tab.Notes -> notes.size
    Tab.Workouts -> workouts.size
}

@Composable
private fun Hit(icon: Int, title: String, detail: String?, onClick: () -> Unit) {
    val colors = Not.colors
    Row(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(18.dp))
            .pressable(onClick, pressedScale = 0.98f)
            .heightIn(min = 52.dp)
            .padding(horizontal = 14.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Icon(icon, null, tint = colors.inkMuted, size = 20.dp)
        Column(Modifier.weight(1f)) {
            Text(title, style = Not.type.body, color = colors.ink, maxLines = 1)
            if (!detail.isNullOrBlank()) Text(detail, style = Not.type.caption, color = colors.inkMuted, maxLines = 1)
        }
    }
}

@Composable
private fun TaskHit(task: TaskItem, onClick: () -> Unit) {
    val colors = Not.colors
    val done = task.completedAt != null
    Row(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(18.dp))
            .pressable(onClick, pressedScale = 0.98f)
            .heightIn(min = 52.dp)
            .padding(horizontal = 14.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val icon = when {
            done -> R.drawable.ic_check
            task.link != null -> R.drawable.ic_github
            else -> R.drawable.ic_task_alt
        }
        Icon(icon, null, tint = if (done) colors.inkFaint else colors.inkMuted, size = 20.dp)
        Column(Modifier.weight(1f).padding(start = 14.dp)) {
            Text(
                task.title,
                style = Not.type.body,
                color = if (done) colors.inkFaint else colors.ink,
                textDecoration = if (done) TextDecoration.LineThrough else null,
                maxLines = 1,
            )
            TaskMeta(task, done)
        }
    }
}
