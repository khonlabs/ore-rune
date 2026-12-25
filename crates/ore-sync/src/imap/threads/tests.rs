use std::collections::HashMap;

use ore_core::{ChangeSet, ServerError, SyncScope, ThreadSearch};

use crate::Session;
use crate::imap::testing::{Held, TestServer, mailbox, named, scope};
use crate::session::known;

/// A message from Ploy about the launch, known by `id`, answering `answers` and following on from
/// `references`.
fn mail(subject: &str, id: &str, answers: Option<&str>, references: &[&str]) -> String {
    let answering = answers.map(|to| format!("In-Reply-To: <{to}>\r\n")).unwrap_or_default();
    let following = if references.is_empty() {
        String::new()
    } else {
        let ids: Vec<String> = references.iter().map(|id| format!("<{id}>")).collect();
        format!("References: {}\r\n", ids.join(" "))
    };
    format!(
        "From: Ploy <ploy@example.com>\r\nTo: Me <me@example.com>\r\nSubject: {subject}\r\n\
         Date: Tue, 1 Jan 2030 09:00:00 +0000\r\nMessage-ID: <{id}>\r\n{answering}{following}\
         Content-Type: text/plain; charset=utf-8\r\n\r\nAbout the launch.\r\n"
    )
}

/// What the session is asked of the conversation that names `message_ids`, given what `held`
/// holds of each mailbox it names.
fn asking(session: &mut impl Session, message_ids: &[&str], held: &[(&str, &Held)]) -> ThreadSearch {
    let cursors: HashMap<SyncScope, _> =
        held.iter().filter_map(|(name, held)| Some((scope(name), held.state.progress.cursor.clone()?))).collect();
    let known = known(held.iter().flat_map(|(_, held)| held.state.known.iter().cloned()));
    ThreadSearch {
        hint: None,
        message_ids: message_ids.iter().map(|id| (*id).to_owned()).collect(),
        mailboxes: session.mailboxes().unwrap(),
        cursors,
        known,
    }
}

/// The subjects each change set lists, by the scope it is of.
fn listed(found: &[ChangeSet]) -> Vec<(SyncScope, Vec<String>)> {
    found
        .iter()
        .map(|changes| (changes.scope.clone(), changes.upserts.iter().map(|header| header.subject.clone()).collect()))
        .collect()
}

#[test]
fn the_rest_of_a_conversation_is_found_in_each_mailbox_but_trash_and_junk_listing_only_what_ore_lacks() {
    let server = TestServer::new();
    server.deliver("INBOX", &mail("Launch", "root@example.com", None, &[]), &[]);
    server.deliver(
        "Archive",
        &mail("Re: Launch", "answer@example.com", Some("root@example.com"), &["root@example.com"]),
        &[],
    );
    let thread = ["root@example.com", "answer@example.com"];
    server.deliver("Sent", &mail("Re: Re: Launch", "mine@example.com", Some("answer@example.com"), &thread), &[]);
    server.deliver("Trash", &mail("Re: Launch (thrown away)", "gone@example.com", None, &["root@example.com"]), &[]);
    server.deliver("INBOX", &mail("Lunch", "lunch@example.com", None, &[]), &[]);
    let mut session = server.session();
    let mut inbox = Held::default();
    inbox.sync_through(&mut session, &scope("INBOX"));

    let asked = asking(&mut session, &["root@example.com"], &[("INBOX", &inbox)]);
    let found = session.search_thread(&asked).unwrap();

    assert_eq!(
        listed(&found),
        vec![(scope("Sent"), vec!["Re: Re: Launch".to_owned()]), (scope("Archive"), vec!["Re: Launch".to_owned()]),],
        "the Inbox’s are held; Trash isn’t looked in; an answer to an answer names the start too"
    );
    assert!(found.iter().all(|changes| changes.cursor.is_none() && !changes.reset), "no mailbox moves on");
    assert_eq!(found[1].upserts[0].reference, named("Archive", server.validity("Archive"), 1));
}

