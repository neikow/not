package dev.lysen.not

import dev.lysen.not.core.TaskItem
import dev.lysen.not.ui.clay
import androidx.compose.ui.text.font.FontWeight
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.InputTransformation
import androidx.compose.foundation.text.input.OutputTransformation
import androidx.compose.foundation.text.input.TextFieldBuffer
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import dev.lysen.not.core.NotException
import dev.lysen.not.core.NotStore
import dev.lysen.not.core.ParsedTask
import dev.lysen.not.core.ParsedToken
import dev.lysen.not.core.TokenKind
import dev.lysen.not.core.dueLabel
import dev.lysen.not.core.repeatLabel
import dev.lysen.not.ui.Icon
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.NotColors
import dev.lysen.not.ui.Text
import dev.lysen.not.ui.pressable
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import android.os.SystemClock
import dev.lysen.not.core.NoIssue
import dev.lysen.not.core.RepoAsk
import dev.lysen.not.core.RepoCompletion
import java.time.LocalDate

/** Today as the core reads dates, asked fresh so a screen left open overnight moves on. */
fun today(): String = LocalDate.now().toString()

/** "9:00", "18:30". */
fun clockLabel(minutes: UInt): String = "%d:%02d".format(minutes.toInt() / 60, minutes.toInt() % 60)

/** "Tomorrow 9:00 · Daily". */
fun scheduleLabel(due: String?, time: UInt?, repeat: String?): String? {
    due ?: return null
    val date = try {
        dueLabel(due, time, today())
    } catch (_: NotException) {
        due
    }
    return listOfNotNull(date, repeat?.let(::repeatLabel)).joinToString(" · ")
}

/** High, medium, low: a red, an amber and a blue. */
fun NotColors.priority(priority: UByte): Color? = when (priority.toInt()) {
    3 -> danger
    2 -> amber
    1 -> blue
    else -> null
}

fun priorityName(priority: UByte): String = when (priority.toInt()) {
    3 -> "High"
    2 -> "Medium"
    1 -> "Low"
    else -> "None"
}

/**
 * Quick-add input as the user types it: the text, the core's reading of it, and the recognised
 * words the user tapped away to keep as plain text. With a [memory] it opens on what was left there.
 *
 * In a GitHub repository, typed or the list's, adding it opens an issue too. A public one takes two
 * presses: the first only says that anyone can read it (ADR 0048).
 */
