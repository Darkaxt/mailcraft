// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import app.cash.paparazzi.DeviceConfig
import app.cash.paparazzi.Paparazzi
import com.android.ide.common.rendering.api.SessionParams
import com.android.resources.Density
import com.android.resources.NightMode
import com.android.resources.ScreenOrientation
import org.junit.Rule
import org.junit.Test

/** The shell on a folding phone: its cover screen, unfolded both ways, half folded both ways, zoomed and split. */
class FoldScreenshotTest {
    @get:Rule
    val paparazzi = Paparazzi(
        deviceConfig = COVER,
        renderingMode = SessionParams.RenderingMode.NORMAL,
        maxPercentDifference = TOLERANCE,
    )

    private val entry = Corpus.plain
    private val reading = NavState().openMessage(entry.view.id)
    private val read = ShellShots.data.copy(reading = ReadingShots.ui(entry))
    private val writing = read.copy(compose = ComposerShots.reply())

    @Suppress("LongParameterList")
    private fun shoot(
        name: String,
        device: DeviceConfig,
        nav: NavState = reading,
        data: ShellData = read,
        fold: Fold? = null,
        typing: Boolean = false,
    ) {
        paparazzi.unsafeUpdateConfig(device)
        paparazzi.snapshot("fold_$name") { ShellShots.Shell(nav, with = data, fold = fold, typing = typing) }
    }

    @Test
    fun coverList() = shoot("cover_list", COVER, NavState())

    @Test
    fun coverMessage() = shoot("cover_message", COVER)

    @Test
    fun coverOnItsSide() = shoot("cover_side", COVER.turned())

    @Test
    fun sidewaysMessage() = shoot("sideways_message", INNER.turned())

    @Test
    fun sidewaysMessageDark() = shoot("sideways_message_dark", INNER.turned().copy(nightMode = NightMode.NIGHT))

    @Test
    fun sidewaysNothingSelected() = shoot("sideways_list", INNER.turned(), NavState())

    @Test
    fun uprightMessage() = shoot("upright_message", INNER)

    @Test
    fun uprightNothingSelected() = shoot("upright_list", INNER, NavState())

    @Test
    fun uprightPaneKept() =
        shoot("upright_pane_kept", INNER, NavState(), ShellShots.data.copy(prefs = ReadingPrefs(hideEmptyPane = false)))

    @Test
    fun uprightAccountChoice() = adding("upright_account_choice", AddAccountState.Choice)

    @Test
    fun uprightMailServers() {
        val setup = SetupForm(
            username = "ada@example.org",
            incoming = ServerForm("imap.example.org", "993", startTls = false),
            outgoing = ServerForm("smtp.example.org", "587", startTls = true),
        )
        val form = AddAccountState.Mail("ada@example.org", "Ada Example", setup, showServers = true)
        adding("upright_mail_servers", form)
    }

    private fun adding(name: String, state: AddAccountState) =
        shoot(name, INNER, NavState().openAddAccount(), ShellShots.data.copy(accountsUi = AccountsUi(add = state)))

    @Test
    fun bookMessage() = shoot("book_message", INNER, fold = BOOK)

    @Test
    fun bookNothingSelected() = shoot("book_list", INNER, NavState(), fold = BOOK)

    @Test
    fun bookWriting() = shoot("book_writing", INNER, data = writing, fold = BOOK)

    @Test
    fun bookSettings() = shoot("book_settings", INNER, NavState().openSettings(), fold = BOOK)

    @Test
    fun laptopMessage() = shoot("laptop_message", INNER.turned(), fold = LAPTOP)

    @Test
    fun laptopWriting() = shoot("laptop_writing", INNER.turned(), data = writing, fold = LAPTOP)

    @Test
    fun laptopTyping() = shoot("laptop_typing", INNER.turned(), data = writing, fold = LAPTOP, typing = true)

    @Test
    fun laptopPeople() = shoot("laptop_people", INNER.turned(), NavState().select(Tab.People), fold = LAPTOP)

    @Test
    fun laptopNothingSelected() = shoot("laptop_list", INNER.turned(), NavState(), fold = LAPTOP)

    /** The fold is near an edge of the window: the app stands on the larger side. */
    @Test
    fun asideUpright() = shoot("aside_upright", INNER, fold = Fold(upright = true, from = 1700, to = 1700))

    @Test
    fun asideAcross() = shoot("aside_across", INNER, NavState(), fold = Fold(upright = false, from = 300, to = 300))

    @Test
    fun bookOpening() = opening("book_opening", INNER, BOOK, Phase.Loading)

    @Test
    fun laptopFailed() = opening("laptop_failed", INNER.turned(), LAPTOP, Phase.Failed)

    private fun opening(name: String, device: DeviceConfig, fold: Fold, phase: Started) {
        paparazzi.unsafeUpdateConfig(device)
        paparazzi.snapshot("fold_$name") {
            ShellShots.Fixed { WithScreen(fold) { Root(phase, version = "", chosenLanguage = "") {} } }
        }
    }

    /** A message that may have gone: said over the list, and in the message itself. */
    @Test
    fun heldNotice() = shoot("held_notice", COVER, NavState(), data = read.copy(held = listOf(held)))

