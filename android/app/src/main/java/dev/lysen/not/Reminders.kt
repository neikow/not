package dev.lysen.not

import dev.lysen.not.core.HabitSummary
import android.Manifest
import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import dev.lysen.not.core.NotException
import dev.lysen.not.core.TaskItem
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.ZoneId

/** What this phone reminds about. Kept per device: the Mac can stay quiet while the phone rings. */
data class ReminderSettings(
    /** A notification when a task with a time is due. */
    val tasks: Boolean = true,
    /** One morning notification listing what's due today. */
    val digest: Boolean = true,
    /** Minutes after midnight. */
    val digestAt: Int = 9 * 60,
    /** An evening nudge naming the habits still to do today. */
    val habits: Boolean = true,
    val habitsAt: Int = 20 * 60,
    /** At the time set in a habit, when it's still to do. */
    val habitTimes: Boolean = true,
)

/**
 * Keeps alarms in step with the store: one per task due at a time in the coming week, one per
 * habit with a reminder time, plus the morning digest and the evening habit nudge. [reschedule] is cheap and idempotent, so it runs after
 * every change, at boot and when the clock or time zone changes.
 */
class Reminders(private val app: NotApp) {
    private val prefs = app.getSharedPreferences("reminders", Context.MODE_PRIVATE)
    private val alarms = app.getSystemService(AlarmManager::class.java)

    private val _settings = MutableStateFlow(load())
    val settings: StateFlow<ReminderSettings> = _settings.asStateFlow()

