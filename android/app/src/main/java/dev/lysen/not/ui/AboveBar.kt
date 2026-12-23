package dev.lysen.not.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier

/** What floats just above the tab bar on the current screen; screens set it with [AboveBar]. */
@Stable
class AboveBarHolder {
    internal var item by mutableStateOf<AboveBarItem?>(null)
}

@Stable
internal class AboveBarItem(val key: String, content: @Composable () -> Unit) {
    var content by mutableStateOf(content)
}

val LocalAboveBar = compositionLocalOf { AboveBarHolder() }

/**
 * Floats [content] just above the tab bar while this is composed and [visible]. It's drawn with the
 * bar and not with the page, so it comes out of the bar and goes back into it when switching tabs,
 * whatever the page does. Leaving, it stays as last shown: [content] should hold values, not read
 * state that moves on without it.
 */
@Composable
fun AboveBar(key: String, visible: Boolean = true, content: @Composable () -> Unit) {
    val holder = LocalAboveBar.current
    val shown = visible && LocalPageShown.current
    val item = remember(key) { AboveBarItem(key, content) }
    SideEffect { if (shown) item.content = content }
    DisposableEffect(holder, item, shown) {
        if (!shown) return@DisposableEffect onDispose {}
        holder.item = item
        onDispose { if (holder.item === item) holder.item = null }
    }
}

/** Where [AboveBar] shows. Goes under the tab bar, which hides what slides into it. */
@Composable
fun AboveBarHost(holder: AboveBarHolder, modifier: Modifier = Modifier) {
    AnimatedContent(
        holder.item,
        modifier,
        transitionSpec = {
            when {
                // One for another, in the same place: nothing jumps.
                initialState != null && targetState != null -> fadeIn(tween(200)) + scaleIn(initialScale = 0.9f) togetherWith fadeOut(tween(140))
                targetState != null -> slideInVertically(spring(0.8f, Spring.StiffnessMediumLow)) { it } + fadeIn(tween(160)) togetherWith fadeOut()
                else -> fadeIn() togetherWith slideOutVertically(tween(240, easing = FastOutSlowInEasing)) { it } + fadeOut(tween(200, delayMillis = 40))
            } using null
        },
        contentAlignment = Alignment.BottomCenter,
        contentKey = { it?.key },
        label = "above the bar",
    ) { item ->
        Box(if (item?.key == holder.item?.key) Modifier else Untouchable) { item?.content?.invoke() }
    }
}
