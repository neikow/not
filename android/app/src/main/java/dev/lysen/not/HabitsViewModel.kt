package dev.lysen.not

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import dev.lysen.not.core.Habit
import dev.lysen.not.core.HabitSummary
import dev.lysen.not.core.NotException
import dev.lysen.not.core.TimeSegment
import dev.lysen.not.core.TimedRule
import dev.lysen.not.core.everyDay
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import java.time.LocalDate

data class HabitsState(
    /** As of [day]: its check-ins, and the streaks and week up to it. */
    val habits: List<HabitSummary> = emptyList(),
    /** The user's local date. */
    val today: LocalDate = LocalDate.now(),
    /** The day shown and checked in on: today, or a past one being caught up on. */
    val day: LocalDate = today,
    /** The habit open in the detail sheet. */
    val openHabitId: String? = null,
    /** Today's habits, for badges, even while a past day is shown. */
    val todays: List<HabitSummary> = emptyList(),
    val error: String? = null,
    /** When [habits] was computed: timed habits keep counting from there until the next reload. */
    val loadedAt: Long = nowMs(),
) {
    val openHabit: HabitSummary? get() = habits.firstOrNull { it.habit.id == openHabitId }

    val isToday: Boolean get() = day == today

    /** On hold as of today, whatever day is shown. */
    fun heldNow(id: String): Boolean = todays.any { it.habit.id == id && it.onHold }

    /** On today's to-do and not done yet as of [now], for badges. */
    fun pending(now: Long): Int = todays.count { it.pendingAt(now, loadedAt) }
}

/** The days the picker shows at once, today included. */
const val PAST_DAYS = 7

/** How far back check-ins can be corrected, in days. */
const val HISTORY_DAYS = 365L

class HabitsViewModel(application: Application) : AndroidViewModel(application) {
    private val app = application as NotApp
    private val store = app.store
    private val _state = MutableStateFlow(HabitsState())
    val state: StateFlow<HabitsState> = _state.asStateFlow()

    private val _undoables = Channel<Undoable>(Channel.CONFLATED)
    val undoables: Flow<Undoable> = _undoables.receiveAsFlow()

    /** A timed habit was just switched: the screen offers "Earlier?" to backdate it. */
    private val _switched = Channel<Switched>(Channel.CONFLATED)
    val switched: Flow<Switched> = _switched.receiveAsFlow()

    init {
        viewModelScope.launch { app.changes.collect { reload() } }
    }

    /** Picks up a new day, e.g. when the app comes back the next morning. */
    fun refreshToday() {
        val now = LocalDate.now()
        if (now != _state.value.today) {
            // Showing today follows it to the new one; a past day stays put while it's in range.
            _state.update { it.copy(today = now, day = if (it.isToday || it.day < now.minusDays(PAST_DAYS - 1L)) now else it.day) }
            reload()
        }
    }

    /** Shows [date] (today or a day of the past year), so check-ins land on it. */
    fun selectDay(date: LocalDate) {
        val today = _state.value.today
        val day = date.coerceIn(today.minusDays(HISTORY_DAYS), today)
        if (day != _state.value.day) {
            _state.update { it.copy(day = day) }
            reload()
        }
    }

    fun add(title: String) {
        if (title.isNotBlank()) run { store.createHabit(title.trim(), 1u, everyDay()) }
    }

    /** A timed habit, opened straight away to set its goal and rule. Starts as "at least 1 h on". */
    fun addTimed(title: String) {
        if (title.isBlank()) return
        val id = run { store.createTimedHabit(title.trim(), 60u, everyDay(), TimedRule(atMostOff = false, usualOn = false, nudgeMinutes = 0u)) } ?: return
        reload()
        open(id)
    }

    /** Switches a timed habit now, then offers to say it happened earlier. */
    fun switchNow(id: String, on: Boolean) {
        val now = nowMs()
        run { store.setHabitState(id, on, now, null, now) } ?: return
        app.timedAlerts.refresh()
        _switched.trySend(Switched(id, on))
    }

    /** It's been [on] since [from] (backdating a switch). */
    fun switchSince(id: String, on: Boolean, from: Long) {
        run { store.setHabitState(id, on, from.coerceAtMost(nowMs()), null, nowMs()) }
        app.timedAlerts.refresh()
    }

