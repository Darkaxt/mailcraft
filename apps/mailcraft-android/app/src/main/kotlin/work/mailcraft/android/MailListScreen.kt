// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
@file:OptIn(ExperimentalMaterial3Api::class)

package work.mailcraft.android

import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.flow.distinctUntilChanged

private val Gutter = 16.dp

/** Room under the last row for the floating buttons: the button (56dp) and its margins. */
private val FabClearance = 88.dp

/** What the list screen asks of the app. */
@Suppress("LongParameterList")
internal class MailListActions(
    val onSearch: (String) -> Unit,
    val onEverywhere: (Boolean) -> Unit,
    val onFilter: (ListFilter) -> Unit,
    val onConversations: (Boolean) -> Unit,
    val onSplit: (String) -> Unit,
    val onRefresh: () -> Unit,
    /** The rows on screen are these, first to last. */
    val onRange: (Int, Int) -> Unit,
    val onTriage: (Triage, InboxRow) -> Unit,
    /** Undo the change of the command the notice says (its [ListNotice.Done.command]). */
    val onUndo: (Int) -> Unit,
    val onNoticeShown: (Int) -> Unit,
    /** A row was tapped: open its message. */
    val onOpen: (InboxRow) -> Unit = {},
    /** Reply to a message (continue it, in Drafts), from the row's actions. */
    val onReply: (InboxRow) -> Unit = {},
    /** These rows, not on screen, will be wanted next (either side of the open message): their pages are read. */
    val onAhead: (Int, Int) -> Unit = { _, _ -> },
    /** The list is kept out of sight: no row is on screen. */
    val onHidden: () -> Unit = {},
    /** The owner answered whether to delete for good. */
    val onAnswer: (DeleteQuestion, Boolean) -> Unit = { _, _ -> },
) {
    /** These actions with a tap on a row doing [open]. */
    fun withOpen(open: (InboxRow) -> Unit) = MailListActions(
        onSearch, onEverywhere, onFilter, onConversations, onSplit, onRefresh, onRange, onTriage, onUndo,
        onNoticeShown, open, onReply, onAhead, onHidden, onAnswer,
    )

    /** These actions with Reply on a row doing [reply]. */
    fun withReply(reply: (InboxRow) -> Unit) = MailListActions(
        onSearch, onEverywhere, onFilter, onConversations, onSplit, onRefresh, onRange, onTriage, onUndo,
        onNoticeShown, onOpen, reply, onAhead, onHidden, onAnswer,
    )

    companion object {
        val None = MailListActions({}, {}, {}, {}, {}, {}, { _, _ -> }, { _, _ -> }, {}, {})
    }
}

/** Everything the list draws apart from [MailListUi]: the owner's words, the clock, settings and what to pick from. */
internal class MailListContext(
    val texts: Texts,
    val nowMillis: Long,
    val swipe: SwipeConfig,
    val accounts: List<AccountItem>,
    val categories: List<CategoryItem>,
    /** Senders' pictures by row id, for the rows whose own message may show one (null: sender images are off). */
    val avatars: Map<ULong, ByteArray>? = null,
    /** The message that is open beside the list: its row is marked. */
    val openId: ULong? = null,
)

/** What the list says for a moment ([host]), and whether it has no room to say it above the round buttons. */
internal class ListSays {
    val host = SnackbarHostState()
    var low by mutableStateOf(false)

    /** The buttons are away while something is said where they would be: it may have an Undo. */
    val hidesButtons: Boolean get() = low && host.currentSnackbarData != null
}

/**
 * The Mail tab's list: the filter chips (search and funnel are in the top bar), the Inbox split's tabs, how fresh the
 * list is, and the rows. A row swipes (the two actions the owner chose) and a long press opens all
 * its actions; the list is pulled down to check for mail.
 */
