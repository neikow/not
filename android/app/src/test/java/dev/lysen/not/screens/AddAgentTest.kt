package dev.lysen.not.screens

import android.content.ClipboardManager
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.core.app.ApplicationProvider
import com.sun.net.httpserver.HttpServer
import dev.lysen.not.FirstRun
import dev.lysen.not.HabitsViewModel
import dev.lysen.not.NotApp
import dev.lysen.not.NotAppUi
import dev.lysen.not.NotTheme
import dev.lysen.not.NotesViewModel
import dev.lysen.not.Tab
import dev.lysen.not.TasksViewModel
import dev.lysen.not.WorkoutsViewModel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.net.InetSocketAddress
import java.util.concurrent.Executors

/** Settings → Sync → Add an AI agent, against a stand-in for the sync server. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = TestApp::class, qualifiers = "w411dp-h891dp")
// Runs first: started without native graphics, the process fails gestures in later classes.
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class AddAgentTest {
    @get:Rule val compose = createComposeRule()

    private val app get() = ApplicationProvider.getApplicationContext<NotApp>()
    private val threads = Executors.newCachedThreadPool()
    private val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0).apply { executor = threads }
    private val url get() = "http://127.0.0.1:${server.address.port}"
    @Volatile private var asked = ""

    @After fun stop() {
        // Else the store goes on syncing behind the tests that follow.
        runBlocking { app.store.unpair() }
        server.stop(0)
        threads.shutdownNow()
    }

    private fun answer(path: String, body: () -> String) {
        server.createContext(path) { exchange ->
            val sent = exchange.requestBody.readBytes().decodeToString()
            if (path == "/v1/agents") asked = sent
            val bytes = body().toByteArray()
            exchange.responseHeaders.add("Content-Type", "application/json")
            exchange.sendResponseHeaders(200, bytes.size.toLong())
            exchange.responseBody.use { it.write(bytes) }
        }
    }

    private fun device(id: Int, name: String) = """{"id":$id,"name":"$name","created_at":0,"last_seen_at":null}"""

    /** Paired with a server that knows agents, or one from before them; on the Sync page. */
    private fun showSync(knowsAgents: Boolean) {
        answer("/v1/pair") { """{"device":${device(1, "Phone")},"token":"phone"}""" }
        answer("/v1/push") { """{"seq":0}""" }
        answer("/v1/pull") { """{"updates":[],"seq":0,"more":false}""" }
        answer("/v1/devices") { "[" + listOfNotNull(device(1, "Phone"), device(2, "Claude Code").takeIf { asked.isNotEmpty() }).joinToString() + "]" }
        if (knowsAgents) answer("/v1/agents") { """{"device":${device(2, "Claude Code")},"token":"s3cret"}""" }
        server.start()
        runBlocking { app.store.pair(url, "AAAAA-BBBBB", "Phone") }
        FirstRun.done(app)
        val app = app
        compose.setContent {
            NotTheme {
                NotAppUi(TasksViewModel(app), HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(Tab.Tasks), onTabShown = {})
            }
        }
        compose.onNodeWithContentDescription("Settings").performClick()
        compose.onNodeWithText("Sync").performClick()
        waitFor("Add an AI agent")
        compose.onNodeWithText("Add an AI agent").performScrollTo().performClick()
        compose.onNodeWithText("Add").performClick()
    }

    private fun waitFor(text: String) = compose.waitUntil(15_000) { compose.onAllNodesWithText(text, substring = true).fetchSemanticsNodes().isNotEmpty() }

    @Test
    fun anAgentIsAddedAndItsCommandCopied() {
        showSync(knowsAgents = true)
        waitFor("Claude Code can connect")
        assertEquals("""{"name":"Claude Code"}""", asked)
        compose.onNodeWithText("$url/mcp").assertIsDisplayed()
        compose.onNodeWithText("Copy command").performClick()
        val clip = app.getSystemService(ClipboardManager::class.java).primaryClip!!
        assertTrue(clip.getItemAt(0).text.contains("claude mcp add") && clip.getItemAt(0).text.contains("Bearer s3cret"))
        assertTrue("kept out of Android's preview", clip.description.extras.getBoolean("android.content.extra.IS_SENSITIVE"))
        compose.onNodeWithText("Copy token").performClick()
        assertEquals("s3cret", app.getSystemService(ClipboardManager::class.java).primaryClip!!.getItemAt(0).text)
        compose.onNodeWithText("Done").performClick()
        // Among the devices, to be removed like one.
        waitFor("Not seen yet")
        compose.onNodeWithText("Claude Code").assertExists()
    }

    @Test
    fun aServerFromBeforeAgentsSaysSo() {
        showSync(knowsAgents = false)
        waitFor("too old for AI agents")
        assertTrue(compose.onAllNodesWithText("Copy token").fetchSemanticsNodes().isEmpty())
    }
}