    /** Above the hinge it is a line that leaves the bar and the message their room, also with another. */
    @Test
    fun laptopHeldNotice() = shoot("laptop_held", INNER.turned(), data = read.copy(held = listOf(other)), fold = LAPTOP)

    /** A tiny window in the largest text, with a warning that stays: the filtered mail has its room. */
    @Test
    fun tinyFiltered() = shoot("tiny_filtered", TINY, NavState(), data = warned.copy(mail = unread))

    /** The same with nothing found. */
    @Test
    fun tinyNothingFound() =
        shoot("tiny_nothing", TINY, NavState(), data = warned.copy(mail = ShellShots.listUi(emptyList(), UNREAD)))

    @Test
    fun tinyPeople() = shoot("tiny_people", TINY, NavState().select(Tab.People), data = warnedWithPeople)

    @Test
    fun tinyTasks() = shoot("tiny_tasks", TINY, NavState().select(Tab.Tasks), data = warnedWithPeople)

    /** Just high enough not to be a low window: the same rules hold. */
    @Test
    fun squareFiltered() =
        shoot("square_filtered", SQUARE, NavState(), data = warned.copy(mail = unread, held = listOf(held)))

    @Test
    fun tinyCalendar() = calendar("tiny_calendar", CalendarShots.state(CalendarMode.Agenda))

    /** A week has a head of its own: scrolled up, its hours have the room. */
    @Test
    fun tinyWeek() = calendar("tiny_week", CalendarShots.week())

    private fun calendar(name: String, state: CalendarUiState) {
        paparazzi.unsafeUpdateConfig(TINY)
        paparazzi.snapshot("fold_$name") {
            val pane = CalendarPane(state, CalendarActions())
            ShellShots.Shell(NavState().select(Tab.Calendar), with = warned, calendar = pane)
        }
    }

    @Test
    fun tinyWriting() = shoot("tiny_writing", TINY, data = warned.copy(compose = writing.compose))

    @Test
    fun tinySettings() = shoot("tiny_settings", TINY, NavState().openSettings(), data = warned)

    @Test
    fun tinyMessage() = shoot("tiny_message", TINY, data = warned)

    private val warned = read.copy(accountsUi = read.accountsUi.copy(savingOff = true, saveFailed = true))
    private val warnedWithPeople = PeopleTasksShots.shown(warned).copy(accountsUi = warned.accountsUi)
    private val unread = ShellShots.listUi(
        ShellShots.rows.filter { it.unread }, UNREAD, offline = true,
    )

    /** Low, narrow and in the largest text: that it is held, in one line that opens the rest. */
    @Test
    fun lowHeldNotice() = shoot(
        "low_held_largest", COVER.turned().copy(screenWidth = COVER.screenHeight / 2, fontScale = LARGEST), NavState(),
        data = read.copy(held = listOf(held)),
    )

    @Test
    fun laptopNoticesLargeText() = shoot(
        "laptop_notices_large", INNER.turned().copy(fontScale = LARGE), fold = LAPTOP,
        data = read.copy(held = listOf(other), accountsUi = read.accountsUi.copy(saveFailed = true)),
    )

    @Test
    fun heldMessage() = shoot("held_message", COVER, data = read.copy(held = listOf(held)))

    private val held = HeldMail(
        entry.view.id, 1uL, "Quarterly numbers",
        "It may have been sent: it was handed to the server, and the answer never came back (another mailbox was " +
            "opened, or MailCraft stopped). Look in Sent Items before you send it again.",
    )

    private val other = held.copy(id = held.id + 1u)

    @Test
    fun zoomedIn() = shoot("zoomed_in", INNER.turned().copy(density = Density.create(560)))

    @Test
    fun zoomedOut() = shoot("zoomed_out", INNER.turned().copy(density = Density.create(360)))

    @Test
    fun largeText() = shoot("large_text", INNER.turned().copy(fontScale = LARGE))

    @Test
    fun largestText() = shoot("largest_text", INNER.copy(fontScale = LARGEST))

    @Test
    fun split() = shoot("split", INNER.copy(screenWidth = INNER.screenWidth / 2))

    private companion object {
        /** 411 by 960 dp. */
        val COVER = DeviceConfig.PIXEL_5.copy(screenWidth = 1080, screenHeight = 2520, density = Density.create(420))

        /** 750 by 832 dp. */
        val INNER = COVER.copy(screenWidth = 1968, screenHeight = 2184)
        val BOOK = Fold(upright = true, from = 984, to = 984)
        val LAPTOP = Fold(upright = false, from = 984, to = 984)
        const val LARGE = 1.3f
        const val LARGEST = 2f

        /** 480 by 320 dp, in the largest text. */
        val TINY = COVER.turned().copy(screenWidth = 1260, screenHeight = 840, fontScale = LARGEST)
        val SQUARE = TINY.copy(screenHeight = 1260)
        val UNREAD = MailQuery(1uL, filter = ListFilter.Unread)

        fun DeviceConfig.turned() =
            copy(screenWidth = screenHeight, screenHeight = screenWidth, orientation = ScreenOrientation.LANDSCAPE)
    }
}
