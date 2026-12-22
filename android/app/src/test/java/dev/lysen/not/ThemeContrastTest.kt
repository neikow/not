package dev.lysen.not

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import dev.lysen.not.ui.LightColors
import org.junit.Assert.assertTrue
import org.junit.Test

/** The light theme stays readable (WCAG AA) on everything text sits on. */
class ThemeContrastTest {
    private fun contrast(a: Color, b: Color): Float {
        val (dark, light) = listOf(a.luminance(), b.luminance()).sorted()
        return (light + 0.05f) / (dark + 0.05f)
    }

    private fun check(atLeast: Float, colors: Map<String, Color>) = with(LightColors) {
        val behind = mapOf("top" to background, "bottom" to backgroundEnd, "card" to surface, "raised" to clay.raised.top, "well" to clay.well.top)
        for ((name, color) in colors) for ((place, back) in behind) {
            val ratio = contrast(color, back)
            assertTrue("$name on $place is $ratio, under $atLeast", ratio >= atLeast)
        }
    }

    @Test
    fun textReads() = with(LightColors) {
        check(4.5f, mapOf("ink" to ink, "inkMuted" to inkMuted, "inkFaint" to inkFaint, "accentInk" to accentInk, "danger" to danger, "streak" to streak))
    }

    @Test
    fun ringsAndIconsShow() = with(LightColors) {
        check(3f, mapOf("amber" to amber, "blue" to blue))
    }
}
