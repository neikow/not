package dev.lysen.not.screens

import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.test.performTextInputSelection
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.test.core.app.ApplicationProvider
import dev.lysen.not.HabitsViewModel
import dev.lysen.not.INBOX_ID
import dev.lysen.not.NotApp
import dev.lysen.not.NotAppUi
import dev.lysen.not.NotTheme
import dev.lysen.not.NotesViewModel
import dev.lysen.not.Tab
import dev.lysen.not.TasksViewModel
import dev.lysen.not.WorkoutsViewModel
import dev.lysen.not.core.TimedRule
import dev.lysen.not.core.everyDay
import dev.lysen.not.nowMs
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

/**
 * The app's screens on the JVM, through the whole shell (tab bar, settings, first run), with the
 * real Rust core underneath. Each test gets a fresh app and an empty database.
 */
@OptIn(androidx.compose.ui.test.ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = TestApp::class)
class ScreensTest {
    @get:Rule val compose = createComposeRule()

    private val app get() = ApplicationProvider.getApplicationContext<NotApp>()

    private fun showApp(tab: Tab = Tab.Tasks) {
        val app = app
        compose.setContent {
            NotTheme {
                NotAppUi(TasksViewModel(app), HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(tab), onTabShown = {})
            }
        }
        compose.waitForIdle()
    }

    @Test
    fun aFreshInstallStartsWithTheFirstRunAndSkipLeadsIn() {
        showApp()
        compose.onNodeWithText("Welcome to not").assertIsDisplayed()
        compose.onNodeWithText("Get started").performClick()
        compose.onNodeWithText("Your data").assertIsDisplayed()
        compose.onNodeWithText("Skip").performClick()
        compose.waitForIdle()
        assertTrue("the app proper", compose.onAllNodesWithText("Inbox").fetchSemanticsNodes().isNotEmpty())
    }

    @Test
    fun startFreshAddsTheExampleTasksUnlessUnticked() {
        showApp()
        compose.onNodeWithText("Get started").performClick()
        compose.onNodeWithText("Add a few example tasks").assertIsDisplayed()
        compose.onNodeWithText("Start fresh").performClick()
        compose.waitUntil(5_000) { app.store.viewOutline(INBOX_ID, today()).open.isNotEmpty() }
        assertTrue(app.store.viewOutline(INBOX_ID, today()).open.first().task.title.startsWith("Welcome to not"))
    }

    @Test
    fun startFreshWithoutExamplesLeavesTheInboxEmpty() {
        showApp()
        compose.onNodeWithText("Get started").performClick()
        compose.onNodeWithText("Add a few example tasks").performClick()
        compose.onNodeWithText("Start fresh").performClick()
        compose.onNodeWithText("Not now").assertIsDisplayed()
        assertTrue(app.store.viewOutline(INBOX_ID, today()).open.isEmpty())
    }

    @Test
    fun aPausedTimedHabitResumesFromItsRow() {
        val store = app.store
        val id = store.createTimedHabit("Wear retainer", 120u, everyDay(), TimedRule(atMostOff = true, usualOn = true, nudgeMinutes = 0u))
        val now = nowMs()
        store.setHabitState(id, true, now - 5 * 3_600_000, null, now)
        store.setHabitState(id, false, now - 25 * 60_000, null, now)
        showApp(Tab.Habits)

        compose.onNodeWithText("Wear retainer").assertIsDisplayed()
        compose.onNodeWithText("Paused 25m", substring = true).assertIsDisplayed()
        compose.onNodeWithText("Resume").performClick()
        compose.waitUntil(5_000) { compose.onAllNodesWithText("Pause").fetchSemanticsNodes().isNotEmpty() }
        assertEquals("on now, in the store too", true, store.habits(today(), nowMs(), 0).first().timed?.on)
    }

