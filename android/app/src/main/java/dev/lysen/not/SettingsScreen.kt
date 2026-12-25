package dev.lysen.not

import androidx.compose.ui.semantics.semantics
import androidx.activity.compose.LocalActivity
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import dev.lysen.not.ui.PullAction
import dev.lysen.not.ui.Switch
import dev.lysen.not.ui.switches
import dev.lysen.not.ui.clay
import androidx.activity.compose.BackHandler
import androidx.compose.runtime.key
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.draw.rotate
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.compose.rememberLauncherForActivityResult
import android.os.Build
import android.Manifest
import dev.lysen.not.ui.ToastHost
import dev.lysen.not.ui.ToastState
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.lysen.not.ui.Button
import dev.lysen.not.ui.CardDialog
import dev.lysen.not.ui.Divider
import dev.lysen.not.ui.Icon
import dev.lysen.not.ui.IconButton
import dev.lysen.not.ui.LocalPageShown
import dev.lysen.not.ui.Pages
import dev.lysen.not.ui.slidePages
import dev.lysen.not.ui.LargeTitleScreen
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.Text
import dev.lysen.not.ui.pressable
import dev.lysen.not.widget.HabitsWidgetReceiver
import dev.lysen.not.widget.NoteWidgetReceiver
import dev.lysen.not.widget.NotesWidgetReceiver
import dev.lysen.not.widget.TasksWidgetReceiver
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** What Settings holds, one page each. A page with a [parent] opens from it, and back returns there. */
private enum class SettingsPage(val title: String, val icon: Int, val parent: SettingsPage? = null) {
    Sync("Sync", R.drawable.ic_sync),
    Reminders("Reminders", R.drawable.ic_schedule),
    Widgets("Widgets", R.drawable.ic_add_task),
    Workouts("Workouts", R.drawable.ic_fitness),
    Gestures("Gestures", R.drawable.ic_swipe),
    GitHub("GitHub", R.drawable.ic_github),
    Trash("Trash", R.drawable.ic_delete),
    Backup("Import & export", R.drawable.ic_copy),
    Support("Support not", R.drawable.ic_favorite),
    About("About", R.drawable.ic_info),
    Licenses("Open-source licenses", R.drawable.ic_code, parent = About),
}

/** The list, in cards: how the app behaves, your data, the app itself. Sync has a card of its own. */
private val PageGroups = listOf(
    listOf(SettingsPage.Reminders, SettingsPage.Widgets, SettingsPage.Workouts, SettingsPage.Gestures),
    listOf(SettingsPage.GitHub, SettingsPage.Trash, SettingsPage.Backup),
    listOfNotNull(SettingsPage.Support.takeIf { Links.support.isNotEmpty() }, SettingsPage.About),
)

/** How far in a page is; null is the list of them. */
private val SettingsPage?.depth: Int get() = if (this == null) 0 else 1 + parent.depth

