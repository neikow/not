package dev.lysen.not

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.Text
import dev.lysen.not.ui.pressable
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

private val bubbleSize = 60.dp

/**
 * The rest countdown while away from the workout: a round bubble over every page, its ring
 * emptying as the rest goes by. Tap to go back to the workout. Drag it anywhere; let go and it
 * settles on the nearer side, where it stays (remembered on this device). Starts bottom right,
 * above the tab bar ([bottomInset]).
 */
@Composable
fun RestBubble(timer: RestTimer, bottomInset: Dp, onOpen: () -> Unit) {
    val endsAt by timer.endsAt.collectAsStateWithLifecycle()
    val ends = endsAt ?: return
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(ends) {
        while (true) {
            now = System.currentTimeMillis()
            delay(250)
        }
    }
    val left = ((ends - now + 999) / 1000).toInt().coerceAtLeast(0)
    val total = ((ends - timer.startedAt().coerceAtMost(now)) / 1000f).coerceAtLeast(1f)
    val colors = Not.colors

    BoxWithConstraints(
        Modifier
            .fillMaxSize()
            .windowInsetsPadding(WindowInsets.safeDrawing)
            .padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = bottomInset + 16.dp),
    ) {
        val density = LocalDensity.current
        val maxX = with(density) { (maxWidth - bubbleSize).toPx() }.coerceAtLeast(0f)
        val maxY = with(density) { (maxHeight - bubbleSize).toPx() }.coerceAtLeast(0f)
        val (side, fraction) = timer.bubblePlace()
        val x = remember { Animatable(side * maxX) }
        val y = remember { Animatable(fraction * maxY) }
        // A rotation or the tab bar coming and going: keep the same side and height.
        LaunchedEffect(maxX, maxY) {
            val (s, f) = timer.bubblePlace()
            x.snapTo(s * maxX)
            y.snapTo(f * maxY)
        }
        val scope = rememberCoroutineScope()
        Box(
            Modifier
                .offset { IntOffset(x.value.roundToInt(), y.value.roundToInt()) }
                .size(bubbleSize)
                .pointerInput(maxX, maxY) {
                    detectDragGestures(
                        onDragEnd = {
                            val s = if (x.value + size.width / 2 < (maxX + size.width) / 2) 0f else 1f
                            timer.setBubblePlace(s, if (maxY > 0f) y.value / maxY else 1f)
                            scope.launch { x.animateTo(s * maxX, spring(0.75f, Spring.StiffnessMediumLow)) }
                        },
                    ) { change, drag ->
                        change.consume()
                        scope.launch {
                            x.snapTo((x.value + drag.x).coerceIn(0f, maxX))
                            y.snapTo((y.value + drag.y).coerceIn(0f, maxY))
                        }
                    }
                }
                .shadow(14.dp, CircleShape, ambientColor = Color.Black.copy(alpha = 0.2f), spotColor = Color.Black.copy(alpha = 0.2f))
                .clip(CircleShape)
                .background(colors.surface)
                .pressable(onOpen, pressedScale = 0.92f, onClickLabel = "Back to the workout")
                .semantics { contentDescription = "Resting, ${RestTimer.format(left)} left" },
            contentAlignment = Alignment.Center,
        ) {
            // Quiet against the page, unlike the accent add button it often sits above.
            val ring = colors.accent
            Canvas(Modifier.fillMaxSize().padding(4.dp)) {
                val stroke = 3.dp.toPx()
                val inset = stroke / 2
                val arc = androidx.compose.ui.geometry.Size(size.width - stroke, size.height - stroke)
                drawArc(ring.copy(alpha = 0.2f), 0f, 360f, false, Offset(inset, inset), arc, style = Stroke(stroke))
                drawArc(ring, -90f, 360f * (left / total).coerceIn(0f, 1f), false, Offset(inset, inset), arc, style = Stroke(stroke, cap = StrokeCap.Round))
            }
            Text(RestTimer.format(left), style = Not.type.label, color = colors.ink, maxLines = 1)
        }
    }
}
