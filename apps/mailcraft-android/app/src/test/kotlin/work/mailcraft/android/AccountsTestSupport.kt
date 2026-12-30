// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

package work.mailcraft.android

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers

/** An [AccountsApi] that answers as the test says; every address and name is invented. */
internal class FakeApi : NoMailApi() {
    var signedIn: SignInResult = SignInResult.SignedIn(7u, "ada@example.org", "Ada Example")
    var found: LookupResult = LookupResult.Refused("")
    var granted: GrantResult = GrantResult.Granted
    var states = mutableMapOf<PermissionKind, PermissionStatus>()
    var removable = true
    var link: String? = "https://login.example.org/organizations/v2.0/adminconsent?client_id=x"
    val signIns = mutableListOf<String>()
    val keeps = mutableListOf<KeepChoice>()
    val grants = mutableListOf<Pair<ULong, PermissionKind>>()
    val removed = mutableListOf<ULong>()
    var cancelled = 0
    var gate: CompletableDeferred<Unit>? = null
    val signInGates = ArrayDeque<CompletableDeferred<Unit>>()
    val signInResults = ArrayDeque<SignInResult>()
    var statusGate: CompletableDeferred<Unit>? = null

    override suspend fun findServers(email: String): LookupResult = found

    override suspend fun signIn(email: String, keep: KeepChoice): SignInResult {
        signIns.add(email)
        keeps.add(keep)
        val own = signInGates.removeFirstOrNull()
        val queued = signInResults.removeFirstOrNull()
        (own ?: gate)?.await()
        return queued ?: signedIn
    }

    override suspend fun grant(account: ULong, permission: PermissionKind): GrantResult {
        grants.add(account to permission)
        gate?.await()
        return granted
    }

    override suspend fun status(account: ULong, permission: PermissionKind): PermissionStatus {
        statusGate?.await()
        return states[permission] ?: PermissionStatus.NotAllowed
    }

    var removeGate: CompletableDeferred<Unit>? = null

    override suspend fun remove(account: ULong): Boolean {
        removed.add(account)
        removeGate?.await()
        return removable
    }

    override fun approvalLink(email: String): String? = link

    override fun cancel() {
        cancelled++
    }
}

internal val ada = AccountItem(7u, "Ada Example", "ada@example.org", emptyList())

internal class Rig(val api: FakeApi = FakeApi()) {
    var accounts = listOf(ada)
    var changes = 0

    /** The save of the mailbox after a sign-in, while it hangs. */
    var saving: CompletableDeferred<Unit>? = null
    val synced = mutableListOf<ULong>()
    val copied = mutableListOf<String>()
    val controller = AccountsController(
        api = api,
        scope = CoroutineScope(Dispatchers.Unconfined),
        texts = EnglishTexts,
        accounts = { accounts },
        changed = {
            changes++
            saving?.await()
        },
        copy = { copied.add(it) },
        signedIn = { account, _, _ -> synced.add(account) },
    )
    val ui get() = controller.ui.value
    val actions = controller.actions()

    init {
        // (Microsoft chosen on Add Account's first page.)
        actions.onMicrosoft()
    }
}
