// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import androidx.activity.compose.BackHandler
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.remember

// (The fork: with several panes more than one thing is open at a time, and Back must close the last of them.)

/** The message being written lies over the whole app: nothing under it is on screen. */
internal val LocalCovered = compositionLocalOf { false }

/** The folders are open over this: they close before anything under them does. */
internal val LocalUnderDrawer = compositionLocalOf { false }

/**
 * Back while something is [open]. Of all that is open, what was opened last closes first: a handler that is
 * only switched on would keep the place it had when its screen was first drawn. What is covered does not
 * answer, but keeps its place for when it is uncovered.
 */
@Composable
internal fun BackWhile(open: Boolean, onBack: () -> Unit) {
    if (open) BackHandler(enabled = !LocalCovered.current && !LocalUnderDrawer.current, onBack = onBack)
}

/**
 * Back through where the owner has been ([nav]). Gone somewhere beside a message being written ([composing]),
 * it leads from there before it closes that message.
 */
@Composable
internal fun BackSteps(nav: NavState, composing: Boolean, onBack: () -> Unit) {
    val more = nav.back() != null
    BackHandler(enabled = more, onBack = onBack)
    val since = remember(composing) { nav }
    BackWhile(composing && more && nav != since, onBack)
}
