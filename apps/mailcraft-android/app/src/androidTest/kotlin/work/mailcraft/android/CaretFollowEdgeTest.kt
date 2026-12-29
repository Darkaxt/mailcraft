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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.click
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
 * (The fork: issue #116.) Edge-case device tests for internal drag scroll sync, selection-start
 * following, and wrapping Subject caret following.
 */
@RunWith(AndroidJUnit4::class)
class CaretFollowEdgeTest {
    @get:Rule
    val compose: ComposeTestRule = createEmptyComposeRule()

    @Test
    fun cappedFieldDragToTopThenType() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        var text by remember { mutableStateOf("") }
                        Box(modifier = Modifier.fillMaxWidth().height(DRAG_BOX_HEIGHT).testTag(BOX_TAG)) {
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
            repeat(SWIPE_COUNT) {
                field.performTouchInput { swipeDown() }
                compose.waitForIdle()
            }
            val layoutBefore = textLayoutOf(field)
            val line5Offset = layoutBefore.getLineStart(TARGET_LINE_INDEX)
            field.performTextInputSelection(TextRange(line5Offset))
            compose.waitForIdle()
            field.performTextInput("x")
            compose.waitForIdle()
            val box = compose.onNodeWithTag(BOX_TAG).fetchSemanticsNode().boundsInRoot
            val node = field.fetchSemanticsNode()
            val layout = textLayoutOf(field)
            val caret = node.config[SemanticsProperties.TextSelectionRange].end
            val cursor = layout.getCursorRect(caret)
            val topPadPx = with(compose.density) { OUTLINED_TOP_PAD.toPx() }
            val caretTop = node.positionInRoot.y + topPadPx + cursor.top
            val caretBottom = node.positionInRoot.y + topPadPx + cursor.bottom
            assertTrue(
                "dragged capped field caret outside box: top=$caretTop bottom=$caretBottom " +
                    "box=${box.top}..${box.bottom}",
                caretTop >= box.top - TOLERANCE_PX && caretBottom <= box.bottom + TOLERANCE_PX,
            )
        }
    }

    @Test
    fun bodySelectionStartDragFollowsStart() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        var body by remember { mutableStateOf(TextFieldValue("")) }
                        val view = remember(body.text) { emptyComposeView(body.text) }
                        Box(modifier = Modifier.fillMaxWidth().height(LOW_HEIGHT).testTag(BOX_TAG)) {
                            ComposerScreen(
                                texts = EnglishTexts,
                                ui = ComposeUi(view = view, body = body),
                                actions = composerActions(onBody = { body = it }),
                                pickers = ComposerPickers.None,
                            )
                        }
                    }
                }
            }
            compose.waitForIdle()
            val field = compose.onNode(hasContentDescription("Message"))
            field.performClick()
            val text = (1..LINE_COUNT).joinToString("\n") { "line $it" }
            field.performTextInput(text)
            compose.waitForIdle()
            field.performTextInputSelection(TextRange(text.length - 1, text.length))
            compose.waitForIdle()
            field.performTextInputSelection(TextRange(START_OFFSET, text.length))
            compose.waitForIdle()
            val box = compose.onNodeWithTag(BOX_TAG).fetchSemanticsNode().boundsInRoot
            val node = field.fetchSemanticsNode()
            val startRect = textLayoutOf(field).getCursorRect(START_OFFSET)
            val startTop = node.positionInRoot.y + startRect.top
            val startBottom = node.positionInRoot.y + startRect.bottom
            assertTrue(
                "selection start not visible: startTop=$startTop startBottom=$startBottom " +
                    "box=${box.top}..${box.bottom}",
                startTop >= box.top - TOLERANCE_PX && startBottom <= box.bottom + TOLERANCE_PX,
            )
        }
    }

    @Test
    fun subjectFollowsCaretWhenWrapping() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        var subject by remember { mutableStateOf("") }
                        val view = remember { emptyComposeView("") }
                        Box(modifier = Modifier.fillMaxWidth().height(SUBJECT_BOX_HEIGHT).testTag(BOX_TAG)) {
                            ComposerScreen(
                                texts = EnglishTexts,
                                ui = ComposeUi(view = view, subject = subject),
                                actions = composerActions(onSubject = { subject = it }),
                                pickers = ComposerPickers.None,
                            )
                        }
                    }
                }
            }
            compose.waitForIdle()
            val field = compose.onNode(hasContentDescription("Subject"))
            field.performTouchInput { click(Offset(centerX, centerY)) }
            val longSubject = "subject ".repeat(SUBJECT_WORDS)
            field.performTextInput(longSubject)
            compose.waitForIdle()
            val box = compose.onNodeWithTag(BOX_TAG).fetchSemanticsNode().boundsInRoot
            val node = field.fetchSemanticsNode()
            val cursor = textLayoutOf(field).getCursorRect(longSubject.length)
            val caretBottom = node.positionInRoot.y + cursor.bottom
            assertTrue(
                "wrapping subject caret below box: caretBottom=$caretBottom boxBottom=${box.bottom}",
                caretBottom <= box.bottom + TOLERANCE_PX,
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

    private fun composerActions(
        onSubject: (String) -> Unit = {},
        onBody: (TextFieldValue) -> Unit = {},
    ): ComposerActions = ComposerActions(
        onClose = {},
        onDiscard = {},
        onSend = {},
        onSave = {},
        onNoticeShown = {},
        onFrom = {},
        onSubject = onSubject,
        onBody = onBody,
        onFormat = {},
    )

    private companion object {
        const val BOX_TAG = "caret-edge-box"
        const val CAPPED_MAX_LINES = 6
        const val CAPPED_LINES = 12
        const val SWIPE_COUNT = 3
        const val TARGET_LINE_INDEX = 4
        const val LINE_COUNT = 18
        const val START_OFFSET = 2
        const val SUBJECT_WORDS = 55
        const val TOLERANCE_PX = 24f
        val DRAG_BOX_HEIGHT = 100.dp
        val LOW_HEIGHT = 260.dp
        val SUBJECT_BOX_HEIGHT = 180.dp
        val OUTLINED_TOP_PAD = 24.dp
    }
}
