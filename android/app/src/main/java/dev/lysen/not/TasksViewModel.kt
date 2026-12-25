package dev.lysen.not

import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.distinctUntilChanged
import android.app.Application
import android.os.Build
import android.provider.Settings
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import dev.lysen.not.core.Device
import dev.lysen.not.core.HabitSummary
import dev.lysen.not.core.GithubRepoChoice
import dev.lysen.not.core.GithubSettings
import dev.lysen.not.core.GithubStatus
import dev.lysen.not.core.IssueDraft
import dev.lysen.not.core.ListShare
import dev.lysen.not.core.NotException
import dev.lysen.not.core.Outline
import dev.lysen.not.core.NewAgent
import dev.lysen.not.core.PairingCode
import dev.lysen.not.core.RepoAsk
import dev.lysen.not.core.RepoCompletion
import dev.lysen.not.core.SyncInfo
import dev.lysen.not.core.SyncState
import dev.lysen.not.core.Snooze
import dev.lysen.not.core.TagInfo
import dev.lysen.not.core.TaskItem
import dev.lysen.not.core.TaskSort
import dev.lysen.not.core.TaskView
import dev.lysen.not.core.inboxId
import dev.lysen.not.core.normalizeTag
import dev.lysen.not.core.somedayViewId
import dev.lysen.not.core.todayViewId
import dev.lysen.not.core.allTasksViewId
import dev.lysen.not.core.upcomingViewId
import dev.lysen.not.core.parsePairingLink
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

data class UiState(
    /** Every list in the user's order, hidden ones too. To browse, use [shownViews]. */
    val views: List<TaskView> = emptyList(),
    val tags: List<TagInfo> = emptyList(),
    /** A view id, or a `#tag` being browsed. */
    val selectedViewId: String = INBOX_ID,
    /** Without the subtasks of the [collapsed] tasks. */
    val outline: Outline = Outline(emptyList(), emptyList()),
    val collapsed: Set<String> = emptySet(),
    /** With nothing open: what the list will show once its start day comes, soonest first. */
    val later: List<TaskItem> = emptyList(),
    /** For the empty state: what a task added here gets, so it shows in this list. */
    val newTaskHint: String = "",
    /** Today only: the habits on today's to-do, done ones included, in the user's order. */
    val todayHabits: List<HabitSummary> = emptyList(),
    /** The task open in the detail sheet, and its subtasks. */
    val openTask: TaskItem? = null,
    val openSubtasks: List<TaskItem> = emptyList(),
    val sync: SyncState? = null,
    /** Null until this device is paired with a server. */
    val syncInfo: SyncInfo? = null,
    val devices: List<Device> = emptyList(),
    val pairingCode: PairingCode? = null,
    /** The AI agent just let in, while its token shows. */
    val newAgent: NewAgent? = null,
    /** A device or share call is in flight. */
    val busy: Boolean = false,
    /** Pairing with a server right now, and why the last try didn't work. */
    val pairing: Boolean = false,
    val pairError: String? = null,
    val error: String? = null,
) {
    /** The lists the user browses. */
    val shownViews: List<TaskView> get() = views.filter { !it.hidden }
    val selectedView: TaskView? get() = views.firstOrNull { it.id == selectedViewId }
    val isToday: Boolean get() = selectedViewId == TODAY_ID
    val isUpcoming: Boolean get() = selectedViewId == UPCOMING_ID
    val isInbox: Boolean get() = selectedViewId == INBOX_ID
    val isSomeday: Boolean get() = selectedViewId == SOMEDAY_ID
    val isAllTasks: Boolean get() = selectedViewId == ALL_TASKS_ID
    /** Browsing a tag that has no saved view. */
    val isTag: Boolean get() = selectedViewId.startsWith("#")
    val title: String get() = selectedView?.title ?: selectedViewId
    val sort: TaskSort get() = selectedView?.sort ?: TaskSort.MANUAL

    /** Today's open tasks planned for an earlier day: what "Move to today" picks up. */
    val earlier: List<TaskItem>
        get() = if (!isToday) emptyList() else outline.open.filter { it.depth == 0u && it.task.start?.let { d -> d < today() } == true }.map { it.task }

    fun count(viewId: String): Int = views.firstOrNull { it.id == viewId }?.openCount?.toInt() ?: 0
}

