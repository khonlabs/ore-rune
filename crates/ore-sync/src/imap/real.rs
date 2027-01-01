//! Sessions with the real IMAP servers of `scripts/mail-servers.sh`: mailboxes and mail as awkward as
//! people and programs make them, read as they are.

pub(super) mod awkward;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use ore_core::server_search::SearchArea;
use ore_core::{Attachments, Flags, Header, MailboxRole, RemoteMailboxId, RemoteRef, Security, Server, SyncScope};
use ore_imap::{Client, Store, UidSet};
use ore_mime::message::ParsedMessage;
use ore_net::stream::Secure;

use super::names::Name;
use super::outline::flags;
use super::searching::tests::{asking, listed, search};
use super::testing::{Held, keeping, named, note, scope};
use super::{Dial, ImapServer, ImapSession, ImapWatch};
use crate::{Pace, Session, Timer, Unwatched, Watch, WatchHandle};

/// A server on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Real {
    Dovecot,
    Cyrus,
}

/// How long ago this was, by this computer's clock.
struct Since(Instant);

impl Since {
    #[expect(
        clippy::disallowed_methods,
        reason = "it waits on servers in real time, which Rune's clock isn't here for"
    )]
    fn now() -> Self {
        Self(Instant::now())
    }
}

impl Timer for Since {
    fn elapsed(&self) -> Duration {
        self.0.elapsed()
    }

    fn wait(&self, how_long: Duration) {
        thread::sleep(how_long);
    }
}

/// An account on one, that no other test uses now.
struct Account {
    on: Real,
    username: String,
}

impl Account {
    /// An account on `on`, with nothing in the mailboxes it has.
    fn new(on: Real) -> Self {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let made = MADE.fetch_add(1, Ordering::Relaxed);
        let username = match on {
            // It takes any name: one of this run's own has nothing.
            Real::Dovecot => format!("real-{}-{made}", std::process::id()),
            Real::Cyrus => format!("user{}", 99 - made % 19),
        };
        let account = Self { on, username };
        let mut device = account.device();
        for mailbox in device.list().expect("it lists its mailboxes") {
            let exists = device.select(&mailbox.name).expect("it is there").exists;
            if exists > 0 {
                let uids = device.uid_search("ALL").expect("a search").uids;
                device.uid_expunge(&UidSet::of(uids)).expect("an expunge");
            }
        }
        account
    }

    fn dial(&self) -> ImapServer {
        let port = match self.on {
            Real::Dovecot => 10_993,
            Real::Cyrus => 11_993,
        };
        ImapServer::new(Server::new("localhost", port, Security::Tls, &self.username), keeping(Some("secret")))
    }

    /// Another device, signed in.
    fn device(&self) -> Client<Secure> {
        self.dial().dial().expect("scripts/mail-servers.sh has started it")
    }

    fn session(&self) -> ImapSession<ImapServer> {
        ImapSession::new(self.dial())
    }

    /// The name of a mailbox made at the levels `levels` say, as it is written on the wire.
    fn named(&self, levels: &[&str]) -> String {
        match self.on {
            Real::Dovecot => levels.join("/"),
            Real::Cyrus => format!("INBOX.{}", levels.join(".")),
        }
    }
}

const BOTH: [Real; 2] = [Real::Dovecot, Real::Cyrus];

/// What the server says message `uid` of `mailbox` is, whole.
fn whole(device: &mut Client<Secure>, uid: u32) -> Vec<u8> {
    let fetched = device.uid_fetch(&UidSet::of([uid]), "(UID BODY.PEEK[])", None).expect("a fetch");
    fetched.into_iter().find_map(|fetch| fetch.into_body("")).expect("the message whole")
}

#[test]
#[ignore = "it needs the servers of scripts/mail-servers.sh"]
fn mailboxes_of_any_name_are_read() {
    for on in BOTH {
        let account = Account::new(on);
        let mut device = account.device();
        let mut made = Vec::new();
        for (wire, levels) in awkward::NAMES {
            let name = account.named(wire);
            // There since the run before, or a name the server won't have.
            let is_made = device.create(name.as_bytes()).is_ok();
            if is_made || device.select(name.as_bytes()).is_ok() {
                let source = format!("Subject: In {name}\r\n\r\nHello.\r\n");
                device.append(name.as_bytes(), &[], None, source.as_bytes()).expect("it is taken in");
                made.push((name, levels));
            }
        }
        assert!(made.len() >= 14, "{on:?} made {} of them", made.len());

        let mut session = account.session();
        let listed = session.mailboxes().expect("they are listed");
        for (name, levels) in made {
            let mailbox = listed.iter().find(|mailbox| mailbox.id.as_str() == name);
            let mailbox = mailbox.unwrap_or_else(|| panic!("{on:?} lists no {name}: {listed:?}"));
            assert_eq!(mailbox.role, MailboxRole::Custom, "{on:?}: {name}");
            assert_eq!(mailbox.path, *levels, "{on:?}: {name}");
            let mut held = Held::default();
            held.sync_through(&mut session, &SyncScope::Mailbox(mailbox.id.clone()));
            assert_eq!(held.subjects(), [format!("In {name}")], "{on:?}");
        }
    }
}