/** A list of categories; each opens its own page, and back returns to the list. */
@Composable
fun SettingsScreen(tasks: TasksViewModel, workouts: WorkoutsViewModel, onBack: () -> Unit) {
    val state by tasks.state.collectAsStateWithLifecycle()
    var page by rememberSaveable { mutableStateOf<SettingsPage?>(null) }
    val bottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val toasts = remember { ToastState() }
    val app = LocalContext.current.applicationContext as NotApp
    val version by app.changes.collectAsState()
    val trash = remember(version) { runCatching { app.store.trash() }.getOrDefault(emptyList()) }

    Box(Modifier.fillMaxSize()) {
    Pages(page, transition = { slidePages(forward = targetState.depth > initialState.depth) }) { shown -> if (shown == null) {
        LargeTitleScreen(
            title = "Settings",
            navigation = { IconButton(R.drawable.ic_arrow_back, "Back", onBack) },
            bottomPadding = bottom,
        ) {
            item(key = "sync") { SyncCard(state) { page = SettingsPage.Sync } }
            item(key = "pages") {
                PageGroups.forEach { group ->
                    Section(null, padded = false) {
                        // GitHub is the server's: nothing to set up without one.
                        group.filter { it != SettingsPage.GitHub || state.syncInfo != null }.forEachIndexed { i, p ->
                            if (i > 0) RowDivider()
                            SettingRow(p.title, p.icon, value = value(p, trash.size, app.reminders.canNotify), end = RowEnd.Page) { page = p }
                        }
                    }
                }
            }
        }
    } else {
        BackHandler(LocalPageShown.current) { page = shown.parent }
        // Keyed so each page starts at its top.
        key(shown) {
            LargeTitleScreen(
                title = shown.title,
                navigation = { IconButton(R.drawable.ic_arrow_back, shown.parent?.title ?: "Settings", { page = shown.parent }) },
                actions = if (shown == SettingsPage.Trash) ({ EmptyTrashButton(trash, toasts) }) else null,
                pull = if (shown == SettingsPage.Sync && state.syncInfo != null) PullAction("Sync now", R.drawable.ic_sync, tasks::syncNow) else null,
                bottomPadding = bottom,
            ) {
                when (shown) {
                    SettingsPage.Sync -> item(key = "sync") { SyncPage(state, tasks, toasts) }
                    SettingsPage.Reminders -> item(key = "reminders") { RemindersPage() }
                    SettingsPage.GitHub -> item(key = "github") { GitHubPage(tasks, toasts) }
                    SettingsPage.Trash -> trashPage(trash, toasts)
                    SettingsPage.Backup -> item(key = "backup") { BackupPage(toasts) }
                    SettingsPage.Widgets -> item(key = "widgets") { WidgetsPage() }
                    SettingsPage.Workouts -> item(key = "workouts") { WorkoutsPage(workouts) }
                    SettingsPage.Gestures -> item(key = "gestures") { GesturesPage() }
                    SettingsPage.Support -> item(key = "support") { SupportPage() }
                    SettingsPage.About -> item(key = "about") { AboutPage(onLicenses = { page = SettingsPage.Licenses }) }
                    SettingsPage.Licenses -> licensesPage()
                }
            }
        }
    } }
    ToastHost(toasts, Modifier.align(Alignment.BottomCenter).padding(bottom = bottom + 16.dp))
    }

    state.error?.let {
        CardDialog(
            title = "Something went wrong",
            onDismiss = tasks::dismissError,
            buttons = { Button("OK", tasks::dismissError) },
        ) { Text(it, color = Not.colors.inkMuted) }
    }
}

/** What a row says at its end, when there's something to know before opening it. */
private fun value(page: SettingsPage, trashed: Int, canNotify: Boolean): String? = when (page) {
    SettingsPage.Trash -> trashed.takeIf { it > 0 }?.toString()
    SettingsPage.Reminders -> if (canNotify) null else "Off"
    SettingsPage.About -> BuildConfig.VERSION_NAME.substringBefore('-')
    else -> null
}

/** Where tapping a [SettingRow] leads. */
internal enum class RowEnd { None, Page, Web, Add }

/** A line of a settings card: an icon on a soft tile, a title, and only when needed a [detail] under it. */
@Composable
internal fun SettingRow(title: String, icon: Int, detail: String? = null, value: String? = null, end: RowEnd = RowEnd.None, onClick: () -> Unit) {
    val colors = Not.colors
    Row(
        Modifier
            .fillMaxWidth()
            .pressable(onClick, pressedScale = 0.985f)
            .heightIn(min = 60.dp)
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(36.dp).clay(colors.clay.soft, RoundedCornerShape(12.dp)), contentAlignment = Alignment.Center) {
            Icon(icon, null, tint = colors.accentInk, size = 20.dp)
        }
        Column(Modifier.weight(1f).padding(start = 14.dp, end = 8.dp)) {
            Text(title, style = Not.type.body)
            if (detail != null) Text(detail, style = Not.type.caption, color = colors.inkMuted)
        }
        if (value != null) Text(value, style = Not.type.caption, color = colors.inkMuted, maxLines = 1, modifier = Modifier.padding(end = 6.dp))
        when (end) {
            RowEnd.None -> {}
            RowEnd.Page -> Icon(R.drawable.ic_expand_more, null, tint = colors.inkFaint, size = 20.dp, modifier = Modifier.rotate(-90f))
            RowEnd.Web -> Icon(R.drawable.ic_open_in_new, null, tint = colors.inkFaint, size = 18.dp)
            RowEnd.Add -> Icon(R.drawable.ic_add, null, tint = colors.inkFaint, size = 20.dp)
        }
    }
}

