package dev.lysen.not

import dev.lysen.not.ui.switches
import dev.lysen.not.ui.Switch
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.CustomAccessibilityAction
import dev.lysen.not.core.textLinks
import dev.lysen.not.ui.swipeActions
import androidx.compose.runtime.rememberCoroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.flow.collectLatest
import dev.lysen.not.ui.ButtonDepth
import dev.lysen.not.ui.clay
import dev.lysen.not.ui.AboveBar
import dev.lysen.not.ui.AddAction
import androidx.compose.foundation.lazy.rememberLazyListState
import dev.lysen.not.ui.ReorderState
import dev.lysen.not.ui.rememberReorderState
import dev.lysen.not.ui.reorderable
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.border
import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.lysen.not.core.OutlineRow
import dev.lysen.not.core.SyncState
import dev.lysen.not.core.TaskItem
import dev.lysen.not.core.TaskView
import dev.lysen.not.core.TagInfo
import dev.lysen.not.ui.Button
import dev.lysen.not.ui.CardDialog
import dev.lysen.not.ui.EmptyState
import dev.lysen.not.ui.Field
import dev.lysen.not.ui.Icon
import dev.lysen.not.ui.IconButton
import dev.lysen.not.ui.LargeTitleScreen
import dev.lysen.not.ui.LocalBottomBarHeight
import dev.lysen.not.ui.LocalSideRail
import dev.lysen.not.ui.Menu
import dev.lysen.not.ui.MenuItem
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.PromptDialog
import dev.lysen.not.ui.OnTabGesture
import dev.lysen.not.ui.PullAction
import dev.lysen.not.ui.PagePosition
import dev.lysen.not.ui.Sheet
import dev.lysen.not.ui.SwipeAction
import dev.lysen.not.ui.SwipeRow
import dev.lysen.not.ui.Text
import dev.lysen.not.ui.ToastHost
import dev.lysen.not.ui.ButtonKind
import dev.lysen.not.ui.Spinner
import androidx.compose.ui.platform.LocalContext
import dev.lysen.not.core.HabitSummary
import dev.lysen.not.core.ListShare
import androidx.compose.foundation.layout.height
import androidx.compose.ui.text.input.ImeAction
import dev.lysen.not.core.TaskSort
import dev.lysen.not.ui.ToastState
import dev.lysen.not.ui.pressable
import kotlinx.coroutines.delay

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun TasksScreen(viewModel: TasksViewModel, onOpenSettings: () -> Unit, onOpenHabit: (String) -> Unit) {
    val state by viewModel.state.collectAsStateWithLifecycle()
    val toasts = remember { ToastState() }
    val app = androidx.compose.ui.platform.LocalContext.current.applicationContext as NotApp
    val scope = rememberCoroutineScope()
    var showsLists by remember { mutableStateOf(false) }
    var composing by rememberSaveable { mutableStateOf(false) }
    var showsCompleted by rememberSaveable { mutableStateOf(false) }
    // A smart list being made (an empty one) or edited; its query may start from a tag.
    var editingView by remember { mutableStateOf<ViewDraft?>(null) }
    var renamingTag by remember { mutableStateOf<String?>(null) }
    var sharing by remember { mutableStateOf<TaskView?>(null) }
    var processing by rememberSaveable { mutableStateOf(false) }
    var showsLogbook by rememberSaveable { mutableStateOf(false) }
    // Held without dragging: the task (its id) or timed habit whose menu is open, and what that menu went on to.
    var held by remember { mutableStateOf<String?>(null) }
    var tagging by remember { mutableStateOf<TaskItem?>(null) }
    var nesting by remember { mutableStateOf<TaskItem?>(null) }
    // A timed habit's switch that happened at a time still to pick.
    var backdating by remember { mutableStateOf<Pair<HabitSummary, Boolean>?>(null) }
    val taskMenu: @Composable (TaskItem) -> Unit = { task ->
        TaskMenu(task, held == task.id, viewModel, onTags = { tagging = task }, onSubtask = { nesting = task }, onDismiss = { held = null })
    }
    val calendar = rememberCalendarEvents(state.selectedViewId)
    val title = state.title
    val haptics = LocalHapticFeedback.current
    // The title is a long reach: tapping or holding Tasks in the tab bar opens the lists too.
    OnTabGesture { showsLists = true }

    // Destructive actions confirm after the fact, with Undo, instead of asking first.
    LaunchedEffect(Unit) {
        viewModel.undoables.collectLatest { undoable ->
            // Going through the Inbox, the sheet has its own Undo; a toast would be behind it.
            if (!processing) toasts.offerUndo(app, undoable.message, viewModel::undo)
        }
    }

    val listState = rememberLazyListState()
    val reorder = rememberReorderState(listState, state.outline.open) { it.task.id }
    // Today's habits drag among themselves; tasks stay out of it.
    val habitReorder = rememberReorderState(listState, state.todayHabits) { "habit-${it.habit.id}" }
    // A level of subtasks, as rows draw it: how far a sideways drag goes for one level.
    val indentPx = with(androidx.compose.ui.platform.LocalDensity.current) { ROW_INDENT.toPx() }

    // One at a time through the Inbox: give each a day, a tag, or let it go.
    val offersProcess = state.isInbox && state.outline.open.isNotEmpty()
    // What slipped comes to today in one tap.
    val offersEarlier = state.earlier.isNotEmpty()
    // With the tabs at the side there is no height to float in: both go up beside the title.
    val offersOnTop = LocalSideRail.current

    Box(Modifier.fillMaxSize()) {
        LargeTitleScreen(
            title = title,
            state = listState,
            onTitleClick = { showsLists = true },
            onTitleClickLabel = "Switch list",
            actions = {
                if (offersOnTop && offersProcess) Button("Process", { processing = true }, kind = ButtonKind.Quiet, icon = R.drawable.ic_play)
                if (offersOnTop && offersEarlier) Button("Move ${state.earlier.size} to today", { viewModel.moveToToday(state.earlier) }, kind = ButtonKind.Quiet, icon = R.drawable.ic_history)
                SyncStatus(state.sync, onClick = onOpenSettings)
                // Upcoming is always by date.
                SortMenu(
                    state.sort.takeUnless { state.isUpcoming },
                    canUndo = viewModel::canUndo,
                    onUndo = {
                        viewModel.undo()
                        scope.launch { toasts.show("Undone") }
                    },
                ) { viewModel.setSort(state.selectedViewId, it) }
            },
            // Room for the list dots under the title, kept even when they're hidden.
            header = { Spacer(Modifier.height(4.dp)) },
            bottomPadding = LocalBottomBarHeight.current + if ((offersProcess || offersEarlier) && !offersOnTop) FLOATING_ROOM else 0.dp,
            pull = PullAction("Lists", R.drawable.ic_list) { showsLists = true },
            // Swiping the title bar or an empty spot steps through Inbox, Today, Upcoming… and the smart
            // lists, in the order the sheet shows them, round and round.
            onSwipe = { forward ->
                neighbour(state, forward)?.let { id ->
                    haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                    viewModel.select(id)
                }
            },
            // Holding the title goes home: Today.
            onTitleLongClick = {
                if (state.selectedViewId != TODAY_ID) {
                    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                    viewModel.select(TODAY_ID)
                }
            },
            onTitleLongClickLabel = "Go to Today",
            position = state.shownViews.indexOfFirst { it.id == state.selectedViewId }
                .takeIf { it >= 0 && state.shownViews.size > 1 }
                ?.let { PagePosition(it, state.shownViews.size) },
        ) {
            val outline = state.outline
            // The day's calendar, read only, above what there is to do.
            if (state.isToday) {
                items(calendar.today(), key = { "event-${it.key}" }) { event -> EventRow(event, Modifier.animateItem()) }
            }
            // Today's habits lead, as rows like the tasks under them.
            if (state.isToday) {
                items(habitReorder.items, key = { "habit-${it.habit.id}" }) { summary ->
                    val key = "habit-${summary.habit.id}"
                    TodayHabitRow(
                        summary,
                        viewModel,
                        (if (habitReorder.isDragging(summary)) Modifier else Modifier.animateItem())
                            .reorderable(habitReorder, summary, key) {
                                habitReorder.start(
                                    summary,
                                    canSwap = { true },
                                    onDrop = { order -> viewModel.placeHabit(summary.habit.id, order.map { it.habit.id }) },
                                    onHold = { if (summary.habit.isTimed) held = key },
                                )
                            },
                        // The tap that ends a hold isn't one.
                        onOpen = { if (!habitReorder.consumeHold(key)) onOpenHabit(summary.habit.id) },
                        menu = held == key,
                        onMenu = { held = if (it) key else null },
                        onOtherTime = { on -> backdating = summary to on },
                    )
                }
            }
            if (outline.open.isEmpty() && !(state.isToday && (state.todayHabits.isNotEmpty() || calendar.today().isNotEmpty()))) {
                // Fades in once the last row has left, instead of popping in under it.
                item(key = "empty") {
                    Box(Modifier.animateItem(fadeInSpec = tween(260, delayMillis = 180), fadeOutSpec = tween(120))) {
                    when {
                        state.isUpcoming ->
                            EmptyState(R.drawable.ic_calendar, "Nothing coming up", "Tasks starting or due after today show here, by day.")
                        state.isToday ->
                            EmptyState(R.drawable.ic_today, "Nothing for today", "Add “today”, “fri 9am”, “by mon” or “every mon” to a task to see it here on the day.")
                        state.isSomeday ->
                            EmptyState(R.drawable.ic_someday, "Nothing for someday", "Park ideas and maybes here with “someday”, out of the way until you want them.")
                        outline.completed.isNotEmpty() ->
                            EmptyState(R.drawable.ic_check, "All done", "Everything in $title is checked off.", Modifier.padding(bottom = 24.dp))
                        state.isInbox ->
                            EmptyState(R.drawable.ic_inbox, "Inbox zero", "Anything you jot down without a #tag lands here first.")
                        state.isAllTasks ->
                            EmptyState(R.drawable.ic_task_alt, "No tasks", "Every open task shows here, whatever its date or tag.")
                        // What's planned for later follows, under "Later".
                        else -> EmptyState(
                            R.drawable.ic_list,
                            if (state.later.isEmpty()) "Nothing in $title yet" else "Nothing in $title for now",
                            state.newTaskHint,
                            Modifier.padding(bottom = 24.dp),
                        )
                    }
                    }
                }
            }
            // An empty list shows what it will hold once their start day comes.
            if (outline.open.isEmpty() && state.later.isNotEmpty()) {
                item(key = "later") { DayHeader("Later", Modifier.animateItem()) }
                items(state.later, key = { "later-${it.id}" }) { task ->
                    TaskRow(OutlineRow(task, 0u, false, 0u, 0u), viewModel, Modifier.animateItem(), hideTag = state.selectedViewId.removePrefix("#").takeIf { state.isTag } ?: soleTag(state.selectedView?.query), onHold = { held = task.id }, menu = taskMenu)
                }
            }
            if (state.isUpcoming) {
                byDay(outline.open, calendar).forEach { (label, rows, events) ->
                    item(key = "day-$label") { DayHeader(label, Modifier.animateItem()) }
                    items(events, key = { "event-${it.key}" }) { event -> EventRow(event, Modifier.animateItem()) }
                    items(rows, key = { it.task.id }) { row ->
                        TaskRow(row, viewModel, Modifier.animateItem(), hideTag = null, onHold = { held = row.task.id }, collapsed = row.task.id in state.collapsed, menu = taskMenu)
                    }
                }
            } else items(reorder.items, key = { it.task.id }) { row ->
                TaskRow(
                    row,
                    viewModel,
                    (if (reorder.isDragging(row)) Modifier else Modifier.animateItem())
                        .reorderable(reorder, row, row.task.id, enabled = !row.done) {
                            startDrag(reorder, outline.open, row, viewModel, indentPx, onLevel = { haptics.performHapticFeedback(HapticFeedbackType.SegmentTick) }) { held = row.task.id }
                        },
                    // The tag a view is about goes without saying on its rows.
                    hideTag = state.selectedViewId.removePrefix("#").takeIf { state.isTag } ?: soleTag(state.selectedView?.query),
                    reorder = reorder,
                    collapsed = row.task.id in state.collapsed,
                    menu = taskMenu,
                )
            }
            if (outline.completed.isNotEmpty()) {
                item(key = "completed") {
                    CompletedHeader(
                        count = outline.completed.count { it.depth == 0u },
                        expanded = showsCompleted,
                        onToggle = { showsCompleted = !showsCompleted },
                        modifier = Modifier.animateItem(),
                    )
                }
                if (showsCompleted) {
                    items(outline.completed, key = { it.task.id }) { row ->
                        TaskRow(row, viewModel, Modifier.animateItem(), hideTag = null, collapsed = row.task.id in state.collapsed)
                    }
                }
            }
            // Room under the last row, clear of the tab bar, to swipe to the next list.
            item(key = "swipe-room") { Spacer(Modifier.fillMaxWidth().height(SWIPE_ROOM)) }
        }

        // One place for all of them, just above the tab bar: a list's button steps aside while a toast
        // is up, and nothing jumps when switching lists.
        val offers = !composing && toasts.current == null && !offersOnTop
        AboveBar("process", offersProcess && offers) { FloatingButton(R.drawable.ic_play, "Process") { processing = true } }
        val earlier = state.earlier
        AboveBar("earlier", offersEarlier && offers) {
            val count = earlier.size
            FloatingButton(
                R.drawable.ic_history,
                "Move $count to today",
                clickLabel = if (count == 1) "Move the task from an earlier day to today" else "Move $count tasks from earlier days to today",
            ) { viewModel.moveToToday(earlier) }
        }
        // The + beside the tab bar opens the composer above the keyboard.
        AddAction("New task", enabled = !composing, holdLabel = "New list", onHold = { editingView = ViewDraft() }) { composing = true }
        Column(
            Modifier
                .align(Alignment.BottomCenter)
                .imePadding()
                .padding(bottom = if (WindowInsets.isImeVisible) 8.dp else LocalBottomBarHeight.current + 8.dp),
        ) {
            // A task's sheet covers this one and shows them itself.
            if (state.openTask == null) ToastHost(toasts, Modifier.align(Alignment.CenterHorizontally).padding(bottom = 8.dp))
            if (composing) {
                TaskComposer(
                    state.selectedViewId,
                    when {
                        state.isToday -> "New task for today"
                        state.isUpcoming -> "New task — say when, like “fri”"
                        state.isSomeday -> "Someday…"
                        state.isInbox || state.isAllTasks -> "New task — try “call mum fri 6pm #home”"
                        else -> "New task in $title"
                    },
                    onAdd = { viewModel.quickAdd(it.text, it.dismissed, it.repo) },
                    onPaste = { viewModel.quickAdd(it) },
                    onClose = { composing = false },
                )
            }
        }
    }

    tagging?.let { task ->
        TagsDialog(task.tags, state, onSave = { viewModel.setTags(task.id, it) }, onDismiss = { tagging = null })
    }
    nesting?.let { task ->
        ParentPicker(task, state, viewModel, onPick = { picked ->
            nesting = null
            viewModel.nest(task, picked.id, null, say = true)
        }, onDismiss = { nesting = null })
    }
    backdating?.let { (summary, on) ->
        val rule = summary.habit.timed ?: return@let
        SinceSheet(rule, on, onPick = { viewModel.switchHabitSince(summary.habit.id, on, it) }, onDismiss = { backdating = null })
    }
    state.openTask?.let { task ->
        TaskDetailSheet(task, state, viewModel, toasts, onDismiss = { viewModel.openTask(null) })
    }
    if (showsLists) {
        ListsSheet(
            state = state,
            onSelect = viewModel::select,
            onNewList = { editingView = ViewDraft() },
            onEdit = { editingView = ViewDraft(it.id, it.title, it.query) },
            onShare = { sharing = it },
            onDelete = viewModel::deleteView,
            onSaveTag = { editingView = ViewDraft(title = it.replaceFirstChar(Char::uppercase), query = "#$it") },
            onRenameTag = { renamingTag = it },
            onDeleteTag = viewModel::deleteTag,
            onLogbook = { showsLogbook = true },
            onMove = viewModel::moveView,
            onHide = viewModel::setViewHidden,
            onDismiss = { showsLists = false },
        )
    }
    editingView?.let { draft ->
        ViewEditor(draft, state, viewModel, onDone = {
            editingView = null
            showsLists = false
        }, onDismiss = { editingView = null })
    }
    renamingTag?.let { tag ->
        PromptDialog(
            title = "Rename #$tag",
            confirm = "Rename",
            initial = tag,
            onConfirm = {
                viewModel.renameTag(tag, it)
                renamingTag = null
            },
            onDismiss = { renamingTag = null },
        )
    }
    sharing?.let { view -> ShareDialog(view, state, viewModel, onDismiss = { sharing = null }) }
    if (processing) InboxFlow(viewModel, onDismiss = { processing = false })
    if (showsLogbook) LogbookSheet(viewModel, onDismiss = { showsLogbook = false })
    state.error?.let {
        CardDialog(
            title = "Something went wrong",
            onDismiss = viewModel::dismissError,
            buttons = { Button("OK", viewModel::dismissError) },
        ) { Text(it, color = Not.colors.inkMuted) }
    }
}

