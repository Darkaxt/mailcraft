// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.SaverScope
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/** (The fork: issue #175.) A changed person or task is dropped only when the owner says so. */
class LeaveGuardTest {
    private val places = PersonPlaces(listOf(PersonPlace(PHONE, "This phone"), PersonPlace(FOLDER, "Work")), PHONE)

    @Test
    fun aPersonIsChangedWhileTheFormShowsSomethingElseThanItOpenedWith() {
        val typed = PersonDraft().copy(first = "Ada")
        assertFalse(PersonDraft().changed(places))
        assertTrue(typed.changed(places))
        assertFalse(typed.copy(first = "").changed(places))
        assertTrue(PersonDraft(folder = FOLDER).changed(places))
        assertFalse(PersonDraft(folder = PHONE).changed(places))
    }

    @Test
    fun aTaskIsChangedWhileTheEditorShowsSomethingElseThanItOpenedWith() {
        val read = TaskDraft(1u, "Call Bo", "", null, false, 0u)
        for (opened in listOf(newDraft(0u, "2026-10-20"), read.copy(base = read))) {
            assertFalse(DraftState.Ready(opened).changed())
            val typed = opened.copy(title = "Call Ada")
            assertTrue(DraftState.Ready(typed).changed())
            assertFalse(DraftState.Ready(typed.copy(title = opened.title)).changed())
            assertTrue(DraftState.Ready(opened.copy(due = null, important = true)).changed())
        }
        assertTrue(DraftState.Ready(newDraft(0u).copy(account = 1u)).changed())
        assertFalse(DraftState.Loading.changed())
        assertFalse(null.changed())
    }

    @Test
    fun aNewTaskKeptByTheSystemStillKnowsWhatItOpenedWith() {
        val opened = newDraft(2u)
        val saved = DraftState.Saver.run { SaverScope { true }.save(DraftState.Ready(opened)) }
        val back = saved?.let { DraftState.Saver.restore(it) }
        assertEquals(opened, (back as? DraftState.Ready)?.draft)
        assertFalse(back.changed())
    }

    @Test
    fun backAndNewAskBeforeAFilledInPersonGoes() {
        val editor = mutableStateOf<PersonDraft?>(PersonDraft())
        val busy = mutableStateOf(false)
        val guard = LeaveGuard({ busy.value }) { editor.value?.changed(places) == true }
        val form = formActions(CoroutineScope(Dispatchers.Unconfined), editor, busy, guard, { null }) {}
        form.onBack()
        assertNull(editor.value)

        val typed = PersonDraft(first = "Ada")
        editor.value = typed
        form.onBack()
        assertTrue(guard.asking)
        form.onLeave(false)
        assertFalse(guard.asking)
        assertSame(typed, editor.value)

        form.onNew()
        assertSame(typed, editor.value)
        form.onLeave(true)
        assertEquals(PersonDraft(), editor.value)

        editor.value = typed
        form.onBack()
        form.onLeave(true)
        assertNull(editor.value)

        // Cancel asks nothing; a person on its way stays, without a question.
        editor.value = typed
        form.onCancel()
        assertNull(editor.value)
        editor.value = typed
        busy.value = true
        form.onBack()
        assertFalse(guard.asking)
        assertSame(typed, editor.value)
    }

    @Test
    fun backAsksBeforeAChangedTaskGoes() {
        val editor = mutableStateOf<DraftState?>(DraftState.Ready(newDraft(0u)))
        var saving = false
        val guard = LeaveGuard({ saving }) { editor.value.changed() }
        val actions = editorActions(editor, { false }, guard, { _, _, _, _ -> }) { editor.value = null }
        actions.onBack()
        assertNull(editor.value)

        val typed = DraftState.Ready(newDraft(0u).copy(title = "Call Bo"))
        editor.value = typed
        actions.onBack()
        assertTrue(guard.asking)
        actions.onLeave(false)
        assertFalse(guard.asking)
        assertSame(typed, editor.value)
        // While it is saved it stays, without a question: the core may refuse it.
        saving = true
        actions.onBack()
        assertFalse(guard.asking)
        assertSame(typed, editor.value)
        saving = false
        actions.onBack()
        actions.onLeave(true)
        assertNull(editor.value)

        editor.value = typed
        actions.onClose()
        assertFalse(guard.asking)
        assertNull(editor.value)
    }

    private companion object {
        const val FOLDER: ULong = 12u
    }
}
