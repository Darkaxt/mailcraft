// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

// (The fork: a message whose sending came to nothing, or may have gone, is held in the Outbox and never sent
// again by itself. The desktop says so where the message is read; the phone also says it wherever the owner is.)

/** A message held in the Outbox of [account], and why ([reason], in the program's words). */
internal data class HeldMail(val id: ULong, val account: ULong, val subject: String, val reason: String)

/** What a held message offers. */
internal class HeldActions(
    val onOpen: (HeldMail) -> Unit = {},
    val onDismiss: (HeldMail) -> Unit = {},
)

/** The held message to speak of: the first that was not put away and is not the one [open] (that says it itself). */
internal fun heldToSay(held: List<HeldMail>, dismissed: List<String>, open: ULong?): HeldMail? =
    held.firstOrNull { it.id != open && it.id.toString() !in dismissed }

private val Gutter = 16.dp
private const val NOTICE_LINES = 4

/** Over whatever screen is showing: [mail] is held, and the way to it. */
@Composable
internal fun HeldNotice(texts: Texts, mail: HeldMail, actions: HeldActions) {
    // (The whole reason is in the message.)
    val subject = mail.subject.ifBlank { texts.t("(no subject)") }
    NoticeCard("$subject\n${texts.t("Held:")} ${mail.reason}", NOTICE_LINES)
    Row {
        TextButton(onClick = { actions.onOpen(mail) }) { Text(texts.t("Open")) }
        TextButton(onClick = { actions.onDismiss(mail) }) { Text(texts.t("Dismiss")) }
    }
}

/** In the message itself: why it is held, and the owner's say-so to send it again. */
@Composable
internal fun HeldBanner(texts: Texts, mail: HeldMail, onSendAgain: (HeldMail) -> Unit) {
    Card(
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer),
        modifier = Modifier.fillMaxWidth().padding(top = 12.dp),
    ) {
        Column(modifier = Modifier.padding(start = Gutter, top = 12.dp, end = Gutter)) {
            Text("${texts.t("Held:")} ${mail.reason}", style = MaterialTheme.typography.bodyMedium)
            TextButton(onClick = { onSendAgain(mail) }) { Text(texts.t("Send Again")) }
        }
    }
}
