// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

// (The fork: what is said above the app must leave it room: above a hinge that lies across, and in a low window.)

private const val LOW_SHARE = 0.25f
private const val SHARE = 0.5f
private const val LOW_LINES = 2
private val RowWidth = 480.dp

/** What there is from the top of the screen to its foot, or to the hinge across it. */
private val Screen.top: Dp get() = hinge?.takeIf { !it.upright }?.from ?: height

private val Screen.low: Boolean get() = top < LowHeight

/** The most that all notices together take from the top of this screen; past it they scroll. */
internal fun noticeRoom(screen: Screen): Dp = screen.top * (if (screen.low) LOW_SHARE else SHARE)

/** Something said above the app, and what can be done about it: under it, or beside it where room is low. */
@Composable
internal fun AppNotice(text: String, maxLines: Int = Int.MAX_VALUE, content: @Composable RowScope.() -> Unit = {}) {
    val screen = LocalScreen.current
    if (!screen.low || screen.width < RowWidth) {
        NoticeCard(text, maxLines)
        Row(content = content)
        return
    }
    Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer)) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(
                text,
                modifier = Modifier.weight(1f).padding(vertical = 8.dp),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onErrorContainer,
                maxLines = LOW_LINES,
                overflow = TextOverflow.Ellipsis,
            )
            content()
        }
    }
}
