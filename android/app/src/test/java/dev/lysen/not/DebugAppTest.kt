package dev.lysen.not

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Debug builds are their own app ("not dev"), so they install beside a release. */
class DebugAppTest {
    private fun shortcuts(sourceSet: String) = File("src/$sourceSet/res/xml/shortcuts.xml").readText()
        .replace(Regex("<!--.*?-->", RegexOption.DOT_MATCHES_ALL), "")

    @Test
    fun debugBuildsHaveTheirOwnId() {
        assertEquals("dev.lysen.not.dev", BuildConfig.APPLICATION_ID)
    }

    /** Resource XML can't use the application id, so debug has a copy, which must follow main's. */
    @Test
    fun debugShortcutsAreMainsWithTheDebugId() {
        val main = shortcuts("main")
        val target = "android:targetPackage=\"dev.lysen.not\""
        assertTrue(main.contains(target))
        assertEquals(main.replace(target, "android:targetPackage=\"${BuildConfig.APPLICATION_ID}\""), shortcuts("debug"))
    }
}
