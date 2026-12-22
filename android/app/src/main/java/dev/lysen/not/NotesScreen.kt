package dev.lysen.not

import kotlinx.coroutines.flow.collectLatest
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import dev.lysen.not.core.MarkdownStyle
import dev.lysen.not.core.markdownSpans
import dev.lysen.not.ui.page
import dev.lysen.not.ui.ButtonDepth
import dev.lysen.not.ui.animateClay
import dev.lysen.not.ui.clay
import dev.lysen.not.core.imageMarkup
import dev.lysen.not.core.noteChecklist
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.runtime.rememberCoroutineScope
import kotlinx.coroutines.launch

import dev.lysen.not.core.NoteChecklist
import dev.lysen.not.core.normalizeTag
import androidx.compose.ui.text.TextRange
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut

import dev.lysen.not.core.NoteSort
import dev.lysen.not.ui.OnTabGesture
import dev.lysen.not.ui.PullAction
import dev.lysen.not.ui.TabGesture
import android.text.format.DateUtils
import androidx.activity.compose.BackHandler
import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.border
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.foundation.text.input.TextFieldBuffer
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.lysen.not.core.Folder
import dev.lysen.not.core.NoteSummary
import dev.lysen.not.ui.AddAction
import dev.lysen.not.ui.Button
import dev.lysen.not.ui.CardDialog
import dev.lysen.not.ui.EmptyState
import dev.lysen.not.ui.Field
import dev.lysen.not.ui.Icon
import dev.lysen.not.ui.IconButton
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import dev.lysen.not.ui.rememberReorderState
import dev.lysen.not.ui.reorderable
import dev.lysen.not.ui.LargeTitleScreen
import dev.lysen.not.ui.ListAndPage
import dev.lysen.not.ui.LocalPageShown
import dev.lysen.not.ui.morphs
import dev.lysen.not.ui.LocalBottomBarHeight
import dev.lysen.not.ui.Menu
import dev.lysen.not.ui.MenuItem
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.PromptDialog
import dev.lysen.not.ui.Sheet
import dev.lysen.not.ui.Text
import dev.lysen.not.ui.ToastHost
import dev.lysen.not.ui.ToastState
import dev.lysen.not.ui.pressable
import kotlinx.coroutines.delay

/** Notes of a folder (or all), with search; opening a note shows the editor. */
@Composable
fun NotesScreen(viewModel: NotesViewModel) {
    val state by viewModel.state.collectAsStateWithLifecycle()
    val toasts = remember { ToastState() }
    val app = androidx.compose.ui.platform.LocalContext.current.applicationContext as NotApp

    LaunchedEffect(Unit) {
        viewModel.undoables.collectLatest { undoable ->
            toasts.offerUndo(app, undoable.message, viewModel::undo)
        }
    }

    val open = state.openNote
    var showsFolders by remember { mutableStateOf(false) }
    // Tapping Notes again searches (or stops); holding it shows the folders.
    OnTabGesture { gesture ->
        when (gesture) {
            TabGesture.Reselect -> if (open == null) viewModel.search(if (state.query == null) "" else null)
            TabGesture.Hold -> {
                viewModel.open(null)
                showsFolders = true
            }
        }
    }
    // Kept here so the list is where it was on the way back from a note.
    val listState = rememberLazyListState()
    Box(Modifier.fillMaxSize()) {
        ListAndPage(open?.id) { id ->
            if (id != null) {
                BackHandler(LocalPageShown.current) { viewModel.open(null) }
                // On its way out it may be gone already (nothing was typed, or it was just deleted).
                var last by remember { mutableStateOf<NoteSummary?>(null) }
                val note = state.all.firstOrNull { it.id == id }?.also { last = it } ?: last
                if (note != null) NoteEditor(note, state, viewModel)
            } else {
                NoteList(state, viewModel, listState, showsFolders, onShowFolders = { showsFolders = it })
            }
        }
        ToastHost(
            toasts,
            Modifier.align(Alignment.BottomCenter).imePadding().padding(bottom = LocalBottomBarHeight.current + 8.dp + if (open != null) 72.dp else 0.dp),
        )
    }

    state.error?.let {
        CardDialog(
            title = "Something went wrong",
            onDismiss = viewModel::dismissError,
            buttons = { Button("OK", viewModel::dismissError) },
        ) { Text(it, color = Not.colors.inkMuted) }
    }
}

