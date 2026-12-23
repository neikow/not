package dev.lysen.not.ui

import androidx.compose.ui.composed
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.platform.LocalAccessibilityManager
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.window.PopupPositionProvider
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.draw.dropShadow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.shadow.Shadow
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.innerShadow
import dev.lysen.not.R
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupProperties
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.unit.Velocity
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import kotlin.math.abs
import kotlin.math.roundToInt

/** A full-window dialog without the platform dim, so we draw our own scrim and motion. */
@Composable
private fun BareDialog(onDismissRequest: () -> Unit, content: @Composable () -> Unit) {
    Dialog(
        onDismissRequest = onDismissRequest,
        properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
    ) {
        val window = (LocalView.current.parent as? DialogWindowProvider)?.window
        LaunchedEffect(window) { window?.setDimAmount(0f) }
        content()
    }
}

/** How much of the screen a tall sheet covers when it opens; dragging it up shows the rest. */
internal const val SHEET_PEEK = 0.6f

/**
 * Where a sheet goes when the finger lets go, as an offset down from fully open, or null to close.
 * [peek] is the offset it rests at when it opens (0 when it fits). Below the peek it closes on a
 * pull of [closeDistance] or a flick down, or comes back; above it, a flick picks the way, else the
 * nearer of peek and fully open.
 */
internal fun sheetRest(offset: Float, velocity: Float, peek: Float, closeDistance: Float): Float? = when {
    offset > peek -> if (offset - peek > closeDistance || velocity > 1800f) null else peek
    velocity < -800f -> 0f
    velocity > 800f -> peek
    else -> if (offset < peek / 2) 0f else peek
}

