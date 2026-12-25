package dev.lysen.not.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.text.selection.LocalTextSelectionColors
import androidx.compose.foundation.text.selection.TextSelectionColors
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import dev.lysen.not.R

/** The app's own palette: brand mint on slate blue, from the app icon. */
@Immutable
data class NotColors(
    /** Behind everything; screens ease from it at the top to [backgroundEnd] (see [page]). */
    val background: Color,
    val backgroundEnd: Color,
    /** The flat stand-in for [ClayColors.card], where clay can't be drawn (widgets, charts). */
    val surface: Color,
    /** Flat fills a step below the surface: code, highlights. */
    val sunken: Color,
    /** The unfilled part of rings, bars and dots. */
    val track: Color,
    val ink: Color,
    val inkMuted: Color,
    val inkFaint: Color,
    val line: Color,
    /** Mint, for fills: checks, primary buttons, the selected tab. */
    val accent: Color,
    /** Text and icons on [accent]. */
    val onAccent: Color,
    /** Accent for text and icons on [background] (mint itself is too light on white). */
    val accentInk: Color,
    /** A wash of the accent, behind selected or highlighted things. */
    val accentSoft: Color,
    val danger: Color,
    val dangerSoft: Color,
    /** A streak's flame and count. */
    val streak: Color,
    /** Medium priority, and an allowance running low. */
    val amber: Color,
    /** Low priority. */
    val blue: Color,
    /** Toasts: inverted against the theme. */
    val toast: Color,
    val onToast: Color,
    /** Dims what's behind a sheet or dialog. */
    val scrim: Color,
    val clay: ClayColors,
    val isDark: Boolean,
)

private val Slate = Color(0xFF23263A)
private val Mint = Color(0xFF8BE9A8)
private val MintClay = Clay(Mint, Mint, light = Color(0xCCD6F5E0), dark = Color(0x9924BC52))

val LightColors = NotColors(
    background = Color(0xFFF7F8FA),
    backgroundEnd = Color(0xFFE4E8F5),
    surface = Color(0xFFFFFFFF),
    sunken = Color(0xFFEAEDF5),
    track = Color(0xFFDDE1EE),
    ink = Slate,
    inkMuted = Color(0xFF4F5476),
    inkFaint = Color(0xFF60658A),
    line = Color(0xFFDFE3EF),
    accent = Mint,
    onAccent = Color(0xFF16231B),
    accentInk = Color(0xFF127040),
    accentSoft = Color(0xFFDDF5E5),
    danger = Color(0xFFBF2730),
    dangerSoft = Color(0xFFFBE4E6),
    streak = Color(0xFFA84A00),
    amber = Color(0xFFB06C00),
    blue = Color(0xFF3F73DB),
    toast = Slate,
    onToast = Color(0xFFF2F3F7),
    scrim = Color(0x6623263A),
    clay = ClayColors(
        card = Clay(Color(0xFFFFFFFF), Color(0xFFF7F8FD), light = Color(0xFFFFFFFF), dark = Color(0xB3C6CCE2)),
        floating = Clay(Color(0xFFFFFFFF), Color(0xFFF1F3FB), light = Color(0xFFFFFFFF), dark = Color(0xCCBFC6DE)),
        menu = Clay(Color(0xFFFFFFFF), Color(0xFFF9FAFE), light = Color(0xFFFFFFFF), dark = Color(0xB3C6CCE2)),
        raised = Clay(Color(0xFFE9ECF6), Color(0xFFE9ECF6), light = Color(0xE6FFFFFF), dark = Color(0xCCB4BBD6)),
        accent = MintClay,
        soft = Clay(Color(0xFFDDF5E5), Color(0xFFDDF5E5), light = Color(0xE6FFFFFF), dark = Color(0xCC9ED9B3)),
        danger = Clay(Color(0xFFFBE4E6), Color(0xFFFBE4E6), light = Color(0xE6FFFFFF), dark = Color(0xCCE9A9AE)),
        well = Clay(Color(0xFFEAEDF6), Color(0xFFEAEDF6), light = Color(0xB3BCC3DA), dark = Color(0xE6FFFFFF)),
        figure = Clay(Color(0xFF6B7196), Color(0xFF63688A), light = Color(0xB3A9AFCB), dark = Color(0x99363A54)),
        shadow = Color(0x3323263A),
    ),
    isDark = false,
)

