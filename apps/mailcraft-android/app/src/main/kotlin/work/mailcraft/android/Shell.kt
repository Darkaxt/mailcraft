// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
@file:OptIn(ExperimentalMaterial3Api::class)
@file:Suppress("TooManyFunctions")

package work.mailcraft.android

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBarDefaults
import androidx.compose.material3.Surface
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.DpSize
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.DrawerValue
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ModalNavigationDrawer
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SmallFloatingActionButton
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.rememberDrawerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import uniffi.mailcraft_mobile.ComposeStart

/**
 * Everything the shell draws, as plain values: it reads no core and no system service. A bag of
 * what the screens show, so it has a field for each.
 */
@Suppress("LongParameterList")
internal class ShellData(
    val accounts: List<AccountItem>,
    val folderName: String,
    val folderId: ULong?,
    val mail: MailListUi,
    val version: String,
    /** The language the owner chose in the app: its code, or "" for the system's. */
    val chosenLanguage: String,
    /** What the Today tab shows. */
    val today: TodayState = TodayState.Loading,
    /** What the People tab shows. */
    val people: PeopleData = PeopleData("", PeopleState.Loading),
    /** What the Tasks tab shows. */
    val tasks: TasksData = TasksData(TasksState.Loading),
    /** What the account screens draw besides the list of accounts. */
    val accountsUi: AccountsUi = AccountsUi(),
    /** What the Settings pages draw besides the accounts. */
    val settingsUi: SettingsUi = SettingsUi(),
    /** What reading the outline came to: no accounts means none only when it is [OutlineStatus.Ready]. */
    val outline: OutlineStatus = OutlineStatus.Ready,
    /** The categories mail can be given, with their colours. */
    val categories: List<CategoryItem> = emptyList(),
    /** The time now, in milliseconds since 1970: what "Updated N min ago" counts from. */
    val nowMillis: Long = 0L,
    /** The two swipes the owner chose on the mail list. */
    val swipe: SwipeConfig = SwipeConfig(),
    /** The buttons the owner chose for new-mail notifications. */
    val noticeButtons: NoticeButtons = NoticeButtons(),
    /** What the owner chose about reading: the light page in the dark theme, the header open or shut. */
    val readingPrefs: ReadingPrefs = ReadingPrefs(),
    /** The message being read, and how its pictures are coming. */
    val reading: ReadingUi = ReadingUi(),
    /** What the owner said about pictures, and what is kept of them. */
    val pictures: PicturesUi = PicturesUi(),
    /** Senders' pictures by row id, when sender images are on (null when off). */
    val avatars: Map<ULong, ByteArray>? = null,
    /** What the attachments of the open message put in front of the owner (a question, a picture, a notice). */
    val attachments: AttachmentUi = AttachmentUi(),
    /** The message being written, when there is one: the composer covers the app. */
    val compose: ComposeUi = ComposeUi(),
    /** A line to say once (a message queued, a draft kept). */
    val snack: String? = null,
    val unified: UnifiedFolder? = null,
    /** Messages held in the Outbox: they may have gone, or were refused. */
    val held: List<HeldMail> = emptyList(),
)

/** Whether the mailbox's outline (its accounts and folders) has been read, and how that went. */
internal enum class OutlineStatus { Loading, Failed, Ready }

/** The list the Mail tab shows: an outline read with no folder to show has no list to wait for. */
internal fun shownMail(
    outlineRead: Boolean,
    folder: FolderItem?,
    ui: MailListUi,
    current: MailQuery? = null,
): MailListUi = when {
    outlineRead && folder == null && current?.unified == null -> ui.copy(load = LoadState.Failed)
    current != null && !current.sameFolder(ui.query) -> ui.switchedTo(current, sameFolder = false)
    else -> ui
}

internal fun outlineStatus(outlineRead: Boolean, outline: MailboxOutline?): OutlineStatus = when {
    !outlineRead -> OutlineStatus.Loading
    outline == null -> OutlineStatus.Failed
    else -> OutlineStatus.Ready
}

