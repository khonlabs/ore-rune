//! A great deal of mail, as years of it leave: for measuring what Ore takes to keep it, open it and
//! show it (`apps/desktop/src/app/scale.rs`). The same mail each time it is asked for.

use jiff::{SignedDuration, Timestamp};

use super::{DAY0, PERSONAL, PERSONAL_ARCHIVE, PERSONAL_INBOX, WORK, personal, work};
use crate::{
    Account, AccountId, Address, Attachment, Attachments, Category, ChangeSet, Flags, Header, MailStore, Mailbox,
    MailboxId, RemoteMailboxId, RemoteRef, SyncCursor, SyncScope,
};

/// How many messages come in one change set, as many as a server's page brings.
const PAGE: usize = 500;

/// How many conversations go on at once, for a new message to answer the last of one.
const UNDER_WAY: usize = 400;

const PEOPLE: [&str; 8] =
    ["Ploy Srisuk", "Mika Lindqvist", "Anan Thongdee", "สมชาย ใจดี", "Grace", "", "GitHub", "ธนาคาร"];
const WORDS: [&str; 16] = [
    "budget",
    "review",
    "ใบแจ้งหนี้",
    "launch",
    "notes",
    "ประชุม",
    "contract",
    "photos",
    "receipt",
    "design",
    "weekly",
    "ตารางงาน",
    "travel",
    "invoice",
    "update",
    "question",
];

/// The demo's two accounts, holding `count` messages between them as their servers brought it: a
/// conversation in three goes on over several messages, one message in ten is unread, one in twenty
/// flagged, and the newest third waits in the inboxes.
pub fn plenty(count: usize) -> MailStore {
    let mut store = MailStore::new();
    let mut dice = Dice(7);
    for (of, (account, mailboxes)) in [personal(), work()].into_iter().enumerate() {
        let id = account.id;
        let mailboxes = named_by_server(mailboxes);
        let remotes = Remotes::of(&account, &mailboxes);
        added(store.add_account(account, mailboxes));
        let share = count / 2 + if of == 0 { count % 2 } else { 0 };
        for (scope, headers) in remotes.pages(id, share, &mut dice) {
            let cursor = Some(SyncCursor::new(headers.len().to_string()));
            added(store.apply_changes(id, ChangeSet { upserts: headers, cursor, ..ChangeSet::new(scope) }));
        }
    }
    store
}

/// What `change` gave: the mail is consistent by construction, so no change is refused.
fn added<T>(change: Result<T, crate::StoreError>) -> T {
    change.unwrap_or_else(|err| panic!("the plentiful fixture is inconsistent: {err}"))
}

/// `mailboxes`, each known to its server by its own number.
fn named_by_server(mailboxes: Vec<Mailbox>) -> Vec<Mailbox> {
    let named = |mailbox: Mailbox| Mailbox { remote: Some(remote(mailbox.id)), ..mailbox };
    mailboxes.into_iter().map(named).collect()
}

fn remote(mailbox: MailboxId) -> RemoteMailboxId {
    RemoteMailboxId::new(mailbox.0.to_string())
}

/// Where an account's mail lies on its server.
struct Remotes {
    inbox: MailboxId,
    /// Where mail read and done with lies: a folder, or a label for some of it.
    done: MailboxId,
    /// Whether the account is read as one, its mailboxes being labels.
    labels: bool,
}

impl Remotes {
    fn of(account: &Account, mailboxes: &[Mailbox]) -> Self {
        let labels = account.id == WORK;
        debug_assert!(labels || account.id == PERSONAL);
        let inbox = if labels { super::WORK_INBOX } else { PERSONAL_INBOX };
        let done = if labels { super::DESIGN } else { PERSONAL_ARCHIVE };
        debug_assert!([inbox, done].iter().all(|id| mailboxes.iter().any(|mailbox| mailbox.id == *id)));
        Self { inbox, done, labels }
    }

