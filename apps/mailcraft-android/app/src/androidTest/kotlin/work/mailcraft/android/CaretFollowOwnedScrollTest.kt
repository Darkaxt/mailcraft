// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
@file:OptIn(ExperimentalTestApi::class)

package work.mailcraft.android

import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextInputSelection
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * (The fork: issue #118.) Verifies the owned vertical scroll container in capped [CaretOutlinedField]:
 * recomposition with range selection, nested finger drag to page + typing recovery, tap coordinate
 * mapping after scrolling, and extending a selection past the visible edge.
 */
@RunWith(AndroidJUnit4::class)
class CaretFollowOwnedScrollTest {
    @get:Rule
    val compose: ComposeTestRule = createEmptyComposeRule()

    @Test
    fun cappedFieldSelectRangeRecomposeCollapseAndType() {
        val bump = mutableIntStateOf(0)
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        var text by remember { mutableStateOf("") }
                        val tick = bump.intValue
                        val style = LocalTextStyle.current.copy(
                            color = if (tick > 0) Color.Blue else Color.Unspecified,
                        )
                        Box(modifier = Modifier.fillMaxWidth().height(LOW_BOX_HEIGHT).testTag(BOX_TAG)) {
                            Column(modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
                                CompositionLocalProvider(LocalTextStyle provides style) {
                                    CaretOutlinedField(
                                        value = text,
                                        onValueChange = { text = it },
                                        label = "Notes",
                                        modifier = Modifier.fillMaxWidth(),
                                        config = OutlinedFieldConfig(minLines = 2, maxLines = CAPPED_MAX_LINES),
                                    )
                                }
                            }
                        }
                    }
                }
            }
            compose.waitForIdle()
            val field = compose.onNode(hasSetTextAction() and hasText("Notes"))
            field.performClick()
            val lines = (1..CAPPED_LINES).joinToString("\n") { "row $it" }
            field.performTextInput(lines)
            compose.waitForIdle()
            val layout0 = textLayoutOf(field)
            val line3 = layout0.getLineStart(LINE_3_INDEX)
            val line10 = layout0.getLineStart(LINE_10_INDEX)
            field.performTextInputSelection(TextRange(line3, line3))
            compose.waitForIdle()
            field.performTextInputSelection(TextRange(line3, line10))
            compose.waitForIdle()
            val colorBefore = textLayoutOf(field).layoutInput.style.color
            bump.intValue = 1
            compose.waitForIdle()
            assertNotEquals(colorBefore, textLayoutOf(field).layoutInput.style.color)
            assertEquals(
                TextRange(line3, line10),
                field.fetchSemanticsNode().config[SemanticsProperties.TextSelectionRange],
            )
            field.performTextInputSelection(TextRange(textLayoutOf(field).getLineStart(LINE_5_INDEX)))
            compose.waitForIdle()
            field.performTextInput("x")
            compose.waitForIdle()
            assertCaretInBothBoxes(field)
        }
    }

    private fun assertCaretInBothBoxes(field: SemanticsNodeInteraction) {
        val box = compose.onNodeWithTag(BOX_TAG).fetchSemanticsNode().boundsInRoot
        val node = field.fetchSemanticsNode()
        val cursor = textLayoutOf(field).getCursorRect(node.config[SemanticsProperties.TextSelectionRange].end)
        val topPadPx = with(compose.density) { OUTLINED_TOP_PAD.toPx() }
        val scrollY = scrollOffsetOf(field)
        val caretTop = node.positionInRoot.y + topPadPx + cursor.top - scrollY
        val caretBottom = node.positionInRoot.y + topPadPx + cursor.bottom - scrollY
        assertTrue(
            "caret outside outer box: top=$caretTop bottom=$caretBottom box=${box.top}..${box.bottom}",
            caretTop >= box.top - TOLERANCE_PX && caretBottom <= box.bottom + TOLERANCE_PX,
        )
        assertTrue(
            "caret outside field bounds: top=$caretTop bottom=$caretBottom field=${node.boundsInRoot}",
            caretTop >= node.boundsInRoot.top - TOLERANCE_PX &&
                caretBottom <= node.boundsInRoot.bottom + TOLERANCE_PX,
        )
    }

    @Test
    fun cappedFieldDragScrollsNotesThenPageAndTypingBringsCaretBack() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        var text by remember { mutableStateOf("") }
                        Box(modifier = Modifier.fillMaxWidth().height(DRAG_BOX_HEIGHT).testTag(BOX_TAG)) {
                            Column(modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
                                Spacer(modifier = Modifier.height(HEADER_SPACER))
                                CaretOutlinedField(
                                    value = text,
                                    onValueChange = { text = it },
                                    label = "Notes",
                                    modifier = Modifier.fillMaxWidth(),
                                    config = OutlinedFieldConfig(minLines = 2, maxLines = CAPPED_MAX_LINES),
                                )
                            }
                        }
                    }
                }
            }
            compose.waitForIdle()
            val field = compose.onNode(hasSetTextAction() and hasText("Notes"))
            field.performClick()
            field.performTextInput((1..CAPPED_LINES).joinToString("\n") { "row $it" })
            compose.waitForIdle()
            val scrollBefore = scrollOffsetOf(field)
            val pageYBefore = field.fetchSemanticsNode().positionInRoot.y
            assertTrue("notes should have scrolled internally: $scrollBefore", scrollBefore > 0f)
            repeat(SWIPE_COUNT) {
                field.performTouchInput { swipeDown() }
                compose.waitForIdle()
            }
            val scrollAfter = scrollOffsetOf(field)
            val pageYAfter = field.fetchSemanticsNode().positionInRoot.y
            assertTrue("finger drag should scroll notes: $scrollBefore -> $scrollAfter", scrollAfter < scrollBefore)
            assertTrue("further drag should scroll page: $pageYBefore -> $pageYAfter", pageYAfter > pageYBefore)
            field.performTextInput("z")
            compose.waitForIdle()
            val box = compose.onNodeWithTag(BOX_TAG).fetchSemanticsNode().boundsInRoot
            val node = field.fetchSemanticsNode()
            val caret = node.config[SemanticsProperties.TextSelectionRange].end
            val cursor = textLayoutOf(field).getCursorRect(caret)
            val topPadPx = with(compose.density) { OUTLINED_TOP_PAD.toPx() }
            val caretBottom = node.positionInRoot.y + topPadPx + cursor.bottom - scrollOffsetOf(field)
            assertTrue(
                "typing did not bring caret back: bottom=$caretBottom boxBottom=${box.bottom}",
                caretBottom <= box.bottom + TOLERANCE_PX,
            )
        }
    }

    @Test
    fun cappedFieldTapAfterScrollPlacesCaretOnTappedLine() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        var text by remember { mutableStateOf("") }
                        Box(modifier = Modifier.fillMaxWidth().height(TALL_BOX_HEIGHT).testTag(BOX_TAG)) {
                            Column(modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
                                CaretOutlinedField(
                                    value = text,
                                    onValueChange = { text = it },
                                    label = "Notes",
                                    modifier = Modifier.fillMaxWidth(),
                                    config = OutlinedFieldConfig(minLines = 2, maxLines = CAPPED_MAX_LINES),
                                )
                            }
                        }
                    }
                }
            }
            compose.waitForIdle()
            val field = compose.onNode(hasSetTextAction() and hasText("Notes"))
            field.performClick()
            field.performTextInput((1..CAPPED_LINES).joinToString("\n") { "row $it" })
            compose.waitForIdle()
            val layout = textLayoutOf(field)
            val scrollBefore = scrollOffsetOf(field)
            assertTrue("notes should have scrolled before tap: $scrollBefore", scrollBefore > 0f)
            val lineHeight = layout.getLineBottom(0) - layout.getLineTop(0)
            val expected = layout.getLineForVerticalPosition(scrollBefore + lineHeight * TAP_VISIBLE_LINE)
            val topPadPx = with(compose.density) { OUTLINED_TOP_PAD.toPx() }
            field.performTouchInput { click(Offset(centerX, top + topPadPx + lineHeight * TAP_VISIBLE_LINE)) }
            compose.waitForIdle()
            val caret = field.fetchSemanticsNode().config[SemanticsProperties.TextSelectionRange].end
            val line = layout.getLineForOffset(caret)
            assertEquals("tap on scrolled visible line landed on wrong line", expected, line)
        }
    }

    @Test
    fun cappedFieldSelectionExtendScrollsAlong() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        var text by remember { mutableStateOf("") }
                        Box(modifier = Modifier.fillMaxWidth().height(TALL_BOX_HEIGHT).testTag(BOX_TAG)) {
                            Column(modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
                                CaretOutlinedField(
                                    value = text,
                                    onValueChange = { text = it },
                                    label = "Notes",
                                    modifier = Modifier.fillMaxWidth(),
                                    config = OutlinedFieldConfig(minLines = 2, maxLines = CAPPED_MAX_LINES),
                                )
                            }
                        }
                    }
                }
            }
            compose.waitForIdle()
            val field = compose.onNode(hasSetTextAction() and hasText("Notes"))
            field.performClick()
            val lines = (1..CAPPED_LINES).joinToString("\n") { "row $it" }
            field.performTextInput(lines)
            compose.waitForIdle()
            field.performTextInputSelection(TextRange(0))
            compose.waitForIdle()
            assertEquals(0f, scrollOffsetOf(field), TOLERANCE_PX)
            field.performTextInputSelection(TextRange(0, 1))
            compose.waitForIdle()
            field.performTextInputSelection(TextRange(0, lines.length))
            compose.waitForIdle()
            val range = field.fetchSemanticsNode().config[SemanticsProperties.TextSelectionRange]
            assertEquals(TextRange(0, lines.length), range)
            assertTrue("extending selection past edge did not scroll notes", scrollOffsetOf(field) > 0f)
        }
    }

    private fun scrollOffsetOf(interaction: SemanticsNodeInteraction): Float =
        interaction.fetchSemanticsNode().config.getOrNull(SemanticsProperties.VerticalScrollAxisRange)
            ?.value?.invoke() ?: 0f

    private fun textLayoutOf(interaction: SemanticsNodeInteraction): TextLayoutResult {
        val results = mutableListOf<TextLayoutResult>()
        val action = interaction.fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action
        action?.invoke(results)
        return results.first()
    }

    private companion object {
        const val BOX_TAG = "caret-owned-scroll-box"
        const val CAPPED_MAX_LINES = 6
        const val CAPPED_LINES = 12
        const val LINE_3_INDEX = 2
        const val LINE_5_INDEX = 4
        const val LINE_10_INDEX = 9
        const val SWIPE_COUNT = 5
        const val TAP_VISIBLE_LINE = 1.5f
        const val TOLERANCE_PX = 24f
        val LOW_BOX_HEIGHT = 100.dp
        val DRAG_BOX_HEIGHT = 140.dp
        val TALL_BOX_HEIGHT = 280.dp
        val HEADER_SPACER = 160.dp
        val OUTLINED_TOP_PAD = 24.dp
    }
}
