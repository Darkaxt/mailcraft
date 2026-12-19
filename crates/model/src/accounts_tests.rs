// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The accounts in one place (#775): the rows of the list and the default account.

use crate::*;

/// An account at `email` of `kind`.
fn account(email: &str, kind: AccountKind) -> Account {
    Account { email: email.into(), kind, ..Default::default() }
}

/// A Microsoft account with a shared mailbox opened through it: the mailbox, the account, the
/// shared mailbox.
fn with_shared() -> (Mailbox, Id, Id) {
    let mut mb = Mailbox::default();
    let owner = mb.add_account(account("a@example.org", AccountKind::Microsoft));
    let shared = mb.add_shared_mailbox(owner, "team@example.org").unwrap();
    (mb, owner, shared)
}

/// A row is its account, and the default account is the first added wherever the owner puts it in
/// the folder pane: one row says so, and only one.
#[test]
fn one_row_is_the_default_account() {
    let mut mb = Mailbox::with_local_account("Ada Lovelace", "a@example.org");
    let a = mb.accounts[0].id;
    let b = mb.add_account(account("b@example.org", AccountKind::Microsoft));
    let shared = mb.add_shared_mailbox(b, "team@example.org").unwrap();
    let defaults = |mb: &Mailbox| mb.account_rows().iter().filter(|row| row.is_default()).map(|row| row.id).collect::<Vec<_>>();
    assert_eq!(defaults(&mb), [a]);
    mb.move_account(a, None).unwrap();
    assert_eq!(mb.account_rows().iter().map(|row| row.id).collect::<Vec<_>>(), [b, shared, a]);
    assert_eq!(defaults(&mb), [a]);
    assert!(mb.default_account_row().is_some_and(|row| row.id == a && row.is_default()));
    assert_eq!(mb.account_row(b).map(|row| (row.email.clone(), row.is_default())), Some(("b@example.org".into(), false)));
    assert!(mb.account_row(424_242).is_none());
    for row in mb.account_rows() {
        assert!(std::ptr::eq(row.account(), mb.account(row.id).unwrap()));
    }
    // Two accounts with one id, as a file may have them: the first added is the default.
    mb.accounts[1].id = a;
    assert_eq!(mb.account_rows().iter().filter(|row| row.is_default()).map(|row| row.email.clone()).collect::<Vec<_>>(), ["a@example.org"]);
    mb.accounts.clear();
    assert!(mb.default_account_row().is_none() && mb.account_rows().is_empty());
}

fn signed(provider: OAuthProvider, directory: Directory) -> Option<OAuth> {
    Some(OAuth { provider, directory, ..Default::default() })
}

fn work() -> Option<OAuth> {
    signed(OAuthProvider::Microsoft, Directory::Organisation)
}

/// The checks the table and the sweep below go through, by name.
type Check = (&'static str, fn(&AccountRow<'_>) -> bool);
const CHECKS: [Check; 13] = [
    ("calendar", |a| a.can_sync_calendar()),
    ("tasks", |a| a.can_sync_tasks()),
    ("contacts", |a| a.can_sync_contacts()),
    ("favorites", |a| a.can_fetch_favorites()),
    ("working_hours", |a| a.can_fetch_working_hours()),
    ("auto_replies", |a| a.can_set_auto_replies()),
    ("free_busy", |a| a.can_see_attendees_free_busy()),
    ("rules", |a| a.can_sync_rules()),
    ("categories", |a| a.can_sync_categories()),
    ("search", |a| a.can_search_mail_on_server()),
    ("shared_calendar", |a| a.can_open_shared_calendar()),
    ("shared_mailbox", |a| a.can_open_shared_mailbox()),
    ("switch_to_graph", |a| a.can_switch_to_graph()),
];

/// What an account that signs in with Microsoft can do, whatever keeps its mail, at a work or
/// school and at home alike.
const SIGNED_IN: [&str; 6] = ["calendar", "tasks", "contacts", "favorites", "working_hours", "auto_replies"];

/// The checks that say yes of the account `id`, in the order above.
fn can(mb: &Mailbox, id: Id) -> Vec<&'static str> {
    let row = mb.account_row(id).unwrap();
    CHECKS.iter().filter(|(_, check)| check(&row)).map(|(name, _)| *name).collect()
}

/// The checks that say yes of an account of `kind` signed in with `oauth`, alone in a mailbox.
fn alone(kind: AccountKind, oauth: Option<OAuth>) -> Vec<&'static str> {
    let mut mb = Mailbox::default();
    let id = mb.add_account(Account { oauth, ..account("ada@example.org", kind) });
    can(&mb, id)
}

const KINDS: [AccountKind; 7] = [
    AccountKind::Local,
    AccountKind::Imap,
    AccountKind::Microsoft,
    AccountKind::Jmap,
    AccountKind::Exchange,
    AccountKind::Zimbra,
    AccountKind::Unknown,
];

