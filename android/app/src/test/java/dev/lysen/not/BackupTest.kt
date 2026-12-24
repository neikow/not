package dev.lysen.not

import org.junit.Assert.assertEquals
import org.junit.Test

/** What saving a backup says. */
class BackupTest {
    @Test
    fun aBackupSaysWhichPicturesItLacks() {
        assertEquals("Backup saved", backupSaved(0))
        assertEquals("Backup saved, without a picture that isn't on this device", backupSaved(1))
        assertEquals("Backup saved, without 3 pictures that aren't on this device", backupSaved(3))
    }
}
