package dev.lysen.not

import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.ui.focus.FocusDirection
import dev.lysen.not.core.stepWeight
import dev.lysen.not.core.setLine
import dev.lysen.not.core.NextSet
import dev.lysen.not.ui.swipeActions
import kotlinx.coroutines.flow.collectLatest
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.semantics.selected
import dev.lysen.not.ui.animateClay
import dev.lysen.not.ui.page
import dev.lysen.not.ui.ringBrush
import dev.lysen.not.ui.ButtonDepth
import dev.lysen.not.ui.clay
import androidx.compose.foundation.border
import dev.lysen.not.ui.OnTabGesture
import dev.lysen.not.ui.TabGesture
import android.Manifest
import android.app.DatePickerDialog
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.ui.draw.scale
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.scaleOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.shrinkVertically
import androidx.compose.ui.draw.rotate
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.lysen.not.core.CatalogExercise
import dev.lysen.not.core.ExerciseLog
import dev.lysen.not.core.SetLine
import dev.lysen.not.core.Workout
import dev.lysen.not.core.WorkoutPin
import dev.lysen.not.core.WorkoutExercise
import dev.lysen.not.core.WorkoutSummary
import dev.lysen.not.core.expandSets
import dev.lysen.not.core.parseSets
import dev.lysen.not.core.exerciseName
import dev.lysen.not.core.exerciseOtherName
import java.util.Locale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.WindowInsets
import dev.lysen.not.ui.AboveBar
import androidx.compose.foundation.layout.widthIn
import dev.lysen.not.ui.ReadableWidth
import dev.lysen.not.ui.AddAction
import dev.lysen.not.ui.Button
import dev.lysen.not.ui.ButtonKind
import dev.lysen.not.ui.CardDialog
import dev.lysen.not.ui.Divider
import dev.lysen.not.ui.EmptyState
import dev.lysen.not.ui.Field
import dev.lysen.not.ui.Icon
import dev.lysen.not.ui.IconButton
import dev.lysen.not.ui.LargeTitleScreen
import dev.lysen.not.ui.ListAndPage
import dev.lysen.not.ui.LocalPageShown
import dev.lysen.not.ui.morphs
import dev.lysen.not.ui.LocalBottomBarHeight
import dev.lysen.not.ui.Menu
import dev.lysen.not.ui.MenuItem
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.RoundCheck
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import dev.lysen.not.ui.reorderable
import dev.lysen.not.ui.reorderHandle
import dev.lysen.not.ui.rememberReorderState
import dev.lysen.not.ui.Sheet
import dev.lysen.not.ui.Text
import dev.lysen.not.ui.ToastHost
import dev.lysen.not.ui.ToastState
import dev.lysen.not.ui.pressable
import dev.lysen.not.ui.SwipeAction
import dev.lysen.not.ui.SwipeRow
import kotlinx.coroutines.delay
import java.time.LocalDate
import java.time.format.DateTimeFormatter
import java.time.temporal.ChronoUnit

/** Sessions, latest first; opening one shows its exercises. */
@Composable
fun WorkoutsScreen(viewModel: WorkoutsViewModel) {
    val state by viewModel.state.collectAsStateWithLifecycle()
    val toasts = remember { ToastState() }
    val app = androidx.compose.ui.platform.LocalContext.current.applicationContext as NotApp
    var starting by remember { mutableStateOf(false) }
    // What the pin sheet is open for.
    var pinning by remember { mutableStateOf<PinTarget?>(null) }

    LaunchedEffect(Unit) {
        viewModel.undoables.collectLatest { undoable ->
            toasts.offerUndo(app, undoable.message, viewModel::undo)
        }
    }

    val open = state.open
    // Kept here so the list is where it was on the way back from a workout.
    val listState = rememberLazyListState()
    // Tapping Workouts again goes back into today's session, if there is one; holding it offers
    // the ways to start one.
    OnTabGesture { gesture ->
        val todays = state.workouts.firstOrNull { it.date == state.today.toString() }
        when {
            gesture == TabGesture.Reselect && todays != null -> viewModel.open(todays.id)
            // With nothing to repeat, the sheet would only offer an empty workout; a stray
            // re-tap shouldn't make one, a deliberate hold can.
            state.workouts.none { it.exerciseNames.isNotEmpty() } -> if (gesture == TabGesture.Hold) viewModel.newWorkout()
            else -> starting = true
        }
    }
    Box(Modifier.fillMaxSize()) {
        ListAndPage(open?.id) { id -> if (id != null) {
            BackHandler(LocalPageShown.current) { viewModel.open(null) }
            // On its way out it's no longer the open one.
            var last by remember { mutableStateOf<Workout?>(null) }
            val workout = open?.takeIf { it.id == id }?.also { last = it } ?: last
            if (workout != null) WorkoutEditor(workout, state, viewModel, onPin = { pinning = it })
        } else Box(Modifier.fillMaxSize()) {
            val last = state.workouts.firstOrNull { it.exerciseNames.isNotEmpty() }
            AddAction(
                "New workout",
                holdLabel = if (last != null) "Repeat last workout" else null,
                onHold = last?.let { { viewModel.repeat(it.id) } },
            ) { if (last != null) starting = true else viewModel.newWorkout() }
            WorkoutList(state, viewModel, listState, onPin = { pinning = it })
            val pins = state.pins
            AboveBar("pins", pins.isNotEmpty()) {
                PinBar(
                    pins,
                    onStart = viewModel::startPinned,
                    onEdit = { pinning = PinTarget(it.title) },
                    onUnpin = { viewModel.unpin(it.title) },
                    modifier = Modifier.widthIn(max = ReadableWidth).padding(bottom = 2.dp),
                )
            }
        } }
        ToastHost(
            toasts,
            Modifier.align(Alignment.BottomCenter).imePadding().padding(bottom = LocalBottomBarHeight.current + 8.dp + when {
                open != null -> 72.dp
                state.pins.isNotEmpty() -> PinBarHeight
                else -> 0.dp
            }),
        )
    }

    if (starting) StartSheet(state, viewModel, onPin = { pinning = it }, onDismiss = { starting = false })
    pinning?.let { target ->
        PinSheet(target, state.pins, viewModel, onDismiss = { pinning = null })
    }
    state.error?.let {
        CardDialog(
            title = "Something went wrong",
            onDismiss = viewModel::dismissError,
            buttons = { Button("OK", viewModel::dismissError) },
        ) { Text(it, color = Not.colors.inkMuted) }
    }
}

// ---- list ----------------------------------------------------------------------------------------

@Composable
private fun WorkoutList(state: WorkoutsState, viewModel: WorkoutsViewModel, listState: LazyListState, onPin: (PinTarget) -> Unit) {
    LargeTitleScreen(
        title = "Workouts",
        state = listState,
        // Room for the pins above the tab bar, so the last card can scroll clear of them.
        bottomPadding = LocalBottomBarHeight.current + if (state.pins.isEmpty()) 0.dp else PinBarHeight,
    ) {
        if (state.workouts.isEmpty()) {
            item(key = "empty") {
                EmptyState(R.drawable.ic_fitness, "No workouts yet", "Tap + when you start.")
            }
        }
        items(state.workouts, key = { it.id }) { w ->
            WorkoutCard(w, state.today, viewModel, state.pins.has(w.title), onPin, Modifier.animateItem().padding(horizontal = 16.dp, vertical = 5.dp))
        }
    }
}

@Composable
private fun WorkoutCard(w: WorkoutSummary, today: LocalDate, viewModel: WorkoutsViewModel, pinned: Boolean, onPin: (PinTarget) -> Unit, modifier: Modifier) {
    val colors = Not.colors
    val haptics = LocalHapticFeedback.current
    var menu by remember { mutableStateOf(false) }
    // Right starts a new workout from this one, left deletes it (with Undo).
    SwipeRow(
        start = if (w.exerciseNames.isEmpty()) null else SwipeAction("Repeat", R.drawable.ic_repeat, colors.accent, colors.onAccent) {
            haptics.performHapticFeedback(HapticFeedbackType.Confirm)
            viewModel.repeat(w.id)
        },
        end = SwipeAction("Delete", R.drawable.ic_delete, colors.danger, Color.White, dismisses = true) {
            haptics.performHapticFeedback(HapticFeedbackType.Confirm)
            viewModel.delete(w)
        },
        modifier = modifier.clip(RoundedCornerShape(22.dp)),
    ) {
    Box {
        Column(
            Modifier
                .fillMaxWidth()
                .morphs(w.id)
                .pressable({ viewModel.open(w.id) }, pressedScale = 0.98f, onLongClick = { menu = true })
                .swipeActions()
                .clay(colors.clay.card, RoundedCornerShape(24.dp))
                .padding(horizontal = 18.dp, vertical = 16.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(w.title.ifEmpty { dayLabel(w.date, today) }, style = Not.type.heading, maxLines = 1, modifier = Modifier.weight(1f))
                if (w.setCount > 0u) Text("${w.setCount} sets", style = Not.type.caption, color = colors.inkFaint)
            }
            Text(
                w.exerciseNames.joinToString(" · ").ifEmpty { "No exercises yet" },
                style = Not.type.caption.merge(fontSize = Not.type.caption.fontSize.times(1.1f), lineHeight = Not.type.caption.lineHeight.times(1.1f)),
                color = colors.inkMuted,
                maxLines = 2,
            )
            if (w.title.isNotEmpty()) Text(dayLabel(w.date, today), style = Not.type.caption, color = colors.inkFaint, modifier = Modifier.padding(top = 2.dp))
        }
        Menu(menu, onDismiss = { menu = false }) {
            if (w.exerciseNames.isNotEmpty()) {
                MenuItem("Repeat today", icon = R.drawable.ic_repeat, onClick = {
                    menu = false
                    viewModel.repeat(w.id)
                })
            }
            MenuItem(if (pinned) "Edit pin…" else "Pin…", icon = R.drawable.ic_pin, onClick = {
                menu = false
                onPin(PinTarget(w.title, w.id))
            })
            MenuItem("Delete", icon = R.drawable.ic_delete, danger = true, onClick = {
                menu = false
                viewModel.delete(w)
            })
        }
    }
    }
}

