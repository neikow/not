package dev.lysen.not

import dev.lysen.not.core.NextSet
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.distinctUntilChanged
import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import dev.lysen.not.core.CatalogExercise
import dev.lysen.not.core.ExerciseLog
import dev.lysen.not.core.MuscleSets
import dev.lysen.not.core.NotException
import dev.lysen.not.core.Workout
import dev.lysen.not.core.WorkoutPin
import dev.lysen.not.core.WorkoutExercise
import dev.lysen.not.core.WorkoutSummary
import dev.lysen.not.core.expandSets
import dev.lysen.not.core.parseSets
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import java.time.LocalDate

/** A session just completed: what was done, and exercises to offer for one more. */
data class Finished(val workoutId: String, val exercises: Int, val sets: Int, val suggestions: List<String>)

data class WorkoutsState(
    /** Latest first. */
    val workouts: List<WorkoutSummary> = emptyList(),
    /** The session open in the editor. */
    val openId: String? = null,
    val open: Workout? = null,
    /** Exercise names used so far, most recent first. */
    val exerciseNames: List<String> = emptyList(),
    val today: LocalDate = LocalDate.now(),
    /** Working sets per muscle since Monday. */
    /** Every exercise of the open session just got ticked off: the completion sheet. */
    val finished: Finished? = null,
    /** Pinned workouts, at most three (ADR 0022). */
    val pins: List<WorkoutPin> = emptyList(),
    /** Bumped on every change to the store, for what's read from it outside this state (links, history). */
    val revision: Long = 0,
    val error: String? = null,
)

class WorkoutsViewModel(application: Application) : AndroidViewModel(application) {
    private val app = application as NotApp
    private val store = app.store
    val timer: RestTimer = app.restTimer
    private val memory = app.screenMemory
    private val _state = MutableStateFlow(WorkoutsState(openId = memory.workout))
    val state: StateFlow<WorkoutsState> = _state.asStateFlow()

    /** Whether sets are typed as shorthand rather than entered by their numbers. */
    private val _typesSets = MutableStateFlow(memory.typesSets)
    val typesSets: StateFlow<Boolean> = _typesSets.asStateFlow()

    fun typeSets(on: Boolean) {
        memory.typesSets = on
        _typesSets.value = on
    }

    private val _undoables = Channel<Undoable>(Channel.CONFLATED)
    val undoables: Flow<Undoable> = _undoables.receiveAsFlow()

    init {
        viewModelScope.launch { app.changes.collect { reload() } }
        // Cleared by reload() if the workout was deleted meanwhile.
        viewModelScope.launch { state.map { it.openId }.distinctUntilChanged().collect { memory.workout = it } }
    }

    fun refreshToday() {
        val now = LocalDate.now()
        if (now != _state.value.today) _state.update { it.copy(today = now) }
    }

    /** The open workout as it was made, when it was made just now. */
    private var fresh: Workout? = null

    fun open(id: String?) {
        if (id != null) memory.lastWorkout = id
        val left = fresh?.takeIf { it.id != id }
        _state.update { it.copy(openId = id) }
        if (left != null) {
            fresh = null
            discardIfUnused(left)
        }
        reload()
    }

    /** Opens the workout [make] makes; closed again as it is, it goes. */
    private fun openNew(make: () -> String) {
        // A pin may lead to today's session, which was there already.
        val before = run { store.workouts() }.orEmpty().map { it.id }
        val id = run(make) ?: return
        open(id)
        if (id !in before) fresh = _state.value.open
    }

    /** Removes the workout [made] and left without a change, with Undo; resting counts as using it. */
    private fun discardIfUnused(made: Workout) {
        if (timer.endsAt.value != null || run { store.workout(made.id) } != made) return
        run { store.discardWorkout(made.id) } ?: return
        _undoables.trySend(Undoable("Unused workout deleted"))
    }

    /** Back to the workout last opened, if it's still there (reload clears a deleted one). */
    fun reopenLast() = open(memory.lastWorkout ?: memory.workout)

    fun newWorkout() {
        refreshToday()
        openNew { store.createWorkout(today(), "") }
    }

    /** Starts (or reopens, when it's already today's) the workout a pin stands for. */
    fun startPinned(pin: WorkoutPin) {
        refreshToday()
        openNew { store.startPinned(pin.title, today()) }
    }

