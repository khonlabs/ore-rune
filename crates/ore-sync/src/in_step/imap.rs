//! IMAP servers as other devices see them: over a connection of their own, with words Ore's session
//! has no part in choosing.

mod drafts;

use std::collections::BTreeSet;
use std::fmt::Debug;
use std::io::{Read, Write};
use std::thread;
use std::time::Duration;

use ore_core::{MailboxRole, Provider, Secret, Security, Server, ServerError, Servers, Timestamp};
use ore_imap::{Client, Private, Store, UidSet, Wait};
use ore_mime::headers::Headers;
use ore_mime::message::HeaderSummary;

use super::flaky::{Flaky, Fuse};
use super::{Deed, Elsewhere, Held, ROLES, Standing, Weather, ends_in_step, name_of};
use crate::Session;
use crate::imap::testing::{Connection, PASSWORD, TestServer, USERNAME};
use crate::imap::{Dial, ImapSession, Way, sign_in};

/// What the name of the person's own folder ends in, each other time it is renamed.
const ANEW: &str = " anew";

/// A server connections are made to.
pub(super) trait Reach: Clone + Send + 'static {
    type Connection: Private + Wait + Send + 'static;

    fn connect(&self) -> Self::Connection;
    fn username(&self) -> &str;
    fn password(&self) -> &str;

    /// Numbers `mailbox` anew, as a server rebuilt does: whether this one can.
    fn renumbers(&self, mailbox: &str) -> bool;

    /// Another device says each of `commands`, which Ore never does, over a connection of its own.
    fn hears(&self, commands: &[String]) {
        let mut connection = self.connect();
        let sign_in = format!("LOGIN \"{}\" \"{}\"", self.username(), self.password());
        for command in [&sign_in].into_iter().chain(commands) {
            insists(|| say(&mut connection, command));
        }
    }
}

/// What `asks` gives once the server no longer refuses it. While a mailbox is replaced, one refuses for a
/// moment what names it: Dovecot to choose it, and Cyrus to delete a second of its name in one second.
fn insists<T, E: Debug>(mut asks: impl FnMut() -> Result<T, E>) -> T {
    for _ in 0..20 {
        if let Ok(given) = asks() {
            return given;
        }
        thread::sleep(Duration::from_millis(100));
    }
    asks().expect("the server does it")
}

/// Says `command` to the server at the other end of `connection`, or gives how it refused.
fn say(connection: &mut (impl Read + Write), command: &str) -> Result<(), String> {
    connection.write_all(format!("a {command}\r\n").as_bytes()).expect("it is sent");
    connection.flush().expect("it is sent");
    let (mut answer, mut some) = (Vec::new(), [0; 1024]);
    loop {
        let read = connection.read(&mut some).expect("an answer");
        assert!(read > 0, "it hung up on {command}");
        answer.extend_from_slice(&some[..read]);
        let said = String::from_utf8_lossy(&answer);
        if let Some(done) = said.lines().find(|line| line.starts_with("a ")).filter(|_| said.ends_with('\n')) {
            return if done.starts_with("a OK") { Ok(()) } else { Err(format!("{command}: {done}")) };
        }
    }
}

impl Reach for TestServer {
    type Connection = Connection;

    fn connect(&self) -> Connection {
        Self::connect(self)
    }

    fn username(&self) -> &str {
        USERNAME
    }

    fn password(&self) -> &str {
        PASSWORD
    }

    fn renumbers(&self, mailbox: &str) -> bool {
        self.renumber(mailbox);
        true
    }
}

/// What reaches a server over connections that may break.
struct FlakyDial<R> {
    server: R,
    fuse: Fuse,
    way: Way,
}

impl<R: Reach> Dial for FlakyDial<R> {
    type Connection = Flaky<R::Connection>;

    fn dial(&mut self) -> Result<Client<Self::Connection>, ServerError> {
        signed_in(&self.server, &self.fuse)
    }

