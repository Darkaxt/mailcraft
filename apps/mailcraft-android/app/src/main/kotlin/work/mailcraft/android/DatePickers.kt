// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
@file:OptIn(ExperimentalMaterial3Api::class)

package work.mailcraft.android

import android.text.format.DateFormat
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.DisplayMode
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimeInput
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.coerceIn
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import java.time.LocalTime

// (The fork: the panes of a folding phone. One date and one time picker for the calendar and the tasks, drawn
// by the app: the system's own can't be kept off a hinge. Where there is no room for a month or a clock face
// (above a hinge that lies across, in a narrow or low window), both are typed.)

/** What the picker's month takes: it is never drawn narrower. The height is with the bars of the system. */
private val MonthWidth = 360.dp
private val MonthHeight = 624.dp
private val MostEdge = 16.dp

/** The years the calendar's pages have. */
private const val FIRST_YEAR = 1900
private const val LAST_YEAR = 2299

/** The years to pick from: the calendar's, and that of the date itself. */
internal fun pickYears(year: Int?): IntRange =
    minOf(FIRST_YEAR, year ?: FIRST_YEAR)..maxOf(LAST_YEAR, year ?: LAST_YEAR)

/** Whether a month (or a clock face) fits where questions stand. */
internal fun monthFits(screen: Screen): Boolean {
    val stand = standOf(screen)
    val wide = stand?.takeIf { it.band.upright }?.size ?: screen.width
    val high = stand?.takeIf { !it.band.upright }?.size ?: screen.height
    return wide >= MonthWidth && high >= MonthHeight
}

/** What is left beside a month on its side of an upright fold, when that is less than a dialog's usual edge. */
private fun monthEdge(screen: Screen): Dp {
    val side = standOf(screen)?.takeIf { it.band.upright }?.size ?: return MostEdge
    return ((side - MonthWidth) / 2).coerceIn(0.dp, MostEdge)
}

/** Asks for a day (as `2026-12-28`); null: none was picked. */
@Composable
internal fun DatePickChoice(texts: Texts, due: String?, onDone: (String?) -> Unit) {
    val screen = LocalScreen.current
    val fits = monthFits(screen)
    val mode = if (fits) DisplayMode.Picker else DisplayMode.Input
    val state = rememberDatePickerState(
        initialSelectedDateMillis = dateToMillis(due),
        yearRange = pickYears(due?.let(::parseDay)?.year),
        initialDisplayMode = mode,
    )
    LaunchedEffect(mode) { state.displayMode = mode }
    val confirm = @Composable {
        TextButton(onClick = { onDone(state.selectedDateMillis?.let(::millisToDate)) }) { Text(texts.t("OK")) }
    }
    val cancel = @Composable { TextButton(onClick = { onDone(null) }) { Text(texts.t("Cancel")) } }
    if (!fits) {
        AppAlert(
            onDismissRequest = { onDone(null) },
            confirmButton = confirm,
            dismissButton = cancel,
            text = { DatePicker(state = state, title = null, headline = null, showModeToggle = false) },
        )
        return
    }
    val edge = monthEdge(screen)
    // (A window as wide as the screen, which this dialog has by itself, can't stand on one side of a fold.)
    val beside = standOf(screen)?.band?.upright == true
    DatePickerDialog(
        onDismissRequest = { onDone(null) },
        modifier = Modifier.halfAtMost(edge),
        confirmButton = {
            KeepOffHinge(edge)
            confirm()
        },
        dismissButton = cancel,
        properties = DialogProperties(usePlatformDefaultWidth = beside),
    ) { DatePicker(state = state) }
}

/** Asks for a time of day, in the clock style the phone is set to; null: none was picked. */
@Composable
internal fun TimePickChoice(texts: Texts, time: LocalTime, onDone: (LocalTime?) -> Unit) {
    val fits = monthFits(LocalScreen.current)
    val context = LocalContext.current
    val state = rememberTimePickerState(time.hour, time.minute, DateFormat.is24HourFormat(context))
    AppAlert(
        onDismissRequest = { onDone(null) },
        confirmButton = {
            TextButton(onClick = { onDone(LocalTime.of(state.hour, state.minute)) }) { Text(texts.t("OK")) }
        },
        dismissButton = { TextButton(onClick = { onDone(null) }) { Text(texts.t("Cancel")) } },
        text = { if (fits) TimePicker(state) else TimeInput(state) },
    )
}
