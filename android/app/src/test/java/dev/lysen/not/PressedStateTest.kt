package dev.lysen.not

import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.File

class PressedStateTest {
    /** `pressable` squeezes what comes after it: after the shape's paint, only the words on it give. */
    @Test
    fun buttonsGiveAsAWholeWhenPressed() {
        val paintedFirst = Regex("""\.(clay|background)\([^\n]*\n(\s*(//|\.clip)[^\n]*\n)*\s*\.(then\(.*)?pressable\(""")
        val sources = File("src/main/java/dev/lysen/not").walk().filter { it.extension == "kt" }.toList()
        assertEquals("sources found", true, sources.size > 20)
        val wrong = sources.flatMap { file ->
            val text = file.readText()
            paintedFirst.findAll(text).map { "${file.name}:${text.take(it.range.first).count { c -> c == '\n' } + 1}" }
        }
        assertEquals("pressable goes before the shape's paint", emptyList<String>(), wrong)
    }

    /** Cards and buttons react to a finger: taps go through `pressable`, not the bare modifier. */
    @Test
    fun tapsGoThroughPressable() {
        val bare = File("src/main/java/dev/lysen/not").walk()
            .filter { it.extension == "kt" && it.name != "Basics.kt" && it.readText().contains(".combinedClickable(") }
            .map { it.name }.toList()
        assertEquals(emptyList<String>(), bare)
    }

    /** One of several choices says whether it's the picked one: on screen only its colour does. */
    @Test
    fun choicesSayWhichIsPicked() {
        val silent = File("src/main/java/dev/lysen/not").walk().filter { it.extension == "kt" }.flatMap { file ->
            val lines = file.readLines()
            lines.indices.filter { i -> "Role.RadioButton" in lines[i] && ".picked(" !in lines.subList(i, minOf(i + 2, lines.size)).joinToString() }
                .map { "${file.name}:${it + 1}" }
        }.toList()
        assertEquals(emptyList<String>(), silent)
    }
}
