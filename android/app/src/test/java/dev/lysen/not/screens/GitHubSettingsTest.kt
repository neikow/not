package dev.lysen.not.screens

import android.content.Intent
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.test.core.app.ApplicationProvider
import com.sun.net.httpserver.HttpServer
import dev.lysen.not.NotApp
import dev.lysen.not.NotTheme
import dev.lysen.not.SettingsScreen
import dev.lysen.not.TasksViewModel
import dev.lysen.not.WorkoutsViewModel
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.net.InetSocketAddress
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.Executors

/** Settings → GitHub, against a stand-in for the sync server. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = TestApp::class, qualifiers = "w411dp-h891dp")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class GitHubSettingsTest {
    @get:Rule val compose = createComposeRule()

    private val app get() = ApplicationProvider.getApplicationContext<NotApp>()
    private val threads = Executors.newCachedThreadPool()
    private val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0).apply { executor = threads }
    private val asked = CopyOnWriteArrayList<String>()
    @Volatile private var settings: String? = null
    @Volatile private var choosing = 204

    private val nobody = """{"available":true,"login":null,"signed_out":false,"checked_at":null,"problem":null,"repos":[]}"""
    private fun connected(signedOut: Boolean = false) =
        """{"available":true,"login":"octocat","signed_out":$signedOut,"checked_at":1,"problem":null,"repos":[{"id":1,"name":"octocat/one","private":false,"all_issues":false},{"id":2,"name":"octocat/two","private":true,"all_issues":true}]}"""

    private fun withToken(refused: Boolean = false) =
        connected().dropLast(1) + ""","token":{"classic":false,"refused":$refused,"problem":null}}"""

    @After fun stop() {
        runBlocking { app.store.unpair() }
        server.stop(0)
        threads.shutdownNow()
    }

    private fun open(paired: Boolean = true) {
        server.createContext("/v1") { exchange ->
            val sent = exchange.requestBody.readBytes().decodeToString()
            val path = exchange.requestURI.path.removePrefix("/v1")
            if (path.startsWith("/github")) asked += "${exchange.requestMethod} $path $sent".trim()
            val (status, body) = when (path) {
                "/pair" -> 200 to """{"device":{"id":1,"name":"Phone","created_at":0,"last_seen_at":null},"token":"phone"}"""
                "/push" -> 200 to """{"seq":0}"""
                "/pull" -> 200 to """{"updates":[],"seq":0,"more":false}"""
                "/github/settings", "/github/check" -> settings?.let { 200 to it } ?: (404 to "")
                "/github/connect" -> 200 to """{"url":"https://github.com/login/oauth/authorize?state=abc"}"""
                "/github/disconnect" -> 200 to """{"confirmed":true}""".also { settings = nobody }
                "/github/token" -> when {
                    exchange.requestMethod == "DELETE" -> 200 to connected().also { settings = it }
                    "github_pat_good" in sent -> 200 to withToken().also { settings = it }
                    else -> 422 to "GitHub doesn't accept this token."
                }
                "/github/repos/1" -> choosing to if (choosing == 422) "The app is no longer installed on that repository." else ""
                else -> 404 to ""
            }
            val bytes = body.toByteArray()
            exchange.responseHeaders.add("Content-Type", "application/json")
            exchange.sendResponseHeaders(status, if (bytes.isEmpty()) -1 else bytes.size.toLong())
            exchange.responseBody.use { if (bytes.isNotEmpty()) it.write(bytes) }
        }
        server.start()
        if (paired) runBlocking { app.store.pair("http://127.0.0.1:${server.address.port}", "AAAAA-BBBBB", "Phone") }
        val app = app
        val (tasks, workouts) = TasksViewModel(app) to WorkoutsViewModel(app)
        compose.setContent { NotTheme { SettingsScreen(tasks, workouts, onBack = {}) } }
        if (paired) compose.onNodeWithText("GitHub").performScrollTo().performClick()
    }

    private fun shows(text: String) = compose.onAllNodesWithText(text, substring = true).fetchSemanticsNodes().isNotEmpty()
    private fun waitFor(text: String) = compose.waitUntil(15_000) { shows(text) }
    private fun switch(repo: String) = compose.onNode(isToggleable() and hasText(repo, substring = true))

    @Test
    fun connectingOpensTheBrowser() {
        settings = nobody
        open()
        waitFor("Connect GitHub")
        compose.onNodeWithText("Connect GitHub").performClick()
        var opened: Intent? = null
        compose.waitUntil(15_000) {
            compose.waitForIdle()
            opened = shadowOf(app).nextStartedActivity
            opened != null
        }
        assertEquals("https://github.com/login/oauth/authorize?state=abc", opened?.dataString)
    }

    @Test
    fun checkingAsksTheServer() {
        settings = connected()
        open()
        waitFor("Check now")
        settings = connected().replace("\"checked_at\":1", "\"checked_at\":${System.currentTimeMillis()}")
        compose.onNodeWithText("Check now").performClick()
        waitFor("Checked just now")
        assertTrue("POST /github/check" in asked)
    }

    @Test
    fun aRepositoryIsChosen() {
        settings = connected()
        open()
        waitFor("octocat/one")
        switch("octocat/two").assertIsOn()
        switch("octocat/one").assertIsOff().performClick()
        switch("octocat/one").assertIsOn()
        compose.waitUntil(15_000) { asked.any { it == """PUT /github/repos/1 {"all_issues":true}""" } }
    }

    @Test
    fun aChoiceTheServerRefusesIsPutBack() {
        settings = connected()
        choosing = 422
        open()
        waitFor("octocat/one")
        switch("octocat/one").performClick()
        waitFor("no longer installed")
        switch("octocat/one").assertIsOff()
    }

    @Test
    fun disconnectingAsksFirst() {
        settings = connected()
        open()
        waitFor("Disconnect GitHub")
        compose.onNodeWithText("Disconnect GitHub").performScrollTo().performClick()
        waitFor("Disconnect GitHub?")
        assertFalse("POST /github/disconnect" in asked)
        compose.onNodeWithText("Disconnect").performClick()
        waitFor("Connect GitHub")
        assertTrue("POST /github/disconnect" in asked)
    }

    @Test
    fun aRefusedSignInAsksForANewOne() {
        settings = connected(signedOut = true)
        open()
        waitFor("GitHub signed you out")
        assertTrue(shows("Sign in again"))
    }

    @Test
    fun aServerWithoutAnAppLeadsToTheGuide() {
        settings = """{"available":false,"login":null,"signed_out":false,"checked_at":null,"problem":null,"repos":[]}"""
        open()
        waitFor("isn't set up for GitHub")
        assertFalse(shows("Connect GitHub"))
        assertTrue(shows("How to set it up"))
    }

    @Test
    fun aTokenIsGivenReplacedAndRemoved() {
        settings = connected()
        open()
        waitFor("Add a token")
        compose.onNodeWithText("Add a token").performScrollTo().performClick()
        waitFor("fine-grained one")
        val field = compose.onNode(hasSetTextAction())
        field.performTextInput("github_pat_bad")
        compose.onNodeWithText("Save").performClick()
        waitFor("doesn't accept this token")
        field.performTextReplacement("github_pat_good")
        compose.onNodeWithText("Save").performClick()
        waitFor("Fine-grained token.")
        assertTrue("""PUT /github/token {"token":"github_pat_good"}""" in asked)
        assertFalse(shows("GitHub token"))
        assertTrue(shows("Replace"))
        compose.onNodeWithText("Remove").performScrollTo().performClick()
        waitFor("Add a token")
        assertTrue("DELETE /github/token" in asked)
    }

    @Test
    fun aRefusedTokenAsksForANewOne() {
        settings = withToken(refused = true)
        open()
        waitFor("no longer accepts your token")
        assertTrue(shows("Replace"))
        assertFalse(shows("GitHub signed you out"))
    }

    @Test
    fun anOldServerSaysSo() {
        open()
        waitFor("too old to set up GitHub")
    }

    @Test
    fun withoutAServerThereIsNothingToSetUp() {
        open(paired = false)
        waitFor("Import & export")
        assertFalse(shows("GitHub"))
    }
}
