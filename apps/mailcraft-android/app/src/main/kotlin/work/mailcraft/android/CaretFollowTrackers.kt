// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextRange

// (The fork: issues #116, #118, #119. Pure state trackers separated from Compose wiring: keyboard
// room tracking, the page's selection-end policy, and clipped-viewport caret visibility tracking
// for width reflow and pane-height shrink.)

private const val CLIP_CHANGE_EPS_PX = 1f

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

/**
 * Tracks clipped-viewport caret visibility so width reflow or pane-height shrink reveals a
 * previously visible caret, while manual scrolling never triggers a jump.
 */
internal class VisibilityTracker {
    private var wasVisible: Boolean = false
    private var lastLayoutWidth: Int = 0
    private var lastClipBottom: Float = -1f

    fun onPositioned(
        clippedInRoot: Rect,
        topLeftInRootY: Float,
        layoutWidth: Int,
        caret: Rect,
        focused: Boolean,
    ): Boolean {
        val nowVisible = isCaretInClippedBox(clippedInRoot, topLeftInRootY, caret.top, caret.bottom)
        val clipShrank = lastClipBottom >= 0f && clippedInRoot.bottom < lastClipBottom - CLIP_CHANGE_EPS_PX
        val widthChanged = lastLayoutWidth > 0 && layoutWidth != lastLayoutWidth
        val hiddenNow = wasVisible && !nowVisible
        val geometryChanged = clipShrank || widthChanged
        val reveal = focused && hiddenNow && geometryChanged
        wasVisible = nowVisible
        lastLayoutWidth = layoutWidth
        lastClipBottom = clippedInRoot.bottom
        return reveal
    }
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
