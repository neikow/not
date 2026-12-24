package dev.lysen.not

import android.app.Application
import androidx.glance.appwidget.updateAll
import dev.lysen.not.core.NotException
import dev.lysen.not.core.NotStore
import dev.lysen.not.core.StoreObserver
import dev.lysen.not.core.SyncState
import dev.lysen.not.widget.HabitsWidget
import dev.lysen.not.widget.NextWidget
import dev.lysen.not.widget.NoteWidget
import dev.lysen.not.widget.NotesWidget
import dev.lysen.not.widget.TasksWidget
import dev.lysen.not.widget.TimedWidget
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import java.io.File

/**
 * Owns the process-wide store so the activity, widgets and background sync share one replica, and
 * starts live sync as soon as anything opens it.
 */
open class NotApp : Application() {
    private val _changes = MutableStateFlow(0L)

    /** Bumped on every change to the store (local or pulled): re-query what is on screen. */
    val changes: StateFlow<Long> = _changes.asStateFlow()

    private val _syncState = MutableStateFlow<SyncState?>(null)

    /** Latest live-sync state; null while unpaired. */
    val syncState: StateFlow<SyncState?> = _syncState.asStateFlow()

    private val _lastSynced = MutableStateFlow<Long?>(null)

    /** When live sync last finished a round (Unix millis); null until it has, since the app started. */
    val lastSynced: StateFlow<Long?> = _lastSynced.asStateFlow()

    // Called from Rust threads.
    private val observer = object : StoreObserver {
        override fun onChange() = _changes.update { it + 1 }

        override fun onSyncState(state: SyncState) {
            _syncState.value = state
            if (state is SyncState.Synced) _lastSynced.value = System.currentTimeMillis()
        }
    }

    val store: NotStore by lazy {
        NotStore(File(filesDir, "not.db").path).also {
            it.setObserver(observer)
            try {
                it.startSync()
            } catch (_: NotException) {
                // Unreadable credentials: the sync dialog shows the device as unpaired.
            }
        }
    }

    val restTimer: RestTimer by lazy { RestTimer(this) }

    val reminders: Reminders by lazy { Reminders(this) }

    /** Live notifications and reminders for timed habits (this phone only). */
    val timedAlerts: TimedAlerts by lazy { TimedAlerts(this) }

    /** Saved places and the tasks to remind about there (this phone only). */
    val places: Places by lazy { Places(this) }

    /** Where the app was left, to reopen there. */
    val screenMemory: ScreenMemory by lazy { ScreenMemory(this) }

    /** Work that goes on as long as the app does. */
    protected val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    @OptIn(FlowPreview::class)
    override fun onCreate() {
        super.onCreate()
        CrashReports.install(this)
        SyncWorker.schedulePeriodic(this)
        // What's been in the trash for 30 days goes for good, on every device (idempotent).
        scope.launch { runCatching { store.purgeTrash(System.currentTimeMillis()) } }
        // Widgets whose session ended need a nudge to re-render; coalesce bursts like a big pull.
        scope.launch {
            changes.drop(1).debounce(300).collect {
                listOf(TasksWidget(), NextWidget(), HabitsWidget(), TimedWidget(), NotesWidget(), NoteWidget()).forEach { it.updateAll(this@NotApp) }
            }
        }
        // Alarms follow the tasks: a new time, a completion, a pull from another device.
        scope.launch {
            changes.debounce(1000).collect {
                reminders.reschedule()
                timedAlerts.refresh()
            }
        }
    }

    fun clearSyncState() {
        _syncState.value = null
        _lastSynced.value = null
    }
}
