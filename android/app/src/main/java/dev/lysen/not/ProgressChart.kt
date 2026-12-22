package dev.lysen.not

import dev.lysen.not.ui.animateClay
import dev.lysen.not.ui.clay
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.semantics.selected
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import dev.lysen.not.core.ExerciseLog
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.Text
import dev.lysen.not.ui.pressable
import java.time.LocalDate
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor

/** What the progress chart plots, one at a time (never two scales on one axis). */
enum class ProgressMetric(val label: String, val unit: String) {
    Top("Top set", "kg"),
    OneRm("Est. 1RM", "kg"),
    Volume("Volume", "kg"),
    Distance("Distance", "km"),
    ;

    fun of(log: ExerciseLog): Double? = when (this) {
        Top -> log.topWeight
        // Epley over working sets: weight × (1 + reps / 30), best of the session.
        OneRm -> log.lines.filter { it.parsed && !it.warmup && it.weight != null }
            .flatMap { line -> line.reps.map { reps -> line.weight!! * (1 + reps.toDouble() / 30) } }
            .maxOrNull()
        Volume -> log.volume.takeIf { it > 0 }
        Distance -> log.distance.takeIf { it > 0 }?.div(1000)
    }
}

/** A session on the chart. */
private data class Point(val log: ExerciseLog, val day: LocalDate, val value: Double)

/**
 * An exercise's sessions over time. The tiles say how the latest one went, and pick what the line
 * under them follows. Tap or drag across it to read an earlier session. Cardio charts distance.
 */
@Composable
fun ProgressChart(logs: List<ExerciseLog>, today: LocalDate, modifier: Modifier = Modifier) {
    val colors = Not.colors
    val cardio = logs.all { it.topWeight == null } && logs.any { it.distance > 0 }
    val metrics = (if (cardio) listOf(ProgressMetric.Distance) else listOf(ProgressMetric.Top, ProgressMetric.OneRm, ProgressMetric.Volume))
        .filter { m -> logs.any { m.of(it) != null } }
    // Bodyweight only: nothing to weigh or chart.
    if (metrics.isEmpty()) return
    var picked by rememberSaveable { mutableStateOf(metrics.first()) }
    val metric = picked.takeIf { it in metrics } ?: metrics.first()
    // Oldest first, only sessions with a value for this metric.
    val points = remember(logs, metric) {
        logs.reversed().mapNotNull { log ->
            val day = runCatching { LocalDate.parse(log.date) }.getOrNull() ?: return@mapNotNull null
            metric.of(log)?.let { Point(log, day, it) }
        }
    }
    // By session, so switching what's charted stays on it.
    var selectedId by remember(logs) { mutableStateOf<String?>(null) }
    val selected = points.indexOfFirst { it.log.workoutId == selectedId }.takeIf { it >= 0 }

    Column(modifier, verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            metrics.forEach { m ->
                val value = selected?.let { m.of(points[it].log) } ?: logs.firstNotNullOfOrNull { m.of(it) }
                MetricTile(m, value, m == metric, Modifier.weight(1f)) { picked = m }
            }
        }
        Column(
            Modifier.fillMaxWidth().clay(colors.clay.well, RoundedCornerShape(20.dp)).padding(horizontal = 14.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (points.size < 2) {
                Text("Log this exercise twice to see a trend.", style = Not.type.caption, color = colors.inkMuted)
                return@Column
            }
            val shown = points[selected ?: points.lastIndex]
            val delta = shown.value - points.first().value
            Row {
                Text(dayLabel(shown.log.date, today), style = Not.type.caption, color = colors.inkMuted, modifier = Modifier.weight(1f))
                // The first has nothing to compare with.
                if (shown != points.first()) {
                    Text(
                        if (abs(delta) < 0.05) "Same as ${dayLabel(points.first().log.date, today)}"
                        else "${if (delta > 0) "+" else "−"}${formatWeight(round1(abs(delta)))} ${metric.unit} since ${dayLabel(points.first().log.date, today)}",
                        style = Not.type.caption,
                        color = if (delta >= 0.05) colors.accentInk else colors.inkMuted,
                    )
                }
            }
            Plot(points.map { it.day to it.value }, selected, onSelect = { i -> selectedId = i?.let { points[it].log.workoutId } }, metric = metric)
        }
    }
}

