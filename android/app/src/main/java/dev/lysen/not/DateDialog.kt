package dev.lysen.not

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.lysen.not.core.ParsedTask
import dev.lysen.not.ui.Button
import dev.lysen.not.ui.ButtonKind
import dev.lysen.not.ui.CardDialog
import dev.lysen.not.ui.IconButton
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.Text
import dev.lysen.not.ui.clay
import dev.lysen.not.ui.picked
import dev.lysen.not.ui.pressable
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.LocalTime
import java.time.YearMonth
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.time.format.TextStyle
import java.util.Locale

/**
 * A date to set, opening on the one there is: [chips] for the usual ones (saved at once), a month
 * to tap a day in, a time when [timed], or words. What was touched last counts, and the line at the
 * top ([says]) spells out what Save will set. Words arrive in [onWords], a tapped day in [onPick].
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun DateDialog(
    title: String,
    placeholder: String,
    chips: List<Pair<String, String>>,
    day: LocalDate?,
    time: UInt?,
    timed: Boolean,
    says: (day: LocalDate?, time: UInt?, typed: ParsedTask?) -> String,
    canClear: Boolean,
    onWords: (words: String, dismissed: List<String>) -> Unit,
    onPick: (LocalDate, UInt?) -> Unit,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val colors = Not.colors
    val draft = rememberTaskDraft()
    var pickedDay by remember { mutableStateOf(day) }
    var pickedTime by remember { mutableStateOf(time) }
    // Save was tapped on words with no date in them.
    var unread by remember { mutableStateOf("") }

    val typed = draft.parsed
    val shownDay = if (typed != null) (typed.start ?: typed.deadline.takeIf { !timed })?.let(LocalDate::parse) else pickedDay
    val shownTime = if (typed != null) typed.time else pickedTime
    val readable = typed != null && (shownDay != null || (timed && (typed.someday || typed.deadline != null)))

    fun pick(newDay: LocalDate, newTime: UInt?) {
        pickedDay = newDay
        pickedTime = newTime
        draft.clear()
    }
    fun words(text: String) {
        onWords(text, emptyList())
        onDismiss()
    }
    fun save() {
        if (!draft.isBlank && !readable) {
            unread = draft.text
            return
        }
        val chosen = pickedDay
        when {
            !draft.isBlank -> onWords(draft.text, draft.dismissed)
            chosen != null && (chosen != day || pickedTime != time) -> onPick(chosen, pickedTime)
        }
        onDismiss()
    }

    CardDialog(
        title = title,
        onDismiss = onDismiss,
        buttons = {
            if (canClear) Button("Clear", { words("") }, kind = ButtonKind.Quiet)
            Button("Cancel", onDismiss, kind = ButtonKind.Quiet)
            Button("Save", ::save)
        },
    ) {
        val nothingRead = unread.isNotEmpty() && unread == draft.text
        Text(
            if (nothingRead) "No date in “$unread”" else says(shownDay, shownTime, typed),
            style = Not.type.bodyStrong,
            color = if (nothingRead) colors.danger else colors.accentInk,
            maxLines = 1,
            modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
        )
        // Scrolls when the keyboard or large text leaves too little room; the buttons stay in view.
        Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                for ((label, text) in chips) Chip(if (text == "someday") R.drawable.ic_someday else R.drawable.ic_calendar, label, onClick = { words(text) })
            }
            MonthPicker(shownDay, onPick = { pick(it, shownTime) }, modifier = Modifier.padding(top = 8.dp))
            if (timed) {
                Row(Modifier.padding(top = 4.dp)) {
                    val at = shownTime
                    Chip(
                        R.drawable.ic_schedule,
                        at?.let(::clockLabel) ?: "Add a time",
                        quiet = at == null,
                        onClick = {
                            val from = at?.toInt() ?: ((LocalTime.now().hour + 1) % 24 * 60)
                            android.app.TimePickerDialog(
                                context,
                                // A time alone is for today.
                                { _, h, m -> pick(shownDay ?: LocalDate.now(), (h * 60 + m).toUInt()) },
                                from / 60, from % 60, true,
                            ).show()
                        },
                        onRemove = if (at != null && shownDay != null) ({ pick(shownDay, null) }) else null,
                        removeLabel = "Remove the time",
                    )
                }
            }
        }
        // Outside what scrolls, to stay in sight above the keyboard.
        TaskDraftField(
            draft,
            placeholder,
            onSubmit = ::save,
            modifier = Modifier
                .fillMaxWidth()
                .clay(colors.clay.well, RoundedCornerShape(16.dp))
                .padding(horizontal = 16.dp, vertical = 8.dp),
        )
        if (timed) TokenChips(draft)
    }
}

/** The days of [month] in weeks from Monday, always six rows so the page doesn't jump between months. */
internal fun monthDays(month: YearMonth): List<LocalDate> {
    val first = month.atDay(1)
    val start = first.minusDays(first.dayOfWeek.ordinal.toLong())
    return (0L until 42L).map(start::plusDays)
}

