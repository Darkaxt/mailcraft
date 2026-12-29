// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
@file:OptIn(ExperimentalMaterial3Api::class)

package work.mailcraft.android

import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.LocalTextSelectionColors
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextFieldColors
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.takeOrElse
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.error
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

// (The fork: issue #116. Legacy CoreTextField only calls bringIntoView on focus gain, not when
// typing, moving the caret or shrinking the visible room. This helper requests the caret's line
// into the enclosing scroll container on those changes without jumping when already visible.)

private val CaretBottomPad = 8.dp
private val BodySmallFallbackLineHeight = 16.sp
private const val DEFAULT_ERROR_TEXT = "Invalid input"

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

/** Mutable holder for a capped field's internal scroll offset; not Compose state so drags never trigger effects. */
private class ScrollTracker {
    var offset: Float = 0f
    var max: Float = 0f

    fun updateMax(layoutHeight: Int, viewportHeight: Int) {
        max = if (viewportHeight > 0) (layoutHeight - viewportHeight).coerceAtLeast(0).toFloat() else 0f
        offset = offset.coerceIn(0f, max)
    }

    fun onConsumedY(consumedY: Float) {
        // Vertical TextFieldScroll uses reverseDirection = true: finger down gives consumedY > 0 (offset decreases).
        offset = (offset - consumedY).coerceIn(0f, max)
    }
}

/** Tracks which selection end moved last so dragging the start handle follows the start. */
private class SelectionTracker(initial: TextRange) {
    var previous: TextRange = initial
    var followedStart: Boolean = false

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
            else -> if (followedStart) current.start else current.end
        }
        previous = current
        return offset
    }
}

/** Hooks that keep a text field's caret visible inside an enclosing scrolling container. */
internal class CaretFollow(
    /** Attach to the focusable field. */
    val modifier: Modifier,
    /** Attach to the inner text area (same as [modifier] for a bare BasicTextField). */
    val innerModifier: Modifier,
    val onTextLayout: (TextLayoutResult) -> Unit,
)

/**
 * Bridges a [String] state to [TextFieldValue] the way Foundation's `BasicTextField(String)` does,
 * keeping caret and IME composition intact across late or truncated updates.
 */
@Composable
internal fun rememberStringFieldValue(
    value: String,
    onValueChange: (String) -> Unit,
): Pair<TextFieldValue, (TextFieldValue) -> Unit> {
    var tfvState by remember { mutableStateOf(TextFieldValue(text = value)) }
    val tfv = tfvState.copy(text = value)
    SideEffect {
        if (tfv.selection != tfvState.selection || tfv.composition != tfvState.composition) {
            tfvState = tfv
        }
    }
    var lastText by remember(value) { mutableStateOf(value) }
    val onChange: (TextFieldValue) -> Unit = { next ->
        tfvState = next
        val changed = lastText != next.text
        lastText = next.text
        if (changed) onValueChange(next.text)
    }
    return tfv to onChange
}

/**
 * Watches [value] and the visible height above the keyboard while the field is focused, asking any
 * enclosing scroll container to bring the active caret's line into view when the text or selection
 * changes or when the visible room shrinks.
 */
@Composable
internal fun rememberCaretFollow(
    value: TextFieldValue,
    visualTransformation: VisualTransformation = VisualTransformation.None,
    separateInner: Boolean = false,
): CaretFollow {
    val requester = remember { BringIntoViewRequester() }
    var focused by remember { mutableStateOf(false) }
    var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
    var innerHeight by remember { mutableIntStateOf(0) }
    var lastRequested by remember { mutableStateOf<Pair<String, TextRange>?>(null) }
    val scroll = remember { ScrollTracker() }
    val selection = remember { SelectionTracker(value.selection) }

    val density = LocalDensity.current
    val room = (with(density) { LocalScreen.current.height.roundToPx() } - WindowInsets.ime.getBottom(density))
        .coerceAtLeast(0)
    val tracker = remember { RoomTracker(room) }
    val padPx = with(density) { CaretBottomPad.toPx() }

    LaunchedEffect(focused, value.text, value.selection, layout, room) {
        tracker.onGrow(room)
        val shrunk = tracker.isShrink(room)
        val currentLayout = layout
        if (focused && currentLayout != null) {
            val transformed = visualTransformation.filter(value.annotatedString)
            val key = value.text to value.selection
            val ready = currentLayout.layoutInput.text.text == transformed.text.text
            if (ready && (key != lastRequested || shrunk)) {
                val textChanged = lastRequested?.first != value.text
                val rawOffset = selection.targetOffset(value.selection, textChanged)
                if (rawOffset != null) {
                    val caret = transformed.offsetMapping
                        .originalToTransformed(rawOffset)
                        .coerceIn(0, currentLayout.layoutInput.text.length)
                    requester.bringIntoView(visibleCaretRect(currentLayout, caret, innerHeight, scroll, padPx))
                }
                lastRequested = key
                tracker.commit(room)
            }
        } else {
            tracker.commit(room)
        }
    }

    val nested = remember(scroll) {
        object : NestedScrollConnection {
            override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
                scroll.onConsumedY(consumed.y)
                return Offset.Zero
            }
        }
    }
    val focusMod = Modifier.onFocusChanged { focused = it.hasFocus }.nestedScroll(nested)
    val innerMod = Modifier
        .onSizeChanged { size ->
            innerHeight = size.height
            layout?.let { scroll.updateMax(it.size.height, size.height) }
        }
        .bringIntoViewRequester(requester)
    val onLayout: (TextLayoutResult) -> Unit = { result ->
        layout = result
        scroll.updateMax(result.size.height, innerHeight)
    }
    return if (separateInner) {
        CaretFollow(modifier = focusMod, innerModifier = innerMod, onTextLayout = onLayout)
    } else {
        CaretFollow(modifier = focusMod.then(innerMod), innerModifier = Modifier, onTextLayout = onLayout)
    }
}

