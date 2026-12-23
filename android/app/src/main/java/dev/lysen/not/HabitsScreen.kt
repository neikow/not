package dev.lysen.not

import androidx.compose.foundation.layout.heightIn
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.compose.rememberLauncherForActivityResult
import android.os.Build
import android.app.TimePickerDialog
import android.Manifest
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.selection.selectable
import java.time.temporal.ChronoUnit
import androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior
import androidx.compose.foundation.gestures.snapping.SnapPosition
import androidx.compose.foundation.lazy.LazyRow
import kotlinx.coroutines.flow.collectLatest
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import dev.lysen.not.ui.swipeActions
import dev.lysen.not.ui.picked
import dev.lysen.not.ui.ringBrush
import dev.lysen.not.ui.ButtonDepth
import dev.lysen.not.ui.animateClay
import dev.lysen.not.ui.clay
import androidx.compose.runtime.rememberCoroutineScope
import dev.lysen.not.ui.OnTabGesture
import dev.lysen.not.ui.TabGesture
import kotlinx.coroutines.launch
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.lysen.not.core.Habit
import dev.lysen.not.core.HabitSummary
import dev.lysen.not.core.HabitPeriod
import dev.lysen.not.core.everyDay
import dev.lysen.not.ui.AddAction
import dev.lysen.not.ui.MaxFontScale
import dev.lysen.not.ui.Button
import dev.lysen.not.ui.ButtonKind
import dev.lysen.not.ui.CardDialog
import androidx.compose.foundation.lazy.rememberLazyListState
import dev.lysen.not.ui.rememberReorderState
import dev.lysen.not.ui.reorderable
import dev.lysen.not.ui.Composer
import dev.lysen.not.ui.EmptyState
import dev.lysen.not.ui.Field
import dev.lysen.not.ui.Icon
import dev.lysen.not.ui.IconButton
import dev.lysen.not.ui.LargeTitleScreen
import dev.lysen.not.ui.LocalBottomBarHeight
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.Sheet
import dev.lysen.not.ui.Text
import dev.lysen.not.ui.ToastHost
import dev.lysen.not.ui.ToastState
import dev.lysen.not.ui.pressable
import dev.lysen.not.ui.SwipeAction
import dev.lysen.not.ui.SwipeRow
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.format.DateTimeFormatter
import java.time.format.TextStyle
import java.util.Locale

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun HabitsScreen(viewModel: HabitsViewModel) {
    val state by viewModel.state.collectAsStateWithLifecycle()
    val toasts = remember { ToastState() }
    val app = LocalContext.current.applicationContext as NotApp
    var composing by rememberSaveable { mutableStateOf(false) }
    // Kept when the composer closes, for the next +.
    var draft by rememberSaveable { mutableStateOf("") }
    var timedKind by rememberSaveable { mutableStateOf(false) }
    // "It happened earlier": the timed habit and the state to backdate.
    var earlier by remember { mutableStateOf<Switched?>(null) }

    LaunchedEffect(Unit) {
        viewModel.undoables.collectLatest { undoable ->
            toasts.offerUndo(app, undoable.message, viewModel::undo)
        }
    }
    // After a switch, a moment to say it really happened a while ago.
    LaunchedEffect(Unit) {
        viewModel.switched.collectLatest { switched ->
            val rule = state.habits.firstOrNull { it.habit.id == switched.habitId }?.habit?.timed ?: return@collectLatest
            if (toasts.show(stateName(rule, switched.on), action = "Earlier?")) earlier = switched
        }
    }
    // The timed habit held without dragging: its menu is open.
    var held by remember { mutableStateOf<String?>(null) }
    AddAction("New habit", enabled = !composing) { composing = true }

    val listState = rememberLazyListState()
    val reorder = rememberReorderState(listState, state.habits) { it.habit.id }
    val scope = rememberCoroutineScope()
    // Tapping Habits again goes back to today, then brings up the first habit still to do, or the
    // top when all are done.
    OnTabGesture { gesture ->
        if (gesture != TabGesture.Reselect) return@OnTabGesture
        if (!state.isToday) {
            viewModel.selectDay(state.today)
            scope.launch { listState.animateScrollToItem(0) }
            return@OnTabGesture
        }
        val next = reorder.items.indexOfFirst { it.pendingAt(nowMs(), state.loadedAt) }
        // Item 0 is the title.
        scope.launch { listState.animateScrollToItem(if (next < 0) 0 else next + 1) }
    }

    Box(Modifier.fillMaxSize()) {
        LargeTitleScreen(title = "Habits", state = listState, header = { DayPicker(state.day, state.today, onSelect = viewModel::selectDay, Modifier.padding(top = 2.dp)) }) {
            if (state.habits.isEmpty()) {
                item(key = "empty") {
                    EmptyState(R.drawable.ic_repeat, "No habits yet", "Tap + to add one, then check it off each day to build a streak.")
                }
            }
            items(reorder.items, key = { it.habit.id }) { summary ->
                val modifier = (if (reorder.isDragging(summary)) Modifier else Modifier.animateItem())
                    .reorderable(reorder, summary, summary.habit.id) {
                        // Habits on hold stay last, whatever their place among the others.
                        reorder.start(summary, canSwap = { it.onHold == summary.onHold }, onDrop = { order ->
                            viewModel.move(summary.habit.id, order.filter { it.onHold == summary.onHold }.map { it.habit.id })
                        }, onHold = { if (summary.habit.isTimed && state.isToday) held = summary.habit.id })
                    }
                if (summary.habit.isTimed) {
                    TimedRow(
                        summary,
                        state,
                        viewModel,
                        onEarlier = { on -> earlier = Switched(summary.habit.id, on) },
                        menu = held == summary.habit.id,
                        onMenu = { held = if (it) summary.habit.id else null },
                        wasHeld = { state.isToday && reorder.consumeHold(summary.habit.id) },
                        modifier,
                    )
                } else {
                    HabitRow(summary, state.day, viewModel, modifier)
                }
            }
        }
        Column(
            Modifier
                .align(Alignment.BottomCenter)
                .imePadding()
                .padding(bottom = if (WindowInsets.isImeVisible) 8.dp else LocalBottomBarHeight.current + 8.dp),
        ) {
            ToastHost(toasts, Modifier.align(Alignment.CenterHorizontally).padding(bottom = 8.dp))
            if (composing) {
                KindPicker(timedKind, onChange = { timedKind = it }, Modifier.padding(horizontal = 12.dp).padding(bottom = 8.dp))
                Composer(
                    draft,
                    { draft = it },
                    if (timedKind) "New timed habit, like “Wear retainer”" else "New habit",
                    onAdd = {
                        if (timedKind) {
                            viewModel.addTimed(it)
                            composing = false
                        } else {
                            viewModel.add(it)
                        }
                    },
                    onClose = { composing = false },
                )
            }
        }
    }

    state.openHabit?.let {
        if (it.habit.isTimed) {
            TimedSheet(it, state, viewModel, onDismiss = { viewModel.open(null) }, onEarlier = { on -> earlier = Switched(it.habit.id, on) })
        } else {
            HabitSheet(it, state.heldNow(it.habit.id), state.day, state.today, state.loadedAt, viewModel, onDismiss = { viewModel.open(null) })
        }
    }
    earlier?.let { switched ->
        val rule = state.habits.firstOrNull { it.habit.id == switched.habitId }?.habit?.timed
        if (rule == null) {
            earlier = null
        } else {
            SinceSheet(rule, switched.on, onPick = { viewModel.switchSince(switched.habitId, switched.on, it) }, onDismiss = { earlier = null })
        }
    }
    state.error?.let {
        CardDialog(
            title = "Something went wrong",
            onDismiss = viewModel::dismissError,
            buttons = { Button("OK", viewModel::dismissError) },
        ) { Text(it, color = Not.colors.inkMuted) }
    }
}