val DarkColors = NotColors(
    background = Color(0xFF181A26),
    backgroundEnd = Color(0xFF2B3156),
    surface = Color(0xFF30365E),
    sunken = Color(0xFF21264A),
    track = Color(0xFF343B6B),
    ink = Color(0xFFECEEF5),
    inkMuted = Color(0xFFA9AFDB),
    inkFaint = Color(0xFF8A92C6),
    line = Color(0xFF3F4780),
    accent = Mint,
    onAccent = Color(0xFF16231B),
    accentInk = Mint,
    accentSoft = Color(0xFF1F3F46),
    danger = Color(0xFFFF6B70),
    dangerSoft = Color(0xFF3F2342),
    streak = Color(0xFFF08A24),
    amber = Color(0xFFE29A2D),
    blue = Color(0xFF5B8DEF),
    toast = Color(0xFFECEEF5),
    onToast = Slate,
    scrim = Color(0x99000000),
    clay = ClayColors(
        card = Clay(Color(0xFF343B66), Color(0xFF2B3156), light = Color(0xB35C66A9), dark = Color(0x991F2340)),
        floating = Clay(Color(0xFF343B66), Color(0xFF2B3156), light = Color(0xFF3B4174), dark = Color(0xE613162E)),
        menu = Clay(Color(0xFF414A82), Color(0xFF343B6B), light = Color(0xCC6D78C2), dark = Color(0x991F2340)),
        raised = Clay(Color(0xFF3A427A), Color(0xFF343B6B), light = Color(0xCC5C66A9), dark = Color(0x991F2340)),
        accent = MintClay,
        soft = Clay(Color(0xFF1F3F46), Color(0xFF1F3F46), light = Color(0xCC427C89), dark = Color(0x9913262A)),
        danger = Clay(Color(0xFF3F2342), Color(0xFF3F2342), light = Color(0xCC7C4982), dark = Color(0x99261528)),
        well = Clay(Color(0xFF21264A), Color(0xFF21264A), light = Color(0xCC14172E), dark = Color(0x994A5290)),
        figure = Clay(Color(0xFFECEEF5), Color(0xFFECEEF5), light = Color(0xFFFFFFFF), dark = Color(0xB3808498)),
        shadow = Color(0x99101220),
    ),
    isDark = true,
)

private fun dmSans(weight: FontWeight) =
    Font(R.font.dm_sans, weight, variationSettings = FontVariation.Settings(FontVariation.weight(weight.weight), FontVariation.Setting("opsz", 14f)))

val DmSans = FontFamily(listOf(FontWeight.Normal, FontWeight.Medium, FontWeight.SemiBold, FontWeight.Bold).map(::dmSans))

/** DM Sans throughout: heavier and tighter for titles. */
@Immutable
data class NotType(
    /** Screen titles. */
    val display: TextStyle = TextStyle(fontFamily = DmSans, fontWeight = FontWeight.Bold, fontSize = 34.sp, lineHeight = 40.sp, letterSpacing = (-0.6).sp),
    /** Sheet and dialog titles, a note's first line. */
    val title: TextStyle = TextStyle(fontFamily = DmSans, fontWeight = FontWeight.SemiBold, fontSize = 22.sp, lineHeight = 28.sp, letterSpacing = (-0.2).sp),
    /** Empty-state headlines, the collapsed top bar. */
    val heading: TextStyle = TextStyle(fontFamily = DmSans, fontWeight = FontWeight.SemiBold, fontSize = 18.sp, lineHeight = 24.sp),
    val body: TextStyle = TextStyle(fontFamily = DmSans, fontWeight = FontWeight.Normal, fontSize = 16.sp, lineHeight = 24.sp, letterSpacing = (-0.1).sp),
    /** A task's title in a list: tight, so one that wraps reads as a single block. */
    val taskTitle: TextStyle = TextStyle(fontFamily = DmSans, fontWeight = FontWeight.Normal, fontSize = 16.sp, lineHeight = 20.sp, letterSpacing = (-0.1).sp),
    val bodyStrong: TextStyle = TextStyle(fontFamily = DmSans, fontWeight = FontWeight.Medium, fontSize = 16.sp, lineHeight = 24.sp, letterSpacing = (-0.1).sp),
    /** Secondary lines: previews, schedules, counts. */
    val caption: TextStyle = TextStyle(fontFamily = DmSans, fontWeight = FontWeight.Normal, fontSize = 13.sp, lineHeight = 18.sp),
    /** Section headers and buttons. */
    val label: TextStyle = TextStyle(fontFamily = DmSans, fontWeight = FontWeight.SemiBold, fontSize = 14.sp, lineHeight = 20.sp),
    /** Tab labels, badges. */
    val tiny: TextStyle = TextStyle(fontFamily = DmSans, fontWeight = FontWeight.SemiBold, fontSize = 11.sp, lineHeight = 14.sp, letterSpacing = 0.2.sp),
)

private val LocalColors = staticCompositionLocalOf { LightColors }
private val LocalType = staticCompositionLocalOf { NotType() }

/** Access to the theme, like `Not.colors.ink`. */
object Not {
    val colors: NotColors
        @Composable @ReadOnlyComposable get() = LocalColors.current
    val type: NotType
        @Composable @ReadOnlyComposable get() = LocalType.current
}

/** Light or dark following the system. */
@Composable
fun NotDesign(dark: Boolean = isSystemInDarkTheme(), content: @Composable () -> Unit) {
    val colors = if (dark) DarkColors else LightColors
    val type = NotType()
    CompositionLocalProvider(
        LocalColors provides colors,
        LocalType provides type,
        LocalContentColor provides colors.ink,
        LocalTextStyle provides type.body,
        LocalTextSelectionColors provides TextSelectionColors(colors.accentInk, colors.accent.copy(alpha = 0.4f)),
        content = content,
    )
}