@Composable
internal fun MailListScreen(
    context: MailListContext,
    ui: MailListUi,
    actions: MailListActions,
    modifier: Modifier = Modifier,
    /** The list is on screen; kept but covered by a message, it says nothing yet and reports no rows. */
    onShow: Boolean = true,
    says: ListSays = remember { ListSays() },
) {
    val texts = context.texts
    if (onShow) NoticeEffect(texts, ui.notice, says.host, actions)
    ui.question?.let { asked -> DeleteForGood(texts, asked) { yes -> actions.onAnswer(asked, yes) } }
    BoxWithConstraints(modifier = modifier.fillMaxSize()) {
        // (The fork: where this pane is low for its text, what stands above the rows scrolls with them.)
        val low = maxHeight < headStays(LocalDensity.current.fontScale)
        SideEffect { says.low = low }
        Column(modifier = Modifier.fillMaxSize()) {
            if (!low) ListHead(context, ui, actions)
            ListBody(context, ui, actions, onShow, low) { if (low) ListHead(context, ui, actions) }
        }
        // (The fork: over the round buttons, which would hide its Undo; where it is low, in their place.)
        val foot = if (low) 0.dp else FabClearance
        SnackbarHost(says.host, modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = foot))
    }
}

/** What stands above the rows: the filter's chips, the split's tabs, how fresh the list is, what was not searched. */
@Composable
private fun ListHead(context: MailListContext, ui: MailListUi, actions: MailListActions) {
    val texts = context.texts
    Column(modifier = Modifier.fillMaxWidth()) {
        ui.query?.let { query ->
            MailListBar(texts, query, actions)
            SplitTabs(ui.tabs, query.split, texts, actions.onSplit)
        }
        val fresh = freshnessLine(texts, context.nowMillis, ui.updatedAtMillis, ui.offline)
        listOfNotNull(fresh, unsearchedLine(texts, ui)).forEach {
            Text(
                it,
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = Gutter, vertical = 4.dp),
            )
        }
    }
}

/** The rows, or why there are none, after the head that scrolls with them ([content]). */
@Composable
private fun ListBody(
    context: MailListContext,
    ui: MailListUi,
    actions: MailListActions,
    onShow: Boolean,
    low: Boolean,
    content: @Composable () -> Unit,
) {
    val texts = context.texts
    if (ui.load == LoadState.Loading) {
        PullableLine(texts.t("Loading…"), low, content)
        return
    }
    // A list that could not be read is pulled to try again, as an empty one is to check for mail.
    PullToRefreshBox(isRefreshing = ui.refreshing, onRefresh = actions.onRefresh) {
        when {
            ui.load == LoadState.Failed -> PullableLine(texts.t("The mailbox could not be read."), low, content)
            ui.snapshot.total == 0 ->
                PullableLine(emptyListText(texts, context.accounts, ui.query), low, content)
            else -> Rows(context, ui, actions, onShow, content)
        }
    }
}

/** A line in the middle of the list's space, scrollable so that a pull reaches the refresh. */
@Composable
private fun PullableLine(text: String, low: Boolean, content: @Composable () -> Unit) {
    LazyColumn(modifier = Modifier.fillMaxSize()) {
        item { content() }
        // (Under a head that scrolls it stands right below it, where it is seen.)
        item {
            if (low) {
                LowLine(text)
            } else {
                Centered(text, Modifier.fillParentMaxSize())
            }
        }
    }
}

@Composable
private fun Rows(
    context: MailListContext,
    ui: MailListUi,
    actions: MailListActions,
    onShow: Boolean,
    content: @Composable () -> Unit,
) {
    // During a search the visible rows can still belong to the previous query.
    val visibleQuery = ui.rowsOf ?: ui.query
    val markers = remember(visibleQuery, context.accounts) { rowAccounts(visibleQuery, context.accounts) }
    val state = rememberLazyListState()
    var menuFor by remember { mutableStateOf<InboxRow?>(null) }
    // The rows on screen are reported as they change, and again when the list is read afresh, so
    // that pages dropped for a newer revision are read when they are in view.
    LaunchedEffect(onShow, ui.query, ui.snapshot.rev, ui.snapshot.total) {
        if (!onShow) {
            actions.onHidden()
            return@LaunchedEffect
        }
        snapshotFlow { rowsShown(state.layoutInfo.visibleItemsInfo.map { it.index }) }
            .distinctUntilChanged()
            .collect { shown -> if (shown == null) actions.onHidden() else actions.onRange(shown.first, shown.last) }
    }
    // (Gone from the screen with another tab, Settings or an empty list.)
    val told by rememberUpdatedState(actions)
    DisposableEffect(Unit) { onDispose { told.onHidden() } }
    // Another list begins at its top; the same one, in a window made again, stays where it was.
    val asked = ui.query ?: MailQuery(0uL)
    var placed by rememberSaveable(stateSaver = MailQuery.Saver) { mutableStateOf(asked) }
    LaunchedEffect(asked) {
        if (asked != placed) state.scrollToItem(0)
        placed = asked
    }
    LazyColumn(
        state = state,
        contentPadding = PaddingValues(bottom = FabClearance),
        modifier = Modifier.fillMaxSize(),
    ) {
        // (Always there, and empty where the head does not scroll: a fold does not move the rows' places.)
        item(key = "head") { content() }
        items(
            count = ui.snapshot.total,
            key = { index -> ui.snapshot.row(index)?.id?.toString() ?: "page-$index" },
        ) { index ->
            val row = ui.snapshot.row(index)
            if (row == null) {
                RowPlaceholder()
            } else {
                ListedRow(context, row, actions, markers[row.account]) { menuFor = row }
            }
        }
        if (visibleQuery?.moreOnServer(context.accounts) == true) {
            item(key = "more-on-server") {
                Text(
                    moreOnServerText(context.texts),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(Gutter),
                )
            }
        }
    }
    menuFor?.let { row ->
        RowActionsSheet(context, row, actions.onTriage, actions.onReply) { menuFor = null }
    }
}