    @Test
    fun tappingAPausedTimedHabitsRingResumesIt() {
        val store = app.store
        val id = store.createTimedHabit("Wear retainer", 120u, everyDay(), TimedRule(atMostOff = true, usualOn = true, nudgeMinutes = 0u))
        val now = nowMs()
        store.setHabitState(id, true, now - 5 * 3_600_000, null, now)
        store.setHabitState(id, false, now - 25 * 60_000, null, now)
        showApp(Tab.Habits)

        compose.onNodeWithContentDescription("Paused", useUnmergedTree = true).assertExists()
        compose.onNodeWithContentDescription("Resume Wear retainer").performClick()
        compose.waitUntil(5_000) { store.habits(today(), nowMs(), 0).first().timed?.on == true }
        compose.waitUntil(5_000) { compose.onAllNodesWithContentDescription("Paused", useUnmergedTree = true).fetchSemanticsNodes().isEmpty() }
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun completingATaskWhileCompletedOnesShowMovesItThere() {
        dev.lysen.not.FirstRun.done(app)
        val store = app.store
        val done = store.addTask(INBOX_ID, "Buy milk", today())
        store.setCompleted(done, true, today())
        store.addTask(INBOX_ID, "Write release notes", today())
        store.addTask(INBOX_ID, "Call the bank", today())
        val tasks = TasksViewModel(app)
        tasks.select(INBOX_ID)
        compose.setContent {
            NotTheme {
                NotAppUi(tasks, HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(Tab.Tasks), onTabShown = {})
            }
        }
        compose.waitUntil(5_000) { compose.onAllNodesWithText("Completed").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText("Completed").performClick()
        compose.onNodeWithText("Buy milk").assertIsDisplayed()

        // One key can't be in the list twice, not even for a frame: that crashes.
        compose.onAllNodes(isToggleable()).onFirst().performClick()
        compose.waitUntil(5_000) { store.viewOutline(INBOX_ID, today()).open.size == 1 }
        compose.waitForIdle()
        assertEquals(1, compose.onAllNodesWithText("Write release notes").fetchSemanticsNodes().size)
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun processIsOfferedInTheInboxOnlyWhileItHasTasks() {
        dev.lysen.not.FirstRun.done(app)
        val store = app.store
        val id = store.addTask(INBOX_ID, "Call the bank", today())
        val tasks = TasksViewModel(app)
        tasks.select(INBOX_ID)
        compose.setContent {
            NotTheme {
                NotAppUi(tasks, HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(Tab.Tasks), onTabShown = {})
            }
        }
        compose.waitUntil(5_000) { compose.onAllNodesWithText("Process").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText("Process").performClick()
        compose.waitUntil(5_000) { compose.onAllNodesWithText("Process Inbox").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText("Delete").performClick()
        compose.waitUntil(5_000) { store.viewOutline(INBOX_ID, today()).open.none { it.task.id == id } }
        compose.waitUntil(5_000) { compose.onAllNodesWithText("Process").fetchSemanticsNodes().isEmpty() }
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun tagsHaveTheirOwnPageInTheListsSheet() {
        val store = app.store
        store.setTags(store.addTask(INBOX_ID, "Call the bank", today()), listOf("admin"))
        store.setTags(store.addTask(INBOX_ID, "Buy milk", today()), listOf("errands"))
        dev.lysen.not.FirstRun.done(app)
        val tasks = TasksViewModel(app)
        compose.setContent {
            NotTheme {
                NotAppUi(tasks, HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(Tab.Tasks), onTabShown = {})
            }
        }
        compose.onNode(hasClickLabel("Switch list")).performClick()
        // Tags wait behind one row, out of the way of the lists.
        compose.onNodeWithText("Tags").assertIsDisplayed()
        assertTrue("no tag rows on the first page", compose.onAllNodesWithText("errands").fetchSemanticsNodes().isEmpty())
        compose.onNodeWithText("Tags").performClick()
        compose.onNodeWithText("errands").performClick()
        compose.waitUntil(5_000) { tasks.state.value.selectedViewId == "#errands" }
        assertEquals("Buy milk", tasks.state.value.outline.open.single().task.title)
        // Back on the lists sheet, the row says which tag is shown, and Back leaves the page.
        compose.onNode(hasClickLabel("Switch list")).performClick()
        compose.onNodeWithText("errands").assertIsDisplayed()
        compose.onNodeWithText("Tags").performClick()
        compose.onNodeWithContentDescription("Back to lists").performClick()
        compose.onNodeWithContentDescription("Edit lists").assertIsDisplayed()
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun theListsSheetShowsEveryListInOrder() {
        val store = app.store
        for (i in 1..7) store.createView("List $i", "#tag$i")
        dev.lysen.not.FirstRun.done(app)
        val tasks = TasksViewModel(app)
        compose.setContent {
            NotTheme {
                NotAppUi(tasks, HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(Tab.Tasks), onTabShown = {})
            }
        }
        compose.onNode(hasClickLabel("Switch list")).performClick()
        compose.onNodeWithText("List 7").performScrollTo().performClick()
        compose.waitUntil(5_000) { tasks.state.value.selectedView?.title == "List 7" }
        compose.waitForIdle()
        compose.onNode(hasClickLabel("Switch list")).performClick()
        // The logbook opens from the header.
        compose.onNodeWithContentDescription("Logbook").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Logbook").assertIsDisplayed()
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun aSmartListIsMadeByTappingWhatItShows() {
        val store = app.store
        store.setTags(store.addTask(INBOX_ID, "Call the bank", today()), listOf("work"))
        store.setTags(store.addTask(INBOX_ID, "Water plants", today()), listOf("home"))
        dev.lysen.not.FirstRun.done(app)
        val tasks = TasksViewModel(app)
        compose.setContent {
            NotTheme {
                NotAppUi(tasks, HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(Tab.Tasks), onTabShown = {})
            }
        }
        compose.onNode(hasClickLabel("Switch list")).performClick()
        compose.onNodeWithContentDescription("New smart list").performClick()
        compose.waitForIdle()
        fun chipsTop() = compose.onNodeWithText("#home").getUnclippedBoundsInRoot().top
        val top = chipsTop()
        // Too early: it says what's missing and stays open.
        compose.onNodeWithText("Create").performClick()
        compose.onNodeWithText("Pick at least one below first").assertIsDisplayed()
        assertEquals("nothing moves", top, chipsTop())
        compose.onNodeWithText("#home").performClick()
        compose.onNodeWithText("#work").performClick()
        // Either tag, not both at once.
        compose.onNodeWithText("2 tasks now").assertIsDisplayed()
        assertEquals("nothing moves", top, chipsTop())
        // Both at once, also after swapping a tag, and back.
        compose.onNodeWithText("All of").performClick()
        compose.onNodeWithText("0 tasks now").assertIsDisplayed()
        compose.onNodeWithText("#work").performClick()
        compose.onNodeWithText("1 task now").assertIsDisplayed()
        assertTrue(compose.onAllNodesWithText("All of").fetchSemanticsNodes().isEmpty())
        compose.onNodeWithText("#work").performClick()
        compose.onNodeWithText("0 tasks now").assertIsDisplayed()
        assertEquals("nothing moves", top, chipsTop())
        compose.onNodeWithText("Any of").performClick()
        compose.onNodeWithText("2 tasks now").assertIsDisplayed()
        // On and off again.
        compose.onNodeWithText("Overdue").performScrollTo().performClick()
        compose.onNodeWithText("0 tasks now").assertExists()
        compose.onNodeWithText("Overdue").performClick()
        compose.onNodeWithText("Create").performScrollTo().performClick()
        compose.waitUntil(5_000) { tasks.state.value.selectedView?.builtIn == false }
        val made = tasks.state.value.selectedView!!
        assertEquals("#home or #work", made.query)
        assertEquals("named after its choices", "Home or work", made.title)
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun aSmartListCanNeedAllOfItsTags() {
        val store = app.store
        store.setTags(store.addTask(INBOX_ID, "Call the bank", today()), listOf("work", "urgent"))
        store.setTags(store.addTask(INBOX_ID, "Write report", today()), listOf("work"))
        val id = store.createView("Mine", "#work #urgent")
        dev.lysen.not.FirstRun.done(app)
        val tasks = TasksViewModel(app)
        var done = false
        compose.setContent {
            NotTheme {
                dev.lysen.not.ViewEditor(dev.lysen.not.ViewDraft(id, "Mine", "#work #urgent"), tasks.state.value, tasks, onDone = { done = true }, onDismiss = {})
            }
        }
        compose.waitForIdle()
        // Opens as choices, not as text.
        compose.onNodeWithText("All of").assertIsDisplayed()
        compose.onNodeWithText("1 task now").assertIsDisplayed()
        compose.onNodeWithText("High priority").performScrollTo().performClick()
        compose.onNodeWithText("Save").performScrollTo().performClick()
        compose.waitUntil(5_000) { done && store.views(today()).first { it.id == id }.query != "#work #urgent" }
        assertEquals("#work #urgent !1", store.views(today()).first { it.id == id }.query)
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun aFilterTheChoicesCantSayOpensAsText() {
        dev.lysen.not.FirstRun.done(app)
        val tasks = TasksViewModel(app)
        compose.setContent {
            NotTheme {
                dev.lysen.not.ViewEditor(dev.lysen.not.ViewDraft(title = "Reports", query = "report -#work"), tasks.state.value, tasks, onDone = {}, onDismiss = {})
            }
        }
        compose.waitForIdle()
        compose.onNodeWithText("report -#work").assertIsDisplayed()
        assertTrue(compose.onAllNodesWithText("Pick from choices").fetchSemanticsNodes().isEmpty())
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun holdingATaskMovesItToAnotherDayInOneTap() {
        val store = app.store
        val id = store.addTask(INBOX_ID, "Book flights", today())
        dev.lysen.not.FirstRun.done(app)
        compose.setContent {
            NotTheme {
                NotAppUi(TasksViewModel(app), HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(Tab.Tasks), onTabShown = {})
            }
        }
        compose.onNodeWithText("Book flights").performTouchInput { longClick() }
        compose.onNodeWithText("Delete").assertIsDisplayed()
        compose.onNodeWithText("Tomorrow").performClick()
        val tomorrow = java.time.LocalDate.parse(today()).plusDays(1).toString()
        compose.waitUntil(5_000) { store.taskById(id).start == tomorrow }
        compose.waitForIdle()
        compose.onNodeWithText("Book flights").performTouchInput { longClick() }
        compose.waitForIdle()
        // The other days are one step further, in the same menu.
        compose.onNodeWithText("Another day…").performClick()
        compose.onNodeWithText("Next week").assertIsDisplayed()
        compose.onAllNodesWithText("Someday").onLast().performClick()
        compose.waitUntil(5_000) { store.taskById(id).someday }
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun whatSlippedComesToTodayFromTheFloatingButton() {
        val store = app.store
        val yesterday = java.time.LocalDate.parse(today()).minusDays(1).toString()
        val ids = listOf("Book flights", "Call the bank").map { title -> store.addTask(INBOX_ID, title, yesterday).also { store.reschedule(listOf(it), yesterday) } }
        dev.lysen.not.FirstRun.done(app)
        val tasks = TasksViewModel(app)
        tasks.select(dev.lysen.not.TODAY_ID)
        compose.setContent {
            NotTheme {
                NotAppUi(tasks, HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(Tab.Tasks), onTabShown = {})
            }
        }
        // Switching between Inbox and Today swaps it with Process, in the same place from the first frame on.
        compose.waitForIdle()
        fun shown(text: String) = compose.onAllNodesWithText(text, useUnmergedTree = true).fetchSemanticsNodes().firstOrNull()
        val settled = shown("Move 2 to today")!!.boundsInRoot.center.y
        compose.mainClock.autoAdvance = false
        for ((view, text) in listOf(INBOX_ID to "Process", dev.lysen.not.TODAY_ID to "Move 2 to today")) {
            tasks.select(view)
            val seen = (0 until 40).mapNotNull {
                compose.mainClock.advanceTimeByFrame()
                shown(text)?.boundsInRoot?.center?.y
            }
            assertTrue("$text shows", seen.size > 20)
            seen.forEach { assertEquals("$text stays put", settled, it, 1f) }
        }
        compose.mainClock.autoAdvance = true
        compose.onNodeWithText("Move 2 to today").performClick()
        compose.waitUntil(5_000) { ids.all { store.taskById(it).start == today() } }
        compose.waitUntil(5_000) { compose.onAllNodesWithText("Move 2 to today").fetchSemanticsNodes().isEmpty() }
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun aTaskSlidesIntoBeingASubtaskAndBack() {
        val store = app.store
        val flights = store.addTask(INBOX_ID, "Book flights", today())
        val trip = store.addTask(INBOX_ID, "Plan the trip", today())
        dev.lysen.not.FirstRun.done(app)
        val tasks = TasksViewModel(app)
        tasks.select(INBOX_ID)
        compose.setContent {
            NotTheme {
                NotAppUi(tasks, HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(Tab.Tasks), onTabShown = {})
            }
        }
        compose.waitForIdle()
        // Whichever is second goes under the first.
        val (child, id) = if (tasks.state.value.outline.open.last().task.id == flights) "Book flights" to flights else "Plan the trip" to trip
        fun left() = compose.onNodeWithText(child, useUnmergedTree = true).getUnclippedBoundsInRoot().left.value

        /** Where the row is, frame by frame, for a while. */
        fun watch(): List<Float> = (0 until 60).map {
            compose.mainClock.advanceTimeByFrame()
            Thread.sleep(2) // the store's change comes from its own thread
            org.robolectric.shadows.ShadowLooper.idleMainLooper()
            left()
        }

        fun assertSlides(what: String, from: Float, to: Float, seen: List<Float>) {
            assertEquals("$what ends in place", to, seen.last(), 0.5f)
            val way = if (to > from) 1 else -1
            (listOf(from) + seen).zipWithNext { a, b ->
                assertTrue("$what never goes back: $seen", (b - a) * way > -1.5f)
                assertTrue("$what doesn't jump: $seen", kotlin.math.abs(b - a) < 14f)
            }
        }
        val top = left()
        compose.mainClock.autoAdvance = false
        compose.onNodeWithText(child).performTouchInput {
            down(center)
            advanceEventTime(viewConfiguration.longPressTimeoutMillis + 100)
            repeat(6) { moveBy(androidx.compose.ui.geometry.Offset(8 * density, 0f)) }
            up()
        }
        assertSlides("dragged right", top, top + 28, watch())
        assertTrue("a subtask now", store.taskById(id).parentId != null)
        // From the menu or with Undo, the same.
        tasks.undo()
        assertSlides("undone", top + 28, top, watch())
        assertEquals(null, store.taskById(id).parentId)
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun habitsOnTodayDragIntoAnotherOrder() {
        val store = app.store
        val rule = TimedRule(atMostOff = true, usualOn = true, nudgeMinutes = 0u)
        for (title in listOf("Wear retainer", "Stand", "Focus")) store.createTimedHabit(title, 120u, everyDay(), rule)
        store.addTask(INBOX_ID, "Book flights today", today())
        dev.lysen.not.FirstRun.done(app)
        val tasks = TasksViewModel(app)
        tasks.select(dev.lysen.not.TODAY_ID)
        compose.setContent {
            NotTheme {
                NotAppUi(tasks, HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(Tab.Tasks), onTabShown = {})
            }
        }
        compose.waitForIdle()
        fun order() = store.habits(today(), nowMs(), 0).map { it.habit.title }
        fun top(text: String) = compose.onNodeWithText(text).getUnclippedBoundsInRoot().top.value
        val row = top("Stand") - top("Wear retainer")
        compose.onNodeWithText("Wear retainer").performTouchInput {
            down(center)
            advanceEventTime(viewConfiguration.longPressTimeoutMillis + 100)
            // Past Stand, in steps as a finger would.
            repeat(12) { moveBy(androidx.compose.ui.geometry.Offset(0f, row * density / 10)) }
            up()
        }
        compose.waitUntil(5_000) { order() == listOf("Stand", "Wear retainer", "Focus") }
        compose.waitForIdle()
        assertTrue("shown in that order", top("Stand") < top("Wear retainer") && top("Wear retainer") < top("Focus"))
        assertTrue("a drag opens no menu", compose.onAllNodesWithText("5 min ago").fetchSemanticsNodes().isEmpty())
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun holdingATimedHabitSwitchesItAWhileBack() {
        val store = app.store
        val id = store.createTimedHabit("Wear retainer", 120u, everyDay(), TimedRule(atMostOff = true, usualOn = true, nudgeMinutes = 0u))
        store.setHabitState(id, true, nowMs() - 5 * 3_600_000, null, nowMs())
        dev.lysen.not.FirstRun.done(app)
        val tasks = TasksViewModel(app)
        tasks.select(dev.lysen.not.TODAY_ID)
        val tab = MutableStateFlow<Tab?>(Tab.Tasks)
        compose.setContent {
            NotTheme { NotAppUi(tasks, HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), tab, onTabShown = {}) }
        }
        fun on() = store.habits(today(), nowMs(), 0).first().timed?.on
        fun since() = store.habits(today(), nowMs(), 0).first().timed!!.since!!
        // On Today.
        compose.onNodeWithText("Wear retainer").performTouchInput { longClick() }
        compose.onNodeWithText("Paused since…").assertIsDisplayed()
        compose.onNodeWithText("30 min ago").performClick()
        compose.waitUntil(5_000) { on() == false }
        assertEquals("half an hour back", 30.0, (nowMs() - since()) / 60_000.0, 1.0)
        // On the Habits tab, where holding also drags: the menu, and not the habit's page.
        tab.value = Tab.Habits
        compose.waitForIdle()
        compose.onNodeWithText("Wear retainer").performTouchInput { longClick() }
        compose.onNodeWithText("5 min ago").performClick()
        compose.waitUntil(5_000) { on() == true }
        compose.waitForIdle()
        assertEquals("back on five minutes ago", 5.0, (nowMs() - since()) / 60_000.0, 1.0)
        assertTrue(compose.onAllNodesWithText("Normally").fetchSemanticsNodes().isEmpty())
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun holdingATaskMakesItASubtaskOfAnother() {
        val store = app.store
        val trip = store.addTask(INBOX_ID, "Plan the trip", today())
        val flights = store.addTask(INBOX_ID, "Book flights", today())
        dev.lysen.not.FirstRun.done(app)
        val tasks = TasksViewModel(app)
        compose.setContent {
            NotTheme {
                NotAppUi(tasks, HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(Tab.Tasks), onTabShown = {})
            }
        }
        compose.onNodeWithText("Book flights").performTouchInput { longClick() }
        compose.onNodeWithText("Make subtask of…").performClick()
        compose.onAllNodesWithText("Plan the trip").onLast().performClick()
        compose.waitUntil(5_000) { store.taskById(flights).parentId == trip }
        // And back out from the hold menu.
        compose.waitForIdle()
        compose.onNodeWithText("Book flights").performTouchInput { longClick() }
        compose.waitForIdle()
        compose.onNodeWithText("Move out of “Plan the trip”").performClick()
        compose.waitUntil(5_000) { store.taskById(flights).parentId == null }
    }

    @Test
    fun aSmartListWithTasksOnlyForLaterShowsTheEmptyStateAboveThem() {
        val list = app.store.createView("Errands", "#errands")
        app.store.quickAdd(list, "Post the parcel in 9 days", today(), null, emptyList())
        app.screenMemory.list = list
        showApp()

        // Its title and hint are apart, as in any empty list, not one sentence.
        compose.onNodeWithText("Nothing in Errands for now").assertIsDisplayed()
        compose.onNodeWithText("Later").assertExists()
        compose.onNodeWithText("Post the parcel").assertExists()
    }

    @Test
    fun aDeletedTaskComesBackFromTheTrash() {
        val store = app.store
        val id = store.addTask(INBOX_ID, "Call the bank", today())
        store.deleteItem(id)
        dev.lysen.not.FirstRun.done(app) // a deleted task alone still looks like a fresh install
        showApp()
        compose.onNodeWithContentDescription("Settings").performClick()
        compose.onNodeWithText("Trash").performClick()
        compose.onNodeWithText("Call the bank").assertIsDisplayed()
        compose.onNodeWithContentDescription("Restore").performClick()
        compose.waitUntil(5_000) { store.trash().isEmpty() }
        assertEquals("Call the bank", store.viewOutline(INBOX_ID, today()).open.single().task.title)
    }

    @Test
    fun aboutListsTheLibrariesAndSupportFollowsTheBuildsLink() {
        dev.lysen.not.FirstRun.done(app)
        showApp()
        compose.onNodeWithContentDescription("Settings").performClick()
        // Shown only when the build has a link (gradle.properties supportUrl; never in Play builds).
        assertEquals(
            dev.lysen.not.BuildConfig.SUPPORT_URL.isNotEmpty(),
            compose.onAllNodesWithText("Support not").fetchSemanticsNodes().isNotEmpty(),
        )
        compose.onNodeWithText("About").performScrollTo().performClick()
        compose.onNodeWithText("Request a feature").assertExists()
        compose.onNodeWithText("Open-source licenses").performScrollTo().performClick()
        // From assets/licenses.json, which scripts/build-android.sh writes.
        compose.onNodeWithText("ZXing").assertExists()
        compose.onNodeWithContentDescription("About").performClick()
        compose.onNodeWithText("Report a bug").assertExists()
    }

    @Test
    fun whatsNewShowsOnceAfterAnUpdateAndNeverOnAFreshInstall() {
        app.getSharedPreferences("app", android.content.Context.MODE_PRIVATE).edit().clear().commit()
        assertTrue("fresh install", dev.lysen.not.WhatsNew.pending(app, freshInstall = true, current = "0.2.2").isEmpty())
        assertTrue("same version", dev.lysen.not.WhatsNew.pending(app, freshInstall = false, current = "0.2.2").isEmpty())
        app.getSharedPreferences("app", android.content.Context.MODE_PRIVATE).edit().clear().commit()
        val news = dev.lysen.not.WhatsNew.pending(app, freshInstall = false, current = "0.2.2")
        assertEquals("an install from before this existed catches up", "0.2.2", news.first().version)
        assertTrue("once", dev.lysen.not.WhatsNew.pending(app, freshInstall = false, current = "0.2.2").isEmpty())
    }

    @Test
    fun aCrashLastTimeIsOfferedOnceAndForgottenOnNotNow() {
        dev.lysen.not.FirstRun.done(app)
        java.io.File(app.filesDir, "last-crash.txt").writeText("not 1.0.0 on Pixel\n\njava.lang.IllegalStateException: boom")
        showApp()
        compose.onNodeWithText("not closed unexpectedly").assertIsDisplayed()
        compose.onNodeWithText("Not now").performClick()
        compose.waitForIdle()
        assertTrue(dev.lysen.not.CrashReports.pending(app) == null)
        assertTrue(compose.onAllNodesWithText("not closed unexpectedly").fetchSemanticsNodes().isEmpty())
    }

    @Test
    fun notePreviewsShowLinesWithoutBrackets() {
        app.store.createNote(null, "Pancakes\nShopping\n- [ ] Flour\n- [x] Eggs\n- [ ]")
        showApp(Tab.Notes)
        compose.onNodeWithText("Pancakes").assertIsDisplayed()
        compose.onNodeWithText("Shopping").assertIsDisplayed()
        compose.onNodeWithText("Flour").assertIsDisplayed()
        compose.onNodeWithText("Eggs").assertIsDisplayed()
        assertTrue("no raw markers", compose.onAllNodesWithText("[ ]", substring = true).fetchSemanticsNodes().isEmpty())
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun theRestTimerCanSitInAWorkoutsTopBar() {
        dev.lysen.not.FirstRun.done(app)
        val workouts = WorkoutsViewModel(app)
        workouts.newWorkout()
        compose.setContent {
            NotTheme {
                NotAppUi(TasksViewModel(app), HabitsViewModel(app), NotesViewModel(app), workouts, MutableStateFlow(Tab.Workouts), onTabShown = {})
            }
        }
        compose.waitForIdle()
        val height = compose.onRoot().getUnclippedBoundsInRoot().bottom
        fun pillTop() = compose.onNodeWithText("Rest 1:30").getUnclippedBoundsInRoot().top
        assertTrue("starts at the bottom", pillTop() > height / 2)

        compose.onNodeWithContentDescription("Rest options").performClick()
        compose.onNodeWithText("Show in the top bar").performClick()
        compose.waitForIdle()

        assertTrue("remembered on this device", app.restTimer.atTop.value)
        // In the top bar, level with Back: no row of its own.
        val back = compose.onNodeWithContentDescription("Back").getUnclippedBoundsInRoot()
        val chip = compose.onNodeWithText("1:30").getUnclippedBoundsInRoot()
        val centre = { r: androidx.compose.ui.unit.DpRect -> (r.top + r.bottom) / 2 }
        assertTrue("in the top bar: $chip vs $back", (centre(chip) - centre(back)).value in -4f..4f)
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun restingShowsABubbleOnOtherPagesThatLeadsBackToTheWorkout() {
        dev.lysen.not.FirstRun.done(app)
        val before = WorkoutsViewModel(app)
        before.newWorkout()
        val id = before.state.value.openId!!
        before.addExercise(id, "Row") // left empty, it would be deleted
        before.open(null)
        // As after a restart mid-rest: a fresh view model still knows the way back.
        val workouts = WorkoutsViewModel(app)
        val tab = MutableStateFlow<Tab?>(null)
        compose.setContent {
            NotTheme {
                NotAppUi(TasksViewModel(app), HabitsViewModel(app), NotesViewModel(app), workouts, tab, onTabShown = {})
            }
        }
        compose.waitForIdle()
        assertTrue("no bubble before a rest", compose.onAllNodesWithContentDescription("Resting", substring = true).fetchSemanticsNodes().isEmpty())

        app.restTimer.start(90)
        compose.onNodeWithContentDescription("Resting", substring = true).assertIsDisplayed().performClick()
        compose.waitForIdle()

        assertEquals("back in the workout last opened", id, workouts.state.value.openId)
        // Inside the workout its own timer shows, not the bubble.
        assertTrue(compose.onAllNodesWithContentDescription("Resting", substring = true).fetchSemanticsNodes().isEmpty())
        app.restTimer.stop()
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun aFinishedExerciseFoldsItsSetsAwayAndUntickingBringsThemBack() {
        dev.lysen.not.FirstRun.done(app)
        val store = app.store
        val id = store.createWorkout("2026-11-08", "Pull")
        store.addExercise(id, "Row", "E 18kg x 10\n26kg x 10 x 2\n26kg x 8\nfelt strong")
        store.addExercise(id, "Curl", "")
        val workouts = WorkoutsViewModel(app)
        workouts.open(id)
        compose.setContent {
            NotTheme {
                NotAppUi(TasksViewModel(app), HabitsViewModel(app), NotesViewModel(app), workouts, MutableStateFlow(Tab.Workouts), onTabShown = {})
            }
        }
        compose.waitUntil(5_000) { compose.onAllNodesWithText("8 reps").fetchSemanticsNodes().isNotEmpty() }
        compose.onAllNodesWithContentDescription("Mark done").onFirst().performClick()
        compose.waitUntil(5_000) { compose.onAllNodesWithText("8 reps").fetchSemanticsNodes().isEmpty() }
        compose.onNodeWithText("felt strong").assertIsDisplayed()
        compose.onNodeWithText("1 of 2").assertIsDisplayed()
        compose.onNodeWithContentDescription("Mark not done").performClick()
        compose.waitUntil(5_000) { compose.onAllNodesWithText("8 reps").fetchSemanticsNodes().isNotEmpty() }
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun tickingTheLastExerciseOffersOneMoreOrTheEnd() {
        dev.lysen.not.FirstRun.done(app)
        val store = app.store
        val before = store.createWorkout("2026-11-01", "")
        listOf("Pull-up", "Row", "Curl").forEach { store.addExercise(before, it, "") }
        val workouts = WorkoutsViewModel(app)
        workouts.newWorkout()
        val id = workouts.state.value.openId!!
        val pullUp = store.addExercise(id, "Pull-up", "")
        store.addExercise(id, "Row", "")
        store.setExerciseDone(pullUp, true)
        compose.setContent {
            NotTheme {
                NotAppUi(TasksViewModel(app), HabitsViewModel(app), NotesViewModel(app), workouts, MutableStateFlow(Tab.Workouts), onTabShown = {})
            }
        }
        compose.waitForIdle()
        assertTrue("not done yet", compose.onAllNodesWithText("Workout done").fetchSemanticsNodes().isEmpty())

        // Row is the last one left.
        compose.onAllNodesWithContentDescription("Mark done").onLast().performClick()
        compose.waitUntil(5_000) { compose.onAllNodesWithText("Workout done").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText("2 exercises. Nice work.").assertIsDisplayed()

        // One more: what came with these before, added to the session.
        compose.onNodeWithText("Curl").performClick()
        compose.waitUntil(5_000) { store.workout(id).exercises.size == 3 }
        assertEquals("Curl", store.workout(id).exercises.last().name)
        assertEquals(null, workouts.state.value.finished)

        // That one was the last: ticking it doesn't ask again.
        compose.waitUntil(5_000) { compose.onAllNodesWithContentDescription("Mark done").fetchSemanticsNodes().isNotEmpty() }
        compose.onAllNodesWithContentDescription("Mark done").onLast().performClick()
        compose.waitUntil(5_000) { store.workout(id).exercises.all { it.done } }
        compose.waitForIdle()
        assertTrue("not offered twice", compose.onAllNodesWithText("Workout done").fetchSemanticsNodes().isEmpty())
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun endingAFinishedWorkoutClosesItAndStopsTheRest() {
        dev.lysen.not.FirstRun.done(app)
        val store = app.store
        val workouts = WorkoutsViewModel(app)
        workouts.newWorkout()
        val id = workouts.state.value.openId!!
        store.addExercise(id, "Squat", "")
        compose.setContent {
            NotTheme {
                NotAppUi(TasksViewModel(app), HabitsViewModel(app), NotesViewModel(app), workouts, MutableStateFlow(Tab.Workouts), onTabShown = {})
            }
        }
        app.restTimer.start(90)
        compose.waitUntil(5_000) { compose.onAllNodesWithContentDescription("Mark done").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithContentDescription("Mark done").performClick()
        compose.waitUntil(5_000) { compose.onAllNodesWithText("End workout").fetchSemanticsNodes().isNotEmpty() }
        // Nothing logged before: no suggestions, just the summary and the choice.
        compose.onNodeWithText("1 exercise. Nice work.").assertIsDisplayed()
        compose.onNodeWithText("End workout").performClick()
        compose.waitUntil(5_000) { workouts.state.value.openId == null }
        assertEquals("rest stopped", null, app.restTimer.endsAt.value)
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun aPinnedWorkoutStartsFromItsLatestSessionAndCanBeUnpinned() {
        dev.lysen.not.FirstRun.done(app)
        val store = app.store
        val past = java.time.LocalDate.parse(today()).minusDays(3).toString()
        val old = store.createWorkout(past, "Pull day")
        store.addExercise(old, "Row", "60kg x 8")
        val workouts = WorkoutsViewModel(app)
        compose.setContent {
            NotTheme {
                NotAppUi(TasksViewModel(app), HabitsViewModel(app), NotesViewModel(app), workouts, MutableStateFlow(Tab.Workouts), onTabShown = {})
            }
        }
        compose.waitForIdle()

        // Hold the card, pin it with an icon.
        compose.onNodeWithText("Pull day").performTouchInput { longClick() }
        compose.onNodeWithText("Pin…").performClick()
        // Picking an icon only shows it; the button pins.
        compose.onNodeWithContentDescription("Run").performClick().assertIsSelected()
        assertTrue(store.workoutPins().isEmpty())
        compose.onNodeWithText("Pin").performClick()
        compose.waitUntil(5_000) { store.workoutPins().isNotEmpty() }
        assertEquals("run", store.workoutPins().single().icon)

        // The pin above the tab bar starts today's copy of the latest Pull day.
        compose.waitUntil(5_000) { compose.onAllNodesWithText("Pull day").fetchSemanticsNodes().size == 2 }
        compose.onAllNodesWithText("Pull day").onLast().performClick()
        compose.waitUntil(5_000) { workouts.state.value.openId != null }
        val started = store.workout(workouts.state.value.openId!!)
        assertEquals(today(), started.date)
        assertEquals(listOf("Row"), started.exercises.map { it.name })

        // Back on the list, holding the pin unpins it.
        workouts.open(null)
        compose.waitForIdle()
        compose.onAllNodesWithText("Pull day").onLast().performTouchInput { longClick() }
        compose.onNodeWithText("Unpin").performClick()
        compose.waitUntil(5_000) { store.workoutPins().isEmpty() }
        compose.onNodeWithText("Undo").performClick()
        compose.waitUntil(5_000) { store.workoutPins().isNotEmpty() }
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun changingTabsAndBackMidwayKeepsTheRightAddButton() {
        app.store.addTask(INBOX_ID, "Book flights", today())
        dev.lysen.not.FirstRun.done(app)
        showApp(Tab.Tasks)
        // Both screens are composed for a moment; the + follows the one coming in, every time.
        compose.mainClock.autoAdvance = false
        for (tab in listOf("Notes", "Tasks", "Habits", "Tasks")) {
            compose.onNodeWithText(tab).performClick()
            repeat(4) { compose.mainClock.advanceTimeByFrame() }
        }
        compose.mainClock.autoAdvance = true
        compose.waitForIdle()
        compose.onNodeWithContentDescription("New task").performClick()
        compose.waitForIdle()
        assertTrue("the task composer opened", compose.onAllNodes(hasSetTextAction()).fetchSemanticsNodes().isNotEmpty())
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun leavingANoteSavesItAndComesBackToItsPlaceInTheList() {
        val store = app.store
        // Made in one millisecond, they would come in any order.
        val ids = (1..20).map { store.createNote(null, "Note number $it\nline\nline").also { Thread.sleep(2) } }
        dev.lysen.not.FirstRun.done(app)
        showApp(Tab.Notes)
        // The oldest is last.
        compose.onAllNodes(hasScrollToNodeAction()).onFirst().performScrollToNode(hasText("Note number 1"))
        // To the very end: until then the tab bar may cover it.
        compose.onAllNodes(hasScrollToNodeAction()).onFirst().performTouchInput { swipeUp() }
        compose.waitForIdle()
        compose.onNodeWithText("Note number 1").performClick()
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Back").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Note number 1").assertIsDisplayed()

        // Typed and left at once, before the usual pause that saves.
        compose.onNodeWithText("Note number 1").performClick()
        compose.waitForIdle()
        compose.mainClock.autoAdvance = false
        compose.onNode(hasSetTextAction()).performTextInput("Changed ")
        compose.mainClock.advanceTimeByFrame()
        compose.onNodeWithContentDescription("Back").performClick()
        repeat(4) { compose.mainClock.advanceTimeByFrame() }
        assertTrue("saved while still on its way out", store.noteBody(ids.first()).contains("Changed"))
        compose.mainClock.autoAdvance = true
        compose.waitForIdle()
    }

    @Test
    fun pairingSaysWhatWentWrongInPlace() {
        dev.lysen.not.FirstRun.done(app)
        showApp()
        compose.onNodeWithContentDescription("Settings").performClick()
        compose.onNodeWithText("Not set up").assertIsDisplayed()
        compose.onNodeWithText("Sync").performClick()
        compose.onNodeWithText("Type a code instead").performClick()
        compose.waitForIdle()
        val fields = compose.onAllNodes(hasSetTextAction())
        // Nobody listens there.
        fields[0].performTextInput("http://127.0.0.1:9")
        fields[1].performTextInput("AAAAA-BBBBB")
        compose.onNodeWithText("Pair").performScrollTo().performClick()
        compose.waitUntil(15_000) { compose.onAllNodesWithText("127.0.0.1:9", substring = true).fetchSemanticsNodes().size > 1 }
        assertTrue("no dialog over it", compose.onAllNodesWithText("Something went wrong").fetchSemanticsNodes().isEmpty())
        // Ready for another try, with what was typed.
        compose.onNodeWithText("AAAAA-BBBBB").assertExists()
        compose.onNodeWithText("Scan QR code").assertIsEnabled()
        assertTrue(app.store.syncInfo() == null)
    }

    @Test
    fun emptyingTheTrashCanBeUndone() {
        val store = app.store
        listOf("One", "Two").forEach { store.deleteItem(store.addTask(INBOX_ID, it, today())) }
        dev.lysen.not.FirstRun.done(app)
        showApp()
        compose.onNodeWithContentDescription("Settings").performClick()
        compose.onNodeWithText("2").assertIsDisplayed()
        compose.onNodeWithText("Trash").performClick()
        compose.onNodeWithText("Today").assertIsDisplayed()
        compose.onNodeWithText("Empty").performClick()
        compose.waitUntil(5_000) { store.trash().isEmpty() }
        compose.onNodeWithText("Undo").performClick()
        compose.waitUntil(5_000) { store.trash().size == 2 }
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun theNoteToolbarFormatsAndTheTitleShowsInTheBarOnceScrolledAway() {
        val store = app.store
        val id = store.createNote(null, "Trip\n" + (1..80).joinToString("\n") { "line $it" })
        dev.lysen.not.FirstRun.done(app)
        showApp(Tab.Notes)
        compose.onNodeWithText("Trip").performClick()
        compose.waitForIdle()
        assertTrue("only in the text", compose.onAllNodesWithText("Trip").fetchSemanticsNodes().isEmpty())
        compose.onAllNodesWithText("Edited", substring = true).fetchSemanticsNodes().let { assertTrue(it.isEmpty()) }
        compose.onNode(hasSetTextAction()).performTouchInput { swipeUp() }
        compose.waitForIdle()
        compose.onNodeWithText("Trip").assertIsDisplayed().performClick()
        compose.waitUntil(5_000) { compose.onAllNodesWithText("Trip").fetchSemanticsNodes().isEmpty() }

        // Lines, then words, of what's selected.
        val from = "Trip\n".length
        compose.onNode(hasSetTextAction()).performTextInputSelection(androidx.compose.ui.text.TextRange(from, from + 6))
        compose.onNodeWithContentDescription("Bold").performClick().assertIsSelected()
        compose.waitUntil(5_000) { store.noteBody(id).startsWith("Trip\n**line 1**\n") }
        compose.onNodeWithContentDescription("Bold").performClick().assertIsNotSelected()
        compose.onNodeWithContentDescription("Text style").performClick()
        compose.onNodeWithContentDescription("Checklist").performClick().assertIsSelected()
        compose.waitUntil(5_000) { store.noteBody(id).startsWith("Trip\n- [ ] line 1\nline 2") }
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun anUntitledWorkoutIsNamedAndTakesThePlaceOfAPin() {
        dev.lysen.not.FirstRun.done(app)
        val store = app.store
        listOf("Push", "Pull", "Legs").forEach { store.pinWorkout(it, "strength") }
        val id = store.createWorkout(today(), "")
        store.addExercise(id, "Row", "60kg x 8")
        showApp(Tab.Workouts)
        compose.onNodeWithText("Row").performTouchInput { longClick() }
        compose.onNodeWithText("Pin…").performClick()
        compose.waitForIdle()
        compose.onNode(hasSetTextAction()).performTextInput("Back day")
        compose.onNodeWithText("Pin").assertIsNotEnabled()
        // The one in the sheet, over the one in the bar.
        compose.onAllNodesWithText("Pull").onLast().performClick()
        compose.onNodeWithText("Replace “Pull”").performClick()
        compose.waitUntil(5_000) { store.workoutPins().map { it.title } == listOf("Push", "Back day", "Legs") }
        assertEquals("Back day", store.workout(id).title)
        compose.waitUntil(5_000) { compose.onAllNodesWithText("Undo").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText("Undo").performClick()
        compose.waitUntil(5_000) { store.workoutPins().map { it.title } == listOf("Push", "Pull", "Legs") }
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun aNewWorkoutLeftUntouchedIsDeletedWithUndo() {
        dev.lysen.not.FirstRun.done(app)
        val store = app.store
        val past = java.time.LocalDate.parse(today()).minusDays(3).toString()
        val old = store.createWorkout(past, "Pull day")
        store.addExercise(old, "Row", "60kg x 8")
        val workouts = WorkoutsViewModel(app)
        compose.setContent {
            NotTheme {
                NotAppUi(TasksViewModel(app), HabitsViewModel(app), NotesViewModel(app), workouts, MutableStateFlow(Tab.Workouts), onTabShown = {})
            }
        }
        compose.waitForIdle()
        fun close() {
            compose.waitForIdle()
            compose.onNodeWithContentDescription("Back").performClick()
            compose.waitForIdle()
        }

        // A copy closed as it was made goes, without a stop in the trash; Undo keeps it.
        compose.runOnIdle { workouts.repeat(old) }
        assertEquals(2, store.workouts().size)
        close()
        assertEquals(listOf(old), store.workouts().map { it.id })
        assertTrue(store.trash().isEmpty())
        compose.onNodeWithText("Undo").performClick()
        compose.waitUntil(5_000) { store.workouts().size == 2 }
        val kept = store.workouts().first().id
        assertEquals(listOf("Row"), store.workout(kept).exercises.map { it.name })

        // Opened again and closed, it stays: it isn't new any more. So does an old one.
        listOf(kept, old).forEach { id ->
            compose.runOnIdle { workouts.open(id) }
            close()
        }
        assertEquals(2, store.workouts().size)

        // What's still being typed when leaving counts.
        compose.runOnIdle { workouts.newWorkout() }
        compose.waitForIdle()
        compose.onAllNodes(hasSetTextAction())[0].performTextInput("Leg day")
        close()
        assertEquals(3, store.workouts().size)
        assertTrue(store.workouts().any { it.title == "Leg day" })
    }

    /** Opens today's "Pull day", its Row last done at 26 kg and before that at 24; returns its id. */
    private fun openRowDoneTwiceBefore(): String {
        dev.lysen.not.FirstRun.done(app)
        val store = app.store
        for ((daysAgo, sets) in listOf(9L to "24kg x 10", 3L to "26kg x 10 x 2\n26kg x 8")) {
            val past = store.createWorkout(java.time.LocalDate.parse(today()).minusDays(daysAgo).toString(), "Pull day")
            store.addExercise(past, "Row", sets)
        }
        val id = store.createWorkout(today(), "Pull day")
        store.addExercise(id, "Row", "")
        val workouts = WorkoutsViewModel(app)
        workouts.open(id)
        compose.setContent {
            NotTheme {
                NotAppUi(TasksViewModel(app), HabitsViewModel(app), NotesViewModel(app), workouts, MutableStateFlow(Tab.Workouts), onTabShown = {})
            }
        }
        compose.waitUntil(5_000) { compose.onAllNodesWithText("26 kg × 10, 10, 8").fetchSemanticsNodes().isNotEmpty() }
        return id
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun lastTimeIsCopiedAsAPlan() {
        val id = openRowDoneTwiceBefore()
        compose.onNodeWithText("Same again").performClick()
        compose.waitUntil(5_000) { app.store.workout(id).exercises.single().lines.size == 3 }
        assertTrue(app.store.workout(id).exercises.single().lines.none { it.done })
        compose.waitUntil(5_000) { compose.onAllNodesWithText("Same again").fetchSemanticsNodes().isEmpty() }
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun aSetIsLoggedAndCorrectedByItsNumbers() {
        val id = openRowDoneTwiceBefore()
        fun sets() = app.store.workout(id).exercises.single().sets
        fun tap(label: String) = compose.onNodeWithContentDescription(label).performScrollTo().performClick()
        compose.onNodeWithText("Add set").performScrollTo().performClick()
        // Last time's first set, one kilo and two reps up, then the same again.
        tap("More weight")
        tap("More reps")
        tap("More reps")
        compose.onNodeWithText("Log set").performScrollTo().performClick()
        compose.waitUntil(5_000) { sets() == "✓ 27kg x 12" }
        compose.onNodeWithText("Log set").performScrollTo().performClick()
        compose.waitUntil(5_000) { sets() == "✓ 27kg x 12\n✓ 27kg x 12" }

        // The number pad: what's typed replaces the number.
        compose.onNodeWithContentDescription("Weight").performScrollTo().performClick()
        compose.onNodeWithContentDescription("Weight").performTextInput("22,5")
        compose.onNodeWithText("Log set").performScrollTo().performClick()
        compose.waitUntil(5_000) { sets().endsWith("\n✓ 22.5kg x 12") }
        tap("Close")

        // Editing keeps the tick.
        compose.onNodeWithText("22.5 kg").performScrollTo().performClick()
        tap("Less reps")
        compose.onNodeWithText("Save").performScrollTo().performClick()
        compose.waitUntil(5_000) { sets().endsWith("\n✓ 22.5kg x 11") }

        // Shorthand stays for those who like it, and is remembered.
        compose.onNodeWithText("Add set").performScrollTo().performClick()
        tap("Type it instead")
        assertTrue(app.screenMemory.typesSets)
        compose.onNode(hasSetTextAction() and hasText("Add set, e.g.", substring = true)).performScrollTo().performTextInput("20kg x 5 x 2")
        compose.onNode(hasSetTextAction() and hasText("20kg x 5 x 2")).performImeAction()
        compose.waitUntil(5_000) { sets().endsWith("✓ 20kg x 5\n✓ 20kg x 5") }
        tap("Enter numbers instead")
        assertTrue(!app.screenMemory.typesSets)
        compose.onNodeWithText("Log set").assertExists()
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun theStatsFollowThePickedTile() {
        openRowDoneTwiceBefore()
        compose.onNodeWithContentDescription("History").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Top set").assertIsSelected()
        compose.onNodeWithText("+2 kg since", substring = true).assertExists()
        compose.onNodeWithText("Volume").performClick().assertIsSelected()
        compose.onNodeWithText("728").assertExists()
        compose.onNodeWithText("+488 kg since", substring = true).assertExists()
    }
}
