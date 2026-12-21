package dev.lysen.not.ui

import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.Density
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.Spring
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.lazy.LazyListItemInfo
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.android.awaitFrame
import kotlinx.coroutines.isActive
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.abs

/**
 * Long-press-and-drag reordering for rows of a lazy list, in a local copy of [source] keyed by
 * [keyOf]. Rows swap as the dragged one passes their middle; letting go calls the screen's drop
 * handler with the new order, and the local order shows until [source] changes (the store caught up).
 */
@Stable
class ReorderState<T>(
    val listState: LazyListState,
    private val scope: CoroutineScope,
    private val edge: Float,
    private val keyOf: (T) -> Any,
) {
    /** The order to show: the drag's while one is going or just dropped, else the source's. */
    var items: List<T> by mutableStateOf(emptyList())
        private set
    var draggingKey: Any? by mutableStateOf(null)
        private set
    private var source: List<T> = emptyList()
    private var local: List<T>? = null
    /** Where the dragged row's top is drawn, in viewport pixels. */
    private var visualTop by mutableFloatStateOf(0f)
    private var travelled = 0f
    private var session: Session<T>? = null
    /** Sideways nesting: the dragged row's level when picked up, and where letting go puts it. */
    private var startDepth = 0
    var targetDepth by mutableStateOf(0)
        private set
    private var dx = 0f
    /** The row dropped at another level, and that level, until the store's rows say so too. */
    private var dropped: Pair<Any, Int>? by mutableStateOf(null)
    /** The row whose long press just ended: the tap its release makes isn't a tap. */
    private var heldKey: Any? = null
    private var scroller: Job? = null
    /** The row just let go of, gliding from where the finger left it to its place. */
    private var settlingKey: Any? by mutableStateOf(null)
    private var settlingBy by mutableFloatStateOf(0f)
    private var settling: Job? = null

    private class Session<T>(
        val canSwap: (T) -> Boolean,
        val depth: (T) -> Int,
        val onDrop: (List<T>) -> Unit,
        val onHold: () -> Unit,
        val nest: Nest<T>?,
    )

    /**
     * Dragging sideways changes the row's level: [indent] pixels per level, right to go under the
     * row above, left to come back out. [onLevel] runs as the level changes (a haptic tick), and
     * [onNest] instead of a plain drop when the level changed, with the order and the new level.
     */
    class Nest<T>(val indent: Float, val onLevel: () -> Unit, val onNest: (List<T>, Int) -> Unit)

    /**
     * Takes the store's rows while composing, not after: a frame showing the old ones next to
     * what else the store now lists (a completed task under Completed) has one key twice.
     */
    internal fun sync(source: List<T>) {
        if (this.source != source) update(source)
    }

    private fun update(source: List<T>) {
        this.source = source
        dropped = null
        // Mid-drag the local order stays, minus rows the store no longer shows here (completed or
        // deleted meanwhile, e.g. by sync): showing one would give the list a key twice.
        local = if (draggingKey == null) null else local?.let { stillShown(it, source, keyOf) }
        items = local ?: source
    }

    /**
     * After a drop, the dropped order shows until the store's arrives; if the drop changed
     * nothing there (refused, or the same place), go back to the store's order rather than keep
     * the dragged row's subtasks folded away.
     */
    private fun settle(order: List<T>) {
        scope.launch {
            delay(1000)
            if (draggingKey == null && local === order) {
                local = null
                items = source
                dropped = null
            }
        }
    }

    fun isDragging(item: T) = draggingKey != null && draggingKey == keyOf(item)

    /**
     * Starts dragging [item]. [shown] is the order to drag in (e.g. with the row's children folded
     * away), [canSwap] which rows it may trade places with. [onHold] runs instead of a drop when the
     * row was long-pressed without moving.
     */
    fun start(
        item: T,
        shown: List<T> = source,
        canSwap: (T) -> Boolean,
        depth: (T) -> Int = { 0 },
        onDrop: (List<T>) -> Unit,
        onHold: () -> Unit = {},
        nest: Nest<T>? = null,
    ) {
        val key = keyOf(item)
        val info = find(key) ?: return
        settling?.cancel()
        settlingKey = null
        local = shown
        items = shown
        draggingKey = key
        visualTop = info.offset.toFloat()
        travelled = 0f
        dx = 0f
        startDepth = depth(item)
        targetDepth = startDepth
        session = Session(canSwap, depth, onDrop, onHold, nest)
        heldKey = key
    }

    /** True (once) when a tap on [key] is really the end of a long press. */
    fun consumeHold(key: Any): Boolean {
        if (heldKey != key) return false
        heldKey = null
        return true
    }

    internal fun drag(dy: Float, dxStep: Float = 0f) {
        if (draggingKey == null) return
        visualTop += dy
        travelled += abs(dy)
        swapIfPassed()
        autoscroll()
        val nest = session?.nest ?: return
        dx += dxStep
        travelled += abs(dxStep)
        relevel(nest)
    }

    /** The level letting go would give: sideways travel in [Nest.indent] steps, from the top level to one under the row above. */
    private fun relevel(nest: Nest<T>) {
        val s = session ?: return
        val key = draggingKey ?: return
        val at = items.indexOfFirst { keyOf(it) == key }
        val deepest = if (at > 0) s.depth(items[at - 1]) + 1 else 0
        val level = (startDepth + Math.round(dx / nest.indent)).coerceIn(0, deepest)
        if (level != targetDepth) {
            targetDepth = level
            nest.onLevel()
        }
    }

    /**
     * The level to draw a row at when it isn't its own: where the drag has taken it, and where it was
     * dropped until the store catches up. Rows ease their indent to it, so there's no way back and
     * forth in between.
     */
    fun level(key: Any): Int? = when {
        draggingKey == key -> targetDepth.takeIf { session?.nest != null }
        else -> dropped?.takeIf { it.first == key }?.second
    }

    internal fun end() {
        val s = session ?: return
        val moved = travelled > edge / 4
        val order = items
        val changed = order.map(keyOf) != source.map(keyOf)
        val releveled = s.nest != null && targetDepth != startDepth
        val ended = draggingKey
        glide(ended)
        draggingKey = null
        session = null
        scroller?.cancel()
        // The release's tap (if any) arrives right away; don't let it swallow a later real tap.
        scope.launch {
            delay(300)
            if (heldKey == ended) heldKey = null
        }
        if (moved && releveled) {
            dropped = ended!! to targetDepth
            s.nest!!.onNest(order, targetDepth)
            settle(order)
        } else if (moved && changed) {
            // Keep showing the dropped order until the store's arrives.
            s.onDrop(order)
            settle(order)
        } else {
            local = null
            items = source
            if (!moved) s.onHold()
        }
    }

    private fun glide(key: Any?) {
        val from = key?.let(::translation) ?: return
        settlingKey = key
        settlingBy = from
        settling = scope.launch {
            animate(from, 0f, animationSpec = spring(dampingRatio = 0.85f, stiffness = Spring.StiffnessMediumLow)) { value, _ -> settlingBy = value }
            settlingKey = null
        }
    }

    /** How far to draw the dragged row from where the list placed it. */
    internal fun translation(key: Any): Float {
        if (settlingKey == key) return settlingBy
        if (draggingKey != key) return 0f
        val info = find(key) ?: return 0f
        return visualTop - info.offset
    }

    private fun find(key: Any): LazyListItemInfo? = listState.layoutInfo.visibleItemsInfo.firstOrNull { it.key == key }

    private fun swapIfPassed() {
        val key = draggingKey ?: return
        val s = session ?: return
        val current = find(key) ?: return
        val centre = visualTop + current.size / 2f
        val byKey = items.associateBy(keyOf)
        val target = listState.layoutInfo.visibleItemsInfo
            .filter { it.key != key && byKey[it.key]?.let(s.canSwap) == true }
            .filter {
                val middle = it.offset + it.size / 2f
                if (it.index > current.index) centre > middle else centre < middle
            }
            .minByOrNull { abs(it.index - current.index) } ?: return
        val from = items.indexOfFirst { keyOf(it) == key }
        val to = items.indexOfFirst { keyOf(it) == target.key }
        if (from < 0 || to < 0) return
        items = items.toMutableList().apply {
            val moving = removeAt(from)
            // Going down, land after the target's whole block (it and its subtasks); going up,
            // right before it.
            add(if (to > from) blockEnd(this, to - 1, s.depth) else to, moving)
        }
        local = items
        s.nest?.let(::relevel)
    }

    /** Index just past the block starting at [start]: the row and the deeper rows after it. */
    private fun blockEnd(list: List<T>, start: Int, depth: (T) -> Int): Int {
        val level = depth(list[start])
        var i = start + 1
        while (i < list.size && depth(list[i]) > level) i++
        return i
    }

    private fun autoscroll() {
        if (scroller?.isActive == true) return
        scroller = scope.launch {
            while (isActive && draggingKey != null) {
                val info = listState.layoutInfo
                val key = draggingKey ?: break
                val size = find(key)?.size ?: break
                val top = info.viewportStartOffset + edge
                val bottom = info.viewportEndOffset - edge
                val step = when {
                    visualTop < top -> -((top - visualTop) / edge).coerceIn(0.2f, 1f) * 24f
                    visualTop + size > bottom -> ((visualTop + size - bottom) / edge).coerceIn(0.2f, 1f) * 24f
                    else -> break
                }
                if (listState.scrollBy(step) == 0f) break
                swapIfPassed()
                awaitFrame()
            }
        }
    }
}

