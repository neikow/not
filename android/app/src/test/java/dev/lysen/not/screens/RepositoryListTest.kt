package dev.lysen.not.screens

import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.test.core.app.ApplicationProvider
import dev.lysen.not.FirstRun
import dev.lysen.not.HabitsViewModel
import dev.lysen.not.NotApp
import dev.lysen.not.NotAppUi
import dev.lysen.not.NotTheme
import dev.lysen.not.NotesViewModel
import dev.lysen.not.Tab
import dev.lysen.not.TasksViewModel
import dev.lysen.not.ViewDraft
import dev.lysen.not.ViewEditor
import dev.lysen.not.WorkoutsViewModel
import dev.lysen.not.today
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Smart lists of a GitHub repository. Only a server knows the repositories, so they come from a backup: acme/app with
 * the task "Plan the release", acme/site with the issue "Fix the footer", and "Buy milk" in neither.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = TestApp::class, qualifiers = "w411dp-h891dp")
class RepositoryListTest {
    @get:Rule val compose = createComposeRule()

    private val app get() = ApplicationProvider.getApplicationContext<NotApp>()
    private val store get() = app.store

    @Before
    fun repositories() {
        val file = java.io.File(app.cacheDir, "repositories.backup")
        checkNotNull(javaClass.getResourceAsStream("/repositories.backup")).use { from -> file.outputStream().use { from.copyTo(it) } }
        store.restoreBackup(file.path)
        FirstRun.done(app)
    }

    private fun shows(text: String) = compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()
    private fun waitFor(text: String) = compose.waitUntil(5_000) { shows(text) }
    private fun saved() = store.views(today()).filter { !it.builtIn }.map { it.query }

    private fun showEditor(draft: ViewDraft = ViewDraft()) {
        val tasks = TasksViewModel(app)
        compose.setContent { NotTheme { ViewEditor(draft, tasks.state.value, tasks, onDone = {}, onDismiss = {}) } }
        waitFor("Pick what it shows")
    }

    @Test
    fun aRepositoryIsPicked() {
        showEditor()
        compose.onNodeWithText("@acme/site").performScrollTo().performClick()
        // One at a time: a task is in one.
        compose.onNodeWithText("@acme/app").performScrollTo().performClick()
        waitFor("1 task now")
        compose.onNodeWithText("Create").performClick()
        compose.waitForIdle()
        assertEquals(listOf("@acme/app"), saved())
    }

    @Test
    fun aRepositoryIsCompletedWhileTyping() {
        showEditor()
        compose.onNodeWithText("Type a filter instead").performScrollTo().performClick()
        compose.onNode(hasSetTextAction() and hasText("Filter:", substring = true)).performTextInput("-#home @SI")
        waitFor("@acme/site")
        compose.onNodeWithText("@acme/site").performClick()
        waitFor("-#home @acme/site ")
        assertEquals(false, shows("@acme/site"))
        compose.onNodeWithText("Create").performClick()
        compose.waitForIdle()
        assertEquals(listOf("-#home @acme/site"), saved())
    }

    @Test
    fun aTaskIsTakenOutOfItsRepository() {
        val list = store.createView("App", "@acme/app")
        val tasks = TasksViewModel(app).also { it.select(list) }
        compose.setContent {
            NotTheme { NotAppUi(tasks, HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(Tab.Tasks), onTabShown = {}) }
        }
        waitFor("Plan the release")
        assertEquals(false, shows("Buy milk") || shows("Fix the footer"))
        compose.onNodeWithText("Plan the release").performClick()
        waitFor("acme/app")
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Take out of acme/app").performClick()
        compose.waitUntil(5_000) { !shows("acme/app") }
        assertNull(store.searchTasks("Plan the release", 1u).single().repo)
    }
}
