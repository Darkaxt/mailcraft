// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** How a window is divided and where its panes are, at the sizes of a folding phone (and of the others). */
class PanesTest {
    private fun panes(width: Dp, height: Dp, text: Float = 1f, hinge: Hinge? = null) =
        panesFor(width, height, text, hinge)

    @Test
    fun `the window's size decides, three panes then two then one`() {
        assertEquals("unfolded, sideways", Panes.Three, panes(832.dp, 750.dp))
        assertEquals("unfolded, upright", Panes.Two, panes(750.dp, 832.dp))
        assertEquals("the cover screen", Panes.One, panes(411.dp, 960.dp))
        assertEquals("the cover screen on its side", Panes.One, panes(960.dp, 411.dp))
        assertEquals("half of a split screen", Panes.One, panes(416.dp, 750.dp))
        assertEquals("a tablet upright", Panes.Two, panes(800.dp, 1280.dp))
        assertEquals("a tablet on its side", Panes.Three, panes(1280.dp, 800.dp))
        assertEquals("large text needs wider panes", Panes.Two, panes(832.dp, 750.dp, text = 1.3f))
        assertEquals("the largest text", Panes.One, panes(832.dp, 750.dp, text = 2f))
    }

    @Test
    fun `a fold is a band across the window, mirrored right to left`() {
        val density = Density(2f)
        val fold = Fold(upright = true, from = 800, to = 800)
        assertEquals(Hinge(true, 392.dp, 408.dp), hingeOf(fold, 800.dp, 700.dp, density, rtl = false))
        assertNull("a window at one side of it", hingeOf(fold, 390.dp, 700.dp, density, rtl = false))
        assertEquals("near its edge", Hinge(true, 392.dp, 408.dp), hingeOf(fold, 420.dp, 700.dp, density, rtl = false))
        val aside = Fold(upright = true, from = 600, to = 640)
        assertEquals(Hinge(true, 480.dp, 500.dp), hingeOf(aside, 800.dp, 700.dp, density, rtl = true))
        assertNull(hingeOf(null, 800.dp, 700.dp, density, rtl = false))
    }

    /** A split window reaches a little over the fold: all of it stands on the larger side. */
    @Test
    fun `where one side of the fold holds nothing the app stands on the other`() {
        val upright = Hinge(true, 392.dp, 408.dp)
        val left = screenOf(DpSize(420.dp, 700.dp), upright, 1f)
        assertEquals(DpSize(392.dp, 700.dp), DpSize(left.width, left.height))
        assertEquals(Panes.One to null, left.panes to left.hinge)
        assertEquals("questions too", Stand(upright, after = false, DpSize(420.dp, 700.dp)), standOf(left))
        val near = Hinge(false, 92.dp, 108.dp)
        val low = screenOf(DpSize(800.dp, 700.dp), near, 1f)
        assertEquals(DpSize(800.dp, 592.dp), DpSize(low.width, low.height))
        assertEquals("below it", 592.dp, standOf(low)?.size)
        assertEquals("two halves", Panes.Book, screenOf(DpSize(800.dp, 700.dp), upright, 1f).panes)
        val shallow = screenOf(DpSize(800.dp, 536.dp), Hinge(false, 220.dp, 236.dp), 1f)
        assertEquals("no room above for a bar, a notice and a pane", 300.dp to null, shallow.height to shallow.hinge)
    }

    @Test
    fun `a sheet no higher than its half has its foot at that half's`() {
        val across = Hinge(false, 420.dp, 436.dp)
        val window = DpSize(880.dp, 852.dp)
        val below = Stand(across, after = true, window)
        assertEquals("the window's foot", 852.dp, below.shift.y + below.size)
        val above = Stand(across, after = false, window)
        assertEquals("the hinge", 420.dp, above.shift.y + above.size)
    }

    @Test
    fun `a menu is no wider than the narrower half`() {
        val narrow = Screen(500.dp, 800.dp, Panes.Book, Hinge(true, 242.dp, 258.dp))
        assertEquals(242.dp, menuRoom(narrow).width)
        val place = HingeMenuPlace(upright = true, from = 242, to = 258)
        val window = IntSize(500, 800)
        val menu = IntSize(menuRoom(narrow).width.value.toInt(), 400)
        for (direction in LayoutDirection.entries) {
            for (button in listOf(IntRect(190, 0, 238, 48), IntRect(262, 0, 310, 48))) {
                val x = place.calculatePosition(button, window, direction, menu).x
                assertTrue("$direction $button: $x", x + menu.width <= 242 || x >= 258)
            }
        }
    }

