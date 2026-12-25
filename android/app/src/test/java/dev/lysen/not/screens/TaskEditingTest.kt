package dev.lysen.not.screens

import androidx.activity.OnBackPressedDispatcher
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.longClick
import androidx.compose.ui.geometry.Offset
import androidx.test.core.app.ApplicationProvider
import dev.lysen.not.FirstRun
import dev.lysen.not.HabitsViewModel
import dev.lysen.not.INBOX_ID
import dev.lysen.not.NotApp
import dev.lysen.not.NotAppUi
import dev.lysen.not.NotTheme
import dev.lysen.not.NotesViewModel
import dev.lysen.not.TODAY_ID
import dev.lysen.not.Tab
import dev.lysen.not.TasksViewModel
import dev.lysen.not.WorkoutsViewModel
import dev.lysen.not.monthDays
import dev.lysen.not.today
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.YearMonth
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

/** Dates, undo, reminders and what screen readers hear, through the whole app. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = TestApp::class, qualifiers = "w411dp-h891dp")
class TaskEditingTest {
    @get:Rule val compose = createComposeRule()

    private val app get() = ApplicationProvider.getApplicationContext<NotApp>()
    private val store get() = app.store

    /** What the system's Back goes to. */
    private var back: OnBackPressedDispatcher? = null

    private fun showApp(tab: Tab = Tab.Tasks): TasksViewModel {
        FirstRun.done(app)
        val tasks = TasksViewModel(app).also { it.select(INBOX_ID) }
        compose.setContent {
            back = LocalOnBackPressedDispatcherOwner.current?.onBackPressedDispatcher
            NotTheme { NotAppUi(tasks, HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(tab), onTabShown = {}) }
        }
        compose.waitForIdle()
        return tasks
    }

    private fun shows(text: String) = compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()
    private fun waitFor(text: String) = compose.waitUntil(5_000) { shows(text) }
    private fun inbox() = store.viewOutline(INBOX_ID, today()).open.map { it.task.title }

    // ---- Process Inbox ----

    @Test
    fun processingTheInboxGoesBackAChoiceAtATime() {
        val second = store.addTask(INBOX_ID, "Second", today())
        val first = store.addTask(INBOX_ID, "First", today())
        showApp()
        waitFor("Process")
        compose.onNodeWithText("Process").performClick()
        waitFor("1 of 2")
        assertTrue("nothing to take back yet", !shows("Undo"))
        compose.onNodeWithText("Delete").performClick()
        waitFor("2 of 2")
        compose.waitForIdle()
        assertEquals(listOf("Second"), inbox())
        // A skip changes nothing: going back over it must leave the deletion alone.
        compose.onNodeWithText("Skip").performClick()
        waitFor("The one you skipped is still here.")
        compose.waitForIdle()
        assertTrue("one was left in the Inbox", !shows("All sorted"))
        compose.onNodeWithText("Back").performClick()
        waitFor("2 of 2")
        compose.waitForIdle()
        assertEquals(listOf("Second"), inbox())
        compose.onNodeWithText("Undo").performClick()
        waitFor("1 of 2")
        assertEquals("First", store.taskById(first).title)
        assertEquals(listOf("First", "Second"), inbox())
        assertTrue("back at the start", !shows("Undo"))
        // The card's check, over the same one in the list.
        compose.onAllNodesWithContentDescription("First").onLast().performClick()
        waitFor("2 of 2")
        compose.waitForIdle()
        assertNotNull(store.taskById(first).completedAt)
        // Leaving the picker without a day stays on the task.
        compose.onNodeWithText("Pick a day…").performClick()
        waitFor("No date")
        compose.onNodeWithText("Cancel").performClick()
        compose.waitUntil(5_000) { !shows("No date") }
        assertTrue(shows("2 of 2"))
        compose.onNodeWithText("Pick a day…").performClick()
        waitFor("Someday")
        compose.onNodeWithText("Someday").performClick()
        waitFor("All sorted")
        assertTrue(store.taskById(second).someday)
    }

    // ---- Undo ----

    @Test
    fun undoStaysAWhileButGoesWithTheNextChange() {
        val milk = store.addTask(INBOX_ID, "Buy milk", today())
        val tasks = showApp()
        tasks.toggle(store.taskById(milk))
        waitFor("Undo")
        compose.mainClock.advanceTimeBy(6_000)
        assertTrue("still there after the old 4 seconds", shows("Undo"))
        // Something newer: Undo would take that back instead of what the toast says.
        store.addTask(INBOX_ID, "Call the bank", today())
        compose.waitUntil(5_000) { !shows("Undo") }
        assertNotNull(store.taskById(milk).completedAt)
    }

    @Test
    fun aToastTakesThePlaceOfTheInboxsButton() {
        val milk = store.addTask(INBOX_ID, "Buy milk", today())
        store.addTask(INBOX_ID, "Buy bread", today())
        val tasks = showApp()
        waitFor("Process")
        val button = compose.onNodeWithText("Process").fetchSemanticsNode().boundsInRoot
        tasks.toggle(store.taskById(milk))
        waitFor("Undo")
        compose.waitUntil(5_000) { !shows("Process") }
        compose.waitForIdle()
        val undo = compose.onNodeWithText("Undo").fetchSemanticsNode().boundsInRoot
        assertTrue("$undo is where $button was", undo.center.y in button.top..button.bottom)
        // Taken back: the toast goes, the button returns.
        compose.onNodeWithText("Undo").performClick()
        waitFor("Process")
    }

    @Test
    fun processGoesIntoTheTabBarWhenSwitchingTabs() {
        store.addTask(INBOX_ID, "Buy milk", today())
        showApp()
        waitFor("Process")
        compose.waitForIdle()
        fun process() = compose.onAllNodesWithText("Process").fetchSemanticsNodes().firstOrNull()?.boundsInRoot
        val button = process()!!
        compose.mainClock.autoAdvance = false
        compose.onNodeWithText("Habits").performClick()
        val seen = (0 until 60).mapNotNull {
            compose.mainClock.advanceTimeByFrame()
            process()
        }
        assertTrue("moves over several frames, not gone at once: ${seen.size}", seen.map { it.top }.distinct().size > 5)
        assertTrue("goes down, towards the bar", seen.zipWithNext().all { (a, b) -> b.top >= a.top } && seen.last().top > button.top)
        assertEquals("only down, not sideways with the page", button.left, seen.last().left, 1f)
        assertNull("then it's gone", process())
        compose.mainClock.autoAdvance = true
        compose.onNodeWithText("Tasks").performClick()
        waitFor("Process")
        compose.waitForIdle()
        assertEquals("and back in its place", button, process())
        compose.onNodeWithText("Process").performClick()
        waitFor("1 of 1")
    }

    @Test
    fun aSecondChangeReplacesTheFirstsToast() {
        val milk = store.addTask(INBOX_ID, "Buy milk", today())
        val bread = store.addTask(INBOX_ID, "Buy bread", today())
        val tasks = showApp()
        tasks.toggle(store.taskById(milk))
        waitFor("“Buy milk” done")
        tasks.toggle(store.taskById(bread))
        waitFor("“Buy bread” done")
        compose.onNodeWithText("Undo").performClick()
        compose.waitUntil(5_000) { store.taskById(bread).completedAt == null }
        assertNotNull(store.taskById(milk).completedAt)
    }

    @Test
    fun theListsMenuUndoesOnceTheToastIsGone() {
        val milk = store.addTask(INBOX_ID, "Buy milk", today())
        val tasks = showApp()
        tasks.toggle(store.taskById(milk))
        waitFor("Undo")
        compose.mainClock.advanceTimeBy(12_000)
        compose.waitUntil(5_000) { !shows("Undo") }
        compose.onNodeWithContentDescription("Sort:", substring = true).performClick()
        compose.onNodeWithText("Undo last change").performClick()
        compose.waitUntil(5_000) { store.taskById(milk).completedAt == null }
        waitFor("Undone")
    }

    // ---- dates ----

    private fun described(date: LocalDate) = date.format(DateTimeFormatter.ofLocalizedDate(FormatStyle.FULL))
    private fun openWhen(tasks: TasksViewModel, id: String, chip: String) {
        tasks.openTask(id)
        waitFor(chip)
        compose.onAllNodesWithText(chip).onLast().performClick()
        compose.waitForIdle()
    }

    @Test
    fun theCalendarOpensOnTheTasksDayAndKeepsItsTimeDeadlineAndRepeat() {
        // Mid-month, so the next day is in the same one.
        val day = LocalDate.now().plusMonths(2).withDayOfMonth(14)
        val id = store.addTask(INBOX_ID, "Rent", today())
        store.setSchedule(id, day.toString(), 540u, day.plusDays(9).toString(), false, "FREQ=MONTHLY")
        val tasks = showApp()
        openWhen(tasks, id, dev.lysen.not.scheduleLabel(day.toString(), 540u, "FREQ=MONTHLY")!!)
        compose.onNodeWithText("When").assertIsDisplayed()
        compose.onNodeWithContentDescription(described(day)).assertIsSelected()
        compose.onNodeWithContentDescription(described(day.plusDays(1))).performScrollTo().performClick()
        compose.onNodeWithText("Save").performClick()
        compose.waitUntil(5_000) { store.taskById(id).start == day.plusDays(1).toString() }
        val saved = store.taskById(id)
        assertEquals(540u, saved.time)
        assertEquals(day.plusDays(9).toString(), saved.deadline)
        assertNotNull(saved.repeat)
    }

    @Test
    fun aDeadlineIsPickedOnTheCalendar() {
        val id = store.addTask(INBOX_ID, "Taxes", today())
        val tasks = showApp()
        openWhen(tasks, id, "Deadline")
        compose.onNodeWithContentDescription("Next month").performClick()
        val day = LocalDate.now().plusMonths(1).withDayOfMonth(15)
        compose.onNodeWithContentDescription(described(day)).performScrollTo().performClick()
        compose.onNodeWithText("Save").performClick()
        compose.waitUntil(5_000) { store.taskById(id).deadline == day.toString() }
        assertNull(store.taskById(id).start)
    }

    @Test
    fun wordsWithoutADateSaySoInsteadOfClearingTheDate() {
        val day = LocalDate.now().plusMonths(2).toString()
        val id = store.addTask(INBOX_ID, "Rent", today())
        store.setSchedule(id, day, null, null, false, null)
        val tasks = showApp()
        openWhen(tasks, id, dev.lysen.not.scheduleLabel(day, null, null)!!)
        compose.onAllNodes(hasSetTextAction()).onLast().performTextInput("whenever")
        compose.onNodeWithText("Save").performClick()
        compose.onNodeWithText("No date in “whenever”").assertIsDisplayed()
        assertEquals(day, store.taskById(id).start)
    }

    // ---- quick add ----

    @Test
    fun quickAddKeepsWhatWasTypedUntilItIsAdded() {
        showApp()
        compose.onNodeWithContentDescription("New task").performClick()
        compose.onNode(hasSetTextAction()).performTextInput("Call mum tomorrow")
        compose.waitForIdle()
        compose.runOnUiThread { back!!.onBackPressed() }
        compose.waitUntil(5_000) { compose.onAllNodes(hasSetTextAction()).fetchSemanticsNodes().isEmpty() }
        assertTrue("closing adds nothing", inbox().isEmpty())
        compose.onNodeWithContentDescription("New task").performClick()
        waitFor("Call mum tomorrow")
        compose.onNodeWithContentDescription("Add").performClick()
        compose.waitUntil(5_000) { store.searchTasks("Call mum", 5u).size == 1 }
        compose.waitForIdle()
        assertNull("added: nothing left to keep", app.screenMemory.draft)
    }

    // ---- a phone on its side ----

    @Test
    @Config(qualifiers = "w891dp-h411dp-land")
    fun onItsSideTheTabsAndProcessLeaveTheListClear() {
        for (i in 1..8) store.addTask(INBOX_ID, "Task $i", today())
        showApp()
        waitFor("Process")
        val root = compose.onRoot().fetchSemanticsNode().boundsInRoot
        val row = compose.onNodeWithText("Task 8").fetchSemanticsNode().boundsInRoot
        for (tab in listOf("Tasks", "Habits", "Notes", "Workouts")) {
            val bounds = compose.onNodeWithText(tab).fetchSemanticsNode().boundsInRoot
            assertTrue("$tab is beside the list", bounds.right <= row.left)
            assertTrue("$tab is in view", bounds.bottom <= root.bottom && bounds.height > 0)
        }
        assertTrue("above the list", compose.onNodeWithText("Process").fetchSemanticsNode().boundsInRoot.bottom <= row.top + 1)
        compose.onNodeWithText("Process").performClick()
        waitFor("1 of 8")
    }

    // ---- the sheet ----

    @Test
    fun enterInTheTitleStartsTheNote() {
        val id = store.addTask(INBOX_ID, "Call", today())
        val tasks = showApp()
        tasks.openTask(id)
        waitFor("Add subtask")
        assertTrue("no empty note in the way", !shows("Note"))
        val title = compose.onAllNodes(hasSetTextAction()).onFirst()
        title.performTextInput(" Sam")
        title.performImeAction()
        waitFor("Note")
        compose.waitUntil(5_000) { store.taskById(id).title == "Call Sam" }
        compose.onNode(hasSetTextAction() and isFocused()).performTextInput("After lunch")
        compose.waitUntil(5_000) { store.taskById(id).notes == "After lunch" }
        assertEquals("Call Sam", store.taskById(id).title)
    }

    private fun subtasks(id: String) = store.subtasks(id).map { it.title }

    @Test
    fun subtasksAreRenamedMovedAndDeletedInTheSheet() {
        val id = store.addTask(INBOX_ID, "Trip", today())
        for (title in listOf("Tikets", "Hotel", "Bags")) store.addTask(id, title, today())
        val tasks = showApp()
        tasks.openTask(id)
        waitFor("Add subtask")

        compose.onAllNodesWithText("Tikets").onLast().performClick()
        val field = compose.onNode(hasSetTextAction() and isFocused())
        field.performTextReplacement("Tickets")
        field.performImeAction()
        compose.waitUntil(5_000) { subtasks(id) == listOf("Tickets", "Hotel", "Bags") }

        fun hold(title: String) = compose.onAllNodesWithText(title).onLast().performTouchInput { longClick() }
        hold("Tickets")
        compose.onNodeWithText("Move down").performClick()
        compose.waitUntil(5_000) { subtasks(id) == listOf("Hotel", "Tickets", "Bags") }
        compose.waitForIdle()
        hold("Bags")
        assertTrue("it's the last", !shows("Move down"))
        compose.onNodeWithText("Move up").performClick()
        compose.waitUntil(5_000) { subtasks(id) == listOf("Hotel", "Bags", "Tickets") }
        compose.waitForIdle()

        hold("Bags")
        compose.onAllNodesWithText("Delete").onLast().performClick()
        compose.waitUntil(5_000) { subtasks(id) == listOf("Hotel", "Tickets") }
        waitFor("Undo")
        assertEquals("the sheet stays open", id, tasks.state.value.openTask?.id)
        compose.onNodeWithText("Undo").performClick()
        compose.waitUntil(5_000) { subtasks(id) == listOf("Hotel", "Bags", "Tickets") }
        compose.waitForIdle()

        hold("Hotel")
        compose.onNodeWithText("Open").performClick()
        compose.waitUntil(5_000) { tasks.state.value.openTask?.title == "Hotel" }
    }

    @Test
    fun whatWasTypedForSubtasksIsKeptWhenTheSheetCloses() {
        val id = store.addTask(INBOX_ID, "Trip", today())
        store.addTask(id, "Hotl", today())
        val tasks = showApp()
        tasks.openTask(id)
        waitFor("Add subtask")
        compose.onAllNodesWithText("Hotl").onLast().performClick()
        compose.onNode(hasSetTextAction() and isFocused()).performTextReplacement("Hotel")
        // Going on to another field keeps it too.
        compose.onNode(hasSetTextAction() and hasText("Add subtask")).performClick()
        compose.waitUntil(5_000) { subtasks(id) == listOf("Hotel") }
        compose.onNode(hasSetTextAction() and isFocused()).performTextInput("Passport")
        // Above the sheet: a tap there closes it.
        compose.onAllNodes(isRoot()).onLast().performTouchInput { click(Offset(20f, 20f)) }
        compose.waitUntil(5_000) { tasks.state.value.openTask == null }
        assertEquals(listOf("Hotel", "Passport"), subtasks(id))
    }

    @Test
    fun whatIsSetLeavesMoreForAChip() {
        val id = store.addTask(INBOX_ID, "Call", today())
        val tasks = showApp()
        tasks.openTask(id)
        waitFor("More")
        compose.onNodeWithText("More").performClick()
        compose.onNodeWithText("Priority").performClick()
        compose.onNodeWithText("High").performClick()
        compose.waitUntil(5_000) { store.taskById(id).priority == 3u.toUByte() }
        waitFor("High")
        compose.onNodeWithText("More").performClick()
        waitFor("Make subtask")
        assertTrue("set already: its chip changes it", !shows("Priority"))
    }

    @Test
    fun aMonthIsAlwaysSixWeeksFromMonday() {
        for (month in listOf(YearMonth.of(2026, 2), YearMonth.of(2026, 11), YearMonth.of(2028, 2))) {
            val days = monthDays(month)
            assertEquals(42, days.size)
            assertEquals(DayOfWeek.MONDAY, days.first().dayOfWeek)
            assertTrue(month.atDay(1) in days.take(7) && month.atEndOfMonth() in days)
        }
    }

    // ---- reminders ----

    @Test
    fun eachTasksReminderHasItsOwnTap() {
        val a = app.reminders.openTask("1@1")
        assertNotEquals(a, app.reminders.openTask("2@1"))
        assertEquals(a, app.reminders.openTask("1@1"))
    }

    @Test
    fun aReminderForATaskThatIsGoneShowsToday() {
        val id = store.addTask(INBOX_ID, "Old", today())
        store.deleteItem(id)
        val tasks = TasksViewModel(app)
        tasks.openFromReminder(id)
        assertEquals(TODAY_ID, tasks.state.value.selectedViewId)
        assertNull(tasks.state.value.error)
    }

    // ---- screen readers ----

    @Test
    fun aTasksCheckSaysWhichTaskAndItsRowOffersTheSwipes() {
        val id = store.addTask(INBOX_ID, "Buy milk", today())
        store.setPriority(id, 3u)
        showApp()
        compose.onNode(isToggleable() and hasContentDescription("Buy milk, high priority")).assertIsDisplayed()
        val row = compose.onNode(SemanticsMatcher.keyIsDefined(SemanticsActions.CustomActions) and androidx.compose.ui.test.hasText("Buy milk"))
        val actions = row.fetchSemanticsNode().config[SemanticsActions.CustomActions]
        assertEquals(listOf("Complete", "Delete"), actions.map { it.label })
        compose.runOnIdle { actions.first().action() }
        compose.waitUntil(5_000) { store.taskById(id).completedAt != null }
    }

    @Test
    fun habitChoicesSayWhatIsPicked() {
        val id = store.createHabit("Water", 8u, dev.lysen.not.core.everyDay())
        store.logHabit(id, today(), 2)
        showApp(Tab.Habits)
        waitFor("Water")
        compose.onNode(isToggleable() and hasContentDescription("Water, 2 of 8")).assertIsDisplayed()
        compose.onNodeWithText("Water").performClick()
        waitFor("Per day")
        compose.onNode(isSelectable() and androidx.compose.ui.test.hasText("Per day")).assertIsSelected()
        val monday = compose.onNodeWithContentDescription("Monday").fetchSemanticsNode()
        assertEquals(androidx.compose.ui.state.ToggleableState.On, monday.config[SemanticsProperties.ToggleableState])
    }
}
