//! A small, fixed set of mail for running Ore without an account: first launch, headless
//! snapshots and UI work. Two accounts, so every view that spans accounts has something to span:
//! a personal one filed in folders, and a work one with labels, as Gmail keeps mail.

use jiff::Timestamp;

use crate::{
    Account, AccountId, Address, Attachment, Body, Flags, MailStore, Mailbox, MailboxId, MailboxRole, NewMessage,
    Organization, Provider,
};

pub const PERSONAL: AccountId = AccountId(1);
pub const WORK: AccountId = AccountId(2);

pub const PERSONAL_INBOX: MailboxId = MailboxId(10);
pub const PERSONAL_DRAFTS: MailboxId = MailboxId(11);
pub const PERSONAL_SENT: MailboxId = MailboxId(12);
pub const PERSONAL_ARCHIVE: MailboxId = MailboxId(13);
pub const PERSONAL_JUNK: MailboxId = MailboxId(14);
pub const PERSONAL_TRASH: MailboxId = MailboxId(15);
pub const RECEIPTS: MailboxId = MailboxId(16);
pub const TRAVEL: MailboxId = MailboxId(17);
pub const TRAVEL_JAPAN: MailboxId = MailboxId(18);

pub const WORK_INBOX: MailboxId = MailboxId(20);
pub const WORK_STARRED: MailboxId = MailboxId(21);
pub const WORK_DRAFTS: MailboxId = MailboxId(22);
pub const WORK_SENT: MailboxId = MailboxId(23);
pub const WORK_ALL_MAIL: MailboxId = MailboxId(24);
pub const WORK_SPAM: MailboxId = MailboxId(25);
pub const WORK_TRASH: MailboxId = MailboxId(26);
pub const DESIGN: MailboxId = MailboxId(27);
pub const RELEASE: MailboxId = MailboxId(28);

/// 2026-12-05 00:00 UTC.
pub const DAY0: Timestamp = Timestamp::constant(1_796_428_800, 0);
const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// The demo store. Its data is consistent by construction (the tests build it), so building it
/// cannot fail.
pub fn demo() -> MailStore {
    build().unwrap_or_else(|err| panic!("the demo fixture is inconsistent: {err}"))
}

fn build() -> Result<MailStore, crate::StoreError> {
    let mut store = MailStore::new();
    let (personal, personal_mailboxes) = personal();
    store.add_account(personal, personal_mailboxes)?;
    let (work, work_mailboxes) = work();
    store.add_account(work, work_mailboxes)?;
    for seed in SEEDS {
        let id = store.ingest(seed.message())?;
        store.set_body(id, Body::text(seed.body))?;
    }
    Ok(store)
}

fn personal() -> (Account, Vec<Mailbox>) {
    let mut account = Account::new(PERSONAL, Provider::Icloud, "nok@example.com", "Nok Chaiyo");
    account.nickname = "Personal".to_owned();
    let mailbox = |id, role, name| Mailbox::new(id, PERSONAL, role, name);
    let mailboxes = vec![
        mailbox(PERSONAL_INBOX, MailboxRole::Inbox, "INBOX"),
        mailbox(PERSONAL_DRAFTS, MailboxRole::Drafts, "Drafts"),
        mailbox(PERSONAL_SENT, MailboxRole::Sent, "Sent Messages"),
        mailbox(PERSONAL_ARCHIVE, MailboxRole::Archive, "Archive"),
        mailbox(PERSONAL_JUNK, MailboxRole::Junk, "Junk"),
        mailbox(PERSONAL_TRASH, MailboxRole::Trash, "Deleted Messages"),
        mailbox(RECEIPTS, MailboxRole::Custom, "Receipts"),
        mailbox(TRAVEL, MailboxRole::Custom, "Travel"),
        Mailbox::nested(TRAVEL_JAPAN, PERSONAL, vec!["Travel".to_owned(), "Japan 2027".to_owned()]),
    ];
    (account, mailboxes)
}

