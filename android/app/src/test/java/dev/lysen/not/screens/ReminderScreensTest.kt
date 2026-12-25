package dev.lysen.not.screens

import android.Manifest
import android.content.Intent
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.core.app.ActivityScenario
import androidx.test.core.app.ApplicationProvider
import dev.lysen.not.FirstRun
import dev.lysen.not.INBOX_ID
import dev.lysen.not.MainActivity
import dev.lysen.not.NotApp
import dev.lysen.not.today
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Where a reminder leads, and allowing them, in the app as the system starts it. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = TestApp::class, qualifiers = "w411dp-h891dp")
class ReminderScreensTest {
    @get:Rule val compose = createEmptyComposeRule()

    private val app get() = ApplicationProvider.getApplicationContext<NotApp>()

    private fun ComposeTestRule.waitForText(text: String) =
        waitUntil(5_000) {
            shadowOf(android.os.Looper.getMainLooper()).idle()
            onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()
        }

    @Test
    fun aTasksReminderOpensThatTask() {
        FirstRun.done(app)
        val id = app.store.addTask(INBOX_ID, "Call the dentist", today())
        app.store.addTask(INBOX_ID, "Something else", today())
        ActivityScenario.launch<MainActivity>(MainActivity.openTask(app, id)).use {
            // Only a task's sheet has this; Today, behind it, has neither task.
            compose.waitForText("Add subtask")
            compose.onNodeWithText("Call the dentist").assertExists()
        }
    }

    @Test
    fun notificationsSwitchedOffInTheSystemLeadToItsSettings() {
        // Granted, but switched off for the app: there is no permission left to ask for.
        shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        shadowOf(app.getSystemService(android.app.NotificationManager::class.java)).setNotificationsEnabled(false)
        FirstRun.done(app)
        ActivityScenario.launch<MainActivity>(Intent(app, MainActivity::class.java)).use {
            compose.onNodeWithContentDescription("Settings").performClick()
            compose.waitForText("Reminders")
            compose.onNodeWithText("Reminders").performClick()
            compose.waitForText("Allow notifications")
            compose.onNodeWithText("Allow notifications").performClick()
            compose.waitForIdle()
            val opened = generateSequence { shadowOf(app).nextStartedActivity }.map { it.action }.toList()
            assertTrue("$opened", android.provider.Settings.ACTION_APP_NOTIFICATION_SETTINGS in opened)
        }
    }
}
