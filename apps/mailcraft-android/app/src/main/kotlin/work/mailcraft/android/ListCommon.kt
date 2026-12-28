// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale

private val Gutter = 16.dp

/** The time zone message dates are shown in: the device's, unless a screenshot fixes one. */
internal val LocalMessageZone = compositionLocalOf { ZoneId.systemDefault() }

/** The language message dates are shown in: the device's, unless a screenshot fixes one. */
internal val LocalMessageLocale = compositionLocalOf { Locale.getDefault() }

/** A message's time as a date in the device's language and time zone (or the ones given). */
internal fun formatWhen(
    seconds: Long,
    zone: ZoneId = ZoneId.systemDefault(),
    locale: Locale = Locale.getDefault(),
): String =
    DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM)
        .withLocale(locale)
        .withZone(zone)
        .format(Instant.ofEpochSecond(seconds.coerceIn(MIN_SECONDS, MAX_SECONDS)))

/** A message's time as a date and time in the device's language and time zone (or the ones given). */
internal fun formatDateTime(
    seconds: Long,
    zone: ZoneId = ZoneId.systemDefault(),
    locale: Locale = Locale.getDefault(),
): String =
    DateTimeFormatter.ofLocalizedDateTime(FormatStyle.MEDIUM, FormatStyle.SHORT)
        .withLocale(locale)
        .withZone(zone)
        .format(Instant.ofEpochSecond(seconds.coerceIn(MIN_SECONDS, MAX_SECONDS)))

/** Less height than this (and more for larger text) is too little for a head that stays. */
private val HeadStays = 240.dp

/** Less height than this (and more for larger text) and the middle of a pane is where its buttons float. */
private val MiddleIsClear = 160.dp

/** Room to scroll a last line clear of the buttons that float over it. */
internal val ButtonRoom = 88.dp

/** The least height a pane needs for its head to stay above what it holds; with less they scroll as one. */
internal fun headStays(fontScale: Float): Dp = HeadStays * fontScale.coerceAtLeast(1f)

/** A line of text in the middle of its space; where that is low it scrolls, clear of what floats over it. */
@Composable
internal fun Centered(text: String, modifier: Modifier = Modifier) {
    BoxWithConstraints(modifier = modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        if (maxHeight < MiddleIsClear * LocalDensity.current.fontScale.coerceAtLeast(1f)) {
            LowLine(text, Modifier.fillMaxSize().verticalScroll(rememberScrollState()))
        } else {
            Text(text, modifier = Modifier.padding(Gutter))
        }
    }
}

/** A line of text at the top of a low space, with room to scroll it clear of what floats there. */
@Composable
internal fun LowLine(text: String, modifier: Modifier = Modifier) {
    val room = Modifier.fillMaxWidth().padding(start = Gutter, top = Gutter, end = Gutter, bottom = ButtonRoom)
    Box(modifier = modifier) { Text(text, room, textAlign = TextAlign.Center) }
}

/**
 * [content] under its [head]. (The fork: in a low window, or over the keyboard, they scroll as one, the head
 * first, so that the content has all the room there is; its own scrolling goes on from there. Content with a
 * head of its own, [tall], is then as high as where heads stay, and what it holds comes up past that too.)
 */
@Composable
internal fun UnderHead(tall: Boolean = false, head: @Composable () -> Unit, content: @Composable () -> Unit) {
    val scroll = rememberScrollState()
    val headFirst = remember(scroll) {
        object : NestedScrollConnection {
            override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset =
                if (available.y < 0) Offset(0f, -scroll.dispatchRawDelta(-available.y)) else Offset.Zero
        }
    }
    BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
        val stays = headStays(LocalDensity.current.fontScale)
        val low = maxHeight < stays
        val room = if (tall) stays else maxHeight
        val scrolls = if (low) Modifier.nestedScroll(headFirst).verticalScroll(scroll) else Modifier
        Column(modifier = Modifier.fillMaxSize().then(scrolls)) {
            head()
            Box(modifier = if (low) Modifier.fillMaxWidth().height(room) else Modifier.weight(1f)) { content() }
        }
    }
}

// The years 0001 to 9999: a time outside them is never a message's.
private const val MIN_SECONDS = -62_135_596_800L
private const val MAX_SECONDS = 253_402_300_799L
