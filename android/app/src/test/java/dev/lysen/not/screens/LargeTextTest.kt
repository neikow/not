package dev.lysen.not.screens

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.collectAsState
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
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
import dev.lysen.not.core.TimedRule
import dev.lysen.not.nowMs
import dev.lysen.not.core.everyDay
import dev.lysen.not.ui.LargeTitleScreen
import dev.lysen.not.ui.LocalOpenSettings
import dev.lysen.not.ui.LocalSettingsAttention
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** With the system's text at 1.6 times its size, measured with Android's real text layout: nothing that matters is cut off. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = TestApp::class, qualifiers = "w411dp-h891dp")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LargeTextTest {
    @get:Rule val compose = createComposeRule()

    private val app get() = ApplicationProvider.getApplicationContext<NotApp>()

    private fun showApp(tab: Tab, workouts: WorkoutsViewModel = WorkoutsViewModel(app)) {
        FirstRun.done(app)
        compose.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale = 1.6f)) {
                NotTheme { NotAppUi(TasksViewModel(app), HabitsViewModel(app), NotesViewModel(app), workouts, MutableStateFlow(tab), onTabShown = {}) }
            }
        }
        compose.waitForIdle()
    }

    private fun SemanticsNodeInteraction.assertWhole(): SemanticsNodeInteraction {
        val layouts = mutableListOf<TextLayoutResult>()
        fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action!!(layouts)
        val text = layouts.first()
        // Not hasVisualOverflow: text rounded up to whole pixels counts as that too.
        assertFalse("“${text.layoutInput.text}” is cut off", (0 until text.lineCount).any(text::isLineEllipsized))
        return this
    }

    @Test
    fun tabsDaysAndTimedHabitsReadInFull() {
        val id = app.store.createTimedHabit("Wear retainer", 120u, everyDay(), TimedRule(atMostOff = true, usualOn = true, nudgeMinutes = 0u))
        val now = nowMs()
        app.store.setHabitState(id, true, now - 5 * 3_600_000, null, now)
        app.store.setHabitState(id, false, now - 31 * 60_000, null, now)
        showApp(Tab.Habits)
        for (tab in listOf("Tasks", "Notes", "Workouts")) compose.onNodeWithText(tab, useUnmergedTree = true).assertWhole()
        compose.onNodeWithText("Today", useUnmergedTree = true).assertWhole()
        compose.onNodeWithText("Paused", substring = true, useUnmergedTree = true).assertWhole()
    }

    @Test
    fun theRestPillLeavesRoomToAddAnExercise() {
        val workouts = WorkoutsViewModel(app)
        workouts.newWorkout()
        val id = workouts.state.value.open!!.id
        for (name in listOf("Bench Press", "Row", "Squat", "Deadlift", "Dips")) workouts.addExercise(id, name)
        showApp(Tab.Workouts, workouts)
        val add = hasText("Add exercise", substring = true)
        compose.onNode(hasScrollToNodeAction()).performScrollToNode(add)
        repeat(3) { compose.onNode(hasScrollToNodeAction()).fetchSemanticsNode().config[SemanticsActions.ScrollBy].action!!(0f, 2_000f); compose.waitForIdle() }
        val field = compose.onNode(add).fetchSemanticsNode().boundsInRoot
        val pill = compose.onNodeWithText("Rest 1:30").fetchSemanticsNode().boundsInRoot
        assertTrue("$field ends above $pill", field.bottom <= pill.top)
    }

    @Test
    fun theProfileFigureSaysWhenSettingsNeedsYou() {
        val attention = MutableStateFlow<String?>(null)
        compose.setContent {
            NotTheme {
                CompositionLocalProvider(LocalOpenSettings provides {}, LocalSettingsAttention provides attention.collectAsStateValue()) { LargeTitleScreen("Tasks") {} }
            }
        }
        compose.onNodeWithContentDescription("Settings").assertIsDisplayed()
        attention.value = "signed out of sync"
        compose.onNodeWithContentDescription("Settings, signed out of sync").assertIsDisplayed()
    }
}

@androidx.compose.runtime.Composable
private fun MutableStateFlow<String?>.collectAsStateValue(): String? = collectAsState().value
