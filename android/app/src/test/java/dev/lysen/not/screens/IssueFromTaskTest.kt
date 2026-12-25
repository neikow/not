package dev.lysen.not.screens

import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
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
import dev.lysen.not.today
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.net.InetSocketAddress
import java.util.concurrent.Executors

/** A task → More → Create GitHub issue, against a stand-in for the sync server. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = TestApp::class, qualifiers = "w411dp-h891dp")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class IssueFromTaskTest {
    // v2: with v1, the dialog's effect resumes on the core's thread, and the answer sometimes never shows.
    @get:Rule val compose = createComposeRule()

    private val app get() = ApplicationProvider.getApplicationContext<NotApp>()
    private val threads = Executors.newCachedThreadPool()
    private val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0).apply { executor = threads }
    @Volatile private var asked = ""

    @After fun stop() {
        runBlocking { app.store.unpair() }
        server.stop(0)
        threads.shutdownNow()
    }

    private fun answer(path: String, status: Int = 200, body: () -> String) {
        server.createContext(path) { exchange ->
            val sent = exchange.requestBody.readBytes().decodeToString()
            if (path == "/v1/github/issues") asked = sent
            val bytes = body().toByteArray()
            exchange.responseHeaders.add("Content-Type", "application/json")
            exchange.sendResponseHeaders(status, bytes.size.toLong())
            exchange.responseBody.use { it.write(bytes) }
        }
    }

    /** The dialog, for a task with a note and a subtask. */
    private fun showDialog(github: String?, status: Int = 200, created: String = "") {
        answer("/v1/pair") { """{"device":{"id":1,"name":"Phone","created_at":0,"last_seen_at":null},"token":"phone"}""" }
        answer("/v1/push") { """{"seq":0}""" }
        answer("/v1/pull") { """{"updates":[],"seq":0,"more":false}""" }
        if (github != null) answer("/v1/github") { github }
        answer("/v1/github/issues", status) { created }
        server.start()
        runBlocking { app.store.pair("http://127.0.0.1:${server.address.port}", "AAAAA-BBBBB", "Phone") }
        val id = app.store.addTask("inbox", "Fix the crash", today())
        app.store.setNotes(id, "It happens often")
        app.store.addTask(id, "Reproduce", today())
        FirstRun.done(app)
        val app = app
        val tasks = TasksViewModel(app)
        compose.setContent {
            NotTheme {
                NotAppUi(tasks, HabitsViewModel(app), NotesViewModel(app), WorkoutsViewModel(app), MutableStateFlow(Tab.Tasks), onTabShown = {})
            }
        }
        tasks.openTask(id)
        waitFor("More")
        compose.onNodeWithText("More").performClick()
        waitFor("Create GitHub issue")
        compose.onNodeWithText("Create GitHub issue").performClick()
    }

    private fun shows(text: String) = compose.onAllNodesWithText(text, substring = true).fetchSemanticsNodes().isNotEmpty()
    private fun waitFor(text: String) = compose.waitUntil(15_000) { shows(text) }

    private val repos = """{"account":"octocat","repos":[{"id":1,"name":"octocat/one","private":false},{"id":2,"name":"octocat/two","private":true}]}"""

    @Test
    fun whatIsPublishedIsShownFirst() {
        showDialog(repos, created = """{"name":"octocat/one#12","url":"https://github.com/octocat/one/issues/12"}""")
        waitFor("octocat/one · Public")
        assertTrue(shows("- [ ] Reproduce"))
        compose.onNodeWithText("Create").assertIsNotEnabled()
        compose.onNodeWithText("octocat/two · Private").performClick()
        waitFor("Those with access")
        compose.onNodeWithText("octocat/one · Public").performClick()
        waitFor("everyone can read this")
        assertEquals("nothing is sent yet", "", asked)
        compose.onNodeWithText("Create").performClick()
        compose.waitUntil(15_000) { !shows("octocat/one") }
        assertTrue(asked, """"repo_id":1""" in asked && """"title":"Fix the crash"""" in asked)
        assertTrue(asked, """"body":"It happens often\n\n- [ ] Reproduce"""" in asked)
    }

    @Test
    fun aRefusalIsSaidAndCanBeTriedAgain() {
        showDialog(repos, status = 422, created = "Issues are turned off in octocat/one.")
        waitFor("octocat/one · Public")
        compose.onNodeWithText("octocat/one · Public").performClick()
        compose.onNodeWithText("Create").performClick()
        waitFor("Issues are turned off")
        assertTrue(shows("octocat/two"))
    }

    @Test
    fun withoutGitHubOrANewServerItSaysWhy() {
        showDialog("""{"account":null,"repos":[]}""")
        waitFor("GitHub isn't connected")
        assertFalse(shows("octocat"))
    }

    @Test
    fun aServerThatIsGoneSaysSo() {
        showDialog(null)
        waitFor("too old to open issues")
    }
}
