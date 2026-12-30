// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
@file:Suppress("MaxLineLength")

package work.mailcraft.android

import kotlinx.coroutines.CompletableDeferred
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AccountsTest {
    @Test
    fun aSignInThatBringsAnAccountClosesTheScreenAndTellsTheAppTheAccountsChanged() {
        val rig = Rig()
        rig.actions.onEmail("ada@example.org")
        rig.actions.onSignIn()
        assertEquals(listOf("ada@example.org"), rig.api.signIns)
        assertEquals(AddAccountState.Done(7u), rig.ui.add)
        assertEquals(1, rig.changes)
    }

    @Test
    fun aSignInLostToTheSystemIsSaidAndSignInAgainOpensTheFormWithItsAddress() {
        val rig = Rig()
        rig.controller.signInInterrupted("ada@example.org")
        assertEquals("ada@example.org", rig.ui.interrupted)
        rig.actions.onRestartInterrupted()
        assertNull(rig.ui.interrupted)
        assertEquals(AddAccountState.Form("ada@example.org"), rig.ui.add)
        rig.controller.signInInterrupted("ada@example.org")
        rig.actions.onDismissInterrupted()
        assertNull(rig.ui.interrupted)
    }

    @Test
    fun eachWayASignInEndsHasItsOwnScreenOrNotice() {
        val ends = listOf(
            SignInResult.Declined to Notice.Declined,
            SignInResult.TimedOut to Notice.TimedOut,
            SignInResult.Cancelled to Notice.Cancelled,
            SignInResult.OrganisationBlocks to Notice.OrganisationBlocks,
            SignInResult.NoBrowser to Notice.NoBrowser,
        )
        ends.forEach { (result, notice) ->
            assertEquals(AddAccountState.Form("a@example.org", notice), afterSignIn("a@example.org", result, null))
        }
        val failed = afterSignIn("a@example.org", SignInResult.Failed("why"), null) as AddAccountState.Form
        assertEquals("The sign-in didn't go through.\nwhy", failed.notice?.text(EnglishTexts))
        val approval = afterSignIn("a@example.org", SignInResult.NeedsApproval, "https://x.example/")
        assertEquals(AddAccountState.Approval("a@example.org", "https://x.example/"), approval)
    }

    @Test
    fun theConditionalAccessNoticeSaysItIsThePolicyAndNotAFault() {
        val text = Notice.OrganisationBlocks.text(EnglishTexts)
        assertTrue(text.contains("Conditional Access"))
        assertTrue(text.contains("not a fault"))
        assertTrue(text.contains("Ask"))
    }

    @Test
    fun anApprovalNeededSignInShowsTheHelpWithTheMessageAndSignInAgainTriesAgain() {
        val api = FakeApi().apply { signedIn = SignInResult.NeedsApproval }
        val rig = Rig(api)
        rig.actions.onEmail("ada@lumen.example")
        rig.actions.onSignIn()
        val help = rig.ui.add as AddAccountState.Approval
        assertEquals(api.link, help.link)
        assertFalse(help.copied)
        val message = adminMessage(EnglishTexts, help.link.orEmpty())
        rig.actions.onCopyMessage(message)
        assertEquals(listOf(message), rig.copied)
        assertTrue((rig.ui.add as AddAccountState.Approval).copied)
        // Sign in again, now that an administrator has approved.
        api.signedIn = SignInResult.SignedIn(7u, "ada@lumen.example", "Ada")
        rig.actions.onSignIn()
        assertEquals(listOf("ada@lumen.example", "ada@lumen.example"), api.signIns)
        assertEquals(AddAccountState.Done(7u), rig.ui.add)
    }

    @Test
    fun theMessageForAnAdministratorHasThePageAndNothingOfTheOwner() {
        val link = "https://login.example.org/lumen.example/v2.0/adminconsent?client_id=abc"
        val message = adminMessage(EnglishTexts, link)
        assertTrue(message.contains(link))
        assertFalse(message.contains("{link}"))
        assertTrue(message.contains("my own phone"))
        assertFalse(message.contains("ada"))
    }

    @Test
    fun aPermissionQuestionWaitsForTheOwnerAndOnlyTheOwnersYesOpensThePage() {
        val rig = Rig()
        rig.controller.askFor(7u, PermissionKind.Tasks)
        assertEquals(QuestionState.Asking(PermissionAsk(7u, PermissionKind.Tasks)), rig.ui.question)
        assertTrue("nothing is opened before a yes", rig.api.grants.isEmpty())
        // Not now: nothing is asked of Microsoft.
        rig.actions.onNotNow()
        assertNull(rig.ui.question)
        assertTrue(rig.api.grants.isEmpty())
        // A question about an account that isn't there is not put.
        rig.controller.askFor(99u, PermissionKind.Tasks)
        assertNull(rig.ui.question)
        // A yes opens Microsoft's page for that permission of that account.
        rig.controller.askFor(7u, PermissionKind.SharedSend)
        rig.actions.onAllow()
        assertEquals(listOf(7uL to PermissionKind.SharedSend), rig.api.grants)
        assertNull(rig.ui.question)
        assertEquals(PermissionStatus.NotAllowed, rig.ui.statuses[StatusKey(7u, PermissionKind.SharedSend)])
    }

    @Test
    fun aSecondQuestionDoesNotReplaceTheOneOnScreen() {
        val rig = Rig()
        rig.controller.askFor(7u, PermissionKind.Tasks)
        rig.controller.askFor(7u, PermissionKind.SharedMail)
        assertEquals(PermissionKind.Tasks, rig.ui.question?.ask?.permission)
    }

    @Test
    fun aPermissionThatIsRefusedIsExplainedAndTheOwnerDismissesIt() {
        val api = FakeApi().apply { granted = GrantResult.NeedsApproval }
        val rig = Rig(api)
        rig.controller.askFor(7u, PermissionKind.Tasks)
        rig.actions.onAllow()
        val told = rig.ui.question as QuestionState.Told
        assertTrue(told.text.contains("administrator"))
        rig.actions.onNotNow()
        assertNull(rig.ui.question)
        // A call off is not a refusal: nothing is said.
        api.granted = GrantResult.Cancelled
        rig.controller.askFor(7u, PermissionKind.Tasks)
        rig.actions.onAllow()
        assertNull(rig.ui.question)
    }

    @Test
    fun whileThePermissionPageIsOpenTheQuestionCannotBeDismissedButCanBeCancelled() {
        val api = FakeApi().apply { gate = CompletableDeferred() }
        val rig = Rig(api)
        rig.controller.askFor(7u, PermissionKind.Tasks)
        rig.actions.onAllow()
        assertTrue(rig.ui.question is QuestionState.Waiting)
        rig.actions.onNotNow()
        assertTrue(rig.ui.question is QuestionState.Waiting)
        rig.actions.onCancelGrant()
        assertEquals(1, api.cancelled)
    }

    @Test
    fun everyWayAPermissionEndsHasWordsExceptYesAndCancel() {
        val noText = listOf(GrantResult.Granted, GrantResult.Cancelled)
        val withText = listOf(
            GrantResult.NeedsApproval,
            GrantResult.OrganisationBlocks,
            GrantResult.NotForThisAccount,
            GrantResult.Declined,
            GrantResult.TimedOut,
            GrantResult.NoBrowser,
            GrantResult.Failed("because"),
        )
        noText.forEach { assertNull(grantNotice(EnglishTexts, it)) }
        withText.forEach { assertTrue(it.toString(), !grantNotice(EnglishTexts, it).isNullOrBlank()) }
        assertTrue(grantNotice(EnglishTexts, GrantResult.OrganisationBlocks).orEmpty().contains("not a fault"))
    }

    @Test
    fun theAccountsPageAsksWhereEachPermissionStandsOnceAndShowsWhatTheCoreSays() {
        val api = FakeApi().apply { states[PermissionKind.Tasks] = PermissionStatus.Allowed }
        val rig = Rig(api)
        rig.actions.onShown(listOf(ada))
        assertEquals(PermissionStatus.Allowed, rig.ui.statuses[StatusKey(7u, PermissionKind.Tasks)])
        assertEquals(PermissionStatus.NotAllowed, rig.ui.statuses[StatusKey(7u, PermissionKind.SharedMail)])
        assertEquals(PermissionKind.entries.size, rig.ui.statuses.size)
        // Shown again: not asked again.
        api.states[PermissionKind.Tasks] = PermissionStatus.NotAllowed
        rig.actions.onShown(listOf(ada))
        assertEquals(PermissionStatus.Allowed, rig.ui.statuses[StatusKey(7u, PermissionKind.Tasks)])
    }

    @Test
    fun anAccountsSignInBeingOverIsShownOnAllItsPermissionsAndSignInAgainOpensTheFormWithItsAddress() {
        val rig = Rig()
        rig.controller.signInNeeded(7u)
        assertEquals(PermissionKind.entries.size, rig.ui.statuses.values.count { it == PermissionStatus.SignInNeeded })
        rig.actions.onSignInAgain(ada)
        assertEquals(AddAccountState.Form("ada@example.org"), rig.ui.add)
    }

    @Test
    fun removingAnAccountIsAskedFirstAndThenTheAppReadsTheListAgain() {
        val rig = Rig()
        rig.actions.onShown(listOf(ada))
        rig.actions.onRemoveAsk(ada)
        assertEquals(ada, rig.ui.removing)
        assertTrue("nothing is removed before a yes", rig.api.removed.isEmpty())
        rig.actions.onRemoveCancel()
        assertNull(rig.ui.removing)
        assertTrue(rig.api.removed.isEmpty())
        rig.actions.onRemoveAsk(ada)
        rig.actions.onRemove()
        assertEquals(listOf(7uL), rig.api.removed)
        assertNull(rig.ui.removing)
        assertTrue(rig.ui.statuses.isEmpty())
        assertEquals(1, rig.changes)
    }

    @Test
    fun aRemovalThatFailsSaysSoKeepsTheAskAndDoesNotCleanUp() {
        val api = FakeApi().apply { removable = false }
        val rig = Rig(api)
        rig.actions.onShown(listOf(ada))
        rig.actions.onRemoveAsk(ada)
        rig.actions.onRemove()
        assertEquals(ada, rig.ui.removing)
        assertTrue(rig.ui.removeFailed)
        assertEquals(0, rig.changes)
        api.removable = true
        rig.actions.onRemove()
        assertNull(rig.ui.removing)
        assertEquals(1, rig.changes)
    }

    @Test
    fun anOlderStatusAnswerDoesNotReplaceASignInThatIsOver() {
        val api = FakeApi().apply { statusGate = CompletableDeferred() }
        val rig = Rig(api)
        rig.actions.onShown(listOf(ada))
        rig.controller.signInNeeded(7u)
        api.statusGate?.complete(Unit)
        assertTrue(rig.ui.statuses.values.all { it == PermissionStatus.SignInNeeded })
    }

    @Test
    fun aTypedAddressIsBoundedAndTypingClearsTheNotice() {
        val rig = Rig()
        rig.actions.onEmail("a".repeat(5000))
        assertEquals(254, (rig.ui.add as AddAccountState.Form).email.length)
        rig.actions.onEmail("a@example.org")
        rig.api.signedIn = SignInResult.Declined
        rig.actions.onSignIn()
        assertTrue((rig.ui.add as AddAccountState.Form).notice != null)
        rig.actions.onEmail("b@example.org")
        assertNull((rig.ui.add as AddAccountState.Form).notice)
    }

    @Test
    fun theTextsOfTheAccountScreensAreEnglishAsWritten() {
        assertEquals("To Do tasks", PermissionKind.Tasks.label(EnglishTexts))
        assertEquals("Allowed", statusText(EnglishTexts, PermissionStatus.Allowed))
        assertEquals("Couldn't check", statusText(EnglishTexts, PermissionStatus.Unknown))
        PermissionKind.entries.forEach {
            assertTrue(it.question(EnglishTexts).endsWith("?"))
            assertTrue(it.explanation(EnglishTexts).contains("Microsoft's page"))
        }
    }

    @Test
    fun aSignInAgainThatWorksAsksWhereThePermissionsStandAtOnce() {
        val api = FakeApi()
        val rig = Rig(api)
        rig.actions.onShown(listOf(ada))
        rig.controller.signInNeeded(7u)
        assertTrue(rig.ui.statuses.values.all { it == PermissionStatus.SignInNeeded })
        api.states[PermissionKind.Tasks] = PermissionStatus.Allowed
        rig.actions.onSignInAgain(ada)
        rig.actions.onSignIn()
        assertEquals(AddAccountState.Done(7u), rig.ui.add)
        // The Accounts page stays on screen with the same list, so it asks nothing by itself: the
        // sign-in asked, and no row is left at Checking or at the old word.
        assertEquals(PermissionStatus.Allowed, rig.ui.statuses[StatusKey(7u, PermissionKind.Tasks)])
        assertEquals(PermissionStatus.NotAllowed, rig.ui.statuses[StatusKey(7u, PermissionKind.SharedMail)])
        assertEquals(PermissionStatus.NotAllowed, rig.ui.statuses[StatusKey(7u, PermissionKind.SharedSend)])
    }

    @Test
    fun onlyAnAddressTypedOverTheOneOfSignInAgainIsUnsaved() {
        val rig = Rig()
        // A new account's form is kept when it is left.
        rig.actions.onMicrosoft()
        rig.actions.onEmail("new@example.org")
        assertFalse(rig.ui.unsaved)
        rig.actions.onSignInAgain(ada)
        assertFalse(rig.ui.unsaved)
        rig.actions.onEmail("other@example.org")
        assertTrue(rig.ui.unsaved)
        rig.actions.onEmail(ada.email)
        assertFalse(rig.ui.unsaved)
        rig.actions.onEmail("other@example.org")
        rig.actions.onAddBack()
        assertFalse(rig.ui.unsaved)
        rig.actions.onMicrosoft()
        assertEquals(AddAccountState.Form("new@example.org"), rig.ui.add)
    }

    @Test
    fun aSignInAgainThatIsStillBeingCheckedShowsCheckingUntilTheCoreAnswers() {
        val api = FakeApi().apply { statusGate = CompletableDeferred() }
        val rig = Rig(api)
        rig.actions.onSignInAgain(ada)
        rig.actions.onSignIn()
        assertTrue(rig.ui.statuses.values.all { it == PermissionStatus.Checking })
        assertEquals(PermissionKind.entries.size, rig.ui.statuses.size)
        api.statusGate?.complete(Unit)
        assertTrue(rig.ui.statuses.values.none { it == PermissionStatus.Checking })
    }

    @Test
    fun aRemovalThatEndsLateNeverTouchesAnotherAccountsConfirmation() {
        val bob = AccountItem(8u, "Bob Example", "bob@example.org", emptyList())
        val api = FakeApi().apply {
            removeGate = CompletableDeferred()
            removable = false
        }
        val rig = Rig(api)
        rig.accounts = listOf(ada, bob)
        rig.actions.onRemoveAsk(ada)
        rig.actions.onRemove()
        // Ada's removal waits; the owner dismisses it and asks about Bob.
        rig.actions.onRemoveCancel()
        rig.actions.onRemoveAsk(bob)
        api.removeGate?.complete(Unit)
        // Ada's failure neither replaces Bob's confirmation nor reopens Ada's.
        assertEquals(bob, rig.ui.removing)
        assertFalse(rig.ui.removeFailed)
        // A removal that worked closes only its own confirmation.
        api.removeGate = CompletableDeferred()
        api.removable = true
        rig.actions.onRemoveCancel()
        rig.actions.onRemoveAsk(ada)
        rig.actions.onRemove()
        rig.actions.onRemoveCancel()
        rig.actions.onRemoveAsk(bob)
        api.removeGate?.complete(Unit)
        assertEquals(bob, rig.ui.removing)
        assertEquals(1, rig.changes)
    }

    @Test
    fun aSecondTapOnRemoveWhileTheRemovalRunsRemovesOnce() {
        val api = FakeApi().apply { removeGate = CompletableDeferred() }
        val rig = Rig(api)
        rig.actions.onRemoveAsk(ada)
        rig.actions.onRemove()
        rig.actions.onRemove()
        api.removeGate?.complete(Unit)
        assertEquals(listOf(7uL), api.removed)
        assertNull(rig.ui.removing)
        assertEquals(1, rig.changes)
    }

    @Test
    fun aSignInAgainDoesNotReplaceASignInThatIsWaiting() {
        val api = FakeApi().apply { gate = CompletableDeferred() }
        val rig = Rig(api)
        rig.actions.onEmail("ada@example.org")
        rig.actions.onSignIn()
        rig.actions.onSignInAgain(ada)
        assertEquals(AddAccountState.Waiting("ada@example.org"), rig.ui.add)
    }

    @Test
    fun aPermissionThatCouldNotBeCheckedIsAskedAgainTheNextTimeThePageIsShown() {
        val api = FakeApi().apply { states[PermissionKind.Tasks] = PermissionStatus.Unknown }
        val rig = Rig(api)
        rig.actions.onShown(listOf(ada))
        assertEquals(PermissionStatus.Unknown, rig.ui.statuses[StatusKey(7u, PermissionKind.Tasks)])
        api.states[PermissionKind.Tasks] = PermissionStatus.Allowed
        rig.actions.onShown(listOf(ada))
        assertEquals(PermissionStatus.Allowed, rig.ui.statuses[StatusKey(7u, PermissionKind.Tasks)])
    }

    @Test
    fun addAccountOffersThePhonesDefaultsAndAnUntouchedFormSignsInWithThem() {
        val rig = Rig()
        assertEquals(KeepChoice(KeepSpan.Month1, 500L), (rig.ui.add as AddAccountState.Form).keep)
        rig.actions.onSignIn()
        assertEquals(listOf(KeepChoice()), rig.api.keeps)
    }

    @Test
    fun whatTheOwnerChoseOnTheFormGoesWithTheSignInAndOutlivesATryThatFailed() {
        val api = FakeApi().apply { signedIn = SignInResult.Declined }
        val rig = Rig(api)
        rig.actions.onKeepSpan(KeepSpan.Months3)
        rig.actions.onStorage(2048L)
        rig.actions.onSignIn()
        val chosen = KeepChoice(KeepSpan.Months3, 2048L)
        assertEquals(listOf(chosen), api.keeps)
        assertEquals(chosen, (rig.ui.add as AddAccountState.Form).keep)
        // Waiting, nothing on the form changes it.
        api.gate = CompletableDeferred()
        rig.actions.onSignIn()
        rig.actions.onKeepSpan(KeepSpan.Week1)
        assertEquals(AddAccountState.Waiting("", chosen), rig.ui.add)
    }

    @Test
    fun theChoicesMapToTheCoresAndSayTheirSizeInWords() {
        assertEquals(uniffi.mailcraft_mobile.KeepWindow.MONTH1, KeepSpan.Month1.toCore())
        assertEquals(500uL, KeepChoice().toCore().storageMb)
        assertEquals("500 MB", KeepChoice.storageLabel(EnglishTexts, 500L))
        assertEquals("2 GB", KeepChoice.storageLabel(EnglishTexts, 2048L))
        assertEquals(KeepSpan.entries.size, KeepSpan.entries.map { it.toCore() }.toSet().size)
    }

    @Test
    fun signInAddressValidationTable() {
        val valid = listOf("", "   ", "ada@example.org", "  ada@lumen.example  ", "a+b@sub.example.co.uk")
        val invalid = listOf("ada", "@example.org", "ada@", "ada@example", "ada@.example.org", "ada@example.", "a da@example.org", "a@b@example.org")
        valid.forEach { assertTrue("expected valid: '$it'", isValidSignInAddress(it)) }
        invalid.forEach { assertFalse("expected invalid: '$it'", isValidSignInAddress(it)) }
    }

    @Test
    fun invalidAddressShowsErrorWithoutOpeningBrowserAndClearsOnTyping() {
        val rig = Rig()
        rig.actions.onEmail("ada at example")
        rig.actions.onSignIn()
        assertTrue(rig.api.signIns.isEmpty())
        val form = rig.ui.add as AddAccountState.Form
        assertTrue(form.emailError)
        assertEquals("ada at example", form.email)
        rig.actions.onEmail("  ada@example.org  ")
        assertFalse((rig.ui.add as AddAccountState.Form).emailError)
        rig.actions.onSignIn()
        assertEquals(listOf("ada@example.org"), rig.api.signIns)
    }

    @Test
    fun leavingFormKeepsDraftUntilAccountAddedAndSignInAgainDoesNotOverwriteIt() {
        val rig = Rig()
        val chosen = KeepChoice(KeepSpan.Months6, 1024L)
        rig.actions.onEmail("new@example.org")
        rig.actions.onKeepSpan(chosen.span)
        rig.actions.onStorage(chosen.storageMb)

        // Leaving keeps the draft.
        rig.actions.onLeaveAdd()
        assertEquals(AddAccountState.Choice, rig.ui.add)
        rig.actions.onMicrosoft()
        assertEquals(AddAccountState.Form("new@example.org", keep = chosen), rig.ui.add)

        // Sign in again uses the existing account's address without overwriting the new-account draft.
        rig.actions.onSignInAgain(ada)
        assertEquals(AddAccountState.Form(ada.email), rig.ui.add)
        rig.actions.onLeaveAdd()
        assertEquals(AddAccountState.Choice, rig.ui.add)
        rig.actions.onMicrosoft()
        assertEquals(AddAccountState.Form("new@example.org", keep = chosen), rig.ui.add)

        // Adding the new account clears the draft.
        rig.actions.onSignIn()
        assertEquals(AddAccountState.Done(7u), rig.ui.add)
        rig.actions.onLeaveAdd()
        rig.actions.onMicrosoft()
        assertEquals(AddAccountState.Form(), rig.ui.add)
    }
}
