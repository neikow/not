package dev.lysen.not.screens

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeRight
import androidx.compose.ui.text.TextLayoutResult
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
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.time.LocalDate
import java.time.format.DateTimeFormatter

/** Links that open, and check-ins corrected long after. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = TestApp::class, qualifiers = "w411dp-h891dp")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LinksAndPastDaysTest {
    @get:Rule val compose = createComposeRule()

    private val app get() = ApplicationProvider.getApplicationContext<NotApp>()
    private val store get() = app.store
    private val tasks by lazy { TasksViewModel(app).also { it.select(INBOX_ID) } }
    private val habits by lazy { HabitsViewModel(app) }
    private val notes by lazy { NotesViewModel(app) }

    private fun showApp(tab: Tab) {
        FirstRun.done(app)
        compose.setContent { NotTheme { NotAppUi(tasks, habits, notes, WorkoutsViewModel(app), MutableStateFlow(tab), onTabShown = {}) } }
        compose.waitForIdle()
    }

    /** The address last opened, in a browser. */
    private fun opened(): String? = shadowOf(app).nextStartedActivity?.dataString

    @Test
    fun tappingALinkInANoteOpensItAndBesideItDoesNot() {
        val id = store.createNote(null, "Trip\nsee https://a.example/plan today")
        notes.open(id)
        showApp(Tab.Notes)
        val editor = compose.onNode(hasSetTextAction() and hasText("https://a.example", substring = true))
        fun at(word: String): Offset {
            val layouts = mutableListOf<TextLayoutResult>()
            editor.fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action!!(layouts)
            val text = layouts.first()
            return text.getBoundingBox(text.layoutInput.text.text.indexOf(word) + 1).center
        }
        editor.performTouchInput { click(at("today")) }
        compose.waitForIdle()
        assertNull(opened())
        editor.performTouchInput { click(at("example")) }
        compose.waitForIdle()
        assertEquals("https://a.example/plan", opened())
        assertEquals("Trip\nsee https://a.example/plan today", store.noteBody(id))
    }

    @Test
    fun aSharedLinkOpensFromTheTasksRowAndItsSheet() {
        val id = store.addTask(INBOX_ID, "Read", today())
        store.setNotes(id, "https://www.a.example/post")
        showApp(Tab.Tasks)
        compose.waitUntil(5_000) { compose.onAllNodesWithContentDescription("Open a.example").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithContentDescription("Open a.example").performClick()
        assertEquals("https://www.a.example/post", opened())
        assertNull("the task stays closed", tasks.state.value.openTask)
        tasks.openTask(id)
        compose.waitUntil(5_000) { compose.onAllNodesWithText("a.example").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText("a.example").performClick()
        assertEquals("https://www.a.example/post", opened())
    }

    private fun count(id: String, day: LocalDate) =
        store.habitDays(id, day.toString(), day.toString(), 0, 0).firstOrNull()?.count?.toInt() ?: 0

    @Test
    fun aDayWeeksAgoIsCorrectedFromTheHistory() {
        val id = store.createHabit("Read", 1u, everyDay())
        val day = LocalDate.now().minusDays(40)
        habits.open(id)
        showApp(Tab.Habits)
        val name = day.format(DateTimeFormatter.ofPattern("EEEE d MMMM"))
        compose.onNodeWithContentDescription("$name, 0").performScrollTo().performClick()
        compose.onNodeWithContentDescription("One more on this day").performScrollTo().performClick()
        compose.waitUntil(5_000) { count(id, day) == 1 }
        compose.onNodeWithContentDescription("$name, 1").assertExists()
        assertEquals("today is left alone", 0, count(id, LocalDate.now()))
        compose.onNodeWithContentDescription("One less on this day").performClick()
        compose.waitUntil(5_000) { count(id, day) == 0 }
    }

    @Test
    fun theDaysScrollBackPastAWeek() {
        store.createHabit("Read", 1u, everyDay())
        showApp(Tab.Habits)
        compose.onNodeWithText("Today").performTouchInput { swipeRight(startX = 0f, endX = 1_000f, durationMillis = 400) }
        compose.waitForIdle()
        assertTrue("today went out of view", compose.onAllNodesWithText("Today").fetchSemanticsNodes().isEmpty())
        habits.selectDay(LocalDate.now().minusDays(30))
        compose.waitForIdle()
        assertEquals(LocalDate.now().minusDays(30), habits.state.value.day)
        compose.onNodeWithText(LocalDate.now().minusDays(30).dayOfMonth.toString(), useUnmergedTree = true).assertExists()
        habits.selectDay(LocalDate.now())
        compose.waitForIdle()
        compose.onNodeWithText("Today").assertExists()
    }
}