    fn way(&self) -> &Way {
        &self.way
    }
}

/// What reaches `server` over connections that break as `fuse` says.
pub(crate) fn flaky_dial(server: &TestServer, fuse: &Fuse) -> impl Dial + use<> {
    FlakyDial { server: server.clone(), fuse: fuse.clone(), way: Way::default() }
}

/// A client signed in to `server`, over a connection that breaks as `fuse` says.
fn signed_in<R: Reach>(server: &R, fuse: &Fuse) -> Result<Client<Flaky<R::Connection>>, ServerError> {
    let greeted = Client::greet(Flaky::new(server.connect(), fuse));
    let client = greeted.map_err(|error| ServerError::Unavailable(error.to_string()))?;
    sign_in(client, server.username(), &Secret::new(server.password()))
}

/// An account on an IMAP server, as another device has it.
pub(super) struct ImapElsewhere<R: Reach> {
    server: R,
    device: Client<Flaky<R::Connection>>,
    /// Breaks the connections of Ore's sessions, and of no one else.
    fuse: Fuse,
    /// What each mailbox is called, by role, the person's own folder among them.
    names: Vec<(MailboxRole, String)>,
}

impl<R: Reach> ImapElsewhere<R> {
    /// The account on `server`, which has a mailbox for each role and one of the person's own.
    pub fn new(server: R) -> Self {
        let device = Self::another_device(&server);
        let fuse = Fuse::default();
        let mut session =
            ImapSession::new(FlakyDial { server: server.clone(), fuse: fuse.clone(), way: Way::default() });
        let names = ROLES.map(|role| (role, name_of(&mut session, role).to_string())).to_vec();
        Self { server, device, fuse, names }
    }

    /// The account on `server`, emptied of what it held, with `folder` for the person's own.
    pub fn emptied(server: R, folder: &str) -> Self {
        let mut device = Self::another_device(&server);
        let mut listed = device.list().expect("it lists its mailboxes");
        if !listed.iter().any(|mailbox| mailbox.name == folder.as_bytes()) {
            device.create(folder.as_bytes()).expect("it is made");
        }
        let renamed = format!("{folder}{ANEW}");
        if listed.extract_if(.., |mailbox| mailbox.name == renamed.as_bytes()).count() > 0 {
            server.hears(&[format!("DELETE \"{renamed}\"")]);
        }
        for mailbox in listed {
            device.select(&mailbox.name).expect("it is there");
            let uids = device.uid_search("ALL").expect("a search").uids;
            if !uids.is_empty() {
                device.uid_expunge(&UidSet::of(uids)).expect("an expunge");
            }
        }
        Self::new(server)
    }

    fn another_device(server: &R) -> Client<Flaky<R::Connection>> {
        signed_in(server, &Fuse::default()).expect("the server lets it in")
    }

    /// Chooses the mailbox called `mailbox`, and gives its UIDVALIDITY.
    fn choose(&mut self, mailbox: &str) -> u32 {
        insists(|| self.device.select(mailbox.as_bytes())).uid_validity
    }

    /// The UIDs in the mailbox called `mailbox`, chosen now, of the messages called `subject`.
    fn find(&mut self, mailbox: &str, subject: &str) -> Vec<u32> {
        self.choose(mailbox);
        self.read().into_iter().filter(|(_, held, ..)| held == subject).map(|(uid, ..)| uid).collect()
    }