/** Between two [SettingRow]s, starting where their titles do. */
@Composable
internal fun RowDivider(start: Dp = 66.dp) = Divider(Modifier.padding(start = start, end = 16.dp))

@Composable
private fun WidgetsPage() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val widgets = listOf(
        Triple("Tasks", R.drawable.ic_task_alt, TasksWidgetReceiver::class.java),
        Triple("Up next", R.drawable.ic_today, dev.lysen.not.widget.NextWidgetReceiver::class.java),
        Triple("Habits", R.drawable.ic_repeat, HabitsWidgetReceiver::class.java),
        Triple("Timed habit", R.drawable.ic_timer, dev.lysen.not.widget.TimedWidgetReceiver::class.java),
        Triple("Notes", R.drawable.ic_note, NotesWidgetReceiver::class.java),
        Triple("One note", R.drawable.ic_checklist, NoteWidgetReceiver::class.java),
    )
    Section("Add to the home screen", padded = false) {
        widgets.forEachIndexed { i, (title, icon, receiver) ->
            if (i > 0) RowDivider()
            SettingRow(title, icon, end = RowEnd.Add) { scope.launch { Shortcuts.requestWidget(context, receiver) } }
        }
    }
    if (Shortcuts.canRequestTile) {
        Section("Add to Quick Settings", padded = false) {
            SettingRow("New task", R.drawable.ic_add_task, end = RowEnd.Add) { Shortcuts.requestTile(context) }
        }
    }
}

/** Every shortcut by touch. All but dragging only speed up something a button does too (ADR 0033). */
@Composable
private fun GesturesPage() {
    GestureGroup(
        "Rows",
        "Swipe right" to "Does it: completes a task, checks in a habit, repeats a workout",
        "Swipe left" to "Deletes a task or a workout. Undo brings it back",
        "Hold" to "More to do with it: tomorrow, tags, move, pin, delete",
        "Hold, then drag" to "Reorders. Drag a task sideways to put it under the one above, or back out",
    )
    GestureGroup(
        "Lists and titles",
        "Swipe the title sideways" to "Next or previous task list",
        "Hold the title" to "Back to Today",
        "Pull down" to "Opens your lists, or the search in Notes",
        "Hold a folder" to "Rename or delete it",
    )
    GestureGroup(
        "Tab bar",
        "Tap a tab again" to "Tasks: your lists. Habits: the first one still to do. Notes: search. Workouts: today's",
        "Hold a tab" to "Tasks: your lists. Notes: folders. Workouts: start one",
        "Hold +" to "Tasks: a new list. Notes: a new folder. Workouts: repeat the last one",
    )
    GestureGroup(
        "Inside",
        "Hold a set" to "Copy, move, make it a warm-up, delete",
        "Hold Start or Pause" to "It happened earlier",
        "Hold a pin" to "Change its icon, or unpin it",
    )
}

@Composable
private fun GestureGroup(title: String, vararg gestures: Pair<String, String>) {
    Section(title, padded = false) {
        gestures.forEachIndexed { i, (gesture, does) ->
            if (i > 0) RowDivider(16.dp)
            Column(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}.padding(horizontal = 16.dp, vertical = 12.dp)) {
                Text(gesture, style = Not.type.body)
                Text(does, style = Not.type.caption, color = Not.colors.inkMuted)
            }
        }
    }
}

