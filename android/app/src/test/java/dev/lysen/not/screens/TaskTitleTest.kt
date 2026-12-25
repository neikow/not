package dev.lysen.not.screens

import androidx.compose.foundation.layout.Column
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.height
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
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.Text
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** A task's title that wraps is one tight block, and one that doesn't sits as before. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = TestApp::class, qualifiers = "w411dp-h891dp-420dpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class TaskTitleTest {
    @get:Rule val compose = createComposeRule()

    private val app get() = ApplicationProvider.getApplicationContext<NotApp>()
    private val long = "Ask the landlord about the leaking tap in the kitchen and the broken window handle upstairs"

    private fun linePitch(text: String): Float {
        val layouts = mutableListOf<TextLayoutResult>()
        compose.onNodeWithText(text, useUnmergedTree = true).fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action!!(layouts)
        val layout = layouts.first()
        assertTrue("it wraps", layout.lineCount > 1)
        return (layout.getLineBaseline(1) - layout.getLineBaseline(0)) / layout.layoutInput.density.density
    }

    @Test
    fun aWrappedTitleIsTightInTheListAndAsASubtask() {
        FirstRun.done(app)
        app.store.addTask(INBOX_ID, long, today())
        val parent = app.store.addTask(INBOX_ID, "Flat", today())
        val subtask = "$long too"
        app.store.addTask(parent, subtask, today())
        val tasks = TasksViewModel(app)
        compose.setContent { NotTheme { NotAppUi(tasks, HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(Tab.Tasks), onTabShown = {}) } }
        compose.waitUntil(5_000) { compose.onAllNodesWithText(long).fetchSemanticsNodes().isNotEmpty() }
        assertEquals(20f, linePitch(long), 0.6f)

        tasks.collapse(parent, true)
        tasks.openTask(parent)
        compose.waitUntil(5_000) { compose.onAllNodesWithText("Add subtask").fetchSemanticsNodes().isNotEmpty() }
        compose.waitForIdle()
        assertEquals(20f, linePitch(subtask), 0.6f)
        // Renaming it moves nothing.
        val height = compose.onNodeWithText(subtask).getUnclippedBoundsInRoot().height
        compose.onNodeWithText(subtask).performClick()
        compose.waitForIdle()
        val field = compose.onNode(hasSetTextAction() and hasText(subtask)).getUnclippedBoundsInRoot().height
        assertEquals(height.value, field.value, 0.6f)
    }

    @Test
    fun aTitleOnOneLineIsAsTallAsBefore() {
        compose.setContent {
            NotTheme {
                Column {
                    Text("before", style = Not.type.body)
                    Text("now", style = Not.type.taskTitle)
                }
            }
        }
        val (before, now) = listOf("before", "now").map { compose.onNodeWithText(it).getUnclippedBoundsInRoot().height.value }
        assertEquals(before, now, 0.6f)
    }
}
