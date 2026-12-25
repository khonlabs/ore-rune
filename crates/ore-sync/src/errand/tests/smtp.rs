//! Mail handed over by SMTP, an SMTP and an IMAP server in memory: an account's own, which keeps no copy of
//! what it sends, and Gmail's, which does. Where no one can tell whether a message went, it waits for the
//! person.

use ore_core::{RemoteMailbox, Security, Server, Servers};

use super::chance::{Chancy, Dice, PLAYS, by_chance};
use super::*;
use crate::imap::testing::{PASSWORD, TestServer, USERNAME, keeping, mailbox};
use crate::imap::{GmailImapTransport, ImapTransport};
use crate::in_step::{Fuse, flaky_dial};
use crate::smtp::testing::{Taken, TestSmtp};

/// Whose servers they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Host {
    /// The account's own, whose Sent has what is filed there.
    Own,
    /// Gmail's, reached with an app password. It sends under a Message-ID of its own.
    Gmail,
}

/// An account's servers.
struct Servings {
    host: Host,
    imap: TestServer,
    smtp: TestSmtp,
    /// Breaks the connections mail goes out over.
    fuse: Fuse,
    /// How long after it took a message the server files a copy in Sent itself, where it does.
    files_after: Option<i64>,
    /// When it is to file the one it took, once it has one to file.
    files_at: Option<Timestamp>,
    /// How many of those it took it saw to.
    seen_to: usize,
}

impl Servings {
    fn of(host: Host) -> Self {
        let (imap, files_after) = match host {
            Host::Own => (TestServer::new(), None),
            Host::Gmail => (TestServer::gmail(), Some(0)),
        };
        let (smtp, fuse) = (TestSmtp::new(PASSWORD), Fuse::default());
        Self { host, imap, smtp, fuse, files_after, files_at: None, seen_to: 0 }
    }

    fn files(&self, taken: Taken) {
        let source = String::from_utf8(taken.message).unwrap();
        match self.host {
            Host::Own => self.imap.deliver("Sent", &source, &["\\Seen"]),
            Host::Gmail => {
                let own = "Message-ID: <CA1@mail.gmail.com>\r\nX-Google-Original-Message-ID: ";
                let source = source.replacen("Message-ID: ", own, 1);
                self.imap.deliver_labelled("[Gmail]/All Mail", &source, &["\\Seen"], &["\\Sent"])
            }
        };
    }
}

impl World for Servings {
    fn provider(&self) -> (Provider, &str) {
        let server = |port| Server::new("mail.example.com", port, Security::Tls, USERNAME);
        let servers = Servers { imap: server(993), smtp: server(465) };
        let provider = match self.host {
            Host::Own => Provider::Imap(servers),
            Host::Gmail => Provider::GmailImap(servers),
        };
        (provider, USERNAME)
    }

    fn arrives(&mut self, source: &[u8], _: Timestamp) {
        let source = std::str::from_utf8(source).unwrap();
        match self.host {
            Host::Own => self.imap.deliver("INBOX", source, &[]),
            Host::Gmail => self.imap.deliver_labelled("[Gmail]/All Mail", source, &[], &["\\Inbox"]),
        };
    }

    fn session(&self) -> Box<dyn Session> {
        match self.host {
            Host::Own => Box::new(self.imap.session()),
            Host::Gmail => Box::new(self.imap.gmail_session()),
        }
    }

    fn transport(&self) -> Box<dyn Transport> {
        let submission = self.smtp.flaky_submission(keeping(Some(PASSWORD)), &self.fuse);
        let dial = flaky_dial(&self.imap, &self.fuse);
        match self.host {
            Host::Own => Box::new(ImapTransport::new(submission, dial)),
            Host::Gmail => Box::new(GmailImapTransport::new(submission, dial)),
        }
    }

    fn moves(&self) -> Option<Timestamp> {
        self.files_at
    }

    fn pass(&mut self, now: Timestamp) {
        let taken = self.smtp.taken();
        if let Some(wait) = self.files_after.filter(|_| taken.len() > self.seen_to) {
            self.files_at = Some(now + jiff::SignedDuration::from_secs(wait));
        }
        self.seen_to = taken.len();
        if self.files_at.take_if(|at| *at <= now).is_some() {
            self.files(taken.last().cloned().expect("a message"));
        }
    }

    fn sent_once(&mut self, how: &str) {
        let taken = self.smtp.taken();
        assert_eq!(taken.len(), 1, "sent once: {how}");
        assert_eq!(taken[0].recipients, ["ploy@example.com", "nok@example.com"], "{how}");
        let sent = match self.host {
            Host::Own => self.imap.uids("Sent"),
            Host::Gmail => {
                let sent = |uid: &u32| self.imap.labels("[Gmail]/All Mail", *uid).contains(&"\\Sent".to_owned());
                self.imap.uids("[Gmail]/All Mail").into_iter().filter(sent).collect()
            }
        };
        assert_eq!(sent.len(), 1, "{how}");
    }
}

