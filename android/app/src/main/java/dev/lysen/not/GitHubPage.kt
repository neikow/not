package dev.lysen.not

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import dev.lysen.not.core.GithubSettings
import dev.lysen.not.ui.Button
import dev.lysen.not.ui.ButtonKind
import dev.lysen.not.ui.CardDialog
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.Spinner
import dev.lysen.not.ui.Text
import dev.lysen.not.ui.ToastState
import kotlinx.coroutines.launch

/** Settings → GitHub: whose issues and reviews the server brings in, and from where (ADR 0046). */
@Composable
internal fun GitHubPage(viewModel: TasksViewModel, toasts: ToastState) {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val github by viewModel.githubState.collectAsStateWithLifecycle()
    // Signing in happens in the browser: look again on coming back.
    LaunchedEffect(Unit) { lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) { viewModel.loadGithub() } }
    val connect = { viewModel.connectGithub { Links.open(context, it) } }
    val settings = github.settings

    github.problem?.let { problem ->
        Section(null) {
            Text(problem, color = Not.colors.danger)
            Button("Try again", viewModel::loadGithub, kind = ButtonKind.Secondary, enabled = !github.busy)
        }
    }
    when {
        settings == null -> if (github.problem == null) {
            Box(Modifier.fillMaxWidth().padding(top = 40.dp), contentAlignment = Alignment.Center) { Spinner() }
        }
        !settings.available -> {
            Section(null) {
                Text("Your server isn't set up for GitHub yet", style = Not.type.bodyStrong)
                Text("It needs a GitHub App of your own, which brings in issues and review requests as tasks.", color = Not.colors.inkMuted)
            }
            GuideRow("How to register the app")
        }
        settings.login == null -> Section(null) {
            Text("Issues and review requests as tasks", style = Not.type.bodyStrong)
            Text("Sign in to GitHub, so your server knows whose to bring in. This opens your browser.", color = Not.colors.inkMuted)
            Button("Connect GitHub", connect, Modifier.fillMaxWidth(), enabled = !github.busy)
        }
        else -> Connected(settings, github.busy, viewModel, toasts, connect)
    }
}

@Composable
private fun Connected(settings: GithubSettings, busy: Boolean, viewModel: TasksViewModel, toasts: ToastState, connect: () -> Unit) {
    val colors = Not.colors
    val scope = rememberCoroutineScope()
    var disconnecting by remember { mutableStateOf(false) }
    Section(null) {
        Text(settings.login.orEmpty(), style = Not.type.bodyStrong)
        if (settings.signedOut) {
            Text("GitHub no longer accepts this sign-in, so nothing comes in.", color = colors.danger)
            Button("Sign in again", connect, Modifier.fillMaxWidth(), enabled = !busy)
        } else {
            val checked = settings.checkedAt?.let { ago(it, System.currentTimeMillis()) }
            val problem = settings.problem
            Text(
                when {
                    checked == null -> "Not checked yet"
                    problem != null -> "Last try $checked: $problem"
                    else -> "Checked $checked"
                },
                color = colors.inkMuted,
            )
            Button(if (busy) "Checking…" else "Check now", viewModel::checkGithub, kind = ButtonKind.Secondary, enabled = !busy)
        }
    }
    if (settings.repos.isNotEmpty()) {
        Section("Bring in all open issues of", padded = false) {
            settings.repos.forEachIndexed { i, repo ->
                if (i > 0) RowDivider(16.dp)
                ToggleRow(repo.name, if (repo.private) "Private" else "Public", repo.allIssues) { viewModel.chooseGithubRepo(repo, it) }
            }
        }
    }
    Text(
        if (settings.repos.isEmpty()) "The app isn't installed on any repository yet."
        else "Issues assigned to you and reviews asked of you come in from all of them.",
        style = Not.type.caption,
        color = colors.inkMuted,
        modifier = Modifier.padding(horizontal = 24.dp).padding(top = 12.dp),
    )
    GuideRow("How to install the app")
    Box(Modifier.fillMaxWidth().padding(top = 16.dp), contentAlignment = Alignment.Center) {
        Button("Disconnect GitHub", { disconnecting = true }, kind = ButtonKind.Danger, enabled = !busy)
    }
    // Can't be undone: the tasks stop following their issues.
    if (disconnecting) {
        CardDialog(
            title = "Disconnect GitHub?",
            onDismiss = { disconnecting = false },
            buttons = {
                Button("Cancel", { disconnecting = false }, kind = ButtonKind.Quiet)
                Button("Disconnect", {
                    disconnecting = false
                    viewModel.disconnectGithub { confirmed ->
                        scope.launch {
                            toasts.show(if (confirmed) "GitHub disconnected" else "Disconnected here, but GitHub didn't confirm. Revoke the app in GitHub's settings.")
                        }
                    }
                }, kind = ButtonKind.Danger)
            },
        ) { Text("For all your devices. Its tasks stay, as normal ones.", color = colors.inkMuted) }
    }
}

@Composable
private fun GuideRow(title: String) {
    val context = LocalContext.current
    Section(null, padded = false) {
        SettingRow(title, R.drawable.ic_info, end = RowEnd.Web) { Links.open(context, Links.GITHUB_GUIDE) }
    }
}
