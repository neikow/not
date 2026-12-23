package dev.lysen.not.screens

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.lifecycle.ViewModelProvider
import androidx.work.testing.WorkManagerTestInitHelper
import dev.lysen.not.NotApp
import dev.lysen.not.WhatsNew
import kotlinx.coroutines.job
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeoutOrNull

/** The app as screen tests run it: WorkManager's test version, since Robolectric sets up none. */
class TestApp : NotApp() {
    override fun onCreate() {
        WorkManagerTestInitHelper.initializeTestWorkManager(this)
        super.onCreate()
        // `by viewModels()` goes through a process-wide factory that keeps the first test's app, so
        // a later test's activity would work on that one's store.
        ViewModelProvider.AndroidViewModelFactory::class.java.getDeclaredField("_instance").apply { isAccessible = true }.set(null, null)
        // Seen already: on a release's own version, What's new would open over the screen under test.
        WhatsNew.pending(this, freshInstall = true)
    }

    /**
     * Robolectric calls this after each test. Work still waiting (alarms follow an edit a second
     * later) would run with no Android around it, and its crash would fail whichever test came next.
     */
    override fun onTerminate() {
        val job = scope.coroutineContext.job
        job.cancel()
        runBlocking { withTimeoutOrNull(2_000) { job.join() } }
        super.onTerminate()
    }
}

/** What a tap does, as screen readers say it, for things whose text is something else (the list's title). */
fun hasClickLabel(label: String) =
    SemanticsMatcher("click label is '$label'") { it.config.getOrNull(SemanticsActions.OnClick)?.label == label }
