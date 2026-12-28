// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import android.app.Activity
import android.app.Instrumentation
import android.content.ContentValues
import android.content.Intent
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.MediaStore
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performTextInput
import androidx.test.core.app.ActivityScenario
import java.net.Socket
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue

/**
 * (The fork.) The end-to-end run's folding phone: the emulator's screen takes the sizes of a folding phone's
 * cover and inner screens, which reaches the window as folding one does. What the owner is in the middle of
 * is kept: the open message, the place in the list, the search and an answer being written.
 *
 * The stand-in's log is marked before and after a message is folded open and shut ([MARK]): the workflow
 * checks that nothing of a message was asked for twice, and that one message was sent.
 */
internal class Folds(
    private val compose: ComposeTestRule,
    private val instrumentation: Instrumentation,
    private val subject: String,
    private val body: String,
) {
    private var file: Uri? = null

    /** Gives the screen [size] (pixels at 420 to the inch), and waits until the app has drawn itself in it. */
    fun to(size: String) {
        shell("wm size $size")
        shell("wm density $DENSITY")
        val (width, _) = size.split('x').map { it.toInt() }
        compose.waitUntil(WAIT) { instrumentation.targetContext.resources.displayMetrics.widthPixels == width }
        compose.waitForIdle()
    }

    /** The screen as it was (settled, or the rule's own last step trips over it), and the file put on it gone. */
    fun close() {
        shell("wm size reset")
        shell("wm density reset")
        compose.waitForIdle()
        file?.let { instrumentation.targetContext.contentResolver.delete(it, null, null) }
    }

    /** With the message open: folded open both ways and shut, in the same window, with the panes there is room for. */
    fun reads(window: ActivityScenario<MainActivity>) {
        to(COVER)
        lateinit var first: Activity
        window.onActivity { first = it }
        shows(hasText(body, substring = true))
        assertEquals("one pane on the cover screen", 0, seen(hasText(FOLDERS_FOOT)) + listed())
        mark("start")
        to(SIDEWAYS)
        shows(hasText(body, substring = true))
        shows(hasText(FOLDERS_FOOT))
        assertEquals("the list is beside the message", 1, listed())
        to(UPRIGHT)
        shows(hasText(body, substring = true))
        assertEquals("two panes upright", 0, seen(hasText(FOLDERS_FOOT)))
        assertEquals("the list is beside the message", 1, listed())
        to(COVER)
        shows(hasText(body, substring = true))
        mark("end")
        window.onActivity { assertSame("the window is not made again", first, it) }
    }

    /** With an answer half written ([written] finds it): kept through folds, and through one while a file is read. */
    fun writes(written: SemanticsMatcher) {
        to(SIDEWAYS)
        shows(written)
        val picker = Picker(putFile())
        instrumentation.addMonitor(picker)
        try {
            compose.onAllNodes(hasContentDescription("Attach a file")).onFirst().performClick()
            to(COVER)
            shows(hasText(FILE, substring = true))
            shows(written)
        } finally {
            instrumentation.removeMonitor(picker)
        }
    }

    /** In the list: the place in it, and a search that is running. */
    fun keepsTheList() {
        compose.onAllNodes(hasContentDescription("Back")).onFirst().performClick()
        shows(hasText(subject))
        compose.onAllNodes(hasScrollToIndexAction()).onLast().performScrollToIndex(FAR)
        compose.waitUntil(WAIT) { isGone(hasText(subject)) }
        to(SIDEWAYS)
        assertTrue("the list has not jumped to its top", isGone(hasText(subject)))
        to(COVER)
        assertTrue("nor when folded shut", isGone(hasText(subject)))
        compose.onAllNodes(hasContentDescription("Search mail")).onFirst().performClick()
        shows(hasSetTextAction())
        compose.onAllNodes(hasSetTextAction()).onFirst().performTextInput(SEARCHED)
        to(SIDEWAYS)
        shows(hasText(subject))
        shows(hasSetTextAction() and hasText(SEARCHED))
        to(COVER)
        shows(hasSetTextAction() and hasText(SEARCHED))
        compose.onAllNodes(hasContentDescription("Clear search")).onFirst().performClick()
    }

    private fun shows(matcher: SemanticsMatcher) =
        compose.waitUntil("${matcher.description} is shown", WAIT) { !isGone(matcher) }

    private fun isGone(matcher: SemanticsMatcher) = seen(matcher) == 0

    /** How many rows of the list are on show for the open message: a row is what can be clicked and has its subject. */
    private fun listed() = seen(hasText(subject) and hasClickAction())

    /** How many of what [matcher] finds are on the screen: not the shut drawer's, nor a pane's that is out of sight. */
    private fun seen(matcher: SemanticsMatcher) = compose.onAllNodes(matcher).fetchSemanticsNodes()
        .count { it.layoutInfo.isPlaced && !it.boundsInWindow.isEmpty }

    /** A small text file of the app's own in Downloads, as the phone's picker would hand one over. */
    private fun putFile(): Uri {
        val resolver = instrumentation.targetContext.contentResolver
        val values = ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, FILE)
            put(MediaStore.Downloads.MIME_TYPE, "text/plain")
        }
        val made = checkNotNull(resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values))
        file = made
        checkNotNull(resolver.openOutputStream(made)).use { it.write("The figures.".toByteArray()) }
        return made
    }

    /** A line in the stand-in's log: it writes the path of each request, also of one it has nothing for. */
    private fun mark(what: String) = Socket("127.0.0.1", STAND_IN_PORT).use { socket ->
        socket.soTimeout = WAIT.toInt()
        val request = "GET /v1.0/$MARK-$what HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"
        socket.getOutputStream().apply { write(request.toByteArray()) }.flush()
        checkNotNull(socket.getInputStream().bufferedReader().readLine()) { "the stand-in took no mark" }
    }

    private fun shell(command: String) {
        ParcelFileDescriptor.AutoCloseInputStream(instrumentation.uiAutomation.executeShellCommand(command))
            .use { it.readBytes() }
    }

    /** The phone's own file picker, as far as the app sees it: it hands over [picked] at once. */
    private class Picker(private val picked: Uri) : Instrumentation.ActivityMonitor() {
        override fun onStartActivity(intent: Intent): Instrumentation.ActivityResult? {
            if (intent.action != Intent.ACTION_GET_CONTENT) return null
            return Instrumentation.ActivityResult(Activity.RESULT_OK, Intent().setData(picked))
        }
    }

    companion object {
        /** 411 by 960, 750 by 832 and 832 by 750 dp. */
        const val COVER = "1080x2520"
        const val UPRIGHT = "1968x2184"
        const val SIDEWAYS = "2184x1968"
        private const val DENSITY = 420
        private const val WAIT = 30_000L
        private const val STAND_IN_PORT = 8780
        private const val MARK = "fold-mark"
        private const val FILE = "folded-figures.txt"

        /** Always in sight at the foot of the folders' own pane, and nowhere else in Mail. */
        private const val FOLDERS_FOOT = "Add account"
        private const val SEARCHED = "Quarterly"
        private const val FAR = 20
    }
}