/** What the Calendar tab draws and does, as plain values. */
internal class CalendarPane(
    val state: CalendarUiState,
    val actions: CalendarActions,
)

/** What the shell asks of the app. */
@Suppress("LongParameterList")
internal class ShellActions(
    val onFolder: (AccountItem, FolderItem) -> Unit,
    val onLanguage: (String) -> Unit,
    val accounts: AccountActions = AccountActions(),
    val settings: SettingsActions = SettingsActions(),
    val mail: MailListActions = MailListActions.None,
    val onSwipe: (SwipeConfig) -> Unit = {},
    val onReadingPrefs: (ReadingEdit) -> Unit = {},
    val reading: ReadingActions = ReadingActions.None,
    val onPictures: (PicturePrefs) -> Unit = {},
    val onClearPictures: () -> Unit = {},
    val writing: WritingActions = WritingActions(),
    val organiser: OrganiserActions = OrganiserActions(),
    val onNoticeButtons: (NoticeButtons) -> Unit = {},
    val onUnified: (UnifiedFolder) -> Unit = {},
    val onSendAgain: (HeldMail) -> Unit = {},
)

/** What the People and Tasks tabs (and Today's cards that open them) ask of the app. */
internal class OrganiserActions(
    val people: PeopleActions = PeopleActions(),
    val tasks: TasksActions = TasksActions(),
)

/** What the shell asks of the message being written: the composer's own, a new message, a line said. */
internal class WritingActions(
    val composer: ComposerActions = ComposerActions.None,
    val onNewMessage: () -> Unit = {},
    val onSnackShown: () -> Unit = {},
)

/**
 * The app's frame. Phone: a top bar with the ☰ button, the bottom bar of five tabs. Tablet: the same top
 * bar, and a rail of the five tabs down the side. The ☰ drawer holds the accounts with their folders, and
 * Settings at its foot; where there is room the folders have a pane of their own instead ([Screen]).
 */
@Composable
internal fun AppShell(
    texts: Texts,
    data: ShellData,
    actions: ShellActions,
    /** The Calendar tab, when there is a core to read it from. */
    calendar: CalendarPane? = null,
    initialNav: NavState = NavState(),
    initialDrawer: DrawerValue = DrawerValue.Closed,
    /** A tab something outside asked for (an .ics file was opened): the shell goes to it, then says so. */
    requestTab: Tab? = null,
    onTabRequested: () -> Unit = {},
    typing: Boolean = keyboardUp(),
) {
    // The composer covers the app and the app stays composed under it (where the owner was is kept); what
    // is under it is hidden from the screen reader while it is open. Half folded it covers one half only.
    val composing = data.compose.open
    val screen = LocalScreen.current
    val over = screen.panes == Panes.Laptop && typing
    Box(modifier = Modifier.fillMaxSize()) {
        val covered = composing && (screen.hinge == null || over)
        Box(modifier = if (covered) Modifier.clearAndSetSemantics {} else Modifier) {
            CompositionLocalProvider(LocalCovered provides covered) {
                AppFrame(texts, data, actions, calendar, initialNav, initialDrawer, requestTab, onTabRequested)
            }
        }
        if (composing) {
            ComposerRoute(texts, data.compose, actions.writing.composer, Modifier.at(composerPlace(screen, typing)))
        }
    }
}

/** Leaving Add Account: a sign-in that is waiting is called off, and the form is as new. */
private fun AccountActions.tidyAdd(state: AddAccountState) {
    if (state is AddAccountState.Waiting) onCancelSignIn()
    onLeaveAdd()
}

/**
 * Back within Add Account goes a page back before it leaves. (The fork: issue #126, and from the
 * page that waits for a sign-in to the form. Issue #175: [guard] asks before a form that isn't kept goes.)
 */
private fun AccountActions.backFrom(state: AddAccountState, guard: LeaveGuard, leave: () -> Unit) = when {
    state is AddAccountState.Waiting -> onEditAddress()
    state.hasPageBefore -> guard.leave(onAddBack)
    else -> leave()
}