/** Days up to today, oldest first, [PAST_DAYS] at a time: scrolling goes further back. Weekday over date, the shown one filled in. */
@Composable
private fun DayPicker(day: LocalDate, today: LocalDate, onSelect: (LocalDate) -> Unit, modifier: Modifier = Modifier) {
    val colors = Not.colors
    val haptics = LocalHapticFeedback.current
    val back = ChronoUnit.DAYS.between(day, today).toInt()
    val scroll = rememberLazyListState((back - PAST_DAYS + 1).coerceAtLeast(0))
    // Picked elsewhere, or back to today: it comes into view.
    LaunchedEffect(back) {
        val first = scroll.firstVisibleItemIndex
        if (back < first || back > first + PAST_DAYS - 1) scroll.animateScrollToItem((back - PAST_DAYS + 1).coerceAtLeast(0))
    }
    // A week across: past this, the names of the days no longer fit.
    MaxFontScale(1.25f) {
        LazyRow(modifier.fillMaxWidth(), scroll, reverseLayout = true, flingBehavior = rememberSnapFlingBehavior(scroll, SnapPosition.Start)) {
            items(HISTORY_DAYS.toInt() + 1) { ago ->
                val date = today.minusDays(ago.toLong())
                val selected = date == day
                Column(
                    Modifier
                        .fillParentMaxWidth(1f / PAST_DAYS)
                        .clip(RoundedCornerShape(16.dp))
                        .pressable({
                            if (!selected) haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                            onSelect(date)
                        }, pressedScale = 0.92f, onClickLabel = date.format(DateTimeFormatter.ofPattern("EEEE, MMMM d"))).picked(selected)
                        .padding(vertical = 4.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    // A month's first day says which month, or the numbers alone would lose you.
                    val month = date.dayOfMonth == 1 && ago > 0
                    Text(
                        when {
                            ago == 0 -> "Today"
                            month -> date.month.getDisplayName(TextStyle.SHORT, Locale.getDefault())
                            else -> date.dayOfWeek.getDisplayName(TextStyle.SHORT, Locale.getDefault())
                        },
                        style = Not.type.caption,
                        color = if (ago == 0) colors.accentInk else if (month) colors.ink else colors.inkFaint,
                        maxLines = 1,
                    )
                    Box(Modifier.size(36.dp).then(if (selected) Modifier.clay(colors.clay.accent, CircleShape, 2.dp) else Modifier), contentAlignment = Alignment.Center) {
                        Text(
                            date.dayOfMonth.toString(),
                            style = if (selected) Not.type.bodyStrong else Not.type.body,
                            color = if (selected) colors.onAccent else colors.ink,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun HabitRow(summary: HabitSummary, day: LocalDate, viewModel: HabitsViewModel, modifier: Modifier) {
    val haptics = LocalHapticFeedback.current
    val habit = summary.habit
    val colors = Not.colors
    // Right adds a check-in (until the day counts as done), left takes one back.
    SwipeRow(
        start = SwipeAction("Check in", R.drawable.ic_check, colors.accent, colors.onAccent) {
            if (summary.doneToday) return@SwipeAction
            val completes = if (habit.isDaily) summary.count + 1u >= habit.goal else summary.progress + 1u >= habit.goal && !summary.done
            haptics.performHapticFeedback(if (completes) HapticFeedbackType.Confirm else HapticFeedbackType.ToggleOn)
            viewModel.log(habit.id, 1)
        },
        end = SwipeAction("Take back a check-in", R.drawable.ic_remove, colors.track, colors.ink) {
            if (summary.count == 0u) return@SwipeAction
            haptics.performHapticFeedback(HapticFeedbackType.ToggleOff)
            viewModel.log(habit.id, -1)
        },
        modifier = modifier,
    ) {
    Row(
        Modifier
            .fillMaxWidth()
            .pressable({ viewModel.open(habit.id) }, pressedScale = 0.985f)
            .swipeActions()
            .padding(start = 16.dp, end = 24.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        HabitRing(summary, onClick = {
            val completes = if (habit.isDaily) summary.count + 1u >= habit.goal && summary.count < habit.goal
            else summary.count == 0u && summary.progress + 1u >= habit.goal && !summary.done
            haptics.performHapticFeedback(if (completes) HapticFeedbackType.Confirm else HapticFeedbackType.ToggleOn)
            viewModel.toggle(habit.id)
        })
        Column(Modifier.weight(1f)) {
            // Weekly and monthly habits can be done any day, so they never read as off today.
            Text(habit.title, style = Not.type.body, color = if (summary.due || !habit.isDaily && !summary.onHold) colors.ink else colors.inkMuted, maxLines = 1)
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(scheduleText(habit, summary), style = Not.type.caption, color = colors.inkMuted, maxLines = 2, modifier = Modifier.weight(1f, fill = false))
                if (summary.streak > 0u) Streak(summary.streak, habit.period)
            }
        }
        WeekStrip(summary, day)
    }
    }
}

/** The ring for a habit's goal: the day's for daily habits, the week's or month's otherwise. */
@Composable
internal fun HabitRing(summary: HabitSummary, onClick: () -> Unit, size: Dp = 32.dp) {
    val habit = summary.habit
    if (habit.isDaily) {
        CheckRing(summary.count, habit.goal, summary.due, onClick, size, contentDescription = habit.title)
    } else {
        CheckRing(summary.progress, habit.goal, due = !summary.onHold, onClick, size, checkedToday = summary.count > 0u, contentDescription = habit.title)
    }
}

/** Flame and count; weeks and months get a unit so they don't read as days. */
@Composable
internal fun Streak(n: UInt, period: HabitPeriod) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp)) {
        Icon(R.drawable.ic_flame, null, tint = Not.colors.streak, size = 13.dp)
        val unit = when (period) {
            HabitPeriod.DAY -> ""
            HabitPeriod.WEEK -> "w"
            HabitPeriod.MONTH -> "mo"
        }
        Text("$n$unit", style = Not.type.caption, color = Not.colors.streak)
    }
}

/**
 * Progress toward a goal: a ring that fills with each check-in and becomes a mint disc with a check
 * once the goal is met. [checkedToday] tints the inside, for goals over a week or month that the
 * day has already counted toward. 44dp touch target around [size].
 */
@Composable
fun CheckRing(count: UInt, goal: UInt, due: Boolean, onClick: () -> Unit, size: Dp = 32.dp, checkedToday: Boolean = false, contentDescription: String? = null) {
    val colors = Not.colors
    val progress by animateFloatAsState((count.toFloat() / goal.coerceAtLeast(1u).toFloat()).coerceAtMost(1f), label = "ring")
    val done = count >= goal
    val fill by animateColorAsState(
        when {
            done -> colors.accent
            checkedToday -> colors.accentSoft
            else -> Color.Transparent
        },
        label = "fill",
    )
    val tick by animateFloatAsState(if (done) 1f else 0f, spring(Spring.DampingRatioMediumBouncy, Spring.StiffnessMedium), label = "tick")
    Box(
        Modifier
            .size(maxOf(size + 12.dp, 44.dp))
            .clip(CircleShape)
            .toggleable(done || checkedToday, remember { MutableInteractionSource() }, indication = null, role = Role.Checkbox) { onClick() }
            .semantics {
                if (contentDescription != null) this.contentDescription = if (goal > 1u) "$contentDescription, $count of $goal" else contentDescription
            },
        contentAlignment = Alignment.Center,
    ) {
        Box(Modifier.size(size).then(if (done) Modifier.clay(colors.clay.accent, CircleShape) else Modifier.background(fill, CircleShape)), contentAlignment = Alignment.Center) {
            if (!done) {
                Canvas(Modifier.fillMaxSize()) {
                    val stroke = 3.dp.toPx()
                    drawCircle(ringBrush(colors.inkFaint.copy(alpha = if (due) 1f else 0.45f)), radius = (this.size.minDimension - stroke) / 2, style = Stroke(stroke))
                    drawArc(
                        colors.accent,
                        startAngle = -90f,
                        sweepAngle = 360f * progress,
                        useCenter = false,
                        topLeft = androidx.compose.ui.geometry.Offset(stroke / 2, stroke / 2),
                        size = androidx.compose.ui.geometry.Size(this.size.width - stroke, this.size.height - stroke),
                        style = Stroke(stroke, cap = StrokeCap.Round),
                    )
                }
                if (count > 0u) Text(count.toString(), style = Not.type.label.merge(fontSize = (size.value * 0.4f).sp), color = colors.accentInk)
            }
            if (tick > 0.01f) Icon(R.drawable.ic_check, null, tint = colors.onAccent, size = size * 0.6f, modifier = Modifier.scale(tick))
        }
    }
}

/** The 7 days up to the one shown, oldest first; that one is ringed. */
@Composable
private fun WeekStrip(summary: HabitSummary, day: LocalDate) {
    Row(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        summary.week.forEachIndexed { index, count ->
            val date = day.minusDays((6 - index).toLong())
            Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(3.dp)) {
                DayDot(count, summary.habit.dayGoal, scheduled = isScheduled(summary.habit.days, date.dayOfWeek), size = 10.dp, ringed = index == 6)
                Text(
                    date.dayOfWeek.getDisplayName(TextStyle.NARROW, Locale.getDefault()),
                    style = Not.type.tiny.merge(fontSize = 9.sp, lineHeight = 10.sp),
                    color = if (index == 6) Not.colors.inkMuted else Not.colors.inkFaint,
                )
            }
        }
    }
}

@Composable
internal fun DayDot(count: UInt, goal: UInt, scheduled: Boolean, size: Dp, ringed: Boolean = false) {
    val colors = Not.colors
    val fill = when {
        count >= goal -> colors.accent
        count > 0u -> colors.accent.copy(alpha = 0.4f)
        scheduled -> colors.track
        else -> colors.track.copy(alpha = 0.4f)
    }
    Box(
        Modifier
            .size(size)
            .then(if (ringed) Modifier.border(1.25.dp, colors.inkMuted, CircleShape) else Modifier)
            .background(fill, CircleShape),
    )
}

// ---- detail ----

/** Everything about one habit: today's count, schedule, streaks, history, delete. Saves as you go. */
@Composable
private fun HabitSheet(summary: HabitSummary, heldNow: Boolean, day: LocalDate, today: LocalDate, version: Long, viewModel: HabitsViewModel, onDismiss: () -> Unit) {
    val habit = summary.habit
    val colors = Not.colors
    var title by remember(habit.id) { mutableStateOf(habit.title) }
    fun save(goal: UInt = habit.goal, days: UByte = habit.days, period: HabitPeriod = habit.period) =
        viewModel.update(Habit(habit.id, title.ifBlank { habit.title }, goal, days, period, habit.timed))

    Sheet(onDismiss = {
        if (title.isNotBlank() && title != habit.title) save()
        onDismiss()
    }) { close ->
        Column(
            Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 24.dp).padding(bottom = 20.dp),
            verticalArrangement = Arrangement.spacedBy(20.dp),
        ) {
            Field(title, { title = it }, "Habit", style = Not.type.title, onDone = { save() }, modifier = Modifier.fillMaxWidth())

            // The day shown, in a soft card: the ring and a stepper for extra or mistaken check-ins.
            val onDay = if (day == today) "today" else "on ${day.format(DateTimeFormatter.ofPattern("EEEE d"))}"
            Row(
                Modifier.fillMaxWidth().clay(colors.clay.well, RoundedCornerShape(24.dp)).padding(12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                HabitRing(summary, onClick = { viewModel.toggle(habit.id) }, size = 48.dp)
                Column(Modifier.weight(1f)) {
                    if (habit.isDaily) {
                        Text("${summary.count} of ${habit.goal} $onDay", style = Not.type.bodyStrong)
                        Text(if (summary.onHold) "On hold" else if (summary.due) "Due $onDay" else "Not scheduled $onDay", style = Not.type.caption, color = colors.inkMuted)
                    } else {
                        Text("${summary.progress} of ${habit.goal} this ${periodName(habit.period)}", style = Not.type.bodyStrong)
                        Text(
                            when {
                                summary.onHold -> "On hold"
                                summary.count > 1u -> "${summary.count} check-ins $onDay"
                                summary.count == 1u -> "Checked in $onDay"
                                summary.done -> "Goal met"
                                summary.due -> "Needed $onDay to make it"
                                else -> "Any day counts"
                            },
                            style = Not.type.caption,
                            color = colors.inkMuted,
                        )
                    }
                }
                Stepper(
                    onMinus = { viewModel.log(habit.id, -1) },
                    onPlus = { viewModel.log(habit.id, 1) },
                    minusEnabled = summary.count > 0u,
                    minusLabel = "Remove a check-in",
                    plusLabel = "Add a check-in",
                )
            }

            HabitSection("Goal") {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(goalText(habit.goal, habit.period), style = Not.type.body, modifier = Modifier.weight(1f))
                    Stepper(
                        onMinus = { save(goal = habit.goal - 1u) },
                        onPlus = { save(goal = habit.goal + 1u) },
                        minusEnabled = habit.goal > 1u,
                        plusEnabled = habit.goal < 99u,
                        minusLabel = "Fewer",
                        plusLabel = "More",
                    )
                }
                PeriodPicker(habit.period, onChange = { save(period = it) })
            }

            // Only daily habits keep to weekdays; a week's or month's goal takes any day.
            if (habit.isDaily) HabitSection("Repeat") { WeekdayPicker(habit.days, onChange = { save(days = it) }) }

            HabitSection("Reminder") { ReminderTime(habit, viewModel) }

            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Stat("Current streak", streakText(summary.streak, habit.period), Modifier.weight(1f))
                Stat("Best", streakText(summary.bestStreak, habit.period), Modifier.weight(1f))
            }

            HabitSection("Last 15 weeks") { HistoryGrid(summary, today, viewModel, weeks = 15, version) }

            HoldButton(habit, heldNow, viewModel, close)

            Button("Delete habit", {
                close()
                viewModel.delete(habit)
            }, kind = ButtonKind.Danger, icon = R.drawable.ic_delete)
        }
    }
}

/** When to remind about a habit that's still to do: a time, or none. */
@Composable
internal fun ReminderTime(habit: Habit, viewModel: HabitsViewModel) {
    val context = LocalContext.current
    val app = context.applicationContext as NotApp
    val at = habit.remindAt?.toInt()
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { app.reminders.reschedule() }
    fun pick() {
        val from = at ?: (8 * 60)
        TimePickerDialog(context, { _, h, m ->
            if (!app.reminders.canNotify && Build.VERSION.SDK_INT >= 33) ask.launch(Manifest.permission.POST_NOTIFICATIONS)
            viewModel.remindAt(habit.id, h * 60 + m)
        }, from / 60, from % 60, true).show()
    }
    Row(Modifier.fillMaxWidth().heightIn(min = 44.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(
            if (at == null) "At no set time" else "When it's still to do, at",
            style = Not.type.body,
            modifier = Modifier.weight(1f),
        )
        if (at != null) IconButton(R.drawable.ic_close, "Remove the reminder", { viewModel.remindAt(habit.id, null) }, tint = Not.colors.inkMuted)
        Text(
            if (at == null) "Set a time" else minutesText(at),
            style = Not.type.label,
            color = Not.colors.accentInk,
            modifier = Modifier
                .pressable(::pick, onClickLabel = "Change time")
                .clay(Not.colors.clay.soft, CircleShape)
                .padding(horizontal = 14.dp, vertical = 7.dp),
        )
    }
}

/** Puts a habit on hold (never due, its streak waits), or takes it up again. */
@Composable
internal fun HoldButton(habit: Habit, heldNow: Boolean, viewModel: HabitsViewModel, close: () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Button(if (heldNow) "Take up again" else "Put on hold", {
            close()
            if (heldNow) viewModel.takeUp(habit) else viewModel.hold(habit)
        }, kind = ButtonKind.Secondary, icon = if (heldNow) R.drawable.ic_play else R.drawable.ic_someday)
        Text(
            if (heldNow) "On hold: never due, and the streak waits." else "For a break: it's never due, and its streak and history stay.",
            style = Not.type.caption,
            color = Not.colors.inkMuted,
        )
    }
}

@Composable
internal fun HabitSection(label: String, content: @Composable () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text(label, style = Not.type.label, color = Not.colors.inkMuted)
        content()
    }
}

@Composable
internal fun Stepper(
    onMinus: () -> Unit,
    onPlus: () -> Unit,
    minusLabel: String,
    plusLabel: String,
    minusEnabled: Boolean = true,
    plusEnabled: Boolean = true,
) {
    val colors = Not.colors
    Row(Modifier.clay(colors.clay.raised, CircleShape, ButtonDepth), verticalAlignment = Alignment.CenterVertically) {
        IconButton(R.drawable.ic_remove, minusLabel, { if (minusEnabled) onMinus() }, tint = if (minusEnabled) colors.ink else colors.inkFaint)
        Box(Modifier.size(width = 1.dp, height = 20.dp).background(colors.line))
        IconButton(R.drawable.ic_add, plusLabel, { if (plusEnabled) onPlus() }, tint = if (plusEnabled) colors.ink else colors.inkFaint)
    }
}

@Composable
internal fun Stat(label: String, value: String, modifier: Modifier = Modifier) {
    Column(modifier.clay(Not.colors.clay.well, RoundedCornerShape(20.dp)).padding(16.dp)) {
        Text(value, style = Not.type.title)
        Text(label, style = Not.type.caption, color = Not.colors.inkMuted)
    }
}


/** Seven round toggles, Monday first. At least one day stays selected. */
@Composable
internal fun WeekdayPicker(days: UByte, onChange: (UByte) -> Unit) {
    val colors = Not.colors
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
        DayOfWeek.entries.forEach { day ->
            val bit = 1 shl day.ordinal
            val on = isScheduled(days, day)
            val clay = animateClay(if (on) colors.clay.accent else colors.clay.raised)
            Box(
                Modifier
                    .size(40.dp)
                    .pressable({
                        val next = (days.toInt() xor bit).toUByte()
                        if (next.toInt() != 0) onChange(next)
                    }, role = Role.Checkbox, pressedScale = 0.88f)
                    .semantics {
                        contentDescription = day.getDisplayName(TextStyle.FULL, Locale.getDefault())
                        toggleableState = ToggleableState(on)
                    }
                    .clay(clay, CircleShape, ButtonDepth),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    day.getDisplayName(TextStyle.NARROW, Locale.getDefault()),
                    style = Not.type.label,
                    color = if (on) colors.onAccent else colors.inkMuted,
                    textAlign = TextAlign.Center,
                )
            }
        }
    }
}

