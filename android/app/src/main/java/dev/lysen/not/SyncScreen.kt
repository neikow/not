package dev.lysen.not

import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.foundation.text.KeyboardOptions
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.PersistableBundle
import android.text.format.DateUtils
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import dev.lysen.not.core.Device
import dev.lysen.not.core.SyncInfo
import dev.lysen.not.core.SyncState
import dev.lysen.not.core.pairingLink
import dev.lysen.not.pairing.QrScanner
import dev.lysen.not.pairing.qrBitmap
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
import dev.lysen.not.ui.pressable
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** How long "Syncing" stays once shown, and how long a round may take before it is: most are too quick to see. */
private const val SYNCING_SHOWS_MS = 700L
private const val SYNCING_AFTER_MS = 300L

/**
 * [state] calm enough to look at: a quick round in the background isn't shown at all, a longer one
 * long enough to read. A new [asked] (sync now) always shows one.
 */
@Composable
private fun rememberCalm(state: SyncState?, asked: Int = 0): SyncState? {
    var shown by remember { mutableStateOf(state) }
    var since by remember { mutableLongStateOf(0L) }
    fun now() = android.os.SystemClock.uptimeMillis()
    LaunchedEffect(asked) {
        if (asked == 0) return@LaunchedEffect
        shown = SyncState.Syncing
        since = now()
    }
    LaunchedEffect(state, asked) {
        if (state == SyncState.Syncing) {
            delay(SYNCING_AFTER_MS)
            if (shown != SyncState.Syncing) since = now()
        } else if (shown == SyncState.Syncing) {
            delay((since + SYNCING_SHOWS_MS - now()).coerceAtLeast(0))
        }
        shown = state
    }
    return shown
}

/** A disc that says where sync stands: turning while it works, a check, or what's wrong. */
@Composable
private fun SyncBadge(state: SyncState?, paired: Boolean, size: Dp) {
    val colors = Not.colors
    val problem = state is SyncState.Offline || state == SyncState.Unauthorized
    val clay = animateClay(if (!paired) colors.clay.soft else if (problem) colors.clay.danger else if (state is SyncState.Synced) colors.clay.accent else colors.clay.soft)
    val icon = when {
        !paired -> R.drawable.ic_sync
        state is SyncState.Offline -> R.drawable.ic_cloud_off
        state == SyncState.Unauthorized -> R.drawable.ic_error
        state is SyncState.Synced -> R.drawable.ic_check
        else -> R.drawable.ic_sync
    }
    Box(Modifier.size(size).clay(clay, CircleShape, if (size > 50.dp) ButtonDepth else 1.5.dp), contentAlignment = Alignment.Center) {
        AnimatedContent(
            icon,
            transitionSpec = { (fadeIn(tween(200)) + scaleIn(tween(200), initialScale = 0.6f)) togetherWith (fadeOut(tween(120)) + scaleOut(tween(120), targetScale = 0.6f)) },
            label = "sync icon",
        ) { shown ->
            val tint = when (shown) {
                R.drawable.ic_check -> colors.onAccent
                R.drawable.ic_cloud_off, R.drawable.ic_error -> colors.danger
                else -> colors.accentInk
            }
            if (paired && shown == R.drawable.ic_sync) {
                TurningSync(tint, size * 0.5f)
            } else {
                Icon(shown, null, tint = tint, size = size * 0.5f)
            }
        }
    }
}

/** The sync icon, turning while something is on its way. */
@Composable
internal fun TurningSync(tint: Color, size: Dp) {
    val turn by rememberInfiniteTransition(label = "sync").animateFloat(0f, 360f, infiniteRepeatable(tween(1100, easing = LinearEasing)), label = "turn")
    Icon(R.drawable.ic_sync, null, tint = tint, size = size, modifier = Modifier.graphicsLayer { rotationZ = turn })
}

private fun headline(state: SyncState?): String = when (state) {
    null -> "Connecting…"
    SyncState.Syncing -> "Syncing…"
    is SyncState.Synced -> "Up to date"
    is SyncState.Offline -> "Offline"
    SyncState.Unauthorized -> "Disconnected"
}