    /// Every message of the mailbox chosen: its UID, its subject, and whether it is read and flagged.
    fn read(&mut self) -> Vec<(u32, String, bool, bool)> {
        let uids = self.device.uid_search("UNDELETED").expect("a search").uids;
        if uids.is_empty() {
            return Vec::new();
        }
        let items = "(UID FLAGS BODY.PEEK[HEADER.FIELDS (SUBJECT)])";
        let fetched = self.device.uid_fetch(&UidSet::of(uids), items, None).expect("a fetch");
        let mut read = Vec::new();
        for fetch in &fetched {
            let (Some(uid), Some(flags)) = (fetch.uid(), fetch.flags()) else { continue };
            let is = |flag: &str| flags.iter().any(|held| held.eq_ignore_ascii_case(flag));
            let (seen, flagged) = (is("\\Seen"), is("\\Flagged"));
            let header = fetch.items.iter().find_map(|item| match item {
                ore_imap::FetchItem::Body { data, .. } => data.clone(),
                _ => None,
            });
            let Some(header) = header else { continue };
            read.push((uid, HeaderSummary::new(&Headers::parse(&header)).subject, seen, flagged));
        }
        read
    }
}

impl<R: Reach> Elsewhere for ImapElsewhere<R> {
    fn provider(&self) -> Provider {
        let server = |port| Server::new("localhost", port, Security::Tls, self.server.username());
        Provider::Imap(Servers { imap: server(993), smtp: server(465) })
    }

    fn session(&self) -> Box<dyn Session> {
        let dial = FlakyDial { server: self.server.clone(), fuse: self.fuse.clone(), way: Way::default() };
        Box::new(ImapSession::new(dial))
    }

    fn deliver(&mut self, subject: &str, now: Timestamp) {
        let id = |subject: &str| format!("<{}@example.com>", subject.replace([' ', ':'], "-").to_lowercase());
        let answers = subject.strip_prefix("Re: ").map(|answered| format!("In-Reply-To: {}\r\n", id(answered)));
        let source = format!(
            "From: Ploy <ploy@example.com>\r\nTo: Me <me@example.com>, Ann <ann@example.com>\r\n\
             Subject: {subject}\r\nDate: {}\r\nMessage-ID: {}\r\n{}\r\nWhat it says.\r\n",
            now.strftime("%a, %-d %b %Y %H:%M:%S +0000"),
            id(subject),
            answers.unwrap_or_default(),
        );
        self.device.append(b"INBOX", &[], Some(now), source.as_bytes()).expect("it is taken in");
    }

    /// A message being moved on a server without MOVE is there twice for a while: one of the two filed
    /// elsewhere meanwhile, both would stay, so another device leaves it where it is.
    fn does(&mut self, deed: Deed, subject: &str) -> bool {
        let mut found = Vec::new();
        for (role, mailbox) in self.names.clone() {
            let uids = self.find(&mailbox, subject);
            found.extend(uids.into_iter().map(|uid| (role, mailbox.clone(), uid)));
        }
        let mut done = false;
        let is_twice = found.len() > 1;
        for (role, mailbox, uid) in found {
            if deed == Deed::Move(role) || is_twice && matches!(deed, Deed::Move(_)) {
                continue;
            }
            self.choose(&mailbox);
            let set = UidSet::of([uid]);
            let store = |on| if on { Store::Add } else { Store::Remove };
            match deed {
                Deed::Read(on) => self.device.uid_store(&set, store(on), &["\\Seen"]).expect("a store"),
                Deed::Flag(on) => self.device.uid_store(&set, store(on), &["\\Flagged"]).expect("a store"),
                Deed::Move(to) => {
                    let to = self.called(to).to_owned();
                    if self.device.offers("MOVE") {
                        self.device.uid_move(&set, to.as_bytes()).expect("a move");
                    } else {
                        self.device.uid_copy(&set, to.as_bytes(), &mut Vec::new()).expect("a copy");
                        self.device.uid_expunge(&set).expect("an expunge");
                    }
                }
                Deed::Delete => self.device.uid_expunge(&set).expect("an expunge"),
            }
            done = true;
        }
        done
    }

    fn called(&self, role: MailboxRole) -> &str {
        let (_, name) = self.names.iter().find(|(named, _)| *named == role).expect("one of each");
        name
    }

    fn renumbers(&mut self, role: MailboxRole) -> bool {
        let can = self.server.renumbers(self.called(role));
        // The mailbox it had chosen may be no more.
        self.device = Self::another_device(&self.server);
        can
    }