    /// `count` messages in the pages the server gives them in, oldest first.
    fn pages(&self, account: AccountId, count: usize, dice: &mut Dice) -> Vec<(SyncScope, Vec<Header>)> {
        let mut under_way: Vec<Header> = Vec::new();
        let mut pages: Vec<(SyncScope, Vec<Header>)> = Vec::new();
        for nth in 0..count {
            let in_inbox = nth >= count - count / 3;
            let mailbox = if in_inbox { self.inbox } else { self.done };
            let received = DAY0 - SignedDuration::from_mins(((count - nth) * 11) as i64);
            let header = self.message(account, nth, mailbox, received, &under_way, dice);
            match under_way.len() {
                UNDER_WAY => under_way[dice.below(UNDER_WAY)] = header.clone(),
                _ => under_way.push(header.clone()),
            }
            let scope = if self.labels { SyncScope::Account } else { SyncScope::Mailbox(remote(mailbox)) };
            match pages.last_mut() {
                Some((last, page)) if *last == scope && page.len() < PAGE => page.push(header),
                _ => pages.push((scope, vec![header])),
            }
        }
        pages
    }

    fn message(
        &self,
        account: AccountId,
        nth: usize,
        mailbox: MailboxId,
        received: Timestamp,
        under_way: &[Header],
        dice: &mut Dice,
    ) -> Header {
        let answered = (dice.below(3) > 0).then(|| under_way.get(dice.below(UNDER_WAY))).flatten();
        let who = dice.below(900);
        let from = Address::new(PEOPLE[who % PEOPLE.len()], format!("person{who}@company{}.example", who % 90));
        let mut words = |count: usize| (0..count).map(|_| WORDS[dice.below(WORDS.len())]).collect::<Vec<_>>().join(" ");
        let subject = match answered {
            Some(answered) if answered.subject.starts_with("Re: ") => answered.subject.clone(),
            Some(answered) => format!("Re: {}", answered.subject),
            None => format!("{} {nth}", words(4)),
        };
        let preview = words(18);
        let id = format!("<{nth}.{}.CAF7xY2mQ@mail.company{}.example>", account.0, who % 90);
        let mut references = answered.map(|answered| answered.references.clone()).unwrap_or_default();
        references.extend(answered.and_then(|answered| answered.message_id.clone()));
        let thread_hint = self.labels.then(|| {
            answered.and_then(|answered| answered.thread_hint.clone()).unwrap_or_else(|| format!("{nth:016x}"))
        });
        let mut flags = Flags::empty().with(Flags::SEEN, dice.below(10) > 0);
        flags = flags.with(Flags::FLAGGED, dice.below(20) == 0);
        let files = (dice.below(6) == 0).then(|| Attachment {
            part: "2".to_owned(),
            name: format!("{}-{nth}.pdf", WORDS[dice.below(WORDS.len())]),
            mime_type: "application/pdf".to_owned(),
            size: 48_000,
            ..Attachment::default()
        });
        Header {
            reference: RemoteRef::new(format!("{account}-{nth:x}", account = account.0)),
            mailboxes: vec![remote(mailbox)],
            from,
            to: vec![Address::new("Nok Chaiyo", "nok@example.com")],
            cc: Vec::new(),
            bcc: Vec::new(),
            reply_to: Vec::new(),
            subject,
            preview,
            received,
            flags,
            in_reply_to: answered.and_then(|answered| answered.message_id.clone()),
            message_id: Some(id),
            original_message_id: None,
            references,
            thread_hint,
            size: Some(20_000),
            list_id: None,
            attachments: files.into_iter().collect::<Attachments>(),
            draft_id: None,
            version: None,
            revised: false,
            category: [Category::Primary, Category::Updates, Category::Promotions][dice.below(3)],
        }
    }
}

/// Numbers that look thrown, the same ones each run.
struct Dice(u64);

impl Dice {
    /// A number under `limit`.
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
}