#[test]
fn mail_that_only_holds_an_id_as_text_within_it_is_left_out() {
    let server = TestServer::new();
    server.deliver("Archive", &mail("Re: Launch", "answer@example.com", None, &["root@example.com"]), &[]);
    server.deliver("Archive", &mail("Another launch", "pre-root@example.com", None, &[]), &[]);
    let mut session = server.session();

    let asked = asking(&mut session, &["root@example.com"], &[]);
    let found = session.search_thread(&asked).unwrap();

    assert_eq!(listed(&found), vec![(scope("Archive"), vec!["Re: Launch".to_owned()])]);
}

#[test]
fn the_server_is_asked_for_the_first_id_and_the_latest_three_in_each_field() {
    let server = TestServer::new();
    let mut session = server.session();
    let ids = ["a@x", "b@x", "c@x", "d@x", "e@x"];
    let mut asked = asking(&mut session, &ids, &[]);
    asked.mailboxes.retain(|listed| listed.id == mailbox("INBOX"));
    server.take_commands();

    session.search_thread(&asked).unwrap();

    let searches: Vec<String> = server.take_commands().into_iter().filter(|c| c.starts_with("UID SEARCH")).collect();
    let [search] = &searches[..] else { panic!("one search: {searches:?}") };
    let asked: Vec<&str> = search.split("HEADER ").skip(1).map(|key| key.split(" OR").next().unwrap().trim()).collect();
    let expected: Vec<String> = ["a@x", "c@x", "d@x", "e@x"]
        .into_iter()
        .flat_map(|id| ["Message-ID", "In-Reply-To", "References"].map(|field| format!("{field} \"{id}\"")))
        .collect();
    assert_eq!(
        asked.join(","),
        format!("{} UNDELETED", expected.join(",")),
        "b@x, between, is named by what follows it"
    );
    let deepest = search.split("HEADER").map(|between| between.matches("OR ").count()).max();
    assert_eq!(deepest, Some(4), "a server may read only so many within one another");
}

#[test]
fn mail_sync_is_yet_to_read_is_left_to_it_and_a_renumbered_mailbox_until_sync_reads_it_anew() {
    let server = TestServer::new();
    server.deliver("INBOX", &mail("Launch", "root@example.com", None, &[]), &[]);
    server.deliver("Archive", &mail("Re: Launch", "answer@example.com", None, &["root@example.com"]), &[]);
    let mut session = server.session();
    let (mut inbox, mut archive) = (Held::default(), Held::default());
    inbox.sync_through(&mut session, &scope("INBOX"));
    archive.sync_through(&mut session, &scope("Archive"));
    server.deliver("INBOX", &mail("Re: Launch, later", "later@example.com", None, &["root@example.com"]), &[]);
    server.renumber("Archive");
    server.deliver("Sent", &mail("Re: Launch, mine", "mine@example.com", None, &["root@example.com"]), &[]);

    let held = [("INBOX", &inbox), ("Archive", &archive)];
    let asked = asking(&mut session, &["root@example.com"], &held);
    let found = session.search_thread(&asked).unwrap();

    assert_eq!(listed(&found), vec![(scope("Sent"), vec!["Re: Launch, mine".to_owned()])], "Sent was never read");
}

#[test]
fn a_conversation_naming_no_ids_asks_nothing() {
    let server = TestServer::new();
    let mut session = server.session();
    let asked = asking(&mut session, &[], &[]);
    let connections = server.connections();
    server.take_commands();

    assert_eq!(session.search_thread(&asked).unwrap(), Vec::new());
    assert_eq!(server.connections(), connections);
    assert!(server.take_commands().is_empty());
}

#[test]
fn a_mailbox_the_server_wont_open_is_passed_over_unless_it_wont_open_any() {
    let server = TestServer::new();
    server.deliver("INBOX", &mail("Re: Launch", "answer@example.com", None, &["root@example.com"]), &[]);
    let mut session = server.session();
    let mut asked = asking(&mut session, &["root@example.com"], &[]);
    asked.mailboxes.push(ore_core::RemoteMailbox::new(mailbox("Gone"), ore_core::MailboxRole::Custom, "Gone"));

    assert_eq!(listed(&session.search_thread(&asked).unwrap()), vec![(scope("INBOX"), vec!["Re: Launch".to_owned()])]);
    asked.mailboxes.retain(|listed| listed.id == mailbox("Gone"));
    assert!(matches!(session.search_thread(&asked), Err(ServerError::Refused(_))));
}
