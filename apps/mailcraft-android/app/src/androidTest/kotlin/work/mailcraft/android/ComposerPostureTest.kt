// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
@file:OptIn(ExperimentalTestApi::class)

package work.mailcraft.android

import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.Density
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.mailcraft_mobile.ComposeKind
import uniffi.mailcraft_mobile.ComposeView

/**
 * (The fork: issue #121.) A message being written shows above a hinge that lies across while the keyboard is
 * up, however that posture is reached; and the side of a fold that the app stands on is as right.
 */
@RunWith(AndroidJUnit4::class)
class ComposerPostureTest {
    @get:Rule
    val compose: ComposeTestRule = createEmptyComposeRule()

    private val fold = mutableStateOf<Fold?>(null)
    private val imeSeen = mutableIntStateOf(0)
    private var imeWanted = 0

    @Test
    fun composerShowsAboveTheHingeWithTheKeyboardUp() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            val window = show(scenario) { WrittenMessage() }
            val high = (window.height * KEYBOARD_SHARE).toInt()
            val across = foldAt(window.height / 2, upright = false)
            val upright = foldAt(window.width / 2, upright = true)
            val wrong = mutableListOf<String>()

            setKeyboard(scenario, high)
            foldTo(across)
            wrong += hiddenParts("flat with the keyboard, then folded", across)

            foldTo(upright)
            foldTo(across)
            wrong += hiddenParts("turned from an upright hinge", across)

            setKeyboard(scenario, 0)
            foldTo(null)
            foldTo(across)
            setKeyboard(scenario, high)
            wrong += hiddenParts("folded, then tapped", across)
            assertEquals("parts of the message out of sight", "", wrong.joinToString("\n"))

            val field = compose.onNode(hasSetTextAction() and hasContentDescription("Message"))
            field.performTextInput((1..BODY_LINES).joinToString("\n") { "line $it" })
            compose.waitForIdle()
            val node = field.fetchSemanticsNode()
            val caret = textLayoutOf(field).getCursorRect(node.config[SemanticsProperties.TextSelectionRange].end)
            val caretBottom = node.positionInRoot.y + caret.bottom
            assertTrue(
                "the caret is not in sight: bottom=$caretBottom hinge=${across.from} window=$window",
                caretBottom > 0f && caretBottom <= across.from + TOLERANCE_PX,
            )
        }
    }

    @Test
    fun oneSideOfAFoldTakesOnlyTheKeyboardThatReachesIt() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            val window = show(scenario) { Box(modifier = Modifier.fillMaxSize().imePadding().testTag(PANE_TAG)) }
            val high = (window.height * KEYBOARD_SHARE).toInt()
            val keyboardTop = window.height - high
            setKeyboard(scenario, high)
            assertEquals("flat", keyboardTop, paneBottom(), TOLERANCE_PX)
            foldTo(foldAt(window.height * LOW_FOLD_SHARE, upright = false))
            assertEquals("above a low fold", keyboardTop, paneBottom(), TOLERANCE_PX)
            foldTo(null)
            assertEquals("flat again", keyboardTop, paneBottom(), TOLERANCE_PX)
        }
    }

    /** Shows [content] as the app does, in a window whose fold and keyboard are the test's; returns its bounds. */
    private fun show(scenario: ActivityScenario<MainActivity>, content: @Composable () -> Unit): Rect {
        scenario.onActivity { activity ->
            // (The emulator image may have no keyboard: the window is told of one.)
            ViewCompat.setOnApplyWindowInsetsListener(activity.window.decorView) { _, real ->
                WindowInsetsCompat.Builder(real)
                    .setInsets(WindowInsetsCompat.Type.ime(), Insets.of(0, 0, 0, imeWanted))
                    .setVisible(WindowInsetsCompat.Type.ime(), imeWanted > 0)
                    .build()
            }
            activity.setContent {
                imeSeen.intValue = WindowInsets.ime.getBottom(LocalDensity.current)
                // (So that each half of the window is wide enough for a pane.)
                CompositionLocalProvider(LocalDensity provides Density(DENSITY)) {
                    MaterialTheme {
                        Box(modifier = Modifier.fillMaxSize().testTag(WINDOW_TAG)) { WithScreen(fold.value, content) }
                    }
                }
            }
        }
        compose.waitForIdle()
        return compose.onNodeWithTag(WINDOW_TAG).fetchSemanticsNode().boundsInRoot
    }

    @Composable
    private fun WrittenMessage() {
        var body by remember { mutableStateOf(TextFieldValue("Hello body")) }
        val view = remember(body.text) { composeView(body.text) }
        ComposerScreen(
            texts = EnglishTexts,
            ui = ComposeUi(view = view, body = body, subject = "Hello subject"),
            actions = composerActions { body = it },
            pickers = ComposerPickers.None,
            modifier = Modifier.at(composerPlace(LocalScreen.current, keyboardUp())),
        )
    }

    private fun foldAt(middle: Float, upright: Boolean) =
        Fold(upright, from = middle.toInt() - HINGE_HALF_PX, to = middle.toInt() + HINGE_HALF_PX)

    private fun foldTo(to: Fold?) {
        fold.value = to
        compose.waitForIdle()
    }

    private fun setKeyboard(scenario: ActivityScenario<MainActivity>, height: Int) {
        scenario.onActivity { activity ->
            imeWanted = height
            activity.window.decorView.requestApplyInsets()
        }
        compose.waitUntil("the keyboard is $height high", WAIT_MS) { imeSeen.intValue == height }
        compose.waitForIdle()
    }

    /** The parts of the message that are not in sight above the hinge, each with where it is. */
    private fun hiddenParts(posture: String, hinge: Fold): List<String> =
        listOf("To", "Subject", "Message").mapNotNull { part ->
            val bounds = compose.onAllNodes(hasSetTextAction() and hasContentDescription(part))
                .fetchSemanticsNodes().firstOrNull()?.boundsInRoot ?: Rect.Zero
            val shown = bounds.height > 0f && bounds.bottom <= hinge.from + TOLERANCE_PX
            if (shown) null else "$posture: $part at $bounds, hinge ${hinge.from}, keyboard ${imeSeen.intValue}"
        }

    private fun paneBottom(): Float = compose.onNodeWithTag(PANE_TAG).fetchSemanticsNode().boundsInRoot.bottom

    private fun textLayoutOf(field: SemanticsNodeInteraction): TextLayoutResult {
        val results = mutableListOf<TextLayoutResult>()
        field.fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action?.invoke(results)
        return results.first()
    }

    private fun composeView(text: String): ComposeView = ComposeView(
        rev = 1uL,
        compose = 1uL,
        kind = ComposeKind.NEW,
        source = 0uL,
        account = 1uL,
        to = emptyList(),
        cc = emptyList(),
        bcc = emptyList(),
        subject = "Hello subject",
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
        const val WINDOW_TAG = "posture-window"
        const val PANE_TAG = "posture-pane"
        const val DENSITY = 2f
        const val KEYBOARD_SHARE = 0.42f
        const val LOW_FOLD_SHARE = 0.8f
        const val HINGE_HALF_PX = 10
        const val WAIT_MS = 10_000L
        const val TOLERANCE_PX = 24f
        const val BODY_LINES = 30
    }
}
