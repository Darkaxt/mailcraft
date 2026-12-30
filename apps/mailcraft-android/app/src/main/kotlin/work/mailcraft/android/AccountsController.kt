// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/**
 * What happens on the account screens: Add Account, the permission questions, Remove account. It
 * holds the state they draw ([ui]) and talks to the core only through [AccountsApi], so it runs
 * without the library. The core keeps every token; nothing here sees one.
 *
 * [accounts] is the list as the app has it now, [changed] is called after the mailbox's accounts
 * changed (to keep the mailbox and read the list again), [copy] puts text on the clipboard, and
 * [texts] says the words of a notice. [signedIn] is told of every sign-in that worked, after the
 * screen has moved on: the account, what the phone keeps of its mail, and whether it is new (not in
 * [accounts] before), so that its first Send/Receive starts at once.
 */
@Suppress("TooManyFunctions", "LongParameterList")
internal class AccountsController(
    private val api: AccountsApi,
    private val scope: CoroutineScope,
    private val texts: Texts,
    private val accounts: () -> List<AccountItem>,
    private val changed: suspend () -> Unit,
    private val copy: (String) -> Unit,
    private val retrySave: suspend () -> Unit = {},
    private val signedIn: suspend (account: ULong, keep: KeepChoice, added: Boolean) -> Unit = { _, _, _ -> },
    private val tryAgain: (ULong) -> Unit = {},
) {
    val ui = MutableStateFlow(AccountsUi())

    private val mail = MailAccountSetup(api, scope, texts, ui, onMicrosoft = { newWork() }) { account, keep, added ->
        changed()
        signedIn(account, keep, added)
    }

    private fun mailActions() = MailActions(
        onStart = mail::start,
        onName = { name -> mail.typed { it.copy(name = name.take(MAX_EMAIL)) } },
        onEmail = { email -> mail.typed { it.copy(email = email.take(MAX_EMAIL)) } },
        onPassword = { password -> mail.typed { it.copy(password = Typed(password)) } },
        onSetup = { change -> mail.typed { form -> form.copy(setup = form.setup?.let(change)) } },
        onShowServers = { mail.typed { it.copy(showServers = true) } },
        onNext = mail::next,
        onStop = mail::stop,
        onAskPassword = mail::askPassword,
        onTryAgain = { tryAgain(it.id) },
        onNewPassword = mail::password,
        onPasswordNext = mail::passwordNext,
        onPasswordCancel = mail::passwordCancel,
    )

    fun actions(): AccountActions = AccountActions(
        mail = mailActions(),
        onMicrosoft = ::microsoft,
        onAddBack = ::addBack,
        onEmail = ::typed,
        onKeepSpan = { span -> chose { it.copy(span = span) } },
        onStorage = { mb -> chose { it.copy(storageMb = mb) } },
        onSignIn = ::signIn,
        onCancelSignIn = ::cancelSignIn,
        onEditAddress = ::editAddress,
        onRestartSignIn = ::restartSignIn,
        onCopyMessage = ::copyMessage,
        onLeaveAdd = ::leaveAdd,
        onSignInAgain = ::signInAgain,
        onAsk = { account, permission -> askFor(account.id, permission) },
        onAllow = ::allow,
        onNotNow = ::notNow,
        onCancelGrant = api::cancel,
        onRemoveAsk = ::removeAsk,
        onRemove = ::remove,
        onRemoveCancel = ::removeCancel,
        onShown = ::refreshStatuses,
        onRestartInterrupted = ::restartInterrupted,
        onDismissInterrupted = ::dismissInterrupted,
        onRetrySave = { scope.launch { retrySave() } },
    )

    /** The kept mailbox can't be written this session: the screens say so. */
    fun setSavingOff(off: Boolean) = ui.update { it.copy(savingOff = off) }

    /** The last save of the mailbox failed (or worked again): the screens say it isn't saved yet. */
    fun setSaveFailed(failed: Boolean) = ui.update { it.copy(saveFailed = failed) }

    /**
     * Android closed the app while the provider's page was open and the owner came back: the sign-in
     * that was under way is gone with the process, so the screens say so and offer a new one.
     */
    fun signInInterrupted(email: String) = ui.update { state ->
        if (state.add is AddAccountState.Waiting) state else state.copy(interrupted = email.take(MAX_EMAIL))
    }

    private fun dismissInterrupted() = ui.update { it.copy(interrupted = null) }

    /** The form, its address as the hint, for the sign-in that was interrupted. */
    private fun restartInterrupted() = ui.update { state ->
        val email = state.interrupted ?: return@update state
        if (state.add is AddAccountState.Waiting || state.unsaved) {
            state.copy(interrupted = null)
        } else {
            newWork()
            state.copy(add = AddAccountState.Form(email), interrupted = null, again = null)
        }
    }

    private fun typed(email: String) = edited {
        it.copy(email = email.take(MAX_EMAIL), notice = null, emailError = false, focusEmail = false)
    }

    /** Microsoft's form, changed by the owner: another address or choice is a new piece of work, and its draft. */
    private fun edited(change: (AddAccountState.Form) -> AddAccountState.Form) {
        val form = ui.value.add as? AddAccountState.Form ?: return
        val next = change(form)
        if (next.email != form.email || next.keep != form.keep) {
            newWork()
            if (!signingInAgain) keepDraft(next)
        }
        ui.update { it.copy(add = next) }
    }

    /** What the phone keeps of the new account's mail, changed on the form (not while the servers are asked). */
    private fun chose(change: (KeepChoice) -> KeepChoice) {
        mail.change { if (it.busy) it else it.copy(keep = change(it.keep)) }
        edited { it.copy(keep = change(it.keep), focusEmail = false) }
    }

    private fun keepOf(add: AddAccountState): KeepChoice = when (add) {
        is AddAccountState.Form -> add.keep
        is AddAccountState.Approval -> add.keep
        is AddAccountState.Waiting -> add.keep
        is AddAccountState.Mail -> add.keep
        is AddAccountState.Choice, is AddAccountState.Done -> KeepChoice()
    }

    private fun emailOf(add: AddAccountState): String? = when (add) {
        is AddAccountState.Form -> add.email
        is AddAccountState.Approval -> add.email
        else -> null
    }

    /** (The fork: issue #126.) Draft kept across leaving Add Account, separate from "Sign in again". */
    private var newAccountDraft = AddAccountState.Form()
    private val signingInAgain: Boolean get() = ui.value.again != null

    /**
     * (The fork: issue #171.) The piece of work Microsoft's form stands for: another each time the form is opened
     * and at every change of it, the same through Sign in, Start again, Change address and Cancel. A sign-in that
     * gets in late closes the screen only for the work it began with, and [draftWork] says whose the draft is.
     */
    private var work = 0L
    private var draftWork = 0L

    private fun newWork() {
        work++
    }

    private fun keepDraft(form: AddAccountState.Form) {
        newAccountDraft = form
        draftWork = work
    }

    /** One sign-in: its number, the piece of [work] it began with, and what the form said. */
    private class Attempt(val operation: Long, val work: Long, val email: String, val keep: KeepChoice)

    /** Which sign-in owns the Add Account screen: a result of an earlier one is never shown. */
    private var signInOperation = 0L

    /** The last sign-in started: the next waits for it to be over. */
    private var signInJob: Job? = null

    /** The sign-in that is waiting for an earlier one to be over, and hasn't opened its page; 0 when none is. */
    private var queued = 0L

    /** Cancel on the waiting screen: the sign-in under way is called off, and one still queued never begins. */
    private fun cancelSignIn() {
        api.cancel()
        if (queued != 0L && queued == signInOperation) {
            queued = 0L
            signInOperation++
            ui.update { state ->
                val add = state.add
                if (add is AddAccountState.Waiting) {
                    state.copy(add = AddAccountState.Form(add.email, Notice.Cancelled, add.keep))
                } else {
                    state
                }
            }
        }
    }

    /** (The fork: issue #126.) Back or Change address while waiting: call sign-in off and show the form at once. */
    private fun editAddress() {
        if (ui.value.add !is AddAccountState.Waiting) return
        queued = 0L
        signInOperation++
        api.cancel()
        ui.update { state ->
            val add = state.add
            if (add is AddAccountState.Waiting) {
                state.copy(add = AddAccountState.Form(add.email, notice = null, keep = add.keep, focusEmail = true))
            } else {
                state
            }
        }
    }

    /** (The fork: issue #126.) Start again from Waiting: call the running sign-in off and start a fresh one. */
    private fun restartSignIn() {
        val add = ui.value.add as? AddAccountState.Waiting ?: return
        launchSignIn(add.email, add.keep)
    }

    /** Opens Microsoft's page and waits for the owner. Only from the form or the approval help. */
    fun signIn() {
        val currentAdd = ui.value.add
        val email = emailOf(currentAdd)?.trim() ?: return
        if (currentAdd is AddAccountState.Form && !isValidSignInAddress(email)) {
            markEmailError(email)
            return
        }
        val keep = keepOf(currentAdd)
        if (!signingInAgain) keepDraft(AddAccountState.Form(email, keep = keep))
        launchSignIn(email, keep)
    }

    private fun launchSignIn(email: String, keep: KeepChoice) {
        val attempt = Attempt(++signInOperation, work, email, keep)
        ui.update { it.copy(add = AddAccountState.Waiting(email, keep)) }
        val previous = signInJob
        signInJob = scope.launch { runSignIn(attempt, previous) }
    }

    private fun markEmailError(email: String) = ui.update { state ->
        val add = state.add
        if (add is AddAccountState.Form) state.copy(add = add.copy(email = email, emailError = true)) else state
    }

    private suspend fun runSignIn(attempt: Attempt, previous: Job?) {
        // A sign-in the owner left (leaving the screen calls it off) is over before this one begins:
        // one at a time, so that its end can't call off, or disarm, the new one.
        if (previous?.isActive == true) {
            queued = attempt.operation
            api.cancel()
            previous.join()
            if (queued == attempt.operation) queued = 0L
        }
        // (Called off, or left for a newer one, while it waited: it never opens its page.)
        if (attempt.operation != signInOperation) return
        // (The accounts before the sign-in: the list may be read again before it returns.)
        val before = accounts().map { it.id }.toSet()
        val result = api.signIn(attempt.email, attempt.keep)
        val link = if (result is SignInResult.NeedsApproval) api.approvalLink(attempt.email) else null
        // (Whether the account was there before: a new one has its first sync go through the room gate.)
        val added = result is SignInResult.SignedIn && result.account !in before
        if (result is SignInResult.SignedIn) {
            // The sign-in is new: where this account's permissions stand is asked again, now (the
            // Accounts page may stay on screen with the same list, which asks nothing by itself).
            PermissionKind.entries.forEach { setStatus(result.account, it) }
            changed()
            // (The fork: issue #171.) Only what was typed for this sign-in is done with, not what is newer.
            if (draftWork == attempt.work) newAccountDraft = AddAccountState.Form()
            // (Typed as another mail account first, and Microsoft turned out to have its mail.)
            mail.forget(result.email)
        }
        finishSignIn(attempt, result, link)
        // Mail starts to come at once (a new account, or one signed in again), not at the next
        // periodic run: the screen has closed by now, and the list shows the round under way.
        // (Apart from this sign-in's job, so that a room question left open never holds up the next.)
        if (result is SignInResult.SignedIn) scope.launch { signedIn(result.account, attempt.keep, added) }
    }

    private fun finishSignIn(attempt: Attempt, result: SignInResult, link: String?) {
        val current = attempt.operation == signInOperation && ui.value.add is AddAccountState.Waiting
        if (!current && !(result is SignInResult.SignedIn && stillAbout(attempt))) return
        // (Another try at the same work that is queued behind this one never opens its page.)
        queued = 0L
        signInOperation++
        ui.update { it.copy(add = afterSignIn(attempt.email, result, link, attempt.keep)) }
    }

    /**
     * (The fork: issues #126 and #171.) Whether the screen still shows the work of [attempt], which is in though it
     * was called off: its form as Change address or Cancel left it, or the wait for another try. By [work], not by
     * the address, which is only a hint and may be blank.
     */
    private fun stillAbout(attempt: Attempt): Boolean {
        val add = ui.value.add
        return attempt.work == work && (add is AddAccountState.Form || add is AddAccountState.Waiting)
    }

    private fun copyMessage(text: String) {
        copy(text)
        ui.update { state ->
            val add = state.add
            if (add is AddAccountState.Approval) state.copy(add = add.copy(copied = true)) else state
        }
    }

    /** Leaves Add Account: keeps the new-account draft until an account is added; a queued sign-in never begins. */
    private fun leaveAdd() {
        queued = 0L
        signInOperation++
        mail.stop()
        ui.update { it.copy(add = AddAccountState.Choice, again = null) }
    }

    /** The page before this one; a "Sign in again" is left with it. */
    private fun addBack() {
        mail.back()
        ui.update { it.copy(again = null) }
    }

    /** Microsoft's form, as it was left: what was typed there is still there. (The fork: issue #126.) */
    private fun microsoft() {
        newWork()
        val kept = newAccountDraft.copy(notice = null, emailError = false, focusEmail = false)
        ui.update { it.copy(add = kept, again = null) }
    }

    /** The form for an account the owner has, its address as the hint; a sign-in that waits is left as it is. */
    private fun signInAgain(account: AccountItem) = ui.update { state ->
        if (state.add is AddAccountState.Waiting) {
            state
        } else {
            newWork()
            state.copy(add = AddAccountState.Form(account.email), again = account.email)
        }
    }

    /** Puts the question for a permission to the owner (an event from the core, or the owner's own tap). */
    fun askFor(account: ULong, permission: PermissionKind) = ui.update { state ->
        if (state.question != null || accounts().none { it.id == account }) {
            state
        } else {
            state.copy(question = QuestionState.Asking(PermissionAsk(account, permission)))
        }
    }

    /**
     * A window has the accounts (it opened, or they changed). Whose password is needed is asked of the core
     * then: the event that said so may have come while there was no window, or in an earlier run of the app.
     */
    fun accountsShown(accounts: List<AccountItem>) {
        mail.accountsShown(accounts)
        if (accounts.isNotEmpty()) scope.launch { readSyncState() }
    }

    /**
     * What the core says of the last round is what the screens say; the first problem of [account]
     * (null: of any) is handed back.
     */
    suspend fun readSyncState(account: ULong? = null): String? {
        val before = ui.value.passwordsNeeded
        val state = api.syncState() ?: return null
        val passwords = accounts().filter { it.passwordSignIn }.map { it.id }.toSet()
        val needed = state.needed.intersect(passwords)
        ui.update {
            it.copy(
                // (Changed while the core was asked: what is there is newer than its answer.)
                passwordsNeeded = if (it.passwordsNeeded == before) needed else it.passwordsNeeded,
                passwordSaid = state.said,
                syncProblems = state.problems,
            )
        }
        return (if (account == null) state.problems else state.problemsOf[account].orEmpty()).firstOrNull()
    }

    /** The core says an account's sign-in is over. (With no window yet, the first one asks: [accountsShown].) */
    fun signInNeeded(account: ULong) = ui.update { state ->
        val which = accounts().find { it.id == account } ?: return@update state
        if (which.passwordSignIn) return@update state.copy(passwordsNeeded = state.passwordsNeeded + account)
        val over = PermissionKind.entries.associate { StatusKey(account, it) to PermissionStatus.SignInNeeded }
        // (An answer still on its way is older than this and must not replace it.)
        over.keys.forEach { generations[it] = (generations[it] ?: 0) + 1 }
        state.copy(statuses = state.statuses + over)
    }

    /** The owner said yes: Microsoft's page opens. */
    private fun allow() {
        val asking = ui.value.question as? QuestionState.Asking ?: return
        val ask = asking.ask
        ui.update { it.copy(question = QuestionState.Waiting(ask)) }
        scope.launch {
            val result = api.grant(ask.account, ask.permission)
            val told = grantNotice(texts, result)
            ui.update { state -> state.copy(question = told?.let { QuestionState.Told(ask, it) }) }
            if (result is GrantResult.Granted) setStatus(ask.account, ask.permission)
        }
    }

    private fun notNow() = ui.update { state ->
        if (state.question is QuestionState.Waiting) state else state.copy(question = null)
    }

    private fun removeAsk(account: AccountItem) = ui.update { it.copy(removing = account, removeFailed = false) }

    private fun removeCancel() = ui.update { it.copy(removing = null, removeFailed = false) }

    /** The accounts whose removal is under way: a second tap on Remove for one of them does nothing. */
    private val removals = HashSet<ULong>()

    private fun remove() {
        val account = ui.value.removing ?: return
        if (!removals.add(account.id)) return
        scope.launch {
            var removed = false
            try {
                removed = api.remove(account.id)
            } finally {
                removals.remove(account.id)
            }
            // The confirmation is this removal's only while it is still the one for this account: one
            // the owner dismissed, or another account's opened meanwhile, is left as it is.
            fun owns(state: AccountsUi) = state.removing?.id == account.id
            // (Only a removal that happened cleans up; a failed one says so and can be tried again.)
            if (!removed) {
                ui.update { state -> if (owns(state)) state.copy(removeFailed = true) else state }
                return@launch
            }
            ui.update { state ->
                val closed = if (owns(state)) state.copy(removing = null, removeFailed = false) else state
                closed.copy(
                    statuses = closed.statuses.filterKeys { it.account != account.id },
                    passwordsNeeded = closed.passwordsNeeded - account.id,
                )
            }
            changed()
        }
    }

    /** Asks the core where each permission of each account stands (the Accounts page is on screen). */
    private fun refreshStatuses(shown: List<AccountItem>) {
        shown.filter { it.microsoft }.forEach { account ->
            PermissionKind.entries.forEach { kind ->
                val key = StatusKey(account.id, kind)
                // (Not known yet, or couldn't be told the last time.)
                val known = ui.value.statuses[key]
                if (known == null || known == PermissionStatus.Unknown) setStatus(account.id, kind)
            }
        }
    }

    private fun setStatus(account: ULong, permission: PermissionKind) {
        val key = StatusKey(account, permission)
        val generation = (generations[key] ?: 0) + 1
        generations[key] = generation
        ui.update { it.copy(statuses = it.statuses + (key to PermissionStatus.Checking)) }
        scope.launch {
            val status = api.status(account, permission)
            // (An account removed meanwhile has no row to keep, and a newer word about it stands.)
            ui.update { state ->
                val current = key in state.statuses && generations[key] == generation
                if (current) state.copy(statuses = state.statuses + (key to status)) else state
            }
        }
    }

    /** How many times each status was asked or overridden: a late answer to an older ask is dropped. */
    private val generations = HashMap<StatusKey, Int>()

    private companion object {
        const val MAX_EMAIL = 254
    }
}

/**
 * (The fork: issue #126.) Lenient sign-in address check: empty is allowed, otherwise uses [mailtoLink]
 * and requires a dot inside the domain part.
 */
internal fun isValidSignInAddress(address: String): Boolean {
    val trimmed = address.trim()
    if (trimmed.isEmpty()) return true
    if (mailtoLink(trimmed) == null) return false
    val domain = trimmed.substringAfter('@')
    return domain.indexOf('.') in 1 until domain.lastIndex
}
