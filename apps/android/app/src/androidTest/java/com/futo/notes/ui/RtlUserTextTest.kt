package com.futo.notes.ui

import android.graphics.Color
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.style.ResolvedTextDirection
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import com.futo.notes.NoteItem
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.localization.Localization
import com.futo.notes.puppet.noteRowTag
import com.futo.notes.ui.components.NoteCard
import com.futo.notes.ui.theme.FutoNotesTheme
import com.futo.notes.ui.theme.FutoType
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import kotlin.math.abs

/**
 * User text outside the editor body (a note's title, its list card, a folder
 * name) takes its direction from its first strong character, as the body's
 * paragraphs do (feedback #101: a Persian title and a Persian note's preview
 * sat on the left with their period and bullet on the wrong side, because
 * Compose lays text out in the UI's direction unless told otherwise). Catalog
 * text keeps the UI's direction, even when it starts with a right-to-left value.
 */
@RunWith(AndroidJUnit4::class)
class RtlUserTextTest {
    @get:Rule
    val compose = createComposeRule()

    private val localization = Localization.fromGeneratedCatalogs(listOf("en"), "en-US")

    @Test
    fun aRightToLeftTitleSitsOnTheRightOfTheTitleField() {
        showTitleField(TextFieldState(PERSIAN_TITLE))

        assertRightToLeftAcrossTheField()
    }

    @Test
    fun aPersianTitleTypedIntoAnEmptyFieldSitsOnTheRight() {
        showTitleField(TextFieldState())
        compose.onNodeWithTag(TITLE_TAG).performClick()
        compose.onNodeWithTag(TITLE_TAG).performTextInput(PERSIAN_TITLE)

        assertRightToLeftAcrossTheField()
    }

    @Test
    fun aRightToLeftPreviewPutsItsPeriodOnTheLeftAndItsBulletOnTheRight() {
        showCard(persianNote())

        val node = compose.onNodeWithText(PERSIAN_PREVIEW, useUnmergedTree = true).fetchSemanticsNode()
        val preview = node.textLayout()
        assertEquals(2, preview.lineCount)
        for (line in 0 until preview.lineCount) {
            assertEquals("line $line direction", ResolvedTextDirection.Rtl, preview.getParagraphDirection(preview.getLineStart(line)))
            assertNear("line $line ends at the preview's right edge", preview.size.width.toFloat(), preview.getLineRight(line))
        }
        // The sentence's period ends it, so it is drawn left of every letter.
        val period = PERSIAN_PREVIEW.indexOf('.')
        assertTrue("the period is left of the sentence", (0 until period).all { preview.getBoundingBox(period).left < preview.getBoundingBox(it).left })
        // The bullet starts its line, so it is drawn right of every letter.
        val bullet = PERSIAN_PREVIEW.indexOf('•')
        assertTrue("the bullet is right of its item", (bullet + 1 until PERSIAN_PREVIEW.length).all { preview.getBoundingBox(bullet).right > preview.getBoundingBox(it).right })
        // And the preview spans the card's text column (16 dp padding each side).
        val card = compose.onNodeWithTag(noteRowTag(persianNote().id)).fetchSemanticsNode().boundsInRoot
        val padding = with(compose.density) { 16.dp.toPx() }
        assertNear("the preview spans the card", card.width - 2 * padding, node.boundsInRoot.width)
    }

    @Test
    fun aRightToLeftCardsTitleAndFolderSitOnTheRightBesideItsTimestamp() {
        showCard(persianNote(), showFolder = true)

        // A plain-string Text reports a layout that need not be the one it
        // draws (before the fix it said right to left while it drew on the
        // left), so this checks the drawn ink.
        compose.onNodeWithText(PERSIAN_TITLE, useUnmergedTree = true).assertInkHugsTheRight()
        compose.onNodeWithText(PERSIAN_FOLDER, useUnmergedTree = true).assertInkHugsTheRight()
        // The timestamp is the UI's: it still sits at the card's right, after the title.
        val time = compose.onNodeWithText(localization.localizedRelativeTime(MODIFIED_MS), useUnmergedTree = true).fetchSemanticsNode()
        val title = compose.onNodeWithText(PERSIAN_TITLE, useUnmergedTree = true).fetchSemanticsNode()
        assertTrue("the timestamp is right of the title", time.boundsInRoot.left >= title.boundsInRoot.right)
    }

    @Test
    fun anEnglishCardStaysLeftToRightFromTheLeft() {
        showCard(NoteItem("Groceries", "Groceries", "", 0, "Milk and eggs.", "Milk and eggs.", emptyList()))

        val preview = compose.onNodeWithText("Milk and eggs.", useUnmergedTree = true).fetchSemanticsNode().textLayout()
        assertEquals(ResolvedTextDirection.Ltr, preview.getParagraphDirection(0))
        assertNear("an English preview starts at the left", 0f, preview.getLineLeft(0))
    }