/**
 * Drags [row] with its subtasks folded away until it's dropped. Up and down it goes anywhere in
 * the list; sideways it changes level ([indentPx] per level, [onLevel] ticks): right to go under
 * the row above, left to come back out. Where it lands decides its parent and the sibling it goes
 * before (see [placement]), so completed siblings (shown elsewhere) don't throw it off.
 */
private fun startDrag(
    reorder: ReorderState<OutlineRow>,
    open: List<OutlineRow>,
    row: OutlineRow,
    viewModel: TasksViewModel,
    indentPx: Float,
    onLevel: () -> Unit,
    onHold: () -> Unit,
) {
    val at = open.indexOfFirst { it.task.id == row.task.id }
    if (at < 0) return
    var end = at + 1
    while (end < open.size && open[end].depth > row.depth) end++
    fun drop(order: List<OutlineRow>, depth: Int) {
        val (parent, before) = placement(order.map { it.task.id to it.depth.toInt() }, row.task.id, depth)
        if (parent == row.task.parentId && depth == row.depth.toInt()) {
            viewModel.moveBefore(row.task, before)
        } else {
            viewModel.nest(row.task, parent, before)
        }
    }
    reorder.start(
        row,
        shown = open.take(at + 1) + open.drop(end),
        canSwap = { true },
        depth = { it.depth.toInt() },
        onDrop = { order -> drop(order, row.depth.toInt()) },
        onHold = onHold,
        nest = ReorderState.Nest(indentPx, onLevel) { order, depth -> drop(order, depth) },
    )
}