    /**
     * Edits one stretch of a timeline: its state and ends. Moving an end inward hands the freed
     * time to the neighbour on that side, so shrinking a break gives the time back to "on".
     * [end] null keeps the stretch running (the current one).
     */
    fun editStretch(id: String, old: TimeSegment?, prev: TimeSegment?, next: TimeSegment?, on: Boolean, start: Long, end: Long?) {
        val now = nowMs()
        if (old != null) {
            if (start > old.start && prev != null) run { store.setHabitState(id, prev.on, old.start, start, now) } ?: return
            if (end != null && end < old.end && next != null) run { store.setHabitState(id, next.on, end, old.end, now) } ?: return
        }
        run { store.setHabitState(id, on, start, end, now) }
        app.timedAlerts.refresh()
    }

    fun updateTimed(habit: dev.lysen.not.core.Habit, title: String, minutes: UInt, days: UByte, rule: TimedRule) {
        if (title.isNotBlank()) run { store.updateTimedHabit(habit.id, title.trim(), minutes, days, rule) }
        app.timedAlerts.refresh()
    }

    /** The stretches of [date] (today: up to now). */
    fun timeline(id: String, date: LocalDate): List<TimeSegment> =
        run { store.habitTimeline(id, date.toString(), nowMs(), utcOffsetMinutes()) }.orEmpty()

    /** A check-in on the day shown until the goal is met, then taking the last one back. */
    fun toggle(id: String) {
        run { store.toggleHabit(id, day()) }
    }

    fun log(id: String, delta: Long) {
        run { store.logHabit(id, day(), delta) }
    }

    /** Corrects [date], whatever day is shown. */
    fun logOn(id: String, date: LocalDate, delta: Long) {
        run { store.logHabit(id, date.toString(), delta) }
    }

    fun update(habit: Habit) {
        if (habit.title.isNotBlank()) run { store.updateHabit(habit.id, habit.title.trim(), habit.goal, habit.days, habit.period) }
    }

    fun delete(habit: Habit) {
        _state.update { if (it.openHabitId == habit.id) it.copy(openHabitId = null) else it }
        run { store.deleteHabit(habit.id) } ?: return
        _undoables.trySend(Undoable("“${habit.title}” deleted"))
    }

    /** Reminds about the habit at [minutes] after midnight, on days it's still to do; null doesn't. */
    fun remindAt(id: String, minutes: Int?) {
        run { store.setHabitReminder(id, minutes?.toUInt()) }
    }

    fun hold(habit: Habit) {
        run { store.holdHabit(habit.id, today()) } ?: return
        app.timedAlerts.refresh()
        _undoables.trySend(Undoable("“${habit.title}” on hold"))
    }

    fun takeUp(habit: Habit) {
        run { store.takeUpHabit(habit.id, today()) } ?: return
        app.timedAlerts.refresh()
        _undoables.trySend(Undoable("“${habit.title}” taken up again"))
    }

    /** Drag and drop: [id] moved within [shown], the new order of the habits it was dragged among. */
    fun move(id: String, shown: List<String>) {
        run { store.placeHabit(id, shown) }
    }

    fun undo() {
        run { store.undo() }
    }

    fun open(id: String?) = _state.update { it.copy(openHabitId = id) }

    fun dismissError() = _state.update { it.copy(error = null) }

    /** Check-ins per day from [from] through today. */
    fun history(id: String, from: LocalDate): Map<LocalDate, UInt> =
        (run { store.habitDays(id, from.toString(), today(), nowMs(), utcOffsetMinutes()) } ?: emptyList())
            .associate { LocalDate.parse(it.date) to it.count }

    private fun today() = _state.value.today.toString()

    private fun day() = _state.value.day.toString()

    private fun reload() {
        val habits = run { store.habitsNow(day()) } ?: return
        val todays = if (_state.value.isToday) habits else run { store.habitsNow(today()) } ?: return
        _state.update { s ->
            s.copy(
                loadedAt = nowMs(),
                habits = habits,
                openHabitId = s.openHabitId.takeIf { id -> habits.any { it.habit.id == id } },
                todays = todays,
            )
        }
    }

    private fun <T> run(body: () -> T): T? =
        try {
            body()
        } catch (e: NotException) {
            _state.update { it.copy(error = e.userMessage) }
            null
        }
}

data class Switched(val habitId: String, val on: Boolean)