/** [order] without the rows [source] no longer has. */
internal fun <T> stillShown(order: List<T>, source: List<T>, keyOf: (T) -> Any): List<T> {
    val keys = source.mapTo(HashSet(), keyOf)
    return order.filter { keyOf(it) in keys }
}

@Composable
fun <T> rememberReorderState(listState: LazyListState, source: List<T>, keyOf: (T) -> Any): ReorderState<T> {
    val scope = rememberCoroutineScope()
    val edge = with(LocalDensity.current) { 72.dp.toPx() }
    val state = remember(listState) { ReorderState(listState, scope, edge, keyOf) }
    state.sync(source)
    return state
}

/**
 * The long-press-and-drag gesture alone, for a handle inside a row (e.g. a card's header) so the
 * rest of the row keeps its own long presses. Pair it with [reorderable] on the row, `enabled = false`.
 */
@Composable
fun <T> Modifier.reorderHandle(state: ReorderState<T>, key: Any, onStart: () -> Unit): Modifier {
    val haptics = LocalHapticFeedback.current
    // The gesture outlives recompositions: start from the row as it is now, not as first drawn.
    val start by rememberUpdatedState(onStart)
    return pointerInput(key) {
        detectDragGesturesAfterLongPress(
            onDragStart = {
                haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                start()
            },
            onDrag = { change, amount ->
                change.consume()
                state.drag(amount.y, amount.x)
            },
            onDragEnd = { state.end() },
            onDragCancel = { state.end() },
        )
    }
}