@Composable
private fun NoteList(state: NotesState, viewModel: NotesViewModel, listState: LazyListState, showsFolders: Boolean, onShowFolders: (Boolean) -> Unit) {
    var newFolder by remember { mutableStateOf(false) }
    var renaming by remember { mutableStateOf<Folder?>(null) }
    var moving by remember { mutableStateOf<NoteSummary?>(null) }
    val searching = state.query != null
    BackHandler(searching && LocalPageShown.current) { viewModel.search(null) }
    val reorder = rememberReorderState(listState, state.notes) { it.id }
    // Only a folder has an order of its own; All mixes folders and search ranks by match.
    val canReorder = state.folder != null && !searching

    AddAction("New note", holdLabel = "New folder", onHold = { newFolder = true }, onClick = viewModel::newNote)
    LargeTitleScreen(
        title = state.folder?.title ?: "Notes",
        state = listState,
        actions = {
            if (!searching) {
                NoteSortMenu(state.folder?.sort ?: state.allSort, byHand = state.folder != null) { viewModel.setSort(it) }
                IconButton(R.drawable.ic_search, "Search", { viewModel.search("") })
            }
        },
        header = {
            if (searching) {
                SearchField(state.query.orEmpty(), viewModel::search, onClose = { viewModel.search(null) })
            } else {
                FolderChips(state, viewModel, onNewFolder = { newFolder = true }, onRename = { renaming = it })
            }
        },
        pull = if (searching) null else PullAction("Search", R.drawable.ic_search) { viewModel.search("") },
    ) {
        if (state.notes.isEmpty()) {
            item(key = "empty") {
                if (searching) {
                    EmptyState(R.drawable.ic_search, "No results", "Try other words.")
                } else {
                    EmptyState(R.drawable.ic_note, "No notes yet", "Tap + to write one. The first line becomes its title.")
                }
            }
        }
        items(reorder.items, key = { it.id }) { note ->
            var menu by remember { mutableStateOf(false) }
            NoteCard(
                note,
                folder = if (state.folderId == null && note.folderId != null) state.folderTitle(note.folderId) else null,
                viewModel = viewModel,
                onMove = { moving = note },
                menu = menu,
                onMenu = { menu = it },
                // In a folder a long press lifts the card to drag it; letting go in place opens the menu.
                longPressOpensMenu = !canReorder,
                modifier = (if (reorder.isDragging(note)) Modifier else Modifier.animateItem())
                    .reorderable(reorder, note, note.id, enabled = canReorder) {
                        reorder.start(
                            note,
                            // Pinned notes stay above the rest.
                            canSwap = { it.pinned == note.pinned },
                            onDrop = { order ->
                                val i = order.indexOfFirst { it.id == note.id }
                                viewModel.moveBefore(note, order.drop(i + 1).firstOrNull { it.pinned == note.pinned }?.id)
                            },
                            onHold = { menu = true },
                        )
                    }
                    .padding(horizontal = 16.dp, vertical = 5.dp),
            )
        }
    }

    if (newFolder) {
        PromptDialog(
            title = state.folder?.let { "New folder in ${it.title}" } ?: "New folder",
            confirm = "Create",
            placeholder = "Recipes, Work, Trips…",
            onConfirm = {
                viewModel.addFolder(it)
                newFolder = false
            },
            onDismiss = { newFolder = false },
        )
    }
    renaming?.let { folder ->
        PromptDialog(
            title = "Rename folder",
            confirm = "Rename",
            initial = folder.title,
            onConfirm = {
                viewModel.renameFolder(folder.id, it)
                renaming = null
            },
            onDismiss = { renaming = null },
        )
    }
    moving?.let { note -> MoveSheet(note, state.folders, viewModel, onDismiss = { moving = null }) }
    if (showsFolders) {
        FoldersSheet(
            state,
            viewModel,
            onNewFolder = { newFolder = true },
            onRename = { renaming = it },
            onDismiss = { onShowFolders(false) },
        )
    }
}

/** Every folder, to pick one or change it; held Notes tab opens it. */
@Composable
private fun FoldersSheet(
    state: NotesState,
    viewModel: NotesViewModel,
    onNewFolder: () -> Unit,
    onRename: (Folder) -> Unit,
    onDismiss: () -> Unit,
) {
    Sheet(onDismiss) { close ->
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 12.dp).padding(bottom = 16.dp)) {
            Text("Folders", style = Not.type.title, modifier = Modifier.padding(start = 14.dp, top = 4.dp, bottom = 12.dp))
            FolderRow(R.drawable.ic_note, "All notes", selected = state.folderId == null, onClick = {
                viewModel.selectFolder(null)
                close()
            })
            state.folders.forEach { folder ->
                var menu by remember { mutableStateOf(false) }
                FolderRow(
                    R.drawable.ic_folder,
                    folder.title,
                    selected = folder.id == state.folderId,
                    depth = folder.depth.toInt(),
                    onClick = {
                        viewModel.selectFolder(folder.id)
                        close()
                    },
                ) {
                    Box {
                        IconButton(R.drawable.ic_more_vert, "Folder options", { menu = true }, tint = Not.colors.inkFaint)
                        FolderMenu(
                            folder,
                            menu,
                            onDismiss = { menu = false },
                            onRename = { onRename(folder) },
                            onDelete = {
                                // Close so the Undo toast underneath shows.
                                close()
                                viewModel.deleteFolder(folder)
                            },
                        )
                    }
                }
            }
            FolderRow(R.drawable.ic_new_folder, "New folder", accent = true, onClick = onNewFolder)
        }
    }
}

