package dev.lysen.not

import android.Manifest
import android.app.NotificationManager
import android.location.Location
import android.location.LocationManager
import android.os.Looper
import androidx.test.core.app.ApplicationProvider
import dev.lysen.not.screens.TestApp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Reminders at places, for a subtask of a task that gets completed. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = TestApp::class)
// Started without native graphics, the process fails gestures in later classes.
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class PlacesTest {
    private val app get() = ApplicationProvider.getApplicationContext<NotApp>()
    private val notifications get() = shadowOf(app.getSystemService(NotificationManager::class.java)).size()

    private lateinit var top: String
    private lateinit var task: String

    @Before fun remindAtHome() {
        shadowOf(app).grantPermissions(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.POST_NOTIFICATIONS)
        top = app.store.addTask(INBOX_ID, "Move house", today())
        val middle = app.store.addTask(top, "Kitchen", today())
        task = app.store.addTask(middle, "Unpack", today())
        val home = app.places.addPlace("Home", at(48.85))
        app.places.setReminder(task, home.id, arriving = true)
    }

    private fun at(latitude: Double) = Location(LocationManager.GPS_PROVIDER).apply {
        this.latitude = latitude
        longitude = 2.35
    }

    private fun arriveHome() {
        app.places.fire(task, entering = true)
        shadowOf(Looper.getMainLooper()).idle()
    }

    @Test fun nothingRingsUnderACompletedTaskUntilItIsReopened() {
        app.store.setCompleted(top, true, today())
        app.places.registerAll()
        arriveHome()
        assertEquals(0, notifications)
        assertNotNull("kept for later", app.places.reminderFor(task))

        app.store.setCompleted(top, false, today())
        app.places.registerAll()
        arriveHome()
        assertEquals(1, notifications)
        assertNull("rings once", app.places.reminderFor(task))
    }

    @Test fun theReminderOfATaskCompletedItselfGoes() {
        app.store.setCompleted(task, true, today())
        app.places.registerAll()
        assertNull(app.places.reminderFor(task))
    }
}
