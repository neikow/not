package dev.lysen.not

import dev.lysen.not.ui.clay
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalWindowInfo
import dev.lysen.not.core.NotException
import dev.lysen.not.ui.Button
import dev.lysen.not.ui.ButtonKind
import dev.lysen.not.ui.CardDialog
import dev.lysen.not.ui.Not
import kotlinx.coroutines.flow.first

/**
 * A one-field "add task" dialog over whatever is on screen. Opened from the widget's + button, the
 * Quick Settings tile and the app icon's long-press shortcut.
 */
class QuickAddActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val store = (application as NotApp).store
        val views = try {
            store.views(today())
        } catch (_: NotException) {
            emptyList()
        }
        val wanted = intent.getStringExtra(MainActivity.EXTRA_LIST) ?: INBOX_ID
        // The view may have been deleted since the widget last rendered: fall back to the Inbox.
        val view = views.firstOrNull { it.id == wanted } ?: views.firstOrNull()
        setContent {
            NotTheme {
                QuickAddDialog(
                    target = view?.id ?: INBOX_ID,
                    listTitle = view?.title ?: "Inbox",
                    onAdd = { draft ->
                        try {
                            store.quickAdd(view?.id ?: INBOX_ID, draft.text, today(), nowMinute(), draft.dismissed, draft.repo)
                            draft.clear()
                            SyncWorker.pushSoon(this)
                        } catch (e: NotException) {
                            Toast.makeText(this, e.userMessage, Toast.LENGTH_LONG).show()
                        }
                        finish()
                    },
                    onDismiss = ::finish,
                )
            }
        }
    }

    companion object {
        fun intent(context: Context, listId: String): Intent =
            Intent(context, QuickAddActivity::class.java).putExtra(MainActivity.EXTRA_LIST, listId)
    }
}

@Composable
private fun QuickAddDialog(target: String, listTitle: String, onAdd: (TaskDraft) -> Unit, onDismiss: () -> Unit) {
    val draft = rememberNewTaskDraft(target)
    val focus = remember { FocusRequester() }
    val submit = { if (!draft.isBlank && draft.confirm()) onAdd(draft) }
    CardDialog(
        title = "Add to $listTitle",
        onDismiss = onDismiss,
        buttons = {
            // Said out loud: this one drops what was typed. Back, or a tap beside it, keeps it.
            Button("Cancel", {
                draft.clear()
                onDismiss()
            }, kind = ButtonKind.Quiet)
            Button(if (draft.publishing) "Publish" else "Add", submit, enabled = !draft.isBlank)
        },
    ) {
        // The dialog's own window: opened from the Quick Settings shade, it only gets focus once
        // the shade has collapsed, and asking for the keyboard any earlier is ignored.
        val window = LocalWindowInfo.current
        val keyboard = LocalSoftwareKeyboardController.current
        LaunchedEffect(window) {
            snapshotFlow { window.isWindowFocused }.first { it }
            focus.requestFocus()
            keyboard?.show()
        }
        TaskDraftField(
            draft,
            "Task, e.g. call mum fri 6pm",
            onSubmit = submit,
            modifier = Modifier
                .fillMaxWidth()
                .clay(Not.colors.clay.well, RoundedCornerShape(16.dp))
                .padding(horizontal = 16.dp, vertical = 8.dp)
                .focusRequester(focus),
        )
        TokenChips(draft, Modifier.padding(top = 8.dp))
    }
}