/**
 * Where a row dropped at [id]'s place in [rows] (ids and levels, in order) at level [depth] goes:
 * under the nearest row above one level up (none at the top level), right before the next row at
 * its level under that same parent, or last.
 */
internal fun placement(rows: List<Pair<String, Int>>, id: String, depth: Int): Pair<String?, String?> {
    val i = rows.indexOfFirst { it.first == id }
    if (i < 0) return null to null
    val parent = if (depth == 0) null else rows.subList(0, i).lastOrNull { it.second < depth }?.takeIf { it.second == depth - 1 }?.first
    var before: String? = null
    for ((other, level) in rows.drop(i + 1)) {
        if (level < depth) break
        if (level == depth) {
            before = other
            break
        }
    }
    return parent to before
}

/**
 * The id of the view before or after the shown one, in the lists sheet's order, going
 * round from the last to the first. From a tag or a hidden list, forward starts at the first view, back at the last.
 */
private fun neighbour(state: UiState, forward: Boolean): String? =
    neighbourIn(state.shownViews.map { it.id to it.title }, state.selectedViewId, forward)?.first

internal fun <T> neighbourIn(views: List<Pair<String, T>>, selected: String, forward: Boolean): Pair<String, T>? {
    if (views.isEmpty()) return null
    val at = views.indexOfFirst { it.first == selected }
    if (at >= 0 && views.size == 1) return null
    val next = when {
        at < 0 -> if (forward) 0 else views.lastIndex
        forward -> (at + 1) % views.size
        else -> (at - 1 + views.size) % views.size
    }
    return views[next]
}