/**
 * What + opens: start empty, repeat a named workout (they're the routines, so they lead), or one of
 * the recent unnamed sessions, folded away until asked for.
 */
@Composable
private fun StartSheet(state: WorkoutsState, viewModel: WorkoutsViewModel, onPin: (PinTarget) -> Unit, onDismiss: () -> Unit) {
    val past = state.workouts.filter { it.exerciseNames.isNotEmpty() }
    // The latest of each name, then of each unnamed set of exercises; both latest first.
    val named = past.filter { it.title.isNotBlank() }.distinctBy { it.title.trim().lowercase() }
    val recent = past.filter { it.title.isBlank() }.distinctBy { it.exerciseNames }.take(8)
    // With no routines yet, there's nothing to fold the recent ones under.
    var showsRecent by remember { mutableStateOf(named.isEmpty()) }
    val chevron by animateFloatAsState(if (showsRecent) 180f else 0f, label = "chevron")
    Sheet(onDismiss) { close ->
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 12.dp).padding(bottom = 16.dp)) {
            Text("Start a workout", style = Not.type.title, modifier = Modifier.padding(start = 14.dp, top = 4.dp, bottom = 12.dp))
            SheetRow(R.drawable.ic_add, "Empty workout", accent = true) {
                viewModel.newWorkout()
                close()
            }
            named.forEach { w ->
                val title = w.title.trim()
                val pinned = state.pins.has(title)
                SheetRow(R.drawable.ic_repeat, title, detail = dayLabel(w.date, state.today), trailing = {
                    IconButton(R.drawable.ic_pin, if (pinned) "Edit the pin of $title" else "Pin $title", {
                        onPin(PinTarget(title, w.id))
                        close()
                    }, tint = if (pinned) Not.colors.accentInk else Not.colors.inkFaint)
                }) {
                    viewModel.repeat(w.id)
                    close()
                }
            }
            if (recent.isNotEmpty()) {
                if (named.isNotEmpty()) {
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .clip(CircleShape)
                            .pressable({ showsRecent = !showsRecent }, pressedScale = 0.98f)
                            .heightIn(min = 44.dp)
                            .padding(horizontal = 14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text("Recent", style = Not.type.label, color = Not.colors.inkMuted)
                        Text(recent.size.toString(), style = Not.type.label, color = Not.colors.inkFaint)
                        Icon(
                            R.drawable.ic_expand_more,
                            if (showsRecent) "Hide recent" else "Show recent",
                            tint = Not.colors.inkFaint,
                            size = 20.dp,
                            modifier = Modifier.rotate(chevron),
                        )
                    }
                }
                AnimatedVisibility(showsRecent, enter = expandVertically() + fadeIn(), exit = shrinkVertically() + fadeOut()) {
                    Column {
                        recent.forEach { w ->
                            // "+1" keeps sessions that differ past the third exercise apart.
                            val more = w.exerciseNames.size - 3
                            val label = w.exerciseNames.take(3).joinToString(", ") + if (more > 0) " +$more" else ""
                            SheetRow(R.drawable.ic_history, label, detail = dayLabel(w.date, state.today)) {
                                viewModel.repeat(w.id)
                                close()
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun SheetRow(icon: Int, title: String, detail: String? = null, accent: Boolean = false, trailing: (@Composable () -> Unit)? = null, onClick: () -> Unit) {
    val colors = Not.colors
    Row(
        Modifier
            .fillMaxWidth()
            .clip(CircleShape)
            .pressable(onClick, pressedScale = 0.98f)
            .heightIn(min = 52.dp)
            .padding(start = 14.dp, end = if (trailing == null) 14.dp else 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, null, tint = if (accent) colors.accentInk else colors.inkMuted)
        Spacer(Modifier.width(14.dp))
        Text(title, style = Not.type.body, color = if (accent) colors.accentInk else colors.ink, maxLines = 1, modifier = Modifier.weight(1f))
        if (detail != null) Text(detail, style = Not.type.caption, color = colors.inkFaint, modifier = Modifier.padding(start = 8.dp))
        trailing?.invoke()
    }
}

// ---- editor --------------------------------------------------------------------------------------

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun WorkoutEditor(workout: Workout, state: WorkoutsState, viewModel: WorkoutsViewModel, onPin: (PinTarget) -> Unit) {
    val colors = Not.colors
    val context = LocalContext.current
    var menu by remember { mutableStateOf(false) }
    var title by remember(workout.id) { mutableStateOf(workout.title) }
    var titleFocused by remember { mutableStateOf(false) }
    var newExercise by remember { mutableStateOf("") }
    // Focus moves to a new exercise's sets field once it shows up.
    var focusSetsOf by remember { mutableStateOf<String?>(null) }
    var history by remember { mutableStateOf<String?>(null) }
    val addFocus = remember { FocusRequester() }
    val listState = rememberLazyListState()
    // Hold an exercise to drag it up or down the session.
    val reorder = rememberReorderState(listState, workout.exercises) { it.id }

    // Back while typing (a name, sets, the title) ends the edit, which saves it; only the next back
    // leaves the workout. Registered after the screen's own handler, so it goes first.
    var editing by remember { mutableStateOf(false) }
    val focusManager = LocalFocusManager.current
    val shown = LocalPageShown.current
    BackHandler(enabled = editing && shown) { focusManager.clearFocus() }
    LaunchedEffect(shown) { if (!shown) focusManager.clearFocus() }

    LaunchedEffect(workout.title) { if (!titleFocused) title = workout.title }
    LaunchedEffect(workout.id) { if (workout.exercises.isEmpty()) addFocus.requestFocus() }

    val restAtTop by viewModel.timer.atTop.collectAsStateWithLifecycle()
    val density = LocalDensity.current
    var restHeight by remember { mutableStateOf(56.dp) }
    Box(Modifier.fillMaxSize().morphs(workout.id, page = true).page(colors)) {
        Column(Modifier.fillMaxSize().onFocusChanged { editing = it.hasFocus }) {
            Row(
                Modifier.fillMaxWidth().statusBarsPadding().height(56.dp).padding(horizontal = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(R.drawable.ic_arrow_back, "Back", {
                    // Saves what's being typed first: whether anything changed decides if a new workout stays.
                    focusManager.clearFocus()
                    viewModel.open(null)
                })
                // The date takes what's left: with the rest timer here too, a long date shortens.
                Box(Modifier.weight(1f)) { Row(
                    Modifier
                        .clip(CircleShape)
                        .pressable({
                            val d = runCatching { LocalDate.parse(workout.date) }.getOrDefault(state.today)
                            DatePickerDialog(context, { _, y, m, day ->
                                viewModel.update(workout, date = LocalDate.of(y, m + 1, day).toString())
                            }, d.year, d.monthValue - 1, d.dayOfMonth).show()
                        }, onClickLabel = "Change date")
                        .padding(horizontal = 10.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Icon(R.drawable.ic_calendar, null, tint = colors.inkMuted, size = 18.dp)
                    Text(
                        dayLabel(workout.date, state.today, long = true),
                        style = Not.type.label,
                        color = colors.inkMuted,
                        maxLines = 1,
                    )
                } }
                // At the top it lives in the header: no room taken from the exercises, and the keyboard
                // never covers it.
                if (restAtTop) RestBar(viewModel, Modifier, compact = true)
                Box {
                    IconButton(R.drawable.ic_more_vert, "More", { menu = true })
                    Menu(menu, onDismiss = { menu = false }) {
                        MenuItem(if (state.pins.has(workout.title)) "Edit pin…" else "Pin…", icon = R.drawable.ic_pin, onClick = {
                            menu = false
                            onPin(PinTarget(workout.title, workout.id))
                        })
                        MenuItem("Delete workout", icon = R.drawable.ic_delete, danger = true, onClick = {
                            menu = false
                            state.workouts.firstOrNull { it.id == workout.id }?.let(viewModel::delete)
                        })
                    }
                }
            }
            LazyColumn(
                Modifier.weight(1f).imePadding(),
                state = listState,
                // Room to scroll the last of it clear of the Rest pill, however big its text makes it.
                contentPadding = PaddingValues(
                    bottom = 24.dp + if (restAtTop) 0.dp else restHeight + 24.dp + WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding(),
                ),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                item(key = "title") {
                    Row(
                        Modifier.fillMaxWidth().padding(horizontal = 24.dp).padding(bottom = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(16.dp),
                    ) {
                        // Untitled sessions are known by their date: shown as a real title, not a hint.
                        Field(
                            title,
                            { title = it },
                            if (titleFocused) "Name this workout" else dayLabel(workout.date, state.today),
                            style = Not.type.display,
                            placeholderColor = if (titleFocused) colors.inkFaint else colors.ink,
                            onDone = { viewModel.update(workout, title = title) },
                            modifier = Modifier
                                .weight(1f)
                                .onFocusChanged {
                                    if (titleFocused && !it.isFocused && title != workout.title) viewModel.update(workout, title = title)
                                    titleFocused = it.isFocused
                                },
                        )
                        // Typing a name gets the whole line.
                        if (workout.exercises.isNotEmpty() && !titleFocused) SessionProgress(workout.exercises)
                    }
                }
                itemsIndexed(reorder.items, key = { _, e -> e.id }) { index, exercise ->
                    ExerciseCard(
                        exercise,
                        index,
                        reorder.items.size,
                        state.today,
                        viewModel,
                        focusSets = focusSetsOf == exercise.id,
                        onFocused = { focusSetsOf = null },
                        onHistory = { history = exercise.name },
                        // Drawn lifted while dragged; only the header starts a drag, so holding a set
                        // opens that set's menu without moving the card.
                        modifier = (if (reorder.isDragging(exercise)) Modifier else Modifier.animateItem())
                            .reorderable(reorder, exercise, exercise.id, enabled = false, lift = false) {}
                            .padding(horizontal = 16.dp),
                        dragHandle = Modifier.reorderHandle(reorder, exercise.id) {
                            reorder.start(exercise, canSwap = { true }, onDrop = { order ->
                                viewModel.moveExercise(exercise, order.indexOfFirst { it.id == exercise.id })
                            })
                        },
                        wasHeld = { reorder.consumeHold(exercise.id) },
                    )
                }
                item(key = "add") {
                    AddExercise(
                        newExercise,
                        { newExercise = it },
                        suggestions = state.exerciseNames.filter { name ->
                            workout.exercises.none { it.name.equals(name, ignoreCase = true) } &&
                                (newExercise.isBlank() || name.contains(newExercise.trim(), ignoreCase = true))
                        }.take(8),
                        catalogue = if (newExercise.trim().length >= 2) {
                            viewModel.searchExercises(newExercise.trim(), 6).filter { e ->
                                workout.exercises.none { it.name.equals(catalogName(e, newExercise), ignoreCase = true) }
                            }
                        } else emptyList(),
                        typed = newExercise,
                        onAdd = { name ->
                            viewModel.addExercise(workout.id, name)?.let { focusSetsOf = it }
                            newExercise = ""
                        },
                        modifier = Modifier.padding(horizontal = 24.dp).padding(top = 4.dp).focusRequester(addFocus),
                    )
                }
            }
        }
        if (!restAtTop) {
            RestBar(viewModel, Modifier.align(Alignment.BottomCenter).imePadding().navigationBarsPadding().padding(bottom = 12.dp).onSizeChanged { restHeight = with(density) { it.height.toDp() } })
        }
        FinishedScreen(
            state.finished?.takeIf { it.workoutId == workout.id },
            onEnd = viewModel::endWorkout,
            onMore = { name -> viewModel.keepGoing(name)?.let { focusSetsOf = it } },
        )
    }
    history?.let { name -> HistorySheet(name, viewModel, state.today, onDismiss = { history = null }) }
}

/**
 * The last exercise just got ticked off: the whole screen says well done, sums the session up and
 * offers a choice: end it (the rest countdown stops, back to the list), or one more, picked from
 * what usually comes with these exercises. Back, or Keep going, returns to the session as it is.
 */
@Composable
private fun FinishedScreen(done: Finished?, onEnd: () -> Unit, onMore: (String?) -> Unit) {
    val colors = Not.colors
    // Kept while it fades out, after [done] is gone.
    var shown by remember { mutableStateOf(done) }
    if (done != null) shown = done
    AnimatedVisibility(
        done != null,
        enter = fadeIn() + scaleIn(spring(0.7f, Spring.StiffnessMediumLow), initialScale = 0.92f),
        exit = fadeOut() + scaleOut(targetScale = 0.96f),
    ) {
        val last = shown ?: return@AnimatedVisibility
        BackHandler { onMore(null) }
        val tick = remember { Animatable(0f) }
        LaunchedEffect(Unit) { tick.animateTo(1f, spring(0.45f, Spring.StiffnessLow)) }
        Column(
            Modifier
                .fillMaxSize()
                .page(colors)
                // Taps stay here, not on the session underneath.
                .pointerInput(Unit) { detectTapGestures {} }
                .statusBarsPadding()
                .navigationBarsPadding()
                .padding(horizontal = 24.dp, vertical = 16.dp),
        ) {
            Column(
                Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Spacer(Modifier.height(48.dp))
                Box(
                    Modifier.size(96.dp).scale(tick.value).clay(colors.clay.accent, CircleShape, 4.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(R.drawable.ic_check, null, tint = colors.onAccent, size = 52.dp)
                }
                Text("Workout done", style = Not.type.display, modifier = Modifier.padding(top = 24.dp))
                Text(
                    finishedSummary(last.exercises, last.sets),
                    style = Not.type.body,
                    color = colors.inkMuted,
                    modifier = Modifier.padding(top = 6.dp),
                )
                if (last.suggestions.isNotEmpty()) {
                    Text(
                        "One more?",
                        style = Not.type.label,
                        color = colors.inkMuted,
                        modifier = Modifier.fillMaxWidth().padding(top = 40.dp, bottom = 4.dp),
                    )
                    last.suggestions.forEach { name -> SheetRow(R.drawable.ic_add, name) { onMore(name) } }
                }
            }
            Row(Modifier.fillMaxWidth().padding(top = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button("Keep going", { onMore(null) }, Modifier.weight(1f), kind = ButtonKind.Secondary)
                Button("End workout", onEnd, Modifier.weight(1f))
            }
        }
    }
}

/** "3 exercises · 10 sets. Nice work." */
internal fun finishedSummary(exercises: Int, sets: Int): String {
    val parts = listOfNotNull(
        if (exercises == 1) "1 exercise" else "$exercises exercises",
        when (sets) {
            0 -> null
            1 -> "1 set"
            else -> "$sets sets"
        },
    )
    return parts.joinToString(" · ") + ". Nice work."
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AddExercise(
    value: String,
    onValue: (String) -> Unit,
    suggestions: List<String>,
    catalogue: List<CatalogExercise>,
    typed: String,
    onAdd: (String) -> Unit,
    modifier: Modifier,
) {
    val colors = Not.colors
    var focused by remember { mutableStateOf(false) }
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Field(
            value,
            onValue,
            "Add exercise",
            style = Not.type.bodyStrong,
            leading = { Icon(R.drawable.ic_add, null, tint = colors.accentInk, size = 22.dp) },
            onDone = { if (value.isNotBlank()) onAdd(value) },
            modifier = modifier.fillMaxWidth().onFocusChanged { focused = it.isFocused },
        )
        AnimatedVisibility(focused && suggestions.isNotEmpty(), enter = fadeIn(), exit = fadeOut()) {
            FlowRow(
                Modifier.padding(horizontal = 24.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                suggestions.forEach { name ->
                    Text(
                        name,
                        style = Not.type.label,
                        color = colors.ink,
                        maxLines = 1,
                        modifier = Modifier
                            .pressable({ onAdd(name) }, pressedScale = 0.94f)
                            .clay(colors.clay.raised, CircleShape, 2.dp)
                            .padding(horizontal = 14.dp, vertical = 9.dp),
                    )
                }
            }
        }
        // From wger's database, under what was used before.
        if (focused && catalogue.isNotEmpty()) {
            Column(Modifier.padding(horizontal = 12.dp)) {
                catalogue.forEach { e ->
                    val name = catalogName(e, typed)
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(14.dp))
                            .pressable({ onAdd(name) }, pressedScale = 0.98f)
                            .padding(horizontal = 12.dp, vertical = 8.dp),
                    ) {
                        Text(name, style = Not.type.body, color = colors.ink, maxLines = 1)
                        Text(
                            (listOfNotNull(otherName(e, name)) + e.muscles.take(2)).joinToString(" · "),
                            style = Not.type.caption,
                            color = colors.inkFaint,
                            maxLines = 1,
                        )
                    }
                }
            }
        }
    }
}

/** The catalogue name to insert, in the phone's language unless what was typed is in the other. */
private fun catalogName(e: CatalogExercise, typed: String = ""): String = exerciseName(e, typed, Locale.getDefault().toLanguageTag())

private fun otherName(e: CatalogExercise, shown: String): String? = exerciseOtherName(e, shown, Locale.getDefault().toLanguageTag())

@Composable
private fun ExerciseCard(
    exercise: WorkoutExercise,
    index: Int,
    count: Int,
    today: LocalDate,
    viewModel: WorkoutsViewModel,
    focusSets: Boolean,
    onFocused: () -> Unit,
    onHistory: () -> Unit,
    modifier: Modifier,
    /** True when a tap is really the release of a hold (a drag that didn't move). */
    wasHeld: () -> Boolean = { false },
    /** On the header row: holding it drags the card. */
    dragHandle: Modifier = Modifier,
) {
    val colors = Not.colors
    var name by remember(exercise.id) { mutableStateOf(exercise.name) }
    var nameFocused by remember { mutableStateOf(false) }
    // The name shows as text until tapped, so holding it drags the card instead of selecting.
    var editingName by remember(exercise.id) { mutableStateOf(exercise.name.isBlank()) }
    val nameFocus = remember { FocusRequester() }
    LaunchedEffect(editingName) { if (editingName && exercise.name.isNotBlank()) nameFocus.requestFocus() }
    var draft by remember(exercise.id) { mutableStateOf("") }
    var editing by remember { mutableStateOf<Int?>(null) }
    var pendingEdit by remember { mutableStateOf<Int?>(null) }
    // The set whose menu is open (held), and one held while its group was being split.
    var menuFor by remember { mutableStateOf<Int?>(null) }
    var pendingMenu by remember { mutableStateOf<Int?>(null) }
    var menu by remember { mutableStateOf(false) }
    val setsFocus = remember { FocusRequester() }
    val typing by viewModel.typesSets.collectAsStateWithLifecycle()
    val next = remember(exercise) { viewModel.nextSet(exercise) }
    // Entering a new set by its numbers.
    var adding by rememberSaveable(exercise.id) { mutableStateOf(false) }
    val byNumbers = !typing && next != null

    LaunchedEffect(exercise.name) { if (!nameFocused) name = exercise.name }
    LaunchedEffect(focusSets) {
        if (focusSets) {
            if (byNumbers) adding = true else setsFocus.requestFocus()
            onFocused()
        }
    }

    // Done, with nothing written about it: only its name is left to show.
    val folded = exercise.done && exercise.lines.all { it.parsed && it.note == null }
    // Ticked-off exercises step back so what's left stands out.
    val fade by animateFloatAsState(if (exercise.done) 0.45f else 1f, label = "done")
    Column(
        modifier
            .fillMaxWidth()
            .clay(colors.clay.card, RoundedCornerShape(24.dp))
            .padding(start = 10.dp, end = 6.dp, top = 8.dp, bottom = if (folded) 8.dp else 12.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Row(dragHandle, verticalAlignment = Alignment.CenterVertically) {
            RoundCheck(
                exercise.done,
                { viewModel.setDone(exercise, !exercise.done) },
                size = 34.dp,
                contentDescription = if (exercise.done) "Mark not done" else "Mark done",
            )
            if (editingName) {
                Field(
                    name,
                    { name = it },
                    "Exercise",
                    style = Not.type.heading,
                    onDone = { viewModel.rename(exercise, name) },
                    modifier = Modifier.weight(1f).padding(start = 4.dp).alpha(fade).focusRequester(nameFocus).onFocusChanged {
                        if (nameFocused && !it.isFocused) {
                            if (name.isBlank()) name = exercise.name else viewModel.rename(exercise, name)
                            editingName = name.isBlank()
                        }
                        nameFocused = it.isFocused
                    },
                )
            } else {
                Text(
                    exercise.name,
                    style = Not.type.heading,
                    maxLines = 2,
                    modifier = Modifier
                        .weight(1f)
                        .padding(start = 4.dp)
                        .alpha(fade)
                        .pressable({ if (!wasHeld()) editingName = true }, pressedScale = 1f, onClickLabel = "Rename")
                        .padding(vertical = 6.dp),
                )
            }
            IconButton(R.drawable.ic_chart, "History", onHistory, tint = colors.inkMuted)
            Box {
                IconButton(R.drawable.ic_more_vert, "Exercise options", { menu = true }, tint = colors.inkMuted)
                Menu(menu, onDismiss = { menu = false }) {
                    MenuItem("Move up", icon = R.drawable.ic_arrow_up, enabled = index > 0, onClick = {
                        menu = false
                        viewModel.moveExercise(exercise, index - 1)
                    })
                    MenuItem("Move down", icon = R.drawable.ic_expand_more, enabled = index < count - 1, onClick = {
                        menu = false
                        viewModel.moveExercise(exercise, index + 1)
                    })
                    MenuItem("Remove", icon = R.drawable.ic_delete, danger = true, onClick = {
                        menu = false
                        viewModel.deleteExercise(exercise)
                    })
                }
            }
        }

        // Last time: only until the first set is in. After that the history (chart icon) has it, and
        // the card shows just today. As wide as the card, unlike the sets.
        val previous = exercise.previous
        if (previous != null && exercise.sets.isEmpty() && !exercise.done) {
            LastTime(previous, today) {
                // A plan to tick through: last time's sets, none done yet.
                viewModel.setSets(exercise, expandSets(previous.lines.joinToString("\n") { markDone(it.raw, false) }).lines())
            }
        }

        // Lined up under the name, past the check.
        if (!folded) Column(Modifier.padding(start = 46.dp).alpha(fade), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        // One row per set. Older grouped lines ("24kg x 10 x 3") show as their sets too; editing
        // one splits them into lines first, so row k is line k from then on.
        val rows = exercise.lines.flatMapIndexed { i, line ->
            if (line.parsed && line.reps.size > 1) line.reps.indices.map { k -> i to k } else listOf(i to null)
        }
        // The row tapped while its group was being split: opened once the split lines are in.
        LaunchedEffect(exercise.lines, pendingEdit, pendingMenu) {
            if (rows.size == exercise.lines.size) {
                pendingEdit?.let { editing = it }
                pendingMenu?.let { menuFor = it }
                pendingEdit = null
                pendingMenu = null
            }
        }
        val split = rows.size == exercise.lines.size
        fun splitFirst() = viewModel.setSets(exercise, expandSets(exercise.lines.joinToString("\n") { it.raw }).lines())
        var number = 0
        rows.forEachIndexed { row, (i, k) ->
            val line = exercise.lines[i]
            val counts = line.parsed && !line.warmup && line.reps.isNotEmpty()
            if (counts) number++
            // Done: just the name and any notes; unticking brings the sets back.
            if (exercise.done && line.parsed) {
                line.note?.takeIf { k == null || k == line.reps.lastIndex }?.let {
                    Text(it, style = Not.type.body.merge(fontStyle = FontStyle.Italic), color = colors.inkMuted, modifier = Modifier.padding(vertical = 4.dp))
                }
                return@forEachIndexed
            }
            // What a set's menu does, held or from the numbers' ⋮.
            fun act(action: SetAction) {
                menuFor = null
                editing = null
                val lines = exercise.lines.map { it.raw }.toMutableList()
                when (action) {
                    SetAction.Edit -> editing = row
                    SetAction.Duplicate -> viewModel.setSets(exercise, lines.apply { add(row + 1, lines[row]) })
                    SetAction.MoveUp -> viewModel.setSets(exercise, lines.apply { add(row - 1, removeAt(row)) })
                    SetAction.MoveDown -> viewModel.setSets(exercise, lines.apply { add(row + 1, removeAt(row)) })
                    SetAction.ToggleWarmup -> viewModel.setSets(exercise, lines.apply { this[row] = toggleWarmup(line) })
                    SetAction.Delete -> viewModel.deleteSet(exercise, row)
                }
            }
            if (editing == row && byNumbers && line.parsed && line.reps.size == 1) {
                val set = NextSet(line.weight, line.unit.ifEmpty { next.unit }, line.reps.single())
                val more: @Composable () -> Unit = {
                    var menu by remember { mutableStateOf(false) }
                    Box {
                        IconButton(R.drawable.ic_more_vert, "Set options", { menu = true }, tint = colors.inkMuted)
                        SetMenu(menu, line, row > 0, row < rows.lastIndex, editable = false, onDismiss = { menu = false }, onAction = {
                            menu = false
                            act(it)
                        })
                    }
                }
                SetPad(set, "Save", onType = { viewModel.typeSets(true) }, onClose = { editing = null }, more = more) { weight, unit, reps ->
                    editing = null
                    if (NextSet(weight, unit, reps) != set) {
                        viewModel.setSets(exercise, exercise.lines.map { it.raw }.toMutableList().also { it[i] = setLine(line.raw, weight, unit, reps) })
                    }
                }
            } else if (editing == row) {
                LineEditor(
                    line.raw,
                    onDone = { text ->
                        editing = null
                        val lines = exercise.lines.map { it.raw }.toMutableList()
                        if (text.isBlank()) lines.removeAt(i) else lines[i] = text.trim()
                        if (lines != exercise.lines.map { it.raw }) viewModel.setSets(exercise, expandSets(lines.joinToString("\n")).lines())
                    },
                    // Backspace on an emptied line removes it and carries on at the end of the one above.
                    onBackspaceWhenEmpty = {
                        viewModel.setSets(exercise, exercise.lines.map { it.raw }.filterIndexed { n, _ -> n != i })
                        editing = (row - 1).takeIf { it >= 0 }
                    },
                )
            } else {
                Box {
                    SetRow(
                        line,
                        rep = k,
                        number = number.takeIf { counts },
                        isLast = k == null || k == line.reps.lastIndex,
                        onToggle = {
                            if (split) viewModel.toggleSet(exercise, row) else splitFirst()
                        },
                        onClick = {
                            if (split) editing = row else {
                                splitFirst()
                                pendingEdit = row
                            }
                        },
                        onLongClick = {
                            if (split) menuFor = row else {
                                splitFirst()
                                pendingMenu = row
                            }
                        },
                    )
                    SetMenu(
                        open = menuFor == row && split,
                        line = line,
                        canMoveUp = row > 0,
                        canMoveDown = row < rows.lastIndex,
                        onDismiss = { menuFor = null },
                        onAction = { act(it) },
                    )
                }
            }
        }

        // Done: no more sets to log, unless it's reopened.
        if (exercise.done) return@Column
        if (byNumbers) {
            if (adding) {
                // Stays open for the next set, on the same numbers.
                SetPad(next, "Log set", onType = { viewModel.typeSets(true) }, onClose = { adding = false }) { weight, unit, reps ->
                    viewModel.addSets(exercise, setLine("", weight, unit, reps))
                }
            } else {
                Row(
                    Modifier.fillMaxWidth().pressable({ adding = true }, pressedScale = 0.97f).heightIn(min = 44.dp).padding(end = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Icon(R.drawable.ic_add, null, tint = colors.accentInk, size = 18.dp)
                    Text("Add set", style = Not.type.body, color = colors.accentInk)
                }
            }
            return@Column
        }
        val preview = draft.takeIf { it.isNotBlank() }?.let { parseSets(it).firstOrNull() }
        Field(
            draft,
            { draft = it },
            // Says what it's for, so it never reads as a set already logged.
            "Add set, e.g. ${exercise.previous?.lines?.lastOrNull { it.parsed && !it.warmup }?.raw ?: "24kg x 10 x 3"}",
            placeholderLines = 2,
            leading = { Icon(R.drawable.ic_add, null, tint = colors.inkFaint, size = 18.dp) },
            trailing = {
                if (preview != null) {
                    Text(
                        if (preview.parsed) preview.label else "Note",
                        style = Not.type.caption,
                        color = if (preview.parsed) colors.accentInk else colors.inkFaint,
                        maxLines = 1,
                    )
                } else if (next != null) {
                    IconButton(R.drawable.ic_dialpad, "Enter numbers instead", {
                        viewModel.typeSets(false)
                        adding = true
                    }, tint = colors.inkMuted)
                }
            },
            onDone = {
                viewModel.addSets(exercise, draft)
                draft = ""
            },
            modifier = Modifier.fillMaxWidth().padding(end = 12.dp).focusRequester(setsFocus),
        )
        }
    }
}

/** How far through the session: a thin bar with "2 of 5" beside it, sharing the title's line. */
@Composable
private fun SessionProgress(exercises: List<WorkoutExercise>) {
    val colors = Not.colors
    val done = exercises.count { it.done }
    val fraction by animateFloatAsState(
        done.toFloat() / exercises.size,
        spring(dampingRatio = 0.8f, stiffness = Spring.StiffnessMediumLow),
        label = "progress",
    )
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(Modifier.width(120.dp).height(6.dp).clip(CircleShape).background(colors.track)) {
            Box(Modifier.fillMaxWidth(fraction).fillMaxHeight().clay(colors.clay.accent, CircleShape, 1.dp))
        }
        Text(
            if (done == exercises.size) "All done" else "$done of ${exercises.size}",
            style = Not.type.caption,
            color = if (done == exercises.size) colors.accentInk else colors.inkMuted,
        )
    }
}

@Composable
private fun SetRow(line: SetLine, rep: Int?, number: Int?, isLast: Boolean, onToggle: () -> Unit, onClick: () -> Unit, onLongClick: () -> Unit) {
    val colors = Not.colors
    val haptics = LocalHapticFeedback.current
    val working = line.parsed && !line.warmup
    Row(
        Modifier
            .fillMaxWidth()
            // Holding a set opens its menu (and keeps the card from starting a drag).
            .pressable(onClick, pressedScale = 0.97f, onClickLabel = "Edit", onLongClick = {
                haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                onLongClick()
            }, onLongClickLabel = "Set options")
            .heightIn(min = 36.dp)
            .padding(end = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        when {
            !line.parsed -> Text(line.raw, style = Not.type.body.merge(fontStyle = FontStyle.Italic), color = colors.inkMuted, modifier = Modifier.weight(1f))
            line.reps.isEmpty() -> Text(line.label, style = Not.type.bodyStrong, color = colors.ink, modifier = Modifier.weight(1f))
            else -> {
                // The set's number (W for warm-ups) in a ring; tap it to tick the set off.
                SetCheck(line.done, if (line.warmup) "W" else number?.toString() ?: "", onToggle)
                Row(Modifier.weight(1f), verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    line.weight?.let { Text("${formatWeight(it)} ${line.unit}", style = Not.type.bodyStrong, color = if (working) colors.ink else colors.inkMuted) }
                    val reps = rep?.let { line.reps[it] } ?: line.reps.first()
                    Text("$reps reps", style = Not.type.body, color = if (working) colors.ink else colors.inkMuted)
                }
            }
        }
        // A note belongs to the group's last set.
        line.note?.takeIf { isLast }?.let {
            Text(it, style = Not.type.caption.merge(fontStyle = FontStyle.Italic), color = colors.inkMuted, maxLines = 1, modifier = Modifier.weight(0.6f, fill = false))
        }
    }
}

/** A small ring holding the set's number; ticked, it fills mint with a check. */
@Composable
private fun SetCheck(done: Boolean, label: String, onToggle: () -> Unit) {
    val colors = Not.colors
    val haptics = LocalHapticFeedback.current
    Box(
        Modifier
            .size(36.dp)
            .clip(CircleShape)
            .pressable({
                haptics.performHapticFeedback(if (done) HapticFeedbackType.SegmentTick else HapticFeedbackType.Confirm)
                onToggle()
            }, pressedScale = 0.88f, onClickLabel = if (done) "Mark set not done" else "Mark set done")
            .semantics { contentDescription = if (done) "Set $label, done" else "Set $label" },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier
                .size(26.dp)
                .then(if (done) Modifier.clay(colors.clay.accent, CircleShape) else Modifier.border(2.5.dp, ringBrush(colors.inkFaint), CircleShape)),
            contentAlignment = Alignment.Center,
        ) {
            if (done) Icon(R.drawable.ic_check, null, tint = colors.onAccent, size = 16.dp)
            else Text(label, style = Not.type.tiny, color = colors.inkMuted)
        }
    }
}

/**
 * One set by its numbers, starting from [start]: − and + within thumb's reach, or a number pad by
 * tapping the number. Tapping kg makes it lb, and back.
 */
@Composable
private fun SetPad(start: NextSet, action: String, onType: () -> Unit, onClose: () -> Unit, more: @Composable () -> Unit = {}, onDone: (weight: Double?, unit: String, reps: UInt) -> Unit) {
    val colors = Not.colors
    val focus = LocalFocusManager.current
    var weight by remember(start) { mutableStateOf(start.weight) }
    var unit by remember(start) { mutableStateOf(start.unit) }
    var reps by remember(start) { mutableStateOf(start.reps) }
    // Opened near the bottom, it would hide behind the Rest pill.
    val intoView = remember { BringIntoViewRequester() }
    LaunchedEffect(Unit) { intoView.bringIntoView() }
    fun done() {
        focus.clearFocus()
        onDone(weight, unit, reps)
    }
    Column(
        Modifier
            .bringIntoViewRequester(intoView)
            .padding(end = 6.dp)
            .fillMaxWidth()
            .clay(colors.clay.well, RoundedCornerShape(20.dp))
            .padding(8.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        NumberRow(
            shown = weight?.let(::formatWeight) ?: "Bodyweight",
            label = "Weight",
            decimal = true,
            onNumber = { n -> weight = n.takeIf { it > 0 } },
            canStepDown = weight != null,
            onStep = { up -> weight = stepWeight(weight, unit, up) },
            onImeDone = { focus.moveFocus(FocusDirection.Down) },
        ) {
            if (weight != null) {
                val other = if (unit == "lb") "kg" else "lb"
                Text(unit, style = Not.type.body, color = colors.inkMuted, modifier = Modifier.pressable({ unit = other }, onClickLabel = "Change to $other").padding(6.dp))
            }
        }
        NumberRow(
            shown = reps.toString(),
            label = "Reps",
            decimal = false,
            onNumber = { n -> reps = n.toInt().coerceIn(1, 999).toUInt() },
            canStepDown = reps > 1u,
            onStep = { up -> reps = if (up) reps + 1u else (reps - 1u).coerceAtLeast(1u) },
            onImeDone = ::done,
        ) {
            Text(if (reps == 1u) "rep" else "reps", style = Not.type.body, color = colors.inkMuted, modifier = Modifier.padding(6.dp))
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            IconButton(R.drawable.ic_keyboard, "Type it instead", onType, tint = colors.inkMuted)
            IconButton(R.drawable.ic_close, "Close", onClose, tint = colors.inkMuted)
            more()
            Spacer(Modifier.weight(1f))
            Button(action, ::done, icon = R.drawable.ic_check)
        }
    }
}

/** − number + : the number opens the number pad, empty, and keeps what it was if nothing is typed. */
@Composable
private fun NumberRow(
    shown: String,
    label: String,
    decimal: Boolean,
    onNumber: (Double) -> Unit,
    canStepDown: Boolean,
    onStep: (up: Boolean) -> Unit,
    onImeDone: () -> Unit,
    unit: @Composable RowScope.() -> Unit,
) {
    val colors = Not.colors
    val haptics = LocalHapticFeedback.current
    val focusManager = LocalFocusManager.current
    var focused by remember { mutableStateOf(false) }
    var typed by remember { mutableStateOf("") }
    fun step(up: Boolean) {
        focusManager.clearFocus()
        haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
        onStep(up)
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        StepButton(R.drawable.ic_remove, "Less ${label.lowercase()}", canStepDown) { step(false) }
        Row(Modifier.weight(1f), horizontalArrangement = Arrangement.Center, verticalAlignment = Alignment.CenterVertically) {
            BasicTextField(
                if (focused) typed else shown,
                { text ->
                    typed = text.filter { it.isDigit() || decimal && it in ".," }.take(6)
                    typed.replace(',', '.').toDoubleOrNull()?.let(onNumber)
                },
                singleLine = true,
                textStyle = Not.type.title.merge(color = colors.ink, textAlign = TextAlign.Center),
                cursorBrush = SolidColor(colors.accentInk),
                keyboardOptions = KeyboardOptions(keyboardType = if (decimal) KeyboardType.Decimal else KeyboardType.Number, imeAction = if (decimal) ImeAction.Next else ImeAction.Done),
                keyboardActions = KeyboardActions(onAny = { onImeDone() }),
                modifier = Modifier
                    .width(IntrinsicSize.Min)
                    .widthIn(min = 44.dp)
                    .semantics { contentDescription = label }
                    .onFocusChanged {
                        if (it.isFocused && !focused) typed = ""
                        focused = it.isFocused
                    },
                decorationBox = { inner ->
                    Box(Modifier.heightIn(min = 44.dp), contentAlignment = Alignment.Center) {
                        if (focused && typed.isEmpty()) Text(shown, style = Not.type.title, color = colors.inkFaint, maxLines = 1)
                        inner()
                    }
                },
            )
            unit()
        }
        StepButton(R.drawable.ic_add, "More ${label.lowercase()}", true) { step(true) }
    }
}

@Composable
private fun StepButton(icon: Int, label: String, enabled: Boolean, onClick: () -> Unit) {
    val colors = Not.colors
    Box(
        Modifier
            .size(48.dp)
            .pressable({ if (enabled) onClick() }, pressedScale = 0.88f, onClickLabel = label)
            .clay(colors.clay.raised, CircleShape, ButtonDepth),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, label, tint = if (enabled) colors.ink else colors.inkFaint, size = 22.dp)
    }
}

private enum class SetAction { Edit, Duplicate, MoveUp, MoveDown, ToggleWarmup, Delete }

/** What holding a set, or ⋮ beside its numbers, offers: edit (when [editable]: not open already), copy, move, warm-up or not, remove. */
@Composable
private fun SetMenu(
    open: Boolean,
    line: SetLine,
    canMoveUp: Boolean,
    canMoveDown: Boolean,
    onDismiss: () -> Unit,
    editable: Boolean = true,
    onAction: (SetAction) -> Unit,
) {
    Menu(open, onDismiss = onDismiss) {
        if (editable) MenuItem("Edit", icon = R.drawable.ic_edit, onClick = { onAction(SetAction.Edit) })
        MenuItem("Duplicate", icon = R.drawable.ic_copy, onClick = { onAction(SetAction.Duplicate) })
        MenuItem("Move up", icon = R.drawable.ic_arrow_up, enabled = canMoveUp, onClick = { onAction(SetAction.MoveUp) })
        MenuItem("Move down", icon = R.drawable.ic_expand_more, enabled = canMoveDown, onClick = { onAction(SetAction.MoveDown) })
        if (line.parsed && line.reps.isNotEmpty()) {
            MenuItem(if (line.warmup) "Make it a working set" else "Make it a warm-up", icon = R.drawable.ic_flame, onClick = { onAction(SetAction.ToggleWarmup) })
        }
        MenuItem("Delete", icon = R.drawable.ic_delete, danger = true, onClick = { onAction(SetAction.Delete) })
    }
}

/** The warm-up words the core reads before a set (see `strip_warmup`), with their separator. */
private val WarmupPrefix = Regex("^(e|w|wu|warm-?up|[ée]chauf(fement)?)[ :\\t]+", RegexOption.IGNORE_CASE)

/** The same line as a warm-up ("E 18kg x 10") or, if it was one, as a working set. */
private fun toggleWarmup(line: SetLine): String {
    val bare = markDone(line.raw, false)
    return markDone(if (line.warmup) bare.replaceFirst(WarmupPrefix, "").trim() else "E $bare", line.done)
}

/** What was done last time, and a button to plan the same again. */
@Composable
private fun LastTime(previous: ExerciseLog, today: LocalDate, onCopy: () -> Unit) {
    val colors = Not.colors
    val groups = setGroups(previous.lines)
    Row(
        Modifier
            // The card's own padding is uneven; this evens it out.
            .padding(start = 2.dp, end = 6.dp)
            .fillMaxWidth()
            .clay(colors.clay.well, RoundedCornerShape(18.dp))
            .padding(start = 16.dp, end = 12.dp, top = 12.dp, bottom = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text("Last time · ${dayLabel(previous.date, today)}", style = Not.type.caption, color = colors.inkMuted, maxLines = 1)
            groups.filter { !it.warmup }.ifEmpty { groups }.forEach { Text(it.label, style = Not.type.bodyStrong, color = colors.ink) }
        }
        Row(
            Modifier
                .pressable(onCopy, pressedScale = 0.94f, onClickLabel = "Plan last time's sets")
                .clay(colors.clay.soft, CircleShape, 2.dp)
                .padding(start = 11.dp, end = 14.dp, top = 9.dp, bottom = 9.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Icon(R.drawable.ic_copy, null, tint = colors.accentInk, size = 16.dp)
            Text("Same again", style = Not.type.label, color = colors.accentInk)
        }
    }
}

/** Sets in a row at one weight, read together: "26 kg × 10, 10, 8". */
internal data class SetGroup(val label: String, val warmup: Boolean)

/** [lines] as [SetGroup]s, in order; cardio keeps its own label, and notes on their own are left out. */
internal fun setGroups(lines: List<SetLine>): List<SetGroup> {
    val out = mutableListOf<SetGroup>()
    var open: Pair<SetLine, List<UInt>>? = null
    fun close() {
        val (first, reps) = open ?: return
        val weight = first.weight
        out += SetGroup(if (weight != null) "${formatWeight(weight)} ${first.unit} × ${reps.joinToString(", ")}" else "${reps.joinToString(", ")} reps", first.warmup)
        open = null
    }
    lines.filter { it.parsed }.forEach { line ->
        val before = open
        when {
            line.reps.isEmpty() -> {
                close()
                out += SetGroup(line.label, line.warmup)
            }
            before != null && before.first.weight == line.weight && before.first.unit == line.unit && before.first.warmup == line.warmup ->
                open = before.first to before.second + line.reps
            else -> {
                close()
                open = line to line.reps
            }
        }
    }
    close()
    return out
}

@Composable
private fun LineEditor(initial: String, onDone: (String) -> Unit, onBackspaceWhenEmpty: (() -> Unit)? = null) {
    var text by remember { mutableStateOf(initial) }
    var wasFocused by remember { mutableStateOf(false) }
    // Once backspace has removed the line, losing focus on the way out must not "save" it again.
    var finished by remember { mutableStateOf(false) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    Field(
        text,
        { text = it },
        "Empty removes the line",
        filled = true,
        onDone = { if (!finished) onDone(text) },
        onBackspaceWhenEmpty = onBackspaceWhenEmpty?.let { back ->
            {
                finished = true
                back()
            }
        },
        modifier = Modifier
            .fillMaxWidth()
            .padding(end = 12.dp)
            .focusRequester(focus)
            .onFocusChanged {
                if (wasFocused && !it.isFocused && !finished) onDone(text)
                wasFocused = it.isFocused
            },
    )
}

// ---- history -------------------------------------------------------------------------------------

@Composable
private fun HistorySheet(name: String, viewModel: WorkoutsViewModel, today: LocalDate, onDismiss: () -> Unit) {
    val colors = Not.colors
    // Re-read on every change, linking included: history follows the link.
    val revision = viewModel.state.collectAsStateWithLifecycle().value.revision
    val logs = remember(name, revision) { viewModel.history(name) }
    val info = remember(name, revision) { viewModel.exerciseInfo(name) }
    var linking by remember { mutableStateOf(false) }
    Sheet(onDismiss) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 20.dp).padding(bottom = 20.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(name, style = Not.type.title, modifier = Modifier.padding(start = 6.dp, top = 4.dp))
            if (linking) {
                LinkPicker(name, info, viewModel, onDone = { linking = false })
                return@Column
            }
            if (logs.isEmpty()) {
                Text("Nothing logged yet.", style = Not.type.body, color = colors.inkMuted, modifier = Modifier.padding(horizontal = 6.dp))
            } else {
                ProgressChart(logs, today, Modifier.fillMaxWidth())
                Row(Modifier.padding(start = 6.dp, end = 6.dp, top = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("Sessions", style = Not.type.label, color = colors.inkMuted)
                    Text(logs.size.toString(), style = Not.type.label, color = colors.inkFaint)
                }
                logs.forEach { SessionCard(it, today) }
            }
            ExerciseInfo(name, info, onLink = { linking = true })
        }
    }
}

/** A past session of one exercise: when, and its sets grouped by weight. */
@Composable
private fun SessionCard(log: ExerciseLog, today: LocalDate) {
    val colors = Not.colors
    Column(
        Modifier.fillMaxWidth().clay(colors.clay.well, RoundedCornerShape(20.dp)).padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(dayLabel(log.date, today, long = true), style = Not.type.caption, color = colors.inkMuted, modifier = Modifier.weight(1f))
            if (log.setCount > 0u) Text(if (log.setCount == 1u) "1 set" else "${log.setCount} sets", style = Not.type.caption, color = colors.inkFaint)
        }
        setGroups(log.lines).forEach { group ->
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(group.label, style = Not.type.bodyStrong, color = if (group.warmup) colors.inkMuted else colors.ink)
                // Cardio's label says so itself.
                if (group.warmup && !group.label.startsWith("Warm-up")) Text("Warm-up", style = Not.type.caption, color = colors.inkFaint)
            }
        }
        log.lines.mapNotNull { if (it.parsed) it.note else it.label }.forEach {
            Text(it, style = Not.type.caption.merge(fontStyle = FontStyle.Italic), color = colors.inkMuted)
        }
    }
}

/** Which exercise of wger's this is, with its muscles and credit; or the way to say so. */
@Composable
private fun ExerciseInfo(name: String, info: CatalogExercise?, onLink: () -> Unit) {
    val colors = Not.colors
    if (info == null) {
        Button("Link to an exercise", onLink, kind = ButtonKind.Quiet, icon = R.drawable.ic_search)
        return
    }
    Row(Modifier.padding(start = 6.dp, top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(otherName(info, name) ?: name, style = Not.type.label, color = colors.ink)
            Text(
                listOf(info.muscles + info.secondaryMuscles, info.equipment).filter { it.isNotEmpty() }.joinToString(" · ") { it.joinToString(", ") },
                style = Not.type.caption,
                color = colors.inkMuted,
            )
            Text(listOf("wger.de", info.author, info.license).filter { it.isNotEmpty() }.distinct().joinToString(" · "), style = Not.type.caption, color = colors.inkFaint)
        }
        Button("Change", onLink, kind = ButtonKind.Quiet)
    }
}

/** Search wger's database to link [name]; linked names share history. */
@Composable
private fun LinkPicker(name: String, info: CatalogExercise?, viewModel: WorkoutsViewModel, onDone: () -> Unit) {
    val colors = Not.colors
    var query by remember { mutableStateOf(info?.let { catalogName(it) } ?: name.replace(Regex("\\(.*?\\)"), "").trim()) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    Field(
        query,
        { query = it },
        "Search exercises",
        filled = true,
        shape = CircleShape,
        leading = { Icon(R.drawable.ic_search, null, tint = colors.inkMuted, size = 20.dp) },
        modifier = Modifier.fillMaxWidth().focusRequester(focus),
    )
    viewModel.searchExercises(query, 20).forEach { e ->
        Column(
            Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(14.dp))
                .pressable({
                    viewModel.link(name, e.id)
                    onDone()
                }, pressedScale = 0.98f)
                .padding(vertical = 6.dp),
        ) {
            val shown = catalogName(e)
            Text(shown, style = Not.type.body, color = colors.ink)
            Text((listOfNotNull(otherName(e, shown)) + e.muscles).joinToString(" · "), style = Not.type.caption, color = colors.inkFaint)
        }
    }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if (info != null) Button("Unlink", { viewModel.link(name, null); onDone() }, kind = ButtonKind.Danger)
        Button("Cancel", onDone, kind = ButtonKind.Secondary)
    }
}

// ---- rest timer ----------------------------------------------------------------------------------

/**
 * A pill at the bottom, or by choice a [compact] chip in the workout's header (the time, +15 s and
 * stop; tapping the time opens the options, with −15 s). Tap to rest, and while resting the countdown with ±15 s and stop. */
@Composable
private fun RestBar(viewModel: WorkoutsViewModel, modifier: Modifier, compact: Boolean = false) {
    val timer = viewModel.timer
    val colors = Not.colors
    val context = LocalContext.current
    val endsAt by timer.endsAt.collectAsStateWithLifecycle()
    val duration by timer.duration.collectAsStateWithLifecycle()
    var choosing by remember { mutableStateOf(false) }
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(endsAt) {
        while (endsAt != null) {
            now = System.currentTimeMillis()
            delay(250)
        }
    }
    val askPermission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    fun start(seconds: Int = duration) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            askPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
        timer.start(seconds)
    }

    val ends = endsAt
    if (compact) {
        Row(
            modifier.clay(if (ends != null) colors.clay.accent else colors.clay.floating, CircleShape),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (ends != null) {
                val left = ((ends - now + 999) / 1000).toInt().coerceAtLeast(0)
                Text(
                    RestTimer.format(left),
                    style = Not.type.label,
                    color = colors.onAccent,
                    maxLines = 1,
                    modifier = Modifier
                        .clip(CircleShape)
                        .pressable({ choosing = true }, pressedScale = 0.95f, onClickLabel = "Rest options")
                        .padding(start = 14.dp, end = 4.dp, top = 10.dp, bottom = 10.dp),
                )
                PillText("+15", colors.onAccent) { timer.extend(15) }
                IconButton(R.drawable.ic_close, "Stop rest timer", timer::stop, tint = colors.onAccent)
            } else {
                Row(
                    Modifier
                        .clip(CircleShape)
                        .pressable({ start() }, pressedScale = 0.95f, onClickLabel = "Start rest timer")
                        .padding(start = 12.dp, end = 4.dp, top = 10.dp, bottom = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Icon(R.drawable.ic_timer, null, tint = colors.accentInk, size = 18.dp)
                    Text(RestTimer.format(duration), style = Not.type.label, color = colors.ink, maxLines = 1)
                }
                IconButton(R.drawable.ic_expand_more, "Rest options", { choosing = true }, tint = colors.inkMuted)
            }
        }
    } else Row(
        modifier
            .clay(if (ends != null) colors.clay.accent else colors.clay.floating, CircleShape, ButtonDepth, floating = colors.clay.shadow)
            .padding(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (ends != null) {
            val left = ((ends - now + 999) / 1000).toInt().coerceAtLeast(0)
            PillText("−15", colors.onAccent) { timer.extend(-15) }
            Text(
                RestTimer.format(left),
                style = Not.type.title,
                color = colors.onAccent,
                modifier = Modifier.padding(horizontal = 10.dp),
            )
            PillText("+15", colors.onAccent) { timer.extend(15) }
            IconButton(R.drawable.ic_close, "Stop rest timer", timer::stop, tint = colors.onAccent)
        } else {
            Row(
                Modifier
                    .clip(CircleShape)
                    .pressable({ start() }, pressedScale = 0.95f, onClickLabel = "Start rest timer")
                    .padding(start = 14.dp, end = 10.dp, top = 10.dp, bottom = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(R.drawable.ic_timer, null, tint = colors.accentInk, size = 20.dp)
                Text("Rest ${RestTimer.format(duration)}", style = Not.type.label, color = colors.ink)
            }
            IconButton(R.drawable.ic_expand_more, "Rest options", { choosing = true }, tint = colors.inkMuted)
        }
    }
    if (choosing) {
        val auto by timer.startsAfterSet.collectAsStateWithLifecycle()
        Sheet({ choosing = false }) { close ->
            Column(Modifier.padding(horizontal = 12.dp).padding(bottom = 16.dp)) {
                Text("Rest", style = Not.type.title, modifier = Modifier.padding(start = 14.dp, top = 4.dp, bottom = 12.dp))
                if (ends != null) {
                    SheetRow(R.drawable.ic_timer, "15 s less") {
                        timer.extend(-15)
                        close()
                    }
                    Divider(Modifier.padding(horizontal = 14.dp, vertical = 8.dp))
                }
                RestTimer.presets.forEach { s ->
                    SheetRow(R.drawable.ic_timer, RestTimer.format(s), accent = s == duration) {
                        start(s)
                        close()
                    }
                }
                Divider(Modifier.padding(horizontal = 14.dp, vertical = 8.dp))
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clip(CircleShape)
                        .pressable({ timer.setStartsAfterSet(!auto) }, pressedScale = 0.98f)
                        .heightIn(min = 52.dp)
                        .padding(horizontal = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    RoundCheck(auto, { timer.setStartsAfterSet(!auto) }, contentDescription = "Start after each set")
                    Text("Start after each set", style = Not.type.body, modifier = Modifier.padding(start = 4.dp))
                }
                val top by timer.atTop.collectAsStateWithLifecycle()
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clip(CircleShape)
                        .pressable({ timer.setAtTop(!top) }, pressedScale = 0.98f)
                        .heightIn(min = 52.dp)
                        .padding(horizontal = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    RoundCheck(top, { timer.setAtTop(!top) }, contentDescription = "Show in the top bar")
                    Text("Show in the top bar", style = Not.type.body, modifier = Modifier.padding(start = 4.dp))
                }
            }
        }
    }
}

@Composable
private fun PillText(text: String, color: Color, onClick: () -> Unit) {
    Text(
        text,
        style = Not.type.label,
        color = color,
        modifier = Modifier
            .clip(CircleShape)
            .pressable(onClick, pressedScale = 0.9f, onClickLabel = text)
            .padding(horizontal = 12.dp, vertical = 12.dp),
    )
}

// ---- pins ----------------------------------------------------------------------------------------

private val PinBarHeight = 64.dp

/**
 * Pinned workouts above the tab bar (ADR 0022): tap one to start it from its latest session (or
 * reopen today's), hold it to change its icon or unpin it.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun PinBar(pins: List<WorkoutPin>, onStart: (WorkoutPin) -> Unit, onEdit: (WorkoutPin) -> Unit, onUnpin: (WorkoutPin) -> Unit, modifier: Modifier) {
    val haptics = LocalHapticFeedback.current
    Row(
        modifier.fillMaxWidth().padding(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
    ) {
        pins.forEach { pin ->
            var menu by remember(pin.title) { mutableStateOf(false) }
            Box(Modifier.weight(1f, fill = false)) {
                PinPill(
                    pin.title,
                    PinIcon.of(pin.icon),
                    Modifier
                        .pressable(
                            { onStart(pin) },
                            pressedScale = 0.95f,
                            onClickLabel = "Start ${pin.title}",
                            onLongClick = {
                                haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                                menu = true
                            },
                            onLongClickLabel = "Pin options",
                        ),
                )
                Menu(menu, onDismiss = { menu = false }) {
                    MenuItem("Edit pin…", icon = R.drawable.ic_edit, onClick = {
                        menu = false
                        onEdit(pin)
                    })
                    MenuItem("Unpin", icon = R.drawable.ic_close, onClick = {
                        menu = false
                        onUnpin(pin)
                    })
                }
            }
        }
    }
}

/** A pinned workout as it floats above the tab bar; the pin sheet previews with the same one. */
@Composable
private fun PinPill(title: String, icon: PinIcon, modifier: Modifier = Modifier) {
    val colors = Not.colors
    Row(
        modifier
            .clay(colors.clay.floating, CircleShape, ButtonDepth, floating = colors.clay.shadow)
            .padding(start = 12.dp, end = 16.dp, top = 12.dp, bottom = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(icon.drawable, null, tint = colors.accentInk, size = 20.dp)
        Text(title, style = Not.type.label, color = colors.ink, maxLines = 1)
    }
}

/** What to pin: workouts titled [title]. With none yet, the sheet asks for one and gives it to [workoutId]. */
private data class PinTarget(val title: String, val workoutId: String? = null)

/** The pin of workouts titled [title], if there is one. */
private fun List<WorkoutPin>.of(title: String) = firstOrNull { it.title.trim().equals(title.trim(), ignoreCase = true) }

private fun List<WorkoutPin>.has(title: String) = of(title) != null

/**
 * Makes or edits a pin: the row of pins as it will float above the tab bar, an icon to pick, and a
 * button that does it. With three pinned already, tapping one gives its place to the new one.
 */
@Composable
private fun PinSheet(target: PinTarget, pins: List<WorkoutPin>, viewModel: WorkoutsViewModel, onDismiss: () -> Unit) {
    val colors = Not.colors
    // As they were on opening: the sheet doesn't change while it slides away with the pin made.
    val before = remember { pins }
    val current = remember { before.of(target.title) }
    val untitled = target.title.isBlank()
    var name by rememberSaveable { mutableStateOf(target.title.trim()) }
    var icon by rememberSaveable { mutableStateOf(current?.let { PinIcon.of(it.icon) } ?: PinIcon.Strength) }
    // A name typed here may be one that's pinned already: then only its icon changes.
    val same = before.of(name)
    val full = same == null && before.size >= 3
    var replaced by rememberSaveable { mutableStateOf<String?>(null) }
    Sheet(onDismiss) { close ->
        Column(
            Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 26.dp).padding(bottom = 20.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(if (current != null) "Edit pin" else "Pin to Workouts", style = Not.type.title, modifier = Modifier.padding(top = 4.dp))
            if (untitled) Field(name, { name = it }, "Name this workout", filled = true, modifier = Modifier.fillMaxWidth())

            Column(
                Modifier.fillMaxWidth().clay(colors.clay.well, RoundedCornerShape(24.dp), 2.dp).padding(horizontal = 12.dp, vertical = 18.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally)) {
                    val shown = name.trim().ifEmpty { "Workout" }
                    before.forEach { pin ->
                        val isThis = pin.title == same?.title || (full && pin.title == replaced)
                        val slot = Modifier.weight(1f, fill = false)
                        if (isThis) {
                            PinPill(shown, icon, slot)
                        } else {
                            PinPill(
                                pin.title,
                                PinIcon.of(pin.icon),
                                if (full) slot.pressable({ replaced = pin.title }, pressedScale = 0.95f, onClickLabel = "Replace ${pin.title}").alpha(if (replaced == null) 1f else 0.5f)
                                else slot.alpha(0.5f),
                            )
                        }
                    }
                    if (same == null && !full) PinPill(shown, icon, Modifier.weight(1f, fill = false))
                }
                Text(
                    if (full) "Three pins at most. Tap one to replace it." else "One tap starts it from the last time.",
                    style = Not.type.caption,
                    color = colors.inkMuted,
                )
            }

            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                PinIcon.entries.forEach { choice ->
                    val chosen = choice == icon
                    Box(
                        Modifier
                            .size(42.dp)
                            .pressable({ icon = choice }, pressedScale = 0.9f)
                            .clay(animateClay(if (chosen) colors.clay.accent else colors.clay.raised), CircleShape, 2.dp)
                            .semantics {
                                contentDescription = choice.label
                                selected = chosen
                            },
                        contentAlignment = Alignment.Center,
                    ) { Icon(choice.drawable, null, tint = if (chosen) colors.onAccent else colors.inkMuted, size = 22.dp) }
                }
            }

            Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(4.dp)) {
                val gone = replaced?.takeIf { full }
                Button(
                    if (current != null) "Save" else if (gone != null) "Replace “$gone”" else "Pin",
                    {
                        viewModel.pin(name, icon, replacing = gone, naming = target.workoutId.takeIf { untitled })
                        close()
                    },
                    Modifier.fillMaxWidth(),
                    enabled = name.isNotBlank() && (!full || gone != null),
                )
                if (current != null) {
                    Button("Unpin", {
                        viewModel.unpin(current.title)
                        close()
                    }, kind = ButtonKind.Quiet)
                }
            }
        }
    }
}

// ---- formatting ----------------------------------------------------------------------------------

private val shortDay = DateTimeFormatter.ofPattern("EEE d MMM")
private val longDay = DateTimeFormatter.ofPattern("EEEE d MMMM")
private val otherYear = DateTimeFormatter.ofPattern("d MMM yyyy")

/** "Today", "Yesterday", "Mon 2 Nov", or with the year when it isn't this one. */
fun dayLabel(date: String, today: LocalDate, long: Boolean = false): String {
    val d = runCatching { LocalDate.parse(date) }.getOrNull() ?: return date
    return when (ChronoUnit.DAYS.between(d, today)) {
        0L -> "Today"
        1L -> "Yesterday"
        else -> d.format(if (d.year != today.year) otherYear else if (long) longDay else shortDay)
    }
}

fun formatWeight(w: Double): String = "%.2f".format(w).trimEnd('0').trimEnd('.', ',')