    @Test
    fun `a month is picked where it fits, in the calendar's years and the date's own`() {
        assertTrue(monthFits(book))
        assertTrue("typed above the hinge", !monthFits(laptop))
        assertTrue("typed in a low window", !monthFits(Screen(960.dp, 411.dp, Panes.One)))
        assertEquals(1900..2299, pickYears(null))
        assertEquals(1900..2299, pickYears(2101))
        assertEquals(1900..2400, pickYears(2400))
    }

    @Test
    fun `a held message is said until it is put away or open`() {
        val held = listOf(1uL, 2uL).map { HeldMail(it, 1uL, "s", "r") }
        assertEquals(1uL, heldToSay(held, emptyList(), open = null)?.id)
        assertEquals(2uL, heldToSay(held, listOf("1"), open = null)?.id)
        assertNull(heldToSay(held, listOf("1"), open = 2uL))
    }

    /** Above a hinge across: the notices, the bar and still a pane. */
    @Test
    fun `notices leave the app its room`() {
        assertTrue(noticeRoom(laptop, 1f) <= 92.dp)
        assertTrue("the largest text", noticeRoom(laptop, 2f) <= 138.dp)
        assertTrue(noticeRoom(Screen(960.dp, 411.dp, Panes.One), 1f) <= 103.dp)
        assertEquals(480.dp, noticeRoom(Screen(411.dp, 960.dp, Panes.One), 1f))
        assertTrue(actionsBeside(laptop, 1.3f))
        assertTrue("under the words", !actionsBeside(tiny, 2f))
    }

    /** Whatever the window's height, the text's size and the system's bars, a row has room under what is said. */
    @Test
    fun `what is said leaves a list its room at every height`() {
        val scales = listOf(1f, 1.3f, 2f)
        val around = scales.flatMap { scale -> listOf(0.dp, 72.dp).map { scale to it } }
        for ((scale, bars) in around) {
            (320..1000).forEach { assertRoomUnderNotices(Screen(480.dp, it.dp, Panes.One), scale, bars) }
        }
    }

    private fun assertRoomUnderNotices(screen: Screen, scale: Float, bars: Dp) {
        val one = crowded(screen, scale, bars)
        val said = if (one) TapHeight else noticeRoom(screen, scale)
        // (The bar above, and the tabs, which lose their names only in a low window.)
        val short = one && screen.low
        val left = screen.height - bars - said - 64.dp - if (short) TapHeight else 64.dp
        assertTrue("$left in ${screen.height}, $scale, $bars", left >= if (short) 80.dp else 80.dp * scale)
    }

    @Test
    fun `notices are in full where there is room for them`() {
        for (scale in listOf(1f, 1.3f)) assertTrue("above the hinge at $scale", !crowded(laptop, scale))
        assertTrue("a phone on its side", !crowded(Screen(960.dp, 411.dp, Panes.One), 1f, 48.dp))
        assertTrue("the cover screen, largest text", !crowded(Screen(411.dp, 960.dp, Panes.One), 2f, 72.dp))
        assertTrue("above the hinge, largest text", crowded(laptop, 2f))
    }

    @Test
    fun `only rows are reported as on screen, not the head above them`() {
        assertNull(rowsShown(emptyList()))
        assertNull("the head alone", rowsShown(listOf(0)))
        assertEquals(0..2, rowsShown(listOf(0, 1, 2, 3)))
        assertEquals(4..5, rowsShown(listOf(5, 6)))
    }

    private val tiny = Screen(480.dp, 320.dp, Panes.One)

    private val book = Screen(750.dp, 832.dp, Panes.Book, Hinge(true, 367.dp, 383.dp))
    private val laptop = Screen(832.dp, 750.dp, Panes.Laptop, Hinge(false, 367.dp, 383.dp))
    private val corner = DpOffset(0.dp, 100.dp)

    private fun places(screen: Screen, open: Boolean, hide: Boolean = true, composing: Boolean = false) =
        mailPlaces(screen, DpSize(screen.width, 600.dp), corner, MailShown(open, hide, composing))