/** The tag a smart list is about when it names just one (`#work`, `#work !1`). */
private fun soleTag(query: String?): String? {
    val tags = query.orEmpty().split(' ').filter { it.startsWith("#") }
    return tags.singleOrNull()?.removePrefix("#")?.lowercase()
}

/** The date a task shows under in Upcoming: its start once it's ahead, else its deadline. */
private fun upcomingDate(task: TaskItem): java.time.LocalDate? {
    val today = today()
    val date = task.start?.takeIf { it > today } ?: task.deadline
    return date?.let { runCatching { java.time.LocalDate.parse(it) }.getOrNull() }
}

/** Upcoming's groups: Tomorrow, then each day of the coming week by name, then Later; with each day's events. */
private fun byDay(rows: List<OutlineRow>, calendar: CalendarEvents): List<Triple<String, List<OutlineRow>, List<CalendarEvent>>> {
    val today = java.time.LocalDate.now()
    fun label(date: java.time.LocalDate?): String {
        val days = date?.let { java.time.temporal.ChronoUnit.DAYS.between(today, it) } ?: Long.MAX_VALUE
        return when {
            days == 1L -> "Tomorrow"
            days < 7 -> date!!.dayOfWeek.getDisplayName(java.time.format.TextStyle.FULL, java.util.Locale.getDefault())
            else -> "Later"
        }
    }
    // Subtasks stay under their top-level task's day, whatever their own dates.
    var day = ""
    val tasks = rows.groupBy { row ->
        if (row.depth == 0u || day.isEmpty()) day = label(upcomingDate(row.task))
        day
    }
    val events = calendar.week().groupBy { label(it.day) }
    val order = (1..6).map { label(today.plusDays(it.toLong())) } + "Later"
    return order.mapNotNull { day ->
        val t = tasks[day].orEmpty()
        val e = events[day].orEmpty()
        if (t.isEmpty() && e.isEmpty()) null else Triple(day, t, e)
    }
}

@Composable
private fun DayHeader(label: String, modifier: Modifier) {
    Text(
        label,
        style = Not.type.label,
        color = Not.colors.inkMuted,
        modifier = modifier.padding(start = 24.dp, top = 16.dp, bottom = 4.dp),
    )
}

/** What a list offers to do with its tasks: floats over it, above the tab bar, in thumb reach. */
@Composable
private fun FloatingButton(icon: Int, text: String, clickLabel: String? = null, onClick: () -> Unit) {
    val colors = Not.colors
    Row(
        // Room for its shadow, which the fade would cut off.
        Modifier
            .padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 12.dp)
            // Around the shape, so all of it gives when pressed, not only the words on it.
            .pressable(onClick, pressedScale = 0.95f, onClickLabel = clickLabel)
            .clay(colors.clay.soft, CircleShape, ButtonDepth, floating = colors.clay.shadow)
            .height(48.dp)
            .padding(start = 20.dp, end = 24.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(icon, null, tint = colors.accentInk, size = 20.dp)
        Text(text, style = Not.type.bodyStrong, color = colors.ink)
    }
}

/** Swipe right to complete (or reopen), left to delete; tap for details. [hideTag] goes unsaid. */
@Composable
private fun TaskRow(
    row: OutlineRow,
    viewModel: TasksViewModel,
    modifier: Modifier,
    hideTag: String?,
    onHold: (() -> Unit)? = null,
    reorder: ReorderState<OutlineRow>? = null,
    collapsed: Boolean = false,
    menu: (@Composable (TaskItem) -> Unit)? = null,
) {
    val haptics = LocalHapticFeedback.current
    val colors = Not.colors
    val done = row.task.completedAt != null
    // Becoming a subtask, or a task again, slides: by dragging, from the menu, or with Undo.
    val level = reorder?.level(row.task.id) ?: row.depth.toInt()
    val indent by animateDpAsState(ROW_INDENT * level, spring(stiffness = Spring.StiffnessMedium), label = "indent")
    val checkSize by animateDpAsState(if (level > 0) 20.dp else 24.dp, label = "check")
    SwipeRow(
        // GitHub completes a linked one.
        start = if (row.task.link != null) null else SwipeAction(if (done) "Reopen" else "Complete", if (done) R.drawable.ic_add_task else R.drawable.ic_check, colors.accent, colors.onAccent) { viewModel.toggle(row.task) },
        end = SwipeAction("Delete", R.drawable.ic_delete, colors.danger, Color.White, dismisses = true) {
            haptics.performHapticFeedback(HapticFeedbackType.Confirm)
            viewModel.delete(row.task)
        },
        modifier = modifier,
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .pressable(
                    { if (reorder?.consumeHold(row.task.id) != true) viewModel.openTask(row.task.id) },
                    pressedScale = 0.985f,
                    // Rows that drag handle the hold themselves (see [reorder]).
                    onLongClick = onHold,
                    onLongClickLabel = onHold?.let { "Actions" },
                )
                .swipeActions()
                .heightIn(min = 56.dp)
                .padding(start = 12.dp + indent.coerceAtLeast(0.dp), end = 24.dp, top = 2.dp, bottom = 2.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TaskCheck(row.task, viewModel, size = checkSize, ring = colors.priority(row.task.priority).takeUnless { row.done })
            Column(Modifier.weight(1f).padding(start = 4.dp)) {
                Text(
                    row.task.title,
                    style = Not.type.taskTitle,
                    color = if (row.done) colors.inkFaint else colors.ink,
                    textDecoration = if (row.done) TextDecoration.LineThrough else null,
                )
                TaskMeta(row.task, done = row.done, hideTag = hideTag, subtasks = row.subtasks to row.subtasksDone)
                val preview = row.task.notes.lineSequence().firstOrNull { it.isNotBlank() }
                if (preview != null) Text(preview, style = Not.type.caption, color = colors.inkMuted, maxLines = 1)
            }
            // A shared page is one tap away, without opening the task.
            val link = remember(row.task.notes) { if (row.task.notes.isEmpty()) null else textLinks(row.task.notes).firstOrNull() }
            if (link != null) {
                val context = LocalContext.current
                IconButton(R.drawable.ic_open_in_new, "Open ${link.host}", { Links.open(context, link.url) }, tint = colors.accentInk)
            }
            if (row.subtasks > 0u) {
                val turn by animateFloatAsState(if (collapsed) -90f else 0f, label = "chevron")
                IconButton(
                    R.drawable.ic_expand_more,
                    if (collapsed) "Show subtasks of ${row.task.title}" else "Hide subtasks of ${row.task.title}",
                    { viewModel.collapse(row.task.id, !collapsed) },
                    // The row's end keeps clear of the edge; the chevron's own room does that too.
                    Modifier.offset(x = 12.dp).rotate(turn),
                    tint = colors.inkFaint,
                )
            }
        }
        menu?.invoke(row.task)
    }
}

