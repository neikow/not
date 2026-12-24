package dev.lysen.not.screens

import android.net.Uri
import androidx.test.core.app.ApplicationProvider
import dev.lysen.not.NotApp
import dev.lysen.not.core.NotException
import dev.lysen.not.core.NotStore
import dev.lysen.not.core.imageMarkup
import dev.lysen.not.restoreBackup
import dev.lysen.not.saveBackup
import java.io.File
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Backups saved to and restored from where the system picker says, on the real core. */
@RunWith(RobolectricTestRunner::class)
// Runs early: started without native graphics, the process fails gestures in later classes (see AddAgentTest).
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = TestApp::class)
class BackupFileTest {
    private val app get() = ApplicationProvider.getApplicationContext<NotApp>()
    private val picked get() = File(app.filesDir, "picked.notbackup")

    private fun leftBehind() = app.cacheDir.listFiles().orEmpty().filter { it.name.startsWith("backup") }

    @Test
    fun aBackupComesBackWithItsPicturesAndLeavesNoCopy() {
        val picture = "GIF89a a picture".toByteArray()
        val id = app.store.addImage(picture)
        app.store.createNote(null, "Trip\n" + imageMarkup(id))
        app.store.createNote(null, "Elsewhere\n" + imageMarkup("0".repeat(64) + ".png"))
        assertEquals(1, saveBackup(app, app.store, Uri.fromFile(picked)))
        assertTrue(leftBehind().isEmpty())

        val fresh = NotStore(File(app.filesDir, "fresh.db").path)
        restoreBackup(app, fresh, Uri.fromFile(picked)).getOrThrow()
        assertEquals(setOf("Trip", "Elsewhere"), fresh.notes(null).map { it.title }.toSet())
        assertArrayEquals(picture, fresh.image(id))
        assertTrue(leftBehind().isEmpty())
    }

    @Test
    fun aFileThatIsNoBackupIsRefusedAndLeavesNoCopy() {
        picked.writeText("junk")
        assertTrue(restoreBackup(app, app.store, Uri.fromFile(picked)).exceptionOrNull() is NotException.Invalid)
        assertTrue(leftBehind().isEmpty())
    }
}