@Composable
private fun FolderRow(
    icon: Int,
    title: String,
    onClick: () -> Unit,
    selected: Boolean = false,
    accent: Boolean = false,
    depth: Int = 0,
    menu: (@Composable () -> Unit)? = null,
) {
    val colors = Not.colors
    Row(
        Modifier
            .fillMaxWidth()
            .pressable(onClick, pressedScale = 0.98f)
            .then(if (selected) Modifier.clay(colors.clay.soft, CircleShape, 2.dp) else Modifier.clip(CircleShape))
            .heightIn(min = 52.dp)
            .padding(start = (14 + 20 * depth).dp, end = if (menu != null) 2.dp else 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, null, tint = if (accent || selected) colors.accentInk else colors.inkMuted)
        Spacer(Modifier.width(14.dp))
        Text(
            title,
            style = if (selected) Not.type.bodyStrong else Not.type.body,
            color = if (accent) colors.accentInk else colors.ink,
            maxLines = 1,
            modifier = Modifier.weight(1f),
        )
        menu?.invoke()
    }
}

@Composable
private fun SearchField(query: String, onQuery: (String) -> Unit, onClose: () -> Unit) {
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    Field(
        query,
        onQuery,
        "Search notes",
        filled = true,
        shape = CircleShape,
        leading = { Icon(R.drawable.ic_search, null, tint = Not.colors.inkMuted, size = 20.dp) },
        trailing = {
            Box(Modifier.clip(CircleShape).pressable(onClose, onClickLabel = "Close search").padding(2.dp)) {
                Icon(R.drawable.ic_close, "Close search", tint = Not.colors.inkMuted, size = 20.dp)
            }
        },
        modifier = Modifier.fillMaxWidth().padding(top = 12.dp).focusRequester(focus),
    )
}

/** All, each folder, and + Folder, as a scrolling row of pills. */
@Composable
private fun FolderChips(state: NotesState, viewModel: NotesViewModel, onNewFolder: () -> Unit, onRename: (Folder) -> Unit) {
    LazyRow(
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        modifier = Modifier.padding(top = 12.dp),
    ) {
        item { Chip("All", selected = state.folderId == null, onClick = { viewModel.selectFolder(null) }) }
        items(state.folders, key = { it.id }) { folder ->
            // Holding a folder's chip offers what's done to the folder.
            var menu by remember { mutableStateOf(false) }
            Box {
                Chip(
                    folderPath(folder, state.folders),
                    selected = folder.id == state.folderId,
                    icon = R.drawable.ic_folder,
                    onClick = { viewModel.selectFolder(folder.id) },
                    onHold = { menu = true },
                )
                FolderMenu(
                    folder,
                    menu,
                    onDismiss = { menu = false },
                    onRename = { onRename(folder) },
                    onDelete = { viewModel.deleteFolder(folder) },
                )
            }
        }
        item { Chip("Folder", selected = false, icon = R.drawable.ic_new_folder, quiet = true, onClick = onNewFolder) }
    }
}