@Composable
private fun WorkoutsPage(viewModel: WorkoutsViewModel) {
    val auto by viewModel.timer.startsAfterSet.collectAsStateWithLifecycle()
    val top by viewModel.timer.atTop.collectAsStateWithLifecycle()
    Section("Rest timer", padded = false) {
        ToggleRow("Start after each set", null, auto) { viewModel.timer.setStartsAfterSet(it) }
        RowDivider(16.dp)
        ToggleRow("Show in the top bar", "Instead of floating at the bottom", top) { viewModel.timer.setAtTop(it) }
    }
}

/** What saving a backup says: how many pictures it lacks, if any aren't on this device. */
internal fun backupSaved(missing: Int): String = when (missing) {
    0 -> "Backup saved"
    1 -> "Backup saved, without a picture that isn't on this device"
    else -> "Backup saved, without $missing pictures that aren't on this device"
}

/** Saves a backup at [uri] and returns how many pictures it lacks. It can take a while: call it off the main thread. */
internal fun saveBackup(context: android.content.Context, store: dev.lysen.not.core.NotStore, uri: android.net.Uri): Int =
    throughFile(context) { file ->
        val missing = store.saveBackup(file.path)
        context.contentResolver.openOutputStream(uri, "wt")!!.use { out -> file.inputStream().use { it.copyTo(out) } }
        missing.toInt()
    }

/** Merges the backup file at [uri] in. It can take a while: call it off the main thread. */
internal fun restoreBackup(context: android.content.Context, store: dev.lysen.not.core.NotStore, uri: android.net.Uri): Result<Unit> = runCatching {
    throughFile(context) { file ->
        context.contentResolver.openInputStream(uri)!!.use { from -> file.outputStream().use { from.copyTo(it) } }
        store.restoreBackup(file.path)
    }
}

/**
 * Backups pass through a file of ours: with many pictures they don't fit in memory, and the core needs a path, which
 * what the system picker gives (Drive, say) may not have.
 */
private fun <T> throughFile(context: android.content.Context, use: (java.io.File) -> T): T {
    val file = java.io.File.createTempFile("backup", null, context.cacheDir)
    return try {
        use(file)
    } finally {
        file.delete()
    }
}

/** Files go wherever the system picker says: Downloads, Drive, a USB stick. */
@Composable
private fun BackupPage(toasts: ToastState) {
    val context = LocalContext.current
    val store = (context.applicationContext as NotApp).store
    val scope = rememberCoroutineScope()
    fun say(message: String) = scope.launch { toasts.show(message) }
    // Off the main thread: with pictures, a backup can take a while. [write] returns what to say after.
    fun save(uri: android.net.Uri?, write: (android.net.Uri) -> String) {
        uri ?: return
        scope.launch {
            val message = withContext(Dispatchers.IO) {
                runCatching { write(uri) }.getOrElse { "Couldn't save: ${it.message}" }
            }
            toasts.show(message)
        }
    }
    val stamp = java.time.LocalDate.now().toString()
    val exportJson = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { uri ->
        save(uri) {
            val content = store.exportJson(stamp).toByteArray()
            context.contentResolver.openOutputStream(it, "wt")!!.use { out -> out.write(content) }
            "Exported"
        }
    }
    val backup = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { uri ->
        save(uri) { backupSaved(saveBackup(context, store, it)) }
    }
    val restore = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        uri ?: return@rememberLauncherForActivityResult
        scope.launch {
            val restored = withContext(Dispatchers.IO) { restoreBackup(context, store, uri) }
            toasts.show(restored.fold({ "Backup merged in" }, { if (it is dev.lysen.not.core.NotException) it.userMessage else "Couldn't read that file" }))
        }
    }
    val importFile = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        uri ?: return@rememberLauncherForActivityResult
        TaskImport.run(context, uri)
            .onSuccess { say(TaskImport.message(it)) }
            .onFailure { say(TaskImport.failure(it)) }
    }
    Section("Backup", padded = false) {
        SettingRow("Save a backup", R.drawable.ic_copy, "Everything, pictures too") { backup.launch("not-backup-$stamp.notbackup") }
        RowDivider()
        SettingRow("Restore a backup", R.drawable.ic_history, "Adds to what's here") { restore.launch(arrayOf("*/*")) }
    }
    Section("Other apps", padded = false) {
        SettingRow("Import from Todoist or TickTick", R.drawable.ic_add_task) { importFile.launch(TaskImport.types) }
        RowDivider()
        SettingRow("Export as JSON", R.drawable.ic_code, "Without pictures") { exportJson.launch("not-export-$stamp.json") }
    }
}