/**
 * A bottom sheet: slides up on a spring, follows the finger down, and closes on a flick, a tap on
 * the scrim or Back. A tall one opens to [SHEET_PEEK] of the screen, in thumb reach, and goes full
 * height when dragged up, or when its content is scrolled up (the sheet moves first, then the
 * content), or when the keyboard comes up. [content] gets `close`, which animates out before
 * calling [onDismiss].
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun Sheet(onDismiss: () -> Unit, content: @Composable ColumnScope.(close: () -> Unit) -> Unit) {
    val scope = rememberCoroutineScope()
    val density = LocalDensity.current
    val closeDistance = with(density) { 120.dp.toPx() }
    // Down from fully open, in px: 0 shows all of the sheet, [height] none of it.
    val offset = remember { Animatable(2000f) }
    // The finger's pull, on top of [offset]; folded into it when the drag ends.
    var pull by remember { mutableFloatStateOf(0f) }
    val scrim = remember { Animatable(0f) }
    var height by remember { mutableStateOf(0f) }
    var screen by remember { mutableStateOf(0f) }
    var closing by remember { mutableStateOf(false) }
    // Opened once: later size changes (content, keyboard) keep where the user put it.
    var opened by remember { mutableStateOf(false) }
    // Where it rests when open: as much of it as fits in the peek. Read live by the callbacks below.
    fun peek(): Float = if (screen <= 0f) 0f else (height - screen * SHEET_PEEK).coerceAtLeast(0f)
    val keyboard = WindowInsets.isImeVisible

    fun close() {
        if (closing) return
        closing = true
        scope.launch {
            launch { scrim.animateTo(0f, tween(180)) }
            offset.animateTo(height.coerceAtLeast(600f), tween(200))
            onDismiss()
        }
    }

    fun moveBy(delta: Float): Float {
        val current = offset.value + pull
        val next = (current + delta).coerceIn(0f, height)
        pull = next - offset.value
        return next - current
    }

    fun settle(velocity: Float) {
        scope.launch {
            offset.snapTo(offset.value + pull)
            pull = 0f
            when (val rest = sheetRest(offset.value, velocity, peek(), closeDistance)) {
                null -> close()
                else -> offset.animateTo(rest, spring(dampingRatio = 0.8f, stiffness = Spring.StiffnessMediumLow), initialVelocity = velocity)
            }
        }
    }

    // The content's scrolling moves the sheet first: up until it's fully open, and down (once the
    // content is back at its top) toward the peek and away.
    val nested = remember {
        object : NestedScrollConnection {
            override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset =
                if (available.y < 0 && offset.value + pull > 0f) Offset(0f, -moveBy(available.y)) else Offset.Zero

            override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset =
                if (available.y > 0 && source == NestedScrollSource.UserInput) Offset(0f, -moveBy(available.y)) else Offset.Zero

            override suspend fun onPreFling(available: Velocity): Velocity {
                // The sheet didn't move in this gesture: the content flings as usual.
                if (pull == 0f || closing) return Velocity.Zero
                settle(available.y)
                return available
            }
        }
    }

    BareDialog(onDismissRequest = ::close) {
        LaunchedEffect(height, screen) {
            if (height <= 0 || screen <= 0 || closing) return@LaunchedEffect
            if (!opened) {
                opened = true
                offset.snapTo(offset.value.coerceAtMost(height))
                offset.animateTo(peek(), spring(dampingRatio = 0.86f, stiffness = Spring.StiffnessMediumLow))
            } else if (offset.value > peek()) {
                // Grown or shrunk while resting: back to its rest.
                offset.animateTo(peek(), spring(dampingRatio = 0.86f, stiffness = Spring.StiffnessMediumLow))
            }
        }
        // On its own: the effect above starts over when the content settles on its size.
        LaunchedEffect(opened) { if (opened) scrim.animateTo(1f, tween(220)) }
        // Typing needs the whole sheet in view, above the keyboard.
        LaunchedEffect(keyboard) {
            if (keyboard && opened && !closing) offset.animateTo(0f, spring(dampingRatio = 0.86f, stiffness = Spring.StiffnessMediumLow))
        }
        Box(Modifier.fillMaxSize().onSizeChanged { screen = it.height.toFloat() }) {
            Box(
                Modifier
                    .fillMaxSize()
                    .background(Not.colors.scrim.copy(alpha = Not.colors.scrim.alpha * scrim.value))
                    .clickable(remember { MutableInteractionSource() }, indication = null, onClick = ::close),
            )
            val drag = rememberDraggableState { delta -> moveBy(delta) }
            Column(
                Modifier
                    .align(Alignment.BottomCenter)
                    .statusBarsPadding()
                    .padding(top = 24.dp)
                    .offset { IntOffset(0, (offset.value + pull).roundToInt()) }
                    .onSizeChanged { height = it.height.toFloat() }
                    .fillMaxWidth()
                    .clip(SheetShape)
                    .background(Brush.verticalGradient(listOf(Not.colors.clay.card.top, Not.colors.clay.card.bottom)))
                    // Lit along the top only: the other edges run off the screen.
                    .innerShadow(SheetShape, Shadow(radius = 2.5.dp, color = Not.colors.clay.card.light, offset = DpOffset(0.dp, 1.5.dp)))
                    .nestedScroll(nested)
                    .draggable(
                        drag,
                        Orientation.Vertical,
                        onDragStarted = { offset.stop() },
                        onDragStopped = { velocity -> settle(velocity) },
                    )
                    .navigationBarsPadding()
                    .imePadding(),
            ) {
                Box(Modifier.fillMaxWidth().padding(top = 10.dp, bottom = 6.dp), contentAlignment = Alignment.Center) {
                    Box(Modifier.size(width = 36.dp, height = 4.dp).clip(CircleShape).background(Not.colors.inkFaint))
                }
                content(::close)
            }
        }
    }
}

private val SheetShape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp)

/** A centred card dialog with a title, optional body, and buttons. */
@Composable
fun CardDialog(
    title: String,
    onDismiss: () -> Unit,
    buttons: @Composable () -> Unit,
    content: (@Composable ColumnScope.() -> Unit)? = null,
) {
    val shown = remember { MutableTransitionState(false).apply { targetState = true } }
    BareDialog(onDismissRequest = onDismiss) {
        Box(
            Modifier
                .fillMaxSize()
                .background(Not.colors.scrim)
                .clickable(remember { MutableInteractionSource() }, indication = null, onClick = onDismiss)
                .imePadding(),
            contentAlignment = Alignment.Center,
        ) {
            AnimatedVisibility(shown, enter = fadeIn(tween(160)) + scaleIn(initialScale = 0.92f, animationSpec = spring(0.75f))) {
                Column(
                    Modifier
                        .padding(28.dp)
                        .widthIn(max = 420.dp)
                        .fillMaxWidth()
                        .clay(Not.colors.clay.card, RoundedCornerShape(28.dp))
                        .clickable(remember { MutableInteractionSource() }, indication = null) {}
                        .padding(24.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Text(title, style = Not.type.title)
                    content?.invoke(this)
                    Row(Modifier.fillMaxWidth().padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
                        buttons()
                    }
                }
            }
        }
    }
}

/** A dialog that asks for one line of text. */
@Composable
fun PromptDialog(
    title: String,
    confirm: String,
    onConfirm: (String) -> Unit,
    onDismiss: () -> Unit,
    initial: String = "",
    placeholder: String = "",
) {
    var text by remember { mutableStateOf(initial) }
    val focus = remember { FocusRequester() }
    CardDialog(
        title = title,
        onDismiss = onDismiss,
        buttons = {
            Button("Cancel", onDismiss, kind = ButtonKind.Quiet)
            Button(confirm, { if (text.isNotBlank()) onConfirm(text.trim()) }, enabled = text.isNotBlank())
        },
    ) {
        Field(
            text,
            { text = it },
            placeholder,
            filled = true,
            onDone = { if (text.isNotBlank()) onConfirm(text.trim()) },
            modifier = Modifier.fillMaxWidth().focusRequester(focus),
        )
        LaunchedEffect(Unit) { focus.requestFocus() }
    }
}

/** Room around a menu for its shadow, inside its window. */
private val MenuShadowRoom = 28.dp

/**
 * Where a menu opens: just under what it's about, ends lined up, or above when there's no room
 * below, so the thing held or tapped stays in view.
 */
private class MenuPosition(private val room: Int, private val gap: Int, private val margin: Int, private val onPlaced: (above: Boolean) -> Unit) : PopupPositionProvider {
    override fun calculatePosition(anchorBounds: IntRect, windowSize: IntSize, layoutDirection: LayoutDirection, popupContentSize: IntSize): IntOffset {
        // The menu itself, without the room for its shadow.
        val width = popupContentSize.width - 2 * room
        val height = popupContentSize.height - 2 * room
        val x = (anchorBounds.right - width).coerceIn(margin, (windowSize.width - width - margin).coerceAtLeast(margin))
        val below = anchorBounds.bottom + gap
        val above = anchorBounds.top - gap - height
        val opensAbove = below + height > windowSize.height - margin && above >= margin
        onPlaced(opensAbove)
        val y = (if (opensAbove) above else below).coerceIn(margin, (windowSize.height - height - margin).coerceAtLeast(margin))
        return IntOffset(x - room, y - room)
    }
}

/** A floating menu for its parent, opening under it. Put [MenuItem]s in it. */
@Composable
fun Menu(expanded: Boolean, onDismiss: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val state = remember { MutableTransitionState(false) }
    state.targetState = expanded
    if (!state.currentState && !state.targetState) return
    var above by remember { mutableStateOf(false) }
    val position = with(LocalDensity.current) {
        val room = MenuShadowRoom.roundToPx()
        val gap = 4.dp.roundToPx()
        val margin = 12.dp.roundToPx()
        remember(room, gap, margin) { MenuPosition(room, gap, margin) { above = it } }
    }
    // It unrolls from the corner nearest what it's about.
    val origin = TransformOrigin(0.9f, if (above) 1f else 0f)
    Popup(position, onDismissRequest = onDismiss, properties = PopupProperties(focusable = true, clippingEnabled = false)) {
        AnimatedVisibility(
            state,
            enter = fadeIn(tween(120)) + scaleIn(initialScale = 0.9f, transformOrigin = origin, animationSpec = spring(0.8f, Spring.StiffnessMediumLow)),
            exit = fadeOut(tween(100)) + scaleOut(targetScale = 0.95f, transformOrigin = origin),
        ) {
            val colors = Not.colors
            val shape = RoundedCornerShape(20.dp)
            Column(
                Modifier
                    .padding(MenuShadowRoom)
                    .dropShadow(shape, Shadow(radius = 24.dp, color = colors.clay.shadow, offset = DpOffset(0.dp, 8.dp)))
                    .clay(colors.clay.menu, shape, depth = 0.75.dp)
                    .widthIn(min = 196.dp, max = 280.dp)
                    .width(IntrinsicSize.Max)
                    // Only when the screen is too short for all of it.
                    .verticalScroll(rememberScrollState())
                    .padding(vertical = 6.dp),
                content = content,
            )
        }
    }
}

/** One choice in a [Menu]; a [danger] one is red, set apart by a line. */
@Composable
fun MenuItem(text: String, onClick: () -> Unit, icon: Int? = null, danger: Boolean = false, enabled: Boolean = true, checked: Boolean = false) {
    val colors = Not.colors
    val color = when {
        !enabled -> colors.inkFaint.copy(alpha = 0.5f)
        danger -> colors.danger
        else -> colors.ink
    }
    val touches = remember { MutableInteractionSource() }
    val pressed by touches.collectIsPressedAsState()
    if (danger) Box(Modifier.padding(horizontal = 16.dp, vertical = 5.dp).fillMaxWidth().height(1.dp).background(colors.ink.copy(alpha = 0.1f)))
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 6.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(if (pressed) colors.ink.copy(alpha = 0.08f) else Color.Transparent)
            .heightIn(min = 44.dp)
            .clickable(enabled = enabled, onClick = onClick, interactionSource = touches, indication = null)
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        if (icon != null) Icon(icon, null, tint = if (enabled && !danger) colors.inkMuted else color, size = 20.dp)
        Text(text, style = Not.type.body, color = color, maxLines = 1, modifier = Modifier.weight(1f))
        if (checked) Icon(R.drawable.ic_check, "Selected", tint = colors.accentInk, size = 20.dp)
    }
}

