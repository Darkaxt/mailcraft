// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.coerceAtLeast
import androidx.compose.ui.unit.dp
import androidx.window.layout.FoldingFeature
import androidx.window.layout.WindowInfoTracker

// (The fork: the panes of a folding phone. What the window holds is decided by its size, the text's size
// and the fold Android reports, never by the name of a phone.)

/** How the window is divided. */
internal enum class Panes {
    /** One pane at a time: a phone, the cover screen, half of a split screen. */
    One,

    /** The list and the message. */
    Two,

    /** The folders, the list and the message. */
    Three,

    /** Half folded, the hinge upright: a half each side of it. */
    Book,

    /** Half folded, the hinge across: a half above it and one below. */
    Laptop,
}

/** A fold as Android reports it, in pixels from the window's left ([upright]) or top edge. */
internal data class Fold(val upright: Boolean, val from: Int, val to: Int)

/** The band of the window that nothing may lie across, from its start edge ([upright]) or its top. */
internal data class Hinge(val upright: Boolean, val from: Dp, val to: Dp)

/** The window: its size, how it is divided, and its hinge while it is half folded. */
internal data class Screen(val width: Dp, val height: Dp, val panes: Panes, val hinge: Hinge? = null) {
    /** The list and the message each have a place of their own. */
    val several: Boolean get() = panes != Panes.One

    /** There is room for the tabs down the side (a tablet); else they are along the foot. */
    val rail: Boolean get() = several && hinge == null && width >= WideWidth
}

/** The window's own, inside [WithScreen]; without it, one pane. */
internal val LocalScreen = compositionLocalOf { Screen(0.dp, 0.dp, Panes.One) }

/** Lower than this (a phone on its side, a cover screen on its side) there is one pane however wide. */
private val LowHeight = 480.dp
private val TwoWidth = 600.dp
private val ThreeWidth = 780.dp

/** So wide that three panes fit upright too, and the tabs beside them. */
private val WideWidth = 1000.dp

/** Large text needs wider panes: half of what the text grows by is taken off the width. */
private const val TEXT_SHARE = 0.5f

/** The least half that is worth a pane; and the least room kept free along the fold. */
private val LeastHalf = 200.dp
private val LeastBand = 16.dp

internal fun panesFor(width: Dp, height: Dp, fontScale: Float, hinge: Hinge?): Panes {
    val room = width / (1f + (fontScale - 1f).coerceAtLeast(0f) * TEXT_SHARE)
    return when {
        hinge != null -> if (hinge.upright) Panes.Book else Panes.Laptop
        height < LowHeight || room < TwoWidth -> Panes.One
        room >= ThreeWidth && (width >= height || width >= WideWidth) -> Panes.Three
        else -> Panes.Two
    }
}

/** The hinge of [fold] in a window [width] by [height]; null when a side of it is too small to hold anything. */
internal fun hingeOf(fold: Fold?, width: Dp, height: Dp, density: Density, rtl: Boolean): Hinge? {
    fold ?: return null
    val whole = if (fold.upright) width else height
    val (near, far) = with(density) { fold.from.toDp() to fold.to.toDp() }
    val spare = ((LeastBand - (far - near)) / 2).coerceAtLeast(0.dp)
    val from = (if (fold.upright && rtl) whole - far else near) - spare
    val to = (if (fold.upright && rtl) whole - near else far) + spare
    return Hinge(fold.upright, from, to).takeIf { from >= LeastHalf && whole - to >= LeastHalf }
}

/** Gives [content] the window's size, its division and its hinge ([LocalScreen]). */
@Composable
internal fun WithScreen(fold: Fold?, content: @Composable () -> Unit) {
    BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
        val density = LocalDensity.current
        val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
        val hinge = hingeOf(fold, maxWidth, maxHeight, density, rtl)
        val screen = Screen(maxWidth, maxHeight, panesFor(maxWidth, maxHeight, density.fontScale, hinge), hinge)
        CompositionLocalProvider(LocalScreen provides screen, content = content)
    }
}

/** The fold that parts the window in two now (half folded, or a hinge between two screens); null when none does. */
@Composable
internal fun rememberFold(): Fold? {
    val activity = activityOf(LocalContext.current)
    val fold by produceState<Fold?>(null, activity) {
        activity ?: return@produceState
        WindowInfoTracker.getOrCreate(activity).windowLayoutInfo(activity).collect { info ->
            value = info.displayFeatures.filterIsInstance<FoldingFeature>().firstOrNull { it.isSeparating }?.let {
                val (band, upright) = it.bounds to (it.orientation == FoldingFeature.Orientation.VERTICAL)
                if (upright) Fold(true, band.left, band.right) else Fold(false, band.top, band.bottom)
            }
        }
    }
    return fold
}

private tailrec fun activityOf(context: Context): Activity? = when (context) {
    is Activity -> context
    is ContextWrapper -> activityOf(context.baseContext)
    else -> null
}