fn work() -> (Account, Vec<Mailbox>) {
    let mut account =
        Account::new(WORK, Provider::Gmail, "nok@ore.example", "Nok Chaiyo").with_organization(Organization::Labels);
    account.nickname = "Work".to_owned();
    account.signature = "Nok\nOre team".to_owned();
    let mailbox = |id, role, name| Mailbox::new(id, WORK, role, name);
    let mailboxes = vec![
        mailbox(WORK_INBOX, MailboxRole::Inbox, "INBOX"),
        mailbox(WORK_STARRED, MailboxRole::Flagged, "[Gmail]/Starred"),
        mailbox(WORK_DRAFTS, MailboxRole::Drafts, "[Gmail]/Drafts"),
        mailbox(WORK_SENT, MailboxRole::Sent, "[Gmail]/Sent Mail"),
        mailbox(WORK_ALL_MAIL, MailboxRole::AllMail, "[Gmail]/All Mail"),
        mailbox(WORK_SPAM, MailboxRole::Junk, "[Gmail]/Spam"),
        mailbox(WORK_TRASH, MailboxRole::Trash, "[Gmail]/Trash"),
        mailbox(DESIGN, MailboxRole::Custom, "Design"),
        Mailbox::nested(RELEASE, WORK, vec!["Ore".to_owned(), "Release".to_owned()]),
    ];
    (account, mailboxes)
}

const ME_PERSONAL: (&str, &str) = ("Nok Chaiyo", "nok@example.com");
const ME_WORK: (&str, &str) = ("Nok Chaiyo", "nok@ore.example");
const PLOY: (&str, &str) = ("Ploy Srisuk", "ploy@ore.example");
const MIKA: (&str, &str) = ("Mika Lindqvist", "mika@ore.example");
const ANAN: (&str, &str) = ("Anan Thongdee", "anan@example.org");

/// One message of the fixture, as plain data.
struct Seed {
    account: AccountId,
    mailboxes: &'static [MailboxId],
    from: (&'static str, &'static str),
    to: &'static [(&'static str, &'static str)],
    cc: &'static [(&'static str, &'static str)],
    subject: &'static str,
    body: &'static str,
    /// Seconds after [`DAY0`]; negative is earlier.
    at: i64,
    flags: Flags,
    message_id: &'static str,
    in_reply_to: Option<&'static str>,
    /// The provider's conversation id, as Gmail gives one.
    thread: Option<&'static str>,
    /// Name, MIME type and size of each attached file.
    files: &'static [(&'static str, &'static str, u64)],
}

impl Seed {
    const BASE: Seed = Seed {
        account: WORK,
        mailboxes: &[],
        from: ("", ""),
        to: &[],
        cc: &[],
        subject: "",
        body: "",
        at: 0,
        flags: Flags::SEEN,
        message_id: "",
        in_reply_to: None,
        thread: None,
        files: &[],
    };

    fn message(&self) -> NewMessage {
        let people = |list: &[(&str, &str)]| list.iter().map(|(name, email)| Address::new(*name, *email)).collect();
        NewMessage {
            account: self.account,
            mailboxes: self.mailboxes.to_vec(),
            from: Address::new(self.from.0, self.from.1),
            to: people(self.to),
            cc: people(self.cc),
            subject: self.subject.to_owned(),
            preview: preview(self.body),
            received: DAY0 + jiff::SignedDuration::from_secs(self.at),
            flags: self.flags,
            message_id: Some(self.message_id.to_owned()),
            in_reply_to: self.in_reply_to.map(str::to_owned),
            references: self.in_reply_to.map(|r| vec![r.to_owned()]).unwrap_or_default(),
            thread_hint: self.thread.map(str::to_owned),
            attachments: self
                .files
                .iter()
                .enumerate()
                .map(|(i, (name, mime_type, size))| Attachment {
                    part: (i + 2).to_string(),
                    name: (*name).to_owned(),
                    mime_type: (*mime_type).to_owned(),
                    size: *size,
                    content_id: None,
                    inline: false,
                })
                .collect(),
            ..NewMessage::default()
        }
    }
}

