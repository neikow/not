package dev.lysen.not.screens

import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.unit.Dp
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
import dev.lysen.not.core.everyDay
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

/** One search, from the same place on every tab, over everything. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = TestApp::class, qualifiers = "w411dp-h891dp")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class SearchScreenTest {
    @get:Rule val compose = createComposeRule()

    private val app get() = ApplicationProvider.getApplicationContext<NotApp>()
    private val store get() = app.store
    private val tasks by lazy { TasksViewModel(app) }
    private val habits by lazy { HabitsViewModel(app) }
    private val notes by lazy { NotesViewModel(app) }
    private val workouts by lazy { WorkoutsViewModel(app) }

    private fun showApp(tab: Tab) {
        FirstRun.done(app)
        compose.setContent { NotTheme { NotAppUi(tasks, habits, notes, workouts, MutableStateFlow(tab), onTabShown = {}) } }
        compose.waitForIdle()
    }

    private fun shown(text: String) = compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()

    private fun top(text: String): Dp = compose.onNodeWithText(text).getUnclippedBoundsInRoot().top

    @Test
    fun theSearchIsInTheSamePlaceOnEveryTab() {
        showApp(Tab.Tasks)
        val places = Tab.entries.map { tab ->
            compose.onNodeWithText(tab.label).performClick()
            compose.waitForIdle()
            compose.onNodeWithContentDescription("Search").getUnclippedBoundsInRoot()
        }
        assertEquals("$places", 1, places.distinct().size)
    }

    @Test
    fun everythingIsFoundWithTheTabsOwnKindFirst() {
        store.addTask(INBOX_ID, "Squat shoes", today())
        store.createHabit("Squat mobility", 1u, everyDay())
        val note = store.createNote(null, "Squat form\nKnees out")
        repeat(8) { store.createWorkout(today(), "Squat day $it") }
        showApp(Tab.Habits)
        compose.onNodeWithContentDescription("Search").performClick()
        compose.waitForIdle()
        compose.onNode(hasSetTextAction()).performTextInput("squat")
        compose.waitUntil(5_000) { shown("Squat mobility") }
        assertTrue("habits, then tasks, then notes", top("Squat mobility") < top("Squat shoes") && top("Squat shoes") < top("Squat form"))
        assertTrue(shown("Show all 8"))

        compose.onNode(hasSetTextAction()).performTextReplacement("nothing like it")
        compose.waitUntil(5_000) { shown("Nothing matches “nothing like it”") }

        compose.onNode(hasSetTextAction()).performTextReplacement("knees")
        compose.waitUntil(5_000) { shown("Squat form") }
        compose.onNodeWithText("Squat form").performClick()
        compose.waitUntil(5_000) { notes.state.value.openNoteId == note }
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Search").assertDoesNotExist()
    }

    @Test
    fun aFoundTaskOpensItsSheet() {
        val id = store.addTask(INBOX_ID, "Call the dentist", today())
        showApp(Tab.Workouts)
        compose.onNodeWithContentDescription("Search").performClick()
        compose.waitForIdle()
        compose.onNode(hasSetTextAction()).performTextInput("dentist")
        compose.waitUntil(5_000) { shown("Call the dentist") }
        compose.onNodeWithText("Call the dentist").performClick()
        compose.waitUntil(5_000) { shown("Add subtask") }
        assertEquals(id, tasks.state.value.openTask?.id)
    }
}
