package dev.lysen.not.widget

import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.glance.ColorFilter
import androidx.glance.GlanceModifier
import androidx.glance.Image
import androidx.glance.ImageProvider
import androidx.glance.LocalContext
import androidx.glance.action.Action
import androidx.glance.action.clickable
import androidx.glance.appwidget.action.actionStartActivity
import androidx.glance.appwidget.appWidgetBackground
import androidx.glance.appwidget.cornerRadius
import androidx.glance.background
import androidx.glance.color.ColorProvider
import androidx.glance.layout.Alignment
import androidx.glance.layout.Box
import androidx.glance.layout.Column
import androidx.glance.layout.ColumnScope
import androidx.glance.layout.Row
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxSize
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.height
import androidx.glance.layout.padding
import androidx.glance.layout.size
import androidx.glance.layout.width
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextAlign
import androidx.glance.text.TextStyle
import androidx.glance.unit.ColorProvider
import dev.lysen.not.MainActivity
import dev.lysen.not.R
import dev.lysen.not.core.TaskItem
import dev.lysen.not.linkSays
import dev.lysen.not.ui.DarkColors
import dev.lysen.not.ui.LightColors
import dev.lysen.not.ui.NotColors

/**
 * The app's palette for widgets: each color follows the system's light/dark mode, like the app
 * (widgets can't read the in-app theme, and wallpaper colors would clash with the brand).
 */
object WidgetColors {
    // Read through the widget's look: its theme can pin light or dark.
    val surface: ColorProvider @Composable get() = pick({ surface }, LocalWidgetLook.current.background.alpha)
    val ink: ColorProvider @Composable get() = pick({ ink })
    val inkMuted: ColorProvider @Composable get() = pick({ inkMuted })
    // Over the wallpaper (translucent or clear), faint text would vanish: it reads as muted.
    val inkFaint: ColorProvider
        @Composable get() = if (LocalWidgetLook.current.background == WidgetBackground.Solid) pick({ inkFaint }) else pick({ inkMuted })
    val accent: ColorProvider @Composable get() = pick({ accent })
    val onAccent: ColorProvider @Composable get() = pick({ onAccent })
    val accentInk: ColorProvider @Composable get() = pick({ accentInk })
    val accentSoft: ColorProvider @Composable get() = pick({ accentSoft })
}

/**
 * The app's clay for widgets, which can only show drawables: a [Card] for the widget itself, a
 * [Tile] on it, [Raised] and [Accent] for buttons and discs. Follows the look's theme.
 */
enum class WidgetClay(private val system: Int, private val light: Int, private val dark: Int) {
    Card(R.drawable.widget_clay_card, R.drawable.widget_clay_card_light, R.drawable.widget_clay_card_dark),
    Tile(R.drawable.widget_clay_tile, R.drawable.widget_clay_tile_light, R.drawable.widget_clay_tile_dark),
    Raised(R.drawable.widget_clay_raised, R.drawable.widget_clay_raised_light, R.drawable.widget_clay_raised_dark),
    Accent(R.drawable.widget_clay_accent, R.drawable.widget_clay_accent, R.drawable.widget_clay_accent),
    ;

    fun drawable(theme: WidgetTheme) = when (theme) {
        WidgetTheme.System -> system
        WidgetTheme.Light -> light
        WidgetTheme.Dark -> dark
    }
}

@Composable
fun GlanceModifier.clay(kind: WidgetClay): GlanceModifier = background(ImageProvider(kind.drawable(LocalWidgetLook.current.theme)))

/** The unfilled part of rings and bars: pressed into the card, which the app's own track would match on dark. */
val NotColors.widgetTrack: Color get() = if (isDark) sunken else track

/** One cell tall: room for the title row and its button, not for a list under it. */
@Composable
fun isOneRow() = LocalWidgetLook.current.header && androidx.glance.LocalSize.current.height < 100.dp

/** The widget's card: brand surface, the launcher's corner radius, room around the content. */
@Composable
fun WidgetSurface(content: @Composable ColumnScope.() -> Unit) {
    Column(
        GlanceModifier
            .fillMaxSize()
            .appWidgetBackground()
            // See-through ones stay flat: clay is solid.
            .let { if (LocalWidgetLook.current.background == WidgetBackground.Solid) it.clay(WidgetClay.Card) else it.background(WidgetColors.surface) }
            .cornerRadius(android.R.dimen.system_app_widget_background_radius)
            .padding(start = 10.wdp, end = 10.wdp, top = 8.wdp, bottom = 4.wdp),
        content = content,
    )
}

/** The + button's size, whatever the density: smaller would be hard to hit. */
val ADD_BUTTON_SIZE = 36.dp

/** The title row's height: closer when compact, but never shorter than its button, which it would clip. */
fun headerHeight(density: WidgetDensity): Dp = maxOf(48.dp * density.scale, ADD_BUTTON_SIZE)

/**
 * Title row: bold title (taps through to the app), an optional quiet [detail] after it, and an
 * optional mint + button at the end.
 */
