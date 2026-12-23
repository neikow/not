package dev.lysen.not

import dev.lysen.not.ui.LocalOpenSearch
import androidx.compose.ui.platform.LocalContext
import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.lysen.not.core.SyncState
import dev.lysen.not.ui.AboveBarHolder
import dev.lysen.not.ui.AboveBarHost
import dev.lysen.not.ui.AddActionHolder
import dev.lysen.not.ui.BottomBar
import dev.lysen.not.ui.LocalAboveBar
import dev.lysen.not.ui.LocalAddAction
import dev.lysen.not.ui.LocalBottomBarHeight
import dev.lysen.not.ui.LocalSideRail
import dev.lysen.not.ui.ReadableColumn
import dev.lysen.not.ui.SideRail
import dev.lysen.not.ui.isFlatWindow
import dev.lysen.not.ui.LocalOpenSettings
import dev.lysen.not.ui.LocalPageShown
import dev.lysen.not.ui.LocalSettingsAttention
import dev.lysen.not.ui.LocalTabGestures
import dev.lysen.not.ui.Pages
import dev.lysen.not.ui.page
import dev.lysen.not.ui.slidePages
import dev.lysen.not.ui.TabGesture
import dev.lysen.not.ui.TabGestures
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.TabItem
import dev.lysen.not.ui.floatingTabBarHeight
import kotlinx.coroutines.flow.StateFlow

/** [holdLabel] says what holding the tab does, for screen readers. */
enum class Tab(val label: String, val icon: Int, val holdLabel: String? = null) {
    Tasks("Tasks", R.drawable.ic_task_alt, "Show lists"),
    Habits("Habits", R.drawable.ic_repeat),
    Notes("Notes", R.drawable.ic_note, "Show folders"),
    Workouts("Workouts", R.drawable.ic_fitness, "Start a workout"),
}

/** What covers the tabs, opened from the buttons at the top right of each. */
private enum class OverTabs { Nothing, Settings, Search }

