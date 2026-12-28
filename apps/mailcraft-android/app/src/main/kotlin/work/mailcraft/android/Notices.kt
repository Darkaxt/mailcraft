// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
@file:Suppress("MaxLineLength")

package work.mailcraft.android

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

// (The fork: what is said above the app must leave it room: above a hinge that lies across, and in a low window.)

private const val LOW_SHARE = 0.25f
private const val SHARE = 0.5f

/** Large text has more of a low space, up to this many times. */
private const val MOST_LOW = 1.5f

/** Narrower than this (and more for larger text) the actions are under the words, not beside them. */
private val RowWidth = 480.dp

private val Gutter = 16.dp
private val Gap = 12.dp

/** What the bar above a list and the tabs below it take, and the least a list needs between them. */
private val Bars = 128.dp
private val LeastList = 80.dp

/** A line that can be tapped is no lower than this. */
internal val TapHeight = 48.dp

/** Something said above the app ([text]), and what can be done about it: each by its words. */
internal class NoticeSaid(val text: String, val actions: List<Pair<String, () -> Unit>> = emptyList())

/** What there is from the top of the screen to its foot, or to the hinge across it. */
private val Screen.top: Dp get() = hinge?.takeIf { !it.upright }?.from ?: height

internal val Screen.low: Boolean get() = top < LowHeight

/** The most that all notices together take from the top of this screen; past it they scroll. */
internal fun noticeRoom(screen: Screen, fontScale: Float): Dp =
    screen.top * (if (screen.low) LOW_SHARE * fontScale.coerceIn(1f, MOST_LOW) else SHARE)

/** So low for its text that notices in full would leave a list no room: they are one line, and the tabs have no names. */
internal fun crowded(screen: Screen, fontScale: Float): Boolean =
    screen.low && screen.top - noticeRoom(screen, fontScale) - Bars < LeastList * fontScale.coerceAtLeast(1f)

/** Whether a notice on this screen has its actions beside its words: where there is little height, and the width. */
internal fun actionsBeside(screen: Screen, fontScale: Float): Boolean {
    val width = screen.hinge?.takeIf { it.upright }?.from ?: screen.width
    return screen.low && width >= RowWidth * fontScale.coerceAtLeast(1f)
}

/** [content] under what is wrong with keeping the mailbox, a sign-in the system cut short, and a [held] message. */
@Composable
@Suppress("LongParameterList")
internal fun WithAppNotices(
    texts: Texts,
    ui: AccountsUi,
    actions: AccountActions,
    onRestart: () -> Unit,
    held: NoticeSaid?,
    content: @Composable () -> Unit,
) {
    val said = accountNotices(texts, ui, actions, onRestart) + listOfNotNull(held)
    Column(modifier = Modifier.fillMaxSize()) {
        if (said.isNotEmpty()) {
            Box(modifier = Modifier.beforeHinge().statusBarsPadding()) { Notices(texts, said) }
        }
        // (The notices took the status bar's room: the screen below is not padded for it twice.)
        val below = if (said.isNotEmpty()) Modifier.consumeWindowInsets(WindowInsets.statusBars) else Modifier
        Box(modifier = Modifier.weight(1f).then(below)) { content() }
    }
}

private fun accountNotices(texts: Texts, ui: AccountsUi, actions: AccountActions, onRestart: () -> Unit): List<NoticeSaid> =
    listOfNotNull(
        NoticeSaid(texts.t("MailCraft couldn't set aside the saved mailbox it couldn't read, so changes aren't saved this time. Free up space and restart the app."))
            .takeIf { ui.savingOff },
        NoticeSaid(
            texts.t("MailCraft couldn't save your latest changes yet. It will try again; if the app closes first they may be lost."),
            listOf(texts.t("Retry") to actions.onRetrySave),
        ).takeIf { ui.saveFailed },
        NoticeSaid(
            texts.t("Android closed MailCraft while Microsoft's page was open, so that sign-in could not be finished. Nothing was added."),
            listOf(
                texts.t("Sign in again") to { actions.onRestartInterrupted(); onRestart() },
                texts.t("Not now") to actions.onDismissInterrupted,
            ),
        ).takeIf { ui.interrupted != null },
    )

/** All that is [said], in the room it may have ([noticeRoom]; more scrolls), or in one line where that is too much. */
@Composable
private fun Notices(texts: Texts, said: List<NoticeSaid>) {
    val screen = LocalScreen.current
    val fontScale = LocalDensity.current.fontScale
    if (crowded(screen, fontScale)) {
        NoticeLine(texts, said)
        return
    }
    val room = Modifier.heightIn(max = noticeRoom(screen, fontScale)).verticalScroll(rememberScrollState())
    Column(modifier = room.padding(horizontal = Gutter, vertical = Gap)) {
        said.forEach { AppNotice(it) }
    }
}

/** The first of what is [said] in one line, and how many more there are; a tap opens all of it, with its actions. */
@Composable
private fun NoticeLine(texts: Texts, said: List<NoticeSaid>) {
    var open by rememberSaveable { mutableStateOf(false) }
    val colors = MaterialTheme.colorScheme
    Row(
        modifier = Modifier.fillMaxWidth().background(colors.errorContainer)
            .clickable(onClickLabel = texts.t("Show details"), role = Role.Button) { open = true }
            .heightIn(min = TapHeight).padding(horizontal = Gutter),
        horizontalArrangement = Arrangement.spacedBy(Gap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val style = MaterialTheme.typography.bodySmall
        Text(
            said.first().text.replace('\n', ' '),
            Modifier.weight(1f), colors.onErrorContainer, style = style, maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
        if (said.size > 1) Text("+${said.size - 1}", color = colors.onErrorContainer, style = style)
    }
    if (!open) return
    AppAlert(
        onDismissRequest = { open = false },
        confirmButton = { TextButton(onClick = { open = false }) { Text(texts.t("Close")) } },
        text = {
            Column {
                said.forEach { one ->
                    NoticeCard(one.text)
                    SaidActions(one) { open = false }
                }
            }
        },
    )
}

/** What can be done about [said], as buttons that wrap; [onDone] follows each. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun SaidActions(said: NoticeSaid, onDone: () -> Unit = {}) {
    FlowRow {
        said.actions.forEach { (words, act) ->
            TextButton(onClick = { act(); onDone() }) { Text(words) }
        }
    }
}

/**
 * One thing said, in full, and what can be done about it: under it, or beside it where there is little
 * height. It is never cut short.
 */
@Composable
private fun AppNotice(said: NoticeSaid) {
    val screen = LocalScreen.current
    if (!screen.low) {
        NoticeCard(said.text)
        SaidActions(said)
        return
    }
    Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer)) {
        val inside = Modifier.fillMaxWidth().padding(horizontal = 12.dp)
        if (actionsBeside(screen, LocalDensity.current.fontScale)) {
            Row(inside, verticalAlignment = Alignment.CenterVertically) {
                LowText(said.text, Modifier.weight(1f))
                SaidActions(said)
            }
        } else {
            Column(inside) {
                LowText(said.text)
                SaidActions(said)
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
