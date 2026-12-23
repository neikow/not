package dev.lysen.not.screens

import android.Manifest
import android.app.AlarmManager
import android.app.NotificationManager
import android.app.TimePickerDialog
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.core.app.ApplicationProvider
import dev.lysen.not.FirstRun
import dev.lysen.not.HabitsViewModel
import dev.lysen.not.NotApp
import dev.lysen.not.NotAppUi
import dev.lysen.not.NotTheme
import dev.lysen.not.NotesViewModel
import dev.lysen.not.Tab
import dev.lysen.not.TasksViewModel
import dev.lysen.not.WorkoutsViewModel
import dev.lysen.not.core.TimedRule
import dev.lysen.not.core.everyDay
import dev.lysen.not.habitsNow
import dev.lysen.not.today
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowDialog

/** A habit's own reminder, and putting it on hold. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = TestApp::class, qualifiers = "w411dp-h891dp")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class HabitHoldTest {
    @get:Rule val compose = createComposeRule()

    private val app get() = ApplicationProvider.getApplicationContext<NotApp>()
    private val store get() = app.store
    private val habits by lazy { HabitsViewModel(app) }

    private fun showApp() {
        FirstRun.done(app)
        compose.setContent {
            NotTheme { NotAppUi(TasksViewModel(app), habits, NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(Tab.Habits), onTabShown = {}) }
        }
        compose.waitForIdle()
    }

    private fun waitFor(text: String) = compose.waitUntil(5_000) { compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty() }

    private fun summary(id: String) = store.habitsNow(today()).first { it.habit.id == id }

    @Test
    fun aReminderTimeIsSetAndRemovedInTheHabit() {
        shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        val id = store.createHabit("Vitamins", 1u, everyDay())
        habits.open(id)
        showApp()
        compose.onNodeWithText("Set a time").performScrollTo().performClick()
        (ShadowDialog.getLatestDialog() as TimePickerDialog).run {
            updateTime(7, 5)
            onClick(this, android.content.DialogInterface.BUTTON_POSITIVE)
        }
        waitFor("7:05")
        assertEquals(425u, summary(id).habit.remindAt)
        compose.onNodeWithContentDescription("Remove the reminder").performScrollTo().performClick()
        waitFor("Set a time")
        assertNull(summary(id).habit.remindAt)
    }

    @Test
    fun aHabitOnHoldIsNotDueUntilTakenUpAgain() {
        val id = store.createHabit("Run", 1u, everyDay())
        store.createHabit("Read", 1u, everyDay())
        habits.open(id)
        showApp()
        compose.onNodeWithText("Put on hold").performScrollTo().performClick()
        waitFor("On hold")
        assertTrue(summary(id).onHold)
        assertEquals("only the other one is left", 1, habits.state.value.pending(System.currentTimeMillis()))
        assertEquals(listOf("Read", "Run"), habits.state.value.habits.map { it.habit.title })
        habits.open(id)
        waitFor("Take up again")
        compose.onNodeWithText("Take up again").performScrollTo().performClick()
        waitFor("“Run” taken up again")
        assertFalse(summary(id).onHold)
    }

    @Test
    fun aHabitsAlarmRemindsOnlyWhileItIsStillToDo() {
        shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        val id = store.createHabit("Vitamins", 1u, everyDay())
        store.setHabitReminder(id, 480u)
        val alarms = shadowOf(app.getSystemService(AlarmManager::class.java))
        fun alarmSet() = alarms.scheduledAlarms.any { shadowOf(it.operation).savedIntent.data.toString().endsWith("REMIND_HABIT/$id") }
        app.reminders.reschedule()
        assertTrue(alarmSet())

        val shown = shadowOf(app.getSystemService(NotificationManager::class.java))
        app.reminders.showHabit(id)
        assertEquals("Vitamins", shown.allNotifications.single().extras.getString("android.title"))
        app.reminders.checkIn(id)
        assertEquals(1u, summary(id).count)
        assertTrue(shown.allNotifications.isEmpty())
        // Tapped twice, or done elsewhere: one check-in, and nothing more to say.
        app.reminders.checkIn(id)
        app.reminders.showHabit(id)
        assertEquals(1u, summary(id).count)
        assertTrue(shown.allNotifications.isEmpty())

        store.holdHabit(id, today())
        app.reminders.reschedule()
        assertFalse(alarmSet())
    }

    @Test
    fun aTimedHabitIsSwitchedOnFromItsReminder() {
        val rule = TimedRule(atMostOff = false, usualOn = false, nudgeMinutes = 0u)
        val id = store.createTimedHabit("Read", 30u, everyDay(), rule)
        store.setHabitReminder(id, 480u)
        app.reminders.checkIn(id)
        assertTrue(summary(id).timed!!.on)
    }
}