/// The body's text on one line, as a list row shows it under the subject.
fn preview(body: &str) -> String {
    body.split_whitespace().collect::<Vec<_>>().join(" ")
}

const UNREAD: Flags = Flags::empty();

const SEEDS: &[Seed] = &[
    // Work: a conversation in Design, answered once and waiting on a second answer.
    Seed {
        mailboxes: &[WORK_INBOX, DESIGN],
        from: PLOY,
        to: &[ME_WORK],
        subject: "ร่างดีไซน์หน้า Reader รอบสอง",
        body: "สวัสดีค่ะ\n\nแนบร่างหน้า Reader รอบสองมาให้ดูค่ะ รอบนี้ปรับระยะหัวข้อกับเนื้อหาให้อยู่บน grid 8 pt ทั้งหมด และย้ายปุ่ม Archive ขึ้นไปไว้บน toolbar ตามที่คุยกันไว้\n\nพลอย",
        at: -DAY + 9 * HOUR + 20 * MINUTE,
        message_id: "reader-r2@ore.example",
        thread: Some("gm-reader"),
        files: &[("reader-round-2.png", "image/png", 1_482_113)],
        ..Seed::BASE
    },
    Seed {
        mailboxes: &[WORK_SENT],
        from: ME_WORK,
        to: &[PLOY],
        subject: "Re: ร่างดีไซน์หน้า Reader รอบสอง",
        body: "สวยมากครับ ขอให้ลองเพิ่ม state ตอนยังโหลดเนื้อหาไม่เสร็จด้วยนะครับ\n\nNok",
        at: -DAY + 11 * HOUR,
        message_id: "reader-r2-re1@ore.example",
        in_reply_to: Some("reader-r2@ore.example"),
        thread: Some("gm-reader"),
        ..Seed::BASE
    },
    Seed {
        mailboxes: &[WORK_INBOX, DESIGN],
        from: PLOY,
        to: &[ME_WORK],
        subject: "Re: ร่างดีไซน์หน้า Reader รอบสอง",
        body: "เพิ่ม state ของ empty และ loading แล้วค่ะ ถ้าโอเคพรุ่งนี้จะเริ่มทำหน้า Composer ต่อเลย\n\nพลอย",
        at: 2 * HOUR + 41 * MINUTE,
        flags: UNREAD,
        message_id: "reader-r2-re2@ore.example",
        in_reply_to: Some("reader-r2-re1@ore.example"),
        thread: Some("gm-reader"),
        files: &[("reader-states.png", "image/png", 904_771)],
        ..Seed::BASE
    },
    Seed {
        mailboxes: &[WORK_INBOX],
        from: ("Build Bot", "builds@ore.example"),
        to: &[ME_WORK],
        subject: "Nightly build passed on all three platforms",
        body: "The nightly build of ore-desktop finished in 6m 12s.\n\nmacOS (arm64): passed\nWindows (x64): passed\nLinux (x64): passed\n\nNo new warnings.",
        at: HOUR + 15 * MINUTE,
        flags: UNREAD,
        message_id: "nightly-1205@ore.example",
        thread: Some("gm-nightly-1205"),
        ..Seed::BASE
    },
    Seed {
        mailboxes: &[WORK_INBOX, RELEASE],
        from: MIKA,
        to: &[ME_WORK],
        cc: &[PLOY],
        subject: "Notes from the sync",
        body: "Notes from today:\n\n1. Local-first stays the rule: the UI reads the store, never the network.\n2. Providers return raw RFC 5322; one MIME parser for all of them.\n3. Next week: IMAP idle and the outbox.\n\nMika",
        at: -3 * DAY + 7 * HOUR,
        message_id: "sync-notes@ore.example",
        thread: Some("gm-sync-notes"),
        files: &[("sync-notes.pdf", "application/pdf", 88_204)],
        ..Seed::BASE
    },
    Seed {
        mailboxes: &[WORK_INBOX],
        from: ("Calendar", "calendar@ore.example"),
        to: &[ME_WORK],
        subject: "Invitation: Design review, Tue 10:00",
        body: "You have been invited to Design review.\n\nTuesday, 10:00 to 11:00\nRoom 4B and online",
        at: -5 * DAY + 2 * HOUR,
        message_id: "invite-design-review@ore.example",
        thread: Some("gm-invite"),
        ..Seed::BASE
    },
    Seed {
        mailboxes: &[WORK_SENT, RELEASE],
        from: ME_WORK,
        to: &[MIKA, PLOY],
        subject: "Rune migration plan",
        body: "Attached is the plan for moving Ore to Rune: core first, then the three mail features, then providers.",
        at: -4 * DAY + 4 * HOUR,
        message_id: "migration-plan@ore.example",
        thread: Some("gm-plan"),
        files: &[("migration-plan.pdf", "application/pdf", 214_530)],
        ..Seed::BASE
    },
    Seed {
        mailboxes: &[DESIGN],
        from: PLOY,
        to: &[ME_WORK],
        subject: "สีของ signal กับ ink",
        body: "สรุปสีที่ใช้นะคะ\n\nink: #161616 (light) / #F2F2F2 (dark)\nsignal: #D2460F (light) / #E85A28 (dark)\n\nsignal ใช้เฉพาะ unread dot, flag และวันนี้ในปฏิทินเท่านั้น",
        at: -20 * DAY,
        flags: Flags::SEEN.union(Flags::FLAGGED),
        message_id: "colors@ore.example",
        thread: Some("gm-colors"),
        ..Seed::BASE
    },
    Seed {
        mailboxes: &[WORK_DRAFTS],
        from: ME_WORK,
        to: &[MIKA],
        subject: "Outbox design",
        body: "Mika, a first pass at the outbox: every send gets an id before it leaves, so a retry never sends twice.",
        at: -2 * HOUR,
        flags: Flags::SEEN.union(Flags::DRAFT),
        message_id: "outbox-draft@ore.example",
        thread: Some("gm-outbox"),
        ..Seed::BASE
    },
    Seed {
        mailboxes: &[WORK_SPAM],
        from: ("Prize Desk", "winner@prizes.example"),
        to: &[ME_WORK],
        subject: "You have won a holiday!",
        body: "Claim your prize today by sending your bank details.",
        at: -6 * HOUR,
        flags: UNREAD,
        message_id: "prize@prizes.example",
        thread: Some("gm-prize"),
        ..Seed::BASE
    },
    // Personal: folders, each message in one.
    Seed {
        account: PERSONAL,
        mailboxes: &[PERSONAL_INBOX],
        from: ANAN,
        to: &[ME_PERSONAL],
        subject: "Lunch on Friday?",
        body: "Hey!\n\nAre you free for lunch on Friday? There's a new khao soi place near the office that I've been wanting to try.\n\nAnan",
        at: -DAY + 5 * HOUR,
        message_id: "lunch@example.org",
        ..Seed::BASE
    },
    Seed {
        account: PERSONAL,
        mailboxes: &[PERSONAL_DRAFTS],
        from: ME_PERSONAL,
        to: &[ANAN],
        subject: "Re: Lunch on Friday?",
        body: "Friday works! 12:00?",
        at: -DAY + 6 * HOUR,
        flags: Flags::SEEN.union(Flags::DRAFT),
        message_id: "lunch-re@example.com",
        in_reply_to: Some("lunch@example.org"),
        ..Seed::BASE
    },
    Seed {
        account: PERSONAL,
        mailboxes: &[PERSONAL_INBOX],
        from: ("Billing", "billing@example.net"),
        to: &[ME_PERSONAL],
        subject: "ใบแจ้งค่าบริการประจำเดือนพฤศจิกายน",
        body: "เรียนลูกค้า\n\nใบแจ้งค่าบริการประจำเดือนพฤศจิกายน 2569 พร้อมแล้ว ยอดชำระ 1,290.00 บาท ครบกำหนดวันที่ 15 ธันวาคม 2569\n\nขอบคุณที่ใช้บริการ",
        at: -2 * DAY + 3 * HOUR,
        flags: Flags::SEEN.union(Flags::FLAGGED),
        message_id: "bill-2611@example.net",
        files: &[("invoice-2569-11.pdf", "application/pdf", 61_920)],
        ..Seed::BASE
    },
    Seed {
        account: PERSONAL,
        mailboxes: &[PERSONAL_INBOX],
        from: ("Rust Weekly", "news@rust-weekly.example"),
        to: &[ME_PERSONAL],
        subject: "This week in Rust: faster incremental builds",
        body: "Highlights: incremental builds got faster again, and two new crates for e-mail parsing landed.",
        at: -7 * HOUR,
        flags: UNREAD,
        message_id: "rw-49@rust-weekly.example",
        ..Seed::BASE
    },
    Seed {
        account: PERSONAL,
        mailboxes: &[RECEIPTS],
        from: ("Billing", "billing@example.net"),
        to: &[ME_PERSONAL],
        subject: "ใบเสร็จรับเงินเดือนตุลาคม",
        body: "ได้รับชำระค่าบริการเดือนตุลาคม 2569 จำนวน 1,290.00 บาท เรียบร้อยแล้ว",
        at: -33 * DAY,
        message_id: "receipt-2610@example.net",
        files: &[("receipt-2569-10.pdf", "application/pdf", 58_310)],
        ..Seed::BASE
    },
    Seed {
        account: PERSONAL,
        mailboxes: &[TRAVEL_JAPAN],
        from: ("Sky Air", "booking@skyair.example"),
        to: &[ME_PERSONAL],
        subject: "Your booking to Osaka is confirmed",
        body: "Booking BKK–KIX on 3 April 2027 is confirmed. Seat 24A. Check in opens 24 hours before departure.",
        at: -12 * DAY,
        message_id: "booking-kix@skyair.example",
        files: &[("e-ticket.pdf", "application/pdf", 120_044)],
        ..Seed::BASE
    },
    Seed {
        account: PERSONAL,
        mailboxes: &[PERSONAL_SENT],
        from: ME_PERSONAL,
        to: &[ANAN],
        subject: "Photos from the trip",
        body: "Here are the photos from Chiang Mai. The one at Doi Suthep came out best.",
        at: -9 * DAY,
        message_id: "photos@example.com",
        ..Seed::BASE
    },
    Seed {
        account: PERSONAL,
        mailboxes: &[PERSONAL_TRASH],
        from: ("Shop", "deals@shop.example"),
        to: &[ME_PERSONAL],
        subject: "Last chance: 11.11 sale ends tonight",
        body: "Everything 50% off until midnight.",
        at: -24 * DAY,
        message_id: "sale-1111@shop.example",
        ..Seed::BASE
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scope;

    #[test]
    fn the_demo_store_builds_with_every_seed() {
        let store = build().unwrap();
        assert_eq!(store.accounts().len(), 2);
        assert_eq!(store.messages_in(Scope::AllInboxes).len(), 8);
        assert_eq!(store.unread_count(Scope::AllInboxes), 3);
        assert_eq!(store.messages_in(Scope::Mailbox(WORK_STARRED)).len(), 1);
        assert_eq!(store.messages_in(Scope::Flagged).len(), 2);
        assert!(SEEDS.iter().all(|s| !s.message_id.is_empty() && !s.body.is_empty()));
    }

    #[test]
    fn replies_join_their_conversations() {
        let store = demo();
        let latest = store.messages_in(Scope::Mailbox(WORK_INBOX))[0];
        assert_eq!(store.conversation(latest).len(), 3);
        let draft = store.messages_in(Scope::Mailbox(PERSONAL_DRAFTS))[0];
        assert_eq!(store.conversation(draft).len(), 2);
    }
}
