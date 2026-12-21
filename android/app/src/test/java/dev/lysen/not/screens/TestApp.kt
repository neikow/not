package dev.lysen.not.screens

import androidx.work.testing.WorkManagerTestInitHelper
import dev.lysen.not.NotApp
import kotlinx.coroutines.job
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeoutOrNull

/** The app as screen tests run it: WorkManager's test version, since Robolectric sets up none. */
class TestApp : NotApp() {
    override fun onCreate() {
        WorkManagerTestInitHelper.initializeTestWorkManager(this)
        super.onCreate()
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