/** A choice that is on or off (a folder to show, a filter's part); [quiet] ones do something instead. */
@Composable
internal fun Chip(text: String, selected: Boolean, onClick: () -> Unit, icon: Int? = null, quiet: Boolean = false, onHold: (() -> Unit)? = null) {
    val colors = Not.colors
    val clay = animateClay(if (selected) colors.clay.accent else colors.clay.raised)
    val fg = when {
        selected -> colors.onAccent
        quiet -> colors.accentInk
        else -> colors.ink
    }
    Row(
        Modifier
            .pressable(onClick, pressedScale = 0.94f, onLongClick = onHold, onLongClickLabel = if (onHold != null) "Folder options" else null)
            .then(if (quiet) Modifier.clip(CircleShape) else Modifier.clay(clay, CircleShape, ButtonDepth))
            .heightIn(min = 40.dp)
            .padding(horizontal = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        if (icon != null) Icon(icon, null, tint = if (selected) colors.onAccent else if (quiet) colors.accentInk else colors.inkMuted, size = 16.dp)
        Text(text, style = Not.type.label, color = fg, maxLines = 1)
    }
}

/** "Home › Recipes" for nested folders. */
private fun folderPath(folder: Folder, all: List<Folder>): String {
    val parent = all.firstOrNull { it.id == folder.parentId } ?: return folder.title
    return "${parent.title} › ${folder.title}"
}

/** A note as a soft card; long-press for pin, move and delete. */
@Composable
private fun NoteCard(
    note: NoteSummary,
    folder: String?,
    viewModel: NotesViewModel,
    onMove: () -> Unit,
    menu: Boolean,
    onMenu: (Boolean) -> Unit,
    longPressOpensMenu: Boolean,
    modifier: Modifier,
) {
    val colors = Not.colors
    Box(modifier) {
        Column(
            Modifier
                .fillMaxWidth()
                .morphs(note.id)
                .pressable({ viewModel.open(note.id) }, pressedScale = 0.98f, onLongClick = if (longPressOpensMenu) ({ onMenu(true) }) else null)
                .clay(colors.clay.card, RoundedCornerShape(24.dp))
                .padding(horizontal = 18.dp, vertical = 16.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(note.title.ifEmpty { "New note" }, style = Not.type.heading, maxLines = 1, modifier = Modifier.weight(1f))
                if (note.pinned) Icon(R.drawable.ic_pin, "Pinned", tint = colors.accentInk, size = 16.dp)
            }
            if (note.preview.isNotEmpty()) {
                NotePreview(note.preview, maxLines = 3)
            }
            Text(
                listOfNotNull(edited(note.updatedAt), folder).joinToString(" · "),
                style = Not.type.caption,
                color = colors.inkFaint,
                modifier = Modifier.padding(top = 2.dp),
            )
        }
        Menu(menu, onDismiss = { onMenu(false) }) {
            MenuItem(if (note.pinned) "Unpin" else "Pin to top", icon = R.drawable.ic_pin, onClick = {
                onMenu(false)
                viewModel.togglePin(note)
            })
            MenuItem("Move to…", icon = R.drawable.ic_folder, onClick = {
                onMenu(false)
                onMove()
            })
            MenuItem("Delete", icon = R.drawable.ic_delete, danger = true, onClick = {
                onMenu(false)
                viewModel.delete(note)
            })
        }
    }
}

private val NoteSort.label: String
    get() = when (this) {
        NoteSort.EDITED -> "Last edited"
        NoteSort.CREATED -> "Date created"
        NoteSort.TITLE -> "Title"
        NoteSort.MANUAL -> "Manual"
    }

/** Faint while notes are newest-edit first; dragging a note in a folder switches it to Manual. */
@Composable
private fun NoteSortMenu(sort: NoteSort, byHand: Boolean, onSort: (NoteSort) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        IconButton(
            R.drawable.ic_sort,
            "Sort: ${sort.label}",
            { open = true },
            tint = if (sort == NoteSort.EDITED) Not.colors.inkFaint else Not.colors.accentInk,
        )
        Menu(open, onDismiss = { open = false }) {
            NoteSort.entries.filter { byHand || it != NoteSort.MANUAL }.forEach { option ->
                MenuItem(option.label, checked = option == sort, onClick = {
                    open = false
                    onSort(option)
                })
            }
        }
    }
}

@Composable
private fun FolderMenu(
    folder: Folder,
    expanded: Boolean,
    onDismiss: () -> Unit,
    onRename: () -> Unit,
    onDelete: () -> Unit,
) {
    Menu(expanded, onDismiss = onDismiss) {
        MenuItem("Rename folder", icon = R.drawable.ic_edit, onClick = {
            onDismiss()
            onRename()
        })
        MenuItem("Delete folder", icon = R.drawable.ic_delete, danger = true, onClick = {
            onDismiss()
            onDelete()
        })
    }
}

@Composable
private fun MoveSheet(note: NoteSummary, folders: List<Folder>, viewModel: NotesViewModel, onDismiss: () -> Unit) {
    Sheet(onDismiss) { close ->
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 12.dp).padding(bottom = 16.dp)) {
            Text("Move to", style = Not.type.title, modifier = Modifier.padding(start = 14.dp, top = 4.dp, bottom = 12.dp))
            (listOf<Folder?>(null) + folders).forEach { folder ->
                val current = folder?.id == note.folderId
                Row(
                    Modifier
                        .fillMaxWidth()
                        .pressable({
                            viewModel.move(note, folder?.id)
                            close()
                        }, pressedScale = 0.98f)
                        .then(if (current) Modifier.clay(Not.colors.clay.soft, CircleShape, 2.dp) else Modifier.clip(CircleShape))
                        .heightIn(min = 52.dp)
                        .padding(start = (14 + 20 * (folder?.depth?.toInt() ?: 0)).dp, end = 14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(if (folder == null) R.drawable.ic_note else R.drawable.ic_folder, null, tint = if (current) Not.colors.accentInk else Not.colors.inkMuted)
                    Spacer(Modifier.width(14.dp))
                    Text(folder?.title ?: "No folder", style = if (current) Not.type.bodyStrong else Not.type.body)
                }
            }
        }
    }
}

