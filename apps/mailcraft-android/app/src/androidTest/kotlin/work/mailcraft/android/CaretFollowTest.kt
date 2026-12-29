// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
@file:OptIn(ExperimentalTestApi::class)

package work.mailcraft.android

import android.os.Handler
import android.os.Looper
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
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextInputSelection
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.mailcraft_mobile.ComposeKind
import uniffi.mailcraft_mobile.ComposeView

/**
 * (The fork: issue #116.) Verifies caret-following in low containers (message body, task notes,
 * capped multiline notes), late/truncated string callers, and room shrink-grow-shrink tracking.
 */
@RunWith(AndroidJUnit4::class)
class CaretFollowTest {
    @get:Rule
    val compose: ComposeTestRule = createEmptyComposeRule()

    @Test
    fun messageBodyFollowsCaretInLowContainer() {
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
                                actions = ComposerActions.None.copy(onBody = { body = it }),
                                pickers = ComposerPickers.None,
                            )
                        }
                    }
                }
            }
            compose.waitForIdle()
            val field = compose.onNode(hasContentDescription("Message"))
            field.performClick()
            field.performTextInput(manyLines("line", LINE_COUNT))
            compose.waitForIdle()
            val box = compose.onNodeWithTag(BOX_TAG).fetchSemanticsNode().boundsInRoot
            val node = field.fetchSemanticsNode()
            val caretBottom = node.positionInRoot.y + node.size.height
            assertTrue(
                "message body caret fell outside visible box: caretBottom=$caretBottom boxBottom=${box.bottom}",
                caretBottom <= box.bottom + CARET_TOLERANCE_PX,
            )
        }
    }

    @Test
    fun taskNotesFollowsCaretInLowContainer() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        var draft by remember {
                            mutableStateOf(
                                TaskDraft(
                                    id = null,
                                    title = "Plan",
                                    notes = "",
                                    due = null,
                                    important = false,
                                    account = 1uL,
                                ),
                            )
                        }
                        Box(modifier = Modifier.fillMaxWidth().height(LOW_HEIGHT).testTag(BOX_TAG)) {
                            EditorPane(
                                texts = EnglishTexts,
                                data = TasksData(state = TasksState.Loading, editor = DraftState.Ready(draft)),
                                actions = EditorActions(onDraft = { draft = it }),
                                showBack = false,
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                    }
                }
            }
            compose.waitForIdle()
            val field = compose.onNode(hasSetTextAction() and hasText("Notes"))
            field.performClick()
            field.performTextInput(manyLines("note", LINE_COUNT))
            compose.waitForIdle()
            val box = compose.onNodeWithTag(BOX_TAG).fetchSemanticsNode().boundsInRoot
            val node = field.fetchSemanticsNode()
            val padPx = with(compose.density) { OUTLINED_BOTTOM_PAD.toPx() }
            val caretBottom = node.positionInRoot.y + node.size.height - padPx
            assertTrue(
                "task notes caret fell outside visible box: caretBottom=$caretBottom boxBottom=${box.bottom}",
                caretBottom <= box.bottom + CARET_TOLERANCE_PX,
            )
        }
    }

    @Test
    fun cappedFieldFollowsCaretEndAndStart() {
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
            field.performTextInput(manyLines("row", CAPPED_LINES))
            compose.waitForIdle()
            val box = compose.onNodeWithTag(BOX_TAG).fetchSemanticsNode().boundsInRoot
            val atEnd = field.fetchSemanticsNode()
            val padPx = with(compose.density) { OUTLINED_BOTTOM_PAD.toPx() }
            val endBottom = atEnd.positionInRoot.y + atEnd.size.height - padPx
            assertTrue(
                "capped field end caret below box: endBottom=$endBottom boxBottom=${box.bottom}",
                endBottom <= box.bottom + CARET_TOLERANCE_PX,
            )
            field.performTextInputSelection(TextRange(0))
            compose.waitForIdle()
            val atStart = field.fetchSemanticsNode()
            val topPadPx = with(compose.density) { OUTLINED_TOP_PAD.toPx() }
            val startTop = atStart.positionInRoot.y + topPadPx
            assertTrue(
                "capped field start caret above box: startTop=$startTop boxTop=${box.top}",
                startTop >= box.top - CARET_TOLERANCE_PX,
            )
        }
    }

    @Test
    fun lateAndTruncatedCallerKeepsCaret() {
        val main = Handler(Looper.getMainLooper())
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        var lateText by remember { mutableStateOf("") }
                        var cappedText by remember { mutableStateOf("") }
                        Column {
                            CaretOutlinedField(
                                value = lateText,
                                onValueChange = { next -> main.post { lateText = next } },
                                label = "Late",
                                modifier = Modifier.fillMaxWidth(),
                            )
                            CaretOutlinedField(
                                value = cappedText,
                                onValueChange = { next -> cappedText = next.take(MAX_LEN) },
                                label = "Capped",
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                    }
                }
            }
            compose.waitForIdle()
            val late = compose.onNode(hasSetTextAction() and hasText("Late"))
            late.performClick()
            "abcd".forEach { ch ->
                late.performTextInput(ch.toString())
                compose.waitForIdle()
            }
            val lateNode = late.fetchSemanticsNode()
            assertEquals("abcd", lateNode.config[SemanticsProperties.EditableText].text)
            assertEquals(TextRange(FOUR), lateNode.config[SemanticsProperties.TextSelectionRange])

            val capped = compose.onNode(hasSetTextAction() and hasText("Capped"))
            capped.performClick()
            "abcdef".forEach { ch ->
                capped.performTextInput(ch.toString())
                compose.waitForIdle()
            }
            val cappedNode = capped.fetchSemanticsNode()
            assertEquals("abc", cappedNode.config[SemanticsProperties.EditableText].text)
            assertEquals(TextRange(MAX_LEN), cappedNode.config[SemanticsProperties.TextSelectionRange])
        }
    }

    @Test
    fun roomTrackerShrinkGrowShrink() {
        val tracker = RoomTracker(ROOM_FULL)
        assertFalse(tracker.isShrink(ROOM_FULL))
        assertTrue(tracker.isShrink(ROOM_KEYBOARD))
        tracker.commit(ROOM_KEYBOARD)
        tracker.onGrow(ROOM_FULL)
        assertFalse(tracker.isShrink(ROOM_FULL))
        assertTrue(tracker.isShrink(ROOM_KEYBOARD))
    }

    private fun manyLines(prefix: String, count: Int): String =
        (1..count).joinToString("\n") { "$prefix $it" }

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

    private fun ComposerActions.copy(onBody: (TextFieldValue) -> Unit): ComposerActions =
        ComposerActions(
            onClose = onClose,
            onDiscard = onDiscard,
            onSend = onSend,
            onSave = onSave,
            onNoticeShown = onNoticeShown,
            onFrom = onFrom,
            onSubject = onSubject,
            onBody = onBody,
            onFormat = onFormat,
            lines = lines,
            files = files,
            onSkippedDismissed = onSkippedDismissed,
        )

    private companion object {
        const val BOX_TAG = "caret-follow-box"
        const val LINE_COUNT = 18
        const val CAPPED_MAX_LINES = 6
        const val CAPPED_LINES = 12
        const val MAX_LEN = 3
        const val FOUR = 4
        const val ROOM_FULL = 1000
        const val ROOM_KEYBOARD = 500
        const val CARET_TOLERANCE_PX = 24f
        val LOW_HEIGHT = 260.dp
        val CAPPED_BOX_HEIGHT = 120.dp
        val OUTLINED_BOTTOM_PAD = 16.dp
        val OUTLINED_TOP_PAD = 24.dp
    }
}