@Composable
@Suppress("LongMethod", "LongParameterList")
private fun AppFrame(
    texts: Texts,
    data: ShellData,
    actions: ShellActions,
    calendar: CalendarPane?,
    initialNav: NavState,
    initialDrawer: DrawerValue,
    requestTab: Tab?,
    onTabRequested: () -> Unit,
) {
    val snackbar = remember { SnackbarHostState() }
    LaunchedEffect(data.snack) {
        data.snack?.let {
            snackbar.showSnackbar(it)
            actions.writing.onSnackShown()
        }
    }
    var nav by rememberSaveable(stateSaver = NavState.Saver) { mutableStateOf(initialNav) }
    LaunchedEffect(requestTab) {
        // (Add Account is left alone: a sign-in may be waiting there; the tab's notice stays for later.)
        requestTab?.let { if (!nav.adding) nav = nav.select(it) }
        if (requestTab != null) onTabRequested()
    }
    val drawer = rememberDrawerState(initialDrawer)
    val scope = rememberCoroutineScope()
    val back = nav.back()
    val adding = data.accountsUi.add
    val addGuard = rememberAddGuard(texts, data.accountsUi)
    // (Whatever leads out of Add Account: Back, or a folder or Settings chosen beside it.)
    val go = { next: NavState ->
        if (nav.adding && !next.adding) {
            addGuard.leave {
                actions.accounts.tidyAdd(adding)
                nav = next
            }
        } else {
            nav = next
        }
    }
    val leaveAdd = { go(nav.leaveAddAccount()) }
    val addBack = { actions.accounts.backFrom(adding, addGuard, leaveAdd) }
    CompositionLocalProvider(LocalUnderDrawer provides drawer.isOpen) {
        BackSteps(nav, data.compose.open) { if (nav.adding) addBack() else back?.let(go) }
    }
    BackWhile(drawer.isOpen) { scope.launch { drawer.close() } }
    // An account is in: the screen closes.
    LaunchedEffect(adding) {
        if (adding is AddAccountState.Done) leaveAdd()
    }

    val showingMail = !nav.settings && !nav.adding && nav.tab == Tab.Mail
    // The folders, in the drawer or in a pane of their own: the same tree, and what choosing in it does.
    val tree: @Composable ColumnScope.(ScrollState) -> Unit = { scroll ->
        val leave = { next: NavState ->
            go(next)
            scope.launch { drawer.close() }
        }
        FolderTree(
            texts = texts,
            accounts = data.accounts,
            selectedFolder = data.folderId.takeIf { showingMail },
            onFolder = { account, folder ->
                actions.onFolder(account, folder)
                leave(nav.select(Tab.Mail))
            },
            onAddAccount = { leave(nav.openAddAccount()) },
            onSettings = { leave(nav.openSettings()) },
            scroll = scroll,
            selectedUnified = data.unified.takeIf { showingMail },
            onUnified = { kind ->
                actions.onUnified(kind)
                leave(nav.select(Tab.Mail))
            },
        )
    }
    val paneScroll = rememberScrollState()
    val held = rememberHeldNotice(texts, data, nav.messageId.takeIf { showingMail }) {
        go(nav.openMessage(it.id))
    }
    ModalNavigationDrawer(
        drawerState = drawer,
        gesturesEnabled = drawer.isOpen || !(nav.settings || nav.adding),
        drawerContent = { AppDrawer { tree(rememberScrollState()) } },
    ) {
      CompositionLocalProvider(LocalUnderDrawer provides drawer.isOpen) {
        WithAppNotices(
            texts,
            data.accountsUi,
            data.accounts,
            actions.accounts,
            onRestart = { nav = nav.openAddAccount() },
            held = held,
        ) {
            ShellScreen(
                texts = texts,
                data = data,
                actions = actions,
                calendar = calendar,
                nav = nav,
                onNav = { nav = it },
                onLeaveAdd = addBack,
                onMenu = { scope.launch { drawer.open() } },
                snackbar = snackbar,
                folders = { insets -> FolderPane(insets) { tree(paneScroll) } },
            )
        }
      }
    }
    AccountDialogs(texts, data, actions.accounts)
    SpaceQuestion(texts, data, actions.settings)
}

