// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

package work.mailcraft.android

import kotlinx.coroutines.CompletableDeferred
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** A sign-in that is saved late, queued behind another, or called off. */
class AccountsLateSignInTest {
    @Test
    fun anEarlierSignInsLateAnswerNeverReplacesALaterSignInsWaiting() {
        val first = CompletableDeferred<Unit>()
        val second = CompletableDeferred<Unit>()
        val api = FakeApi().apply {
            signInGates.addAll(listOf(first, second))
            signInResults.addAll(
                listOf(
                    SignInResult.Cancelled,
                    SignInResult.SignedIn(7u, "ada@example.org", "Ada Example"),
                ),
            )
        }
        val rig = Rig(api)
        rig.actions.onEmail("ada@example.org")
        rig.actions.onSignIn()
        rig.actions.onLeaveAdd()
        rig.actions.onMicrosoft()
        rig.actions.onEmail("ada@example.org")
        rig.actions.onSignIn()
        assertEquals(AddAccountState.Waiting("ada@example.org"), rig.ui.add)
        // The first one comes back late: the second still waits.
        first.complete(Unit)
        assertEquals(AddAccountState.Waiting("ada@example.org"), rig.ui.add)
        second.complete(Unit)
        assertEquals(AddAccountState.Done(7u), rig.ui.add)
    }

    @Test
    fun whileMicrosoftsPageIsOpenTheScreenWaitsAndCancelCallsItOff() {
        val api = FakeApi().apply { gate = CompletableDeferred() }
        val rig = Rig(api)
        rig.actions.onEmail("ada@example.org")
        rig.actions.onSignIn()
        assertEquals(AddAccountState.Waiting("ada@example.org"), rig.ui.add)
        // Typing and a second tap do nothing while it waits.
        rig.actions.onEmail("other@example.org")
        rig.actions.onSignIn()
        assertEquals(listOf("ada@example.org"), api.signIns)
        rig.actions.onCancelSignIn()
        assertEquals(1, api.cancelled)
        api.signedIn = SignInResult.Cancelled
        api.gate?.complete(Unit)
        assertEquals(AddAccountState.Form("ada@example.org", Notice.Cancelled), rig.ui.add)
        assertEquals(0, rig.changes)
    }

    @Test
    fun leavingWhileItWaitsKeepsTheFormDraftAndTheLateAnswerIsNotShown() {
        val api = FakeApi().apply { gate = CompletableDeferred() }
        val rig = Rig(api)
        rig.actions.onEmail("ada@example.org")
        rig.actions.onSignIn()
        rig.actions.onLeaveAdd()
        assertEquals(AddAccountState.Choice, rig.ui.add)
        api.signedIn = SignInResult.Declined
        api.gate?.complete(Unit)
        assertEquals(AddAccountState.Choice, rig.ui.add)
        // (The fork: issue #126.) What was typed is still in Microsoft's form.
        rig.actions.onMicrosoft()
        assertEquals(AddAccountState.Form("ada@example.org"), rig.ui.add)
    }

    @Test
    fun aNewSignInWaitsForTheOneTheOwnerLeftToBeOverBeforeItBegins() {
        val first = CompletableDeferred<Unit>()
        val api = FakeApi().apply {
            signInGates.addAll(listOf(first, CompletableDeferred<Unit>().apply { complete(Unit) }))
            signInResults.addAll(
                listOf(
                    SignInResult.SignedIn(9u, "old@example.org", "Old"),
                    SignInResult.SignedIn(7u, "ada@example.org", "Ada Example"),
                ),
            )
        }
        val rig = Rig(api)
        rig.actions.onEmail("old@example.org")
        rig.actions.onSignIn()
        // The owner leaves Add Account while Microsoft's page is open, comes back and signs in again.
        rig.actions.onLeaveAdd()
        rig.actions.onMicrosoft()
        rig.actions.onEmail("ada@example.org")
        rig.actions.onSignIn()
        // The first is called off and the second waits for it to be over: it hasn't begun.
        assertEquals(1, api.cancelled)
        assertEquals(listOf("old@example.org"), api.signIns)
        assertEquals(AddAccountState.Waiting("ada@example.org"), rig.ui.add)
        first.complete(Unit)
        // Then it begins, and only its own answer is shown.
        assertEquals(listOf("old@example.org", "ada@example.org"), api.signIns)
        assertEquals(AddAccountState.Done(7u), rig.ui.add)
    }