private fun host(url: String) = url.removePrefix("https://").removePrefix("http://").trimEnd('/')

/** Sync at the top of Settings, on a card of its own: where it stands, live. */
@Composable
internal fun SyncCard(state: UiState, onClick: () -> Unit) {
    val colors = Not.colors
    val info = state.syncInfo
    val shown = rememberCalm(state.sync)
    Row(
        Modifier
            .padding(horizontal = 16.dp)
            .padding(top = 8.dp, bottom = 4.dp)
            .fillMaxWidth()
            .pressable(onClick, pressedScale = 0.98f)
            .clay(colors.clay.card, RoundedCornerShape(24.dp))
            .padding(horizontal = 16.dp, vertical = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        SyncBadge(shown, paired = info != null, size = 48.dp)
        Column(Modifier.weight(1f).padding(horizontal = 14.dp)) {
            Text("Sync", style = Not.type.heading)
            Words(if (info == null) "Not set up" else headline(shown), Not.type.caption, colors.inkMuted)
        }
        Icon(R.drawable.ic_expand_more, null, tint = colors.inkFaint, size = 20.dp, modifier = Modifier.rotate(-90f))
    }
}

/** A line that fades from one thing to say to the next. */
@Composable
internal fun Words(text: String, style: androidx.compose.ui.text.TextStyle, color: Color) {
    AnimatedContent(text, transitionSpec = { fadeIn(tween(180, delayMillis = 60)) togetherWith fadeOut(tween(90)) }, label = "words") {
        Text(it, style = style, color = color, textAlign = TextAlign.Center)
    }
}

/** Setting sync up, or once paired how it's doing and with which devices; one eases into the other. */
@Composable
internal fun SyncPage(state: UiState, viewModel: TasksViewModel, toasts: ToastState) {
    // Kept while the paired side fades out after unpairing.
    var last by remember { mutableStateOf(state.syncInfo) }
    state.syncInfo?.let { last = it }
    AnimatedContent(
        state.syncInfo != null,
        transitionSpec = { (fadeIn(tween(260, delayMillis = 80)) + scaleIn(tween(300, delayMillis = 80), initialScale = 0.97f)) togetherWith fadeOut(tween(120)) },
        label = "pairing",
    ) { paired ->
        val info = last
        Column {
            if (paired && info != null) {
                Paired(info, state, viewModel, toasts)
            } else {
                Section(null) {
                    Hero {
                        SyncBadge(null, paired = false, size = 72.dp)
                        Text("Your devices, in step", style = Not.type.title, textAlign = TextAlign.Center)
                        Text("Through a server you run.", style = Not.type.body, color = Not.colors.inkMuted, textAlign = TextAlign.Center)
                    }
                    PairForm(state, viewModel)
                }
            }
        }
    }
}

/** What a page is about, centered at its top: a disc, a title, a line, a button. */
@Composable
internal fun Hero(content: @Composable ColumnScope.() -> Unit) = Column(
    Modifier.fillMaxWidth().padding(vertical = 8.dp),
    horizontalAlignment = Alignment.CenterHorizontally,
    verticalArrangement = Arrangement.spacedBy(10.dp),
    content = content,
)

/** Scanning first; typing the code opens on demand. What went wrong shows right here. */
@Composable
internal fun PairForm(state: UiState, viewModel: TasksViewModel) {
    var url by rememberSaveable { mutableStateOf("") }
    var code by rememberSaveable { mutableStateOf("") }
    var name by rememberSaveable { mutableStateOf(viewModel.defaultDeviceName) }
    var typing by rememberSaveable { mutableStateOf(false) }
    var scanning by remember { mutableStateOf(false) }
    val colors = Not.colors

    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Button(
            if (state.pairing) "Pairing…" else "Scan QR code",
            { scanning = true },
            Modifier.fillMaxWidth(),
            enabled = !state.pairing,
        )
        AnimatedVisibility(state.pairError != null) {
            // Kept while it folds away.
            var error by remember { mutableStateOf("") }
            state.pairError?.let { error = it }
            Text(error, style = Not.type.caption, color = colors.danger, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth())
        }
        AnimatedVisibility(typing) {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Labeled("Server") { Field(url, { url = it }, "https://not.example.com", filled = true, keyboard = AddressKeyboard, modifier = Modifier.fillMaxWidth()) }
                Labeled("Code") {
                    Field(code, { code = it }, "XXXXX-XXXXX", filled = true, keyboard = CodeKeyboard, style = Not.type.body.merge(fontFamily = FontFamily.Monospace), modifier = Modifier.fillMaxWidth())
                }
                Labeled("This device's name") { Field(name, { name = it }, "This phone", filled = true, modifier = Modifier.fillMaxWidth()) }
                Button(
                    "Pair",
                    { viewModel.pair(url, code, name) },
                    Modifier.fillMaxWidth(),
                    kind = ButtonKind.Secondary,
                    enabled = !state.pairing && url.isNotBlank() && code.isNotBlank(),
                )
            }
        }
        AnimatedVisibility(!typing, Modifier.align(Alignment.CenterHorizontally)) {
            Button("Type a code instead", { typing = true }, kind = ButtonKind.Quiet)
        }
        Text(
            "Codes come from a paired device (Settings → Sync), or not-server pair on the server.",
            style = Not.type.caption,
            color = colors.inkFaint,
            textAlign = TextAlign.Center,
            modifier = Modifier.fillMaxWidth(),
        )
    }

    if (scanning) {
        QrScanner(
            onScan = {
                scanning = false
                viewModel.pairWithLink(it)
            },
            onCancel = { scanning = false },
        )
    }
}