/// Whether a server can't say all of the message `what` that shows once it is read whole.
fn is_listed_with_less(on: Real, what: &str) -> bool {
    match what {
        // It says of the parts more than Ore goes down into: that there are files, not which.
        "parts forty deep" => true,
        // It says of a multipart whose parts nothing divides that it holds one with nothing in it.
        "a boundary that never comes" | "a multipart without a boundary" => true,
        // Cyrus keeps the start of so long a header.
        "a 2 MB header" => on == Real::Cyrus,
        _ => false,
    }
}

/// `header` without what is told from outside the message, or only about.
fn comparable(mut header: Header) -> Header {
    (header.size, header.mailboxes, header.flags) = (None, Vec::new(), Flags::empty());
    if let Attachments::Listed(files) = &mut header.attachments {
        files.iter_mut().for_each(|file| file.size = file.size.next_multiple_of(4));
    }
    header
}

#[test]
#[ignore = "it needs the servers of scripts/mail-servers.sh"]
fn mail_of_any_kind_is_listed_as_it_reads_whole() {
    for on in BOTH {
        let account = Account::new(on);
        let mut device = account.device();
        let mut taken = Vec::new();
        for (what, source) in awkward::mail() {
            // Cyrus refuses mail that breaks its rules (a NUL, a bare line feed), Dovecot only nothing at all.
            if let Ok(filed) = device.append(b"INBOX", &[], None, &source) {
                taken.push((what, filed.expect("it says where").uid));
            }
        }
        assert!(taken.len() >= 24, "{on:?} took {} of them", taken.len());
        let mut session = account.session();
        let inbox = RemoteMailboxId::new("INBOX");
        let mut held = Held::default();
        held.sync_through(&mut session, &SyncScope::Mailbox(inbox.clone()));
        assert_eq!(held.messages.len(), taken.len(), "{on:?}");

        let validity = device.select(b"INBOX").unwrap().uid_validity;
        for (what, uid) in taken {
            let reference = Name::new(&inbox, validity, uid).reference();
            let source = whole(&mut device, uid);
            assert_eq!(session.source(&reference).unwrap(), source, "{on:?}: {what}");
            let listed = held.messages[&reference].clone();
            assert_eq!(listed.size, Some(source.len() as u64), "{on:?}: {what}");
            let read = comparable(ParsedMessage::parse(&source).listed(reference, listed.received));
            let listed = comparable(listed);
            assert_eq!(listed != read, is_listed_with_less(on, what), "{on:?}: {what}:\n{listed:#?}\n{read:#?}");
        }
    }
}

#[test]
#[ignore = "it needs the servers of scripts/mail-servers.sh"]
fn what_a_person_searches_for_is_found_and_nothing_else() {
    let (electricity, water) = ("ค่าไฟ", "ค่าน้ำ");
    for on in BOTH {
        let account = Account::new(on);
        let mut device = account.device();
        for source in awkward::mail_to_find() {
            device.append(b"INBOX", &[], None, &source).expect("it is taken in");
        }
        let mut session = account.session();
        let mut found = |input: &str| -> Vec<String> {
            let asked = asking(&mut session, input, SearchArea::AllMail, &[], None, 25);
            let mut found: Vec<String> = search(&mut session, &asked).0.iter().flat_map(listed).collect();
            found.sort();
            found
        };
        assert_eq!(found("ค่า"), [water, electricity], "{on:?}: in a subject, whatever its charset");
        assert_eq!(found("ยอดชำระ"), [electricity], "{on:?}: in a body");
        assert_eq!(found("reservation"), ["Table"], "{on:?}: over the end of a line");
        assert_eq!(found("from:müller"), ["Table"], "{on:?}");
        assert_eq!(found("to:ann"), ["Files"], "{on:?}");
        assert_eq!(found("-ค่า"), ["Files", "Table"], "{on:?}");
        assert_eq!(found("subject:ค่าไฟ OR reservation"), ["Table", electricity], "{on:?}");
        assert_eq!(found("ploy has:attachment"), ["Files"], "{on:?}");
        assert_eq!(found("filename:budget"), ["Files"], "{on:?}");
        for word in ["scb", "google", "dkim"] {
            assert_eq!(found(word), [""; 0], "{on:?}: {word} is in every header alone");
        }
    }
}

