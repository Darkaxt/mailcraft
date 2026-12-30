// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue

/**
 * (The fork: issue #175.) Stands before whatever would drop what a form holds (Back, a new form, another
 * item opened in it): a form that [changed] asks first, any other goes at once. One that is [held], on its way
 * to the core, stays: the core may refuse it. The form's own Cancel does not come through here.
 */
internal class LeaveGuard(private val held: () -> Boolean = { false }, private val changed: () -> Boolean) {
    private var going by mutableStateOf<(() -> Unit)?>(null)

    /** The question is on screen. */
    val asking: Boolean get() = going != null

    /** Does [go], which drops the form, now or once the owner has said so. */
    fun leave(go: () -> Unit) {
        if (held()) return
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

/** Asks before the address typed over the one "Sign in again" opened with is dropped, and draws the question. */
@Composable
internal fun rememberAddGuard(texts: Texts, ui: AccountsUi): LeaveGuard {
    val now = rememberUpdatedState(ui)
    val guard = remember { LeaveGuard { now.value.unsaved } }
    // (A sign-in that gets in meanwhile closes the screen by itself.)
    LaunchedEffect(ui.add) { if (ui.add is AddAccountState.Done) guard.answer(false) }
    if (guard.asking) LeaveQuestion(texts, guard::answer)
    return guard
}