/** A small caption above a field. */
@Composable
private fun Labeled(label: String, content: @Composable () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(label, style = Not.type.caption, color = Not.colors.inkMuted, modifier = Modifier.padding(start = 4.dp))
        content()
    }
}

@Composable
private fun Paired(info: SyncInfo, state: UiState, viewModel: TasksViewModel, toasts: ToastState) {
    val colors = Not.colors
    val app = LocalContext.current.applicationContext as NotApp
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var asked by remember { mutableIntStateOf(0) }
    val shown = rememberCalm(state.sync, asked)
    // The server no longer knows this device (removed, or its database was reset): only pairing again helps.
    val rejected = shown == SyncState.Unauthorized
    // Who's there, kept fresh while the page is open; again as soon as sync is back.
    LaunchedEffect(info.deviceId, shown is SyncState.Offline, rejected) {
        if (rejected) return@LaunchedEffect
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                viewModel.refreshDevices()
                delay(DEVICES_EVERY_MS)
            }
        }
    }
    val now by produceState(System.currentTimeMillis()) {
        while (true) {
            delay(1000)
            value = System.currentTimeMillis()
        }
    }

    Section(null) {
        Hero {
            SyncBadge(shown, paired = true, size = 72.dp)
            Words(headline(shown), Not.type.title, colors.ink)
            val synced by app.lastSynced.collectAsState()
            Text(
                when (shown) {
                    is SyncState.Offline -> "Changes stay here until ${host(info.serverUrl)} is back."
                    SyncState.Unauthorized -> "${host(info.serverUrl)} no longer knows this phone. Nothing here is lost."
                    else -> listOfNotNull(host(info.serverUrl), synced?.let { ago(it, now) }).joinToString(" · ")
                },
                style = Not.type.body,
                color = colors.inkMuted,
                textAlign = TextAlign.Center,
            )
            // The error's innermost cause; what's around it is the request.
            (shown as? SyncState.Offline)?.let { Text(it.reason.substringAfterLast(": "), style = Not.type.caption, color = colors.inkFaint, maxLines = 1) }
            (shown as? SyncState.Synced)?.pictureProblem?.let { Text(it, style = Not.type.caption, color = colors.inkMuted, textAlign = TextAlign.Center) }
            if (rejected) {
                Button("Pair again", viewModel::unpair, enabled = !state.busy)
            } else {
                Button(if (shown is SyncState.Offline) "Try again" else "Sync now", {
                    asked++
                    viewModel.syncNow()
                }, kind = ButtonKind.Secondary, enabled = shown != SyncState.Syncing)
            }
        }
    }
    if (rejected) return

    var removing by remember { mutableStateOf<Device?>(null) }
    var unpairing by remember { mutableStateOf(false) }
    Section("Devices", padded = false) {
        state.devices.sortedByDescending { it.isCurrent }.forEach { device ->
            key(device.id) {
                Row(Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(start = 16.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    val here = device.isCurrent || device.lastSeenAt.let { it != null && now - it < ACTIVE_MS }
                    // As wide as the rows' icons, so the names line up.
                    Box(Modifier.size(36.dp), contentAlignment = Alignment.Center) {
                        Box(Modifier.size(10.dp).clay(if (here) colors.clay.accent else colors.clay.well, CircleShape, 1.dp))
                    }
                    Column(Modifier.weight(1f).padding(start = 14.dp)) {
                        Text(device.name, style = Not.type.body, maxLines = 1)
                        Text(
                            if (device.isCurrent) "This phone" else device.lastSeenAt?.let { "Seen ${ago(it, now)}" } ?: "Not seen yet",
                            style = Not.type.caption,
                            color = colors.inkMuted,
                        )
                    }
                    if (!device.isCurrent) Button("Remove", { removing = device }, kind = ButtonKind.Quiet, enabled = !state.busy)
                }
                RowDivider()
            }
        }
        AddDevice(info, state, viewModel, now) { joined -> toasts.show("${joined.name} joined") }
        RowDivider()
        AddAgent(state, viewModel)
    }
    Box(Modifier.fillMaxWidth().padding(top = 16.dp), contentAlignment = Alignment.Center) {
        // Here and not in the device list, which can't load while the server is away.
        Button("Unpair this phone", { unpairing = true }, kind = ButtonKind.Danger, enabled = !state.busy)
    }

    // Neither can be undone (a device has to pair again), so they still ask.
    if (unpairing) {
        CardDialog(
            title = "Unpair this phone?",
            onDismiss = { unpairing = false },
            buttons = {
                Button("Cancel", { unpairing = false }, kind = ButtonKind.Quiet)
                Button("Unpair", {
                    viewModel.unpair()
                    unpairing = false
                }, kind = ButtonKind.Danger)
            },
        ) { Text("It stops syncing. Everything on it stays.", color = colors.inkMuted) }
    }
    removing?.let { device ->
        CardDialog(
            title = "Remove ${device.name}?",
            onDismiss = { removing = null },
            buttons = {
                Button("Cancel", { removing = null }, kind = ButtonKind.Quiet)
                Button("Remove", {
                    viewModel.revoke(device)
                    removing = null
                }, kind = ButtonKind.Danger)
            },
        ) { Text("It can't reach your data on the server any more. What's already on it stays.", color = colors.inkMuted) }
    }
}

