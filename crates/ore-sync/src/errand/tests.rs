//! Mail sent end to end: the outbox, the store and its disk on one side, a server in memory on the
//! other ([`World`]), and between them the errands, run in turn as the account's worker would. Whatever
//! fails on the way, and wherever Ore ends, a message goes once.

mod chance;
mod gmail;
mod outlook;
mod smtp;
mod wire;

use ore_core::{
    Account, AccountEdit, Changes, Draft, DraftId, Flags, MailboxRole, OutgoingAttachment, Prefill, Provider, Scope,
    fixture,
};
use ore_store::Database;

use super::*;
use crate::{Kept, Session, Syncing, run};

const ACCOUNT: AccountId = AccountId(1);
/// The Message-ID of the message in the Inbox, which what is sent answers.
const ANSWERED: &str = "noon@example.com";

/// What the person calls themselves once they no longer are "Me": no letter of it the same, and as long, so
/// that a message is no larger.
const RENAMED: &str = "Yo";

/// A week on: whatever moves by the clock has long done so.
const LATER: Timestamp = Timestamp::constant(1_796_600_000 + 7 * DAY, 0);

/// A day, in seconds.
const DAY: i64 = 86_400;

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_796_600_000 + second).unwrap()
}

/// A server in memory, which the account's mail goes through.
trait World {
    /// Whose mail it has, by which provider.
    fn provider(&self) -> (Provider, &str);

    /// The message answered comes to the Inbox.
    fn arrives(&mut self, source: &[u8], at: Timestamp);

    fn session(&self) -> Box<dyn Session>;

    fn transport(&self) -> Box<dyn Transport>;

    /// When it next does something of its own accord.
    fn moves(&self) -> Option<Timestamp> {
        None
    }

    /// It is `now`: it does what it would have by then.
    fn pass(&mut self, _now: Timestamp) {}

    /// Whether Ore was closed since last asked, as it was asking the server for something.
    fn closed_ore(&mut self) -> bool {
        false
    }

    /// It sent the message on once, keeps one copy of it, in Sent, and has nothing more of it.
    fn sent_once(&mut self, how: &str);
}

/// Where Ore ends as an errand is run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    /// Once the disk has the message as the errand is for, before the server is asked.
    Before,
    /// Once the server was asked, before what came of it is kept.
    After,
}

/// Ore, with an account of `world`'s.
struct Ore<W> {
    world: W,
    store: MailStore,
    /// The account's worker keeps one for as long as Ore is open.
    transport: Box<dyn Transport>,
    /// What was given to the disk to keep, in order.
    saved: Vec<Changes>,
    now: Timestamp,
    /// How many errands were run.
    errands: usize,
    /// The errand Ore ends at, by its number, and where.
    ends: Option<(usize, End)>,
    /// The errand the person calls themselves [`RENAMED`] in Settings before, by its number.
    renamed_at: Option<usize>,
}

impl<W: World> Ore<W> {
    /// Ore opened at 0, in step with `world`, which has a message in its Inbox.
    fn new(mut world: W) -> Self {
        world.pass(at(0));
        world.arrives(&crate::gmail::testing::message("Ploy <ploy@example.com>", "Noon?", ANSWERED), at(-100));
        let mut store = MailStore::new();
        let (provider, email) = world.provider();
        store.add_account(Account::new(ACCOUNT, provider, email, "Me"), Vec::new()).unwrap();
        let transport = world.transport();
        let saved = Vec::new();
        let mut ore = Self { world, store, transport, saved, now: at(0), errands: 0, ends: None, renamed_at: None };
        ore.sync();
        ore
    }

    /// Reads all the account has, as it stands now.
    fn sync(&mut self) {
        let mut session = self.world.session();
        let mut syncing = Syncing::new(ACCOUNT, self.now);
        let mut job = syncing.wake(&mut self.store, self.now);
        while let Some(next) = job {
            job = syncing.finished(&mut self.store, run(&mut *session, next), self.now).job;
        }
        self.save();
    }

    fn save(&mut self) {
        self.saved.push(self.store.take_changes());
    }

    /// Ore ends as it stands on its disk, and opens again.
    fn reopen(&mut self) {
        let mut disk = Database::in_memory().unwrap();
        self.saved.iter().for_each(|changes| disk.save(changes).unwrap());
        self.store = disk.load().unwrap();
        self.transport = self.world.transport();
    }

    /// Ore ends, what it kept past its first `saved` changes never having reached the disk, and opens again
    /// at `now`.
    fn reopen_as_of(&mut self, saved: usize, now: Timestamp) {
        self.saved.truncate(saved);
        self.now = now;
        self.world.pass(now);
        self.reopen();
    }

    /// Answers the message in the Inbox, with `files`, not held to be taken back.
    fn send(&mut self, files: Vec<OutgoingAttachment>) -> OutboxId {
        let id = self.store.queue(self.answer(files), fixture::stamp(self.now), self.now).unwrap();
        self.save();
        id
    }

    /// Answers the message in the Inbox, to go at `at`.
    fn schedule(&mut self, at: Timestamp) -> OutboxId {
        let id = self.store.schedule(self.answer(Vec::new()), fixture::stamp(self.now), at).unwrap();
        self.save();
        id
    }