/**
 * A habit on Today, shaped like a task row: its ring checks in (the goal's progress shows in it),
 * swiping right checks in and left takes one back, tapping opens it on the Habits tab. Done ones
 * stay, struck through, like ticked subtasks.
 */
@Composable
private fun TodayHabitRow(summary: HabitSummary, viewModel: TasksViewModel, modifier: Modifier, onOpen: () -> Unit, menu: Boolean, onMenu: (Boolean) -> Unit, onOtherTime: (Boolean) -> Unit) {
    val haptics = LocalHapticFeedback.current
    val colors = Not.colors
    val habit = summary.habit
    val done = summary.doneToday
    if (habit.timed != null) return TodayTimedRow(summary, viewModel, modifier, onOpen, menu, onMenu, onOtherTime)
    SwipeRow(
        start = SwipeAction("Check in", R.drawable.ic_check, colors.accent, colors.onAccent) {
            if (done) return@SwipeAction
            haptics.performHapticFeedback(HapticFeedbackType.ToggleOn)
            viewModel.logHabit(habit.id, 1)
        },
        // As in Habits: left would delete.
        end = null,
        modifier = modifier,
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .pressable(onOpen, pressedScale = 0.985f, onClickLabel = "Open habit")
                .swipeActions()
                .heightIn(min = 56.dp)
                .padding(start = 12.dp, end = 24.dp, top = 2.dp, bottom = 2.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            HabitRing(summary, onClick = {
                haptics.performHapticFeedback(if (done) HapticFeedbackType.ToggleOff else HapticFeedbackType.ToggleOn)
                viewModel.toggleHabit(habit.id)
            }, size = 24.dp)
            Column(Modifier.weight(1f).padding(start = 4.dp)) {
                Text(
                    habit.title,
                    style = Not.type.body,
                    color = if (done) colors.inkFaint else colors.ink,
                    textDecoration = if (done) TextDecoration.LineThrough else null,
                )
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    Icon(R.drawable.ic_repeat, null, tint = colors.inkFaint, size = 13.dp)
                    Text(scheduleText(habit, summary), style = Not.type.caption, color = colors.inkFaint, maxLines = 1)
                    if (summary.streak > 0u && !done) Streak(summary.streak, habit.period)
                }
            }
        }
    }
}

/**
 * A timed habit on Today: its ring, where it stands (counting live), and its switch. Holding it
 * offers to switch it a while back ([menu]).
 */
@Composable
private fun TodayTimedRow(summary: HabitSummary, viewModel: TasksViewModel, modifier: Modifier, onOpen: () -> Unit, menu: Boolean, onMenu: (Boolean) -> Unit, onOtherTime: (Boolean) -> Unit) {
    val colors = Not.colors
    val haptics = LocalHapticFeedback.current
    val rule = summary.habit.timed ?: return
    val loadedAt = androidx.compose.runtime.remember(summary) { nowMs() }
    val now = rememberNow()
    val live = summary.timedLive(now, loadedAt) ?: return
    val onSwitch = {
        haptics.performHapticFeedback(if (live.on) HapticFeedbackType.ToggleOff else HapticFeedbackType.ToggleOn)
        viewModel.toggleHabit(summary.habit.id)
    }
    Box(modifier) {
        Row(
            Modifier
                .fillMaxWidth()
                .pressable(onOpen, pressedScale = 0.985f, onClickLabel = "Open habit")
                .heightIn(min = 56.dp)
                .padding(start = 12.dp, end = 20.dp, top = 4.dp, bottom = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TimedRingButton(summary, live, 24.dp, onSwitch)
            Column(Modifier.weight(1f).padding(start = 2.dp, end = 12.dp)) {
                Text(summary.habit.title, style = Not.type.body, color = colors.ink, maxLines = 1)
                Text(timedStatus(rule, live, now), style = Not.type.caption, color = if (live.atMostOff && live.leftMs < 0) colors.danger else colors.inkFaint, maxLines = 1)
            }
            SwitchPill(rule, live.on, live.tracked, onSwitch = onSwitch, onLongPress = { onMenu(true) })
        }
        TimedMenu(
            rule,
            live.on,
            menu,
            onSwitch = onSwitch,
            onSince = { viewModel.switchHabitSince(summary.habit.id, !live.on, it) },
            onOtherTime = { onOtherTime(!live.on) },
            onDismiss = { onMenu(false) },
        )
    }
}

/**
 * "Tomorrow 9:00 ⟳ · Due Fri · 2/5 · #home" under a task's title, after a pill saying whether it follows a
 * GitHub issue or a PR (in place of that tag). A deadline turns accent on the day and
 * red once passed; a start date in the past shows faint (it's in Today anyway).
 */
@Composable
fun TaskMeta(task: TaskItem, done: Boolean, hideTag: String? = null, subtasks: Pair<UInt, UInt> = 0u to 0u) {
    val colors = Not.colors
    val today = today()
    val pill = task.link?.let { link -> link.pill?.takeIf { link.tag != hideTag } }
    val tags = task.tags.filter { it != hideTag && (pill == null || it != task.link?.tag) }
    val (total, finished) = subtasks
    if (task.start == null && task.deadline == null && !task.someday && tags.isEmpty() && total == 0u && pill == null && task.issue == null) return
    val faint = colors.inkFaint
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        val parts = mutableListOf<@Composable () -> Unit>()
        task.start?.let { start ->
            val tint = when {
                done -> faint
                start == today -> colors.accentInk
                else -> colors.inkMuted
            }
            parts += {
                Text(scheduleLabel(start, task.time, null) ?: start, style = Not.type.caption, color = tint, maxLines = 1)
                if (task.repeat != null) Icon(R.drawable.ic_repeat, "Repeats", tint = tint, size = 13.dp)
            }
        }
        if (task.someday) parts += { Text("Someday", style = Not.type.caption, color = faint, maxLines = 1) }
        task.deadline?.let { deadline ->
            val tint = when {
                done -> faint
                deadline < today -> colors.danger
                deadline == today -> colors.accentInk
                else -> colors.inkMuted
            }
            parts += {
                Icon(R.drawable.ic_deadline, "Deadline", tint = tint, size = 13.dp)
                Text(scheduleLabel(deadline, null, null) ?: deadline, style = Not.type.caption, color = tint, maxLines = 1)
                if (task.repeat != null && task.start == null) Icon(R.drawable.ic_repeat, "Repeats", tint = tint, size = 13.dp)
            }
        }
        task.issue?.let { parts += { Text(it.label, style = Not.type.caption, color = faint, maxLines = 1) } }
        if (total > 0u) parts += { Text("$finished/$total", style = Not.type.caption, color = faint, maxLines = 1) }
        if (tags.isNotEmpty()) parts += { Text(tags.joinToString(" ") { "#$it" }, style = Not.type.caption, color = faint, maxLines = 1) }
        if (pill != null) Pill(pill, if (done) faint else colors.inkMuted)
        parts.forEachIndexed { i, part ->
            if (i > 0) Text("·", style = Not.type.caption, color = faint)
            part()
        }
    }
}

