// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
@file:OptIn(ExperimentalMaterial3Api::class)

package work.mailcraft.android

import android.view.Gravity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.BottomSheetDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MenuDefaults
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.coerceAtLeast
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupPositionProvider
import androidx.compose.ui.window.PopupProperties

// (The fork: the panes of a folding phone. Questions, menus and sheets stand in windows of their own, in the
// middle of the screen or wherever they fit: these keep them to one half of a half-folded phone.)

private val Edge = 16.dp

/** What the status bar and the edge take of the half above the hinge. */
private val TopEdge = 56.dp
private val MenuMin = 112.dp
private val MenuMax = 280.dp
private val MenuGutter = 8.dp

/** The side of a fold that a window of its own stands on: [after] its [band] or before it, with [size] of room. */
internal data class Stand(val band: Hinge, val after: Boolean, val window: DpSize) {
    val size: Dp get() = when {
        !after -> band.from
        band.upright -> window.width - band.to
        else -> window.height - band.to
    }
}

/**
 * Where a question stands: after an upright hinge, above one across ([low]: below it, a sheet from the foot);
 * where the app has one side of a fold, on that side. Null: anywhere.
 */
internal fun standOf(screen: Screen, low: Boolean = false): Stand? {
    val window = DpSize(screen.width, screen.height)
    return screen.beside?.let { Stand(it.band, it.after, it.window) }
        ?: screen.hinge?.let { Stand(it, after = it.upright || low, window) }
}

/** The most room a menu has whichever half its button is in. */
internal fun menuRoom(screen: Screen): DpSize {
    val hinge = screen.hinge
    val wide = if (hinge?.upright == true) minOf(hinge.from, screen.width - hinge.to) else screen.width
    val high = if (hinge?.upright == false) minOf(hinge.from, screen.height - hinge.to) else screen.height
    return DpSize(minOf(MenuMax, wide), (high - TopEdge).coerceAtLeast(0.dp))
}

/** [content] alone in the window, in the half that a screen without panes has (the app is opening, or can't). */
@Composable
internal fun OffHinge(content: @Composable () -> Unit) {
    val screen = LocalScreen.current
    val place = sidePlaces(screen.hinge, DpSize(screen.width, screen.height), DpOffset.Zero, composing = false).last()
    Box(modifier = Modifier.at(place)) { content() }
}

/** Moves the dialog this is drawn in to where it belongs ([standOf]), [edge] from the window's own. */
@Composable
internal fun KeepOffHinge(edge: Dp = Edge) {
    val stand = standOf(LocalScreen.current)
    val window = (LocalView.current.parent as? DialogWindowProvider)?.window
    val gap = with(LocalDensity.current) { edge.roundToPx() }
    SideEffect {
        window ?: return@SideEffect
        val gravity = when {
            stand == null -> Gravity.CENTER
            stand.band.upright -> (if (stand.after) Gravity.END else Gravity.START) or Gravity.CENTER_VERTICAL
            else -> (if (stand.after) Gravity.BOTTOM else Gravity.TOP) or Gravity.CENTER_HORIZONTAL
        }
        window.attributes = window.attributes.apply {
            this.gravity = gravity
            x = if (stand?.band?.upright == true) gap else 0
            y = if (stand?.band?.upright == false) gap else 0
        }
    }
}

/** No larger than the half a dialog belongs in. */
@Composable
internal fun Modifier.halfAtMost(edge: Dp = Edge): Modifier {
    val stand = standOf(LocalScreen.current) ?: return this
    return if (stand.band.upright) {
        widthIn(max = (stand.size - edge * 2).coerceAtLeast(0.dp))
    } else {
        heightIn(max = (stand.size - TopEdge).coerceAtLeast(0.dp))
    }
}

/** An [AlertDialog] that keeps off the hinge. */
@Composable
internal fun AppAlert(
    onDismissRequest: () -> Unit,
    confirmButton: @Composable () -> Unit,
    dismissButton: @Composable (() -> Unit)? = null,
    title: @Composable (() -> Unit)? = null,
    text: @Composable (() -> Unit)? = null,
) {
    AlertDialog(
        onDismissRequest = onDismissRequest,
        confirmButton = {
            KeepOffHinge()
            confirmButton()
        },
        modifier = Modifier.halfAtMost(),
        dismissButton = dismissButton,
        title = title,
        // (Half a screen may be too low for all of it.)
        text = text?.let { { Box(modifier = Modifier.verticalScroll(rememberScrollState())) { it() } } },
    )
}

