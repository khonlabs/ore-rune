//! Mail handed over by SMTP, end to end: the outbox, the store and its disk on one side, an SMTP and
//! an IMAP server in memory on the other. Whatever a server answers, wherever a connection breaks and
//! wherever Ore ends, a message goes once, or waits for the person where no one can tell; and its copy
//! is in Sent once.

use ore_core::{Security, Server, Servers};

use super::*;
use crate::imap::ImapTransport;
use crate::imap::testing::{PASSWORD, TestServer, USERNAME, keeping};
use crate::in_step::{Fuse, flaky_dial};
use crate::smtp::testing::TestSmtp;

/// Ore, with an account of its own server's.
struct Ore {
    imap: TestServer,
    smtp: TestSmtp,
    /// Breaks the connections mail goes out over.
    fuse: Fuse,
    /// How long after it took a message the server files a copy in Sent itself, where it does.
    files_after: Option<i64>,
    /// When it is to file the one it took.
    files_at: Option<Timestamp>,
    store: MailStore,
    saved: Vec<Changes>,
    now: Timestamp,
    errands: usize,
    ends: Option<(usize, End)>,
}

impl Ore {
    fn new() -> Self {
        let server = |port| Server::new("mail.example.com", port, Security::Tls, USERNAME);
        let mut store = MailStore::new();
        let provider = Provider::Imap(Servers { imap: server(993), smtp: server(465) });
        store.add_account(Account::new(ACCOUNT, provider, USERNAME, "Me"), Vec::new()).unwrap();
        let mut ore = Self {
            imap: TestServer::new(),
            smtp: TestSmtp::new(PASSWORD),
            fuse: Fuse::default(),
            files_after: None,
            files_at: None,
            store,
            saved: Vec::new(),
            now: at(0),
            errands: 0,
            ends: None,
        };
        ore.sync();
        ore
    }

    fn sync(&mut self) {
        let mut session = self.imap.session();
        let mut syncing = Syncing::new(ACCOUNT, self.now);
        let mut job = syncing.wake(&mut self.store, self.now);
        while let Some(next) = job {
            job = syncing.finished(&mut self.store, run(&mut session, next), self.now).job;
        }
        self.saved.push(self.store.take_changes());
    }

    fn reopen(&mut self) {
        let mut disk = Database::in_memory().unwrap();
        self.saved.iter().for_each(|changes| disk.save(changes).unwrap());
        self.store = disk.load().unwrap();
    }

    fn send(&mut self) -> OutboxId {
        let mut draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), self.store.account(ACCOUNT).unwrap());
        draft.to = "ploy@example.com".to_owned();
        draft.bcc = "nok@example.com".to_owned();
        draft.subject = "Noon?".to_owned();
        draft.text = "At the usual place.\n.".to_owned();
        self.store.queue(draft, fixture::stamp(self.now), self.now).unwrap()
    }

    /// Runs what is due now.
    fn work(&mut self) {
        let mut due = self.store.send_due(self.now);
        due.extend(self.store.file_due(self.now));
        self.ask(due);
    }

    /// Runs the errands of messages `due`, until Ore ends, and opens again.
    fn ask(&mut self, due: Vec<OutboxId>) {
        self.saved.push(self.store.take_changes());
        for id in due {
            self.errands += 1;
            let ends = |end| self.ends == Some((self.errands, end));
            let (before, after) = (ends(End::Before), ends(End::After));
            let errand = Errand::of(&self.store, id).expect("something to ask").expect("it can go");
            let taken = self.smtp.taken().len();
            let report = (!before).then(|| {
                let submission = self.smtp.flaky_submission(keeping(Some(PASSWORD)), &self.fuse);
                errand.run(&mut ImapTransport::new(submission, flaky_dial(&self.imap, &self.fuse)))
            });
            if self.smtp.taken().len() > taken {
                self.files_at = self.files_after.map(|wait| self.now + jiff::SignedDuration::from_secs(wait));
            }
            let Some(report) = report.filter(|_| !after) else {
                return self.reopen();
            };
            report.keep(&mut self.store, self.now);
        }
        self.saved.push(self.store.take_changes());
    }

    /// Does all that comes due within two days, the server filing its own copy when it does.
    fn go_on(&mut self) {
        while let Some(due) = self.store.outbox_due().into_iter().chain(self.files_at).min().filter(|due| *due < LATER)
        {
            self.now = self.now.max(due);
            if self.files_at.take_if(|at| *at <= self.now).is_some() {
                let taken = self.smtp.taken().pop().expect("a message");
                self.imap.deliver("Sent", &String::from_utf8(taken.message).unwrap(), &["\\Seen"]);
            }
            self.work();
        }
    }

    fn phase(&self) -> Option<Phase> {
        self.store.outbox().next().map(|queued| queued.phase.clone())
    }

    /// What was sent went once, to everyone, and is in Sent once, here and on the server.
    fn went_once(&mut self, how: &str) {
        assert_eq!(self.phase(), None, "{how}");
        let taken = self.smtp.taken();
        assert_eq!(taken.len(), 1, "sent once: {how}");
        assert_eq!(taken[0].recipients, ["ploy@example.com", "nok@example.com"], "{how}");
        assert_eq!(self.store.sent_copies().count(), 0, "{how}");
        assert_eq!(self.imap.uids("Sent").len(), 1, "{how}");
        for _ in 0..2 {
            let sent = self.store.mailbox_with_role(ACCOUNT, MailboxRole::Sent).unwrap().id;
            assert_eq!(self.store.messages_in(Scope::Mailbox(sent)).len(), 1, "{how}");
            self.now = LATER;
            self.sync();
        }
    }

    /// [`went_once`](Self::went_once), or the person is asked, and the server has it once at most: they
    /// say it arrived.
    fn went_once_or_asks(&mut self, how: &str) {
        if let Some(phase) = self.phase() {
            assert!(matches!(phase, Phase::Unsent { maybe_sent: true, .. }), "{how}: {phase:?}");
            assert!(self.smtp.taken().len() <= 1, "{how}");
            if self.smtp.taken().is_empty() {
                return;
            }
            let id = self.store.outbox().next().unwrap().id;
            assert!(self.store.arrived(id).is_some());
            self.go_on();
        }
        self.went_once(how);
    }
}