// ---- editor ----

@Composable
private fun NoteEditor(note: NoteSummary, state: NotesState, viewModel: NotesViewModel) {
    val editor = remember(note.id) { TextFieldState(viewModel.openBody(note.id)) }
    val text = editor.text.toString()
    // What the store had when last loaded or saved, to tell local edits from synced ones.
    var saved by remember(note.id) { mutableStateOf(text) }
    var actions by remember { mutableStateOf(false) }
    var moving by remember { mutableStateOf(false) }
    var makingTasks by remember { mutableStateOf(false) }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    // The system photo picker: no storage permission, and it can't see more than what's picked.
    val pickImage = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            val bytes = runCatching { encodeForNote(context, uri) }.getOrNull() ?: return@launch
            val id = viewModel.addImage(bytes) ?: return@launch
            editor.edit { insertImageLine(imageMarkup(id)) }
        }
    }
    val focus = remember { FocusRequester() }
    val selection = editor.selection
    // The checklist items under the caret or selection, which "Make tasks" would take.
    val checklist = remember(text, selection) { noteChecklist(text, selection.min.toUInt(), selection.max.toUInt()) }
    val colors = Not.colors

    LaunchedEffect(note.id, text) {
        if (text != saved) {
            delay(400)
            saved = text
            viewModel.setBody(note.id, text)
        }
    }
    // Edited on another device: take it unless there are unsaved local changes.
    LaunchedEffect(note.updatedAt) {
        val body = viewModel.body(note.id)
        if (text == saved && body != text) {
            editor.edit { replaceChanged(body) }
            saved = body
        }
    }
    val latest by rememberUpdatedState(text to saved)
    DisposableEffect(note.id) {
        onDispose {
            val (text, lastSaved) = latest
            viewModel.close(note.id, text.takeIf { it != lastSaved })
        }
    }
    LaunchedEffect(note.id) { if (text.isEmpty()) focus.requestFocus() }
    // Leaving: saved right away, so the card it shrinks into says what was just typed.
    val shown = LocalPageShown.current
    val focusManager = LocalFocusManager.current
    LaunchedEffect(shown) {
        if (shown) return@LaunchedEffect
        focusManager.clearFocus()
        val (typed, lastSaved) = latest
        saved = typed
        viewModel.close(note.id, typed.takeIf { it != lastSaved })
    }

    val scroll = rememberScrollState()
    val density = LocalDensity.current
    // 0 with the title in view, 1 once it has gone under the bar. Read while drawing, so scrolling
    // doesn't recompose.
    var titleBottom by remember { mutableFloatStateOf(Float.MAX_VALUE) }
    val collapsed = remember(density) {
        val room = with(density) { EditorPadding.toPx() }
        val distance = with(density) { 28.dp.toPx() }
        derivedStateOf { ((scroll.value - room - titleBottom) / distance + 1f).coerceIn(0f, 1f) }
    }
    Column(Modifier.fillMaxSize().morphs(note.id, page = true).page(colors)) {
        Row(
            Modifier.fillMaxWidth().statusBarsPadding().height(56.dp).padding(horizontal = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(R.drawable.ic_arrow_back, "Back", { viewModel.open(null) })
            Box(Modifier.weight(1f).fillMaxHeight().clipToBounds().padding(horizontal = 4.dp), contentAlignment = Alignment.CenterStart) {
                state.folders.firstOrNull { it.id == note.folderId }?.let { folder ->
                    Row(
                        Modifier.graphicsLayer { alpha = 1f - collapsed.value },
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Icon(R.drawable.ic_folder, null, tint = colors.inkFaint, size = 15.dp)
                        Text(folder.title, style = Not.type.caption, color = colors.inkMuted, maxLines = 1)
                    }
                }
                // The title follows itself up: it comes in from below, at the size it had, as the one in
                // the text goes under the bar.
                val showsTitle by remember { derivedStateOf { collapsed.value > 0f } }
                if (showsTitle) {
                    Text(
                        note.title,
                        style = Not.type.heading,
                        maxLines = 1,
                        modifier = Modifier
                            .graphicsLayer {
                                val left = 1f - collapsed.value
                                alpha = collapsed.value
                                translationY = left * size.height
                                transformOrigin = TransformOrigin(0f, 0.5f)
                                scaleX = 1f + 0.3f * left
                                scaleY = scaleX
                            }
                            .pressable({ scope.launch { scroll.animateScrollTo(0) } }, pressedScale = 1f, onClickLabel = "Scroll to the top"),
                    )
                }
            }
            // Only while the caret or selection is on checklist items.
            AnimatedVisibility(checklist != null, enter = fadeIn() + scaleIn(initialScale = 0.9f), exit = fadeOut() + scaleOut(targetScale = 0.9f)) {
                Row(
                    Modifier
                        .padding(horizontal = 6.dp)
                        .pressable({ makingTasks = true }, pressedScale = 0.95f, onClickLabel = "Make tasks of the checklist")
                        .clay(colors.clay.soft, CircleShape, 2.dp)
                        .heightIn(min = 36.dp)
                        .padding(start = 10.dp, end = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Icon(R.drawable.ic_add_task, null, tint = colors.accentInk, size = 18.dp)
                    Text("Make tasks", style = Not.type.label, color = colors.accentInk, maxLines = 1)
                }
            }
            // Pinning is in the toolbar's sheet; this just says so.
            if (note.pinned) Icon(R.drawable.ic_pin, "Pinned", tint = colors.accentInk, size = 16.dp, modifier = Modifier.padding(start = 6.dp, end = 14.dp))
        }
        MarkdownField(
            editor,
            Modifier
                .weight(1f)
                .fillMaxWidth()
                .fadeTop(16.dp) { scroll.value.toFloat() }
                .verticalScroll(scroll)
                .padding(horizontal = 24.dp, vertical = EditorPadding)
                .focusRequester(focus),
            onTitleBottom = { titleBottom = it },
        )
        FormatBar(
            editor,
            onAddImage = { pickImage.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) },
            onMore = { actions = true },
        )
    }
    if (makingTasks && checklist != null) {
        MakeTasksSheet(checklist, viewModel.taskTags(), onDismiss = { makingTasks = false }) { tag ->
            makingTasks = false
            // The text stays as it is; the body was saved with the tasks.
            if (viewModel.checklistToTasks(note.id, text, selection.min, selection.max, tag) != null) {
                saved = text
            }
        }
    }
    if (actions) NoteActionsSheet(note, viewModel, onMove = { moving = true }, onDismiss = { actions = false })
    if (moving) MoveSheet(note, state.folders, viewModel, onDismiss = { moving = false })
}

