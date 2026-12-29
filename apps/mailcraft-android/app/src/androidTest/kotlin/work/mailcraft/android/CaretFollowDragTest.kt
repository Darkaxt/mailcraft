// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
@file:OptIn(ExperimentalTestApi::class)

package work.mailcraft.android

import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInputSelection
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * (The fork: issue #122.) Holding a word in capped notes, then dragging, grows the selection both ways, while
 * a plain swipe still scrolls the notes.
 */
@RunWith(AndroidJUnit4::class)
class CaretFollowDragTest {
    @get:Rule
    val compose: ComposeTestRule = createEmptyComposeRule()

    @Test
    fun cappedNotesHoldAndDragGrowsTheSelectionBothWays() {
        val sample = (1..NOTES_LINES).joinToString("\n") { "alpha beta gamma delta line $it" }
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity -> activity.setContent { MaterialTheme { Notes(sample) } } }
            compose.waitForIdle()
            val field = compose.onNode(hasSetTextAction() and hasText("Notes"))
            field.performClick()
            val middle = TextRange(sample.indexOf("line $MIDDLE_LINE"))

            for (step in listOf(-DRAG_STEP, DRAG_STEP)) {
                field.performTextInputSelection(middle)
                compose.waitForIdle()
                val before = scrollOf(field)
                val selected = holdAndDrag(field, step)
                val lines = sample.substring(selected.min, selected.max).count { it == '\n' }
                val moved = scrollOf(field) - before
                val report = "step=$step selected=$selected lines=$lines scrolled=$moved"
                assertTrue("hold and drag did not grow the selection: $report", lines >= CAPPED_MAX_LINES)
                assertTrue("the notes did not follow the drag: $report", moved * step.value > 0f)
            }

            val selected = selectionOf(field)
            val before = scrollOf(field)
            field.performTouchInput {
                val from = Offset(WORD_X.toPx(), centerY)
                swipe(from, from + Offset(0f, SWIPE.toPx()), SWIPE_MS)
            }
            compose.waitForIdle()
            assertTrue("a swipe did not scroll the notes: $before -> ${scrollOf(field)}", scrollOf(field) < before)
            assertEquals("a swipe changed the selection", selected, selectionOf(field))
        }
    }

    @Composable
    private fun Notes(sample: String) {
        var text by remember { mutableStateOf(sample) }
        Column(modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
            Spacer(modifier = Modifier.height(ABOVE_NOTES))
            CaretOutlinedField(
                value = text,
                onValueChange = { text = it },
                label = "Notes",
                modifier = Modifier.fillMaxWidth(),
                config = OutlinedFieldConfig(minLines = 2, maxLines = CAPPED_MAX_LINES),
            )
        }
    }

    private fun holdAndDrag(field: SemanticsNodeInteraction, step: Dp): TextRange {
        field.performTouchInput {
            down(Offset(WORD_X.toPx(), centerY))
            // (An event ends the wait: time added after the last one is not waited for.)
            move(viewConfiguration.longPressTimeoutMillis + LONG_PRESS_EXTRA_MS)
        }
        compose.waitForIdle()
        assertEquals("the held word is selected", WORD_LENGTH, selectionOf(field).length)
        repeat(DRAG_STEPS) {
            field.performTouchInput { moveBy(Offset(0f, step.toPx())) }
            compose.waitForIdle()
        }
        field.performTouchInput { up() }
        compose.waitForIdle()
        return selectionOf(field)
    }

    private fun selectionOf(field: SemanticsNodeInteraction): TextRange =
        field.fetchSemanticsNode().config[SemanticsProperties.TextSelectionRange]

    private fun scrollOf(field: SemanticsNodeInteraction): Float =
        field.fetchSemanticsNode().config.getOrNull(SemanticsProperties.VerticalScrollAxisRange)?.value?.invoke() ?: 0f

    private companion object {
        const val CAPPED_MAX_LINES = 6
        const val NOTES_LINES = 40
        const val MIDDLE_LINE = 20
        const val WORD_LENGTH = 5
        const val DRAG_STEPS = 12
        const val LONG_PRESS_EXTRA_MS = 150L
        const val SWIPE_MS = 120L
        val DRAG_STEP = 16.dp
        val SWIPE = 60.dp
        val WORD_X = 30.dp
        val ABOVE_NOTES = 240.dp
    }
}