    init {
        val manager = app.getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL_TASKS, "Task reminders", NotificationManager.IMPORTANCE_HIGH).apply {
                description = "When a task with a time is due"
            },
        )
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL_DIGEST, "Daily summaries", NotificationManager.IMPORTANCE_DEFAULT).apply {
                description = "What's due in the morning, habits left in the evening"
            },
        )
    }

    fun update(settings: ReminderSettings) {
        _settings.value = settings
        prefs.edit()
            .putBoolean(KEY_TASKS, settings.tasks)
            .putBoolean(KEY_DIGEST, settings.digest)
            .putInt(KEY_DIGEST_AT, settings.digestAt)
            .putBoolean(KEY_HABITS, settings.habits)
            .putInt(KEY_HABITS_AT, settings.habitsAt)
            .putBoolean(KEY_HABIT_TIMES, settings.habitTimes)
            .apply()
        reschedule()
    }

    /** Allowed in the system: the permission (Android 13+), or the app's switch in its settings. */
    val canNotify: Boolean
        get() = NotificationManagerCompat.from(app).areNotificationsEnabled()

    /** Whether alarms can ring on the minute; when not, Settings → Reminders offers to allow it. */
    val canExact: Boolean
        get() = Build.VERSION.SDK_INT < 31 || alarms.canScheduleExactAlarms()

    fun reschedule() {
        val s = _settings.value
        val now = LocalDateTime.now()
        val wanted = if (s.tasks) timedTasks(now) else emptyMap()

        // Cancel alarms for tasks that were done, deleted, moved in time or are now too far off.
        val before = prefs.getStringSet(KEY_SCHEDULED, emptySet()).orEmpty()
        for (id in before - wanted.keys) alarms.cancel(taskIntent(id, null))
        for ((id, at) in wanted) setAlarm(at.first, taskIntent(id, at.second))
        prefs.edit().putStringSet(KEY_SCHEDULED, wanted.keys).apply()

        dailyIntent(ACTION_DIGEST).let { if (s.digest) setAlarm(next(now, s.digestAt), it) else alarms.cancel(it) }
        dailyIntent(ACTION_HABITS).let { if (s.habits) setAlarm(next(now, s.habitsAt), it) else alarms.cancel(it) }
        rescheduleHabits(now, s.habitTimes)
        app.places.registerAll()
    }

    /** The next alarm of each habit with a time. Whether there's still something to say is seen then. */
    private fun rescheduleHabits(now: LocalDateTime, on: Boolean) {
        val timed = habits().filter { it.habit.remindAt != null }
        val wanted = if (on) timed.filter { !it.onHold }.associate { it.habit.id to it.habit.remindAt!!.toInt() } else emptyMap()
        for (id in prefs.getStringSet(KEY_HABITS_SCHEDULED, emptySet()).orEmpty() - wanted.keys) alarms.cancel(habitIntent(ACTION_HABIT, id))
        for ((id, minutes) in wanted) setAlarm(next(now, minutes), habitIntent(ACTION_HABIT, id))
        prefs.edit().putStringSet(KEY_HABITS_SCHEDULED, wanted.keys).apply()
        // Done since, here or on another device: its reminder has nothing left to say.
        for (summary in timed) if (!summary.wantsReminder) NotificationManagerCompat.from(app).cancel(habitNotification(summary.habit.id))
    }

    private fun habits(): List<HabitSummary> =
        runCatching { app.store.habitsNow(LocalDate.now().toString()) }.getOrNull().orEmpty()

    private fun habitIntent(action: String, id: String): PendingIntent =
        PendingIntent.getBroadcast(
            app,
            0,
            Intent(app, ReminderReceiver::class.java)
                .setAction(action)
                .setData(android.net.Uri.parse("not://$action/$id"))
                .putExtra(EXTRA_ID, id),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

    private fun habitNotification(id: String) = "habit:$id".hashCode()

    /** Open tasks starting at a time in the next week, by id: when, and the title to show. */
    private fun timedTasks(now: LocalDateTime): Map<String, Pair<LocalDateTime, String>> {
        val tasks = try {
            app.store.timedTasks()
        } catch (_: NotException) {
            return emptyMap()
        }
        val horizon = now.plusDays(7)
        return tasks.mapNotNull { task ->
            val at = task.dueAt() ?: return@mapNotNull null
            if (at.isAfter(now) && at.isBefore(horizon)) task.id to (at to task.title) else null
        }.toMap()
    }

    private fun setAlarm(at: LocalDateTime, intent: PendingIntent) {
        val millis = at.atZone(ZoneId.systemDefault()).toInstant().toEpochMilli()
        // Sideloaded builds have USE_EXACT_ALARM (granted at install on 33+); Play builds and older
        // versions need SCHEDULE_EXACT_ALARM, which the user may not have allowed (see canExact).
        if (Build.VERSION.SDK_INT >= 31 && !alarms.canScheduleExactAlarms()) {
            alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, millis, intent)
        } else {
            alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, millis, intent)
        }
    }

    private fun taskIntent(id: String, title: String?): PendingIntent {
        val intent = Intent(app, ReminderReceiver::class.java)
            .setAction(ACTION_TASK)
            .setData(android.net.Uri.parse("not://task/$id"))
            .putExtra(EXTRA_ID, id)
            .putExtra(EXTRA_TITLE, title)
        return PendingIntent.getBroadcast(app, 0, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
    }

    private fun dailyIntent(action: String): PendingIntent =
        PendingIntent.getBroadcast(
            app,
            0,
            Intent(app, ReminderReceiver::class.java).setAction(action),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

    // ---- what the alarms show ----

    internal fun showTask(id: String, title: String) {
        // Still open? It may have been ticked off on another device since.
        val task = runCatching { app.store.taskById(id) }.getOrNull()?.takeIf { it.completedAt == null } ?: return
        val time = task.time?.let { "%d:%02d".format(it.toInt() / 60, it.toInt() % 60) }
        val tags = task.tags.joinToString(" ") { "#$it" }.ifEmpty { null }
        notify(
            id.hashCode(),
            NotificationCompat.Builder(app, CHANNEL_TASKS)
                .setSmallIcon(R.drawable.ic_task_alt)
                .setContentTitle(title)
                .setContentText(listOfNotNull(time, tags).joinToString(" · "))
                .setCategory(NotificationCompat.CATEGORY_REMINDER)
                .setPriority(NotificationCompat.PRIORITY_HIGH)
                .setAutoCancel(true)
                .setContentIntent(openTask(id))
                .apply { if (task.link == null) addAction(0, "Done", actionIntent(ACTION_DONE, id)) }
                .addAction(0, "In 15 min", actionIntent(ACTION_SNOOZE, id, title))
                .addAction(0, "Tomorrow", actionIntent(ACTION_TOMORROW, id))
                .build(),
        )
    }

    internal fun showDigest() {
        val today = LocalDate.now().toString()
        val due = runCatching { app.store.viewOutline(TODAY_ID, today) }.getOrNull()?.open.orEmpty()
            .filter { it.depth == 0u }.map { it.task }
        if (due.isNotEmpty()) {
            val overdue = due.count { (it.start ?: today) < today || (it.deadline ?: today) < today }
            notify(
                NOTIFICATION_DIGEST,
                NotificationCompat.Builder(app, CHANNEL_DIGEST)
                    .setSmallIcon(R.drawable.ic_today)
                    .setContentTitle(if (due.size == 1) "1 task today" else "${due.size} tasks today")
                    .setContentText(due.joinToString(", ") { it.title })
                    .setStyle(NotificationCompat.InboxStyle().also { style -> due.take(6).forEach { style.addLine(it.title) } }
                        .setSummaryText(if (overdue > 0) "$overdue from earlier days" else null))
                    .setAutoCancel(true)
                    .setContentIntent(openApp())
                    .build(),
            )
        }
        reschedule()
    }

    internal fun showHabits() {
        val left = habits()
            .filter { it.due && !it.done }
        if (left.isNotEmpty()) {
            notify(
                NOTIFICATION_HABITS,
                NotificationCompat.Builder(app, CHANNEL_DIGEST)
                    .setSmallIcon(R.drawable.ic_repeat)
                    .setContentTitle(if (left.size == 1) "1 habit left today" else "${left.size} habits left today")
                    .setContentText(left.joinToString(", ") { it.habit.title })
                    .setAutoCancel(true)
                    .setContentIntent(openApp(tab = Tab.Habits.name))
                    .build(),
            )
        }
        reschedule()
    }

    /** A habit's own time came: a reminder, if it's still to do today. */
    internal fun showHabit(id: String) {
        val summary = habits().firstOrNull { it.habit.id == id }
        if (summary != null && summary.wantsReminder && _settings.value.habitTimes) {
            val habit = summary.habit
            val rule = habit.timed
            notify(
                habitNotification(id),
                NotificationCompat.Builder(app, CHANNEL_TASKS)
                    .setSmallIcon(R.drawable.ic_repeat)
                    .setContentTitle(habit.title)
                    .setContentText(
                        when {
                            rule != null -> timedGoalText(rule, habit.goal)
                            habit.isDaily && habit.goal == 1u -> null
                            else -> "${summary.progress} of ${habit.goal} ${if (habit.isDaily) "today" else "this ${periodName(habit.period)}"}"
                        },
                    )
                    .setCategory(NotificationCompat.CATEGORY_REMINDER)
                    .setPriority(NotificationCompat.PRIORITY_HIGH)
                    .setAutoCancel(true)
                    .setContentIntent(openApp(tab = Tab.Habits.name))
                    .addAction(0, if (rule != null) switchLabel(rule, on = false) else "Check in", habitIntent(ACTION_CHECK_IN, id))
                    .build(),
            )
        }
        reschedule()
    }

    /** From a habit's reminder: a check-in, or a timed habit switched on. */
    internal fun checkIn(id: String) {
        NotificationManagerCompat.from(app).cancel(habitNotification(id))
        // Done or taken away since, maybe on another device: a late tap changes nothing.
        val summary = habits().firstOrNull { it.habit.id == id && it.wantsReminder } ?: return
        try {
            if (summary.habit.isTimed) {
                val now = nowMs()
                app.store.setHabitState(id, true, now, null, now)
                app.timedAlerts.refresh()
            } else {
                app.store.logHabit(id, LocalDate.now().toString(), 1)
            }
        } catch (_: NotException) {
            // Gone already: nothing to do.
        }
    }

    /** "Tomorrow" on a task's notification: its start date moves to tomorrow, time kept. */
    internal fun putOff(id: String) {
        NotificationManagerCompat.from(app).cancel(id.hashCode())
        runCatching {
            app.store.snooze(listOf(id), dev.lysen.not.core.Snooze.TOMORROW, LocalDate.now().toString(), nowMinute())
        }
    }

    internal fun complete(id: String) {
        NotificationManagerCompat.from(app).cancel(id.hashCode())
        try {
            app.store.setCompleted(id, true, LocalDate.now().toString())
        } catch (_: NotException) {
            // Gone already, or linked to an issue since: nothing to do.
        }
    }

    internal fun snooze(id: String, title: String) {
        NotificationManagerCompat.from(app).cancel(id.hashCode())
        val intent = PendingIntent.getBroadcast(
            app,
            1,
            Intent(app, ReminderReceiver::class.java)
                .setAction(ACTION_SNOOZED)
                .setData(android.net.Uri.parse("not://snooze/$id"))
                .putExtra(EXTRA_ID, id)
                .putExtra(EXTRA_TITLE, title),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        setAlarm(LocalDateTime.now().plusMinutes(15), intent)
    }

    private fun actionIntent(action: String, id: String, title: String? = null): PendingIntent =
        PendingIntent.getBroadcast(
            app,
            0,
            Intent(app, ReminderReceiver::class.java)
                .setAction(action)
                .setData(android.net.Uri.parse("not://$action/$id"))
                .putExtra(EXTRA_ID, id)
                .putExtra(EXTRA_TITLE, title),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

    /** What tapping a task's notification does: opens that task. Each task has its own (by the data). */
    internal fun openTask(id: String): PendingIntent =
        PendingIntent.getActivity(
            app,
            0,
            MainActivity.openTask(app, id).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

    private fun openApp(tab: String? = null): PendingIntent =
        PendingIntent.getActivity(
            app,
            tab.hashCode(),
            Intent(app, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
                .apply {
                    if (tab != null) putExtra(MainActivity.EXTRA_TAB, tab)
                },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

    private fun notify(id: Int, notification: android.app.Notification) {
        if (canNotify) NotificationManagerCompat.from(app).notify(id, notification)
    }

    private fun load() = ReminderSettings(
        tasks = prefs.getBoolean(KEY_TASKS, true),
        digest = prefs.getBoolean(KEY_DIGEST, true),
        digestAt = prefs.getInt(KEY_DIGEST_AT, 9 * 60),
        habits = prefs.getBoolean(KEY_HABITS, true),
        habitsAt = prefs.getInt(KEY_HABITS_AT, 20 * 60),
        habitTimes = prefs.getBoolean(KEY_HABIT_TIMES, true),
    )

    companion object {
        const val CHANNEL_TASKS = "task_reminders"
        const val CHANNEL_DIGEST = "daily_summaries"
        private const val NOTIFICATION_DIGEST = 2001
        private const val NOTIFICATION_HABITS = 2002

        internal const val ACTION_TASK = "dev.lysen.not.REMIND_TASK"
        internal const val ACTION_DIGEST = "dev.lysen.not.REMIND_DIGEST"
        internal const val ACTION_HABITS = "dev.lysen.not.REMIND_HABITS"
        internal const val ACTION_HABIT = "dev.lysen.not.REMIND_HABIT"
        internal const val ACTION_CHECK_IN = "dev.lysen.not.REMIND_CHECK_IN"
        internal const val ACTION_DONE = "dev.lysen.not.REMIND_DONE"
        internal const val ACTION_SNOOZE = "dev.lysen.not.REMIND_SNOOZE"
        internal const val ACTION_SNOOZED = "dev.lysen.not.REMIND_SNOOZED"
        internal const val ACTION_TOMORROW = "dev.lysen.not.REMIND_TOMORROW"
        internal const val EXTRA_ID = "id"
        internal const val EXTRA_TITLE = "title"

        private const val KEY_SCHEDULED = "scheduled"
        private const val KEY_TASKS = "tasks"
        private const val KEY_DIGEST = "digest"
        private const val KEY_DIGEST_AT = "digest_at"
        private const val KEY_HABITS = "habits"
        private const val KEY_HABITS_AT = "habits_at"
        private const val KEY_HABIT_TIMES = "habit_times"
        private const val KEY_HABITS_SCHEDULED = "habits_scheduled"

        /** The next [minutes]-after-midnight from [now], today or tomorrow. */
        fun next(now: LocalDateTime, minutes: Int): LocalDateTime {
            val today = now.toLocalDate().atTime(LocalTime.of(minutes / 60, minutes % 60))
            return if (today.isAfter(now)) today else today.plusDays(1)
        }
    }
}

private fun TaskItem.dueAt(): LocalDateTime? {
    val day = start?.let { runCatching { LocalDate.parse(it) }.getOrNull() } ?: return null
    val minutes = time?.toInt() ?: return null
    return day.atTime(minutes / 60, minutes % 60)
}

/** Alarms from [Reminders], their notification buttons, and the clock events that move them. */
class ReminderReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val reminders = (context.applicationContext as NotApp).reminders
        val id = intent.getStringExtra(Reminders.EXTRA_ID)
        val title = intent.getStringExtra(Reminders.EXTRA_TITLE).orEmpty()
        when (intent.action) {
            Reminders.ACTION_TASK, Reminders.ACTION_SNOOZED -> if (id != null) reminders.showTask(id, title)
            Reminders.ACTION_DIGEST -> reminders.showDigest()
            Reminders.ACTION_HABITS -> reminders.showHabits()
            Reminders.ACTION_HABIT -> if (id != null) reminders.showHabit(id)
            Reminders.ACTION_CHECK_IN -> if (id != null) reminders.checkIn(id)
            Reminders.ACTION_DONE -> if (id != null) reminders.complete(id)
            Reminders.ACTION_SNOOZE -> if (id != null) reminders.snooze(id, title)
            Reminders.ACTION_TOMORROW -> if (id != null) reminders.putOff(id)
            // Boot, clock or time zone change, app update: alarms were cleared or are off.
            else -> reminders.reschedule()
        }
    }
}