@Composable
fun WidgetHeader(title: String, open: Action?, detail: String? = null, detailAccent: Boolean = false, add: Action? = null, addLabel: String? = null) {
    if (!LocalWidgetLook.current.header) return
    // A single cell: just the button, or the title where there's none.
    val narrow = isOneRow() && androidx.glance.LocalSize.current.width < 100.dp
    if (narrow && add != null) {
        Box(GlanceModifier.fillMaxSize(), contentAlignment = Alignment.Center) { AddButton(add, addLabel) }
        return
    }
    Row(
        GlanceModifier.fillMaxWidth().height(headerHeight(LocalWidgetLook.current.density)).padding(start = 6.dp, end = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            GlanceModifier.defaultWeight().let { if (open != null) it.clickable(open) else it },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                title,
                maxLines = 1,
                style = TextStyle(color = WidgetColors.ink, fontSize = 18.wsp, fontWeight = FontWeight.Bold),
            )
            if (detail != null) {
                Spacer(GlanceModifier.width(8.dp))
                Text(
                    detail,
                    maxLines = 1,
                    style = TextStyle(
                        color = if (detailAccent) WidgetColors.accentInk else WidgetColors.inkFaint,
                        fontSize = 14.wsp,
                        fontWeight = FontWeight.Medium,
                    ),
                )
            }
        }
        if (add != null) {
            AddButton(add, addLabel)
        }
    }
}

@Composable
private fun AddButton(add: Action, label: String?) {
    Box(
        GlanceModifier.size(ADD_BUTTON_SIZE).cornerRadius(ADD_BUTTON_SIZE / 2).clay(WidgetClay.Accent).clickable(add),
        contentAlignment = Alignment.Center,
    ) {
        Image(
            ImageProvider(R.drawable.ic_add),
            contentDescription = label,
            colorFilter = ColorFilter.tint(WidgetColors.onAccent),
            modifier = GlanceModifier.size(20.dp),
        )
    }
}

/**
 * The app's round check (or a rounded-square [box], for note checklists): a faint ring, or a mint
 * disc with a check. The 36dp around it is the tap target.
 */
@Composable
fun WidgetCheck(checked: Boolean, onClick: Action, size: Dp = 22.dp, box: Boolean = false, label: String? = null) {
    Box(GlanceModifier.size(36.dp).clickable(onClick), contentAlignment = Alignment.Center) {
        val shape = when {
            box && checked -> R.drawable.widget_box_done
            box -> R.drawable.widget_box
            checked -> R.drawable.widget_ring_done
            else -> R.drawable.widget_ring
        }
        Image(
            ImageProvider(shape),
            contentDescription = label ?: if (checked) "Done" else "Not done",
            colorFilter = if (checked) null else ColorFilter.tint(WidgetColors.inkFaint),
            modifier = GlanceModifier.size(size),
        )
        if (checked) {
            Image(
                ImageProvider(R.drawable.ic_check),
                contentDescription = null,
                colorFilter = ColorFilter.tint(WidgetColors.onAccent),
                modifier = GlanceModifier.size(size * 0.7f),
            )
        }
    }
}

/** GitHub's mark in place of the check, on a task that follows an issue: tapping opens the task in the app. */
@Composable
fun WidgetLinkedCheck(task: TaskItem, size: Dp = 22.dp) {
    val open = actionStartActivity(MainActivity.openTask(LocalContext.current, task.id))
    val done = task.completedAt != null
    if (done) return WidgetCheck(true, open, size, label = "${linkSays(true)}: ${task.title}")
    Box(GlanceModifier.size(36.dp).clickable(open), contentAlignment = Alignment.Center) {
        Image(
            ImageProvider(R.drawable.ic_github),
            contentDescription = "${linkSays(false)}: ${task.title}",
            colorFilter = ColorFilter.tint(WidgetColors.inkMuted),
            modifier = GlanceModifier.size(size),
        )
    }
}

/** Centered icon + headline + hint, like the app's empty states but small. */
@Composable
fun WidgetEmpty(icon: Int, title: String, hint: String? = null, open: Action? = null) {
    Column(
        GlanceModifier.fillMaxSize().padding(bottom = 12.dp).let { if (open != null) it.clickable(open) else it },
        verticalAlignment = Alignment.CenterVertically,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(GlanceModifier.size(40.dp).cornerRadius(20.dp).clay(WidgetClay.Raised), contentAlignment = Alignment.Center) {
            Image(
                ImageProvider(icon),
                contentDescription = null,
                colorFilter = ColorFilter.tint(WidgetColors.inkMuted),
                modifier = GlanceModifier.size(20.dp),
            )
        }
        Spacer(GlanceModifier.height(8.dp))
        Text(title, style = TextStyle(color = WidgetColors.ink, fontSize = 15.wsp, fontWeight = FontWeight.Medium, textAlign = TextAlign.Center))
        if (hint != null) {
            Text(
                hint,
                maxLines = 2,
                style = TextStyle(color = WidgetColors.inkMuted, fontSize = 13.wsp, textAlign = TextAlign.Center),
                modifier = GlanceModifier.padding(horizontal = 8.dp),
            )
        }
    }
}

/** A widget fell back to its empty state because the store failed; leave a trace for `adb logcat -s NotWidget`. */
fun logLoadFailure(widget: String, e: Exception) {
    android.util.Log.w("NotWidget", "$widget widget: load failed, showing fallback", e)
}

/** Set in the state of previews (setup and Settings), which render outside a launcher. */
val PREVIEW_KEY = androidx.datastore.preferences.core.stringPreferencesKey("preview")

/**
 * A scrolling list of rows. In previews it's a plain column of the first few: Glance lists need
 * the launcher's adapter, so they'd show up empty outside one.
 */
@Composable
fun <T> WidgetItems(items: List<T>, id: (T) -> Long, row: @Composable (T) -> Unit) {
    if (androidx.glance.currentState<androidx.datastore.preferences.core.Preferences>()[PREVIEW_KEY] != null) {
        Column(GlanceModifier.fillMaxSize()) { items.take(8).forEach { row(it) } }
    } else {
        androidx.glance.appwidget.lazy.LazyColumn(GlanceModifier.fillMaxSize()) {
            items(items.size, itemId = { id(items[it]) }) { row(items[it]) }
        }
    }
}