/** What to show when the list shown is gone: Inbox, else the first one not hidden, else Inbox all the same. */
internal fun homeList(views: List<TaskView>): String =
    INBOX_ID.takeIf { id -> views.none { it.id == id && it.hidden } } ?: views.firstOrNull { !it.hidden }?.id ?: INBOX_ID

/** Something to confirm in a snackbar, with Undo. */
data class Undoable(val message: String)

val INBOX_ID: String = inboxId()
val TODAY_ID: String = todayViewId()
val UPCOMING_ID: String = upcomingViewId()
val SOMEDAY_ID: String = somedayViewId()
val ALL_TASKS_ID: String = allTasksViewId()

/** Minutes after midnight now, for "in 2 hours" and snoozing. */
fun nowMinute(): UInt = java.time.LocalTime.now().let { (it.hour * 60 + it.minute).toUInt() }

class TasksViewModel(application: Application) : AndroidViewModel(application) {
    private val app = application as NotApp
    private val store = app.store
    private val memory = app.screenMemory
    private val _state = MutableStateFlow(UiState(selectedViewId = memory.list ?: INBOX_ID, collapsed = memory.collapsed))
    val state: StateFlow<UiState> = _state.asStateFlow()

    private val _undoables = Channel<Undoable>(Channel.CONFLATED)
    val undoables: Flow<Undoable> = _undoables.receiveAsFlow()

