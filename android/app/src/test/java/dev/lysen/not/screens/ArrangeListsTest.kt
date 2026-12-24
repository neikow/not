package dev.lysen.not.screens

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.test.core.app.ApplicationProvider
import dev.lysen.not.FirstRun
import dev.lysen.not.HabitsViewModel
import dev.lysen.not.INBOX_ID
import dev.lysen.not.NotApp
import dev.lysen.not.NotAppUi
import dev.lysen.not.NotTheme
import dev.lysen.not.NotesViewModel
import dev.lysen.not.SOMEDAY_ID
import dev.lysen.not.TODAY_ID
import dev.lysen.not.Tab
import dev.lysen.not.TasksViewModel
import dev.lysen.not.WorkoutsViewModel
import dev.lysen.not.homeList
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

/** Edit lists: moving and hiding them, built-in ones included. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = TestApp::class, qualifiers = "w411dp-h891dp")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ArrangeListsTest {
    @get:Rule val compose = createComposeRule()

    private val app get() = ApplicationProvider.getApplicationContext<NotApp>()
    private val store get() = app.store

    private fun titles() = store.views(today()).map { it.title }
    private fun hidden() = store.views(today()).filter { it.hidden }.map { it.title }
    private fun shows(text: String) = compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()

    private fun openEditLists(): TasksViewModel {
        FirstRun.done(app)
        val tasks = TasksViewModel(app)
        compose.setContent { NotTheme { NotAppUi(tasks, HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(Tab.Tasks), onTabShown = {}) } }
        compose.onNode(hasClickLabel("Switch list")).performClick()
        compose.onNodeWithContentDescription("Edit lists").performClick()
        compose.waitUntil(5_000) { shows("Edit lists") }
        return tasks
    }

    private fun act(list: String, action: String) {
        val node = compose.onNodeWithText(list).performScrollTo().fetchSemanticsNode()
        compose.runOnUiThread { node.config[SemanticsActions.CustomActions].single { it.label == action }.action() }
        compose.waitForIdle()
    }

    @Test
    fun aHiddenListLeavesTheSheetAndTheSwipesButStillOpens() {
        val tasks = openEditLists()
        compose.onNodeWithText("Someday").performClick()
        compose.waitUntil(5_000) { hidden() == listOf("Someday") }
        compose.waitUntil(5_000) { tasks.state.value.shownViews.none { it.id == SOMEDAY_ID } }
        compose.onNodeWithContentDescription("Back to lists").performClick()
        compose.waitUntil(5_000) { shows("Upcoming") }
        assertTrue(!shows("Someday"))
        tasks.select(SOMEDAY_ID)
        compose.waitForIdle()
        assertEquals("Someday", tasks.state.value.title)
    }

    @Test
    fun aListIsMovedByHoldingItOrWithAScreenReader() {
        store.createView("Work", "#work")
        openEditLists()
        // Held without moving: neither moved nor hidden.
        compose.onNodeWithText("Today").performTouchInput { longClick() }
        compose.waitForIdle()
        assertEquals(emptyList<String>(), hidden())

        // The first is the title of the page behind.
        compose.onAllNodesWithText("Inbox").onLast().performTouchInput {
            down(center)
            advanceEventTime(viewConfiguration.longPressTimeoutMillis + 100)
            repeat(12) { moveBy(androidx.compose.ui.geometry.Offset(0f, height / 6f)) }
            up()
        }
        compose.waitUntil(5_000) { titles().first() == "Today" }
        val at = titles().indexOf("Inbox")
        assertTrue("dragged down: ${titles()}", at in 1..3)
        assertEquals("only it moved", listOf("Today", "Upcoming", "Someday", "All tasks", "Work"), titles() - "Inbox")
        assertEquals(emptyList<String>(), hidden())

        act("Work", "Move up")
        compose.waitUntil(5_000) { titles().takeLast(2) == listOf("Work", "All tasks") }
        act("Work", "Move down")
        compose.waitUntil(5_000) { titles().last() == "Work" }
    }

    @Test
    fun withEveryListHiddenTheyCanBeBroughtBack() {
        store.views(today()).forEach { store.setViewHidden(it.id, true) }
        openEditLists()
        compose.onNodeWithText("Today").performClick()
        compose.waitUntil(5_000) { "Today" !in hidden() }
    }

    @Test
    fun aGoneListLeadsToOneThatShows() {
        assertEquals(INBOX_ID, homeList(store.views(today())))
        store.setViewHidden(INBOX_ID, true)
        assertEquals(TODAY_ID, homeList(store.views(today())))
        store.views(today()).forEach { store.setViewHidden(it.id, true) }
        assertEquals(INBOX_ID, homeList(store.views(today())))
    }
}
