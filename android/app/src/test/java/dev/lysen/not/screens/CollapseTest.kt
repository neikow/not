package dev.lysen.not.screens

import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.test.core.app.ApplicationProvider
import dev.lysen.not.FirstRun
import dev.lysen.not.HabitsViewModel
import dev.lysen.not.INBOX_ID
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
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Hiding a task's subtasks in the list (ADR 0040). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = TestApp::class, qualifiers = "w411dp-h891dp")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class CollapseTest {
    @get:Rule val compose = createComposeRule()

    private val app get() = ApplicationProvider.getApplicationContext<NotApp>()
    private val store get() = app.store

    private fun shows(text: String) = compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()
    private fun waitFor(text: String) = compose.waitUntil(5_000) { shows(text) }

    @Test
    fun aTasksSubtasksHideAndStayHidden() {
        val trip = store.addTask(INBOX_ID, "Trip", today())
        store.addTask(trip, "Tickets", today())
        val milk = store.addTask(INBOX_ID, "Milk", today())
        val before = store.edits()
        FirstRun.done(app)
        val tasks = TasksViewModel(app).also { it.select(INBOX_ID) }
        compose.setContent {
            NotTheme { NotAppUi(tasks, HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(Tab.Tasks), onTabShown = {}) }
        }
        waitFor("Tickets")
        assertTrue("nothing to hide", compose.onAllNodesWithContentDescription("Hide subtasks of Milk").fetchSemanticsNodes().isEmpty())
        compose.onNodeWithContentDescription("Hide subtasks of Trip").performClick()
        compose.waitUntil(5_000) { !shows("Tickets") }
        assertTrue(shows("Trip") && shows("Milk"))
        assertEquals("on this device only", before, store.edits())
        // As after a restart.
        val again = TasksViewModel(app).also { it.select(INBOX_ID) }
        assertEquals(listOf("Milk", "Trip"), again.state.value.outline.open.map { it.task.title })

        // Moving a task under it shows them, or the task would seem gone.
        tasks.nest(store.taskById(milk), trip, null)
        waitFor("Tickets")
        assertTrue(shows("Milk"))
        compose.onNodeWithContentDescription("Hide subtasks of Trip").performClick()
        compose.waitUntil(5_000) { !shows("Milk") }
        compose.onNodeWithContentDescription("Show subtasks of Trip").performClick()
        waitFor("Milk")
    }
}