    @Test
    fun aQueuedSignInLeftForANewerOneNeverOpensItsPage() {
        val first = CompletableDeferred<Unit>()
        val api = FakeApi().apply {
            signInGates.addAll(listOf(first, CompletableDeferred<Unit>().apply { complete(Unit) }))
            signInResults.addAll(listOf(SignInResult.Cancelled, SignInResult.SignedIn(7u, "c@example.org", "C")))
        }
        val rig = Rig(api)
        for (email in listOf("a@example.org", "b@example.org", "c@example.org")) {
            rig.actions.onLeaveAdd()
            rig.actions.onMicrosoft()
            rig.actions.onEmail(email)
            rig.actions.onSignIn()
        }
        assertEquals(listOf("a@example.org"), api.signIns)
        first.complete(Unit)
        // B was left while it waited: only A and C ever reached the core, and C's answer is shown.
        assertEquals(listOf("a@example.org", "c@example.org"), api.signIns)
        assertEquals(AddAccountState.Done(7u), rig.ui.add)
    }

    @Test
    fun leavingAddAccountWhileASignInIsQueuedMeansItNeverBegins() {
        val first = CompletableDeferred<Unit>()
        val api = FakeApi().apply {
            signInGates.add(first)
            signInResults.add(SignInResult.Cancelled)
        }
        val rig = Rig(api)
        rig.actions.onEmail("a@example.org")
        rig.actions.onSignIn()
        rig.actions.onLeaveAdd()
        rig.actions.onMicrosoft()
        rig.actions.onEmail("b@example.org")
        rig.actions.onSignIn()
        // The owner leaves B's waiting screen (the app's own Back), and starts nothing else.
        rig.actions.onLeaveAdd()
        first.complete(Unit)
        assertEquals(listOf("a@example.org"), api.signIns)
        assertEquals(AddAccountState.Choice, rig.ui.add)
        rig.actions.onMicrosoft()
        assertEquals(AddAccountState.Form("b@example.org"), rig.ui.add)
    }

    @Test
    fun cancellingASignInThatIsStillQueuedMeansItNeverBegins() {
        val first = CompletableDeferred<Unit>()
        val api = FakeApi().apply {
            signInGates.add(first)
            signInResults.add(SignInResult.Cancelled)
        }
        val rig = Rig(api)
        rig.actions.onEmail("a@example.org")
        rig.actions.onSignIn()
        rig.actions.onLeaveAdd()
        rig.actions.onMicrosoft()
        rig.actions.onEmail("b@example.org")
        rig.actions.onSignIn()
        // Cancel on B's waiting screen, while A is still being called off.
        rig.actions.onCancelSignIn()
        assertEquals(AddAccountState.Form("b@example.org", Notice.Cancelled), rig.ui.add)
        first.complete(Unit)
        assertEquals(listOf("a@example.org"), api.signIns)
        assertEquals(AddAccountState.Form("b@example.org", Notice.Cancelled), rig.ui.add)
    }

    @Test
    fun backOrEditAddressWhileWaitingCancelsAndShowsFormWithoutNotice() {
        val gate = CompletableDeferred<Unit>()
        val api = FakeApi().apply {
            signInGates.add(gate)
            signInResults.add(SignInResult.Cancelled)
        }
        val rig = Rig(api)
        val chosen = KeepChoice(KeepSpan.Months3, 2048L)
        rig.actions.onEmail("ada@exmple.org")
        rig.actions.onKeepSpan(chosen.span)
        rig.actions.onStorage(chosen.storageMb)
        rig.actions.onSignIn()
        assertEquals(AddAccountState.Waiting("ada@exmple.org", chosen), rig.ui.add)

        rig.actions.onEditAddress()
        assertEquals(1, api.cancelled)
        assertEquals(
            AddAccountState.Form("ada@exmple.org", notice = null, keep = chosen, focusEmail = true),
            rig.ui.add,
        )

        // Late Cancelled answer from the old sign-in must not add a notice or alter the form.
        gate.complete(Unit)
        assertEquals(
            AddAccountState.Form("ada@exmple.org", notice = null, keep = chosen, focusEmail = true),
            rig.ui.add,
        )
    }

    @Test
    fun backWhileWaitingStillClosesIfSignInSucceededInTheSameMoment() {
        val gate = CompletableDeferred<Unit>()
        val api = FakeApi().apply {
            signInGates.add(gate)
            signInResults.add(SignInResult.SignedIn(7u, "ada@example.org", "Ada Example"))
        }
        val rig = Rig(api)
        rig.actions.onEmail("ada@example.org")
        rig.actions.onSignIn()
        rig.actions.onEditAddress()
        assertTrue(rig.ui.add is AddAccountState.Form)

        gate.complete(Unit)
        assertEquals(AddAccountState.Done(7u), rig.ui.add)
    }

