package dev.lysen.not

import android.app.Application
import android.content.Context
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The rest countdown's notification bar: where it starts, how it fills. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class)
class RestTimerTest {
    private val context get() = ApplicationProvider.getApplicationContext<Context>()
    private val prefs get() = context.getSharedPreferences("rest", Context.MODE_PRIVATE)

    @Test
    fun theBarFillsAsTheRestGoesBy() {
        val t0 = 1_000_000L
        assertEquals(90 to 90, RestTimer.progress(started = t0, ends = t0 + 90_000, now = t0))
        assertEquals(90 to 60, RestTimer.progress(started = t0, ends = t0 + 90_000, now = t0 + 30_000))
        assertEquals(90 to 0, RestTimer.progress(started = t0, ends = t0 + 90_000, now = t0 + 95_000))
        // A start in the future (clock moved back) counts from now.
        assertEquals(90 to 90, RestTimer.progress(started = t0 + 5_000, ends = t0 + 90_000, now = t0))
    }

    @Test
    fun restartingWhileRestingStartsTheBarFromEmpty() {
        // A rest that began ten minutes ago and still runs (an alarm late, or the next set logged early).
        val now = System.currentTimeMillis()
        prefs.edit().putLong("ends", now + 60_000).putLong("started", now - 600_000).commit()
        val timer = RestTimer(context)

        timer.start(90)

        val started = prefs.getLong("started", 0L)
        assertTrue("start moved to now, was ${now - started} ms before", started >= now)
        val (total, left) = RestTimer.progress(started, timer.endsAt.value!!, System.currentTimeMillis())
        assertEquals(90, total)
        assertTrue(left >= 89)
    }

    @Test
    fun extendingKeepsWhereTheRestStarted() {
        val timer = RestTimer(context)
        timer.start(90)
        val started = prefs.getLong("started", 0L)

        timer.extend(15)
        timer.extend(-30)

        assertEquals(started, prefs.getLong("started", 0L))
        val (total, _) = RestTimer.progress(started, timer.endsAt.value!!, started)
        assertEquals(75, total)
    }
}