@Stable
class TaskDraft(
    private val store: NotStore,
    private val onPasteLines: ((String) -> Unit)?,
    private val memory: ScreenMemory? = null,
    /** The list it's added to; none for other text than a new task's. */
    private val target: (() -> String)? = null,
) {
    private val left = memory?.draft?.split('\n').orEmpty()
    val input = TextFieldState(left.firstOrNull().orEmpty())

    /** Takes pasted text with several lines out of the field, for [onPasteLines]. */
    internal val pasteCatcher = InputTransformation {
        val lines = onPasteLines ?: return@InputTransformation
        val text = asCharSequence().toString()
        if (text.trim().contains('\n')) {
            val pasted = text
            revertAllChanges()
            lines(pasted)
        }
    }
    var dismissed by mutableStateOf(left.drop(1))
        private set

    val parsed: ParsedTask? by derivedStateOf {
        val text = input.text.toString()
        if (text.isBlank()) {
            null
        } else {
            try {
                store.parseTask(text, today(), nowMinute(), dismissed)
            } catch (_: NotException) {
                null
            }
        }
    }

    /** Counts the times the repositories may have changed since [repo] was read. */
    private var readings by mutableIntStateOf(0)

    /** The repository it would be in, and whether that opens an issue. */
    val repo: RepoAsk? by derivedStateOf {
        readings
        val list = target?.invoke() ?: return@derivedStateOf null
        try {
            store.quickAddRepo(list, text, today(), dismissed)
        } catch (_: NotException) {
            null
        }
    }

    /** The repositories that finish an `@` at the end. */
    val completions: List<RepoCompletion> by derivedStateOf { if (target == null) emptyList() else store.completeRepo(text) }

    private var asked by mutableStateOf<RepoAsk?>(null)
    private var askedAt = 0L

    /** The next press publishes it. */
    val publishing: Boolean get() = asked != null && asked == repo

    /** Whether this press adds it; the first one in a public repository only shows that it's public. */
    fun confirm(): Boolean {
        readings++
        val now = SystemClock.uptimeMillis()
        if (repo?.public != true) return true
        // The second half of a double tap isn't an answer.
        if (publishing) return now - askedAt >= 400
        asked = repo
        askedAt = now
        return false
    }

    /** Something else would be published since: it's asked again. */
    internal fun reconsider() {
        if (!publishing) asked = null
    }

    fun complete(repo: RepoCompletion) = input.setTextAndPlaceCursorAtEnd(repo.query + " ")

    /** Not in the list's repository. */
    fun leaveRepo(repo: String) {
        dismissed = dismissed + "@$repo"
    }

    val isBlank: Boolean get() = input.text.isBlank()
    val text: String get() = input.text.toString()

    fun dismiss(token: ParsedToken) {
        dismissed = dismissed + token.text
    }

    fun clear() {
        input.clearText()
        dismissed = emptyList()
        remember()
    }

    /** Keeps it as it is now for the next time, or nothing when it's blank. */
    fun remember() {
        memory?.draft = if (isBlank) null else (listOf(text) + dismissed).joinToString("\n")
    }
}

@Composable
fun rememberTaskDraft(onPasteLines: ((String) -> Unit)? = null): TaskDraft {
    val app = LocalContext.current.applicationContext as NotApp
    return remember { TaskDraft(app.store, onPasteLines) }
}

/** The draft of a new task: closing what it's typed in, or the app, keeps it until it's added. */
@Composable
fun rememberNewTaskDraft(target: String, onPasteLines: ((String) -> Unit)? = null): TaskDraft {
    val app = LocalContext.current.applicationContext as NotApp
    val list by rememberUpdatedState(target)
    val draft = remember { TaskDraft(app.store, onPasteLines, app.screenMemory) { list } }
    LaunchedEffect(draft) { snapshotFlow { draft.repo }.collect { draft.reconsider() } }
    LaunchedEffect(draft) { snapshotFlow { draft.text to draft.dismissed }.collect { draft.remember() } }
    DisposableEffect(draft) { onDispose { draft.remember() } }
    return draft
}

/** Tints what the parser recognised, so the user sees which words become dates and tags. */
private class TokenHighlight(private val draft: TaskDraft, private val colors: NotColors) : OutputTransformation {
    override fun TextFieldBuffer.transformOutput() {
        for (token in draft.parsed?.tokens.orEmpty()) {
            val (start, end) = token.start.toInt() to token.end.toInt()
            if (end <= length) addStyle(SpanStyle(color = colors.accentInk, background = colors.accentSoft), start, end)
        }
    }
}

/** A task's check for screen readers: which task it is, and its priority (only a colour on screen). */
fun checkLabel(task: TaskItem): String =
    if (task.priority == 0u.toUByte()) task.title else "${task.title}, ${priorityName(task.priority).lowercase()} priority"

/** The field of a task draft: highlights recognised words; Done submits. */
@Composable
fun TaskDraftField(
    draft: TaskDraft,
    placeholder: String,
    onSubmit: () -> Unit,
    modifier: Modifier = Modifier,
    style: TextStyle = Not.type.body,
    leading: (@Composable () -> Unit)? = null,
    trailing: (@Composable () -> Unit)? = null,
) {
    val colors = Not.colors
    val highlight = remember(draft, colors) { TokenHighlight(draft, colors) }
    BasicTextField(
        state = draft.input,
        inputTransformation = draft.pasteCatcher,
        lineLimits = TextFieldLineLimits.SingleLine,
        textStyle = style.merge(color = colors.ink),
        cursorBrush = SolidColor(colors.accentInk),
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
        onKeyboardAction = { onSubmit() },
        outputTransformation = highlight,
        modifier = modifier,
        decorator = { inner ->
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                leading?.invoke()
                Box(Modifier.weight(1f).padding(vertical = 4.dp)) {
                    if (draft.input.text.isEmpty()) Text(placeholder, style = style, color = colors.inkFaint, maxLines = 1)
                    inner()
                }
                trailing?.invoke()
            }
        },
    )
}

