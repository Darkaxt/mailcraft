// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.recalculateWindowInsets
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.coerceAtLeast
import androidx.compose.ui.unit.coerceIn
import androidx.compose.ui.unit.dp

// (The fork: the panes of a folding phone. Panes are moved and resized, never made again, so that folding
// keeps the place in the list, the message and what is being written.)

/** A pane's rectangle, from the start and top edges of what holds the panes. */
internal data class Place(val x: Dp, val y: Dp, val width: Dp, val height: Dp)

/** What the Mail tab shows besides its list. */
internal class MailShown(
    /** A message is open. */
    val open: Boolean,
    /** The message pane goes while nothing is selected, and the list has its room. */
    val hideEmpty: Boolean,
    /** A message is being written: half folded, it has the message's half. */
    val composing: Boolean,
) {
    /** Nothing has the message's place. */
    val empty: Boolean get() = hideEmpty && !open && !composing

    /** Half folded: what each half has, the one at the start or the top first. */
    fun halved(upright: Boolean, first: Place, second: Place): MailPlaces = when {
        // (Beside the message being written: the one it answers, or else the list.)
        composing -> if (open) MailPlaces(message = first) else MailPlaces(list = first)
        // (The list stays in its half, off the hinge: the folders have the other.)
        empty -> if (upright) MailPlaces(second, list = first) else MailPlaces(first, list = second)
        upright -> MailPlaces(list = first, message = second)
        else -> MailPlaces(list = second, message = first)
    }
}

/** Where the Mail tab's panes are; one that is null is not on show. */
internal data class MailPlaces(val folders: Place? = null, val list: Place? = null, val message: Place? = null) {
    val all: List<Place?> get() = listOf(folders, list, message)
}

private val FoldersWidth = 208.dp
private val WideFoldersWidth = 240.dp
private val ListWidth = 264.dp
private val WideListWidth = 340.dp
private val MostListWidth = 400.dp
private const val LIST_SHARE = 0.42f

/** The line between two panes. */
private val Rule = 1.dp

/** The Mail tab's panes in [room], whose corner is at [origin] in the window. */
internal fun mailPlaces(screen: Screen, room: DpSize, origin: DpOffset, shown: MailShown): MailPlaces {
    val whole = Place(0.dp, 0.dp, room.width, room.height)
    val alone = if (shown.open) MailPlaces(message = whole) else MailPlaces(list = whole)
    val hinge = screen.hinge
    if (hinge != null) {
        val (first, second) = halves(hinge, room, origin)
        return shown.halved(hinge.upright, first, second)
    }
    val hidden = shown.hideEmpty && !shown.open
    return when (screen.panes) {
        Panes.Two -> {
            val list = (room.width * LIST_SHARE).coerceIn(ListWidth, MostListWidth)
            if (hidden) alone else MailPlaces(list = whole.copy(width = list), message = whole.after(list))
        }
        Panes.Three -> {
            val folders = if (screen.rail) WideFoldersWidth else FoldersWidth
            val list = if (screen.rail) WideListWidth else ListWidth
            val rest = whole.after(folders)
            MailPlaces(
                folders = whole.copy(width = folders),
                list = if (hidden) rest else rest.copy(width = list),
                message = if (hidden) null else rest.after(list),
            )
        }
        else -> alone
    }
}

/** What is left of this place after its first [width] and a line. */
private fun Place.after(width: Dp) =
    copy(x = x + width + Rule, width = (this.width - width - Rule).coerceAtLeast(0.dp))

/** The two halves of [room] either side of [hinge]: the one at the start or the top, and the other. */
private fun halves(hinge: Hinge, room: DpSize, origin: DpOffset): Pair<Place, Place> = if (hinge.upright) {
    val from = (hinge.from - origin.x).coerceIn(0.dp, room.width)
    val to = (hinge.to - origin.x).coerceIn(0.dp, room.width)
    Place(0.dp, 0.dp, from, room.height) to Place(to, 0.dp, room.width - to, room.height)
} else {
    val from = (hinge.from - origin.y).coerceIn(0.dp, room.height)
    val to = (hinge.to - origin.y).coerceIn(0.dp, room.height)
    Place(0.dp, 0.dp, room.width, from) to Place(0.dp, to, room.width, room.height - to)
}

/**
 * A screen without panes of its own, half folded: it has one half (above the hinge, or after it) and the
 * folders the other. While a message is written over the second half, the screen has the first. Folders first.
 */
internal fun sidePlaces(hinge: Hinge?, room: DpSize, origin: DpOffset, composing: Boolean): List<Place?> {
    hinge ?: return listOf(null, Place(0.dp, 0.dp, room.width, room.height))
    val (first, second) = halves(hinge, room, origin)
    return when {
        composing -> listOf(null, first)
        hinge.upright -> listOf(first, second)
        else -> listOf(second, first)
    }
}