#[test]
fn a_message_the_server_puts_off_goes_once_and_one_it_refuses_says_why() {
    for step in ["EHLO", "AUTH", "MAIL", "RCPT", "DATA", "."] {
        for (answer, passes) in [
            ("421 4.3.2 Shutting down", true),
            ("451-4.7.1 Greylisted,\r\n451 4.7.1 come back later", true),
            ("550 5.7.1 Not from here", false),
        ] {
            for times in [1, 3] {
                let how = format!("{answer} to {step}, {times} times");
                // What is said before the message is spoken of says nothing of it.
                let passes = passes || matches!(step, "EHLO" | "AUTH");
                let mut ore = Ore::new();
                (0..times).for_each(|_| ore.smtp.answer(step, answer));
                let id = ore.send();
                ore.go_on();
                assert_eq!(ore.phase().is_none(), passes, "{how}");
                while let Some(phase) = ore.phase() {
                    let Phase::Unsent { error, maybe_sent: false, .. } = phase else { panic!("{how}: {phase:?}") };
                    assert!(error.contains("Not from here"), "{how}: {error}");
                    assert_eq!(ore.smtp.taken(), [], "{how}");
                    assert!(ore.store.send_now(id, ore.now), "the person has it go again");
                    ore.ask(vec![id]);
                    ore.go_on();
                }
                ore.went_once(&how);
            }
        }
    }
}

#[test]
fn a_message_goes_once_wherever_the_connection_breaks() {
    for lost_first in [true, false] {
        for words in 1.. {
            let how = format!("broken at word {words}, lost on its way there: {lost_first}");
            let mut ore = Ore::new();
            ore.fuse = Fuse::set_to(words, lost_first);
            ore.send();
            ore.go_on();
            let broke = ore.fuse.has_burnt();
            ore.went_once_or_asks(&how);
            if !broke {
                assert!(words > 10, "every word of a message and its copy was tried");
                break;
            }
        }
    }
}

#[test]
fn a_message_goes_once_wherever_ore_ends() {
    for errand in 1..=2 {
        for end in [End::Before, End::After] {
            let mut ore = Ore::new();
            ore.ends = Some((errand, end));
            ore.send();
            ore.go_on();
            ore.went_once_or_asks(&format!("ended {end:?} errand {errand}"));
        }
    }
}

/// Zoho files what it sends in Sent itself, and so does Exchange, a moment after it took it.
#[test]
fn a_server_that_files_its_own_copy_has_no_second_one_from_ore() {
    for files_after in [0, 1, 5] {
        for syncs in [true, false] {
            let mut ore = Ore::new();
            ore.files_after = Some(files_after);
            ore.send();
            ore.work();
            if syncs {
                ore.sync();
            }
            ore.go_on();
            ore.went_once(&format!("its own after {files_after} s, synced: {syncs}"));
        }
    }
}
