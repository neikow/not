package dev.lysen.not.screens

import android.app.NotificationManager
import android.content.Intent
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeRight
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
import dev.lysen.not.today
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Tasks that follow GitHub issues. Only a server makes them, so they come from a backup of a store that
 * followed three issues of octocat/hello: #12 "Fix the crash" and #14 "Write the docs" open, #9 "Old bug" closed.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = TestApp::class, qualifiers = "w411dp-h891dp")
class LinkedTaskTest {
    @get:Rule val compose = createComposeRule()

    private val app get() = ApplicationProvider.getApplicationContext<NotApp>()
    private val store get() = app.store

    @Before
    fun linkedTasks() {
        val file = java.io.File(app.cacheDir, "linked-tasks.backup")
        checkNotNull(javaClass.getResourceAsStream("/linked-tasks.backup")).use { from -> file.outputStream().use { from.copyTo(it) } }
        store.restoreBackup(file.path)
    }

    private fun showApp(list: String = "#github"): TasksViewModel {
        FirstRun.done(app)
        val tasks = TasksViewModel(app).also { it.select(list) }
        compose.setContent {
            NotTheme { NotAppUi(tasks, HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(Tab.Tasks), onTabShown = {}) }
        }
        compose.waitForIdle()
        return tasks
    }

    private fun shows(text: String) = compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()
    private fun waitFor(text: String) = compose.waitUntil(5_000) { shows(text) }
    private fun task(title: String) = store.searchTasks(title, 1u).single()

    @Test
    fun anOpenIssueCantBeTickedUntilItsUnlinked() {
        showApp()
        waitFor("Fix the crash")
        // Swiping doesn't complete it either.
        compose.onNodeWithText("Fix the crash").performTouchInput { swipeRight() }
        compose.waitForIdle()
        assertNull(task("Fix the crash").completedAt)

        compose.onNodeWithContentDescription("Closes on GitHub: Fix the crash").performClick()
        waitFor("octocat/hello#12")
        assertTrue(shows("Closes on GitHub"))
        compose.onNodeWithText("octocat/hello#12").performClick()
        compose.waitForIdle()
        val opened = generateSequence { shadowOf(app).nextStartedActivity }.first { it.action == Intent.ACTION_VIEW }
        assertEquals("https://github.com/octocat/hello/issues/12", opened.dataString)

        compose.onNodeWithContentDescription("Closes on GitHub: Fix the crash").performClick()
        waitFor("Unlink")
        compose.onNodeWithText("Unlink").performClick()
        waitFor("Undo")
        assertNull(task("Fix the crash").link)
        compose.onNodeWithText("Undo").performClick()
        compose.waitUntil(5_000) { task("Fix the crash").link != null }

        compose.onNodeWithContentDescription("Closes on GitHub: Fix the crash").performClick()
        waitFor("Unlink")
        compose.onNodeWithText("Unlink").performClick()
        compose.waitUntil(5_000) { task("Fix the crash").link == null }
        compose.waitForIdle()
        // A normal task now, with a check.
        compose.onNodeWithContentDescription("Fix the crash").performClick()
        compose.waitUntil(5_000) { task("Fix the crash").completedAt != null }
    }

    @Test
    fun aPillSaysIssueInPlaceOfTheTag() {
        store.setTags(task("Fix the crash").id, listOf("github", "issue", "hello"))
        showApp()
        waitFor("Fix the crash")
        compose.onNodeWithText("issue").assertIsDisplayed()
        assertTrue("the rest of the tags stay", shows("#hello"))
        assertTrue("on that task only", compose.onAllNodesWithText("issue", substring = true).fetchSemanticsNodes().size == 1)
    }

    @Test
    fun itsTitleIsGitHubsButTheRestIsYours() {
        val tasks = showApp()
        val docs = task("Write the docs")
        store.addTask(docs.id, "Outline", today())
        tasks.openTask(docs.id)
        waitFor("Add subtask")
        compose.waitForIdle()
        val editable = compose.onAllNodes(hasSetTextAction()).fetchSemanticsNodes().map { it.config.getOrNull(SemanticsProperties.EditableText)?.text }
        assertTrue("the title isn't a field: $editable", "Write the docs" !in editable)
        compose.onNode(hasSetTextAction() and hasText("Add subtask")).performTextInput("Examples")
        tasks.setSchedule(docs.id, "every week")
        assertNull("it can't repeat", task("Write the docs").repeat)
        tasks.setSchedule(docs.id, "tomorrow")
        assertNotNull(task("Write the docs").start)
    }

    @Test
    fun aClosedOneIsCheckedAndSaysWhere() {
        // The backup's was closed on a fixed day, and only a list that names "done" shows it after 24 hours.
        showApp(store.createView("Closed", "#github done"))
        waitFor("Completed")
        compose.onAllNodesWithText("Completed").onFirst().performClick()
        waitFor("Old bug")
        compose.onNodeWithContentDescription("Closed on GitHub: Old bug").performClick()
        waitFor("octocat/hello#9")
        assertTrue(shows("Unlink"))
        assertNotNull(task("Old bug").completedAt)
    }

    @Test
    fun itsReminderHasNoDone() {
        val manager = shadowOf(app.getSystemService(NotificationManager::class.java))
        shadowOf(app).grantPermissions(android.Manifest.permission.POST_NOTIFICATIONS)
        val linked = task("Fix the crash")
        val other = store.addTask(dev.lysen.not.INBOX_ID, "Call the bank", today())
        app.reminders.showTask(linked.id, linked.title)
        app.reminders.showTask(other, "Call the bank")
        fun actions(id: String) = manager.getNotification(id.hashCode()).actions.map { it.title.toString() }
        assertEquals(listOf("In 15 min", "Tomorrow"), actions(linked.id))
        assertEquals(listOf("Done", "In 15 min", "Tomorrow"), actions(other))
    }
}