/**
 * What the draft will set, one chip per recognised word; ✕ keeps that word as text instead. Before an issue
 * is published, that anyone can read it, in the same place.
 */
@Composable
fun TokenChips(draft: TaskDraft, modifier: Modifier = Modifier) {
    val parsed = draft.parsed
    val repo = draft.repo
    val fromList = repo?.takeIf { !it.typed }
    if (parsed?.tokens.isNullOrEmpty() && fromList == null && draft.completions.isEmpty()) return
    AnimatedContent(
        draft.publishing,
        modifier,
        transitionSpec = { fadeIn(tween(160)) togetherWith fadeOut(tween(100)) },
        label = "publishing",
    ) { publishing ->
        if (publishing) {
            Box(Modifier.heightIn(min = 32.dp).semantics { liveRegion = LiveRegionMode.Polite }, contentAlignment = Alignment.CenterStart) {
                Text(repo?.note.orEmpty(), style = Not.type.caption.merge(fontWeight = FontWeight.Medium), color = Not.colors.amber, maxLines = 1)
            }
        } else {
            Chips(draft, parsed, repo, fromList?.repo)
        }
    }
}

@Composable
private fun Chips(draft: TaskDraft, parsed: ParsedTask?, repo: RepoAsk?, fromList: String?) {
    Row(
        Modifier.heightIn(min = 32.dp).horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        for (found in draft.completions) Chip(R.drawable.ic_github, found.name, quiet = true, onClick = { draft.complete(found) })
        if (fromList != null) Chip(R.drawable.ic_github, fromList, onRemove = { draft.leaveRepo(fromList) }, removeLabel = "Take out of $fromList")
        for (token in parsed?.tokens.orEmpty()) {
            val (icon, label) = tokenLabel(token, parsed!!)
            val tint = if (token.kind == TokenKind.PRIORITY) Not.colors.priority(parsed.priority) else null
            Chip(icon, label, tint = tint, onRemove = { draft.dismiss(token) })
        }
        // Without a title there's nothing to say yet.
        if (repo?.noIssue != null && repo.noIssue != NoIssue.TITLE) {
            Text(repo.note, style = Not.type.caption, color = Not.colors.inkMuted, maxLines = 1)
        }
    }
}

private fun tokenLabel(token: ParsedToken, parsed: ParsedTask): Pair<Int, String> = when (token.kind) {
    TokenKind.DATE -> R.drawable.ic_calendar to (scheduleLabel(parsed.start, null, null) ?: token.text)
    TokenKind.DEADLINE -> R.drawable.ic_deadline to ("Due " + (scheduleLabel(parsed.deadline, null, null) ?: token.text))
    TokenKind.TIME -> R.drawable.ic_schedule to (parsed.time?.let(::clockLabel) ?: token.text)
    TokenKind.REPEAT -> R.drawable.ic_repeat to (parsed.repeat?.let(::repeatLabel) ?: token.text)
    TokenKind.SOMEDAY -> R.drawable.ic_someday to "Someday"
    TokenKind.PRIORITY -> R.drawable.ic_flag to "${priorityName(parsed.priority)} priority"
    TokenKind.REPO -> R.drawable.ic_github to (parsed.repo ?: token.text)
    TokenKind.TAG -> R.drawable.ic_tag to token.text.trimStart('#').lowercase()
}