@Composable
private fun Plot(points: List<Pair<LocalDate, Double>>, selected: Int?, onSelect: (Int?) -> Unit, metric: ProgressMetric) {
    val colors = Not.colors
    val measurer = rememberTextMeasurer()
    val axisStyle = Not.type.caption.copy(color = colors.inkFaint)
    val days = points.map { it.first.toEpochDay().toDouble() }
    val values = points.map { it.second }
    // Round the y range out to "nice" steps so gridlines land on readable numbers.
    val (lo, hi, step) = niceRange(values.min(), values.max())
    val description = "${metric.label} from ${formatWeight(round1(values.first()))} to ${formatWeight(round1(values.last()))} ${metric.unit} over ${points.size} sessions"

    // Plot area insets: room for y labels on the left and dates below.
    val left = 34.dp
    val bottom = 22.dp
    val top = 8.dp
    val right = 8.dp

    fun nearest(x: Float, width: Float, leftPx: Float, rightPx: Float): Int {
        val span = (days.last() - days.first()).takeIf { it > 0 } ?: 1.0
        val day = days.first() + ((x - leftPx) / (width - leftPx - rightPx)).coerceIn(0f, 1f) * span
        return days.indices.minBy { abs(days[it] - day) }
    }

    Canvas(
        Modifier
            .fillMaxWidth()
            .height(168.dp)
            .semantics { contentDescription = description }
            .pointerInput(points) {
                detectTapGestures { onSelect(nearest(it.x, size.width.toFloat(), left.toPx(), right.toPx()).takeIf { i -> i != selected }) }
            }
            .pointerInput(points) {
                // Sideways only: up and down scrolls the sheet.
                detectHorizontalDragGestures { change, _ ->
                    onSelect(nearest(change.position.x, size.width.toFloat(), left.toPx(), right.toPx()))
                }
            },
    ) {
        val l = left.toPx()
        val r = size.width - right.toPx()
        val t = top.toPx()
        val b = size.height - bottom.toPx()
        val span = (days.last() - days.first()).takeIf { it > 0 } ?: 1.0
        fun x(i: Int) = (l + (days[i] - days.first()) / span * (r - l)).toFloat()
        fun y(v: Double) = (b - (v - lo) / (hi - lo) * (b - t)).toFloat()

        // Recessive grid with values on the left.
        var g = lo
        while (g <= hi + step / 2) {
            val gy = y(g)
            drawLine(colors.line, Offset(l, gy), Offset(r, gy), strokeWidth = 1.dp.toPx())
            val text = measurer.measure(formatWeight(round1(g)), axisStyle)
            drawText(text, topLeft = Offset(l - text.size.width - 8.dp.toPx(), gy - text.size.height / 2))
            g += step
        }
        // First and last dates under the ends.
        val firstDate = measurer.measure(shortDate(points.first().first), axisStyle)
        val lastDate = measurer.measure(shortDate(points.last().first), axisStyle)
        drawText(firstDate, topLeft = Offset(l, b + 6.dp.toPx()))
        drawText(lastDate, topLeft = Offset(r - lastDate.size.width, b + 6.dp.toPx()))

        selected?.let { i ->
            drawLine(
                colors.inkFaint,
                Offset(x(i), t),
                Offset(x(i), b),
                strokeWidth = 1.dp.toPx(),
                pathEffect = PathEffect.dashPathEffect(floatArrayOf(4.dp.toPx(), 4.dp.toPx())),
            )
        }

        val path = Path().apply {
            points.indices.forEach { i -> if (i == 0) moveTo(x(i), y(values[i])) else lineTo(x(i), y(values[i])) }
        }
        // A glow under the line, gone by the bottom.
        val area = Path().apply {
            addPath(path)
            lineTo(x(points.lastIndex), b)
            lineTo(x(0), b)
            close()
        }
        drawPath(area, Brush.verticalGradient(listOf(colors.accent.copy(alpha = 0.28f), colors.accent.copy(alpha = 0f)), startY = t, endY = b))
        drawPath(path, colors.accentInk, style = Stroke(3.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round))
        // Markers ringed in the card's own colour so they read over the line; the picked one bigger.
        points.indices.forEach { i ->
            val c = Offset(x(i), y(values[i]))
            val radius = if (i == selected) 7.dp.toPx() else 4.5.dp.toPx()
            drawCircle(colors.clay.well.top, radius + 2.5.dp.toPx(), c)
            drawCircle(colors.accentInk, radius, c)
        }
    }
}

/** A metric and its value; the picked one is what the chart follows. */
@Composable
private fun MetricTile(metric: ProgressMetric, value: Double?, picked: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val colors = Not.colors
    Column(
        modifier
            .pressable(onClick, pressedScale = 0.96f)
            .clay(animateClay(if (picked) colors.clay.soft else colors.clay.raised), RoundedCornerShape(18.dp), 2.dp)
            .semantics { selected = picked }
            .padding(horizontal = 14.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        Text(metric.label, style = Not.type.caption, color = if (picked) colors.accentInk else colors.inkMuted, maxLines = 1)
        Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            val number = value?.let { formatWeight(if (it >= 1000) Math.round(it).toDouble() else round1(it)) } ?: "–"
            Text(number, style = Not.type.heading, color = colors.ink, maxLines = 1, modifier = Modifier.alignByBaseline())
            if (value != null) Text(metric.unit, style = Not.type.caption, color = colors.inkMuted, maxLines = 1, modifier = Modifier.alignByBaseline())
        }
    }
}

/** Lower bound, upper bound and gridline step for [min]..[max], on 1, 2, 2.5 or 5 × 10ⁿ. */
private fun niceRange(min: Double, max: Double): Triple<Double, Double, Double> {
    val raw = ((max - min).takeIf { it > 0 } ?: (abs(max).takeIf { it > 0 } ?: 1.0)) / 3
    val magnitude = Math.pow(10.0, floor(Math.log10(raw)))
    val step = listOf(1.0, 2.0, 2.5, 5.0, 10.0).map { it * magnitude }.first { it >= raw }
    val lo = floor(min / step) * step
    var hi = ceil(max / step) * step
    if (hi == lo) hi = lo + step
    return Triple(lo, hi, step)
}

private fun round1(v: Double) = Math.round(v * 10) / 10.0

private fun shortDate(d: LocalDate): String =
    "${d.dayOfMonth} ${d.month.getDisplayName(java.time.format.TextStyle.SHORT, java.util.Locale.getDefault())}" +
        if (d.year != LocalDate.now().year) " ${d.year}" else ""
