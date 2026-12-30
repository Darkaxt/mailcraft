// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What the calendar operations read and write: the shapes of `FindItem`, `FindFolder` and a
//! calendar item, held to what the model keeps.

use mailcraft_model::remote::RemoteEventKind;

use super::*;
use crate::reply::Reply;
use crate::soap::{MESSAGES, SOAP, TYPES};

fn answer(operation: &str, message: &str) -> Reply {
    let body = format!(
        "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"{SOAP}\" xmlns:m=\"{MESSAGES}\" xmlns:t=\"{TYPES}\"><s:Body><m:{operation}Response>\
         <m:ResponseMessages><m:{operation}ResponseMessage ResponseClass=\"Success\"><m:ResponseCode>NoError</m:ResponseCode>{message}\
         </m:{operation}ResponseMessage></m:ResponseMessages></m:{operation}Response></s:Body></s:Envelope>"
    );
    Reply::parse(body.as_bytes()).unwrap()
}

fn find_items(items: &str) -> ItemsPage {
    let reply = answer(
        "FindItem",
        &format!("<m:RootFolder IncludesLastItemInRange=\"true\" TotalItemsInView=\"1\"><t:Items>{items}</t:Items></m:RootFolder>"),
    );
    FindItems::new("folder", 0, 100).answer(&reply).unwrap()
}