/**
 * Where the message being written is, half folded: the second half; above the hinge while the keyboard has
 * the lower half. Null: the whole window.
 */
internal fun composerPlace(screen: Screen, typing: Boolean): Place? {
    val hinge = screen.hinge ?: return null
    val (first, second) = halves(hinge, DpSize(screen.width, screen.height), DpOffset.Zero)
    return if (!hinge.upright && typing) first else second
}

/**
 * At [place] of the window, with only the system bars and the keyboard that reach into it. (Not by
 * recalculateWindowInsets: what is composed already isn't told of one that a fold adds, and keeps off the
 * whole keyboard. Issue #121.)
 */
@Composable
internal fun Modifier.at(place: Place?): Modifier {
    place ?: return this
    val screen = LocalScreen.current
    val around = PaddingValues(
        start = place.x,
        top = place.y,
        end = (screen.width - place.x - place.width).coerceAtLeast(0.dp),
        bottom = (screen.height - place.y - place.height).coerceAtLeast(0.dp),
    )
    return padding(around).consumeWindowInsets(around).fillMaxSize()
}

/** In a window whose hinge is upright, only the half at the start: a bar along the top or the foot. */
@Composable
internal fun Modifier.beforeHinge(): Modifier {
    val screen = LocalScreen.current
    val hinge = screen.hinge?.takeIf { it.upright } ?: return this
    return padding(end = (screen.width - hinge.from).coerceAtLeast(0.dp))
}

/** Whether the on-screen keyboard is up. */
@Composable
internal fun keyboardUp(): Boolean {
    val ime = WindowInsets.ime
    val density = LocalDensity.current
    val up by remember(ime, density) { derivedStateOf { ime.getBottom(density) > 0 } }
    return up
}

/**
 * Lays [contents] out at their [places] of the room there is, with a line between neighbours. A pane without
 * a place stays as it was, out of sight. Each pane ends above the keyboard, where that reaches into it: the
 * places themselves, and with them the hinge, stay where they are.
 */
@Composable
internal fun PaneLayout(
    places: (DpSize) -> List<Place?>,
    contents: List<@Composable () -> Unit>,
    modifier: Modifier = Modifier,
) {
    val line = MaterialTheme.colorScheme.outlineVariant
    val lines = Modifier.drawBehind {
        val on = places(DpSize(size.width.toDp(), size.height.toDp())).filterNotNull()
        on.filter { left -> on.any { it.x == left.x + left.width + Rule } }.forEach { left ->
            val along = (left.x + left.width + Rule / 2).toPx()
            val x = if (layoutDirection == LayoutDirection.Rtl) size.width - along else along
            drawLine(line, Offset(x, 0f), Offset(x, size.height), Rule.toPx())
        }
    }
    val pane = Modifier.clipToBounds().recalculateWindowInsets().imePadding()
    Layout(
        contents = contents.map { content ->
            { Box(modifier = pane, propagateMinConstraints = true) { content() } }
        },
        modifier = modifier.fillMaxSize().then(lines),
    ) { slots, constraints ->
        val spots = places(DpSize(constraints.maxWidth.toDp(), constraints.maxHeight.toDp()))
        val measured = slots.mapIndexed { index, slot ->
            // (A pane out of sight has the whole room, so that what it holds keeps a size to be drawn at.)
            val room = spots[index]?.let { Constraints.fixed(it.width.roundToPx(), it.height.roundToPx()) }
                ?: Constraints.fixed(constraints.maxWidth, constraints.maxHeight)
            slot.map { it.measure(room) }
        }
        layout(constraints.maxWidth, constraints.maxHeight) {
            measured.forEachIndexed { index, panes ->
                val spot = spots[index]
                if (spot != null) panes.forEach { it.placeRelative(spot.x.roundToPx(), spot.y.roundToPx()) }
            }
        }
    }
}

/**
 * [content] on its own; half folded, in one half with [folders] in the other. [origin] is where it begins in
 * the window; null: it reaches the window's foot and edges (Settings, Add Account), under any notices.
 */
@Composable
internal fun BesideHinge(
    folders: @Composable () -> Unit,
    composing: Boolean,
    modifier: Modifier = Modifier,
    origin: DpOffset? = null,
    content: @Composable () -> Unit,
) {
    val screen = LocalScreen.current
    PaneLayout(
        places = { room ->
            sidePlaces(screen.hinge, room, origin ?: DpOffset(0.dp, screen.height - room.height), composing)
        },
        contents = listOf({ if (screen.hinge != null && !composing) folders() }, content),
        modifier = modifier,
    )
}
