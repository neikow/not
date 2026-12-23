package dev.lysen.not.screens

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeLeft
import androidx.compose.ui.test.swipeRight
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
import dev.lysen.not.habitsNow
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

/** Swipes mean the same in every list, and what holding offers can be reached by a button. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = TestApp::class, qualifiers = "w411dp-h891dp")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class GesturesTest {
    @get:Rule val compose = createComposeRule()

    private val app get() = ApplicationProvider.getApplicationContext<NotApp>()
    private val store get() = app.store
    private val tasks by lazy { TasksViewModel(app).also { it.select(INBOX_ID) } }
    private val notes by lazy { NotesViewModel(app) }

    private fun showApp(tab: Tab) {
        FirstRun.done(app)
        compose.setContent { NotTheme { NotAppUi(tasks, HabitsViewModel(app), notes, WorkoutsViewModel(app), MutableStateFlow(tab), onTabShown = {}) } }
        compose.waitForIdle()
    }

    private fun shown(text: String) = compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()

    @Test
    fun aHabitIsCheckedInBySwipingRightAndLeftDoesNothing() {
        val id = store.createHabit("Water", 3u, everyDay())
        fun count() = store.habitsNow(today()).first { it.habit.id == id }.count
        showApp(Tab.Habits)
        compose.onNodeWithText("Water").performTouchInput { swipeRight(startX = 0f, endX = 700f) }
        compose.waitUntil(5_000) { count() == 1u }
        compose.onNodeWithText("Water").performTouchInput { swipeLeft(startX = 700f, endX = 0f) }
        compose.waitForIdle()
        assertEquals(1u, count())
        val row = compose.onNode(SemanticsMatcher.keyIsDefined(SemanticsActions.CustomActions) and hasText("Water")).fetchSemanticsNode()
        assertEquals(listOf("Check in"), row.config[SemanticsActions.CustomActions].map { it.label })
    }

    /** Swipes the row right past the threshold: it's still on its way back a moment later, then home. */
    private fun assertSlidesBack(title: String) {
        fun left() = compose.onNodeWithText(title, useUnmergedTree = true).fetchSemanticsNode().boundsInRoot.left
        val home = left()
        compose.mainClock.autoAdvance = false
        compose.onNodeWithText(title).performTouchInput { swipeRight(startX = 0f, endX = 300f) }
        compose.mainClock.advanceTimeBy(64)
        val first = left()
        compose.mainClock.advanceTimeBy(64)
        val later = left()
        assertTrue("$title jumped back: $home, then $first, $later", first > later && later > home)
        compose.mainClock.autoAdvance = true
        compose.waitForIdle()
        assertEquals(home, left(), 1f)
    }

    @Test
    fun aRowThatStaysSlidesBackAfterItsSwipe() {
        val habit = store.createHabit("Water", 3u, everyDay())
        val trip = store.addTask(INBOX_ID, "Trip", today())
        val tickets = store.addTask(trip, "Tickets", today())
        val tab = MutableStateFlow(Tab.Tasks)
        FirstRun.done(app)
        compose.setContent { NotTheme { NotAppUi(tasks, HabitsViewModel(app), notes, WorkoutsViewModel(app), tab, onTabShown = {}) } }
        compose.waitUntil(5_000) { shown("Tickets") }
        assertSlidesBack("Tickets")
        compose.waitUntil(5_000) { store.subtasks(trip).single { it.id == tickets }.completedAt != null }
        tab.value = Tab.Habits
        compose.waitUntil(5_000) { shown("Water") }
        compose.waitForIdle()
        assertSlidesBack("Water")
        compose.waitUntil(5_000) { store.habitsNow(today()).first { it.habit.id == habit }.count == 1u }
    }

    @Test
    fun aSubtasksOptionsHaveAButton() {
        val id = store.addTask(INBOX_ID, "Trip", today())
        for (title in listOf("Tickets", "Hotel")) store.addTask(id, title, today())
        showApp(Tab.Tasks)
        tasks.openTask(id)
        compose.waitUntil(5_000) { shown("Add subtask") }
        compose.onNodeWithContentDescription("Options for Hotel").performScrollTo().performClick()
        compose.onNodeWithText("Move up").performClick()
        compose.waitUntil(5_000) { store.subtasks(id).map { it.title } == listOf("Hotel", "Tickets") }
    }

    @Test
    fun theShownFoldersChipOpensItsOptions() {
        val folder = store.createFolder(null, "Recipes")
        showApp(Tab.Notes)
        compose.onNodeWithText("Recipes").performClick()
        compose.waitUntil(5_000) { notes.state.value.folderId == folder }
        compose.onNodeWithContentDescription("Folder options", useUnmergedTree = true).performClick()
        compose.waitUntil(5_000) { shown("Rename folder") && shown("Delete folder") }
    }

    @Test
    fun aSetsNumbersHaveItsOptions() {
        val id = store.createWorkout(today(), "Legs")
        store.addExercise(id, "Squat", "60kg x 5")
        val workouts = WorkoutsViewModel(app)
        FirstRun.done(app)
        compose.setContent { NotTheme { NotAppUi(tasks, HabitsViewModel(app), notes, workouts, MutableStateFlow(Tab.Workouts), onTabShown = {}) } }
        workouts.open(id)
        compose.waitUntil(5_000) { shown("60 kg") }
        compose.onNodeWithText("60 kg").performScrollTo().performClick()
        compose.onNodeWithContentDescription("Set options").performScrollTo().performClick()
        compose.onNodeWithText("Duplicate").performClick()
        compose.waitUntil(5_000) { store.workout(id).exercises.single().sets == "60kg x 5\n60kg x 5" }
    }

    @Test
    fun settingsListTheGestures() {
        showApp(Tab.Tasks)
        compose.onNodeWithContentDescription("Settings").performClick()
        compose.waitUntil(5_000) { shown("Gestures") }
        compose.onNodeWithText("Gestures").performScrollTo().performClick()
        compose.waitUntil(5_000) { shown("Swipe right") }
        assertTrue(shown("Hold a tab"))
    }
}
