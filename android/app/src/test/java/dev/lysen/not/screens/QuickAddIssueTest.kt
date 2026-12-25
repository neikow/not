package dev.lysen.not.screens

import android.content.Intent
import android.os.SystemClock
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.test.core.app.ActivityScenario
import androidx.test.core.app.ApplicationProvider
import dev.lysen.not.FirstRun
import dev.lysen.not.HabitsViewModel
import dev.lysen.not.INBOX_ID
import dev.lysen.not.NotApp
import dev.lysen.not.NotAppUi
import dev.lysen.not.NotTheme
import dev.lysen.not.NotesViewModel
import dev.lysen.not.QuickAddActivity
import dev.lysen.not.Tab
import dev.lysen.not.TasksViewModel
import dev.lysen.not.WorkoutsViewModel
import dev.lysen.not.core.TaskItem
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** `@owner/repo` in quick add opens an issue: in public acme/app after a second press, in private acme/secret at once. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = TestApp::class, qualifiers = "w411dp-h891dp")
class QuickAddIssueTest {
    @get:Rule val compose = createComposeRule()

    private val app get() = ApplicationProvider.getApplicationContext<NotApp>()
    private val store get() = app.store
    private val warning = "Public: anyone can read this"

    @Before
    fun repositories() {
        val file = java.io.File(app.cacheDir, "installed-repositories.backup")
        checkNotNull(javaClass.getResourceAsStream("/installed-repositories.backup")).use { from -> file.outputStream().use { from.copyTo(it) } }
        store.restoreBackup(file.path)
        FirstRun.done(app)
    }

    private fun shows(text: String) = compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()
    private fun waitFor(text: String) = compose.waitUntil(5_000) { shows(text) }
    private fun task(title: String): TaskItem? = store.searchTasks(title, 1u).singleOrNull()

    /** After the time in which a double tap counts as one. */
    private fun later() = SystemClock.setCurrentTimeMillis(SystemClock.uptimeMillis() + 1_000)

    private fun compose(list: String = INBOX_ID) {
        val tasks = TasksViewModel(app).also { it.select(list) }
        compose.setContent {
            NotTheme { NotAppUi(tasks, HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(Tab.Tasks), onTabShown = {}) }
        }
        compose.waitForIdle()
        compose.onNodeWithContentDescription("New task").performClick()
        compose.waitForIdle()
    }

    private val field get() = compose.onNode(hasSetTextAction())
    private fun add() = compose.onNodeWithContentDescription("Add").performClick()

    @Test
    fun aPublicIssueTakesTwoPresses() {
        compose()
        field.performTextInput("Crash @acme/app")
        waitFor("acme/app")
        assertFalse(shows(warning))
        add()
        waitFor(warning)
        assertNull("only said so", task("Crash"))

        // Another title: from the start again.
        field.performTextReplacement("Crash at launch @acme/app")
        compose.waitUntil(5_000) { !shows("Publish") }
        field.performTextReplacement("Crash @acme/app")
        compose.waitForIdle()
        assertFalse("not by typing it back either", shows("Publish"))
        add()
        waitFor("Publish")
        compose.onNodeWithText("Publish").performClick()
        assertNull("a double tap is one press", task("Crash"))
        later()
        compose.onNodeWithText("Publish").performClick()
        waitFor("Issue waiting")
        val made = checkNotNull(task("Crash"))
        assertEquals("acme/app", made.repo)
        assertEquals("Issue waiting", made.issue?.label)
    }

    @Test
    fun aPrivateOneTakesOneAndARepeatingTaskNone() {
        compose()
        field.performTextInput("Leak @ACME/sec")
        // Finished by tapping it.
        waitFor("acme/secret")
        compose.onNodeWithText("acme/secret").performClick()
        compose.waitUntil(5_000) { compose.onAllNodesWithContentDescription("Keep “acme/secret” as text").fetchSemanticsNodes().isNotEmpty() }
        add()
        compose.waitUntil(5_000) { task("Leak") != null }
        assertEquals("Issue waiting", task("Leak")?.issue?.label)

        field.performTextInput("Backup daily @acme/secret")
        waitFor("No issue: the task repeats")
        add()
        compose.waitUntil(5_000) { task("Backup") != null }
        assertEquals("acme/secret", task("Backup")?.repo)
        assertNull(task("Backup")?.issue)
    }

    @Test
    fun aRepositoryListPutsItInUnlessItIsTakenOut() {
        compose(store.createView("App", "@acme/app"))
        waitFor("acme/app")
        field.performTextInput("Crash")
        add()
        waitFor(warning)
        assertNull(task("Crash"))

        field.performTextReplacement("Mine")
        compose.waitUntil(5_000) { !shows(warning) }
        compose.onNodeWithContentDescription("Take out of acme/app").performClick()
        compose.waitForIdle()
        add()
        compose.waitUntil(5_000) { task("Mine") != null }
        assertNull(task("Mine")?.repo)
        assertNull(task("Mine")?.issue)
    }

    @Test
    fun theDialogAsksToo() {
        ActivityScenario.launch<QuickAddActivity>(Intent(app, QuickAddActivity::class.java)).use {
            compose.waitForIdle()
            field.performTextInput("Crash @acme/app")
            compose.onNodeWithText("Add").performClick()
            waitFor(warning)
            assertNull(task("Crash"))
            later()
            compose.onNodeWithText("Publish").performClick()
            compose.waitUntil(5_000) { task("Crash") != null }
            assertTrue(task("Crash")?.issue != null)
        }
    }
}
