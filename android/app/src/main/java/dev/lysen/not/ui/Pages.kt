package dev.lysen.not.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedContentTransitionScope
import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.BoundsTransform
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionLayout
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.dp

/**
 * False on a page that's leaving: for a moment it's still drawn next to the one taking its place.
 * What pages share (the +, the tab's gestures, Back) belongs to the one that's true.
 */
val LocalPageShown = compositionLocalOf { true }

/**
 * Shows the page for [target], easing from one to the next as [transition] says. The page leaving
 * takes no more touches, and keeps the room it had for the tab bar.
 */
@Composable
fun <T> Pages(
    target: T,
    transition: AnimatedContentTransitionScope<T>.() -> ContentTransform,
    modifier: Modifier = Modifier,
    page: @Composable AnimatedVisibilityScope.(T) -> Unit,
) {
    AnimatedContent(target, modifier.fillMaxSize(), transitionSpec = transition, label = "page") { on ->
        val shown = LocalPageShown.current && on == target
        val room = LocalBottomBarHeight.current
        var kept by remember { mutableStateOf(room) }
        if (shown && kept != room) kept = room
        CompositionLocalProvider(LocalPageShown provides shown, LocalBottomBarHeight provides kept) {
            Box(Modifier.fillMaxSize().then(if (shown) Modifier else Untouchable)) { page(on) }
        }
    }
}

/** Takes the touches meant for what is on its way out. */
internal val Untouchable = Modifier.pointerInput(Unit) {
    awaitPointerEventScope {
        while (true) awaitPointerEvent(PointerEventPass.Initial).changes.forEach { it.consume() }
    }
}

/** Side by side (tabs) or one level down (Settings): a short slide [forward] or back, and a fade. */
fun slidePages(forward: Boolean): ContentTransform {
    val side = if (forward) 1 else -1
    val ease = tween<androidx.compose.ui.unit.IntOffset>(240, easing = FastOutSlowInEasing)
    return (slideInHorizontally(ease) { it / 10 * side } + fadeIn(tween(200, delayMillis = 30))) togetherWith
        (slideOutHorizontally(ease) { -it / 10 * side } + fadeOut(tween(110)))
}

@OptIn(ExperimentalSharedTransitionApi::class)
private val LocalMorph = compositionLocalOf<Pair<SharedTransitionScope, AnimatedVisibilityScope>?> { null }

/**
 * A list, and the page for one of its items: [id], or null for the list. What has the same
 * [morphs] key on both grows from one into the other. Without it (a new item, or one scrolled out of
 * view) the page fades in.
 */
@OptIn(ExperimentalSharedTransitionApi::class)
@Composable
fun ListAndPage(id: String?, modifier: Modifier = Modifier, content: @Composable (String?) -> Unit) {
    SharedTransitionLayout(modifier) {
        val morph = this
        Pages(
            id,
            transition = {
                val opens = targetState != null
                (fadeIn(tween(220)) + if (opens) scaleIn(tween(260), initialScale = 0.96f) else fadeIn()) togetherWith
                    (fadeOut(tween(180)) + if (opens) fadeOut() else scaleOut(tween(220), targetScale = 0.96f))
            },
        ) { on ->
            CompositionLocalProvider(LocalMorph provides (morph to this)) { content(on) }
        }
    }
}

/**
 * Makes this card, or this [page], one and the same thing as the other with [key] (see
 * [ListAndPage]). The card's surface stretches to the page's size, its words staying at the top; the
 * page isn't laid out again at every size, only scaled to the width.
 */
@OptIn(ExperimentalSharedTransitionApi::class)
fun Modifier.morphs(key: Any, page: Boolean = false): Modifier = composed {
    val (shared, visibility) = LocalMorph.current ?: return@composed this
    with(shared) {
        sharedBounds(
            rememberSharedContentState(key),
            visibility,
            // The page comes over the card, which stays behind it until then: nothing shows through.
            enter = if (page) fadeIn(tween(160, delayMillis = 40)) else fadeIn(tween(60)),
            exit = if (page) fadeOut(tween(160)) else fadeOut(tween(100, delayMillis = 200)),
            boundsTransform = MorphBounds,
            resizeMode = if (page) SharedTransitionScope.ResizeMode.scaleToBounds(ContentScale.FillWidth, Alignment.TopCenter)
            else SharedTransitionScope.ResizeMode.RemeasureToBounds,
            zIndexInOverlay = if (page) 1f else 0f,
            clipInOverlayDuringTransition = OverlayClip(RoundedCornerShape(24.dp)),
        )
    }
}

@OptIn(ExperimentalSharedTransitionApi::class)
private val MorphBounds = BoundsTransform { _, _ -> spring(dampingRatio = 0.9f, stiffness = Spring.StiffnessMediumLow) }
