// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalDrawerSheet
import androidx.compose.material3.NavigationDrawerItem
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

private val Indent = 16.dp
private val ItemGutter = 12.dp
private val HeaderGutter = 28.dp

/** The ☰ drawer: the tree of folders. Half folded, it ends at the hinge. */
@Composable
internal fun AppDrawer(content: @Composable ColumnScope.() -> Unit) {
    val hinge = LocalScreen.current.hinge
    val modifier = when {
        hinge == null -> Modifier
        hinge.upright -> Modifier.widthIn(max = hinge.from)
        else -> Modifier.heightIn(max = hinge.from)
    }
    ModalDrawerSheet(modifier, content = content)
}

/** The drawer's folders in a pane of their own; [insets]: it reaches the window's edges (see [PaneLayout]). */
@Composable
internal fun FolderPane(insets: Boolean, content: @Composable ColumnScope.() -> Unit) {
    Surface(color = MaterialTheme.colorScheme.surfaceContainerLow) {
        val clear = if (insets) Modifier.windowInsetsPadding(WindowInsets.systemBars) else Modifier
        Column(modifier = Modifier.fillMaxSize().then(clear), content = content)
    }
}

/**
 * Each account with its folders (as the core's folder query lists them, with their unread counts), scrolling,
 * and Add account and Settings pinned under them whatever the length of the list (half folded with the hinge
 * across, or in a pane that is low for its text, they scroll with it: pinned, they would leave two folders room).
 */
@Composable
@Suppress("LongParameterList")
internal fun ColumnScope.FolderTree(
    texts: Texts,
    accounts: List<AccountItem>,
    selectedFolder: ULong?,
    onFolder: (AccountItem, FolderItem) -> Unit,
    onAddAccount: () -> Unit,
    onSettings: () -> Unit,
    /** Kept by the caller, so that the place in a long tree is kept while its pane is away. */
    scroll: ScrollState,
    selectedUnified: UnifiedFolder?,
    onUnified: (UnifiedFolder) -> Unit,
) {
    val across = LocalScreen.current.hinge?.upright == false
    BoxWithConstraints(modifier = Modifier.weight(1f)) {
        val low = across || maxHeight < headStays(LocalDensity.current.fontScale)
        Column(modifier = Modifier.fillMaxSize()) {
            Column(modifier = Modifier.weight(1f).verticalScroll(scroll)) {
                AllAccounts(texts, accounts, selectedUnified, onUnified)
                accounts.forEach { account ->
                    AccountHeader(account)
                    account.folders.forEach { folder ->
                        FolderRow(texts, folder, selected = folder.id == selectedFolder) { onFolder(account, folder) }
                    }
                }
                if (low) FolderFoot(texts, onAddAccount, onSettings)
            }
            if (!low) FolderFoot(texts, onAddAccount, onSettings)
        }
    }
}

/** What comes after the folders. */
@Composable
private fun FolderFoot(texts: Texts, onAddAccount: () -> Unit, onSettings: () -> Unit) {
    HorizontalDivider()
    NavigationDrawerItem(
        label = { Text(texts.t("Add account")) },
        icon = { Icon(AppIcons.Add, contentDescription = null) },
        selected = false,
        onClick = onAddAccount,
        modifier = Modifier.padding(NavigationDrawerItemDefaultsPadding),
    )
    NavigationDrawerItem(
        label = { Text(texts.t("Settings")) },
        icon = { Icon(AppIcons.Settings, contentDescription = null) },
        selected = false,
        onClick = onSettings,
        modifier = Modifier.padding(NavigationDrawerItemDefaultsPadding),
    )
}

private val NavigationDrawerItemDefaultsPadding = PaddingValues(horizontal = ItemGutter, vertical = 8.dp)

@Composable
private fun AllAccounts(
    texts: Texts,
    accounts: List<AccountItem>,
    selected: UnifiedFolder?,
    onSelect: (UnifiedFolder) -> Unit,
) {
    val views = UnifiedFolder.entries.mapNotNull { kind -> kind.unread(accounts)?.let { kind to it } }
    if (views.isEmpty()) return
    Text(
        texts.t("All Accounts"),
        style = MaterialTheme.typography.titleMedium,
        modifier = Modifier.padding(horizontal = HeaderGutter, vertical = 12.dp),
    )
    views.forEach { (kind, count) ->
        NavigationDrawerItem(
            label = { Text(kind.label(texts), maxLines = 1, overflow = TextOverflow.Ellipsis) },
            icon = { Icon(kind.icon(), contentDescription = null) },
            badge = { UnreadCount(texts, count) },
            selected = kind == selected,
            onClick = { onSelect(kind) },
            modifier = Modifier.padding(horizontal = ItemGutter),
        )
    }
    HorizontalDivider(modifier = Modifier.padding(vertical = 8.dp))
}

private fun UnifiedFolder.icon() = when (this) {
    UnifiedFolder.Inbox -> AppIcons.Mail
    UnifiedFolder.Drafts -> ListIcons.Drafts
    UnifiedFolder.Sent -> ListIcons.Read
    UnifiedFolder.Deleted -> ListIcons.Delete
    UnifiedFolder.Archive -> ListIcons.Archive
}

@Composable
private fun UnreadCount(texts: Texts, count: ULong) {
    if (count == 0uL) return
    val unread = texts.tn(count, "{n} unread message", "{n} unread messages")
    Text(count.toString(), modifier = Modifier.semantics { contentDescription = unread })
}

@Composable
private fun AccountHeader(account: AccountItem) {
    Column(modifier = Modifier.fillMaxWidth().padding(horizontal = HeaderGutter, vertical = 12.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            account.color?.let { AccountDot(it) }
            Text(
                account.name,
                style = MaterialTheme.typography.titleMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Text(
            account.email,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun FolderRow(texts: Texts, folder: FolderItem, selected: Boolean, onClick: () -> Unit) {
    NavigationDrawerItem(
        label = { Text(folder.name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        icon = { Icon(AppIcons.Folder, contentDescription = null) },
        badge = { UnreadCount(texts, folder.unread.toULong()) },
        selected = selected,
        onClick = onClick,
        modifier = Modifier.padding(start = Indent * folder.depth, end = 0.dp).padding(horizontal = ItemGutter),
    )
}
