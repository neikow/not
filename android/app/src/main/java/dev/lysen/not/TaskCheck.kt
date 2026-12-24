package dev.lysen.not

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.lysen.not.core.TaskItem
import dev.lysen.not.ui.CheckMark
import dev.lysen.not.ui.Icon
import dev.lysen.not.ui.Menu
import dev.lysen.not.ui.MenuItem
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.RoundCheck
import dev.lysen.not.ui.Text
import dev.lysen.not.ui.pressable

/**
 * A task's check. One that follows a GitHub issue can't be ticked here (ADR 0039): it shows GitHub's
 * mark until the issue closes, and tapping it says so, with the way there and the way out.
 */
@Composable
fun TaskCheck(
    task: TaskItem,
    viewModel: TasksViewModel,
    size: Dp = 24.dp,
    ring: Color? = null,
    label: String = checkLabel(task),
    onToggle: () -> Unit = { viewModel.toggle(task) },
) {
    val done = task.completedAt != null
    val link = task.link
    if (link == null) {
        RoundCheck(done, onToggle, size = size, contentDescription = label, ring = ring)
        return
    }
    val context = LocalContext.current
    val says = linkSays(done)
    var open by remember { mutableStateOf(false) }
    Box {
        Box(
            Modifier
                .size(44.dp)
                .pressable({ open = true }, pressedScale = 0.88f, onClickLabel = "Options")
                .semantics { contentDescription = "$says: $label" },
            contentAlignment = Alignment.Center,
        ) {
            if (done) CheckMark(true, size) else Icon(R.drawable.ic_github, null, tint = ring ?: Not.colors.inkMuted, size = size)
        }
        Menu(open, onDismiss = { open = false }) {
            Text(says, style = Not.type.label, color = Not.colors.inkMuted, modifier = Modifier.padding(horizontal = 18.dp, vertical = 8.dp))
            MenuItem(link.name, icon = R.drawable.ic_open_in_new, onClick = {
                open = false
                Links.open(context, link.url)
            })
            MenuItem("Unlink", icon = R.drawable.ic_close, onClick = {
                open = false
                viewModel.unlink(task)
            })
        }
    }
}

/** Who completes a linked task, or did. */
fun linkSays(done: Boolean): String = if (done) "Closed on GitHub" else "Closes on GitHub"