/** The rows among the list's [items] on screen, which begin with its head; null when there is none. */
internal fun rowsShown(items: List<Int>): IntRange? {
    val rows = items.filter { it > 0 }
    return if (rows.isEmpty()) null else rows.first() - 1..rows.last() - 1
}

@Composable
private fun LazyItemScope.ListedRow(
    context: MailListContext,
    row: InboxRow,
    actions: MailListActions,
    account: RowAccount?,
    onMenu: () -> Unit,
) {
    val mark = MaterialTheme.colorScheme.primary
    val open = context.openId == row.id
    Column(modifier = Modifier.animateItem()) {
        row.group?.let { GroupHeader(context.texts, it, row.groupIsCategory) }
        SwipeableRow(
            texts = context.texts,
            row = row,
            swipe = context.swipe,
            modifier = Modifier.openMark(open, mark),
            actions = RowActions(
                onTriage = { actions.onTriage(it, row) },
                onMenu = onMenu,
                onOpen = { actions.onOpen(row) },
            ),
            avatar = context.avatars?.let { AvatarState(it[row.id]) },
            account = account,
        )
        HorizontalDivider(modifier = Modifier.fillMaxWidth())
    }
}

/** Shows each notice once, as a snackbar with an Undo button when the change can be taken back. */
@Composable
private fun NoticeEffect(texts: Texts, event: NoticeEvent?, host: SnackbarHostState, actions: MailListActions) {
    LaunchedEffect(event?.seq) {
        val shown = event ?: return@LaunchedEffect
        val result = host.showSnackbar(
            message = noticeText(texts, shown.notice),
            actionLabel = if (shown.notice.undoable) texts.t("Undo") else null,
            duration = if (shown.notice.undoable) SnackbarDuration.Long else SnackbarDuration.Short,
        )
        val done = shown.notice as? ListNotice.Done
        if (result == SnackbarResult.ActionPerformed && done != null) actions.onUndo(done.command)
        actions.onNoticeShown(shown.seq)
    }
}

/** The words of a notice. */
internal fun noticeText(texts: Texts, notice: ListNotice): String = when (notice) {
    is ListNotice.Said -> notice.message
    ListNotice.Failed -> texts.t("That did not work.")
    is ListNotice.Done -> doneText(texts, notice.triage, notice.count)
}

private fun doneText(texts: Texts, triage: Triage, count: Int): String {
    val n = count.toULong()
    return when (triage) {
        Triage.Archive -> texts.tn(n, "{n} message archived", "{n} messages archived")
        Triage.Delete -> texts.tn(n, "{n} message deleted", "{n} messages deleted")
        Triage.Junk -> texts.tn(n, "{n} message moved to Junk", "{n} messages moved to Junk")
        is Triage.MoveTo -> texts.tn(n, "{n} message moved", "{n} messages moved")
        is Triage.MarkRead, is Triage.Flag, is Triage.Category ->
            texts.tn(n, "{n} message changed", "{n} messages changed")
    }
}
