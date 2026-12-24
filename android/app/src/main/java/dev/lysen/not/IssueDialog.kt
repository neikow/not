package dev.lysen.not

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.lysen.not.core.GithubRepo
import dev.lysen.not.core.GithubStatus
import dev.lysen.not.core.NotException
import dev.lysen.not.core.TaskItem
import dev.lysen.not.ui.Button
import dev.lysen.not.ui.ButtonKind
import dev.lysen.not.ui.CardDialog
import dev.lysen.not.ui.MenuItem
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.Spinner
import dev.lysen.not.ui.Text
import dev.lysen.not.ui.clay

/** An issue is open, and doesn't repeat; the core refuses the others. */
fun canBecomeIssue(task: TaskItem): Boolean = task.link == null && task.repeat == null && task.completedAt == null

/** Opens a GitHub issue from a task: where, and what will be published (ADR 0045). */
@Composable
fun IssueDialog(taskId: String, viewModel: TasksViewModel, onDismiss: () -> Unit) {
    val draft = remember(taskId) { viewModel.issueDraft(taskId) } ?: return onDismiss()
    var github by remember { mutableStateOf<GithubStatus?>(null) }
    var repo by remember { mutableStateOf<GithubRepo?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var sending by remember { mutableStateOf(false) }
    LaunchedEffect(taskId) {
        viewModel.github().onSuccess { github = it }.onFailure { problem = (it as NotException).userMessage }
    }
    CardDialog(
        title = "Create GitHub issue",
        onDismiss = onDismiss,
        buttons = {
            Button("Cancel", onDismiss, kind = ButtonKind.Quiet)
            Button("Create", {
                val target = repo ?: return@Button
                sending = true
                problem = null
                viewModel.openIssue(taskId, target.id, draft) {
                    sending = false
                    problem = it
                    if (it == null) onDismiss()
                }
            }, enabled = repo != null && !sending)
        },
    ) {
        val muted = Not.colors.inkMuted
        val status = github
        when {
            status == null -> if (problem == null) Spinner(Modifier.padding(vertical = 12.dp))
            status.account == null -> Text("GitHub isn't connected. Connect it on your server's web page, under GitHub.", color = muted)
            status.repos.isEmpty() -> Text("The app isn't installed on any repository yet. Install it on GitHub first.", color = muted)
            else -> {
                Column(Modifier.heightIn(max = 180.dp).verticalScroll(rememberScrollState())) {
                    status.repos.forEach { r ->
                        MenuItem("${r.name} · ${if (r.private) "Private" else "Public"}", { repo = r }, checked = r == repo, enabled = !sending)
                    }
                }
                Column(
                    Modifier
                        .fillMaxWidth()
                        .clay(Not.colors.clay.well, RoundedCornerShape(20.dp))
                        .heightIn(max = 220.dp)
                        .verticalScroll(rememberScrollState())
                        .padding(16.dp),
                ) {
                    Text(draft.title, style = Not.type.label)
                    if (draft.body.isNotEmpty()) Text(draft.body, style = Not.type.body, color = muted, modifier = Modifier.padding(top = 6.dp))
                }
                Text(
                    when (repo?.private) {
                        null -> "Published under your name and assigned to you."
                        true -> "Those with access to the repository can read this."
                        false -> "The repository is public: everyone can read this."
                    },
                    style = Not.type.caption,
                    color = muted,
                )
                if (draft.pictures > 0u) Text(if (draft.pictures == 1u) "The picture in the note is left out." else "The pictures in the note are left out.", style = Not.type.caption, color = muted)
            }
        }
        problem?.let { Text(it, color = Not.colors.danger) }
    }
}
