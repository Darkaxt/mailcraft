// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import android.content.Intent
import android.net.Uri
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.printToString
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * (The fork: issue #123.) Verifies that an open message and what was just typed into it survive
 * Android building the window again (`ActivityScenario.recreate`), and that the opening `mailto:`
 * intent is not taken up a second time.
 */
@RunWith(AndroidJUnit4::class)
class WindowRecreateTest {
    @get:Rule
    val compose: ComposeTestRule = createEmptyComposeRule()

    @Test
    fun composerSurvivesWindowRecreate() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val intent = Intent(context, MainActivity::class.java)
            .setAction(Intent.ACTION_SENDTO)
            .setData(Uri.parse(MAILTO))
        ActivityScenario.launch<MainActivity>(intent).use { scenario ->
            waitFor(hasContentDescription("Message"))
            compose.onAllNodes(hasContentDescription("Message")).onFirst().performClick()
            compose.onAllNodes(hasContentDescription("Message")).onFirst().performTextInput(TYPED)
            waitFor(hasText(TYPED, substring = true))

            // Recreate immediately, before the autosave delay can fire.
            scenario.recreate()

            waitFor(hasContentDescription("Message"))
            waitFor(hasText(TYPED, substring = true))
            waitFor(hasText(SUBJECT, substring = true))
            assertTrue(
                "opening mailto: intent must not be taken up again on recreate",
                compose.onAllNodes(hasText(BUSY_PREFIX, substring = true)).fetchSemanticsNodes().isEmpty(),
            )

            // Close the message to verify close still works after recreate and leave no open composer.
            compose.onAllNodes(hasContentDescription("Close and keep as draft")).onFirst().performClick()
            compose.waitUntil(UI_WAIT) {
                compose.onAllNodes(hasContentDescription("Message")).fetchSemanticsNodes().isEmpty()
            }
        }
    }

    private fun waitFor(matcher: SemanticsMatcher) {
        try {
            compose.waitUntil(UI_WAIT) { compose.onAllNodes(matcher).fetchSemanticsNodes().isNotEmpty() }
        } catch (timeout: ComposeTimeoutException) {
            val shown = runCatching { compose.onAllNodes(isRoot()).onFirst().printToString(maxDepth = Int.MAX_VALUE) }
            val secs = UI_WAIT / MS_PER_SEC
            val said = "${matcher.description} not shown after $secs s; the window:\n${shown.getOrNull()}"
            throw AssertionError(said, timeout)
        }
    }

    private companion object {
        const val SUBJECT = "Recreate check"
        const val MAILTO = "mailto:ada@example.org?subject=Recreate%20check"
        const val TYPED = "Words typed right before window recreate"
        const val BUSY_PREFIX = "Finish or close the message"
        const val UI_WAIT = 30_000L
        const val MS_PER_SEC = 1_000L
    }
}
