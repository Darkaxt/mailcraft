// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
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

/** What there is from the top of the screen to its foot, or to the hinge across it. */
private val Screen.top: Dp get() = hinge?.takeIf { !it.upright }?.from ?: height

private val Screen.low: Boolean get() = top < LowHeight

/** The most that all notices together take from the top of this screen; past it they scroll. */
internal fun noticeRoom(screen: Screen, fontScale: Float): Dp =
    screen.top * (if (screen.low) LOW_SHARE * fontScale.coerceIn(1f, MOST_LOW) else SHARE)

/** Whether a notice on this screen has its actions beside its words: where there is little height, and the width. */
internal fun actionsBeside(screen: Screen, fontScale: Float): Boolean {
    val width = screen.hinge?.takeIf { it.upright }?.from ?: screen.width
    return screen.low && width >= RowWidth * fontScale.coerceAtLeast(1f)
}

/**
 * Something said above the app, and what can be done about it: under it, or beside it where there is little
 * height. It is never cut short: notices scroll in the room they have ([noticeRoom]).
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun AppNotice(text: String, content: @Composable RowScope.() -> Unit = {}) {
    val screen = LocalScreen.current
    if (!screen.low) {
        NoticeCard(text)
        FlowRow { content() }
        return
    }
    Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer)) {
        val inside = Modifier.fillMaxWidth().padding(horizontal = 12.dp)
        if (actionsBeside(screen, LocalDensity.current.fontScale)) {
            Row(inside, verticalAlignment = Alignment.CenterVertically) {
                LowText(text, Modifier.weight(1f))
                content()
            }
        } else {
            Column(inside) {
                LowText(text)
                FlowRow { content() }
            }
        }
    }
}

@Composable
private fun LowText(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        modifier = modifier.padding(vertical = 8.dp),
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onErrorContainer,
    )
}
