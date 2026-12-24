package dev.lysen.not.screens

import androidx.compose.foundation.layout.Column
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.test.core.app.ApplicationProvider
import dev.lysen.not.NotApp
import dev.lysen.not.NotTheme
import dev.lysen.not.SyncPage
import dev.lysen.not.TasksViewModel
import dev.lysen.not.UiState
import dev.lysen.not.core.SyncInfo
import dev.lysen.not.core.SyncState
import dev.lysen.not.ui.ToastState
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Settings → Sync, given where sync stands (how the core gets there is tested in Rust). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = TestApp::class, qualifiers = "w411dp-h891dp")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class SyncScreenTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun picturesThatWereNotSentAreMentionedWhileTheRestIsUpToDate() {
        val problem = "2 pictures couldn't be sent (server responded 413)."
        val state = UiState(sync = SyncState.Synced(problem), syncInfo = SyncInfo("https://not.example", 1, "Phone"))
        val tasks = TasksViewModel(ApplicationProvider.getApplicationContext<NotApp>())
        compose.setContent { NotTheme { Column { SyncPage(state, tasks, ToastState()) } } }
        compose.onNodeWithText("Up to date").assertExists()
        compose.onNodeWithText(problem).assertExists()
    }
}