/** A row that opens into a QR code, and folds away by itself once the new device is in or the code is too old. */
@Composable
private fun ColumnScope.AddDevice(info: SyncInfo, state: UiState, viewModel: TasksViewModel, now: Long, onJoined: suspend (Device) -> Unit) {
    val colors = Not.colors
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val scope = rememberCoroutineScope()
    val code = state.pairingCode
    val joined by rememberUpdatedState(onJoined)
    LaunchedEffect(code) {
        if (code == null) return@LaunchedEffect
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (System.currentTimeMillis() < code.expiresAt) {
                delay(JOINED_EVERY_MS)
                val device = viewModel.newDevice() ?: continue
                scope.launch { joined(device) }
                break
            }
            viewModel.closePairingCode()
        }
    }
    SettingRow("Add a device", R.drawable.ic_add) { if (code == null) viewModel.createPairingCode() else viewModel.closePairingCode() }
    AnimatedVisibility(code != null) {
        var last by remember { mutableStateOf(code) }
        if (code != null) last = code
        val shown = last ?: return@AnimatedVisibility
        val qr = remember(info.serverUrl, shown.code) { qrBitmap(pairingLink(info.serverUrl, shown.code)) }
        Column(
            Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 4.dp, bottom = 20.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            // QR codes need a light background to scan, in dark mode too.
            Box(Modifier.clip(RoundedCornerShape(20.dp)).background(Color.White).padding(12.dp)) {
                Image(bitmap = qr, contentDescription = "Pairing QR code", filterQuality = FilterQuality.None, modifier = Modifier.size(184.dp))
            }
            Text(shown.code, style = Not.type.title.merge(fontFamily = FontFamily.Monospace))
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Spinner(size = 14.dp)
                Text("Waiting for it · ${countdown(shown.expiresAt - now)}", style = Not.type.caption, color = colors.inkMuted)
            }
        }
    }
}