/** A small pill for one fact; [quiet] ones aren't set yet. [removeLabel] says what its ✕ does. */
@Composable
fun Chip(icon: Int, label: String, modifier: Modifier = Modifier, tint: Color? = null, quiet: Boolean = false, onClick: (() -> Unit)? = null, onRemove: (() -> Unit)? = null, removeLabel: String = "Keep “$label” as text") {
    val colors = Not.colors
    val ink = tint ?: if (quiet) colors.inkMuted else colors.accentInk
    Row(
        modifier
            .then(if (onClick != null) Modifier.pressable(onClick, pressedScale = 0.96f) else Modifier)
            .clay(if (quiet) colors.clay.raised else colors.clay.soft, CircleShape, 2.dp)
            .heightIn(min = 32.dp)
            .padding(start = 10.dp, end = if (onRemove != null) 4.dp else 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, null, tint = ink, size = 16.dp)
        Spacer(Modifier.width(6.dp))
        Text(label, style = Not.type.caption.merge(fontWeight = FontWeight.Medium), color = colors.ink, maxLines = 1)
        if (onRemove != null) {
            Box(Modifier.size(28.dp).clip(CircleShape).pressable(onRemove), contentAlignment = Alignment.Center) {
                Icon(R.drawable.ic_close, removeLabel, tint = ink.copy(alpha = 0.7f), size = 14.dp)
            }
        }
    }
}

/**
 * The floating "new task" card above the keyboard. Words like "tomorrow 9am", "every mon",
 * "#groceries" and "!1" light up as they're recognised and show as chips underneath. Pasting several
 * lines hands them to [onPaste] (a task each) instead of squashing them into one title.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun TaskComposer(target: String, placeholder: String, onAdd: (TaskDraft) -> Boolean, onPaste: (String) -> Unit, onClose: () -> Unit, modifier: Modifier = Modifier) {
    val draft = rememberNewTaskDraft(target, onPasteLines = onPaste)
    val colors = Not.colors
    val focus = remember { FocusRequester() }
    val imeVisible = WindowInsets.isImeVisible
    var hadKeyboard by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { focus.requestFocus() }
    LaunchedEffect(imeVisible) {
        if (imeVisible) hadKeyboard = true else if (hadKeyboard && draft.isBlank) onClose()
    }
    BackHandler(onBack = onClose)
    fun submit() {
        if (draft.isBlank) return
        if (draft.confirm() && onAdd(draft)) draft.clear()
    }
    Column(
        modifier
            .padding(horizontal = 12.dp)
            .fillMaxWidth()
            .clay(colors.clay.card, RoundedCornerShape(24.dp), floating = colors.clay.shadow)
            .padding(8.dp),
    ) {
        TaskDraftField(
            draft,
            placeholder,
            onSubmit = ::submit,
            modifier = Modifier.fillMaxWidth().focusRequester(focus),
            leading = {
                Spacer(Modifier.width(4.dp))
                Box(Modifier.size(22.dp).border(1.75.dp, colors.priority(draft.parsed?.priority ?: 0u) ?: colors.inkFaint, CircleShape))
            },
            trailing = {
                val ready = !draft.isBlank
                Box(
                    Modifier
                        .pressable(::submit, enabled = ready)
                        .clay(if (ready) colors.clay.accent else colors.clay.well, CircleShape, 2.dp)
                        .animateContentSize()
                        .height(36.dp)
                        .widthIn(min = 36.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    if (draft.publishing) {
                        Text("Publish", Modifier.padding(horizontal = 14.dp), style = Not.type.label, color = colors.onAccent, maxLines = 1)
                    } else {
                        Icon(R.drawable.ic_arrow_up, "Add", tint = if (ready) colors.onAccent else colors.inkFaint, size = 20.dp)
                    }
                }
            },
        )
        TokenChips(draft, Modifier.padding(start = 40.dp, top = 6.dp, bottom = 2.dp))
    }
}