    /// An answer to the message in the Inbox, with `files`.
    fn answer(&self, files: Vec<OutgoingAttachment>) -> Draft {
        let mut draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), self.store.account(ACCOUNT).unwrap());
        draft.to = "ploy@example.com".to_owned();
        draft.bcc = "nok@example.com".to_owned();
        draft.subject = "Re: Noon?".to_owned();
        draft.text = "Noon it is.\n.".to_owned();
        draft.in_reply_to = Some(ANSWERED.to_owned());
        draft.references = vec![ANSWERED.to_owned()];
        draft.files = files;
        draft
    }

    /// Runs what is due now, and what follows from it at once.
    fn work(&mut self) {
        loop {
            let due = self.store.ask_due(self.now);
            if due.is_empty() {
                return;
            }
            for id in due {
                while self.ask(id) == Upshot::Goes {}
            }
        }
    }

    /// Runs the errand of message `id`, once the disk has the message as it stands, and keeps what came of
    /// it: unless Ore ended there, and opened again.
    fn ask(&mut self, id: OutboxId) -> Upshot {
        if self.renamed_at == Some(self.errands + 1) {
            self.store.edit_account(ACCOUNT, AccountEdit::DisplayName(RENAMED.to_owned())).unwrap();
        }
        self.save();
        let Some(errand) = Errand::of(&self.store, id) else { return Upshot::Settled };
        self.errands += 1;
        let ends = |end| self.ends == Some((self.errands, end));
        if ends(End::Before) {
            self.reopen();
            return Upshot::Settled;
        }
        let ends_after = ends(End::After);
        let report = errand.map_or_else(|report| report, |errand| errand.run(&mut *self.transport));
        self.world.pass(self.now);
        if self.world.closed_ore() || ends_after {
            self.reopen();
            return Upshot::Settled;
        }
        let upshot = report.keep(&mut self.store, self.now);
        self.save();
        upshot
    }

    /// Lets time pass until something is due by the clock: whether anything is within the week.
    fn wait(&mut self) -> bool {
        let due = self.store.outbox_due().into_iter().chain(self.world.moves()).min();
        let Some(due) = due.filter(|due| *due < LATER) else { return false };
        self.now = self.now.max(due);
        self.world.pass(self.now);
        true
    }

    /// Does all that comes due, for as long as anything does.
    fn go_on(&mut self) {
        while self.wait() {
            self.work();
        }
    }

    fn phase(&self) -> Option<Phase> {
        self.store.outbox().next().map(|queued| queued.phase.clone())
    }

    fn shown_in(&self, role: MailboxRole) -> usize {
        let mailbox = self.store.mailbox_with_role(ACCOUNT, role).unwrap().id;
        self.store.messages_in(Scope::Mailbox(mailbox)).len()
    }

    /// The message answered is marked so, and what was sent went once: nothing of it is left to do,
    /// neither here nor on the server, and Sent has it once.
    fn went_once(&mut self, how: &str) {
        assert_eq!(self.phase(), None, "{how}");
        let answered = self.store.identified(ACCOUNT, ANSWERED).all(|message| message.flags.contains(Flags::ANSWERED));
        assert!(answered, "{how}");
        assert_eq!((self.store.sent_copies().count(), self.store.leftovers().count()), (0, 0), "{how}");
        assert_eq!(self.shown_in(MailboxRole::Sent), 1, "as it went: {how}");
        self.world.pass(LATER);
        self.world.sent_once(how);
        self.now = LATER;
        for _ in 0..2 {
            self.sync();
            assert_eq!((self.shown_in(MailboxRole::Sent), self.shown_in(MailboxRole::Drafts)), (1, 0), "synced: {how}");
        }
    }
}

/// A file no request carries.
fn large() -> OutgoingAttachment {
    let data = vec![b'a'; 3_200_000].into();
    OutgoingAttachment { name: "large.pdf".to_owned(), mime_type: "application/pdf".to_owned(), data }
}

/// Sends a message through what `opens`, Ore ending at each errand in turn, for as long as there are any:
/// what `went` makes of each.
fn ends_at_each_errand<W: World>(opens: impl Fn() -> Ore<W>, mut went: impl FnMut(Ore<W>, &str)) {
    for errand in 1.. {
        for end in [End::Before, End::After] {
            let mut ore = opens();
            ore.ends = Some((errand, end));
            ore.send(Vec::new());
            ore.go_on();
            let ended = ore.errands >= errand;
            went(ore, &format!("ended {end:?} errand {errand}"));
            if !ended {
                assert!(errand > 1, "it was ended at some");
                return;
            }
        }
    }
}

/// Sends a message through what `opens`, the person changing what they are called before each errand in
/// turn, for as long as there are any: what `went` makes of each.
fn renames_before_each_errand<W: World>(opens: impl Fn() -> Ore<W>, mut went: impl FnMut(Ore<W>, &str)) {
    for errand in 1.. {
        let mut ore = opens();
        ore.renamed_at = Some(errand);
        ore.send(Vec::new());
        ore.go_on();
        let renamed = ore.errands >= errand;
        went(ore, &format!("renamed before errand {errand}"));
        if !renamed {
            assert!(errand > 2, "it was tried more than once");
            return;
        }
    }
}
