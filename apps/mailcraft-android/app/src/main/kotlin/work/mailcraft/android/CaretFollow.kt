// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
@file:OptIn(ExperimentalMaterial3Api::class)

package work.mailcraft.android

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.scrollable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.LocalTextSelectionColors
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.takeOrElse
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onLayoutRectChanged
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.error
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.resolveDefaults
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

// (The fork: issues #116, #118, #119. Legacy CoreTextField only calls bringIntoView on focus gain,
// not when typing, moving the caret, rewrapping on fold or shrinking the visible keyboard room.
// For capped multiline fields we own the vertical scroll container inside the decoration so
// bringIntoView bubbles through both the field's cap and the enclosing page in real coordinates.)

private val CaretBottomPad = 8.dp
private val BodySmallFallbackLineHeight = 16.sp
private const val DEFAULT_ERROR_TEXT = "Invalid input"
private const val SAMPLE_LINE = "HHHHHHHHHH"

/** Hooks that keep a text field's caret visible inside enclosing scrolling containers. */
internal class CaretFollow(
    /** Attach to the focusable field. */
    val modifier: Modifier,
    /** Attach to the unscrolled inner text area (same as [modifier] for a bare BasicTextField). */
    val innerModifier: Modifier,
    val onTextLayout: (TextLayoutResult) -> Unit,
)

private class CaretFollowState(initialSelection: TextRange, initialRoom: Int) {
    val requester = BringIntoViewRequester()
    val selection = SelectionTracker(initialSelection)
    val visibility = VisibilityTracker()
    val roomTracker = RoomTracker(initialRoom)
    var focused by mutableStateOf(false)
    var layout by mutableStateOf<TextLayoutResult?>(null)
    var latestLayout: TextLayoutResult? = null
    var coords: LayoutCoordinates? = null
    var lastRequested: Pair<String, TextRange>? = null
    var revealSeq by mutableIntStateOf(0)
    var lastRevealSeq: Int = 0
}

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
 * Watches [value], layout width and keyboard room while the field is focused, asking enclosing
 * scroll containers to bring the active caret's line into view without jumping when already visible
 * or when the reader manually scrolled away.
 */
@Composable
internal fun rememberCaretFollow(
    value: TextFieldValue,
    visualTransformation: VisualTransformation = VisualTransformation.None,
    separateInner: Boolean = false,
): CaretFollow {
    val density = LocalDensity.current
    val room = (with(density) { LocalScreen.current.height.roundToPx() } - WindowInsets.ime.getBottom(density))
        .coerceAtLeast(0)
    val state = remember { CaretFollowState(value.selection, room) }
    val padPx = with(density) { CaretBottomPad.toPx() }

    CaretFollowEffect(state, value, visualTransformation, room, padPx)

    val focusMod = Modifier.onFocusChanged { state.focused = it.hasFocus }
    val innerMod = Modifier.caretInnerModifier(state, value, visualTransformation)
    val onLayout: (TextLayoutResult) -> Unit = { result ->
        state.latestLayout = result
        state.layout = result
    }
    return if (separateInner) {
        CaretFollow(modifier = focusMod, innerModifier = innerMod, onTextLayout = onLayout)
    } else {
        CaretFollow(modifier = focusMod.then(innerMod), innerModifier = Modifier, onTextLayout = onLayout)
    }
}

@Composable
private fun CaretFollowEffect(
    state: CaretFollowState,
    value: TextFieldValue,
    visualTransformation: VisualTransformation,
    room: Int,
    padPx: Float,
) {
    LaunchedEffect(state.focused, value.text, value.selection, state.layout, room, state.revealSeq) {
        state.roomTracker.onGrow(room)
        val shrunk = state.roomTracker.isShrink(room)
        val reveal = state.revealSeq != state.lastRevealSeq
        val currentLayout = state.layout
        if (state.focused && currentLayout != null) {
            val transformed = visualTransformation.filter(value.annotatedString)
            val key = value.text to value.selection
            val ready = currentLayout.layoutInput.text.text == transformed.text.text
            val needsFollow = key != state.lastRequested || shrunk || reveal
            if (ready && needsFollow) {
                val rawOffset = if (key != state.lastRequested) {
                    state.selection.targetOffset(value.selection, state.lastRequested?.first != value.text)
                } else {
                    state.selection.currentOffset(value.selection)
                }
                if (rawOffset != null) {
                    val maxIdx = currentLayout.layoutInput.text.length
                    val caret = transformed.offsetMapping.originalToTransformed(rawOffset).coerceIn(0, maxIdx)
                    state.requester.bringIntoView(caretRect(currentLayout, caret, padPx))
                }
                state.lastRequested = key
                state.lastRevealSeq = state.revealSeq
                state.roomTracker.commit(room)
            }
        } else {
            state.lastRevealSeq = state.revealSeq
            state.roomTracker.commit(room)
        }
    }
}

