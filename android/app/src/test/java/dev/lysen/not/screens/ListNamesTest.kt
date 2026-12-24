package dev.lysen.not.screens

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.text.TextLayoutResult
import androidx.test.core.app.ApplicationProvider
import dev.lysen.not.ALL_TASKS_ID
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
import dev.lysen.not.UPCOMING_ID
import dev.lysen.not.WorkoutsViewModel
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** List names read in full, as the title and in the lists sheet, measured with Android's real text layout. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = TestApp::class, qualifiers = "w411dp-h891dp-420dpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ListNamesTest {
    @get:Rule val compose = createComposeRule()

    private val app get() = ApplicationProvider.getApplicationContext<NotApp>()
    private val long = "Groceries and errands for the weekend"

    private fun SemanticsNodeInteraction.assertWhole() {
        val layouts = mutableListOf<TextLayoutResult>()
        fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action!!(layouts)
        val text = layouts.first()
        assertFalse("“${text.layoutInput.text}” is cut off", (0 until text.lineCount).any(text::isLineEllipsized))
    }

    private fun checkNames() {
        FirstRun.done(app)
        val list = app.store.createView(long, "#errands")
        val tasks = TasksViewModel(app)
        compose.setContent { NotTheme { NotAppUi(tasks, HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(Tab.Tasks), onTabShown = {}) } }
        val names = listOf(INBOX_ID to "Inbox", TODAY_ID to "Today", UPCOMING_ID to "Upcoming", SOMEDAY_ID to "Someday", ALL_TASKS_ID to "All tasks", list to long)
        for ((id, name) in names) {
            tasks.select(id)
            compose.waitForIdle()
            compose.onAllNodesWithText(name, useUnmergedTree = true).onFirst().assertWhole()
        }
        compose.onNode(hasClickLabel("Switch list")).performClick()
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Edit lists").assertIsDisplayed()
        for ((_, name) in names) {
            // The last one is the sheet's, over the screen's title. Nothing else names a list.
            val shown = compose.onAllNodesWithText(name, useUnmergedTree = true)
            assertEquals(name, if (name == long) 2 else 1, shown.fetchSemanticsNodes().size)
            shown.onLast().assertWhole()
        }
    }

    @Test
    fun namesReadInFull() = checkNames()

    @Test
    @Config(qualifiers = "w360dp-h780dp-420dpi")
    fun namesReadInFullOnANarrowPhone() = checkNames()
}