    /** The name from Settings → About phone, e.g. "Galaxy S24". */
    val defaultDeviceName: String =
        Settings.Global.getString(app.contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL

    init {
        // Before pairing, the shared server token was kept here in plain text.
        app.deleteSharedPreferences("sync")
        _state.update { it.copy(syncInfo = run { store.syncInfo() }) }
        viewModelScope.launch { app.changes.collect { reload() } }
        viewModelScope.launch { state.map { it.selectedViewId }.distinctUntilChanged().collect { memory.list = it } }
        viewModelScope.launch { app.syncState.collect { sync -> _state.update { it.copy(sync = sync) } } }
    }

    fun syncNow() = store.syncNow()

    // ---- views and tags ----

    fun select(viewId: String) {
        _state.update { it.copy(selectedViewId = viewId, openTask = null) }
        reloadTasks()
    }

    /** None if [query] is a valid filter, else what's wrong with it. */
    fun checkQuery(query: String): String? = store.checkQuery(query)

    fun countQuery(query: String): Int = run { store.countQuery(query, today()) }?.toInt() ?: 0

    /** The GitHub repositories a list can show, as `owner/name`. */
    fun repos(): List<String> = store.repos()

    /** Those that finish a filter ending in `@…`. */
    fun completeRepo(query: String): List<RepoCompletion> = store.completeRepo(query)

    fun createView(title: String, query: String) {
        run { store.createView(title.trim(), query.trim()) }?.let(::select)
    }

    fun updateView(id: String, title: String, query: String) {
        run { store.updateView(id, title.trim(), query.trim()) }
    }

    fun deleteView(view: TaskView) {
        run { store.deleteView(view.id) } ?: return
        if (_state.value.selectedViewId == view.id) select(homeList(_state.value.views.filter { it.id != view.id }))
        _undoables.trySend(Undoable("“${view.title}” deleted"))
    }

    /** Moves a list right before [before], or last. */
    fun moveView(id: String, before: String?) {
        run { store.moveView(id, before) }
    }

    fun setViewHidden(id: String, hidden: Boolean) {
        run { store.setViewHidden(id, hidden) }
    }

    fun renameTag(old: String, new: String) {
        if (new.isBlank()) return
        run { store.renameTag(old, new) } ?: return
        if (_state.value.selectedViewId == "#$old") select("#" + normalizeTag(new))
    }

    fun deleteTag(tag: String) {
        run { store.deleteTag(tag) } ?: return
        if (_state.value.selectedViewId == "#$tag") select(homeList(_state.value.views))
        _undoables.trySend(Undoable("#$tag removed from its tasks"))
    }

    // ---- today's habits ----

    /** A check-in today until the goal is met, then back to zero, as on the Habits tab. */
    fun toggleHabit(id: String) {
        run { store.toggleHabit(id, today()) }
    }

    /** Drag and drop among today's habits: [order] is their ids after the drop. */
    fun placeHabit(id: String, order: List<String>) {
        run { store.placeHabit(id, order) }
    }

    /** A timed habit has been [on] since [from] (backdating a switch). */
    fun switchHabitSince(id: String, on: Boolean, from: Long) {
        run { store.setHabitState(id, on, from.coerceAtMost(nowMs()), null, nowMs()) }
        app.timedAlerts.refresh()
    }

    fun logHabit(id: String, delta: Long) {
        run { store.logHabit(id, today(), delta) }
    }

    // ---- tasks ----

    fun rename(id: String, title: String) {
        if (title.isNotBlank()) run { store.rename(id, title.trim()) }
    }

    fun addSubtask(title: String, parentId: String) {
        if (title.isNotBlank()) run { store.addTask(parentId, title, today()) }
    }

    /**
     * Adds what was typed in the composer to the shown view (which gives it its tags, Today's date…),
     * dates and tags parsed out, and opens an issue in the [repo] shown with it. Pasted lines make a task
     * each. Returns whether it was added.
     */
    fun quickAdd(text: String, dismissed: List<String> = emptyList(), repo: RepoAsk? = null): Boolean {
        if (text.isBlank()) return false
        val view = _state.value.selectedViewId
        if (text.trim().contains('\n')) {
            val ids = run { store.quickAddLines(view, text, today(), nowMinute()) } ?: return false
            if (ids.size > 1) _undoables.trySend(Undoable("${ids.size} tasks added"))
            return true
        }
        return run { store.quickAdd(view, text, today(), nowMinute(), dismissed, repo) } != null
    }

    /** Completing confirms with Undo, so a stray tap or swipe costs nothing. */
    fun toggle(task: TaskItem) {
        val completing = task.completedAt == null
        run { store.setCompleted(task.id, completing, today()) } ?: return
        if (completing) _undoables.trySend(Undoable("“${task.title}” done"))
    }

    /** Makes a task that follows GitHub a normal one, with Undo. */
    fun unlink(task: TaskItem) {
        run { store.unlink(task.id) } ?: return
        _undoables.trySend(Undoable("“${task.title}” unlinked"))
    }

    /** The owner's GitHub as the server has it, or why it can't be asked. */
    suspend fun github(): Result<GithubStatus> = try {
        Result.success(store.github())
    } catch (e: NotException) {
        Result.failure(e)
    }

    /** Settings → GitHub, as the server has it. [checking]: it's looking at GitHub now, as asked. */
    data class GithubState(
        val settings: GithubSettings? = null,
        val problem: String? = null,
        val busy: Boolean = false,
        val checking: Boolean = false,
    )

    private val _githubState = MutableStateFlow(GithubState())
    val githubState: StateFlow<GithubState> = _githubState.asStateFlow()

    /** One request at a time, so an answer from before a choice doesn't undo it on screen. */
    private val githubTurn = Mutex()

    private fun askGithub(quietly: Boolean = false, body: suspend () -> Unit) {
        viewModelScope.launch {
            githubTurn.withLock {
                _githubState.update { it.copy(busy = !quietly) }
                try {
                    body()
                    _githubState.update { it.copy(problem = null) }
                } catch (e: NotException) {
                    _githubState.update { it.copy(problem = e.userMessage) }
                } finally {
                    _githubState.update { it.copy(busy = false, checking = false) }
                }
            }
        }
    }

    private suspend fun readGithub() {
        val settings = store.githubSettings()
        _githubState.update { it.copy(settings = settings) }
    }

    fun loadGithub() = askGithub(quietly = true) { readGithub() }

    fun checkGithub() = askGithub {
        _githubState.update { it.copy(checking = true) }
        val settings = store.checkGithub()
        _githubState.update { it.copy(settings = settings) }
    }

    /** [open] gets the address to sign in at, in a browser. */
    fun connectGithub(open: (String) -> Unit) = askGithub { open(store.connectGithub()) }

    /** [then] gets whether GitHub confirmed it. */
    fun disconnectGithub(then: (Boolean) -> Unit) = askGithub {
        val confirmed = store.disconnectGithub()
        readGithub()
        then(confirmed)
    }

    /** Shown at once, and put back if the server doesn't take it. */
    fun chooseGithubRepo(repo: GithubRepoChoice, allIssues: Boolean) {
        fun show(all: Boolean) = _githubState.update { s ->
            s.copy(settings = s.settings?.let { it.copy(repos = it.repos.map { r -> if (r.id == repo.id) r.copy(allIssues = all) else r }) })
        }
        show(allIssues)
        askGithub(quietly = true) {
            // Again: a request that was on its way may have shown the choice before.
            show(allIssues)
            try {
                store.chooseGithubRepo(repo.id, allIssues)
            } catch (e: NotException) {
                show(!allIssues)
                throw e
            }
        }
    }

    /** Gives the server a token, which this phone doesn't keep. [then] gets why it wasn't taken, if so. */
    fun setGithubToken(token: String, then: (String?) -> Unit) = askGithub {
        val problem = try {
            val settings = store.setGithubToken(token)
            _githubState.update { it.copy(settings = settings) }
            null
        } catch (e: NotException) {
            e.userMessage
        }
        then(problem)
    }

    fun removeGithubToken(then: () -> Unit) = askGithub {
        val settings = store.removeGithubToken()
        _githubState.update { it.copy(settings = settings) }
        then()
    }

    fun issueDraft(taskId: String): IssueDraft? = run { store.issueDraft(taskId) }

    /** Opens an issue, also when its dialog is closed meanwhile; [then] gets why it didn't work, if so. */
    fun openIssue(taskId: String, repoId: Long, draft: IssueDraft, then: (String?) -> Unit) {
        viewModelScope.launch {
            then(
                try {
                    store.issueFromTask(taskId, repoId, draft)
                    null
                } catch (e: NotException) {
                    e.userMessage
                },
            )
        }
    }

    /** Puts a completed task back, open (from the Logbook). */
    fun restore(task: TaskItem) {
        run { store.setCompleted(task.id, false, today()) }
    }

    fun logbook(limit: Int = 300): List<TaskItem> = run { store.logbook(limit.toUInt()) }.orEmpty()

    fun setSort(viewId: String, sort: TaskSort) {
        run { store.setViewSort(viewId, sort) }
    }

    /**
     * Takes the start date, time, deadline, Someday and repeat out of `text` ("fri 9am by mon every
     * week"); blank clears them all.
     */
    fun setSchedule(id: String, text: String, dismissed: List<String> = emptyList()) {
        if (text.isBlank()) {
            run { store.setSchedule(id, null, null, null, false, null) }
            return
        }
        val p = run { store.parseTask(text, today(), nowMinute(), dismissed) } ?: return
        run { store.setSchedule(id, p.start, p.time, p.deadline, p.someday, p.repeat) }
    }

    /** Only the deadline, from words ("fri", "12 dec"); blank clears it. Keeps the rest. */
    fun setDeadline(task: TaskItem, text: String) {
        val deadline = if (text.isBlank()) null else {
            val p = run { store.parseTask(text, today(), nowMinute(), emptyList()) } ?: return
            p.start ?: p.deadline ?: return
        }
        run { store.setSchedule(task.id, task.start, task.time, deadline, task.someday, task.repeat) }
    }

    /** The day and time picked for a task; its deadline and repeat stay. */
    fun setStart(task: TaskItem, day: String, time: UInt?) {
        run { store.setSchedule(task.id, day, time, task.deadline, false, task.repeat) }
    }

    /** The deadline picked on the calendar; the rest stays. */
    fun setDeadlineDay(task: TaskItem, day: String?) {
        run { store.setSchedule(task.id, task.start, task.time, day, task.someday, task.repeat) }
    }

    fun setSomeday(task: TaskItem) {
        run { store.setSchedule(task.id, null, null, task.deadline, true, task.repeat) } ?: return
        _undoables.trySend(Undoable("Moved to Someday"))
    }

    fun setPriority(id: String, priority: UByte) {
        run { store.setPriority(id, priority) }
    }

    fun setTags(id: String, tags: List<String>) {
        run { store.setTags(id, tags) }
    }

    /** Takes a task out of its GitHub repository, with Undo. */
    fun removeRepo(task: TaskItem) {
        run { store.setRepo(task.id, null) } ?: return
        _undoables.trySend(Undoable("“${task.title}” taken out of ${task.repo}"))
    }

    fun snooze(tasks: List<TaskItem>, to: Snooze) {
        val day = run { store.snooze(tasks.map { it.id }, to, today(), nowMinute()) } ?: return
        val label = scheduleLabel(day, null, null) ?: day
        _undoables.trySend(Undoable(if (tasks.size == 1) "Snoozed to $label" else "${tasks.size} tasks snoozed to $label"))
    }

    /** What slipped past its day comes to today in one step, with Undo. */
    fun moveToToday(tasks: List<TaskItem>) {
        if (tasks.isEmpty()) return
        run { store.reschedule(tasks.map { it.id }, today()) } ?: return
        _undoables.trySend(Undoable(if (tasks.size == 1) "Moved to today" else "${tasks.size} tasks moved to today"))
    }

    /** Open top-level tasks a view shows now, for the Inbox flow. */
    fun viewTasks(viewId: String): List<TaskItem> =
        run { store.viewOutline(viewId, today()) }?.open.orEmpty().filter { it.depth == 0u }.map { it.task }

    fun delete(task: TaskItem) {
        _state.update { if (it.openTask?.id == task.id) it.copy(openTask = null) else it }
        run { store.deleteItem(task.id) } ?: return
        _undoables.trySend(Undoable("Task deleted"))
    }

    fun setNotes(id: String, notes: String) {
        run { store.setNotes(id, notes) }
    }

    /** Tasks matching [query], open first. */
    fun search(query: String): List<TaskItem> = run { store.searchTasks(query, 50u) }.orEmpty()

    /** Drag and drop: [task] goes right before [beforeId] (a top-level row of this view, or a sibling subtask), or last. */
    fun moveBefore(task: TaskItem, beforeId: String?) {
        val parent = task.parentId
        val shownAtTop = _state.value.outline.open.any { it.task.id == task.id && it.depth == 0u }
        if (shownAtTop) {
            run { store.moveInView(_state.value.selectedViewId, task.id, beforeId, today()) }
        } else {
            run { store.moveTaskBefore(task.id, parent, beforeId) }
        }
    }

    /**
     * [task] goes under [parentId] right before its subtask [beforeId] (or last); with no parent,
     * to the top level of this view right before [beforeId] (or last). One undo step.
     */
    fun nest(task: TaskItem, parentId: String?, beforeId: String?, say: Boolean = false) {
        run { store.nestInView(_state.value.selectedViewId, task.id, parentId, beforeId, today()) } ?: return
        // It would vanish under a collapsed one.
        parentId?.let { collapse(it, false) }
        if (say) {
            val parent = parentId?.let { run { store.taskById(it) } }
            _undoables.trySend(Undoable(if (parent != null) "Moved under “${parent.title}”" else "Moved out to the top"))
        }
    }

    /** [subtask] goes right before [beforeId] among its parent's subtasks, or last. */
    fun moveSubtask(subtask: TaskItem, beforeId: String?) {
        run { store.moveTaskBefore(subtask.id, subtask.parentId, beforeId) }
    }

    /** Hides a task's subtasks in the lists, or shows them; on this device only. */
    fun collapse(id: String, collapsed: Boolean) {
        val before = _state.value.collapsed
        if (collapsed == id in before) return
        // Deleted tasks drop out here, so the set doesn't grow forever.
        val after = (if (collapsed) before + id else before - id).filterTo(mutableSetOf()) { taskById(it) != null }
        memory.collapsed = after
        _state.update { it.copy(collapsed = after) }
        reloadTasks()
    }

    fun taskById(id: String): TaskItem? = runCatching { store.taskById(id) }.getOrNull()

    fun indent(task: TaskItem) {
        run { store.indentInView(_state.value.selectedViewId, task.id, today()) }
        taskById(task.id)?.parentId?.let { collapse(it, false) }
    }

    fun outdent(task: TaskItem) {
        run { store.outdentInView(_state.value.selectedViewId, task.id) }
    }

    /** One level out, right after its parent, with Undo. */
    fun moveOut(task: TaskItem) {
        if (run { store.outdentInView(_state.value.selectedViewId, task.id) } == true) {
            _undoables.trySend(Undoable("Moved out of its parent"))
        }
    }

    fun openTask(id: String?) {
        val task = id?.let { run { store.taskById(it) } }
        _state.update { it.copy(openTask = task, openSubtasks = task?.let { t -> run { store.subtasks(t.id) } }.orEmpty()) }
    }

    fun undo() {
        run { store.undo() }
    }

    fun canUndo(): Boolean = store.canUndo()

    /** Changes made on this phone so far, to tell whether one made any (see [InboxFlow]). */
    fun edits(): ULong = store.edits()

    /** From a reminder: the task's sheet, over Today. Gone meanwhile (done elsewhere, deleted): just Today. */
    fun openFromReminder(id: String) {
        select(TODAY_ID)
        if (taskById(id) != null) openTask(id)
    }

    /** First run → Start fresh: a few tasks that show the basics. */
    fun addStarterTasks() {
        run { store.addStarterTasks(today()) }
    }

    fun dismissError() = _state.update { it.copy(error = null) }

    // ---- pairing ----

    fun pair(serverUrl: String, code: String, deviceName: String) {
        if (_state.value.pairing) return
        _state.update { it.copy(pairing = true, pairError = null) }
        viewModelScope.launch {
            try {
                val info = store.pair(serverUrl.trim(), code.trim(), deviceName)
                _state.update { it.copy(syncInfo = info) }
            } catch (e: NotException) {
                _state.update { it.copy(pairError = e.userMessage.replaceFirstChar(Char::uppercase)) }
            } finally {
                _state.update { it.copy(pairing = false) }
            }
        }
    }

    /** Pairs with the server and code in a scanned QR code, or says it isn't a pairing code. */
    fun pairWithLink(scanned: String) {
        val link = parsePairingLink(scanned)
        if (link == null) {
            _state.update { it.copy(pairError = "That QR code isn't a pairing code.") }
        } else {
            pair(link.serverUrl, link.code, defaultDeviceName)
        }
    }

    fun unpair() = launchBusy {
        try {
            store.unpair()
        } finally {
            app.clearSyncState()
            _githubState.value = GithubState()
            _state.update { it.copy(syncInfo = null, devices = emptyList(), pairingCode = null, newAgent = null) }
        }
    }

    fun createPairingCode() = launchBusy {
        // Who's in already, to tell the new one from.
        loadDevices()
        knownDevices = _state.value.devices.map { it.id }.toSet()
        val code = store.createPairingCode()
        _state.update { it.copy(pairingCode = code) }
    }

    fun closePairingCode() = _state.update { it.copy(pairingCode = null) }

    /** Lets an AI agent in, and shows its token. */
    fun addAgent(name: String) = launchBusy {
        // Else it would pass for the device waited for.
        closePairingCode()
        val agent = store.addAgent(name)
        _state.update { it.copy(newAgent = agent) }
        loadDevices()
    }

    fun closeNewAgent() = _state.update { it.copy(newAgent = null) }

    /** Reads the devices again, quietly: when the server is away, a sync round finds out and the page says so. */
    suspend fun refreshDevices() {
        try {
            loadDevices()
        } catch (_: NotException) {
            store.syncNow()
        }
    }

    /** The devices there when the pairing code was made. */
    private var knownDevices: Set<Long> = emptySet()

    /** The device that joined since the pairing code was made, if any. */
    suspend fun newDevice(): Device? {
        refreshDevices()
        return _state.value.devices.firstOrNull { it.id !in knownDevices }
    }

    // ---- shared views ----

    /** Share links of the view the share dialog is open for; null while loading. */
    private val _shares = MutableStateFlow<List<ListShare>?>(null)
    val shares: StateFlow<List<ListShare>?> = _shares.asStateFlow()

    fun loadShares(listId: String) {
        _shares.value = null
        launchBusy { _shares.value = store.shares(listId) }
    }

    fun shareList(listId: String, canEdit: Boolean, then: (ListShare) -> Unit = {}) = launchBusy {
        val share = store.shareList(listId, canEdit)
        _shares.update { it.orEmpty() + share }
        then(share)
    }

    fun revokeShare(share: ListShare) = launchBusy {
        store.revokeShare(share.id)
        _shares.update { it?.filter { s -> s.id != share.id } }
    }

    fun revoke(device: Device) {
        if (device.isCurrent) return unpair()
        launchBusy {
            store.revokeDevice(device.id)
            loadDevices()
        }
    }

    private suspend fun loadDevices() {
        val devices = store.devices()
        _state.update { it.copy(devices = devices) }
    }

    // ---- reading ----

    private fun reload() {
        val views = run { store.views(today()) } ?: return
        val tags = run { store.tags() }.orEmpty()
        _state.update { s ->
            val id = s.selectedViewId
            val selected = id.takeIf { v -> views.any { it.id == v } || (v.startsWith("#") && tags.any { "#" + it.name == v }) } ?: homeList(views)
            s.copy(views = views, tags = tags, selectedViewId = selected)
        }
        reloadTasks()
    }

    private fun reloadTasks() {
        val viewId = _state.value.selectedViewId
        val outline = run { store.viewOutlineCollapsed(viewId, today(), _state.value.collapsed.toList()) } ?: return
        val later = if (outline.open.isEmpty()) run { store.viewLater(viewId, today()) }.orEmpty() else emptyList()
        val hint = run { store.viewDefaults(viewId, today()) }?.let { newTaskHint(it, today()) }.orEmpty()
        val habits = if (viewId == TODAY_ID) run { store.habitsNow(today()) }.orEmpty().filter { it.onToday } else emptyList()
        _state.update { s ->
            // The open task may have been deleted on another device.
            val open = s.openTask?.let { runCatching { store.taskById(it.id) }.getOrNull() }
            s.copy(
                outline = outline,
                later = later,
                newTaskHint = hint,
                todayHabits = habits,
                openTask = open,
                openSubtasks = open?.let { runCatching { store.subtasks(it.id) }.getOrNull() }.orEmpty(),
            )
        }
    }

    private fun <T> run(body: () -> T): T? =
        try {
            body()
        } catch (e: NotException) {
            _state.update { it.copy(error = e.userMessage) }
            null
        }

    private fun launchBusy(body: suspend () -> Unit) {
        _state.update { it.copy(busy = true) }
        viewModelScope.launch {
            try {
                body()
            } catch (e: NotException) {
                _state.update { it.copy(error = e.userMessage) }
            } finally {
                _state.update { it.copy(busy = false) }
            }
        }
    }
}

internal val NotException.userMessage: String
    get() = when (this) {
        is NotException.NotFound -> detail
        is NotException.Invalid -> detail
        is NotException.Internal -> detail
    }


/**
 * "Tap + to add one. It gets #work !1, so it shows here.": what a task added in a list starts
 * with ([defaults], from its filter), said in the words of quick add. Plain when it gets nothing.
 */
fun newTaskHint(defaults: dev.lysen.not.core.ViewDefaults, today: String): String {
    val words = buildList {
        defaults.tags.forEach { add("#$it") }
        defaults.repo?.let { add("@$it") }
        if (defaults.priority > 0u) add("!${4 - defaults.priority.toInt()}")
        defaults.start?.let { start ->
            val tomorrow = runCatching { java.time.LocalDate.parse(today).plusDays(1).toString() }.getOrNull()
            add(
                when (start) {
                    today -> "today"
                    tomorrow -> "tomorrow"
                    else -> start
                },
            )
        }
        if (defaults.someday) add("someday")
    }
    return if (words.isEmpty()) "Tap + to add one." else "Tap + to add one. It gets ${words.joinToString(" ")}, so it shows here."
}
