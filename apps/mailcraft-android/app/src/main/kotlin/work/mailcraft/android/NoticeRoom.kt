// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.systemBars
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

// (The fork: what is said above the app must leave it room: above a hinge that lies across, and in a low window.)

private const val LOW_SHARE = 0.25f
private const val SHARE = 0.5f

/** Large text has more of a low space, up to this many times. */
private const val MOST_LOW = 1.5f

/** Narrower than this (and more for larger text) the actions are under the words, not beside them. */
private val RowWidth = 480.dp

/** What the bar above a list and the tabs below it take, and the least a list needs between them. */
private val Bars = 128.dp
private val LeastList = 80.dp

/** What there is from the top of the screen to its foot, or to the hinge across it. */
private val Screen.top: Dp get() = hinge?.takeIf { !it.upright }?.from ?: height

internal val Screen.low: Boolean get() = top < LowHeight

/** The most that all notices together take from the top of this screen; past it they scroll. */
internal fun noticeRoom(screen: Screen, fontScale: Float): Dp =
    screen.top * (if (screen.low) LOW_SHARE * fontScale.coerceIn(1f, MOST_LOW) else SHARE)

/**
 * So little height for its text that notices in full would leave a list no room, whatever the window's height:
 * they are one line. [bars] is what the system's own bars take of it.
 */
internal fun crowded(screen: Screen, fontScale: Float, bars: Dp = 0.dp): Boolean =
    screen.top - bars - noticeRoom(screen, fontScale) - Bars < LeastList * fontScale.coerceAtLeast(1f)

/** [crowded], for this window as it is. */
@Composable
internal fun isCrowded(): Boolean {
    val screen = LocalScreen.current
    val system = WindowInsets.systemBars.asPaddingValues()
    // (Above a hinge across there is only the status bar.)
    val foot = if (screen.hinge?.upright == false) 0.dp else system.calculateBottomPadding()
    return crowded(screen, LocalDensity.current.fontScale, system.calculateTopPadding() + foot)
}

/** Whether a notice on this screen has its actions beside its words: where there is little height, and the width. */
internal fun actionsBeside(screen: Screen, fontScale: Float): Boolean {
    val width = screen.hinge?.takeIf { it.upright }?.from ?: screen.width
    return screen.low && width >= RowWidth * fontScale.coerceAtLeast(1f)
}
