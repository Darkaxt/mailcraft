// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextRange

// (The fork: issues #116, #118, #119, #120. Pure state trackers separated from Compose wiring:
// keyboard room tracking, the page's selection-end policy, and clipped-viewport caret visibility
// tracking using ancestor heights so scrolling never looks like a viewport shrink.)

/** Tracks visible height above the keyboard; returns true only when room shrinks. */
internal class RoomTracker(initial: Int) {
    var last: Int = initial
        private set

    fun onGrow(room: Int) {
        if (room > last) last = room
    }

    fun isShrink(room: Int): Boolean = room < last

    fun commit(room: Int) {
        last = room
    }
}

/** Decides which selection end the enclosing scroll containers follow. */
internal class SelectionTracker(initial: TextRange) {
    private var previous: TextRange = initial
    private var followedStart: Boolean = false

    fun targetOffset(current: TextRange, textChanged: Boolean): Int? {
        val bothMoved = current.start != previous.start && current.end != previous.end
        val offset = when {
            !textChanged && !current.collapsed && bothMoved -> null
            current.start != previous.start -> {
                followedStart = true
                current.start
            }
            current.end != previous.end -> {
                followedStart = false
                current.end
            }
            else -> currentOffset(current)
        }
        previous = current
        return offset
    }

    fun currentOffset(current: TextRange): Int = if (followedStart) current.start else current.end
}

/** One layout/position observation passed to [VisibilityTracker.onPositioned]. */
internal class VisibilitySample(
    val clippedInRoot: Rect,
    val topLeftInRootY: Float,
    val layoutWidth: Int,
    val caret: Rect,
    val ancestorHeights: List<Int>,
)

/**
 * Tracks clipped-viewport caret visibility so width reflow or an ancestor viewport shrink reveals
 * a previously visible caret, while manual scrolling/flinging never triggers a jump.
 */
internal class VisibilityTracker {
    private var wasVisible: Boolean = false
    private var lastLayoutWidth: Int = 0
    private var lastAncestorHeights: List<Int> = emptyList()

    fun onPositioned(sample: VisibilitySample, focused: Boolean): Boolean {
        val nowVisible = isCaretInClippedBox(
            sample.clippedInRoot,
            sample.topLeftInRootY,
            sample.caret.top,
            sample.caret.bottom,
        )
        val ancestorShrank = sameLengthAndShrank(lastAncestorHeights, sample.ancestorHeights)
        val widthChanged = lastLayoutWidth > 0 && sample.layoutWidth != lastLayoutWidth
        val hiddenNow = wasVisible && !nowVisible
        val geometryChanged = ancestorShrank || widthChanged
        val reveal = focused && hiddenNow && geometryChanged
        wasVisible = nowVisible
        lastLayoutWidth = sample.layoutWidth
        lastAncestorHeights = sample.ancestorHeights
        return reveal
    }

    private fun sameLengthAndShrank(previous: List<Int>, current: List<Int>): Boolean =
        previous.size == current.size && previous.indices.any { current[it] < previous[it] }
}

/** Collects heights of every enclosing layout modifier and layout up to the root. */
internal fun ancestorHeightsOf(coords: LayoutCoordinates): List<Int> {
    val heights = ArrayList<Int>()
    var current = coords.parentCoordinates
    while (current != null) {
        heights.add(current.size.height)
        current = current.parentCoordinates
    }
    return heights
}

/** True when [caretTop]..[caretBottom] in inner text coordinates intersects [clippedInRoot]. */
internal fun isCaretInClippedBox(
    clippedInRoot: Rect,
    topLeftInRootY: Float,
    caretTop: Float,
    caretBottom: Float,
): Boolean {
    if (clippedInRoot.bottom <= clippedInRoot.top) return false
    val visibleTop = clippedInRoot.top - topLeftInRootY
    val visibleBottom = clippedInRoot.bottom - topLeftInRootY
    return caretBottom > visibleTop && caretTop < visibleBottom
}

/** Caret rectangle in the unscrolled text's own coordinates, with [padPx] breathing room below. */
internal fun caretRect(layout: TextLayoutResult, caret: Int, padPx: Float): Rect {
    val cursor = layout.getCursorRect(caret)
    val maxBottom = layout.size.height.toFloat().coerceAtLeast(cursor.bottom)
    val bottom = (cursor.bottom + padPx).coerceAtMost(maxBottom)
    return Rect(cursor.left, cursor.top, cursor.right.coerceAtLeast(cursor.left + 1f), bottom)
}
