package dev.lysen.not.ui

import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.ComposeShader
import android.graphics.LinearGradient
import android.graphics.PorterDuff
import android.graphics.Shader
import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.background
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.draw.dropShadow
import androidx.compose.ui.draw.innerShadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.ShaderBrush
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.shadow.Shadow
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.dp
import kotlin.random.Random

/**
 * A soft, moulded surface lit from the top left: a fill from [top] to [bottom], [light] along the
 * top and left edges and [dark] along the others. Swapping light and dark makes it look pressed in.
 */
@Immutable
data class Clay(val top: Color, val bottom: Color, val light: Color, val dark: Color) {
    /** The same surface, partly there: for one that comes and goes. */
    fun faded(amount: Float) = Clay(top.faded(amount), bottom.faded(amount), light.faded(amount), dark.faded(amount))
}

fun Color.faded(amount: Float) = copy(alpha = alpha * amount)

/** The app's surfaces, by what they're for. */
@Immutable
data class ClayColors(
    /** Cards and sheets. */
    val card: Clay,
    /** What floats over the page: the tab bar, the rest timer, pins. */
    val floating: Clay,
    /** Menus and dialogs, a step above the cards they cover. */
    val menu: Clay,
    /** Quiet buttons, and choices that aren't picked. */
    val raised: Clay,
    /** Primary buttons, the selected tab, picked choices. */
    val accent: Clay,
    /** Highlighted things: set chips, the current row. */
    val soft: Clay,
    val danger: Clay,
    /** Pressed into the surface: fields, tracks, groups inside a sheet. */
    val well: Clay,
    /** The profile figure. */
    val figure: Clay,
    /** Under what floats. */
    val shadow: Color,
)

/** Paints [clay] in [shape], with edges [depth] deep; [floating] adds a shadow underneath. */
fun Modifier.clay(clay: Clay, shape: Shape, depth: Dp = 1.5.dp, floating: Color? = null): Modifier =
    then(if (floating != null) Modifier.dropShadow(shape, Shadow(radius = 12.dp, color = floating, offset = DpOffset(3.dp, 4.dp))) else Modifier)
        .clip(shape)
        .background(Brush.verticalGradient(listOf(clay.top, clay.bottom)))
        .innerShadow(shape, Shadow(radius = depth + 1.dp, color = clay.light, offset = DpOffset(depth, depth)))
        .innerShadow(shape, Shadow(radius = depth + 1.dp, color = clay.dark, offset = DpOffset(-depth, -depth)))

/** How deep the edges of buttons and other small, pressable things are. */
val ButtonDepth = 3.dp

/** [target], its colours easing over when it changes (a choice getting picked). */
@Composable
fun animateClay(target: Clay): Clay {
    val top by animateColorAsState(target.top, label = "clay top")
    val bottom by animateColorAsState(target.bottom, label = "clay bottom")
    val light by animateColorAsState(target.light, label = "clay light")
    val dark by animateColorAsState(target.dark, label = "clay dark")
    return Clay(top, bottom, light, dark)
}

/** A ring's stroke, shaded like the rest: darker where it turns from the light. */
fun ringBrush(color: Color): Brush = Brush.linearGradient(listOf(lerp(color, Color.Black, 0.35f), color, color))

/** Behind a whole screen: the page's gradient, with a fine grain that fades in toward the bottom. */
fun Modifier.page(colors: NotColors): Modifier = drawWithCache {
    val base = Brush.verticalGradient(listOf(colors.background, colors.backgroundEnd))
    val height = size.height.coerceAtLeast(1f)
    val grain = ShaderBrush(
        ComposeShader(
            BitmapShader(if (colors.isDark) lightGrain else darkGrain, Shader.TileMode.REPEAT, Shader.TileMode.REPEAT),
            LinearGradient(0f, 0f, 0f, height, Color.Transparent.toArgb(), Color.Black.toArgb(), Shader.TileMode.CLAMP),
            PorterDuff.Mode.DST_IN,
        ),
    )
    onDrawBehind {
        drawRect(base)
        drawRect(grain)
    }
}

/** Light specks on the dark page, dark ones on the light page. Made once, then tiled. */
private val lightGrain by lazy { grain(speck = 0xFFFFFF, strength = 0.11f) }
private val darkGrain by lazy { grain(speck = 0x23263A, strength = 0.05f) }

private fun grain(speck: Int, strength: Float): Bitmap {
    val side = 256
    val random = Random(7)
    val pixels = IntArray(side * side) { ((random.nextFloat() * strength * 255).toInt() shl 24) or speck }
    return Bitmap.createBitmap(pixels, side, side, Bitmap.Config.ARGB_8888)
}
