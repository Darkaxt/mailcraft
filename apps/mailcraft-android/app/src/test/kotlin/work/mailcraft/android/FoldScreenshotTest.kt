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

    /** Low, narrow and in the largest text: why it is held comes first, and the rest scrolls. */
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

        fun DeviceConfig.turned() =
            copy(screenWidth = screenHeight, screenHeight = screenWidth, orientation = ScreenOrientation.LANDSCAPE)
    }
}
