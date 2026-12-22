package dev.lysen.not.screens

import androidx.compose.foundation.layout.width
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.dp
import dev.lysen.not.MarkdownField
import dev.lysen.not.NotTheme
import dev.lysen.not.core.imageMarkup
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** How the note editor lays out image lines, with Android's real text layout. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = TestApp::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class NoteImageLayoutTest {
    @get:Rule val compose = createComposeRule()

    private val image = imageMarkup("a".repeat(64) + ".png")

    private fun layout(text: String): TextLayoutResult {
        compose.setContent { NotTheme { MarkdownField(TextFieldState(text), Modifier.width(360.dp)) } }
        compose.waitForIdle()
        val results = mutableListOf<TextLayoutResult>()
        compose.onNode(hasSetTextAction()).fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action!!(results)
        return results.single()
    }

    /** From the bottom of the line at [from] to the top of the line at [to]. */
    private fun TextLayoutResult.gap(from: Int, to: Int) = getLineTop(getLineForOffset(to)) - getLineBottom(getLineForOffset(from))

    private fun TextLayoutResult.height(at: Int) = getLineForOffset(at).let { getLineBottom(it) - getLineTop(it) }

    /** It used to start another picture's height further down, off the screen. */
    @Test
    fun theTextAfterAnImageIsAtMostALineUnderIt() {
        val text = "Photos\nThe icon:\n$image\nafter"
        val layout = layout(text)
        val picture = text.indexOf(image)
        assertTrue("room for the picture", layout.height(picture) >= 160f)
        val gap = layout.gap(picture, text.indexOf("after"))
        assertTrue("a line at most, not $gap", gap <= LINE)
    }

    @Test
    fun imagesInARowAreAtMostALineApart() {
        val text = "Photos\n$image\n$image\nafter"
        val layout = layout(text)
        val gap = layout.gap(text.indexOf(image), text.lastIndexOf(image))
        assertTrue("a line at most, not $gap", gap <= LINE)
    }

    /** It used to leave an empty line there that was the title's: typing on it changed the title. */
    @Test
    fun theTextStartsRightUnderTheTitle() {
        val text = "Title\nsecond"
        val layout = layout(text)
        assertTrue("a small gap, not ${layout.gap(0, 6)}", layout.gap(0, 6) in 0f..7f)
        // Halfway between the two is the text's, or close enough to the title to mean it.
        val under = layout.getLineBottom(0) + 4f
        assertEquals(6, layout.getOffsetForPosition(androidx.compose.ui.geometry.Offset(0f, under)))
    }

    @Test
    fun aNewLineUnderTheTitleStaysPutOnceTypedOn() {
        val state = TextFieldState("Title\n")
        compose.setContent { NotTheme { MarkdownField(state, Modifier.width(360.dp)) } }
        fun center(): Float {
            compose.waitForIdle()
            val results = mutableListOf<TextLayoutResult>()
            compose.onNode(hasSetTextAction()).fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action!!(results)
            return results.single().getCursorRect(6).center.y
        }
        val before = center()
        compose.runOnIdle { state.edit { append("s") } }
        assertEquals(before, center(), 2f)
    }

    private companion object {
        /** A line of body text (26sp at density 1), and a pixel for rounding. */
        const val LINE = 27f
    }
}