private fun Modifier.caretInnerModifier(
    state: CaretFollowState,
    value: TextFieldValue,
    visualTransformation: VisualTransformation,
): Modifier = this
    .onGloballyPositioned { coords ->
        state.coords = coords
        updateVisibility(state, value, visualTransformation)
    }
    .onLayoutRectChanged(throttleMillis = 0L, debounceMillis = 0L) {
        updateVisibility(state, value, visualTransformation)
    }
    .bringIntoViewRequester(state.requester)

private fun updateVisibility(
    state: CaretFollowState,
    value: TextFieldValue,
    visualTransformation: VisualTransformation,
) {
    val coords = state.coords?.takeIf { it.isAttached }
    val textLayout = state.latestLayout
    if (coords != null && textLayout != null) {
        val transformed = visualTransformation.filter(value.annotatedString)
        val maxIdx = textLayout.layoutInput.text.length
        val raw = state.selection.currentOffset(value.selection)
        val idx = transformed.offsetMapping.originalToTransformed(raw).coerceIn(0, maxIdx)
        val rect = caretRect(textLayout, idx, 0f)
        val sample = VisibilitySample(
            clippedInRoot = coords.boundsInRoot(),
            topLeftInRootY = coords.positionInRoot().y,
            layoutWidth = textLayout.size.width,
            caret = rect,
            ancestorHeights = ancestorHeightsOf(coords),
        )
        val reveal = state.visibility.onPositioned(sample, state.focused)
        if (reveal) state.revealSeq++
    }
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
 * selection colours and semantics, while keeping caret/composition intact and owning any `maxLines`
 * vertical scroll so `bringIntoView` scrolls both the field and the enclosing page cleanly.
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
    val mergedStyle = LocalTextStyle.current.merge(TextStyle(color = textColor))
    val errorMod = if (config.isError) {
        Modifier.semantics { error(config.supportingText ?: DEFAULT_ERROR_TEXT) }
    } else {
        Modifier
    }
    val capped = !config.singleLine && config.maxLines < Int.MAX_VALUE
    val capHeight = if (capped) maxLinesHeight(mergedStyle, config.maxLines) else Dp.Unspecified
    val scroll = rememberScrollState()
    // (The drag that scrolls capped notes is taken outside the field's own gestures, as the library's field
    // does: inside them it takes the drag before a held word's selection can grow. Issue #122.)
    val scrollMod = if (capped) {
        Modifier.scrollable(scroll, Orientation.Vertical, reverseDirection = true)
    } else {
        Modifier
    }
    val fieldMod = modifier
        .semantics(mergeDescendants = true) {}
        .padding(top = minimizedLabelHalfHeight())
        .then(errorMod)
        .defaultMinSize(OutlinedTextFieldDefaults.MinWidth, OutlinedTextFieldDefaults.MinHeight)
        .then(follow.modifier)
        .then(scrollMod)

    CompositionLocalProvider(LocalTextSelectionColors provides colors.textSelectionColors) {
        BasicTextField(
            value = tfv,
            onValueChange = onFieldChange,
            enabled = config.enabled,
            textStyle = mergedStyle,
            cursorBrush = SolidColor(if (config.isError) colors.errorCursorColor else colors.cursorColor),
            keyboardOptions = config.keyboardOptions,
            singleLine = config.singleLine,
            minLines = if (config.singleLine) 1 else config.minLines,
            maxLines = if (config.singleLine) 1 else Int.MAX_VALUE,
            interactionSource = interaction,
            onTextLayout = follow.onTextLayout,
            modifier = fieldMod,
            decorationBox = { inner ->
                OutlinedFieldDecoration(tfv.text, label, config, interaction, colors) {
                    CappedInnerBox(scroll.takeIf { capped }, capHeight, follow.innerModifier, inner)
                }
            },
        )
    }
}

@Composable
private fun CappedInnerBox(
    scroll: ScrollState?,
    capHeight: Dp,
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    if (scroll != null) {
        Box(modifier = Modifier.heightIn(max = capHeight).verticalScroll(scroll, enabled = false)) {
            Box(modifier = modifier) { content() }
        }
    } else {
        Box(modifier = modifier) { content() }
    }
}

@Composable
private fun maxLinesHeight(textStyle: TextStyle, maxLines: Int): Dp {
    val measurer = rememberTextMeasurer()
    val density = LocalDensity.current
    val layoutDirection = LocalLayoutDirection.current
    val resolved = remember(textStyle, layoutDirection) { resolveDefaults(textStyle, layoutDirection) }
    val heightPx = remember(measurer, resolved, density, maxLines) {
        val one = measurer.measure(SAMPLE_LINE, style = resolved, maxLines = 1).size.height
        val two = measurer.measure("$SAMPLE_LINE\n$SAMPLE_LINE", style = resolved, maxLines = 2).size.height
        one + (two - one) * (maxLines - 1)
    }
    return with(density) { heightPx.toDp() }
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