    fn replaces_folder(&mut self, kept: bool) {
        let (_, folder) = self.names.iter_mut().find(|(role, _)| *role == MailboxRole::Custom).expect("one of them");
        if kept {
            let was = folder.clone();
            *folder = was.strip_suffix(ANEW).map_or_else(|| format!("{was}{ANEW}"), str::to_owned);
            self.server.hears(&[format!("RENAME \"{was}\" \"{folder}\"")]);
        } else {
            self.server.hears(&[format!("DELETE \"{folder}\""), format!("CREATE \"{folder}\"")]);
        }
        self.device = Self::another_device(&self.server);
    }

    fn held(&mut self) -> Vec<Held> {
        let mut all = Vec::new();
        for (_, mailbox) in self.names.clone() {
            let validity = self.choose(&mailbox);
            let held = self.read().into_iter().map(|(uid, subject, seen, flagged)| {
                let standing = Standing { mailboxes: BTreeSet::from([mailbox.clone()]), seen, flagged };
                Held { subject, name: format!("{mailbox}:{validity}:{uid}"), standing }
            });
            all.extend(held);
        }
        all
    }

    fn breaks_after(&mut self, words: Option<usize>) {
        self.fuse.set(words);
    }
}

/// The server in memory, with a folder of the person's own.
fn in_memory(without: &[&str]) -> ImapElsewhere<TestServer> {
    let server = without.iter().fold(TestServer::new(), |server, capability| server.without(capability));
    server.add_mailbox("Projects", &[]);
    ImapElsewhere::new(server)
}

const FAIR: Weather = Weather { steps: 60, breaks: false, others: false, upheaval: false };
const STORMY: Weather = Weather { breaks: true, others: true, upheaval: true, ..FAIR };

#[test]
fn an_imap_account_only_the_person_changes_ends_in_step() {
    ends_in_step(200, FAIR, || in_memory(&[]));
}

#[test]
fn an_imap_account_other_devices_change_too_ends_in_step() {
    ends_in_step(200, Weather { others: true, ..FAIR }, || in_memory(&[]));
}

#[test]
fn an_imap_account_on_a_server_with_words_of_its_own_ends_in_step() {
    ends_in_step(100, Weather { others: true, ..FAIR }, || {
        let server = TestServer::new().speaking_freely();
        server.add_mailbox("Projects", &[]);
        ImapElsewhere::new(server)
    });
}

/// In every weather: what iCloud says differently it says of mail other devices delete, and after a
/// connection broke, as well.
#[test]
fn an_imap_account_on_icloud_ends_in_step() {
    ends_in_step(150, STORMY, || {
        let server = TestServer::icloud();
        server.add_mailbox("Projects", &[]);
        ImapElsewhere::new(server)
    });
}

#[test]
fn an_imap_account_on_a_server_that_takes_few_messages_at_a_time_ends_in_step() {
    ends_in_step(100, Weather { others: true, ..FAIR }, || {
        let server = TestServer::new().taking_at_a_time(2);
        server.add_mailbox("Projects", &[]);
        ImapElsewhere::new(server)
    });
}

#[test]
fn an_imap_account_whose_connections_break_ends_in_step() {
    ends_in_step(200, Weather { upheaval: false, ..STORMY }, || in_memory(&[]));
}

#[test]
fn an_imap_account_whose_mailboxes_are_numbered_anew_and_replaced_ends_in_step() {
    ends_in_step(300, STORMY, || in_memory(&[]));
}

#[test]
fn an_imap_account_on_a_server_that_offers_little_ends_in_step() {
    for without in [&["MOVE"][..], &["UIDPLUS"], &["CONDSTORE"], &["MOVE", "UIDPLUS", "CONDSTORE", "LITERAL+"]] {
        ends_in_step(75, STORMY, || in_memory(without));
    }
}
