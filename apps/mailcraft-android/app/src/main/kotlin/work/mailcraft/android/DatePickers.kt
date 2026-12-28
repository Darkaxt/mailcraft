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
import java.time.LocalTime

// (The fork: the panes of a folding phone. One date and one time picker for the calendar and the tasks, drawn
// by the app: the system's own can't be kept off a hinge. Above a hinge that lies across there is no room for a
// month or a clock face, so both are typed there.)

/** Asks for a day (as `2026-12-28`); null: none was picked. */
@Composable
internal fun DatePickChoice(texts: Texts, due: String?, onDone: (String?) -> Unit) {
    val low = LocalScreen.current.panes == Panes.Laptop
    val state = rememberDatePickerState(initialSelectedDateMillis = dateToMillis(due))
    LaunchedEffect(low) { state.displayMode = if (low) DisplayMode.Input else DisplayMode.Picker }
    DatePickerDialog(
        onDismissRequest = { onDone(null) },
        modifier = Modifier.halfAtMost(),
        confirmButton = {
            KeepOffHinge()
            TextButton(onClick = { onDone(state.selectedDateMillis?.let(::millisToDate)) }) { Text(texts.t("OK")) }
        },
        dismissButton = { TextButton(onClick = { onDone(null) }) { Text(texts.t("Cancel")) } },
    ) { DatePicker(state = state) }
}

/** Asks for a time of day, in the clock style the phone is set to; null: none was picked. */
@Composable
internal fun TimePickChoice(texts: Texts, time: LocalTime, onDone: (LocalTime?) -> Unit) {
    val low = LocalScreen.current.panes == Panes.Laptop
    val context = LocalContext.current
    val state = rememberTimePickerState(time.hour, time.minute, DateFormat.is24HourFormat(context))
    AppAlert(
        onDismissRequest = { onDone(null) },
        confirmButton = {
            TextButton(onClick = { onDone(LocalTime.of(state.hour, state.minute)) }) { Text(texts.t("OK")) }
        },
        dismissButton = { TextButton(onClick = { onDone(null) }) { Text(texts.t("Cancel")) } },
        text = { if (low) TimeInput(state) else TimePicker(state) },
    )
}