/** What is said of the first held message that was not put away; the one that is [open] says it itself. */
@Composable
private fun rememberHeldNotice(
    texts: Texts,
    data: ShellData,
    open: ULong?,
    onOpen: (HeldMail) -> Unit,
): NoticeSaid? {
    var dismissed by rememberSaveable { mutableStateOf(emptyList<String>()) }
    // (Sent again and held once more, it is said again.)
    LaunchedEffect(data.outline, data.held) {
        val now = data.held.map { it.id.toString() }
        if (data.outline == OutlineStatus.Ready) dismissed = dismissed.filter { it in now }
    }
    val mail = heldToSay(data.held, dismissed, open) ?: return null
    return heldNotice(texts, mail, HeldActions(onOpen) { dismissed = dismissed + it.id.toString() })
}

/** The screen the navigation state says: Add Account, Settings, or a tab. */
@Composable
@Suppress("LongParameterList")
private fun ShellScreen(
    texts: Texts,
    data: ShellData,
    actions: ShellActions,
    calendar: CalendarPane?,
    nav: NavState,
    onNav: (NavState) -> Unit,
    onLeaveAdd: () -> Unit,
    onMenu: () -> Unit,
    snackbar: SnackbarHostState,
    /** The folders in a pane of their own (true: one that reaches the window's edges). */
    folders: @Composable (Boolean) -> Unit,
) {
    val composing = data.compose.open
    if (nav.adding) {
        BesideHinge({ folders(true) }, composing) {
            AddAccountScreen(texts, data.accountsUi.add, actions.accounts, onBack = onLeaveAdd)
        }
    } else if (nav.settings) {
        BesideHinge({ folders(true) }, composing) {
            SettingsScreen(
                texts = texts,
                page = nav.page,
                data = data,
                actions = actions,
                onOpen = { onNav(nav.openPage(it)) },
                onBack = { nav.back()?.let(onNav) },
                onAddAccount = { onNav(nav.openAddAccount()) },
            )
        }
    } else {
        val several = LocalScreen.current.several
        // (Beside a message the list keeps its buttons.)
        val listed = nav.tab == Tab.Mail && (nav.message == null || several)
        val says = remember { ListSays() }
        val buttons = ListButtons(
            says,
            onNew = actions.writing.onNewMessage.takeIf { listed },
            onDrafts = if (listed) draftsOpener(data, actions, onNav, nav) else null,
        )
        MainFrame(
            texts = texts,
            tab = nav.tab,
            title = if (nav.tab == Tab.Mail) data.folderName else nav.tab.label(texts),
            onTab = { onNav(nav.select(it)) },
            onMenu = onMenu,
            onBack = if (nav.message != null) ({ nav.back()?.let(onNav) }) else null,
            snackbar = snackbar,
            // (With several panes they are in the list's.)
            buttons = buttons.takeIf { !several },
            composing = composing,
            mailBar = if (nav.tab == Tab.Mail) data.mail.query?.let { MailBar(it, actions.mail) } else null,
        ) { origin ->
            val around = TabFrame(origin, buttons, composing) { folders(false) }
            if (nav.tab == Tab.Mail && !(data.accounts.isEmpty() && data.outline == OutlineStatus.Ready)) {
                val opening = mailOpening(data, actions, nav, onNav)
                MailTab(texts, data, actions.copy(mail = opening), around, nav.messageId) {
                    nav.back()?.let(onNav)
                }
            } else {
                BesideHinge(around.folders, composing, origin = origin) {
                    TabBody(texts, data, actions, calendar, nav, onNav, Modifier)
                }
            }
        }
    }
}

/** What stands around the panes of the tab on show. */
private class TabFrame(
    /** Where the tab's room begins in the window. */
    val origin: DpOffset,
    val buttons: ListButtons,
    val composing: Boolean,
    val folders: @Composable () -> Unit,
)

