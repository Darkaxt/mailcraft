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
    fun `a fold is a hinge only where both sides can hold something, and is mirrored right to left`() {
        val density = Density(2f)
        val fold = Fold(upright = true, from = 800, to = 800)
        assertEquals(Hinge(true, 392.dp, 408.dp), hingeOf(fold, 800.dp, 700.dp, density, rtl = false))
        assertNull("a window at one side of it", hingeOf(fold, 420.dp, 700.dp, density, rtl = false))
        val aside = Fold(upright = true, from = 600, to = 640)
        assertEquals(Hinge(true, 480.dp, 500.dp), hingeOf(aside, 800.dp, 700.dp, density, rtl = true))
        assertNull(hingeOf(null, 800.dp, 700.dp, density, rtl = false))
    }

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