private val EditorPadding = 8.dp

/** Fades out what scrolls past the top edge, over [height], once [scrolled] px have gone. */
private fun Modifier.fadeTop(height: Dp, scrolled: () -> Float): Modifier =
    graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }.drawWithContent {
        drawContent()
        val fade = minOf(height.toPx(), scrolled())
        if (fade > 0f) drawRect(Brush.verticalGradient(listOf(Color.Transparent, Color.Black), endY = fade), size = Size(size.width, fade), blendMode = BlendMode.DstIn)
    }

/** What the toolbar's changing slots hold. */
private enum class Tools { Line, Item, Words }

/**
 * The toolbar, floating above the keyboard. Its slots stay put: Aa switches the next four between
 * what goes for lines (lists, heading, picture; nesting while on a list item) and for words (bold,
 * italic…), which also come up when text is selected. What's on at the caret is highlighted.
 */
@OptIn(ExperimentalFoundationApi::class) // undoState
@Composable
private fun FormatBar(editor: TextFieldState, onAddImage: () -> Unit, onMore: () -> Unit) {
    val colors = Not.colors
    val text = editor.text.toString()
    val selection = editor.selection
    val spans = remember(text) { markdownSpans(text) }
    val line = remember(text, selection) { lineStart(text, selection.min) }
    val item = remember(text, line) { listPrefix(text, line) }
    val heading = remember(text, line) { text.startsWith("#", line) && spans.any { it.start.toInt() >= line && it.end.toInt() <= lineEnd(text, line) && it.style is MarkdownStyle.Heading } }
    // Null follows the selection; tapping Aa says otherwise until it changes.
    var picked by remember(selection.collapsed) { mutableStateOf<Boolean?>(null) }
    val words = picked ?: !selection.collapsed
    val tools = if (words) Tools.Words else if (item != null) Tools.Item else Tools.Line
    Row(
        Modifier
            .navigationBarsPadding()
            .imePadding()
            .padding(horizontal = 12.dp, vertical = 8.dp)
            .fillMaxWidth()
            .clay(colors.clay.floating, CircleShape, ButtonDepth, floating = colors.clay.shadow)
            .padding(horizontal = 6.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Tool("Text style", { picked = !words }, on = words) { tint -> Text("Aa", style = Not.type.bodyStrong, color = tint) }
        AnimatedContent(
            tools,
            Modifier.weight(4f),
            transitionSpec = { (fadeIn(tween(160)) + scaleIn(tween(160), initialScale = 0.92f)) togetherWith fadeOut(tween(90)) },
            label = "tools",
        ) { shown ->
            Row {
                if (shown == Tools.Words) {
                    TextMark.entries.forEach { mark ->
                        val (icon, label) = when (mark) {
                            TextMark.Bold -> R.drawable.ic_format_bold to "Bold"
                            TextMark.Italic -> R.drawable.ic_format_italic to "Italic"
                            TextMark.Strike -> R.drawable.ic_format_strike to "Strikethrough"
                            TextMark.Code -> R.drawable.ic_code to "Code"
                        }
                        IconTool(icon, label, { editor.toggle(mark) }, on = mark.around(text, spans, selection) != null)
                    }
                } else {
                    IconTool(R.drawable.ic_checklist, "Checklist", { editor.toggle(ListKind.Checklist) }, on = ListKind.Checklist.matches(item))
                    IconTool(R.drawable.ic_bullets, "Bulleted list", { editor.toggle(ListKind.Bullets) }, on = ListKind.Bullets.matches(item))
                    if (shown == Tools.Item) {
                        IconTool(R.drawable.ic_outdent, "Outdent", { editor.indent(deeper = false) }, enabled = item?.indent?.isNotEmpty() == true)
                        IconTool(R.drawable.ic_indent, "Indent", { editor.indent(deeper = true) })
                    } else {
                        IconTool(R.drawable.ic_title, "Heading", { editor.cycleHeading() }, on = heading)
                        IconTool(R.drawable.ic_image, "Add image", onAddImage)
                    }
                }
            }
        }
        Box(Modifier.padding(horizontal = 2.dp).size(1.dp, 22.dp).background(colors.line))
        val undo = editor.undoState
        IconTool(R.drawable.ic_undo, "Undo", { undo.undo() }, enabled = undo.canUndo)
        IconTool(R.drawable.ic_redo, "Redo", { undo.redo() }, enabled = undo.canRedo)
        IconTool(R.drawable.ic_more_vert, "Note options", onMore)
    }
}

@Composable
private fun RowScope.IconTool(icon: Int, label: String, onClick: () -> Unit, on: Boolean = false, enabled: Boolean = true) =
    Tool(label, onClick, on, enabled) { tint -> Icon(icon, null, tint = tint) }

/** One of the toolbar's equal slots; [on] while the caret's text has what it does. */
@Composable
private fun RowScope.Tool(label: String, onClick: () -> Unit, on: Boolean = false, enabled: Boolean = true, face: @Composable (Color) -> Unit) {
    val colors = Not.colors
    val soft = colors.clay.soft
    val clay = animateClay(if (on) soft else soft.faded(0f))
    val tint by animateColorAsState(if (on) colors.accentInk else if (enabled) colors.inkMuted else colors.inkFaint.copy(alpha = 0.45f), label = "tool")
    Box(
        Modifier
            .weight(1f)
            .height(44.dp)
            .pressable(onClick, enabled = enabled, pressedScale = 0.88f, onClickLabel = label)
            .semantics {
                contentDescription = label
                selected = on
            },
        contentAlignment = Alignment.Center,
    ) {
        Box(Modifier.size(38.dp).clay(clay, CircleShape, 1.5.dp), contentAlignment = Alignment.Center) { face(tint) }
    }
}

/**
 * Which tag "Make tasks" gives a note's checklist: a new one named after the heading above it (or
 * the note), an existing one, or none (the Inbox). [onPick] gets the tag, null for none.
 */
@Composable
private fun MakeTasksSheet(checklist: NoteChecklist, tags: List<String>, onDismiss: () -> Unit, onPick: (String?) -> Unit) {
    Sheet(onDismiss) { close ->
        val pick = { tag: String? ->
            onPick(tag)
            close()
        }
        val suggested = normalizeTag(checklist.suggestedTitle)
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 12.dp).padding(bottom = 16.dp)) {
            val items = if (checklist.count == 1u) "1 task" else "${checklist.count} tasks"
            Text(
                "Make $items tagged",
                style = Not.type.caption,
                color = Not.colors.inkMuted,
                modifier = Modifier.padding(horizontal = 14.dp, vertical = 8.dp),
            )
            if (suggested.isNotEmpty() && suggested !in tags) {
                FolderRow(R.drawable.ic_add, "New tag #$suggested", accent = true, onClick = { pick(suggested) })
            }
            tags.forEach { tag -> FolderRow(R.drawable.ic_tag, "#$tag", onClick = { pick(tag) }) }
            FolderRow(R.drawable.ic_inbox, "No tag (Inbox)", onClick = { pick(null) })
        }
    }
}