/** The list's floating buttons; one that is null is not there. */
private class ListButtons(val says: ListSays, val onNew: (() -> Unit)?, val onDrafts: (() -> Unit)?)

/** The list's actions with a tap that opens the message, and the reply that a row's menu starts. */
private fun mailOpening(
    data: ShellData,
    actions: ShellActions,
    nav: NavState,
    onNav: (NavState) -> Unit,
): MailListActions {
    val reply = { row: InboxRow ->
        actions.reading.onCompose(
            if (isDraftRow(data.accounts, row)) ComposeStart.Draft(row.id) else ComposeStart.Reply(row.id),
        )
    }
    return actions.mail.withOpen { row -> onNav(nav.openMessage(row.id)) }.withReply(reply)
}

/** What a tab without panes draws. */
@Composable
@Suppress("LongParameterList")
private fun TabBody(
    texts: Texts,
    data: ShellData,
    actions: ShellActions,
    calendar: CalendarPane?,
    nav: NavState,
    onNav: (NavState) -> Unit,
    modifier: Modifier,
) {
    when (nav.tab) {
        // (No account is said only after a read that worked and found none.)
        Tab.Mail -> NoAccount(texts, onAdd = { onNav(nav.openAddAccount()) }, modifier = modifier)
        Tab.Calendar -> calendar?.let { CalendarScreen(texts, it.state, it.actions, modifier) }
            ?: Centered(texts.t("Pending development"), modifier)
        Tab.Today -> TodayTab(texts, data, actions.organiser.tasks, modifier) { onNav(nav.select(it)) }
        Tab.People -> {
            PeopleScreen(texts, data.people, actions.organiser.people, modifier, data.readingPrefs.hideEmptyPane)
        }
        Tab.Tasks -> TasksScreen(texts, data.tasks, actions.organiser.tasks, modifier, data.readingPrefs.hideEmptyPane)
    }
}

/** The Today tab. Its cards open the tab of what they show. */
@Composable
private fun TodayTab(texts: Texts, data: ShellData, tasks: TasksActions, modifier: Modifier, go: (Tab) -> Unit) {
    TodayScreen(
        texts,
        data.today,
        TodayActions(
            onMail = { go(Tab.Mail) },
            onEvent = { go(Tab.Calendar) },
            onTask = {
                tasks.onOpen(it)
                go(Tab.Tasks)
            },
        ),
        modifier,
    )
}

/** The questions that float over whatever screen is showing: a permission to ask for, an account to remove. */
@Composable
private fun AccountDialogs(texts: Texts, data: ShellData, actions: AccountActions) {
    data.accountsUi.question?.let { question ->
        val account = data.accounts.firstOrNull { it.id == question.ask.account }
        PermissionQuestionDialog(texts, question, account?.email.orEmpty(), actions)
    }
    data.accountsUi.password?.let { PasswordDialog(texts, it, actions.mail) }
    data.accountsUi.removing?.let { RemoveAccountDialog(texts, it, actions, data.accountsUi.removeFailed) }
}

/** The question that floats over whatever screen is showing while a sync waits for room. */
@Composable
private fun SpaceQuestion(texts: Texts, data: ShellData, actions: SettingsActions) {
    data.settingsUi.space?.let { SpaceDialog(texts, it, actions) }
    RemovalDialogs(texts, data.settingsUi.removal, actions)
}

private val FabGap = Arrangement.spacedBy(12.dp)

/** What the top bar holds on the Mail tab: the search and the funnel, over the list's query. */
private class MailBar(val query: MailQuery, val actions: MailListActions)

/**
 * Opens the Drafts folder of the account whose folder is on show (the first account when none is),
 * found by the folder's role; null when there is none, or it is the folder on show.
 */