    /**
     * Pins workouts titled [title] (in the place of the pin [replacing], if given), or changes the
     * pin's icon. Pins go by title, so an untitled workout, [naming], takes it as its name first.
     */
    fun pin(title: String, icon: PinIcon, replacing: String? = null, naming: String? = null) {
        val name = title.trim()
        val isNew = _state.value.pins.none { it.title.equals(name, ignoreCase = true) }
        _state.value.workouts.firstOrNull { it.id == naming }?.let { w ->
            run { store.updateWorkout(w.id, w.date, name) } ?: return
        }
        run { if (replacing != null) store.replacePin(replacing, name, icon.id) else store.pinWorkout(name, icon.id) } ?: return
        if (isNew) _undoables.trySend(Undoable("“$name” pinned"))
    }

    fun unpin(title: String) {
        run { store.unpinWorkout(title) } ?: return
        _undoables.trySend(Undoable("“$title” unpinned"))
    }

    fun repeat(id: String) {
        refreshToday()
        openNew { store.repeatWorkout(id, today()) }
    }

    fun update(workout: Workout, date: String = workout.date, title: String = workout.title) {
        run { store.updateWorkout(workout.id, date, title) }
    }

    fun delete(workout: WorkoutSummary) {
        // Deleted by hand, so it goes to the trash like any other.
        if (fresh?.id == workout.id) fresh = null
        if (_state.value.openId == workout.id) open(null)
        run { store.deleteWorkout(workout.id) } ?: return
        _undoables.trySend(Undoable("Workout deleted"))
    }

    /** Returns the new exercise's id. */
    fun addExercise(workoutId: String, name: String): String? =
        if (name.isBlank()) null else run { store.addExercise(workoutId, name.trim(), "") }

    fun rename(exercise: WorkoutExercise, name: String) {
        if (name.isNotBlank() && name.trim() != exercise.name) run { store.updateExercise(exercise.id, name.trim(), exercise.sets) }
    }

    fun setSets(exercise: WorkoutExercise, lines: List<String>) {
        run { store.updateExercise(exercise.id, exercise.name, lines.joinToString("\n")) }
    }

    /**
     * Ticks a set off (or back on). Ticking a working set starts the rest timer if that's on, and
     * ticking the last open set ticks the exercise off too.
     */
    fun toggleSet(exercise: WorkoutExercise, index: Int) {
        val line = exercise.lines.getOrNull(index) ?: return
        val done = !line.done
        val lines = exercise.lines.map { it.raw }.toMutableList()
        lines[index] = markDone(line.raw, done)
        setSets(exercise, lines)
        if (!done) {
            if (exercise.done) setDone(exercise, false)
            return
        }
        if (!line.warmup && line.reps.isNotEmpty() && timer.startsAfterSet.value) timer.start()
        val sets = exercise.lines.filterIndexed { i, l -> l.parsed && i != index }
        if (!exercise.done && sets.all { it.done }) {
            run { store.setExerciseDone(exercise.id, true) }
            checkFinished()
        }
    }

    /** Removes one set line (lines already one per set), with Undo. */
    fun deleteSet(exercise: WorkoutExercise, index: Int) {
        val lines = exercise.lines.map { it.raw }
        if (index !in lines.indices) return
        setSets(exercise, lines.filterIndexed { i, _ -> i != index })
        _undoables.trySend(Undoable("Set removed"))
    }

    /**
     * Appends a line of sets, one line per set and ticked off (typed in = just done); a logged
     * working set starts the rest timer if that's on.
     */
    fun addSets(exercise: WorkoutExercise, text: String) {
        val line = text.trim()
        if (line.isEmpty()) return
        val sets = expandSets(line).lines().map { if (parseSets(it).firstOrNull()?.parsed == true) markDone(it, true) else it }
        setSets(exercise, exercise.lines.map { it.raw } + sets)
        val parsed = parseSets(line).firstOrNull()
        // Sets only: a swim or a run isn't followed by a rest.
        if (parsed != null && parsed.parsed && !parsed.warmup && parsed.reps.isNotEmpty() && timer.startsAfterSet.value) timer.start()
    }

    /** The numbers a new set starts from; null for what's logged by distance or time. */
    fun nextSet(exercise: WorkoutExercise): NextSet? = run { store.nextSet(exercise.id) }

    fun setDone(exercise: WorkoutExercise, done: Boolean) {
        run { store.setExerciseDone(exercise.id, done) } ?: return
        if (done) checkFinished()
    }