/** Rows that belong together, in a panel pressed into the sheet they're on. */
@Composable
fun RowGroup(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Column(modifier.fillMaxWidth().clay(Not.colors.clay.well, RoundedCornerShape(22.dp)), content = content)
}

/** The full-width way to delete what a sheet is about. */
@Composable
fun DangerRow(icon: Int, text: String, onClick: () -> Unit, modifier: Modifier = Modifier) {
    Row(
        modifier
            .fillMaxWidth()
            .pressable(onClick, pressedScale = 0.98f)
            .clay(Not.colors.clay.danger, CircleShape, ButtonDepth)
            .heightIn(min = 48.dp)
            .padding(horizontal = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Icon(icon, null, tint = Not.colors.danger)
        Text(text, style = Not.type.bodyStrong, color = Not.colors.danger, maxLines = 1)
    }
}

// ---- toast ----

/** How long toasts stay, in ms: enough to read, or to read and reach the button. */
internal const val TOAST = 4_000L
internal const val TOAST_WITH_ACTION = 10_000L

@Stable
class ToastState {
    internal var current by mutableStateOf<Toast?>(null)
        private set

    internal class Toast(val message: String, val action: String?, val result: CompletableDeferred<Boolean>)

    /** The system's "Time to take action" setting, applied to how long a toast stays (set by [ToastHost]). */
    internal var stretch: (millis: Long, hasAction: Boolean) -> Long = { millis, _ -> millis }

    /**
     * Shows [message] for a few seconds, longer with an [action] to reach; true if it was tapped.
     * A newer toast replaces it, and it goes when the caller is cancelled.
     */
    suspend fun show(message: String, action: String? = null): Boolean {
        current?.result?.complete(false)
        val toast = Toast(message, action, CompletableDeferred())
        current = toast
        val stays = stretch(if (action != null) TOAST_WITH_ACTION else TOAST, action != null)
        try {
            return withTimeoutOrNull(stays) { toast.result.await() } ?: false
        } finally {
            if (current === toast) current = null
        }
    }

    /** Takes away what's showing, as if it had run out. */
    fun dismiss() {
        current?.result?.complete(false)
    }
}

/** Where toasts appear: a floating inverted pill, rising from the bottom. */
@Composable
fun ToastHost(state: ToastState, modifier: Modifier = Modifier) {
    val accessibility = LocalAccessibilityManager.current
    SideEffect {
        state.stretch = { millis, hasAction ->
            accessibility?.calculateRecommendedTimeoutMillis(millis, containsIcons = false, containsText = true, containsControls = hasAction) ?: millis
        }
    }
    var last by remember { mutableStateOf<ToastState.Toast?>(null) }
    state.current?.let { last = it }
    AnimatedVisibility(
        state.current != null,
        modifier = modifier,
        enter = slideInVertically(spring(0.8f, Spring.StiffnessMediumLow)) { it } + fadeIn(),
        exit = slideOutVertically { it / 2 } + fadeOut(),
    ) {
        val toast = last ?: return@AnimatedVisibility
        Row(
            Modifier
                .padding(horizontal = 16.dp)
                .semantics { liveRegion = LiveRegionMode.Polite }
                .shadow(12.dp, CircleShape)
                .clip(CircleShape)
                .background(Not.colors.toast)
                .padding(start = 20.dp, end = 6.dp)
                .heightIn(min = 48.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(toast.message, style = Not.type.bodyStrong, color = Not.colors.onToast, maxLines = 1, modifier = Modifier.weight(1f, fill = false))
            Spacer(Modifier.width(8.dp))
            if (toast.action != null) {
                Box(
                    Modifier
                        .clip(CircleShape)
                        .pressable({ toast.result.complete(true) })
                        .padding(horizontal = 14.dp, vertical = 10.dp),
                ) {
                    Text(toast.action, style = Not.type.label, color = if (Not.colors.isDark) LightColors.accentInk else Not.colors.accent)
                }
            } else {
                Spacer(Modifier.width(14.dp))
            }
        }
    }
}

// ---- swipe ----

/**
 * A row with swipe actions, meaning the same in every list: right ([start]) does the row's thing
 * (complete, check in, repeat), left ([end]) deletes it. A null one leaves that side still. Past the
 * threshold the action's icon pops and the phone ticks; letting go there runs it, and the row slides back,
 * or away if the action [SwipeAction.dismisses] it.
 */
@Composable
fun SwipeRow(
    start: SwipeAction?,
    end: SwipeAction?,
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    // Plain state while dragging; settling animates it. (Snapping an Animatable from each drag
    // delta would cancel the settle animation when a late delta lands.)
    var offset by remember { mutableFloatStateOf(0f) }
    val threshold = with(LocalDensity.current) { 88.dp.toPx() }
    var armed by remember { mutableStateOf(false) }
    // Sliding back, and the action it shows meanwhile: having run, it may already offer another (Reopen).
    var settling by remember { mutableStateOf<Job?>(null) }
    var ran by remember { mutableStateOf<SwipeAction?>(null) }
    fun settle() {
        settling = scope.launch {
            // No bounce: past 0 the other side's action would flash.
            animate(offset, 0f, animationSpec = spring(Spring.DampingRatioNoBouncy, Spring.StiffnessMediumLow)) { v, _ -> offset = v }
            ran = null
        }
    }
    BoxWithConstraints(modifier) {
        val width = constraints.maxWidth.toFloat()
        val action = ran ?: if (offset >= 0) start else end
        val nowArmed = abs(offset) > threshold
        LaunchedEffect(nowArmed) {
            if (nowArmed != armed) {
                armed = nowArmed
                if (nowArmed) haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
            }
        }
        if (offset != 0f && action != null) {
            val progress = (abs(offset) / threshold).coerceIn(0f, 1f)
            Box(
                Modifier
                    .matchParentSize()
                    // Only where the row has moved away: rows are see-through, the page shows behind them.
                    .drawWithContent {
                        val x = offset
                        clipRect(left = if (x > 0) 0f else size.width + x, right = if (x > 0) x else size.width) { this@drawWithContent.drawContent() }
                    }
                    .background(if (armed) action.color else action.color.copy(alpha = 0.35f + 0.4f * progress))
                    .padding(horizontal = 28.dp),
                contentAlignment = if (offset > 0) Alignment.CenterStart else Alignment.CenterEnd,
            ) {
                val pop by animateFloatAsState(if (armed) 1.15f else 0.85f, spring(0.5f), label = "pop")
                Icon(action.icon, null, tint = action.onColor, modifier = Modifier.scale(pop))
            }
        }
        Box(
            Modifier
                .offset { IntOffset(offset.roundToInt(), 0) }
                .draggable(
                    // Only toward a side that has an action.
                    rememberDraggableState { delta ->
                        offset = (offset + delta).coerceIn(if (end == null) 0f else -width, if (start == null) 0f else width)
                    },
                    Orientation.Horizontal,
                    onDragStarted = {
                        // Caught on its way back: the finger has it now.
                        settling?.cancel()
                        ran = null
                    },
                    onDragStopped = {
                        val value = offset
                        if (abs(value) > threshold) {
                            val run = (if (value > 0) start else end) ?: return@draggable
                            if (run.dismisses) {
                                animate(value, if (value > 0) width else -width, animationSpec = tween(160)) { v, _ -> offset = v }
                                run.onSwipe()
                                offset = 0f
                            } else {
                                ran = run
                                run.onSwipe()
                                settle()
                            }
                        } else {
                            settle()
                        }
                    },
                ),
        ) { CompositionLocalProvider(LocalSwipeActions provides listOfNotNull(start, end), content = content) }
    }
}

private val LocalSwipeActions = compositionLocalOf { emptyList<SwipeAction>() }

/** Offers the row's swipes as named actions to screen readers, which can't swipe rows. For what takes the row's tap. */
fun Modifier.swipeActions(): Modifier = composed {
    val actions = LocalSwipeActions.current
    semantics {
        customActions = actions.map { action ->
            CustomAccessibilityAction(action.label) {
                action.onSwipe()
                true
            }
        }
    }
}

/** What a swipe does, said by [label]; [dismisses] slides the row away first (for deletes). */
class SwipeAction(val label: String, val icon: Int, val color: Color, val onColor: Color, val dismisses: Boolean = false, val onSwipe: () -> Unit)