    /** Ada's sign-in has succeeded, and the save after it hangs. */
    private fun savingAda(hint: String = "ada@example.org"): Rig {
        val api = FakeApi().apply {
            signInResults.add(SignInResult.SignedIn(7u, "ada@example.org", "Ada Example"))
            signedIn = SignInResult.SignedIn(8u, "bo@example.org", "Bo Example")
        }
        val rig = Rig(api)
        rig.saving = CompletableDeferred()
        rig.actions.onEmail(hint)
        rig.actions.onSignIn()
        assertEquals(AddAccountState.Waiting(hint), rig.ui.add)
        return rig
    }

    /** The save returns; Ada's account is listed and synced whatever the screen shows by then. */
    private fun Rig.saved() {
        val save = saving
        saving = null
        save?.complete(Unit)
        assertEquals(7uL, synced.first())
        assertTrue(ui.statuses.keys.any { it.account == 7uL })
    }

    @Test
    fun aSavedSignInClosesTheFormChangeAddressLeftUntouched() {
        val rig = savingAda()
        rig.actions.onEditAddress()
        rig.saved()
        assertEquals(AddAccountState.Done(7u), rig.ui.add)
        rig.actions.onLeaveAdd()
        rig.actions.onMicrosoft()
        assertEquals(AddAccountState.Form(), rig.ui.add)
    }

    @Test
    fun aSavedSignInLeavesAnotherAddressBeingTypedAlone() {
        val rig = savingAda()
        rig.actions.onEditAddress()
        rig.actions.onEmail("bo@example.org")
        rig.saved()
        assertEquals(AddAccountState.Form("bo@example.org"), rig.ui.add)
        rig.actions.onLeaveAdd()
        rig.actions.onMicrosoft()
        assertEquals("its draft too", AddAccountState.Form("bo@example.org"), rig.ui.add)
    }

    @Test
    fun aSavedSignInLeavesTheNextOneItsWaitAndItsPage() {
        val rig = savingAda()
        val page = CompletableDeferred<Unit>()
        rig.api.gate = page
        rig.actions.onEditAddress()
        rig.actions.onEmail("bo@example.org")
        rig.actions.onSignIn()
        assertEquals("queued behind the save", listOf("ada@example.org"), rig.api.signIns)
        rig.saved()
        assertEquals(AddAccountState.Waiting("bo@example.org"), rig.ui.add)
        assertEquals(listOf("ada@example.org", "bo@example.org"), rig.api.signIns)
        page.complete(Unit)
        assertEquals(AddAccountState.Done(8u), rig.ui.add)
        assertEquals(listOf<ULong>(7u, 8u), rig.synced)
    }

    @Test
    fun startAgainWithTheSameAddressOpensNoPageOnceTheFirstSignInIsIn() {
        val rig = savingAda()
        rig.actions.onRestartSignIn()
        assertEquals(AddAccountState.Waiting("ada@example.org"), rig.ui.add)
        rig.saved()
        assertEquals(AddAccountState.Done(7u), rig.ui.add)
        assertEquals("the queued one never opened its page", listOf("ada@example.org"), rig.api.signIns)
        assertEquals(listOf<ULong>(7u), rig.synced)
    }

    @Test
    fun startAgainThenCancelClosesOnceTheFirstSignInIsInUnlessSomethingWasTyped() {
        val rig = savingAda()
        rig.actions.onRestartSignIn()
        rig.actions.onCancelSignIn()
        assertEquals(AddAccountState.Form("ada@example.org", Notice.Cancelled), rig.ui.add)
        rig.saved()
        assertEquals(AddAccountState.Done(7u), rig.ui.add)
        assertEquals(listOf("ada@example.org"), rig.api.signIns)

        val typed = savingAda()
        typed.actions.onRestartSignIn()
        typed.actions.onCancelSignIn()
        typed.actions.onEmail("bo@example.org")
        typed.saved()
        assertEquals(AddAccountState.Form("bo@example.org"), typed.ui.add)
        assertEquals(listOf("ada@example.org"), typed.api.signIns)
    }

    @Test
    fun twoSignInsWithoutAnAddressAreNotOneWork() {
        val rig = savingAda(hint = "")
        val chosen = KeepChoice(storageMb = 2048L)
        val page = CompletableDeferred<Unit>()
        rig.api.gate = page
        rig.actions.onLeaveAdd()
        rig.actions.onMicrosoft()
        rig.actions.onStorage(chosen.storageMb)
        rig.actions.onSignIn()
        rig.saved()
        assertEquals(AddAccountState.Waiting("", chosen), rig.ui.add)
        assertEquals("the second page opens", listOf("", ""), rig.api.signIns)
        assertEquals(chosen, rig.api.keeps.last())
        page.complete(Unit)
        assertEquals(AddAccountState.Done(8u), rig.ui.add)
        assertEquals(listOf<ULong>(7u, 8u), rig.synced)
    }