/** The system's page for this app's notifications. */
private fun openNotificationSettings(context: android.content.Context) {
    runCatching {
        context.startActivity(
            android.content.Intent(android.provider.Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                .putExtra(android.provider.Settings.EXTRA_APP_PACKAGE, context.packageName),
        )
    }
}

@Composable
private fun RemindersPage() {
    val context = LocalContext.current
    val reminders = (context.applicationContext as NotApp).reminders
    val s by reminders.settings.collectAsStateWithLifecycle()
    var allowed by remember { mutableStateOf(reminders.canNotify) }
    val activity = LocalActivity.current
    fun mayExplain() = Build.VERSION.SDK_INT >= 33 &&
        activity?.shouldShowRequestPermissionRationale(Manifest.permission.POST_NOTIFICATIONS) == true
    var couldExplain by remember { mutableStateOf(false) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        allowed = granted
        // Refused for good earlier, Android answers no without asking: its settings page is the way left.
        if (!granted && !couldExplain && !mayExplain()) openNotificationSettings(context)
    }
    if (!allowed) {
        Section(null) {
            Text("Notifications are off", style = Not.type.bodyStrong)
            Button("Allow notifications", {
                val granted = Build.VERSION.SDK_INT < 33 ||
                    context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == android.content.pm.PackageManager.PERMISSION_GRANTED
                if (granted) {
                    // Nothing to ask for: they're switched off in the system's settings.
                    openNotificationSettings(context)
                } else {
                    couldExplain = mayExplain()
                    ask.launch(Manifest.permission.POST_NOTIFICATIONS)
                }
            }, icon = R.drawable.ic_schedule)
        }
    }
    // Both are rechecked when the page comes back from the system screen that allows them.
    var exact by remember { mutableStateOf(reminders.canExact) }
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current
    androidx.compose.runtime.DisposableEffect(lifecycle) {
        val observer = androidx.lifecycle.LifecycleEventObserver { _, event ->
            if (event == androidx.lifecycle.Lifecycle.Event.ON_RESUME) allowed = reminders.canNotify
            if (event == androidx.lifecycle.Lifecycle.Event.ON_RESUME && exact != reminders.canExact) {
                exact = reminders.canExact
                reminders.reschedule()
            }
        }
        lifecycle.lifecycle.addObserver(observer)
        onDispose { lifecycle.lifecycle.removeObserver(observer) }
    }
    if (allowed && !exact && Build.VERSION.SDK_INT >= 31) {
        Section(null) {
            Text("Reminders may be a few minutes late", style = Not.type.bodyStrong)
            Button("Allow alarms", {
                runCatching {
                    context.startActivity(
                        android.content.Intent(android.provider.Settings.ACTION_REQUEST_SCHEDULE_EXACT_ALARM, android.net.Uri.parse("package:${context.packageName}")),
                    )
                }
            }, icon = R.drawable.ic_schedule)
        }
    }
    Section("Tasks", padded = false) {
        ToggleRow("When a task is due", null, s.tasks) { reminders.update(s.copy(tasks = it)) }
        RowDivider(16.dp)
        ToggleRow("Morning summary", "Today, and what's left over", s.digest) { reminders.update(s.copy(digest = it)) }
        AnimatedVisibility(s.digest) { TimeRow("Every day at", s.digestAt) { reminders.update(s.copy(digestAt = it)) } }
    }
    Section("Habits", padded = false) {
        ToggleRow("At a habit's own time", "Set in the habit, when it's still to do", s.habitTimes) { reminders.update(s.copy(habitTimes = it)) }
        RowDivider(16.dp)
        ToggleRow("Evening nudge", "Habits still to do", s.habits) { reminders.update(s.copy(habits = it)) }
        AnimatedVisibility(s.habits) { TimeRow("Every day at", s.habitsAt) { reminders.update(s.copy(habitsAt = it)) } }
    }
    CalendarSection()
    Text(
        "For this phone only",
        style = Not.type.caption,
        color = Not.colors.inkFaint,
        textAlign = TextAlign.Center,
        modifier = Modifier.fillMaxWidth().padding(top = 20.dp),
    )
}

/** Today and Upcoming can show the phone's calendar beside tasks (read only). */
@Composable
private fun CalendarSection() {
    val context = LocalContext.current
    var on by remember { mutableStateOf(CalendarOverlay.enabled(context)) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        CalendarOverlay.setEnabled(context, granted)
        on = CalendarOverlay.enabled(context)
    }
    Section("Calendar", padded = false) {
        ToggleRow("Show calendar events", "In Today and Upcoming", on) { wanted ->
            if (wanted && !CalendarOverlay.permitted(context)) {
                ask.launch(Manifest.permission.READ_CALENDAR)
            } else {
                CalendarOverlay.setEnabled(context, wanted)
                on = CalendarOverlay.enabled(context)
            }
        }
    }
}

@Composable
internal fun ToggleRow(title: String, detail: String?, on: Boolean, onChange: (Boolean) -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .switches(on, onChange)
            .heightIn(min = 60.dp)
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, style = Not.type.body)
            if (detail != null) Text(detail, style = Not.type.caption, color = Not.colors.inkMuted)
        }
        Switch(on)
    }
}