impl Ore<Servings> {
    /// [`went_once`](Self::went_once), or the person is asked, and the server has it once at most: they
    /// say it arrived.
    fn went_once_or_asks(&mut self, how: &str) {
        if let Some(phase) = self.phase() {
            assert!(matches!(phase, Phase::Unsent { maybe_sent: true, .. }), "{how}: {phase:?}");
            assert!(self.world.smtp.taken().len() <= 1, "{how}");
            if self.world.smtp.taken().is_empty() {
                return;
            }
            // Gmail's Sent has all it took.
            assert_eq!(self.world.host, Host::Own, "{how}");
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
            for (times, host) in [(1, Host::Own), (3, Host::Own), (1, Host::Gmail), (3, Host::Gmail)] {
                let how = format!("{answer} to {step}, {times} times, {host:?}");
                // What is said before the message is spoken of says nothing of it.
                let passes = passes || matches!(step, "EHLO" | "AUTH");
                let mut ore = Ore::new(Servings::of(host));
                (0..times).for_each(|_| ore.world.smtp.answer(step, answer));
                let id = ore.send(Vec::new());
                ore.go_on();
                assert_eq!(ore.phase().is_none(), passes, "{how}");
                while let Some(phase) = ore.phase() {
                    let Phase::Unsent { error, maybe_sent: false, .. } = phase else { panic!("{how}: {phase:?}") };
                    assert!(error.contains("Not from here"), "{how}: {error}");
                    assert_eq!(ore.world.smtp.taken(), [], "{how}");
                    assert!(ore.store.send_now(id, ore.now), "the person has it go again");
                    ore.go_on();
                }
                ore.went_once(&how);
            }
        }
    }
}

#[test]
fn a_message_goes_once_wherever_the_connection_breaks() {
    for host in [Host::Own, Host::Gmail] {
        for lost_first in [true, false] {
            for words in 1.. {
                let mut ore = Ore::new(Servings::of(host));
                ore.world.fuse.burn_after(words, lost_first);
                ore.send(Vec::new());
                ore.go_on();
                let broke = ore.world.fuse.has_burnt();
                ore.went_once_or_asks(&format!("{host:?} broke at word {words}, lost on its way there: {lost_first}"));
                if !broke {
                    assert!(words > 5, "every word of a message was tried");
                    break;
                }
            }
        }
    }
}

#[test]
fn a_message_goes_once_though_the_person_renames_themselves_between_its_tries() {
    for (host, unheard) in [(Host::Own, false), (Host::Gmail, false), (Host::Gmail, true)] {
        let opens = || {
            let ore = Ore::new(Servings::of(host));
            (0..2).for_each(|_| ore.world.smtp.answer("DATA", "451 4.3.0 Try again later"));
            if unheard {
                ore.world.smtp.hang_up_after_message();
            }
            ore
        };
        renames_before_each_errand(opens, |mut ore, how| ore.went_once(&format!("{how}, {host:?}, {unheard}")));
    }
}

#[test]
fn a_message_goes_once_wherever_ore_ends() {
    for host in [Host::Own, Host::Gmail] {
        ends_at_each_errand(|| Ore::new(Servings::of(host)), |mut ore, how| ore.went_once_or_asks(how));
    }
}

#[test]
fn a_message_gmail_took_unheard_is_found_in_its_sent_however_late_it_lists_it() {
    for files_after in [0, 30, 300] {
        for closes in [None, Some((1, End::After))] {
            let mut ore = Ore::new(Servings { files_after: Some(files_after), ..Servings::of(Host::Gmail) });
            ore.world.smtp.hang_up_after_message();
            ore.ends = closes;
            ore.send(Vec::new());
            ore.go_on();
            ore.went_once(&format!("listed after {files_after} s, closed: {closes:?}"));
        }
    }
}

#[test]
fn a_message_that_may_have_gone_waits_for_the_person_to_sign_in_and_is_found_once_they_do() {
    let mut ore = Ore::new(Servings::of(Host::Gmail));
    ore.world.smtp.hang_up_after_message();
    ore.world.imap.change_password("another");
    ore.send(Vec::new());
    ore.work();
    let mut asked = 0;
    while asked < 50 {
        assert!(ore.wait(), "it is asked after for as long as it takes: {:?}", ore.phase());
        for id in ore.store.ask_due(ore.now) {
            assert_eq!(ore.ask(id), Upshot::Barred, "for the person to be told");
            asked += 1;
        }
    }
    assert!(matches!(ore.phase(), Some(Phase::Settling { .. })), "{:?}", ore.phase());

    ore.world.imap.change_password(PASSWORD);
    ore.store.hurry_outbox(ACCOUNT, ore.now);
    ore.work();
    ore.went_once("found once the person signed in");
}