    @Test
    fun aChoiceMadeOnAFormWithoutAnAddressOutlivesTheSignInBefore() {
        val rig = savingAda(hint = "")
        val chosen = KeepChoice(storageMb = 2048L)
        rig.actions.onLeaveAdd()
        rig.actions.onMicrosoft()
        rig.actions.onStorage(chosen.storageMb)
        rig.saved()
        assertEquals(AddAccountState.Form(keep = chosen), rig.ui.add)
        rig.actions.onLeaveAdd()
        rig.actions.onMicrosoft()
        assertEquals("its draft too", AddAccountState.Form(keep = chosen), rig.ui.add)
    }

    @Test
    fun startAgainWithoutAnAddressClosesWithTheFirstSignIn() {
        val rig = savingAda(hint = "")
        rig.actions.onRestartSignIn()
        rig.saved()
        assertEquals(AddAccountState.Done(7u), rig.ui.add)
        assertEquals(listOf(""), rig.api.signIns)
    }

    @Test
    fun aFormOpenedAgainIsNotClosedByTheSignInBeforeAndItsOldDraftIsGone() {
        val rig = savingAda()
        rig.actions.onLeaveAdd()
        rig.actions.onMicrosoft()
        rig.saved()
        assertEquals(AddAccountState.Form("ada@example.org"), rig.ui.add)
        rig.actions.onLeaveAdd()
        rig.actions.onMicrosoft()
        assertEquals(AddAccountState.Form(), rig.ui.add)
    }

    @Test
    fun aSignInFromAFormOpenedAgainUnchangedOpensItsPage() {
        val rig = savingAda()
        val page = CompletableDeferred<Unit>()
        rig.api.gate = page
        rig.actions.onLeaveAdd()
        rig.actions.onMicrosoft()
        rig.actions.onSignIn()
        rig.saved()
        assertEquals(AddAccountState.Waiting("ada@example.org"), rig.ui.add)
        assertEquals(2, rig.api.signIns.size)
        page.complete(Unit)
        assertEquals(AddAccountState.Done(8u), rig.ui.add)
    }

    @Test
    fun microsoftsFormOpenedFromThePasswordFormIsNotClosedByTheSignInBefore() {
        val rig = savingAda()
        rig.api.found = LookupResult.Microsoft
        rig.actions.onLeaveAdd()
        rig.actions.mail.onStart()
        rig.actions.mail.onEmail("bo@example.org")
        rig.actions.mail.onNext()
        val form = AddAccountState.Form("bo@example.org", Notice.UseMicrosoft)
        assertEquals(form, rig.ui.add)
        rig.saved()
        assertEquals(form, rig.ui.add)
    }

    @Test
    fun startAgainFromWaitingCancelsOldAndOpensExactlyOneNewSignIn() {
        val first = CompletableDeferred<Unit>()
        val second = CompletableDeferred<Unit>()
        val api = FakeApi().apply {
            signInGates.addAll(listOf(first, second))
            signInResults.addAll(
                listOf(
                    SignInResult.Cancelled,
                    SignInResult.SignedIn(7u, "ada@example.org", "Ada Example"),
                ),
            )
        }
        val rig = Rig(api)
        val chosen = KeepChoice(KeepSpan.Weeks2, 1024L)
        rig.actions.onEmail("ada@example.org")
        rig.actions.onKeepSpan(chosen.span)
        rig.actions.onStorage(chosen.storageMb)
        rig.actions.onSignIn()
        assertEquals(listOf("ada@example.org"), api.signIns)

        // Start again from Waiting: cancels old, waits for it, then starts exactly one new sign-in.
        rig.actions.onRestartSignIn()
        assertEquals(1, api.cancelled)
        assertEquals(AddAccountState.Waiting("ada@example.org", chosen), rig.ui.add)
        assertEquals(listOf("ada@example.org"), api.signIns)

        first.complete(Unit)
        assertEquals(listOf("ada@example.org", "ada@example.org"), api.signIns)
        assertEquals(listOf(chosen, chosen), api.keeps)
        assertEquals(AddAccountState.Waiting("ada@example.org", chosen), rig.ui.add)

        second.complete(Unit)
        assertEquals(AddAccountState.Done(7u), rig.ui.add)
    }
}