@Composable
private fun TimeRow(label: String, minutes: Int, onChange: (Int) -> Unit) {
    val context = LocalContext.current
    Row(
        Modifier
            .fillMaxWidth()
            .pressable({
                android.app.TimePickerDialog(context, { _, h, m -> onChange(h * 60 + m) }, minutes / 60, minutes % 60, true).show()
            }, pressedScale = 0.985f, onClickLabel = "Change time")
            .padding(start = 16.dp, end = 16.dp, bottom = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, style = Not.type.body, color = Not.colors.inkMuted, modifier = Modifier.weight(1f))
        Text(
            minutesText(minutes),
            style = Not.type.label,
            color = Not.colors.accentInk,
            modifier = Modifier.clay(Not.colors.clay.soft, CircleShape).padding(horizontal = 14.dp, vertical = 7.dp),
        )
    }
}

/** Who made it and where to talk about it: version, feature requests, bug reports, the source. */
@Composable
private fun AboutPage(onLicenses: () -> Unit) {
    val context = LocalContext.current
    val version = BuildConfig.VERSION_NAME
    var showsNews by remember { mutableStateOf(false) }
    if (showsNews) WhatsNewSheet(WhatsNew.all(), onDismiss = { showsNews = false })
    Column(
        Modifier.fillMaxWidth().padding(top = 12.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        // The splash's tile, without the room around it.
        Box(Modifier.size(80.dp), contentAlignment = Alignment.Center) {
            Image(painterResource(R.drawable.ic_splash), null, Modifier.requiredSize((80 * 288 / 112).dp))
        }
        Text("not", style = Not.type.title, modifier = Modifier.padding(top = 12.dp))
        Text(version, style = Not.type.caption, color = Not.colors.inkMuted)
    }
    Section(null, padded = false) {
        SettingRow("What's new", R.drawable.ic_history, end = RowEnd.Page) { showsNews = true }
        RowDivider()
        SettingRow("Request a feature", R.drawable.ic_lightbulb, end = RowEnd.Web) { Links.open(context, Links.featureRequest(version)) }
        RowDivider()
        SettingRow("Report a bug", R.drawable.ic_bug, end = RowEnd.Web) { Links.open(context, Links.bugReport(version, Links.device())) }
    }
    Section(null, padded = false) {
        SettingRow("Source code", R.drawable.ic_code, end = RowEnd.Web) { Links.open(context, Links.REPO) }
        RowDivider()
        SettingRow("Privacy", R.drawable.ic_info, end = RowEnd.Web) { Links.open(context, Links.PRIVACY) }
        RowDivider()
        SettingRow("Open-source licenses", R.drawable.ic_note, end = RowEnd.Page, onClick = onLicenses)
    }
    Section("Exercise data") {
        Text(
            "Exercise names, muscles and equipment come from the free exercise database of wger.de, shared by its contributors under CC-BY-SA 4.0, CC-BY-SA 3.0 or CC0. Each exercise credits its author in its history.",
            style = Not.type.caption,
            color = Not.colors.inkMuted,
        )
    }
}

/** Ko-fi, in sideloaded builds only (see build.gradle.kts). */
@Composable
private fun SupportPage() {
    val context = LocalContext.current
    Section(null) {
        Text("not is free", style = Not.type.bodyStrong)
        Text(
            "No ads, no tracking, no account. It's made by one person in their spare time. If it earns a place on your phone, a coffee helps keep it going.",
            style = Not.type.body,
            color = Not.colors.inkMuted,
        )
        Button("Support on Ko-fi", { Links.open(context, Links.support) }, icon = R.drawable.ic_favorite)
    }
}

/** A library the app ships, from assets/licenses.json (scripts/licenses.py). */
internal data class Library(val name: String, val version: String, val license: String, val url: String)

internal fun readLibraries(json: String): List<Library> {
    val array = org.json.JSONObject(json).getJSONArray("libraries")
    return (0 until array.length()).map { i ->
        val o = array.getJSONObject(i)
        Library(o.getString("name"), o.optString("version"), o.getString("license"), o.getString("url"))
    }
}

/** Every library with its license; tapping one opens its page. */
private fun LazyListScope.licensesPage() {
    item(key = "licenses-intro") {
        Section(null) {
            Text(
                "not is built on these open-source libraries. Tap one to see its source and license.",
                style = Not.type.caption,
                color = Not.colors.inkMuted,
            )
        }
    }
    item(key = "licenses") {
        val context = LocalContext.current
        val libraries = remember {
            runCatching { context.assets.open("licenses.json").bufferedReader().use { readLibraries(it.readText()) } }.getOrDefault(emptyList())
        }
        Column(Modifier.padding(horizontal = 16.dp)) {
            libraries.forEach { lib ->
                Column(
                    Modifier
                        .fillMaxWidth()
                        .pressable({ Links.open(context, lib.url) }, pressedScale = 0.985f)
                        .padding(horizontal = 8.dp, vertical = 10.dp),
                ) {
                    Text(listOf(lib.name, lib.version).filter { it.isNotEmpty() }.joinToString(" "), style = Not.type.body)
                    Text(lib.license, style = Not.type.caption, color = Not.colors.inkMuted)
                }
            }
        }
    }
}

/** A card of the settings, with its [title] above it. */
@Composable
internal fun Section(title: String?, padded: Boolean = true, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.padding(horizontal = 16.dp).padding(top = if (title == null) 12.dp else 20.dp)) {
        if (title != null) Text(title, style = Not.type.label, color = Not.colors.inkMuted, modifier = Modifier.padding(start = 8.dp, bottom = 8.dp))
        Column(
            Modifier
                .fillMaxWidth()
                .clay(Not.colors.clay.card, RoundedCornerShape(24.dp))
                .padding(if (padded) 20.dp else 0.dp),
            verticalArrangement = if (padded) Arrangement.spacedBy(12.dp) else Arrangement.Top,
            content = content,
        )
    }
}