/// Changes `account`'s Inbox and `other` from a device of its own, so many times.
fn storm(device: &mut Client<Secure>, other: &str, times: u32) {
    let mailboxes = ["INBOX", other];
    let mut random = 7_u32;
    let mut pick = |of: u32| {
        random = random.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (random >> 16) % of.max(1)
    };
    for n in 0..times {
        let here = pick(2) as usize;
        let (from, to) = (mailboxes[here], mailboxes[1 - here]);
        if pick(3) == 0 {
            let source = note(n);
            device.append(from.as_bytes(), &[], None, source.as_bytes()).expect("it is taken in");
            continue;
        }
        device.select(from.as_bytes()).expect("it is there");
        let uids = device.uid_search("ALL").expect("a search").uids;
        let Some(&uid) = uids.get(pick(uids.len() as u32) as usize) else { continue };
        let set = UidSet::of([uid]);
        match pick(5) {
            0 => device.uid_expunge(&set).expect("an expunge"),
            1 => drop(device.uid_move(&set, to.as_bytes()).expect("a move")),
            2 => device.uid_store(&set, Store::Remove, &["\\Seen"]).expect("a store"),
            3 => device.uid_store(&set, Store::Add, &["\\Flagged"]).expect("a store"),
            _ => device.uid_store(&set, Store::Add, &["\\Seen"]).expect("a store"),
        }
    }
}

#[test]
#[ignore = "it needs the servers of scripts/mail-servers.sh"]
fn a_mailbox_another_device_changes_while_it_is_read_ends_as_the_server_has_it() {
    for on in BOTH {
        let account = Account::new(on);
        let other = account.named(&["Archive"]);
        let mut device = account.device();
        for n in 0..60 {
            device.append(b"INBOX", &[], None, note(1_000 + n).as_bytes()).expect("it is taken in");
        }
        let mut session = account.session();
        let mut held = [("INBOX", Held::default()), (other.as_str(), Held::default())];
        let mut passes = 0;
        thread::scope(|threads| {
            let storm = threads.spawn(|| storm(&mut account.device(), &other, 1_500));
            // Two more once it is over: what changed in the last pass is read for sure in the next.
            let mut left = 2;
            while left > 0 {
                left -= u32::from(storm.is_finished());
                for (mailbox, held) in &mut held {
                    held.sync_through(&mut session, &scope(mailbox));
                }
                passes += 1;
            }
        });
        assert!(passes > 20, "{on:?}: it was read {passes} times meanwhile");
        for (mailbox, held) in held {
            let validity = device.select(mailbox.as_bytes()).expect("it is there").uid_validity;
            let uids = device.uid_search("ALL").expect("a search").uids;
            let fetched = device.uid_fetch(&UidSet::of(uids), "(UID FLAGS)", None).expect("a fetch");
            let there: BTreeMap<RemoteRef, Flags> = fetched
                .iter()
                .map(|fetch| (named(mailbox, validity, fetch.uid().unwrap()), flags(fetch.flags().unwrap())))
                .collect();
            let here: BTreeMap<RemoteRef, Flags> =
                held.messages.into_iter().map(|(reference, header)| (reference, header.flags)).collect();
            assert_eq!(here, there, "{on:?}: {mailbox}");
        }
    }
}

#[test]
#[ignore = "it needs the servers of scripts/mail-servers.sh"]
fn what_another_device_does_is_heard_of_as_it_does_it() {
    for on in BOTH {
        let account = Account::new(on);
        let archive = account.named(&["Archive"]);
        let mut device = account.device();
        let handle = WatchHandle::new(Pace::every(Duration::from_secs(1)));
        let (told, heard) = mpsc::channel();
        thread::scope(|threads| {
            let watch = threads.spawn(|| {
                let mut watch = ImapWatch::new(account.dial(), Arc::new(Since::now()));
                watch.watch(&handle, &mut |scope| told.send(scope).expect("someone hears it"))
            });
            // What a change is told of in, however often each of them.
            let tells = |mailboxes: &[&str]| {
                let mut left: BTreeSet<SyncScope> = mailboxes.iter().map(|mailbox| scope(mailbox)).collect();
                while !left.is_empty() {
                    let news = heard.recv_timeout(Duration::from_secs(10));
                    left.remove(&news.unwrap_or_else(|_| panic!("{on:?} said nothing of {left:?}")));
                }
                while heard.recv_timeout(Duration::from_secs(3)).is_ok() {}
            };
            tells(&["INBOX"]);
            let uid = device.append(b"INBOX", &[], None, note(1).as_bytes()).unwrap().expect("it says where").uid;
            tells(&["INBOX"]);
            device.select(b"INBOX").unwrap();
            device.uid_store(&UidSet::of([uid]), Store::Add, &["\\Seen"]).unwrap();
            tells(&["INBOX"]);
            device.uid_move(&UidSet::of([uid]), archive.as_bytes()).unwrap();
            tells(&["INBOX", &archive]);
            device.select(archive.as_bytes()).unwrap();
            device.uid_store(&UidSet::starting_at(1), Store::Add, &["\\Flagged"]).unwrap();
            tells(&[&archive]);
            handle.stop();
            assert_eq!(watch.join().expect("it ends"), Unwatched::Stopped, "{on:?}");
        });
    }
}