/** A [Dialog] that keeps off the hinge. */
@Composable
internal fun AppDialog(
    onDismissRequest: () -> Unit,
    properties: DialogProperties = DialogProperties(),
    content: @Composable () -> Unit,
) {
    Dialog(onDismissRequest = onDismissRequest, properties = properties) {
        KeepOffHinge()
        Box(modifier = Modifier.halfAtMost()) { content() }
    }
}

/**
 * How far a sheet moves from the foot and the middle of the window: by half of what it leaves free it is in the
 * middle of its side. Where a fold lies across, a sheet no higher than its side is laid out from the window's top:
 * its foot is that far down, so below the fold it moves by what is above.
 */
internal val Stand.shift: DpOffset get() = when {
    band.upright -> DpOffset(if (after) band.to / 2 else (band.from - window.width) / 2, 0.dp)
    after -> DpOffset(0.dp, band.to)
    else -> DpOffset.Zero
}

private val Stand.high: Dp get() = if (band.upright) window.height else size

/** A sheet from the foot: below a hinge that lies across, after one that is upright. */
@Composable
internal fun AppSheet(onDismissRequest: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val stand = standOf(LocalScreen.current, low = true)
    val width = stand?.takeIf { it.band.upright }?.size ?: BottomSheetDefaults.SheetMaxWidth
    val modifier = stand?.let { Modifier.offset(it.shift.x, it.shift.y).heightIn(max = it.high) } ?: Modifier
    // (Half a screen is too low to open a sheet by half first.)
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = stand?.band?.upright == false)
    ModalBottomSheet(
        onDismissRequest = onDismissRequest,
        modifier = modifier,
        sheetState = state,
        sheetMaxWidth = width,
        content = content,
    )
}

/** A [DropdownMenu]; half folded, a menu that stays in the half its button is in. */
@Composable
internal fun AppMenu(expanded: Boolean, onDismissRequest: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val screen = LocalScreen.current
    val band = standOf(screen)?.band
    if (band == null) {
        DropdownMenu(expanded = expanded, onDismissRequest = onDismissRequest, content = content)
        return
    }
    if (!expanded) return
    val density = LocalDensity.current
    val place = with(density) { HingeMenuPlace(band.upright, band.from.roundToPx(), band.to.roundToPx()) }
    val room = menuRoom(screen)
    Popup(place, onDismissRequest = onDismissRequest, properties = PopupProperties(focusable = true)) {
        Surface(
            shape = MenuDefaults.shape,
            color = MenuDefaults.containerColor,
            contentColor = MaterialTheme.colorScheme.onSurface,
            shadowElevation = MenuDefaults.ShadowElevation,
        ) {
            Column(
                modifier = Modifier
                    .widthIn(min = minOf(MenuMin, room.width), max = room.width)
                    .heightIn(max = room.height)
                    .width(IntrinsicSize.Max)
                    .verticalScroll(rememberScrollState())
                    .padding(vertical = MenuGutter),
                content = content,
            )
        }
    }
}

/** Under its button (over it when there is no room under it), inside the half of the window the button is in. */
internal data class HingeMenuPlace(val upright: Boolean, val from: Int, val to: Int) : PopupPositionProvider {
    override fun calculatePosition(
        anchorBounds: IntRect,
        windowSize: IntSize,
        layoutDirection: LayoutDirection,
        popupContentSize: IntSize,
    ): IntOffset {
        // (The hinge is measured from the start edge, a menu's place from the left one.)
        val mirrored = upright && layoutDirection == LayoutDirection.Rtl
        val near = if (mirrored) windowSize.width - to else from
        val far = if (mirrored) windowSize.width - from else to
        val middle = if (upright) anchorBounds.center.x else anchorBounds.center.y
        val first = middle < (near + far) / 2
        val whole = IntRect(0, 0, windowSize.width, windowSize.height)
        val half = when {
            upright -> if (first) whole.copy(right = near) else whole.copy(left = far)
            else -> if (first) whole.copy(bottom = near) else whole.copy(top = far)
        }
        val below = anchorBounds.bottom + popupContentSize.height <= half.bottom
        val y = if (below) anchorBounds.bottom else anchorBounds.top - popupContentSize.height
        return IntOffset(
            anchorBounds.left.coerceAtMost(half.right - popupContentSize.width).coerceAtLeast(half.left),
            y.coerceAtMost(half.bottom - popupContentSize.height).coerceAtLeast(half.top),
        )
    }
}
