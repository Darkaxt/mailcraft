// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import android.app.Activity
import android.app.Instrumentation
import android.content.Intent
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.system.ErrnoException
import android.system.Os
import android.system.OsConstants
import android.view.KeyEvent
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.isNotEnabled
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performTextInput
import androidx.test.core.app.ActivityScenario
import java.io.File
import java.io.FileDescriptor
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
    private val file = SlowFile(File(instrumentation.targetContext.cacheDir, "folded-figures.txt"))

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
        file.close()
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
        closesTheFoldersFirst()
        to(COVER)
        shows(hasText(body, substring = true))
        mark("end")
        window.onActivity { assertSame("the window is not made again", first, it) }
    }

    /** The folders opened over the message: Back closes them, and the message stays. */
    private fun closesTheFoldersFirst() {
        compose.onAllNodes(hasContentDescription("Menu")).onFirst().performClick()
        shows(hasText(FOLDERS_FOOT))
        instrumentation.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK)
        compose.waitUntil("Back closes the folders", WAIT) { isGone(hasText(FOLDERS_FOOT)) }
        shows(hasText(body, substring = true))
    }

    /**
     * With an answer half written ([written] finds it): kept through folds, and through one while a file is
     * read. The file gives nothing until the phone is folded, and the answer can't be sent before it is in.
     */
    fun writes(written: SemanticsMatcher) {
        to(SIDEWAYS)
        shows(written)
        val picker = Picker(file.make())
        instrumentation.addMonitor(picker)
        try {
            compose.onAllNodes(hasContentDescription("Attach a file")).onFirst().performClick()
            compose.waitUntil("the file is being read", WAIT) { file.isRead() }
            to(COVER)
            shows(hasText("Send") and isNotEnabled())
            assertEquals("the file isn't in yet", 0, seen(hasText(ATTACHED, substring = true)))
            file.give("The figures.")
            shows(hasText(ATTACHED, substring = true))
            shows(hasText("Send") and isEnabled())
            shows(written)
        } finally {
            instrumentation.removeMonitor(picker)
        }
    }

    /** In the list: a search typed beside the message that a fold then puts alone, the place, a search running. */
    fun keepsTheList() {
        to(SIDEWAYS)
        search()
        to(COVER)
        shows(hasText(body, substring = true))
        compose.onAllNodes(hasContentDescription("Back")).onFirst().performClick()
        shows(hasSetTextAction() and hasText(SEARCHED))
        shows(hasText(subject))
        compose.onAllNodes(hasContentDescription("Clear search")).onFirst().performClick()
        compose.waitUntil(WAIT) { isGone(hasSetTextAction()) }
        // (A list has no such row until the whole of it is back.)
        compose.waitUntil("the whole list is back", WAIT) {
            runCatching { compose.onAllNodes(hasScrollToIndexAction()).onLast().performScrollToIndex(FAR) }.isSuccess
        }
        compose.waitUntil(WAIT) { isGone(hasText(subject)) }
        to(SIDEWAYS)
        assertTrue("the list has not jumped to its top", isGone(hasText(subject)))
        to(COVER)
        assertTrue("nor when folded shut", isGone(hasText(subject)))
        search()
        to(SIDEWAYS)
        shows(hasText(subject))
        shows(hasSetTextAction() and hasText(SEARCHED))
        to(COVER)
        shows(hasSetTextAction() and hasText(SEARCHED))
        compose.onAllNodes(hasContentDescription("Clear search")).onFirst().performClick()
    }

    private fun search() {
        compose.onAllNodes(hasContentDescription("Search mail")).onFirst().performClick()
        shows(hasSetTextAction())
        compose.onAllNodes(hasSetTextAction()).onFirst().performTextInput(SEARCHED)
    }

    private fun shows(matcher: SemanticsMatcher) =
        compose.waitUntil("${matcher.description} is shown", WAIT) { !isGone(matcher) }

    private fun isGone(matcher: SemanticsMatcher) = seen(matcher) == 0

    /** How many rows of the list are on show for the open message: a row is what can be clicked and has its subject. */
    private fun listed() = seen(hasText(subject) and hasClickAction())

    /** How many of what [matcher] finds are on the screen: not the shut drawer's, nor a pane's that is out of sight. */
    private fun seen(matcher: SemanticsMatcher) = compose.onAllNodes(matcher).fetchSemanticsNodes()
        .count { it.layoutInfo.isPlaced && !it.boundsInWindow.isEmpty }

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

        /** What a file without a name of its own is called in the message. */
        const val ATTACHED = "attachment"

        /** Always in sight at the foot of the folders' own pane, and nowhere else in Mail. */
        private const val FOLDERS_FOOT = "Add account"
        private const val SEARCHED = "Quarterly"
        private const val FAR = 20
    }
}

/**
 * A file that a picker hands over and that gives nothing until it is told to: a pipe in the app's own cache.
 * Its reader waits in the open, which is also how the test knows that the reading has begun.
 */
private class SlowFile(private val path: File) {
    private var end: FileDescriptor? = null

    fun make(): Uri {
        path.delete()
        Os.mkfifo(path.path, OsConstants.S_IRUSR or OsConstants.S_IWUSR)
        return Uri.fromFile(path)
    }

    /** Whether the app has the file open: a pipe can be opened for writing, without waiting, only then. */
    fun isRead(): Boolean {
        if (end == null) {
            end = try {
                Os.open(path.path, OsConstants.O_WRONLY or OsConstants.O_NONBLOCK, 0)
            } catch (nobody: ErrnoException) {
                if (nobody.errno != OsConstants.ENXIO) throw nobody
                null
            }
        }
        return end != null
    }

    fun give(text: String) {
        val bytes = text.toByteArray()
        Os.write(checkNotNull(end) { "nobody reads it" }, bytes, 0, bytes.size)
        close()
    }

    fun close() {
        end?.let(Os::close)
        end = null
        path.delete()
    }
}