@Composable
private fun Pill(text: String, color: Color) {
    Text(text, style = Not.type.caption, color = color, maxLines = 1, modifier = Modifier.background(color.copy(alpha = 0.14f), CircleShape).padding(horizontal = 7.dp))
}

@Composable
private fun CompletedHeader(count: Int, expanded: Boolean, onToggle: () -> Unit, modifier: Modifier) {
    val rotation by animateFloatAsState(if (expanded) 180f else 0f, label = "chevron")
    Row(
        modifier
            .padding(horizontal = 16.dp, vertical = 8.dp)
            .clip(CircleShape)
            .pressable(onToggle, pressedScale = 0.97f)
            .padding(horizontal = 8.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text("Completed", style = Not.type.label, color = Not.colors.inkMuted)
        Text(count.toString(), style = Not.type.label, color = Not.colors.inkFaint)
        Icon(R.drawable.ic_expand_more, if (expanded) "Hide completed" else "Show completed", tint = Not.colors.inkFaint, size = 20.dp, modifier = Modifier.rotate(rotation))
    }
}

/** The lists browsed, every tag, and the ways to make more: what the drawer used to hold. */
@Composable
private fun ListsSheet(
    state: UiState,
    onSelect: (String) -> Unit,
    onNewList: () -> Unit,
    onEdit: (TaskView) -> Unit,
    onShare: (TaskView) -> Unit,
    onDelete: (TaskView) -> Unit,
    onSaveTag: (String) -> Unit,
    onRenameTag: (String) -> Unit,
    onDeleteTag: (String) -> Unit,
    onLogbook: () -> Unit,
    onMove: (String, String?) -> Unit,
    onHide: (String, Boolean) -> Unit,
    onDismiss: () -> Unit,
) {
    // Tags have a page of their own in the sheet: there can be many, and lists come first.
    var showsTags by rememberSaveable { mutableStateOf(false) }
    var arranging by rememberSaveable { mutableStateOf(false) }
    Sheet(onDismiss) { close ->
        BackHandler(arranging) { arranging = false }
        if (arranging) {
            ArrangePage(state.views, onBack = { arranging = false }, onMove = onMove, onHide = onHide)
            return@Sheet
        }
        BackHandler(showsTags) { showsTags = false }
        if (showsTags) {
            TagsPage(
                state,
                saved = state.views.filter { !it.builtIn },
                onBack = { showsTags = false },
                onSelect = {
                    onSelect(it)
                    close()
                },
                onSaveTag = onSaveTag,
                onRenameTag = onRenameTag,
                onDeleteTag = {
                    close()
                    onDeleteTag(it)
                },
            )
            return@Sheet
        }
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 12.dp).padding(bottom = 16.dp)) {
            Row(Modifier.padding(start = 14.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("Lists", style = Not.type.title, modifier = Modifier.weight(1f))
                IconButton(R.drawable.ic_add, "New smart list", onNewList, tint = Not.colors.accentInk)
                IconButton(R.drawable.ic_edit, "Edit lists", { arranging = true }, tint = Not.colors.inkMuted)
                IconButton(R.drawable.ic_history, "Logbook", {
                    close()
                    onLogbook()
                }, tint = Not.colors.inkMuted)
            }
            fun pick(id: String) {
                onSelect(id)
                close()
            }
            if (state.shownViews.isEmpty()) {
                Text("Every list is hidden. Edit lists brings them back.", style = Not.type.body, color = Not.colors.inkMuted, modifier = Modifier.padding(14.dp))
            }
            state.shownViews.forEach { view ->
                ListRow(
                    icon = listIcon(view),
                    title = view.title,
                    count = view.openCount.toInt(),
                    selected = view.id == state.selectedViewId,
                    onClick = { pick(view.id) },
                    menu = if (view.builtIn) null else ({
                        ListMenu(
                            onEdit = { onEdit(view) },
                            onShare = { onShare(view) },
                            onDelete = {
                                // Close so the Undo toast underneath shows.
                                close()
                                onDelete(view)
                            },
                        )
                    }),
                )
            }
            if (state.tags.isNotEmpty()) {
                val tagShown = state.selectedViewId.takeIf { it.startsWith("#") }?.removePrefix("#")
                Spacer(Modifier.height(8.dp))
                ListRow(
                    icon = R.drawable.ic_tag,
                    title = "Tags",
                    selected = tagShown != null,
                    onClick = { showsTags = true },
                    menu = {
                        // The tag being shown, so it's clear where it lives.
                        if (tagShown != null) Text(tagShown, style = Not.type.label, color = Not.colors.inkFaint, maxLines = 1, modifier = Modifier.widthIn(max = 120.dp))
                        Box(Modifier.size(44.dp), contentAlignment = Alignment.Center) {
                            Icon(R.drawable.ic_expand_more, "Show tags", tint = Not.colors.inkFaint, size = 22.dp, modifier = Modifier.rotate(-90f))
                        }
                    },
                )
            }
        }
    }
}