/** Per day, week or month: three pills, the habit's one filled in. */
@Composable
private fun PeriodPicker(period: HabitPeriod, onChange: (HabitPeriod) -> Unit) {
    val colors = Not.colors
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        HabitPeriod.entries.forEach { p ->
            val on = p == period
            val clay = animateClay(if (on) colors.clay.accent else colors.clay.raised)
            Box(
                Modifier
                    .weight(1f)
                    .height(40.dp)
                    .pressable({ if (!on) onChange(p) }, role = Role.RadioButton, pressedScale = 0.94f).picked(on)
                    .clay(clay, CircleShape, ButtonDepth),
                contentAlignment = Alignment.Center,
            ) {
                Text("Per ${periodName(p)}", style = Not.type.label, color = if (on) colors.onAccent else colors.inkMuted)
            }
        }
    }
}

/**
 * Weeks as columns (oldest left), Monday on top, under the months they start. Tapping a day shows
 * its check-ins below, to correct them there; [version] changes with the store.
 */
@Composable
private fun HistoryGrid(summary: HabitSummary, today: LocalDate, viewModel: HabitsViewModel, weeks: Int, version: Long) {
    val colors = Not.colors
    val habit = summary.habit
    val start = today.minusDays((today.dayOfWeek.ordinal + 7L * (weeks - 1)))
    // The version too: a day before the current streak changes nothing in the summary.
    val history = remember(summary, today, version) { viewModel.history(habit.id, start) }
    var picked by remember(habit.id, today) { mutableStateOf(today) }
    val full = remember { DateTimeFormatter.ofPattern("EEEE d MMMM") }
    Row(Modifier.fillMaxWidth()) {
        repeat(weeks) { week ->
            val monday = start.plusDays(week * 7L)
            Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
                Box(Modifier.fillMaxWidth().height(18.dp)) {
                    // Over the week the month's first day is in.
                    val month = (0L..6L).map(monday::plusDays).firstOrNull { it.dayOfMonth == 1 && !it.isAfter(today) }
                    if (month != null) {
                        MaxFontScale(1.2f) {
                            Text(
                                month.month.getDisplayName(TextStyle.SHORT, Locale.getDefault()),
                                style = Not.type.tiny,
                                color = colors.inkFaint,
                                maxLines = 1,
                                modifier = Modifier.wrapContentWidth(if (week > weeks - 3) Alignment.End else Alignment.Start, unbounded = true),
                            )
                        }
                    }
                }
                DayOfWeek.entries.forEach { weekday ->
                    val date = monday.plusDays(weekday.ordinal.toLong())
                    if (date.isAfter(today)) {
                        Spacer(Modifier.height(GridStep))
                    } else {
                        val count = history[date] ?: 0u
                        Box(
                            Modifier
                                .fillMaxWidth()
                                .height(GridStep)
                                .selectable(date == picked, remember { MutableInteractionSource() }, indication = null) { picked = date }
                                .semantics { contentDescription = "${date.format(full)}, $count" },
                            contentAlignment = Alignment.Center,
                        ) {
                            DayDot(count, habit.dayGoal, scheduled = isScheduled(habit.days, weekday), size = 14.dp, ringed = date == picked)
                        }
                    }
                }
            }
        }
    }
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
        val legend = if (habit.dayGoal > 1u) listOf(0u to "None", 1u to "Some", habit.dayGoal to "Goal met") else listOf(0u to "None", 1u to "Done")
        legend.forEach { (count, label) ->
            DayDot(count, habit.dayGoal, scheduled = true, size = 10.dp)
            Text(label, style = Not.type.caption, color = colors.inkMuted, modifier = Modifier.padding(end = 8.dp))
        }
    }
    val count = history[picked] ?: 0u
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(if (picked == today) "Today" else picked.format(full), style = Not.type.bodyStrong)
            Text(if (count == 1u) "1 check-in" else "$count check-ins", style = Not.type.caption, color = colors.inkMuted)
        }
        Stepper(
            onMinus = { viewModel.logOn(habit.id, picked, -1) },
            onPlus = { viewModel.logOn(habit.id, picked, 1) },
            minusEnabled = count > 0u,
            minusLabel = "One less on this day",
            plusLabel = "One more on this day",
        )
    }
}