private fun draftsOpener(
    data: ShellData,
    actions: ShellActions,
    onNav: (NavState) -> Unit,
    nav: NavState,
): (() -> Unit)? {
    if (data.unified != null) {
        val open = {
            actions.onUnified(UnifiedFolder.Drafts)
            onNav(nav.select(Tab.Mail))
        }
        return open.takeIf {
            data.unified != UnifiedFolder.Drafts && UnifiedFolder.Drafts.unread(data.accounts) != null
        }
    }
    val account = data.accounts.firstOrNull { a -> a.folders.any { it.id == data.folderId } }
        ?: data.accounts.firstOrNull()
    val drafts = account?.folders?.firstOrNull { it.kind == "drafts" }
        ?.takeUnless { it.id == data.folderId } ?: return null
    return {
        actions.onFolder(account, drafts)
        onNav(nav.select(Tab.Mail))
    }
}

@Composable
@Suppress("LongMethod", "LongParameterList")
private fun MainFrame(
    texts: Texts,
    tab: Tab,
    title: String,
    onTab: (Tab) -> Unit,
    onMenu: () -> Unit,
    onBack: (() -> Unit)?,
    snackbar: SnackbarHostState,
    buttons: ListButtons?,
    composing: Boolean,
    mailBar: MailBar?,
    /** Draws the tab, given where its room begins in the window. */
    content: @Composable (DpOffset) -> Unit,
) {
    var searchOpen by rememberSaveable { mutableStateOf(false) }
    // (Here and not in the bar, which goes while a folded phone shows a message: what is typed is kept and sent.)
    val draft = rememberSearchDraft(mailBar?.query) { mailBar?.actions?.onSearch?.invoke(it) }
    BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
        val screen = LocalScreen.current
        val expanded = screen.several
        val above = screen.height - maxHeight
        // A message open on a phone has the screen to itself: its own bar, no tabs.
        val reading = readsFullScreen(onBack != null, expanded, tab)
        Row(modifier = Modifier.fillMaxSize()) {
            if (screen.rail) {
                TabRail(texts, tab, onTab)
            }
            Scaffold(
                modifier = Modifier.weight(1f),
                topBar = {
                  if (!reading) {
                    // The list's search and funnel sit in the bar (not beside a message that is open on a phone).
                    val bar = mailBar?.takeIf { onBack == null || expanded }
                    val looking = searchOpen || draft.text.isNotEmpty() || !bar?.query?.search.isNullOrBlank()
                    val searching = bar != null && looking
                    TopAppBar(
                        modifier = Modifier.beforeHinge(),
                        title = {
                            if (bar != null && searching) {
                                MailSearchField(texts, draft, bar.actions.onSearch)
                            } else {
                                Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                        },
                        actions = {
                            if (bar != null) {
                                MailBarActions(texts, bar.query, bar.actions, searching, {
                                    searchOpen = it
                                    if (!it) draft.clear()
                                })
                            }
                        },
                        navigationIcon = { BarNavigation(texts, tab, onMenu, onBack) },
                    )
                  }
                },
                snackbarHost = { FrameSnackbar(snackbar, tab) },
                floatingActionButton = { if (buttons != null) NewMessageButtons(texts, buttons) },
                bottomBar = {
                    // (The message being written has the lower half, half folded with the hinge across.)
                    if (showBottomBar(screen.rail, reading) && !composesBelow(composing, screen)) {
                        Box(modifier = Modifier.beforeHinge()) { TabBar(texts, tab, onTab) }
                    }
                },
            ) { padding ->
                val start = padding.calculateStartPadding(LocalLayoutDirection.current)
                Box(modifier = Modifier.padding(padding).consumeWindowInsets(padding)) {
                    content(DpOffset(start, above + padding.calculateTopPadding()))
                }
            }
        }
    }
}

/** What the frame says for a moment: over the list's own buttons, where they are not the frame's. */
@Composable
private fun FrameSnackbar(snackbar: SnackbarHostState, tab: Tab) {
    val screen = LocalScreen.current
    val room = screen.height >= headStays(LocalDensity.current.fontScale)
    val foot = if (screen.several && tab == Tab.Mail && room) ButtonRoom else 0.dp
    SnackbarHost(snackbar, modifier = Modifier.beforeHinge().padding(bottom = foot))
}

