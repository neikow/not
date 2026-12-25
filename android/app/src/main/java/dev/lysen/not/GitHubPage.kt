package dev.lysen.not

import androidx.compose.animation.Crossfade
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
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
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import dev.lysen.not.core.GithubSettings
import dev.lysen.not.core.GithubTokenInfo
import dev.lysen.not.ui.Button
import dev.lysen.not.ui.ButtonDepth
import dev.lysen.not.ui.ButtonKind
import dev.lysen.not.ui.CardDialog
import dev.lysen.not.ui.Field
import dev.lysen.not.ui.Icon
import dev.lysen.not.ui.Not
import dev.lysen.not.ui.Spinner
import dev.lysen.not.ui.Text
import dev.lysen.not.ui.ToastState
import dev.lysen.not.ui.animateClay
import dev.lysen.not.ui.clay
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
                Hero {
                    GitHubDisc()
                    Text("Your server isn't set up for GitHub", style = Not.type.title, textAlign = TextAlign.Center)
                }
            }
            GuideRow("How to set it up", R.drawable.ic_info)
        }
        settings.login == null -> Section(null) {
            Hero {
                GitHubDisc()
                Text("Issues and reviews as tasks", style = Not.type.title, textAlign = TextAlign.Center)
            }
            Button("Connect GitHub", connect, Modifier.fillMaxWidth(), enabled = !github.busy)
        }
        else -> Connected(settings, github, viewModel, toasts, connect)
    }
}

@Composable
private fun Connected(settings: GithubSettings, github: TasksViewModel.GithubState, viewModel: TasksViewModel, toasts: ToastState, connect: () -> Unit) {
    val colors = Not.colors
    val scope = rememberCoroutineScope()
    var disconnecting by remember { mutableStateOf(false) }
    val now = rememberNow()
    Section(null) {
        Hero {
            GitHubDisc(problem = settings.signedOut || settings.problem != null, checking = github.checking)
            Text(settings.login.orEmpty(), style = Not.type.title, textAlign = TextAlign.Center)
            if (settings.signedOut) {
                Text("GitHub signed you out", color = colors.danger, textAlign = TextAlign.Center)
                Button("Sign in again", connect, enabled = !github.busy)
            } else {
                val checked = settings.checkedAt?.let { ago(it, now) }
                val said = if (github.checking) "Checking…" else if (checked == null) "Not checked yet" else if (settings.problem != null) "Last try $checked" else "Checked $checked"
                Words(said, Not.type.body, colors.inkMuted)
                settings.problem?.let { Text(it, style = Not.type.caption, color = colors.danger, textAlign = TextAlign.Center) }
                Button("Check now", viewModel::checkGithub, kind = ButtonKind.Secondary, enabled = !github.busy)
            }
        }
    }
    if (settings.repos.isNotEmpty()) {
        Section("All open issues, not just yours", padded = false) {
            settings.repos.forEachIndexed { i, repo ->
                if (i > 0) RowDivider(16.dp)
                ToggleRow(repo.name, if (repo.private) "Private" else null, repo.allIssues) { viewModel.chooseGithubRepo(repo, it) }
            }
        }
    }
    GuideRow("Add repositories", R.drawable.ic_add)
    TokenSection(settings.token, github.busy, viewModel, toasts)
    Box(Modifier.fillMaxWidth().padding(top = 16.dp), contentAlignment = Alignment.Center) {
        Button("Disconnect GitHub", { disconnecting = true }, kind = ButtonKind.Danger, enabled = !github.busy)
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

/** A token for private repositories where the app can't be installed (ADR 0049). */
@Composable
private fun TokenSection(token: GithubTokenInfo?, busy: Boolean, viewModel: TasksViewModel, toasts: ToastState) {
    val colors = Not.colors
    val scope = rememberCoroutineScope()
    var giving by remember { mutableStateOf(false) }
    Section("Private repositories without the app") {
        when {
            token == null -> Text("Where you can't install it, such as in an organization, a token brings in your issues and reviews.", color = colors.inkMuted)
            token.refused -> Text("GitHub no longer accepts your token: it expired or was deleted. Nothing comes in from there until you replace it.", color = colors.danger)
            token.classic -> Text("Classic token. It can read and change everything in every repository you can access, code included.", color = colors.inkMuted)
            else -> Text("Fine-grained token. It reaches only the repositories you picked for it at GitHub, and the public ones.", color = colors.inkMuted)
        }
        token?.problem?.let { Text("Last try: $it", style = Not.type.caption, color = colors.danger) }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button(if (token == null) "Add a token" else "Replace", { giving = true }, kind = ButtonKind.Secondary, enabled = !busy)
            if (token != null) {
                Button("Remove", {
                    viewModel.removeGithubToken {
                        scope.launch { toasts.show("Token removed here. Delete it at GitHub too.") }
                    }
                }, kind = ButtonKind.Danger, enabled = !busy)
            }
        }
    }
    if (giving) TokenDialog(busy, viewModel) { giving = false }
}

@Composable
private fun TokenDialog(busy: Boolean, viewModel: TasksViewModel, onClose: () -> Unit) {
    val context = LocalContext.current
    val colors = Not.colors
    // Not saveable: it would be written to the phone.
    var typed by remember { mutableStateOf("") }
    var problem by remember { mutableStateOf<String?>(null) }
    val add = {
        problem = null
        viewModel.setGithubToken(typed) { why -> if (why == null) onClose() else problem = why }
    }
    CardDialog(
        title = "GitHub token",
        onDismiss = onClose,
        buttons = {
            Button("Cancel", onClose, kind = ButtonKind.Quiet)
            Button("Save", add, enabled = typed.isNotBlank() && !busy)
        },
    ) {
        Text("Best is a fine-grained one: it only reads issues and pull requests, in the repositories you pick, of one owner.", color = colors.inkMuted)
        Button("Make one at GitHub", { Links.open(context, Links.GITHUB_TOKEN) }, kind = ButtonKind.Secondary)
        Text("If the organization doesn't allow those, a classic one with the repo scope works, but it can also change code.", style = Not.type.caption, color = colors.inkMuted)
        Field(typed, { typed = it }, "github_pat_…", Modifier.fillMaxWidth(), filled = true, hidden = true, keyboard = TokenKeyboard, onDone = { if (typed.isNotBlank() && !busy) add() })
        problem?.let { Text(it, style = Not.type.caption, color = colors.danger) }
        Text("It's kept on your server, not on this phone.", style = Not.type.caption, color = colors.inkMuted)
    }
}

private val TokenKeyboard = KeyboardOptions(KeyboardCapitalization.None, autoCorrectEnabled = false, keyboardType = KeyboardType.Password)

/** GitHub's mark on a disc, as Sync has one; red when nothing comes in. */
@Composable
private fun GitHubDisc(problem: Boolean = false, checking: Boolean = false) {
    val colors = Not.colors
    val tint = if (problem) colors.danger else colors.accentInk
    Box(Modifier.size(72.dp).clay(animateClay(if (problem) colors.clay.danger else colors.clay.soft), CircleShape, ButtonDepth), contentAlignment = Alignment.Center) {
        Crossfade(checking, label = "checking") {
            if (it) TurningSync(tint, 36.dp) else Icon(R.drawable.ic_github, null, tint = tint, size = 36.dp)
        }
    }
}

@Composable
private fun GuideRow(title: String, icon: Int) {
    val context = LocalContext.current
    Section(null, padded = false) {
        SettingRow(title, icon, end = RowEnd.Web) { Links.open(context, Links.GITHUB_GUIDE) }
    }
}