/** The history grid's rows: closer than a full touch target, so a slip only picks another day. */
private val GridStep = 24.dp

internal fun isScheduled(days: UByte, day: DayOfWeek) = days.toInt() and (1 shl day.ordinal) != 0

internal fun scheduleText(habit: Habit, summary: HabitSummary): String {
    if (summary.onHold) return "On hold"
    if (!habit.isDaily) return "${goalText(habit.goal, habit.period)} · ${summary.progress} so far"
    val days = when (habit.days.toInt()) {
        everyDay().toInt() -> "Every day"
        0b001_1111 -> "Weekdays"
        0b110_0000 -> "Weekends"
        else -> DayOfWeek.entries.filter { isScheduled(habit.days, it) }
            .joinToString { it.getDisplayName(TextStyle.SHORT, Locale.getDefault()) }
    }
    return if (habit.goal > 1u) "$days · ${habit.goal}×" else days
}

/** Check-ins or timed, for the habit about to be added. */
@Composable
private fun KindPicker(timed: Boolean, onChange: (Boolean) -> Unit, modifier: Modifier = Modifier) {
    val colors = Not.colors
    Row(
        modifier.clay(colors.clay.well, CircleShape).padding(4.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        listOf(false to "Check-ins", true to "Timed").forEach { (kind, label) ->
            val on = kind == timed
            Row(
                Modifier.pressable({ onChange(kind) }, role = Role.RadioButton, pressedScale = 0.94f).picked(on)
                    .then(if (on) Modifier.clay(colors.clay.accent, CircleShape, 2.dp) else Modifier.clip(CircleShape))
                    .padding(horizontal = 14.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Icon(if (kind) R.drawable.ic_timer else R.drawable.ic_check, null, tint = if (on) colors.onAccent else colors.inkMuted, size = 16.dp)
                Text(label, style = Not.type.label, color = if (on) colors.onAccent else colors.inkMuted)
            }
        }
    }
}