    /** Ticking off the last open exercise completes the session: offer to end it or add one more. */
    private fun checkFinished() {
        val id = _state.value.openId ?: return
        val workout = run { store.workout(id) } ?: return
        if (workout.exercises.isEmpty() || !workout.exercises.all { it.done }) return
        // One more was picked from here already: that one done is the end, no need to ask again.
        if (memory.oneMoreIn == id) return
        val sets = workout.exercises.sumOf { e -> e.lines.filter { it.parsed && !it.warmup }.sumOf { it.reps.size.coerceAtLeast(1) } }
        val suggestions = run { store.exerciseSuggestions(id, 6u) }.orEmpty()
        _state.update { it.copy(finished = Finished(id, workout.exercises.size, sets, suggestions)) }
    }

    /** Done for today: the rest countdown stops and the session closes. */
    fun endWorkout() {
        _state.update { it.copy(finished = null) }
        timer.stop()
        open(null)
    }

    /** Back to the session, with [name] added as one more exercise when given; returns its id. */
    fun keepGoing(name: String? = null): String? {
        val id = _state.value.finished?.workoutId
        _state.update { it.copy(finished = null) }
        if (id == null || name == null) return null
        memory.oneMoreIn = id
        return addExercise(id, name)
    }

    fun deleteExercise(exercise: WorkoutExercise) {
        run { store.deleteExercise(exercise.id) } ?: return
        _undoables.trySend(Undoable("“${exercise.name}” removed"))
    }

    fun moveExercise(exercise: WorkoutExercise, index: Int) {
        run { store.moveExercise(exercise.id, index.coerceAtLeast(0).toUInt()) }
    }

    fun history(name: String): List<ExerciseLog> = run { store.exerciseHistory(name, 30u) }.orEmpty()

    fun searchExercises(query: String, limit: Int = 8): List<CatalogExercise> = store.searchExercises(query, limit.toUInt())

    fun exerciseInfo(name: String): CatalogExercise? = store.exerciseInfo(name)

    /** Null unlinks the name from the catalogue. */
    fun link(name: String, catalogId: String?) {
        run { store.linkExercise(name, catalogId) } ?: return
        reload()
    }

    /** Sessions from a text log (demo data); returns how many were added. */
    private fun import(text: String): Int {
        refreshToday()
        return run { store.importWorkouts(text, today()) }?.toInt() ?: 0
    }

    fun undo() {
        run { store.undo() }
    }

    fun dismissError() = _state.update { it.copy(error = null) }

    /** Debug builds: sample sessions on an empty device, for screenshots. */
    fun seedDemo() {
        if (!BuildConfig.DEBUG || _state.value.workouts.isNotEmpty()) return
        import(
            """
            30/10
            Tirage vertical (large)
            66kg x 8 x 3
            Straight Arm Pulldown (double)
            24.8kg x (10 x 2 + 8)
            Curl Biceps Haltères
            14kg x 10 x 2

            02/11
            Bench Haltères
            E 18kg x 10
            24kg x 10 x 3
            Shrugs
            24kg x 20
            24kg x 15 x 2
            Abdos
            """.trimIndent(),
        )
        searchExercises("Développé couché avec haltères", 1).firstOrNull()?.let { link("Bench Haltères", it.id) }
        reload()
        val first = _state.value.workouts.firstOrNull() ?: return
        val copy = run { store.repeatWorkout(first.id, today()) } ?: return
        run { store.workout(copy) }?.exercises?.firstOrNull()?.let {
            run { store.updateExercise(it.id, it.name, "E 18kg x 10\n26kg x 10 x 2\n26kg x 8\nfelt strong") }
        }
        open(copy)
    }

    private fun today() = _state.value.today.toString()

    private fun reload() {
        val workouts = run { store.workouts() } ?: return
        val names = run { store.exerciseNames() }.orEmpty()
        val openId = _state.value.openId?.takeIf { id -> workouts.any { it.id == id } }
        val open = openId?.let { run { store.workout(it) } }
        val today = _state.value.today
        val pins = store.workoutPins()
        _state.update { it.copy(workouts = workouts, exerciseNames = names, openId = openId, open = open, pins = pins, revision = it.revision + 1) }
    }

    private fun <T> run(body: () -> T): T? =
        try {
            body()
        } catch (e: NotException) {
            _state.update { it.copy(error = e.userMessage) }
            null
        }
}

/** Starts a set line that's done; the core's `DONE_MARK`, which reads ✓ and ✔. */
private const val DONE_MARK = "✓ "

/** [raw] with the done mark added or taken off. */
fun markDone(raw: String, done: Boolean): String {
    val bare = raw.trim().removePrefix("✓").removePrefix("✔").trim()
    return if (done) DONE_MARK + bare else bare
}