/** Tasks, Habits, Notes and Workouts under a floating tab bar; Search and Settings open over them from the top right of each. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun NotAppUi(
    tasks: TasksViewModel,
    habits: HabitsViewModel,
    notes: NotesViewModel,
    workouts: WorkoutsViewModel,
    requestedTab: StateFlow<Tab?>,
    onTabShown: () -> Unit,
) {
    val memory = (LocalContext.current.applicationContext as NotApp).screenMemory
    var tab by rememberSaveable { mutableStateOf(memory.tab) }
    LaunchedEffect(tab) { memory.tab = tab }
    var over by rememberSaveable { mutableStateOf(OverTabs.Nothing) }
    // Links from widgets and shortcuts switch tabs.
    val requested by requestedTab.collectAsStateWithLifecycle()
    LaunchedEffect(requested) {
        requested?.let {
            tab = it
            over = OverTabs.Nothing
            onTabShown()
        }
    }
    // A fresh install starts with a few first-run steps.
    val app = LocalContext.current.applicationContext as NotApp
    var firstRun by rememberSaveable { mutableStateOf(FirstRun.needed(app)) }
    // After an update: what changed, once (checked before the first run marks itself done).
    var news by remember { mutableStateOf(WhatsNew.pending(app, freshInstall = firstRun)) }
    if (firstRun) {
        Onboarding(tasks, onDone = { firstRun = false })
        return
    }
    if (news.isNotEmpty()) WhatsNewSheet(news, onDismiss = { news = emptyList() })
    // The app crashed last time: offer to report it (nothing is sent without this).
    var crash by remember { mutableStateOf(CrashReports.pending(app)) }
    crash?.let { report ->
        val context = LocalContext.current
        fun close() {
            CrashReports.forget(app)
            crash = null
        }
        dev.lysen.not.ui.CardDialog(
            title = "not closed unexpectedly",
            onDismiss = ::close,
            buttons = {
                dev.lysen.not.ui.Button("Not now", ::close, kind = dev.lysen.not.ui.ButtonKind.Quiet)
                dev.lysen.not.ui.Button("Report", {
                    Links.open(context, Links.bugReport(BuildConfig.VERSION_NAME, Links.device(), logs = report))
                    close()
                })
            },
        ) {
            dev.lysen.not.ui.Text(
                "Reporting it opens a bug report on GitHub with where the app stopped, which you can read before sending. Nothing is sent otherwise.",
                color = dev.lysen.not.ui.Not.colors.inkMuted,
            )
        }
    }
    // Clear of the camera and of a system bar at the side, when the phone lies on its side.
    Box(Modifier.fillMaxSize().page(Not.colors).windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))) {
        Pages(over, transition = { slidePages(forward = targetState != OverTabs.Nothing) }) { page ->
            if (page != OverTabs.Nothing) BackHandler(LocalPageShown.current) { over = OverTabs.Nothing }
            when (page) {
                OverTabs.Settings -> ReadableColumn { SettingsScreen(tasks, workouts, onBack = { over = OverTabs.Nothing }) }
                OverTabs.Search -> ReadableColumn {
                    SearchScreen(first = tab, onBack = { over = OverTabs.Nothing }) { kind, id ->
                        when (kind) {
                            Tab.Tasks -> tasks.openTask(id)
                            Tab.Habits -> {
                                habits.selectDay(java.time.LocalDate.now())
                                habits.open(id)
                            }
                            Tab.Notes -> notes.open(id)
                            Tab.Workouts -> workouts.open(id)
                        }
                        tab = kind
                        over = OverTabs.Nothing
                    }
                }
                OverTabs.Nothing ->
                    Tabs(tasks, habits, notes, workouts, tab, onTab = { tab = it }, onSettings = { over = OverTabs.Settings }, onSearch = { over = OverTabs.Search })
            }
        }
    }
}

/** The four tabs' screens, with the tab bar and the rest bubble over them. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Tabs(
    tasks: TasksViewModel,
    habits: HabitsViewModel,
    notes: NotesViewModel,
    workouts: WorkoutsViewModel,
    tab: Tab,
    onTab: (Tab) -> Unit,
    onSettings: () -> Unit,
    onSearch: () -> Unit,
) {
    // Timed habits can meet their goal between reloads: recount every half minute.
    val pendingHabits = habits.state.collectAsStateWithLifecycle().value.pending(rememberNow(30_000L))
    val editingNote = notes.state.collectAsStateWithLifecycle().value.openNote != null
    val inWorkout = workouts.state.collectAsStateWithLifecycle().value.openId != null
    // Back from another tab goes to Tasks first, then leaves the app.
    BackHandler(tab != Tab.Tasks && LocalPageShown.current) { onTab(Tab.Tasks) }

    // The note editor gets the whole screen, and typing gets the room the bar would take.
    val showsTabs = !(tab == Tab.Notes && editingNote) && !(tab == Tab.Workouts && inWorkout)
    // On its side, a phone has width to spare and no height: the tabs go beside the page.
    val flat = isFlatWindow()
    val showsBar = showsTabs && !flat && !WindowInsets.isImeVisible
    val barHeight = when {
        showsBar -> floatingTabBarHeight()
        flat -> WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
        else -> 0.dp
    }

    val addAction = remember { AddActionHolder() }
    val aboveBar = remember { AboveBarHolder() }
    val gestures = remember { TabGestures() }
    val openSettings by rememberUpdatedState(onSettings)
    val openSearch by rememberUpdatedState(onSearch)
    // Being offline passes by itself; the server not knowing this phone doesn't.
    val attention = "signed out of sync".takeIf { tasks.state.collectAsStateWithLifecycle().value.sync == SyncState.Unauthorized }
    val items = Tab.entries.map { TabItem(it.label, it.icon, badge = if (it == Tab.Habits) pendingHabits else 0, holdLabel = it.holdLabel) }
    // Tapping the current tab again, or holding any tab, is the screen's to handle
    // (Tasks opens its lists); holding another tab switches to it first.
    fun select(index: Int) = if (index == tab.ordinal) gestures.send(TabGesture.Reselect) else onTab(Tab.entries[index])
    fun hold(index: Int) {
        if (index == tab.ordinal) {
            gestures.send(TabGesture.Hold)
        } else {
            gestures.sendToNext(TabGesture.Hold)
            onTab(Tab.entries[index])
        }
    }
    CompositionLocalProvider(LocalAddAction provides addAction, LocalAboveBar provides aboveBar, LocalTabGestures provides gestures, LocalOpenSettings provides { openSettings() }, LocalOpenSearch provides { openSearch() }, LocalSettingsAttention provides attention, LocalSideRail provides flat) {
    Row(Modifier.fillMaxSize()) {
    androidx.compose.animation.AnimatedVisibility(flat && showsTabs) { SideRail(items, tab.ordinal, ::select, ::hold) }
    Box(Modifier.weight(1f).fillMaxHeight()) {
        CompositionLocalProvider(LocalBottomBarHeight provides barHeight) {
            ReadableColumn { Pages(tab, transition = { slidePages(forward = targetState > initialState) }) { shown ->
                when (shown) {
                    Tab.Tasks -> TasksScreen(tasks, onOpenSettings = onSettings, onOpenHabit = { id ->
                        habits.selectDay(java.time.LocalDate.now())
                        habits.open(id)
                        onTab(Tab.Habits)
                    })
                    Tab.Habits -> HabitsScreen(habits)
                    Tab.Notes -> NotesScreen(notes)
                    Tab.Workouts -> WorkoutsScreen(workouts)
                }
            } }
        }
        // Always as high as over the bar, also while the bar is away (a workout opening, the keyboard).
        val overBar = if (flat) barHeight else floatingTabBarHeight()
        AboveBarHost(aboveBar, Modifier.align(Alignment.BottomCenter).padding(bottom = overBar + 8.dp))
        androidx.compose.animation.AnimatedVisibility(
            showsBar,
            modifier = Modifier.align(Alignment.BottomCenter),
            enter = slideInVertically(spring(0.8f, Spring.StiffnessMediumLow)) { it } + fadeIn(),
            exit = slideOutVertically { it } + fadeOut(),
        ) {
            BottomBar(items, tab.ordinal, ::select, ::hold)
        }
        // Resting, away from the workout (another tab, or the workouts list): a bubble to get back.
        if (!(tab == Tab.Workouts && inWorkout)) {
            RestBubble(workouts.timer, bottomInset = barHeight) {
                workouts.reopenLast()
                onTab(Tab.Workouts)
            }
        }
    }
    }
    }
}