    /** Half folded, whatever is on show, no pane reaches into the hinge. */
    @Test
    fun `nothing lies across the hinge`() {
        val both = listOf(true, false)
        for (screen in listOf(book, laptop)) {
            val mail = both.flatMap { open -> both.flatMap { places(screen, open, composing = it).all } }
            val side = both.flatMap { sidePlaces(screen.hinge, DpSize(screen.width, 600.dp), corner, it) }
            (mail + side).filterNotNull().forEach { assertOffHinge(it, screen) }
        }
    }

    private fun assertOffHinge(place: Place, screen: Screen) {
        val hinge = checkNotNull(screen.hinge)
        val near = if (hinge.upright) place.x + corner.x else place.y + corner.y
        val far = near + if (hinge.upright) place.width else place.height
        assertTrue("$place in $screen", far <= hinge.from || near >= hinge.to)
    }

    @Test
    fun `a book has the list left and the message right, a laptop the message above and the list below`() {
        val read = places(book, open = true)
        assertEquals(0.dp, read.list?.x)
        assertEquals(383.dp, read.message?.x)
        val low = places(laptop, open = true)
        assertEquals(0.dp, low.message?.y)
        assertEquals(283.dp, low.list?.y)
    }

    @Test
    fun `an answer has the half that the message it answers has not, and goes above the keyboard`() {
        for (screen in listOf(book, laptop)) {
            val read = checkNotNull(places(screen, open = true, composing = true).message)
            assertEquals("the message is in the first half", 0.dp to 0.dp, read.x to read.y)
            assertNull(places(screen, open = true, composing = true).list)
        }
        assertEquals(383.dp, composerPlace(laptop, typing = false)?.y)
        assertEquals(0.dp, composerPlace(laptop, typing = true)?.y)
        assertEquals("a book's halves reach the keyboard both", 383.dp, composerPlace(book, typing = true)?.x)
        assertNull("not folded: the whole window", composerPlace(Screen(832.dp, 750.dp, Panes.Three), typing = true))
    }

    @Test
    fun `the message pane goes while nothing is selected, unless the owner keeps it`() {
        val sideways = Screen(832.dp, 750.dp, Panes.Three)
        val upright = Screen(750.dp, 832.dp, Panes.Two)
        assertNull(places(sideways, open = false).message)
        assertEquals(623.dp, places(sideways, open = false).list?.width)
        assertEquals(Place(0.dp, 0.dp, 750.dp, 600.dp), places(upright, open = false).list)
        val kept = checkNotNull(places(sideways, open = false, hide = false).message)
        assertEquals(places(sideways, open = true).message, kept)
        assertTrue("the message has the most room: $kept", kept.width > 330.dp)
    }

    /** Half folded the list keeps its half either way: hidden, the message's half has the folders. */
    @Test
    fun `half folded the empty message pane goes too`() {
        for (screen in listOf(book, laptop)) {
            val kept = places(screen, open = false, hide = false)
            val hidden = places(screen, open = false)
            assertNull(hidden.message)
            assertEquals(kept.list, hidden.list)
            assertEquals(kept.message, hidden.folders)
            assertNull(kept.folders)
        }
    }

    /** A menu whose button is at the edge of one half stays in that half. */
    @Test
    fun `a menu stays in its button's half`() {
        val window = IntSize(1000, 800)
        val menu = IntSize(200, 250)
        fun at(place: HingeMenuPlace, button: IntRect, direction: LayoutDirection = LayoutDirection.Ltr): IntOffset =
            place.calculatePosition(button, window, direction, menu)
        val upright = HingeMenuPlace(upright = true, from = 490, to = 510)
        assertEquals(290, at(upright, IntRect(440, 50, 488, 98)).x)
        assertEquals(600, at(upright, IntRect(600, 50, 648, 98)).x)
        val aside = HingeMenuPlace(upright = true, from = 390, to = 410)
        val mirrored = at(aside, IntRect(540, 0, 588, 48), LayoutDirection.Rtl)
        assertEquals("mirrored: the hinge is 590 to 610", 390, mirrored.x)
        val across = HingeMenuPlace(upright = false, from = 390, to = 410)
        assertEquals("under its button", 98, at(across, IntRect(0, 50, 48, 98)).y)
        assertEquals("over it, off the hinge", 50, at(across, IntRect(0, 300, 48, 348)).y)
        assertEquals("over it, in the lower half", 410, at(across, IntRect(0, 650, 48, 740)).y)
    }
}