/** A dragged row's card: rows reach both screen edges, it stays clear of them. */
private object LiftedShape : Shape {
    override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density): Outline {
        val inset = with(density) { 10.dp.toPx() }
        val radius = with(density) { 18.dp.toPx() }
        return Outline.Rounded(RoundRect(inset, 0f, size.width - inset, size.height, CornerRadius(radius)))
    }
}

/**
 * Makes a row draggable after a long press; [onStart] calls [ReorderState.start]. Draws the dragged
 * row lifted above the others. Use in place of `animateItem()` (which it applies to other rows).
 */
@Composable
fun <T> Modifier.reorderable(state: ReorderState<T>, item: T, key: Any, enabled: Boolean = true, lift: Boolean = true, onStart: () -> Unit): Modifier {
    val haptics = LocalHapticFeedback.current
    // The gesture outlives recompositions: start from the row as it is now, not as first drawn.
    val start by rememberUpdatedState(onStart)
    val dragging = state.draggingKey == key
    val gesture = if (!enabled) Modifier else Modifier.pointerInput(key) {
        detectDragGesturesAfterLongPress(
            onDragStart = {
                haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                start()
            },
            onDrag = { change, amount ->
                change.consume()
                state.drag(amount.y, amount.x)
            },
            onDragEnd = { state.end() },
            onDragCancel = { state.end() },
        )
    }
    // Picking up and letting go ease in and out.
    val lifted by animateFloatAsState(if (dragging) 1f else 0f, spring(dampingRatio = 0.8f, stiffness = Spring.StiffnessMediumLow), label = "lift")
    val clay = Not.colors.clay
    return this
        .then(if (dragging || lifted > 0f) Modifier.zIndex(1f) else Modifier)
        .graphicsLayer {
            translationY = state.translation(key)
            scaleX = 1f + 0.02f * lifted
            scaleY = 1f + 0.02f * lifted
        }
        .then(gesture)
        // Rows are see-through: a dragged one becomes a card, so what it passes doesn't show in it.
        .then(
            if (!lift || lifted <= 0.01f) Modifier
            else Modifier.clay(clay.menu.faded(lifted.coerceAtMost(1f)), LiftedShape, floating = clay.shadow.faded(lifted.coerceAtMost(1f))),
        )
}