/** The tabs of a wide window, at its side. */
@Composable
private fun TabRail(texts: Texts, tab: Tab, onTab: (Tab) -> Unit) {
    NavigationRail {
        Tab.entries.forEach { entry ->
            NavigationRailItem(
                selected = entry == tab,
                onClick = { onTab(entry) },
                icon = { Icon(entry.icon(), contentDescription = null) },
                label = { TabLabel(entry.label(texts)) },
            )
        }
    }
}

/** The bar's first button: back to the list on a phone, or else the menu. */
@Composable
private fun BarNavigation(texts: Texts, tab: Tab, onMenu: () -> Unit, onBack: (() -> Unit)?) {
    val screen = LocalScreen.current
    if (onBack != null && !screen.several) {
        IconButton(onClick = onBack) {
            Icon(AppIcons.Back, contentDescription = texts.t("Back"))
        }
    } else if (screen.panes != Panes.Three || tab != Tab.Mail) {
        // (With the folders in a pane beside the list there is nothing more to open.)
        IconButton(onClick = onMenu) {
            Icon(AppIcons.Menu, contentDescription = texts.t("Menu"))
        }
    }
}

/** New message, and Drafts beside it. */
@Composable
private fun NewMessageButtons(texts: Texts, buttons: ListButtons, modifier: Modifier = Modifier) {
    val onNew = buttons.onNew?.takeUnless { buttons.says.hidesButtons } ?: return
    Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = FabGap) {
        buttons.onDrafts?.let {
            SmallFloatingActionButton(onClick = it) {
                Icon(ListIcons.Drafts, contentDescription = texts.t("Drafts"))
            }
        }
        FloatingActionButton(onClick = onNew) {
            Icon(AppIcons.Plus, contentDescription = texts.t("New message"))
        }
    }
}

/** A message open on a phone, in the Mail tab, has the screen to itself. */
internal fun readsFullScreen(open: Boolean, expanded: Boolean, tab: Tab) = open && !expanded && tab == Tab.Mail

/** The tabs show unless the window is wide (a rail instead) or a message is open full screen. */
internal fun showBottomBar(expanded: Boolean, reading: Boolean) = !expanded && !reading

/** Whether a message is being written in the lower half, where the tabs would be. */
private fun composesBelow(composing: Boolean, screen: Screen) = composing && screen.panes == Panes.Laptop

private val BarHeight = 64.dp
private val PillSize = DpSize(56.dp, 28.dp)

/**
 * Icons for every tab and the name under the one on show; large text keeps that name and the bar grows
 * to fit it, or goes where a low window needs the height ([crowded]). (Drawn here rather than by `NavigationBar`,
 * whose items are never less than 80 dp high.)
 */