#[test]
fn only_a_flag_that_says_yes_ends_a_folder_list_and_a_message_page_without_one_is_the_last() {
    let folders = crate::folder::FindFolder::new(crate::folder::DistinguishedFolder::MessageRoot, true, 0, 100);
    let items = crate::SyncFolderItems::new("folder", "old", 100, crate::Shape::Full);
    for (flag, last) in [
        (None, false),
        (Some(""), false),
        (Some("invalid"), false),
        (Some("false"), false),
        (Some("0"), false),
        (Some("1"), true),
        (Some(" true "), true),
    ] {
        let attr = flag.map_or_else(String::new, |v| format!(r#" IncludesLastItemInRange="{v}""#));
        let root = format!("<m:RootFolder{attr}/>");
        assert_eq!(folders.answer(&answer("FindFolder", &root)).unwrap().last, last, "FindFolder {flag:?}");

        let element = flag.map_or_else(String::new, |v| format!("<m:IncludesLastItemInRange>{v}</m:IncludesLastItemInRange>"));
        let changes = format!("<m:SyncState>new</m:SyncState>{element}<m:Changes/>");
        // (Some servers never write the flag here: asking on would go on for ever.)
        let last = last || flag.is_none();
        assert_eq!(items.answer(&answer("SyncFolderItems", &changes)).unwrap().last, last, "SyncFolderItems {flag:?}");
    }
}

#[test]
fn a_calendar_item_is_read_as_an_event() {
    let page = find_items(
        "<t:CalendarItem><t:ItemId Id=\"event-1\" ChangeKey=\"key-1\"/><t:Subject>Budget review</t:Subject>\
         <t:Body BodyType=\"Text\">Numbers</t:Body><t:Start>2026-10-12T13:00:00Z</t:Start><t:End>2026-10-12T14:00:00Z</t:End>\
         <t:IsAllDayEvent>false</t:IsAllDayEvent><t:Location>Room 1</t:Location><t:LegacyFreeBusyStatus>Busy</t:LegacyFreeBusyStatus>\
         <t:IsResponseRequested>true</t:IsResponseRequested><t:AllowNewTimeProposal>true</t:AllowNewTimeProposal>\
         <t:CalendarItemType>Single</t:CalendarItemType><t:UID>uid-1</t:UID><t:Categories><t:String>Work</t:String></t:Categories>\
         <t:RequiredAttendees><t:Attendee><t:Mailbox><t:Name>Cy</t:Name><t:EmailAddress>cy@example.org</t:EmailAddress><t:RoutingType>SMTP</t:RoutingType></t:Mailbox><t:ResponseType>Accept</t:ResponseType></t:Attendee></t:RequiredAttendees>\
         </t:CalendarItem>",
    );
    assert!(page.last);
    let event = &page.items[0];
    assert_eq!(event.id, "event-1");
    assert_eq!(event.title, "Budget review");
    assert_eq!(event.start, mailcraft_time::iso_to_timestamp("2026-10-12T13:00:00Z", 0).unwrap());
    assert_eq!(event.end, mailcraft_time::iso_to_timestamp("2026-10-12T14:00:00Z", 0).unwrap());
    assert_eq!(event.organizer, None);
    assert_eq!(event.attendees.len(), 1);
    assert_eq!(event.attendees[0].address.email, "cy@example.org");
    assert_eq!(event.categories, ["Work"]);
    assert_eq!(event.kind, RemoteEventKind::Single);
}

/// A contact read whole: its dictionaries keep the labels their server keys stand for, and the
/// rest of what the model keeps comes with it.
#[test]
fn a_contact_is_read_with_the_labels_its_keys_stand_for() {
    let reply = answer(
        "GetItem",
        "<m:Items><t:Contact><t:ItemId Id=\"c-1\" ChangeKey=\"k-9\"/>\
         <t:DisplayName>Grace Hopper</t:DisplayName><t:GivenName>Grace</t:GivenName><t:MiddleName>Brewster</t:MiddleName>\
         <t:Surname>Hopper</t:Surname><t:Nickname>Amazing Grace</t:Nickname><t:CompanyName>Navy</t:CompanyName>\
         <t:JobTitle>Rear Admiral</t:JobTitle><t:Department>Computation</t:Department>\
         <t:EmailAddresses><t:Entry Key=\"EmailAddress1\">grace@navy.example</t:Entry><t:Entry Key=\"EmailAddress2\">grace@example.org</t:Entry></t:EmailAddresses>\
         <t:PhoneNumbers><t:Entry Key=\"MobilePhone\">+1 555 0100</t:Entry><t:Entry Key=\"BusinessPhone\">+1 555 0101</t:Entry></t:PhoneNumbers>\
         <t:PhysicalAddresses><t:Entry Key=\"Business\"><t:Street>1 Navy Yard</t:Street><t:City>Washington</t:City><t:State>DC</t:State><t:PostalCode>20374</t:PostalCode><t:CountryOrRegion>USA</t:CountryOrRegion></t:Entry></t:PhysicalAddresses>\
         <t:Birthday>1906-12-09T00:00:00Z</t:Birthday><t:BusinessHomePage>https://navy.example/grace</t:BusinessHomePage>\
         <t:Body BodyType=\"Text\">Rear Admiral.</t:Body>\
         <t:Categories><t:String>Navy</t:String></t:Categories>\
         <t:LastModifiedTime>2026-10-12T13:00:00Z</t:LastModifiedTime>\
         </t:Contact></m:Items>",
    );
    let got = GetContactItems::new(&[("c-1".to_string(), String::new())]).answer(&reply).unwrap();
    let GotContact::Item(contact) = &got[0] else { panic!("the contact was read: {got:?}") };
    assert_eq!((contact.id.as_str(), contact.change_key.as_str()), ("c-1", "k-9"));
    assert_eq!(contact.display_name, "Grace Hopper");
    assert_eq!(contact.emails, vec![Labeled::new("work", "grace@navy.example"), Labeled::new("home", "grace@example.org")]);
    assert_eq!(contact.phones.iter().map(|p| p.label.as_str()).collect::<Vec<_>>(), ["mobile", "business"]);
    assert_eq!((contact.addresses[0].label.as_str(), contact.addresses[0].postal_code.as_str()), ("business", "20374"));
    assert_eq!(contact.birthday.map(|d| (d.year, d.month, d.day)), Some((1906, 12, 9)));
    assert_eq!(contact.websites, vec!["https://navy.example/grace".to_string()]);
    assert_eq!(contact.notes, "Rear Admiral.");
    assert_eq!(contact.categories.as_deref(), Some(["Navy".to_string()].as_slice()));
    assert!(contact.modified > 0);
}

/// A change writes the fields it names and nothing else — a field it doesn't name keeps what the
/// server has. Dictionary members go through their indexed field URIs; a key the contact leaves
/// empty is cleared. Without a version to name there is nothing to write.
#[test]
fn a_contact_change_writes_only_what_the_change_names_and_only_to_its_version() {
    let contact = RemoteContact {
        display_name: "Grace Hopper".into(),
        company: "Navy".into(),
        emails: vec![Labeled::new("work", "grace@navy.example")],
        ..Default::default()
    };
    let fields = [ContactField::Company, ContactField::Emails].into_iter().collect();
    let written = update_contact(&fields, &contact, "c-1", "k-1").expect("a version is named").write();
    assert!(written.contains(r#"ConflictResolution="NeverOverwrite""#), "{written}");
    assert!(written.contains(r#"Id="c-1" ChangeKey="k-1""#), "{written}");
    assert!(written.contains("contacts:CompanyName"), "{written}");
    assert!(written.contains("<t:CompanyName>Navy</t:CompanyName>"), "{written}");
    assert!(written.contains(r#"FieldURI="contacts:EmailAddress" FieldIndex="EmailAddress1""#), "{written}");
    // A field not named is never written.
    assert!(!written.contains("DisplayName") && !written.contains("Surname"), "{written}");
    // The other keys of the dictionary are cleared: it is rewritten whole.
    assert!(written.contains(r#"FieldIndex="EmailAddress2""#), "{written}");
    // No version to name: never written blind.
    assert!(update_contact(&fields, &contact, "c-1", "").is_none());
}

/// A dictionary member the contact leaves empty — a key no entry takes, a value that cleans to
/// nothing, or one part of an address that is there — is cleared with a `DeleteItemField` on its
/// indexed field URI, never written as an empty value through a `SetItemField`, which a strict
/// server may refuse (#2301). What the contact has stays a `SetItemField` with its value.
#[test]
fn an_empty_dictionary_member_is_deleted_not_written_empty() {
    let deleted =
        |uri: &str, key: &str| format!(r#"<t:DeleteItemField><t:IndexedFieldURI FieldURI="{uri}" FieldIndex="{key}"/></t:DeleteItemField>"#);
    let set = |uri: &str, key: &str, holder: &str| {
        format!(r#"<t:SetItemField><t:IndexedFieldURI FieldURI="{uri}" FieldIndex="{key}"/><t:Contact>{holder}</t:Contact></t:SetItemField>"#)
    };
    let fields = [ContactField::Emails, ContactField::Phones, ContactField::Addresses].into_iter().collect();
    let contact = RemoteContact {
        display_name: "Grace Hopper".into(),
        // The home e-mail and number are only a control character: each takes a key, but its
        // value cleans to nothing.
        emails: vec![Labeled::new("work", "grace@navy.example"), Labeled::new("home", "\u{7}")],
        phones: vec![Labeled::new("business", "+1 555 0101"), Labeled::new("home", "\u{7}")],
        addresses: vec![
            PostalAddress {
                label: "business".into(),
                street: "1 Navy Yard".into(),
                city: "Washington".into(),
                region: " ".into(),
                postal_code: "\n".into(),
                ..Default::default()
            },
            // A home address with no part filled in.
            PostalAddress { label: "home".into(), ..Default::default() },
        ],
        ..Default::default()
    };
    let written = update_contact(&fields, &contact, "c-1", "k-1").expect("a version is named").write();
    // What the contact has is written, with its value.
    assert!(
        written.contains(&set(
            "contacts:EmailAddress",
            "EmailAddress1",
            r#"<t:EmailAddresses><t:Entry Key="EmailAddress1">grace@navy.example</t:Entry></t:EmailAddresses>"#
        )),
        "{written}"
    );
    assert!(
        written.contains(&set(
            "contacts:PhoneNumber",
            "BusinessPhone",
            r#"<t:PhoneNumbers><t:Entry Key="BusinessPhone">+1 555 0101</t:Entry></t:PhoneNumbers>"#
        )),
        "{written}"
    );
    assert!(
        written.contains(&set(
            "contacts:PhysicalAddress:Street",
            "Business",
            r#"<t:PhysicalAddresses><t:Entry Key="Business"><t:Street>1 Navy Yard</t:Street></t:Entry></t:PhysicalAddresses>"#
        )),
        "{written}"
    );
    assert!(
        written.contains(&set(
            "contacts:PhysicalAddress:City",
            "Business",
            r#"<t:PhysicalAddresses><t:Entry Key="Business"><t:City>Washington</t:City></t:Entry></t:PhysicalAddresses>"#
        )),
        "{written}"
    );
    // Every other key is deleted: the keys nothing takes, the home e-mail's and number's, and the
    // five of the empty home address.
    for key in EMAIL_KEYS.iter().filter(|key| **key != "EmailAddress1") {
        assert!(written.contains(&deleted("contacts:EmailAddress", key)), "{key}: {written}");
    }
    for key in PHONE_KEYS.iter().filter(|key| **key != "BusinessPhone") {
        assert!(written.contains(&deleted("contacts:PhoneNumber", key)), "{key}: {written}");
    }
    for key in ADDRESS_KEYS.iter().filter(|key| **key != "Business") {
        for (uri, _) in ADDRESS_PARTS {
            assert!(written.contains(&deleted(uri, key)), "{key} {uri}: {written}");
        }
    }
    // The parts the business address leaves empty (a blank state and a postal code that is only a
    // line break among them) are deleted too.
    for uri in ["contacts:PhysicalAddress:State", "contacts:PhysicalAddress:PostalCode", "contacts:PhysicalAddress:CountryOrRegion"] {
        assert!(written.contains(&deleted(uri, "Business")), "{uri}: {written}");
    }
    // Nothing else: the four values above are the only ones set, so none is set empty.
    assert_eq!(written.matches("<t:SetItemField>").count(), 4, "{written}");
    assert_eq!(
        written.matches("<t:DeleteItemField>").count(),
        (EMAIL_KEYS.len() - 1) + (PHONE_KEYS.len() - 1) + (ADDRESS_KEYS.len() - 1) * ADDRESS_PARTS.len() + 3,
        "{written}"
    );

    // A contact left with no address, number or e-mail: every key is deleted, nothing is set.
    let written = update_contact(&fields, &RemoteContact { display_name: "Grace Hopper".into(), ..Default::default() }, "c-1", "k-1")
        .expect("a version is named")
        .write();
    assert!(!written.contains("<t:SetItemField>"), "{written}");
    assert_eq!(
        written.matches("<t:DeleteItemField>").count(),
        EMAIL_KEYS.len() + PHONE_KEYS.len() + ADDRESS_KEYS.len() * ADDRESS_PARTS.len(),
        "{written}"
    );
}

/// #2302: a second mobile or pager isn't sent as a business number — the server would give it back
/// labelled "business". A new contact leaves it out; a change clears the business keys rather
/// than put it there. It stays on this computer ([`mailcraft_model::contact_sync::keep_ews_overflow`]).
#[test]
fn a_second_mobile_or_pager_is_not_sent_as_a_business_number() {
    let contact = RemoteContact {
        display_name: "Grace Hopper".into(),
        phones: vec![
            Labeled::new("mobile", "+1 555 0100"),
            Labeled::new("mobile", "+1 555 0101"),
            Labeled::new("pager", "+1 555 0102"),
            Labeled::new("pager", "+1 555 0103"),
        ],
        ..Default::default()
    };
    let written = contact_item(&contact).write();
    assert!(written.contains(r#"<t:Entry Key="MobilePhone">+1 555 0100</t:Entry>"#), "{written}");
    assert!(written.contains(r#"<t:Entry Key="Pager">+1 555 0102</t:Entry>"#), "{written}");
    assert!(!written.contains("BusinessPhone") && !written.contains("+1 555 0101") && !written.contains("+1 555 0103"), "{written}");
    let fields = [ContactField::Phones].into_iter().collect();
    let written = update_contact(&fields, &contact, "c-1", "k-1").expect("a version is named").write();
    assert!(!written.contains("+1 555 0101") && !written.contains("+1 555 0103"), "{written}");
    assert!(
        written.contains(r#"<t:DeleteItemField><t:IndexedFieldURI FieldURI="contacts:PhoneNumber" FieldIndex="BusinessPhone"/></t:DeleteItemField>"#),
        "the business key is cleared: {written}"
    );
}

/// A `GetItem` answer with rows as many as were asked and one tidy container each can still
/// answer one row's place with an id the request never named: the row-shape checks pass it, and
/// only a check against the whole ask notices — the reader rejects that row, and the one-id
/// retry that settles the asked id loses the stranger's word entirely. A pure reorder of the
/// asked ids pairs with nothing either, but every id is asked and each one's retry answers for
/// it: that answer stays recoverable and carries nobody extra (#1270 review round 34).
#[test]
fn an_answer_naming_an_unasked_id_carries_extra() {
    let contact = |id: &str| format!(r#"<t:Contact><t:ItemId Id="{id}" ChangeKey="k"/></t:Contact>"#);
    let item = |id: &str, day: &str| {
        format!(
            r#"<t:CalendarItem><t:ItemId Id="{id}" ChangeKey="k"/><t:Subject>On {day}</t:Subject><t:Start>{day}T09:00:00Z</t:Start><t:End>{day}T10:00:00Z</t:End><t:CalendarItemType>Single</t:CalendarItemType></t:CalendarItem>"#
        )
    };
    let row = |body: &str| {
        format!(
            r#"<m:GetItemResponseMessage ResponseClass="Success"><m:ResponseCode>NoError</m:ResponseCode><m:Items>{body}</m:Items></m:GetItemResponseMessage>"#
        )
    };
    let rows = |rows: &str| {
        format!(
            "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"{SOAP}\" xmlns:m=\"{MESSAGES}\" xmlns:t=\"{TYPES}\"><s:Body><m:GetItemResponse><m:ResponseMessages>\
             {rows}</m:ResponseMessages></m:GetItemResponse></s:Body></s:Envelope>"
        )
    };
    // (Rows A and C: C stands in the asked B's place - the row count matches and the layout is
    // tidy, yet the answer speaks of a contact nobody asked about.)
    let get = GetContactItems::new(&[("c-1".to_string(), String::new()), ("c-2".to_string(), String::new())]);
    let reply = Reply::parse(&rows(&format!("{}{}", row(&contact("c-1")), row(&contact("c-9")))).into_bytes()).unwrap();
    assert!(get.carries_extra(&reply), "a row naming an unasked contact carries a stranger: {reply:?}");
    // (Rows B and A: only the order is wrong. Both names were asked, and each id's own retry
    // answers for it - such a reorder is recoverable and no stranger.)
    let reply = Reply::parse(&rows(&format!("{}{}", row(&contact("c-2")), row(&contact("c-1")))).into_bytes()).unwrap();
    assert!(!get.carries_extra(&reply), "a pure reorder of the asked contacts carries nobody extra");
    // (The calendar ask the same way: rows e-1 and e-9.)
    let get = GetCalendarItems::new(&["e-1".to_string(), "e-2".to_string()]);
    let reply = Reply::parse(&rows(&format!("{}{}", row(&item("e-1", "2026-10-14")), row(&item("e-9", "2026-10-16")))).into_bytes()).unwrap();
    assert!(get.carries_extra(&reply), "a calendar row naming an unasked item carries a stranger too");
    let reply = Reply::parse(&rows(&format!("{}{}", row(&item("e-2", "2026-10-15")), row(&item("e-1", "2026-10-14")))).into_bytes()).unwrap();
    assert!(!get.carries_extra(&reply), "a reorder of the calendar answer stays recoverable");
}

/// A `GetItem` answered with more rows than it was asked for can't pair its rows with the ids
/// by place, and a success row carrying two items can't say which one stands for the ask: the
/// answer fails as a whole rather than trusting an order the server never promised. An answer
/// for fewer than were asked keeps working — the rows it does bring are still the server's own
/// word for those ids (#1270 review round 28).
#[test]
fn an_answer_with_more_rows_than_asks_settles_nothing() {
    let two_rows = format!(
        "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"{SOAP}\" xmlns:m=\"{MESSAGES}\" xmlns:t=\"{TYPES}\"><s:Body><m:GetItemResponse><m:ResponseMessages>\
         <m:GetItemResponseMessage ResponseClass=\"Success\"><m:ResponseCode>NoError</m:ResponseCode><m:Items><t:Contact><t:ItemId Id=\"c-1\" ChangeKey=\"k\"/><t:DisplayName>First</t:DisplayName></t:Contact></m:Items></m:GetItemResponseMessage>\
         <m:GetItemResponseMessage ResponseClass=\"Success\"><m:ResponseCode>NoError</m:ResponseCode><m:Items><t:Contact><t:ItemId Id=\"c-2\" ChangeKey=\"k\"/><t:DisplayName>Second</t:DisplayName></t:Contact></m:Items></m:GetItemResponseMessage>\
         </m:ResponseMessages></m:GetItemResponse></s:Body></s:Envelope>"
    );
    let reply = Reply::parse(two_rows.as_bytes()).unwrap();
    let got = GetContactItems::new(&[("c-1".to_string(), String::new())]).answer(&reply).unwrap();
    assert!(matches!(got[0], GotContact::Failed), "a longer answer than asks can't pair rows with ids: {got:?}");
    let reply = answer(
        "GetItem",
        "<m:Items><t:Contact><t:ItemId Id=\"c-1\" ChangeKey=\"k\"/><t:DisplayName>First</t:DisplayName></t:Contact>\
         <t:Contact><t:ItemId Id=\"c-2\" ChangeKey=\"k\"/><t:DisplayName>Second</t:DisplayName></t:Contact></m:Items>",
    );
    let got = GetContactItems::new(&[("c-1".to_string(), String::new())]).answer(&reply).unwrap();
    assert!(matches!(got[0], GotContact::Failed), "a row of two contacts can't say which one was asked: {got:?}");
    // (With their times: read_calendar only takes an item that carries its start, so without
    // these the rows would fail on the reader's own rules and prove nothing about the
    // guards (#1270 review round 32).)
    let two_rows = format!(
        "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"{SOAP}\" xmlns:m=\"{MESSAGES}\" xmlns:t=\"{TYPES}\"><s:Body><m:GetItemResponse><m:ResponseMessages>\
         <m:GetItemResponseMessage ResponseClass=\"Success\"><m:ResponseCode>NoError</m:ResponseCode><m:Items><t:CalendarItem><t:ItemId Id=\"e-1\" ChangeKey=\"k\"/><t:Subject>First</t:Subject><t:Start>2026-10-14T09:00:00Z</t:Start><t:End>2026-10-14T10:00:00Z</t:End><t:CalendarItemType>Single</t:CalendarItemType></t:CalendarItem></m:Items></m:GetItemResponseMessage>\
         <m:GetItemResponseMessage ResponseClass=\"Success\"><m:ResponseCode>NoError</m:ResponseCode><m:Items><t:CalendarItem><t:ItemId Id=\"e-2\" ChangeKey=\"k\"/><t:Subject>Second</t:Subject><t:Start>2026-10-15T09:00:00Z</t:Start><t:End>2026-10-15T10:00:00Z</t:End><t:CalendarItemType>Single</t:CalendarItemType></t:CalendarItem></m:Items></m:GetItemResponseMessage>\
         </m:ResponseMessages></m:GetItemResponse></s:Body></s:Envelope>"
    );
    let reply = Reply::parse(two_rows.as_bytes()).unwrap();
    let got = GetCalendarItems::new(&["e-1".to_string()]).answer(&reply).unwrap();
    assert!(matches!(got[0], Got::Failed), "the calendar read fails a longer answer the same way: {got:?}");
    let reply = answer(
        "GetItem",
        "<m:Items><t:CalendarItem><t:ItemId Id=\"e-1\" ChangeKey=\"k\"/><t:Subject>First</t:Subject><t:Start>2026-10-14T09:00:00Z</t:Start><t:End>2026-10-14T10:00:00Z</t:End><t:CalendarItemType>Single</t:CalendarItemType></t:CalendarItem>\
         <t:CalendarItem><t:ItemId Id=\"e-2\" ChangeKey=\"k\"/><t:Subject>Second</t:Subject><t:Start>2026-10-15T09:00:00Z</t:Start><t:End>2026-10-15T10:00:00Z</t:End><t:CalendarItemType>Single</t:CalendarItemType></t:CalendarItem></m:Items>",
    );
    let got = GetCalendarItems::new(&["e-1".to_string()]).answer(&reply).unwrap();
    assert!(matches!(got[0], Got::Failed), "and a calendar row of two items says nothing: {got:?}");
}
