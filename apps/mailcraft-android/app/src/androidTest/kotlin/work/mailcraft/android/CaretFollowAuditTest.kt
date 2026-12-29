// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
@file:OptIn(ExperimentalTestApi::class)

package work.mailcraft.android

import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.hasContentDescription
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
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.mailcraft_mobile.ComposeKind
import uniffi.mailcraft_mobile.ComposeView

/**
 * (The fork: issues #118 and #119.) Verifies Select All -> collapse -> type in a capped field,
 * width-only reflow with and without manual scroll-away, and pane-height shrink without keyboard.
 */
@RunWith(AndroidJUnit4::class)
class CaretFollowAuditTest {
    @get:Rule
    val compose: ComposeTestRule = createEmptyComposeRule()

    @Test
    fun cappedFieldSelectAllThenCollapseAndType() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        var text by remember { mutableStateOf("") }
                        Box(modifier = Modifier.fillMaxWidth().height(CAPPED_BOX_HEIGHT).testTag(BOX_TAG)) {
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
            field.performTextInputSelection(TextRange(lines.length - 1))
            compose.waitForIdle()
            field.performTextInputSelection(TextRange(0, lines.length))
            compose.waitForIdle()
            val line5Start = textLayoutOf(field).getLineStart(TARGET_LINE_INDEX)
            field.performTextInputSelection(TextRange(line5Start))
            compose.waitForIdle()
            field.performTextInput("x")
            compose.waitForIdle()
            val box = compose.onNodeWithTag(BOX_TAG).fetchSemanticsNode().boundsInRoot
            val node = field.fetchSemanticsNode()
            val caret = node.config[SemanticsProperties.TextSelectionRange].end
            val cursor = textLayoutOf(field).getCursorRect(caret)
            val topPadPx = with(compose.density) { OUTLINED_TOP_PAD.toPx() }
            val innerScroll = node.config.getOrNull(SemanticsProperties.VerticalScrollAxisRange)?.value?.invoke() ?: 0f
            val caretTop = node.positionInRoot.y + topPadPx + cursor.top - innerScroll
            val caretBottom = node.positionInRoot.y + topPadPx + cursor.bottom - innerScroll
            assertTrue(
                "select-all collapse caret outside box: top=$caretTop bottom=$caretBottom " +
                    "box=${box.top}..${box.bottom}",
                caretTop >= box.top - TOLERANCE_PX && caretBottom <= box.bottom + TOLERANCE_PX,
            )
        }
    }

    @Test
    fun bodyWidthShrinkRevealsVisibleCaret() {
        val narrow = mutableStateOf(false)
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        var body by remember { mutableStateOf(TextFieldValue("")) }
                        val view = remember(body.text) { emptyComposeView(body.text) }
                        val boxWidth = if (narrow.value) NARROW_WIDTH else WIDE_WIDTH
                        Box(modifier = Modifier.width(boxWidth).height(REFLOW_HEIGHT).testTag(BOX_TAG)) {
                            ComposerScreen(
                                texts = EnglishTexts,
                                ui = ComposeUi(view = view, body = body),
                                actions = composerActions { body = it },
                                pickers = ComposerPickers.None,
                            )
                        }
                    }
                }
            }
            compose.waitForIdle()
            val field = compose.onNode(hasContentDescription("Message"))
            field.performClick()
            val paragraph = "paragraph ".repeat(PARAGRAPH_WORDS)
            field.performTextInput(paragraph)
            compose.waitForIdle()
            narrow.value = true
            compose.waitForIdle()
            val box = compose.onNodeWithTag(BOX_TAG).fetchSemanticsNode().boundsInRoot
            val node = field.fetchSemanticsNode()
            val cursor = textLayoutOf(field).getCursorRect(paragraph.length)
            val caretTop = node.positionInRoot.y + cursor.top
            val caretBottom = node.positionInRoot.y + cursor.bottom
            assertTrue(
                "width-shrunk caret outside box: top=$caretTop bottom=$caretBottom box=${box.top}..${box.bottom}",
                caretTop >= box.top - TOLERANCE_PX && caretBottom <= box.bottom + TOLERANCE_PX,
            )
        }
    }

    @Test
    fun bodyWidthShrinkDoesNotPullBackAfterManualScroll() {
        val narrow = mutableStateOf(false)
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        var body by remember { mutableStateOf(TextFieldValue("")) }
                        val view = remember(body.text) { emptyComposeView(body.text) }
                        val boxWidth = if (narrow.value) NARROW_WIDTH else WIDE_WIDTH
                        Box(modifier = Modifier.width(boxWidth).height(REFLOW_HEIGHT).testTag(BOX_TAG)) {
                            ComposerScreen(
                                texts = EnglishTexts,
                                ui = ComposeUi(view = view, body = body),
                                actions = composerActions { body = it },
                                pickers = ComposerPickers.None,
                            )
                        }
                    }
                }
            }
            compose.waitForIdle()
            val field = compose.onNode(hasContentDescription("Message"))
            field.performClick()
            val text = (1..SCROLL_LINES).joinToString("\n") { "scroll line $it with words" }
            field.performTextInput(text)
            compose.waitForIdle()
            repeat(SWIPE_COUNT) {
                field.performTouchInput { swipeDown() }
                compose.waitForIdle()
            }
            val scrolledTop = field.fetchSemanticsNode().positionInRoot.y
            val box = compose.onNodeWithTag(BOX_TAG).fetchSemanticsNode().boundsInRoot
            val beforeCaretBottom = scrolledTop + textLayoutOf(field).getCursorRect(text.length).bottom
            assertTrue(
                "manual swipe did not scroll caret off-screen: beforeCaretBottom=$beforeCaretBottom",
                beforeCaretBottom > box.bottom,
            )
            narrow.value = true
            compose.waitForIdle()
            val afterTop = field.fetchSemanticsNode().positionInRoot.y
            val cursor = textLayoutOf(field).getCursorRect(text.length)
            val caretBottom = afterTop + cursor.bottom
            assertTrue(
                "width shrink pulled manually scrolled page back: before=$scrolledTop after=$afterTop " +
                    "caretBottom=$caretBottom boxBottom=${box.bottom}",
                caretBottom > box.bottom + TOLERANCE_PX,
            )
        }
    }

    @Test
    fun bodyPaneHeightShrinkRevealsVisibleCaret() {
        val low = mutableStateOf(false)
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        var body by remember { mutableStateOf(TextFieldValue("")) }
                        val view = remember(body.text) { emptyComposeView(body.text) }
                        val boxHeight = if (low.value) SHRUNK_HEIGHT else TALL_HEIGHT
                        Box(modifier = Modifier.fillMaxWidth().height(boxHeight).testTag(BOX_TAG)) {
                            ComposerScreen(
                                texts = EnglishTexts,
                                ui = ComposeUi(view = view, body = body),
                                actions = composerActions { body = it },
                                pickers = ComposerPickers.None,
                            )
                        }
                    }
                }
            }
            compose.waitForIdle()
            val field = compose.onNode(hasContentDescription("Message"))
            field.performClick()
            val text = (1..PANE_LINES).joinToString("\n") { "pane line $it" }
            field.performTextInput(text)
            compose.waitForIdle()
            low.value = true
            compose.waitForIdle()
            val box = compose.onNodeWithTag(BOX_TAG).fetchSemanticsNode().boundsInRoot
            val node = field.fetchSemanticsNode()
            val cursor = textLayoutOf(field).getCursorRect(text.length)
            val caretTop = node.positionInRoot.y + cursor.top
            val caretBottom = node.positionInRoot.y + cursor.bottom
            assertTrue(
                "pane-shrunk caret outside box: top=$caretTop bottom=$caretBottom box=${box.top}..${box.bottom}",
                caretTop >= box.top - TOLERANCE_PX && caretBottom <= box.bottom + TOLERANCE_PX,
            )
        }
    }

    private fun textLayoutOf(interaction: SemanticsNodeInteraction): TextLayoutResult {
        val results = mutableListOf<TextLayoutResult>()
        val action = interaction.fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action
        action?.invoke(results)
        return results.first()
    }

    private fun emptyComposeView(text: String): ComposeView = ComposeView(
        rev = 1uL,
        compose = 1uL,
        kind = ComposeKind.NEW,
        source = 0uL,
        account = 1uL,
        to = emptyList(),
        cc = emptyList(),
        bcc = emptyList(),
        subject = "",
        html = false,
        text = text,
        spans = emptyList(),
        paragraphs = emptyList(),
        pictures = emptyList(),
        selectionStart = text.length.toUInt(),
        selectionEnd = text.length.toUInt(),
        files = emptyList(),
        signature = "",
        quote = "",
        dirty = false,
    )

    private fun composerActions(onBody: (TextFieldValue) -> Unit): ComposerActions = ComposerActions(
        onClose = {},
        onDiscard = {},
        onSend = {},
        onSave = {},
        onNoticeShown = {},
        onFrom = {},
        onSubject = {},
        onBody = onBody,
        onFormat = {},
    )

    private companion object {
        const val BOX_TAG = "caret-audit-box"
        const val CAPPED_MAX_LINES = 6
        const val CAPPED_LINES = 12
        const val TARGET_LINE_INDEX = 4
        const val PARAGRAPH_WORDS = 90
        const val SCROLL_LINES = 28
        const val PANE_LINES = 12
        const val SWIPE_COUNT = 4
        const val TOLERANCE_PX = 24f
        val CAPPED_BOX_HEIGHT = 100.dp
        val WIDE_WIDTH = 360.dp
        val NARROW_WIDTH = 160.dp
        val REFLOW_HEIGHT = 560.dp
        val TALL_HEIGHT = 440.dp
        val SHRUNK_HEIGHT = 220.dp
        val OUTLINED_TOP_PAD = 24.dp
    }
}