/** Pin, move and delete for the open note, within thumb reach of the format bar. */
@Composable
private fun NoteActionsSheet(note: NoteSummary, viewModel: NotesViewModel, onMove: () -> Unit, onDismiss: () -> Unit) {
    Sheet(onDismiss) { close ->
        Column(Modifier.padding(horizontal = 12.dp).padding(bottom = 16.dp)) {
            FolderRow(R.drawable.ic_pin, if (note.pinned) "Unpin" else "Pin to top", onClick = {
                viewModel.togglePin(note)
                close()
            })
            FolderRow(R.drawable.ic_folder, "Move to…", onClick = {
                close()
                onMove()
            })
            Row(
                Modifier
                    .fillMaxWidth()
                    .clip(CircleShape)
                    .pressable({
                        close()
                        viewModel.delete(note)
                    }, pressedScale = 0.98f)
                    .heightIn(min = 52.dp)
                    .padding(horizontal = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(R.drawable.ic_delete, null, tint = Not.colors.danger)
                Spacer(Modifier.width(14.dp))
                Text("Delete", style = Not.type.body, color = Not.colors.danger)
            }
        }
    }
}

/**
 * Puts an image on a line of its own at the caret: after the caret's line, or in place of it when
 * it's empty, with the caret on a fresh line below.
 */
private fun TextFieldBuffer.insertImageLine(markup: String) {
    val text = asCharSequence()
    val at = selection.max
    var start = at
    while (start > 0 && text[start - 1] != '\n') start--
    var end = at
    while (end < text.length && text[end] != '\n') end++
    val emptyLine = text.substring(start, end).isBlank()
    val (from, to, before) = if (emptyLine) Triple(start, end, "") else Triple(end, end, "\n")
    val after = if (to < text.length) "" else "\n"
    replace(from, to, before + markup + "\n" + after)
    selection = TextRange(from + before.length + markup.length + 1)
}

/**
 * Replaces only the part of the text that differs from [new], so the caret and the keyboard's
 * composing word survive an edit synced from another device when it lands elsewhere in the note.
 */
private fun TextFieldBuffer.replaceChanged(new: String) {
    val old = asCharSequence()
    var prefix = 0
    while (prefix < old.length && prefix < new.length && old[prefix] == new[prefix]) prefix++
    var suffix = 0
    while (suffix < old.length - prefix && suffix < new.length - prefix &&
        old[old.length - 1 - suffix] == new[new.length - 1 - suffix]
    ) suffix++
    replace(prefix, old.length - suffix, new.substring(prefix, new.length - suffix))
}

private fun edited(millis: Long): String =
    if (System.currentTimeMillis() - millis < DateUtils.MINUTE_IN_MILLIS) "just now"
    else DateUtils.getRelativeTimeSpanString(millis).toString()

/**
 * A note's first lines under its title, as written: line breaks kept, checklist items with a small
 * box (ticked ones checked and faded), the rest as text.
 */
@Composable
private fun NotePreview(preview: String, maxLines: Int) {
    val colors = Not.colors
    val style = Not.type.body.merge(fontSize = Not.type.caption.fontSize.times(1.1f), lineHeight = Not.type.caption.lineHeight.times(1.1f))
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        previewLines(preview).take(maxLines).forEach { line ->
            if (line.box) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    MiniBox(line.checked)
                    Spacer(Modifier.width(8.dp))
                    Text(
                        line.text,
                        style = style,
                        color = if (line.checked) colors.inkFaint else colors.inkMuted,
                        textDecoration = if (line.checked) androidx.compose.ui.text.style.TextDecoration.LineThrough else null,
                        maxLines = 1,
                    )
                }
            } else {
                Text(line.text, style = style, color = colors.inkMuted, maxLines = 1)
            }
        }
    }
}

/** A checklist box at text size: an outline, or mint with a check. */
@Composable
private fun MiniBox(checked: Boolean) {
    val colors = Not.colors
    Box(
        Modifier
            .size(13.dp)
            .clip(RoundedCornerShape(4.dp))
            .then(if (checked) Modifier.background(colors.accent) else Modifier.border(1.5.dp, colors.inkFaint, RoundedCornerShape(4.dp))),
        contentAlignment = Alignment.Center,
    ) {
        if (checked) Icon(R.drawable.ic_check, null, tint = colors.onAccent, size = 10.dp)
    }
}