/** The lists sheet's page to put lists in order and hide them: every one, hold to drag, tap to show or hide. */
@Composable
private fun ArrangePage(views: List<TaskView>, onBack: () -> Unit, onMove: (String, String?) -> Unit, onHide: (String, Boolean) -> Unit) {
    val listState = rememberLazyListState()
    val reorder = rememberReorderState(listState, views) { it.id }
    LazyColumn(state = listState, contentPadding = PaddingValues(start = 12.dp, end = 12.dp, bottom = 16.dp)) {
        item(key = "title") {
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton(R.drawable.ic_arrow_back, "Back to lists", onBack, tint = Not.colors.inkMuted)
                Text("Edit lists", style = Not.type.title, modifier = Modifier.padding(start = 2.dp))
            }
        }
        item(key = "hint") {
            Text("Hold one to move it. A hidden list keeps its tasks.", style = Not.type.caption, color = Not.colors.inkMuted, modifier = Modifier.padding(start = 14.dp, end = 14.dp, bottom = 8.dp))
        }
        items(reorder.items, key = { it.id }) { view ->
            val at = views.indexOfFirst { it.id == view.id }
            Row(
                (if (reorder.isDragging(view)) Modifier else Modifier.animateItem())
                    .reorderable(reorder, view, view.id) {
                        reorder.start(view, canSwap = { true }, onDrop = { order ->
                            onMove(view.id, order.getOrNull(order.indexOfFirst { it.id == view.id } + 1)?.id)
                        })
                    }
                    .fillMaxWidth()
                    .switches(!view.hidden) { shown -> if (!reorder.consumeHold(view.id)) onHide(view.id, !shown) }
                    // Dragging, for screen readers.
                    .semantics {
                        customActions = listOfNotNull(
                            CustomAccessibilityAction("Move up") { onMove(view.id, views[at - 1].id); true }.takeIf { at > 0 },
                            CustomAccessibilityAction("Move down") { onMove(view.id, views.getOrNull(at + 2)?.id); true }.takeIf { at in 0 until views.lastIndex },
                        )
                    }
                    .heightIn(min = 52.dp)
                    .padding(horizontal = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(listIcon(view), null, tint = if (view.hidden) Not.colors.inkFaint else Not.colors.inkMuted)
                Spacer(Modifier.width(14.dp))
                Text(view.title, style = Not.type.body, color = if (view.hidden) Not.colors.inkFaint else Not.colors.ink, maxLines = 2, modifier = Modifier.weight(1f).padding(vertical = 6.dp))
                Switch(!view.hidden)
            }
        }
    }
}

/** The lists sheet's page of tags: back, a filter once there are many, and every tag with its menu. */
@Composable
private fun TagsPage(
    state: UiState,
    saved: List<TaskView>,
    onBack: () -> Unit,
    onSelect: (String) -> Unit,
    onSaveTag: (String) -> Unit,
    onRenameTag: (String) -> Unit,
    onDeleteTag: (String) -> Unit,
) {
    var filter by rememberSaveable { mutableStateOf("") }
    val shown = state.tags.filter { filter.isBlank() || it.name.contains(filter.trim().removePrefix("#"), ignoreCase = true) }
    Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 12.dp).padding(bottom = 16.dp)) {
        Row(Modifier.padding(top = 0.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(R.drawable.ic_arrow_back, "Back to lists", onBack, tint = Not.colors.inkMuted)
            Text("Tags", style = Not.type.title, modifier = Modifier.padding(start = 2.dp))
        }
        if (state.tags.size > TAG_FILTER_FROM) {
            Field(
                filter,
                { filter = it },
                "Find a tag",
                filled = true,
                shape = CircleShape,
                leading = { Icon(R.drawable.ic_search, null, tint = Not.colors.inkFaint, size = 20.dp) },
                trailing = if (filter.isEmpty()) null else ({ IconButton(R.drawable.ic_close, "Clear", { filter = "" }, tint = Not.colors.inkFaint) }),
                imeAction = ImeAction.Search,
                modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp),
            )
        }
        if (shown.isEmpty()) {
            Text("No tag matches “${filter.trim()}”", style = Not.type.body, color = Not.colors.inkMuted, modifier = Modifier.padding(14.dp))
        }
        shown.forEach { tag ->
            ListRow(
                icon = R.drawable.ic_tag,
                title = tag.name,
                count = tag.openCount.toInt(),
                selected = state.selectedViewId == "#${tag.name}",
                onClick = { onSelect("#${tag.name}") },
                menu = {
                    TagMenu(
                        saved = saved.any { soleTag(it.query) == tag.name },
                        onSave = { onSaveTag(tag.name) },
                        onRename = { onRenameTag(tag.name) },
                        onDelete = { onDeleteTag(tag.name) },
                    )
                },
            )
        }
    }
}

/** Past this many tags, their page gets a filter field. */
private const val TAG_FILTER_FROM = 8

private fun listIcon(view: TaskView): Int = if (view.builtIn) builtInIcon(view.id) else R.drawable.ic_list

fun builtInIcon(id: String): Int = when (id) {
    TODAY_ID -> R.drawable.ic_today
    UPCOMING_ID -> R.drawable.ic_calendar
    SOMEDAY_ID -> R.drawable.ic_someday
    ALL_TASKS_ID -> R.drawable.ic_task_alt
    else -> R.drawable.ic_inbox
}

@Composable
internal fun ListRow(
    icon: Int,
    title: String,
    onClick: () -> Unit,
    count: Int = 0,
    selected: Boolean = false,
    accent: Boolean = false,
    menu: (@Composable () -> Unit)? = null,
) {
    val colors = Not.colors
    Row(
        Modifier
            .fillMaxWidth()
            .pressable(onClick, pressedScale = 0.98f)
            .then(if (selected) Modifier.clay(colors.clay.soft, CircleShape, 2.dp) else Modifier.clip(CircleShape))
            .heightIn(min = 52.dp)
            .padding(start = 14.dp, end = if (menu != null) 2.dp else 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, null, tint = if (accent || selected) colors.accentInk else colors.inkMuted)
        Spacer(Modifier.width(14.dp))
        Text(
            title,
            style = if (selected) Not.type.bodyStrong else Not.type.body,
            color = if (accent) colors.accentInk else colors.ink,
            maxLines = 2,
            modifier = Modifier.weight(1f).padding(vertical = 6.dp),
        )
        if (count > 0) Text(count.toString(), style = Not.type.label, color = colors.inkFaint)
        menu?.invoke()
    }
}