/// Not shown over IMAP, Gmail's Sent has a copy of what it sent all the same.
#[test]
fn a_message_through_gmail_goes_once_though_ore_isnt_shown_its_sent() {
    for lost in [false, true] {
        let world = Servings::of(Host::Gmail);
        world.imap.hide("[Gmail]/Sent Mail");
        let mut ore = Ore::new(world);
        assert_eq!(ore.store.mailbox_with_role(ACCOUNT, MailboxRole::Sent), None);
        if lost {
            ore.world.smtp.hang_up_after_message();
        }
        ore.send(Vec::new());
        let mut upshots = Vec::new();
        while ore.wait() {
            let due = ore.store.ask_due(ore.now);
            upshots.extend(due.into_iter().map(|id| ore.ask(id)));
        }
        assert_eq!((ore.phase(), upshots.last()), (None, Some(&Upshot::Settled)), "its answer lost: {lost}");
        ore.world.sent_once(&format!("its answer lost: {lost}"));
    }
}

#[test]
fn only_a_message_no_one_kept_a_copy_of_is_said_to_have_none() {
    let mut ore = Ore::new(Servings::of(Host::Own));
    let inbox = RemoteMailbox::new(mailbox("INBOX"), MailboxRole::Inbox, "INBOX");
    ore.store.replace_mailboxes(ACCOUNT, vec![inbox]).unwrap();
    let id = ore.send(Vec::new());
    assert_eq!(ore.store.ask_due(ore.now), [id]);
    assert_eq!(ore.ask(id), Upshot::Uncopied("Re: Noon?".to_owned()));
}

#[test]
fn a_message_that_may_have_gone_unkept_waits_until_sent_can_be_looked_in() {
    let mut ore = Ore::new(Servings::of(Host::Gmail));
    let id = ore.send(Vec::new());
    let saved = ore.saved.len();
    ore.work();
    assert_eq!(ore.store.queued(id), None, "it went");
    ore.world.imap.change_password("another");
    ore.reopen_as_of(saved, at(60));
    ore.work();
    assert!(matches!(ore.phase(), Some(Phase::Retrying { earlier: Earlier::Unsent, .. })), "{:?}", ore.phase());

    ore.world.imap.change_password(PASSWORD);
    ore.go_on();
    ore.went_once("found once Sent could be looked in");
}

#[test]
fn a_message_goes_though_its_server_never_lets_sent_be_looked_in() {
    let mut ore = Ore::new(Servings::of(Host::Own));
    ore.schedule(at(3_600));
    ore.reopen();
    ore.world.imap.break_mailbox("Sent");
    ore.go_on();
    assert_eq!((ore.phase(), ore.world.smtp.taken().len()), (None, 1));
}

/// Zoho files what it sends in Sent itself, and so does Exchange, a moment after it took it.
#[test]
fn a_server_that_files_its_own_copy_has_no_second_one_from_ore() {
    for files_after in [0, 1, 5] {
        for syncs in [true, false] {
            let mut ore = Ore::new(Servings { files_after: Some(files_after), ..Servings::of(Host::Own) });
            ore.send(Vec::new());
            ore.work();
            if syncs {
                ore.sync();
            }
            ore.go_on();
            ore.went_once(&format!("its own after {files_after} s, synced: {syncs}"));
        }
    }
}

/// Whether it went is asked of Sent on another server than takes it, which may be out of reach on its own.
#[test]
fn a_message_that_may_have_gone_goes_again_as_the_person_says_though_sent_is_out_of_reach() {
    let mut ore = Ore::new(Servings { files_after: None, ..Servings::of(Host::Gmail) });
    ore.world.smtp.hang_up_after_message();
    let id = ore.send(Vec::new());
    ore.go_on();
    assert!(matches!(ore.phase(), Some(Phase::Unsent { maybe_sent: true, .. })), "{:?}", ore.phase());

    ore.world.imap.turn_sign_ins_away("NO [UNAVAILABLE] Try later");
    assert!(ore.store.send_now(id, ore.now));
    ore.work();
    assert_eq!((ore.phase(), ore.world.smtp.taken().len()), (None, 2));
}

impl Chancy for Servings {
    fn leave_to_chance(&mut self, _: Dice) {}

    fn mishap(&mut self, dice: &mut Dice) {
        let command = dice.one_of(["EHLO", "AUTH", "MAIL", "RCPT", "DATA", "."]);
        match dice.below(6) {
            0 => self.fuse.burn_after(1 + dice.below(25), dice.falls(50)),
            1 => self.smtp.hang_up_after_message(),
            2 => self.smtp.answer(command, "451 4.7.1 later"),
            3 => self.smtp.answer(command, "550 5.7.1 no"),
            4 => self.imap.change_password("another"),
            _ => self.imap.change_password(PASSWORD),
        }
    }

    fn calm(&mut self) {
        self.imap.change_password(PASSWORD);
    }

    fn tells(&self) -> bool {
        self.files_after == Some(0)
    }

    fn times_sent(&self) -> usize {
        self.smtp.taken().len()
    }
}

#[test]
fn a_message_goes_whatever_happens_and_no_more_often_than_the_person_risked() {
    for (host, files_after) in
        [(Host::Own, None), (Host::Own, Some(0)), (Host::Gmail, Some(0)), (Host::Gmail, Some(300))]
    {
        by_chance(PLAYS / 4, |_| Ore::new(Servings { files_after, ..Servings::of(host) }));
    }
}