@Composable
private fun TabBar(texts: Texts, tab: Tab, onTab: (Tab) -> Unit) {
    val short = LocalScreen.current.low && isCrowded()
    Surface(color = NavigationBarDefaults.containerColor, tonalElevation = NavigationBarDefaults.Elevation) {
        val insets = NavigationBarDefaults.windowInsets
        Row(modifier = Modifier.fillMaxWidth().windowInsetsPadding(insets).selectableGroup()) {
            Tab.entries.forEach { entry ->
                val on = entry == tab
                val named = on && !short
                val label = entry.label(texts)
                Column(
                    modifier = Modifier.weight(1f).heightIn(min = if (short) TapHeight else BarHeight)
                        .selectable(selected = on, role = Role.Tab, onClick = { onTab(entry) }),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.Center,
                ) {
                    val pill = if (on) MaterialTheme.colorScheme.secondaryContainer else Color.Transparent
                    Box(
                        modifier = Modifier.size(PillSize).background(pill, CircleShape),
                        contentAlignment = Alignment.Center,
                    ) {
                        // (The label names the tab on show; the others are named by their icon.)
                        Icon(entry.icon(), contentDescription = if (named) null else label)
                    }
                    // (The fork: issue #117, one line with an ellipsis instead of breaking mid-word.)
                    if (named) {
                        Text(
                            label,
                            style = MaterialTheme.typography.labelMedium,
                            textAlign = TextAlign.Center,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
    }
}

private val FabEdge = 16.dp

/**
 * The Mail tab: the folders, the list and the message, each in its place ([mailPlaces]). A phone shows the
 * list, or the message that was opened; the list stays as it was behind the message.
 */
@Composable
private fun MailTab(
    texts: Texts,
    data: ShellData,
    actions: ShellActions,
    around: TabFrame,
    messageId: ULong?,
    onLeave: () -> Unit,
) {
    val screen = LocalScreen.current
    val open = messageId != null
    // The message has the list's place: on a phone, or half folded with an answer being written beside it.
    val alone = open && (!screen.several || (screen.hinge != null && around.composing))
    val context = MailListContext(
        texts, data.nowMillis, data.swipe, data.accounts, data.categories, data.avatars,
        openId = messageId.takeIf { !alone },
    )
    val prefs = data.readingPrefs
    // (The place in the list is kept while a message is open; leaving to the list forgets it.)
    val order = remember(messageId == null) { SwipeOrder() }
    val near = messageId?.let { order.around(data.mail.snapshot, it) }
    // The rows either side are read when they are not yet (a list on a phone isn't drawn to ask for them).
    LaunchedEffect(near?.at) {
        near?.takeIf { it.at >= 0 }?.let { actions.mail.onAhead((it.at - 1).coerceAtLeast(0), it.at + 1) }
    }
    val swipe = near?.takeIf { it.at >= 0 }?.let { n ->
        MessageSwipe(n.previous, n.next, actions.mail.onOpen)
    }
    val tools = ReadingTools(
        context, actions.mail.onTriage, onLeave, prefs, actions.onReadingPrefs, alone, swipe,
        held = data.held, onSendAgain = actions.onSendAgain,
    )
    val shown = MailShown(open, prefs.hideEmptyPane, around.composing)
    PaneLayout(
        places = { room -> mailPlaces(screen, room, around.origin, shown).all },
        contents = listOf(
            { if (screen.panes == Panes.Three || (screen.hinge != null && shown.empty)) around.folders() },
            {
                Box(modifier = Modifier.fillMaxSize()) {
                    MailListScreen(
                        context, data.mail, actions.mail,
                        onShow = !alone && !LocalCovered.current,
                        says = around.buttons.says,
                    )
                    if (screen.several) {
                        NewMessageButtons(texts, around.buttons, Modifier.align(Alignment.BottomEnd).padding(FabEdge))
                    }
                }
            },
            {
                if (messageId != null) {
                    ReadingPane(
                        texts, messageId, data.reading, actions.reading,
                        attachments = data.attachments, draft = isDraft(data), tools = tools,
                    )
                } else if (screen.several) {
                    Centered(texts.t("Select a message to read it."))
                }
            },
        ),
    )
}

/** Whether the message in the reading pane is in a Drafts folder: it is continued, not answered. */
private fun isDraft(data: ShellData): Boolean {
    val folder = data.reading.opened?.view?.folder ?: return false
    return data.accounts.flatMap { it.folders }.firstOrNull { it.id == folder }?.kind == "drafts"
}

/** These actions with the list's own changed. */
private fun ShellActions.copy(mail: MailListActions) =
    ShellActions(
        onFolder, onLanguage, accounts, settings, mail, onSwipe, onReadingPrefs, reading, onPictures,
        onClearPictures, writing, organiser, onNoticeButtons, onUnified, onSendAgain,
    )

@Composable
private fun TabLabel(text: String) {
    Text(text, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

private fun Tab.icon(): ImageVector = when (this) {
    Tab.Today -> AppIcons.Today
    Tab.Mail -> AppIcons.Mail
    Tab.Calendar -> AppIcons.Calendar
    Tab.People -> AppIcons.People
    Tab.Tasks -> AppIcons.Tasks
}