@Composable
private fun ListMenu(onEdit: () -> Unit, onShare: () -> Unit, onDelete: () -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        IconButton(R.drawable.ic_more_vert, "List options", { open = true }, tint = Not.colors.inkFaint)
        Menu(open, onDismiss = { open = false }) {
            MenuItem("Edit…", icon = R.drawable.ic_edit, onClick = {
                open = false
                onEdit()
            })
            MenuItem("Share…", icon = R.drawable.ic_copy, onClick = {
                open = false
                onShare()
            })
            MenuItem("Delete list", icon = R.drawable.ic_delete, danger = true, onClick = {
                open = false
                onDelete()
            })
        }
    }
}

@Composable
private fun TagMenu(saved: Boolean, onSave: () -> Unit, onRename: () -> Unit, onDelete: () -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        IconButton(R.drawable.ic_more_vert, "Tag options", { open = true }, tint = Not.colors.inkFaint)
        Menu(open, onDismiss = { open = false }) {
            if (!saved) {
                MenuItem("Make a smart list", icon = R.drawable.ic_list, onClick = {
                    open = false
                    onSave()
                })
            }
            MenuItem("Rename tag", icon = R.drawable.ic_edit, onClick = {
                open = false
                onRename()
            })
            MenuItem("Remove from all tasks", icon = R.drawable.ic_delete, danger = true, onClick = {
                open = false
                onDelete()
            })
        }
    }
}

private val TaskSort.label: String
    get() = when (this) {
        TaskSort.MANUAL -> "Manual"
        TaskSort.DUE -> "Date"
        TaskSort.PRIORITY -> "Priority"
        TaskSort.TITLE -> "Title"
    }

/**
 * How the list is sorted (null: it can't be), and Undo for the last change, for when its toast is
 * gone. Faint until the list is sorted; dragging a task in a sorted list switches it back to Manual.
 */
@Composable
private fun SortMenu(sort: TaskSort?, canUndo: () -> Boolean, onUndo: () -> Unit, onSort: (TaskSort) -> Unit) {
    var open by remember { mutableStateOf(false) }
    if (sort == null) {
        // Only Undo to offer: straight away, when there is something to take back.
        if (canUndo()) IconButton(R.drawable.ic_undo, "Undo", onUndo, tint = Not.colors.inkFaint)
        return
    }
    Box {
        IconButton(
            R.drawable.ic_sort,
            "Sort: ${sort.label}",
            { open = true },
            tint = if (sort == TaskSort.MANUAL) Not.colors.inkFaint else Not.colors.accentInk,
        )
        Menu(open, onDismiss = { open = false }) {
            TaskSort.entries.forEach { option ->
                MenuItem(option.label, checked = option == sort, onClick = {
                    open = false
                    onSort(option)
                })
            }
            if (canUndo()) {
                MenuItem("Undo last change", icon = R.drawable.ic_undo, onClick = {
                    open = false
                    onUndo()
                })
            }
        }
    }
}

/**
 * Links that show [list] in a browser, for people without the app (a partner with the groceries).
 * Each link is read only or lets visitors tick off and add tasks; the sharer picks per link.
 */
@Composable
private fun ShareDialog(list: TaskView, state: UiState, viewModel: TasksViewModel, onDismiss: () -> Unit) {
    val context = LocalContext.current
    val shares by viewModel.shares.collectAsStateWithLifecycle()
    LaunchedEffect(list.id) { if (state.syncInfo != null) viewModel.loadShares(list.id) }
    fun send(share: ListShare) {
        val intent = android.content.Intent(android.content.Intent.ACTION_SEND)
            .setType("text/plain")
            .putExtra(android.content.Intent.EXTRA_TEXT, share.url)
        context.startActivity(android.content.Intent.createChooser(intent, "Share “${list.title}”"))
    }
    CardDialog(
        title = "Share “${list.title}”",
        onDismiss = onDismiss,
        buttons = { Button("Done", onDismiss, kind = ButtonKind.Quiet) },
    ) {
        if (state.syncInfo == null) {
            Text("Links are served by your sync server: pair this phone first (Settings → Sync).", color = Not.colors.inkMuted)
            return@CardDialog
        }
        Text("Anyone with a link sees this list in a browser, no app needed.", style = Not.type.caption, color = Not.colors.inkMuted)
        when (val links = shares) {
            null -> Spinner(Modifier.padding(vertical = 12.dp))
            else -> links.forEach { share ->
                Row(Modifier.fillMaxWidth().padding(vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(if (share.canEdit) "Can tick off and add" else "View only", style = Not.type.body)
                        Text(share.url.substringAfter("://"), style = Not.type.caption, color = Not.colors.inkFaint, maxLines = 1)
                    }
                    IconButton(R.drawable.ic_copy, "Send link", { send(share) }, tint = Not.colors.inkMuted)
                    IconButton(R.drawable.ic_delete, "Stop sharing", { viewModel.revokeShare(share) }, tint = Not.colors.danger)
                }
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(top = 8.dp)) {
            Button("Can edit", { viewModel.shareList(list.id, canEdit = true, ::send) }, kind = ButtonKind.Secondary, icon = R.drawable.ic_add, enabled = !state.busy)
            Button("View only", { viewModel.shareList(list.id, canEdit = false, ::send) }, kind = ButtonKind.Secondary, icon = R.drawable.ic_add, enabled = !state.busy)
        }
    }
}

/**
 * Quiet unless there's something to say: nothing while synced or unpaired, an icon while offline,
 * and one for syncs that take a while. Tapping opens Settings.
 */
@Composable
private fun SyncStatus(state: SyncState?, onClick: () -> Unit) {
    var slow by remember { mutableStateOf(false) }
    LaunchedEffect(state) {
        slow = false
        if (state == SyncState.Syncing) {
            delay(1500)
            slow = true
        }
    }
    val (icon, label, tint) = when (state) {
        is SyncState.Offline -> Triple(R.drawable.ic_cloud_off, "Offline", Not.colors.inkMuted)
        SyncState.Syncing -> if (slow) Triple(R.drawable.ic_sync, "Syncing", Not.colors.inkMuted) else return
        // Signed out: the profile figure beside it says so, on every tab.
        null, is SyncState.Synced, SyncState.Unauthorized -> return
    }
    IconButton(icon, label, onClick, tint = tint)
}

/** One line of text in a dialog; for screens still on the old design. */
@Composable
fun TextPromptDialog(title: String, confirm: String, onConfirm: (String) -> Unit, onDismiss: () -> Unit, initial: String = "") =
    PromptDialog(title, confirm, onConfirm, onDismiss, initial)

/** Empty space under a task list's last row: somewhere to swipe that isn't a row. */
private val SWIPE_ROOM = 96.dp

/** What a [FloatingButton] takes above the tab bar. */
private val FLOATING_ROOM = 72.dp

/** How far each level of subtasks is indented. */
private val ROW_INDENT = 28.dp