/** Lets an AI agent in: asks what to call it, then shows how to connect it, once. */
@Composable
private fun AddAgent(state: UiState, viewModel: TasksViewModel) {
    val colors = Not.colors
    val context = LocalContext.current
    var naming by remember { mutableStateOf(false) }
    SettingRow("Add an AI agent", R.drawable.ic_add, detail = "Such as Claude Code") { if (!state.busy) naming = true }
    if (naming) {
        var name by rememberSaveable { mutableStateOf("Claude Code") }
        val add = {
            if (name.isNotBlank()) {
                viewModel.addAgent(name.trim())
                naming = false
            }
        }
        CardDialog(
            title = "Add an AI agent",
            onDismiss = { naming = false },
            buttons = {
                Button("Cancel", { naming = false }, kind = ButtonKind.Quiet)
                Button("Add", add, enabled = name.isNotBlank())
            },
        ) {
            Text("It can read and change all your tasks, notes and workouts. What it reads goes to the company running it.", color = colors.inkMuted)
            Field(name, { name = it }, "Its name", filled = true, onDone = add, modifier = Modifier.fillMaxWidth())
        }
    }
    state.newAgent?.let { agent ->
        CardDialog(
            title = "${agent.name} can connect",
            onDismiss = viewModel::closeNewAgent,
            buttons = { Button("Done", viewModel::closeNewAgent) },
        ) {
            Text("For Claude Code, run the command on your computer. Other agents take the address and the token.", color = colors.inkMuted)
            Text(agent.url, style = Not.type.caption.merge(fontFamily = FontFamily.Monospace))
            Text("The token is only shown now. Remove the agent from Devices to take it back.", style = Not.type.caption, color = colors.inkMuted)
            Button("Copy command", { copySecret(context, agent.command) }, Modifier.fillMaxWidth(), kind = ButtonKind.Secondary, icon = R.drawable.ic_copy)
            Button("Copy token", { copySecret(context, agent.token) }, Modifier.fillMaxWidth(), kind = ButtonKind.Secondary, icon = R.drawable.ic_copy)
        }
    }
}

/** To the clipboard, marked so that Android doesn't show it in its preview. */
private fun copySecret(context: Context, text: String) {
    val clip = ClipData.newPlainText("not", text)
    clip.description.extras = PersistableBundle().apply { putBoolean("android.content.extra.IS_SENSITIVE", true) }
    context.getSystemService(ClipboardManager::class.java).setPrimaryClip(clip)
}

private const val DEVICES_EVERY_MS = 20_000L
private const val JOINED_EVERY_MS = 2_000L
/** Seen this recently, a device counts as there. */
private const val ACTIVE_MS = 2 * 60_000L

/** "9:05" left; never below zero. */
internal fun countdown(millis: Long): String = (millis.coerceAtLeast(0) / 1000).let { "%d:%02d".format(it / 60, it % 60) }

internal fun ago(millis: Long, now: Long): String =
    if (now - millis < DateUtils.MINUTE_IN_MILLIS) "just now"
    else DateUtils.getRelativeTimeSpanString(millis, now, DateUtils.MINUTE_IN_MILLIS).toString()

/** For a server's address: / and . at hand, and no capital put in for you. */
private val AddressKeyboard = KeyboardOptions(KeyboardCapitalization.None, autoCorrectEnabled = false, keyboardType = KeyboardType.Uri)

/** For a pairing code: all capitals, nothing corrected. */
private val CodeKeyboard = KeyboardOptions(KeyboardCapitalization.Characters, autoCorrectEnabled = false, keyboardType = KeyboardType.Ascii)