/// What an account can do, written out: an account that signs in with Microsoft, one of this
/// computer's too, has what Microsoft keeps beside the mail, and one whose mail goes through
/// Microsoft's server what it keeps for the mail too. Only one at a work or school sees other
/// people's calendars and when they are busy. Alone in a mailbox with nothing else set, no other
/// account can do any of it, whatever sign-in a file or a command gives it.
#[test]
fn each_account_can_do_what_the_table_says() {
    let with = |more: &[&'static str]| SIGNED_IN.iter().chain(more).copied().collect::<Vec<_>>();
    assert_eq!(alone(AccountKind::Imap, work()), with(&["free_busy", "shared_calendar", "switch_to_graph"]));
    assert_eq!(alone(AccountKind::Imap, signed(OAuthProvider::Microsoft, Directory::Personal)), with(&["switch_to_graph"]));
    assert_eq!(alone(AccountKind::Microsoft, work()), with(&["free_busy", "rules", "categories", "search", "shared_calendar", "shared_mailbox"]));
    assert_eq!(alone(AccountKind::Microsoft, signed(OAuthProvider::Microsoft, Directory::Personal)), with(&["rules", "categories", "search"]));
    assert_eq!(alone(AccountKind::Local, work()), with(&["free_busy", "shared_calendar"]));
    assert_eq!(alone(AccountKind::Local, signed(OAuthProvider::Microsoft, Directory::Personal)), with(&[]));
    let nothing: [&str; 0] = [];
    for kind in KINDS {
        assert_eq!(alone(kind, None), nothing, "{kind:?} with a password");
        assert_eq!(alone(kind, signed(OAuthProvider::Google, Directory::Unknown)), nothing, "{kind:?} signed in with Google");
        if !matches!(kind, AccountKind::Local | AccountKind::Imap | AccountKind::Microsoft) {
            assert_eq!(alone(kind, work()), nothing, "{kind:?} with a Microsoft sign-in");
        }
    }
}

/// A shared mailbox is read with the sign-in of the account it is opened through: its mail is
/// searched on its server, and nothing else is its own, while that account is here and can open
/// one.
#[test]
fn a_shared_mailbox_can_do_what_its_owner_lets_it() {
    let (mut mb, owner, shared) = with_shared();
    let nothing: [&str; 0] = [];
    assert_eq!(can(&mb, shared), nothing, "its owner has no sign-in");
    mb.account_mut(owner).unwrap().oauth = work();
    assert_eq!(can(&mb, shared), ["search"]);
    // A sign-in of its own, as a file may give it, changes nothing.
    mb.account_mut(shared).unwrap().oauth = work();
    assert_eq!(can(&mb, shared), ["search"]);
    mb.account_mut(owner).unwrap().oauth = signed(OAuthProvider::Microsoft, Directory::Personal);
    assert_eq!(can(&mb, shared), nothing, "a personal account opens none");
    mb.account_mut(owner).unwrap().oauth = work();
    mb.account_mut(owner).unwrap().kind = AccountKind::Imap;
    assert_eq!(can(&mb, shared), nothing, "an IMAP account opens none");
    mb.account_mut(owner).unwrap().kind = AccountKind::Microsoft;
    mb.account_mut(shared).unwrap().email = "not an address".into();
    assert_eq!(can(&mb, shared), nothing, "it has no address to read it by");
    mb.account_mut(shared).unwrap().email = "team@example.org".into();
    mb.account_mut(shared).unwrap().shared_of = Some(424_242);
    assert_eq!(can(&mb, shared), nothing, "its owner is gone");
    mb.account_mut(shared).unwrap().shared_of = Some(shared);
    assert_eq!(can(&mb, shared), nothing, "it names itself");
}

fn sender(email: &str) -> SenderAddress {
    SenderAddress { email: email.into(), ..Default::default() }
}

/// The row of `account`, alone in a mailbox, shown to `see`.
fn of<T>(account: Account, see: impl Fn(&AccountRow<'_>) -> T) -> T {
    let mut mb = Mailbox::default();
    let id = mb.add_account(account);
    see(&mb.account_row(id).unwrap())
}

/// An account's own address is told whatever the letter case and the spaces round it, and an
/// empty one is nobody's. Its other sender addresses aren't its own, and it sends as them too.
#[test]
fn an_accounts_own_address_is_told_whatever_the_case() {
    let mut ada = account(" Ada@Example.org ", AccountKind::Imap);
    ada.sender_addresses = vec![sender("support@example.org")];
    let mut mb = Mailbox::default();
    let id = mb.add_account(ada);
    let (row, ada) = (mb.account_row(id).unwrap(), mb.account(id).unwrap());
    for address in ["ada@example.org", "ADA@EXAMPLE.ORG", "  ada@example.org\t"] {
        assert!(row.is_own_address(address) && mb.is_own_address(address) && ada.sends_as(address), "{address:?}");
    }
    for address in ["", "  ", "ada", "ada+news@example.org", "ada@example.com"] {
        assert!(!row.is_own_address(address) && !mb.is_own_address(address) && !ada.sends_as(address), "{address:?}");
    }
    assert!(!row.is_own_address("support@example.org") && ada.sends_as("Support@example.org"));
    assert!(!of(account("  ", AccountKind::Imap), |row| row.is_own_address("") || row.is_own_address("  ")));
}

/// An account goes with its online archive and the shared mailboxes opened through it when it is
/// removed, and with no other account's: what `remove_account` removes.
#[test]
fn an_account_goes_with_its_archive_and_shared_mailboxes() {
    let ids = |rows: Vec<AccountRow<'_>>| rows.iter().map(|row| row.id).collect::<Vec<_>>();
    let with = |mb: &Mailbox, id: Id| ids(mb.rows_removed_with(id));
    let sorted = |mut ids: Vec<Id>| {
        ids.sort_unstable();
        ids
    };
    let removed = |mb: &Mailbox, id: Id| {
        let mut mb = mb.clone();
        let all: Vec<Id> = mb.accounts.iter().map(|a| a.id).collect();
        mb.remove_account(id).unwrap();
        sorted(all.into_iter().filter(|id| mb.account(*id).is_none()).collect())
    };
    let (mut mb, owner, shared) = with_shared();
    let second = mb.add_shared_mailbox(owner, "desk@example.org").unwrap();
    let other = mb.add_account(Account { oauth: work(), ..account("b@example.org", AccountKind::Microsoft) });
    let theirs = mb.add_shared_mailbox(other, "sales@example.org").unwrap();
    assert_eq!(with(&mb, owner), [owner, shared, second]);
    assert_eq!(ids(mb.shared_mailbox_rows(owner)), [shared, second]);
    assert_eq!(with(&mb, other), [other, theirs]);
    assert_eq!(with(&mb, shared), [shared]);
    assert!(mb.shared_mailbox_rows(shared).is_empty() && with(&mb, 424_242).is_empty());
    // An Exchange server account goes with its online archive, first as the pane lists it, and
    // with a shared mailbox a file names it the owner of.
    let exchange = mb.add_account(account("c@example.org", AccountKind::Exchange));
    let team = mb.add_account(Account { shared_of: Some(exchange), ..account("help@example.org", AccountKind::Exchange) });
    let archive = mb.add_archive(exchange).unwrap();
    assert_eq!(with(&mb, exchange), [exchange, archive, team]);
    assert_eq!(with(&mb, archive), [archive]);
    // An account that can't be their owner any more has them all the same: they go with it.
    mb.account_mut(owner).unwrap().kind = AccountKind::Imap;
    assert_eq!(with(&mb, owner), [owner, shared, second]);
    for id in [owner, shared, other, exchange, archive] {
        assert_eq!(sorted(with(&mb, id)), removed(&mb, id), "{id}");
    }
    // Two accounts with one id, until the file is repaired: both go.
    mb.account_mut(team).unwrap().id = other;
    assert_eq!(with(&mb, other), [other, theirs, other]);
    assert_eq!(sorted(with(&mb, other)), removed(&mb, other));
}

/// The owner's addresses are every account's, a shared mailbox's too, and the sender addresses in
/// use: each once, down the folder pane. An address is the owner's when it is one of them.
#[test]
fn the_owners_addresses_are_every_accounts() {
    let mine = |mb: &Mailbox| mb.owners_addresses().map(str::to_string).collect::<Vec<_>>();
    let (mut mb, owner, _) = with_shared();
    let imap = mb.add_account(account("b@example.org", AccountKind::Imap));
    mb.add_account(account("", AccountKind::Local));
    mb.add_account(account("new@example.org", AccountKind::Unknown));
    // (Its own address again, one twice in another case, and one with spaces round it, which only
    // a file may have and which is never used.)
    let senders = ["support@example.org", "TEAM@example.org", "b@example.org", "Support@example.org", " padded@example.org "];
    mb.account_mut(imap).unwrap().sender_addresses = senders.into_iter().map(sender).collect();
    // (A list kept for an account that doesn't use one.)
    mb.account_mut(owner).unwrap().sender_addresses = vec![sender("unused@example.org")];
    let expected = ["a@example.org", "team@example.org", "b@example.org", "support@example.org", "new@example.org"];
    assert_eq!(mine(&mb), expected);
    for address in expected {
        assert!(mb.is_owners(address) && mb.is_owners(&format!(" {} ", address.to_uppercase())), "{address}");
    }
    for address in ["", "  ", "unused@example.org", "c@example.org", "padded@example.org", " padded@example.org "] {
        assert!(!mb.is_owners(address), "{address:?}");
    }
    mb.move_account(imap, Some(owner)).unwrap();
    assert_eq!(mine(&mb), ["b@example.org", "support@example.org", "TEAM@example.org", "a@example.org", "new@example.org"]);
    // With one id for all, until the file is repaired, an account's own address is found all the same.
    let mut one_id = mb.clone();
    one_id.account_mut(imap).unwrap().sender_addresses.clear();
    one_id.accounts.iter_mut().for_each(|account| account.id = owner);
    for address in ["team@example.org", "b@example.org", "new@example.org"] {
        let found = one_id.account_row_with_own_address(address).map(|row| row.account().email.as_str());
        assert_eq!(found, Some(address));
        assert!(one_id.is_owners(address) && one_id.owners_addresses().any(|mine| mine == address), "{address}");
    }
    assert!(Mailbox::default().owners_addresses().next().is_none() && !Mailbox::default().is_owners(""));
}