/** One month to tap a day in, opening on [day]'s (or this one) and following it. */
@Composable
internal fun MonthPicker(day: LocalDate?, onPick: (LocalDate) -> Unit, modifier: Modifier = Modifier) {
    val colors = Not.colors
    val today = LocalDate.now()
    var month by remember { mutableStateOf(YearMonth.from(day ?: today)) }
    LaunchedEffect(day) { if (day != null) month = YearMonth.from(day) }
    val locale = Locale.getDefault()
    Column(modifier.fillMaxWidth()) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                month.format(DateTimeFormatter.ofPattern("LLLL yyyy", locale)).replaceFirstChar(Char::uppercase),
                style = Not.type.label,
                modifier = Modifier.weight(1f).padding(start = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
            )
            IconButton(R.drawable.ic_expand_more, "Previous month", { month = month.minusMonths(1) }, Modifier.rotate(90f), tint = colors.inkMuted)
            IconButton(R.drawable.ic_expand_more, "Next month", { month = month.plusMonths(1) }, Modifier.rotate(-90f), tint = colors.inkMuted)
        }
        // Each day says its own weekday to screen readers.
        Row(Modifier.fillMaxWidth().clearAndSetSemantics {}) {
            DayOfWeek.entries.forEach {
                Text(it.getDisplayName(TextStyle.NARROW, locale), style = Not.type.caption, color = colors.inkFaint, textAlign = TextAlign.Center, modifier = Modifier.weight(1f))
            }
        }
        val full = DateTimeFormatter.ofLocalizedDate(FormatStyle.FULL)
        monthDays(month).chunked(7).forEach { week ->
            Row(Modifier.fillMaxWidth()) {
                week.forEach { date ->
                    val on = date == day
                    val inMonth = YearMonth.from(date) == month
                    Box(
                        Modifier
                            .weight(1f)
                            .height(40.dp)
                            .pressable({ onPick(date) }, role = Role.RadioButton, pressedScale = 0.88f)
                            .picked(on)
                            .semantics { contentDescription = if (date == today) "Today, ${date.format(full)}" else date.format(full) },
                        contentAlignment = Alignment.Center,
                    ) {
                        Box(Modifier.size(36.dp).then(if (on) Modifier.clay(colors.clay.accent, CircleShape, 2.dp) else Modifier), contentAlignment = Alignment.Center) {
                            Text(
                                date.dayOfMonth.toString(),
                                style = if (on || date == today) Not.type.bodyStrong else Not.type.body,
                                color = when {
                                    on -> colors.onAccent
                                    date == today -> colors.accentInk
                                    inMonth && !date.isBefore(today) -> colors.ink
                                    else -> colors.inkFaint
                                },
                                modifier = Modifier.clearAndSetSemantics {},
                            )
                        }
                    }
                }
            }
        }
    }
}
