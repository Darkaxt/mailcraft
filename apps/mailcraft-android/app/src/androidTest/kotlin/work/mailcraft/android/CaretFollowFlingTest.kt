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
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * (The fork: issue #120.) Verifies that flinging a focused short field off the top or bottom of a
 * scrolling page (coasting after finger-up) does not pull the reader back, typing afterwards does
 * bring the caret back, and a real pane shrink that hides a short field completely reveals it.
 */
@RunWith(AndroidJUnit4::class)
class CaretFollowFlingTest {
    @get:Rule
    val compose: ComposeTestRule = createEmptyComposeRule()

    @Test
    fun shortFieldFlingUpStaysOffScreen() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        var text by remember { mutableStateOf("Short reply") }
                        Box(modifier = Modifier.fillMaxWidth().height(BOX_HEIGHT).testTag(BOX_TAG)) {
                            Column(modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
                                Spacer(modifier = Modifier.height(TOP_OFFSET))
                                CaretOutlinedField(
                                    value = text,
                                    onValueChange = { text = it },
                                    label = "Reply",
                                    modifier = Modifier.fillMaxWidth(),
                                )
                                Spacer(modifier = Modifier.height(LONG_SPACER))
                            }
                        }
                    }
                }
            }
            compose.waitForIdle()
            val field = compose.onNode(hasSetTextAction() and hasText("Reply"))
            field.performClick()
            compose.waitForIdle()
            compose.onNodeWithTag(BOX_TAG).performTouchInput {
                swipeUp(startY = bottom - EDGE_PX, endY = bottom - FLICK_PX, durationMillis = FLICK_MS)
            }
            compose.waitForIdle()
            val box = compose.onNodeWithTag(BOX_TAG).fetchSemanticsNode().boundsInRoot
            val node = field.fetchSemanticsNode()
            val fieldBottom = node.positionInRoot.y + node.size.height
            assertTrue(
                "fling up pulled focused short field back: fieldBottom=$fieldBottom boxTop=${box.top}",
                fieldBottom < box.top,
            )
        }
    }

    @Test
    fun shortFieldFlingDownStaysOffScreen() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        var text by remember { mutableStateOf("Short reply") }
                        val scroll = rememberScrollState()
                        LaunchedEffect(Unit) { scroll.scrollTo(scroll.maxValue) }
                        Box(modifier = Modifier.fillMaxWidth().height(BOX_HEIGHT).testTag(BOX_TAG)) {
                            Column(modifier = Modifier.fillMaxSize().verticalScroll(scroll)) {
                                Spacer(modifier = Modifier.height(LONG_SPACER))
                                CaretOutlinedField(
                                    value = text,
                                    onValueChange = { text = it },
                                    label = "Reply",
                                    modifier = Modifier.fillMaxWidth(),
                                )
                                Spacer(modifier = Modifier.height(TOP_OFFSET))
                            }
                        }
                    }
                }
            }
            compose.waitForIdle()
            val field = compose.onNode(hasSetTextAction() and hasText("Reply"))
            field.performClick()
            compose.waitForIdle()
            compose.onNodeWithTag(BOX_TAG).performTouchInput {
                swipeDown(startY = top + EDGE_PX, endY = top + FLICK_PX, durationMillis = FLICK_MS)
            }
            compose.waitForIdle()
            val box = compose.onNodeWithTag(BOX_TAG).fetchSemanticsNode().boundsInRoot
            val node = field.fetchSemanticsNode()
            assertTrue(
                "fling down pulled focused short field back: fieldTop=${node.positionInRoot.y} boxBottom=${box.bottom}",
                node.positionInRoot.y > box.bottom,
            )
        }
    }

    @Test
    fun typingAfterFlingUpBringsCaretBack() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        var text by remember { mutableStateOf("Short reply") }
                        Box(modifier = Modifier.fillMaxWidth().height(BOX_HEIGHT).testTag(BOX_TAG)) {
                            Column(modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
                                Spacer(modifier = Modifier.height(TOP_OFFSET))
                                CaretOutlinedField(
                                    value = text,
                                    onValueChange = { text = it },
                                    label = "Reply",
                                    modifier = Modifier.fillMaxWidth(),
                                )
                                Spacer(modifier = Modifier.height(LONG_SPACER))
                            }
                        }
                    }
                }
            }
            compose.waitForIdle()
            val field = compose.onNode(hasSetTextAction() and hasText("Reply"))
            field.performClick()
            compose.waitForIdle()
            compose.onNodeWithTag(BOX_TAG).performTouchInput {
                swipeUp(startY = bottom - EDGE_PX, endY = bottom - FLICK_PX, durationMillis = FLICK_MS)
            }
            compose.waitForIdle()
            val box = compose.onNodeWithTag(BOX_TAG).fetchSemanticsNode().boundsInRoot
            val away = field.fetchSemanticsNode()
            assertTrue("field did not leave box before typing", away.positionInRoot.y + away.size.height < box.top)
            field.performTextInput("a")
            compose.waitForIdle()
            val node = field.fetchSemanticsNode()
            val caret = node.config[SemanticsProperties.TextSelectionRange].end
            val cursor = textLayoutOf(field).getCursorRect(caret)
            val topPadPx = with(compose.density) { OUTLINED_TOP_PAD.toPx() }
            val caretTop = node.positionInRoot.y + topPadPx + cursor.top
            val caretBottom = node.positionInRoot.y + topPadPx + cursor.bottom
            assertTrue(
                "typing did not bring caret back: top=$caretTop bottom=$caretBottom box=${box.top}..${box.bottom}",
                caretTop >= box.top - TOLERANCE_PX && caretBottom <= box.bottom + TOLERANCE_PX,
            )
        }
    }

    @Test
    fun paneShrinkHidingShortFieldCompletelyRevealsCaret() {
        val low = mutableStateOf(false)
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        var text by remember { mutableStateOf("Short note") }
                        val boxHeight = if (low.value) SHRUNK_HEIGHT else TALL_HEIGHT
                        Box(modifier = Modifier.fillMaxWidth().height(boxHeight).testTag(BOX_TAG)) {
                            Column(modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
                                Spacer(modifier = Modifier.height(ABOVE_FIELD_SPACER))
                                CaretOutlinedField(
                                    value = text,
                                    onValueChange = { text = it },
                                    label = "Note",
                                    modifier = Modifier.fillMaxWidth(),
                                )
                            }
                        }
                    }
                }
            }
            compose.waitForIdle()
            val field = compose.onNode(hasSetTextAction() and hasText("Note"))
            field.performClick()
            compose.waitForIdle()
            low.value = true
            compose.waitForIdle()
            val box = compose.onNodeWithTag(BOX_TAG).fetchSemanticsNode().boundsInRoot
            val node = field.fetchSemanticsNode()
            val caret = node.config[SemanticsProperties.TextSelectionRange].end
            val cursor = textLayoutOf(field).getCursorRect(caret)
            val topPadPx = with(compose.density) { OUTLINED_TOP_PAD.toPx() }
            val caretTop = node.positionInRoot.y + topPadPx + cursor.top
            val caretBottom = node.positionInRoot.y + topPadPx + cursor.bottom
            assertTrue(
                "pane shrink did not reveal short field caret: top=$caretTop bottom=$caretBottom " +
                    "box=${box.top}..${box.bottom}",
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

    private companion object {
        const val BOX_TAG = "caret-fling-box"
        const val EDGE_PX = 20f
        const val FLICK_PX = 160f
        const val FLICK_MS = 45L
        const val TOLERANCE_PX = 24f
        val BOX_HEIGHT = 260.dp
        val TOP_OFFSET = 140.dp
        val LONG_SPACER = 1600.dp
        val ABOVE_FIELD_SPACER = 260.dp
        val TALL_HEIGHT = 420.dp
        val SHRUNK_HEIGHT = 180.dp
        val OUTLINED_TOP_PAD = 24.dp
    }
}
