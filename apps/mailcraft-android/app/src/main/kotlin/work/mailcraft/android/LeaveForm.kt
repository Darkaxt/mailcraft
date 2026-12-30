// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/**
 * (The fork: issue #175.) Stands before whatever would drop what a form holds (Back, a new form, another
 * item opened in it): a form that [changed] asks first, any other goes at once. The form's own Cancel
 * does not come through here.
 */
internal class LeaveGuard(private val changed: () -> Boolean) {
    private var going by mutableStateOf<(() -> Unit)?>(null)

    /** The question is on screen. */
    val asking: Boolean get() = going != null

    /** Does [go], which drops the form, now or once the owner has said so. */
    fun leave(go: () -> Unit) {
        if (changed()) {
            going = go
        } else {
            go()
        }
    }

    /** The owner's answer: without [discard] the form stays as it is. */
    fun answer(discard: Boolean) {
        val go = going
        going = null
        if (discard) go?.invoke()
    }
}

/** Asks whether the changes in a form may go; putting the question away keeps them. */
@Composable
internal fun LeaveQuestion(texts: Texts, onAnswer: (Boolean) -> Unit) {
    AppAlert(
        onDismissRequest = { onAnswer(false) },
        title = { Text(texts.t("Unsaved Changes")) },
        confirmButton = { TextButton(onClick = { onAnswer(true) }) { Text(texts.t("Discard")) } },
        dismissButton = { TextButton(onClick = { onAnswer(false) }) { Text(texts.t("Continue editing")) } },
    )
}