private fun visibleCaretRect(
    layout: TextLayoutResult,
    caret: Int,
    innerHeight: Int,
    scroll: ScrollTracker,
    padPx: Float,
): Rect {
    val cursor = layout.getCursorRect(caret)
    val viewport = if (innerHeight > 0) innerHeight.toFloat() else layout.size.height.toFloat()
    scroll.updateMax(layout.size.height, innerHeight)
    if (cursor.bottom > scroll.offset + viewport) scroll.offset = (cursor.bottom - viewport).coerceIn(0f, scroll.max)
    if (cursor.top < scroll.offset) scroll.offset = cursor.top.coerceIn(0f, scroll.max)
    val top = (cursor.top - scroll.offset).coerceIn(0f, viewport)
    val bottom = (cursor.bottom - scroll.offset + padPx).coerceIn(top, viewport)
    return Rect(cursor.left, top, cursor.right.coerceAtLeast(cursor.left + 1f), bottom)
}

/** Options for [CaretOutlinedField]. */
internal data class OutlinedFieldConfig(
    val enabled: Boolean = true,
    val minLines: Int = 1,
    val maxLines: Int = Int.MAX_VALUE,
    val singleLine: Boolean = false,
    val isError: Boolean = false,
    val supportingText: String? = null,
    val keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
)

/**
 * An outlined text field matching Material 3 1.4.0's `OutlinedTextField(String)` layout, colours,
 * selection colours and semantics, while keeping caret/composition intact and following the caret
 * into view inside a scrolling page.
 */
@Composable
internal fun CaretOutlinedField(
    value: String,
    onValueChange: (String) -> Unit,
    label: String,
    modifier: Modifier = Modifier,
    config: OutlinedFieldConfig = OutlinedFieldConfig(),
) {
    val (tfv, onFieldChange) = rememberStringFieldValue(value, onValueChange)
    val follow = rememberCaretFollow(tfv, separateInner = true)
    val interaction = remember { MutableInteractionSource() }
    val colors = OutlinedTextFieldDefaults.colors()
    val focused by interaction.collectIsFocusedAsState()
    val textColor = LocalTextStyle.current.color.takeOrElse {
        when {
            !config.enabled -> colors.disabledTextColor
            config.isError -> colors.errorTextColor
            focused -> colors.focusedTextColor
            else -> colors.unfocusedTextColor
        }
    }
    val errorMod = if (config.isError) {
        Modifier.semantics { error(config.supportingText ?: DEFAULT_ERROR_TEXT) }
    } else {
        Modifier
    }
    val labelPad = minimizedLabelHalfHeight()

    CompositionLocalProvider(LocalTextSelectionColors provides colors.textSelectionColors) {
        BasicTextField(
            value = tfv,
            onValueChange = onFieldChange,
            enabled = config.enabled,
            textStyle = LocalTextStyle.current.merge(TextStyle(color = textColor)),
            cursorBrush = SolidColor(if (config.isError) colors.errorCursorColor else colors.cursorColor),
            keyboardOptions = config.keyboardOptions,
            singleLine = config.singleLine,
            minLines = if (config.singleLine) 1 else config.minLines,
            maxLines = if (config.singleLine) 1 else config.maxLines,
            interactionSource = interaction,
            onTextLayout = follow.onTextLayout,
            modifier = modifier
                .semantics(mergeDescendants = true) {}
                .padding(top = labelPad)
                .then(errorMod)
                .defaultMinSize(OutlinedTextFieldDefaults.MinWidth, OutlinedTextFieldDefaults.MinHeight)
                .then(follow.modifier),
            decorationBox = { inner ->
                OutlinedFieldDecoration(tfv.text, label, config, interaction, colors) {
                    Box(modifier = follow.innerModifier) { inner() }
                }
            },
        )
    }
}

@Composable
private fun minimizedLabelHalfHeight(): Dp {
    val lineHeight = MaterialTheme.typography.bodySmall.lineHeight
    val effective = if (lineHeight.isSp) lineHeight else BodySmallFallbackLineHeight
    return with(LocalDensity.current) { effective.toDp() / 2 }
}

@Suppress("LongParameterList")
@Composable
private fun OutlinedFieldDecoration(
    text: String,
    label: String,
    config: OutlinedFieldConfig,
    interaction: MutableInteractionSource,
    colors: TextFieldColors,
    content: @Composable () -> Unit,
) {
    OutlinedTextFieldDefaults.DecorationBox(
        value = text,
        innerTextField = content,
        enabled = config.enabled,
        singleLine = config.singleLine,
        visualTransformation = VisualTransformation.None,
        interactionSource = interaction,
        isError = config.isError,
        label = { Text(label) },
        supportingText = config.supportingText?.let { { Text(it) } },
        colors = colors,
        container = {
            OutlinedTextFieldDefaults.Container(
                enabled = config.enabled,
                isError = config.isError,
                interactionSource = interaction,
                colors = colors,
                shape = OutlinedTextFieldDefaults.shape,
            )
        },
    )
}
