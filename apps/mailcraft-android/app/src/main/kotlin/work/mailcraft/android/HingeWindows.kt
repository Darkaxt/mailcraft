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
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.Dp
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

/** Moves the dialog this is drawn in to the half it belongs in: after an upright hinge, above one across. */
@Composable
internal fun KeepOffHinge() {
    val hinge = LocalScreen.current.hinge
    val window = (LocalView.current.parent as? DialogWindowProvider)?.window
    val edge = with(LocalDensity.current) { Edge.roundToPx() }
    SideEffect {
        window ?: return@SideEffect
        val gravity = when {
            hinge == null -> Gravity.CENTER
            hinge.upright -> Gravity.END or Gravity.CENTER_VERTICAL
            else -> Gravity.TOP or Gravity.CENTER_HORIZONTAL
        }
        window.attributes = window.attributes.apply {
            this.gravity = gravity
            x = if (hinge?.upright == true) edge else 0
            y = if (hinge?.upright == false) edge else 0
        }
    }
}

/** No larger than the half a dialog belongs in. */
@Composable
internal fun Modifier.halfAtMost(): Modifier {
    val screen = LocalScreen.current
    val hinge = screen.hinge ?: return this
    return if (hinge.upright) {
        widthIn(max = (screen.width - hinge.to - Edge * 2).coerceAtLeast(0.dp))
    } else {
        heightIn(max = (hinge.from - TopEdge).coerceAtLeast(0.dp))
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

/** A sheet from the foot: below a hinge that lies across, after one that is upright. */
@Composable
internal fun AppSheet(onDismissRequest: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val screen = LocalScreen.current
    val hinge = screen.hinge
    // (The sheet is in the middle of the window: moved by half the hinge's distance it is in the middle of its half.)
    val modifier = when {
        hinge == null -> Modifier
        hinge.upright -> Modifier.offset(x = hinge.to / 2)
        else -> Modifier.heightIn(max = screen.height - hinge.to)
    }
    val width = if (hinge?.upright == true) screen.width - hinge.to else BottomSheetDefaults.SheetMaxWidth
    ModalBottomSheet(onDismissRequest = onDismissRequest, modifier = modifier, sheetMaxWidth = width, content = content)
}

/** A [DropdownMenu]; half folded, a menu that stays in the half its button is in. */
@Composable
internal fun AppMenu(expanded: Boolean, onDismissRequest: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val screen = LocalScreen.current
    val hinge = screen.hinge
    if (hinge == null) {
        DropdownMenu(expanded = expanded, onDismissRequest = onDismissRequest, content = content)
        return
    }
    if (!expanded) return
    val density = LocalDensity.current
    val place = with(density) { HingeMenuPlace(hinge.upright, hinge.from.roundToPx(), hinge.to.roundToPx()) }
    val high: Dp = if (hinge.upright) screen.height else minOf(hinge.from, screen.height - hinge.to)
    Popup(place, onDismissRequest = onDismissRequest, properties = PopupProperties(focusable = true)) {
        Surface(
            shape = MenuDefaults.shape,
            color = MenuDefaults.containerColor,
            contentColor = MaterialTheme.colorScheme.onSurface,
            shadowElevation = MenuDefaults.ShadowElevation,
        ) {
            Column(
                modifier = Modifier
                    .widthIn(min = MenuMin, max = MenuMax)
                    .heightIn(max = (high - TopEdge).coerceAtLeast(0.dp))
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