    @Test
    fun anEnglishMessageThatStartsWithAPersianValueStaysLeftToRight() {
        val device = "گوشی من"
        val message = localization.localizedText("sync.hosted.pairing.scan.sent.body", mapOf("device" to device))
        check(message.startsWith(device)) { "the fixture's message no longer starts with its value: $message" }
        var layout: TextLayoutResult? = null
        setThemed { Text(message, style = FutoType.small, onTextLayout = { layout = it }) }
        compose.waitForIdle()

        val drawn = checkNotNull(layout)
        assertEquals(ResolvedTextDirection.Ltr, drawn.getParagraphDirection(0))
        val rest = message.indexOf(" should")
        assertTrue("the English words follow the name on its right", drawn.getBoundingBox(rest + 1).left > drawn.getBoundingBox(0).right)
    }

    private fun persianNote() =
        NoteItem("$PERSIAN_FOLDER/$PERSIAN_TITLE", PERSIAN_TITLE, PERSIAN_FOLDER, MODIFIED_MS, PERSIAN_PREVIEW, PERSIAN_PREVIEW, emptyList())

    private fun showTitleField(state: TextFieldState) = setThemed {
        NoteTitleField(
            state = state,
            onTyped = { _, _ -> },
            placeholder = "Untitled",
            enabled = true,
            onReturn = {},
            modifier = Modifier.width(320.dp).testTag(TITLE_TAG),
        )
    }

    private fun showCard(note: NoteItem, showFolder: Boolean = false) = setThemed {
        Column(Modifier.width(360.dp)) {
            NoteCard(note, onClick = {}, showFolder = showFolder, modifier = Modifier.fillMaxWidth())
        }
    }

    /**
     * The app's theme and English catalog in an English (left-to-right) UI,
     * whatever the device's locale, at font scale 1 so a glyph check does not
     * depend on the device's text size.
     */
    private fun setThemed(content: @Composable () -> Unit) = compose.setContent {
        val density = LocalDensity.current
        CompositionLocalProvider(
            LocalDensity provides Density(density.density, fontScale = 1f),
            LocalLayoutDirection provides LayoutDirection.Ltr,
        ) {
            FutoNotesTheme(darkTheme = false) {
                CompositionLocalProvider(LocalLocalization provides localization, content = content)
            }
        }
    }

    private fun assertRightToLeftAcrossTheField() {
        val field = compose.onNodeWithTag(TITLE_TAG).fetchSemanticsNode()
        val layout = field.textLayout()
        assertEquals(PERSIAN_TITLE, layout.layoutInput.text.text)
        assertEquals(ResolvedTextDirection.Rtl, layout.getParagraphDirection(0))
        assertNear("the title's text spans the field", field.size.width.toFloat(), layout.size.width.toFloat())
        assertNear("the title ends at the field's right edge", layout.size.width.toFloat(), layout.getLineRight(0))
    }

    /** The drawn text ends at the node's right edge and stays clear of its left quarter. */
    private fun SemanticsNodeInteraction.assertInkHugsTheRight() {
        val bitmap = captureToImage().asAndroidBitmap()
        val inked = (0 until bitmap.width).filter { x ->
            (0 until bitmap.height).any { y -> Color.luminance(bitmap.getPixel(x, y)) < 0.6f }
        }
        check(inked.isNotEmpty()) { "nothing drawn" }
        val slack = with(compose.density) { 4.dp.toPx() }
        val where = "ink spans x=${inked.first()}..${inked.last()} of ${bitmap.width}"
        assertTrue("$where: not at the right edge", bitmap.width - 1 - inked.last() <= slack)
        assertTrue("$where: reaches the left", inked.first() > bitmap.width / 4)
    }

    private fun SemanticsNode.textLayout(): TextLayoutResult {
        val results = mutableListOf<TextLayoutResult>()
        checkNotNull(config[SemanticsActions.GetTextLayoutResult].action)(results)
        return results.single()
    }

    private fun assertNear(message: String, expected: Float, actual: Float) =
        assertTrue("$message: expected $expected, was $actual", abs(expected - actual) <= 2f)

    private companion object {
        const val TITLE_TAG = "title"
        const val PERSIAN_TITLE = "یادداشت فارسی"
        const val PERSIAN_FOLDER = "پوشه کاری"
        const val PERSIAN_PREVIEW = "سلام دنیا، این یک یادداشت فارسی است.\n• مورد اول"
        const val MODIFIED_MS = 1_700_000_000_000L
    }
}
