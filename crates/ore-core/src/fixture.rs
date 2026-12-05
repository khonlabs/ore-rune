//! A small, fixed mailbox set for running Ore without an account: first launch, headless
//! snapshots and UI work. It goes away from the default launch once a real provider fills the
//! store; it stays for snapshots.

use jiff::Timestamp;

use crate::{Address, MailStore, Mailbox, MailboxId, MailboxRole, Message, MessageId};

pub const INBOX: MailboxId = MailboxId(1);
pub const DRAFTS: MailboxId = MailboxId(2);
pub const SENT: MailboxId = MailboxId(3);
pub const ARCHIVE: MailboxId = MailboxId(4);
pub const TRASH: MailboxId = MailboxId(5);

/// 2026-12-05 00:00 UTC.
const DAY0: i64 = 1_796_428_800;
const HOUR: i64 = 3_600;
const DAY: i64 = 24 * HOUR;

/// The demo store. Its data is consistent by construction (see the test below), so building it
/// cannot fail.
pub fn demo() -> MailStore {
    MailStore::new(mailboxes(), messages()).unwrap_or_else(|err| panic!("the demo fixture is inconsistent: {err}"))
}

fn mailboxes() -> Vec<Mailbox> {
    vec![
        Mailbox::new(INBOX, MailboxRole::Inbox, "Inbox"),
        Mailbox::new(DRAFTS, MailboxRole::Drafts, "Drafts"),
        Mailbox::new(SENT, MailboxRole::Sent, "Sent"),
        Mailbox::new(ARCHIVE, MailboxRole::Archive, "Archive"),
        Mailbox::new(TRASH, MailboxRole::Trash, "Trash"),
    ]
}

struct Seed {
    id: u64,
    mailbox: MailboxId,
    from: (&'static str, &'static str),
    subject: &'static str,
    body: &'static str,
    /// Seconds after [`DAY0`]; negative is earlier.
    at: i64,
    read: bool,
    flagged: bool,
}

const SEEDS: &[Seed] = &[
    Seed {
        id: 1,
        mailbox: INBOX,
        from: ("Ploy Srisuk", "ploy@example.com"),
        subject: "ร่างดีไซน์หน้า Reader รอบสอง",
        body: "สวัสดีค่ะ\n\nแนบร่างหน้า Reader รอบสองมาให้ดูค่ะ รอบนี้ปรับระยะหัวข้อกับเนื้อหาให้อยู่บน grid 8 pt ทั้งหมด และย้ายปุ่ม Archive ขึ้นไปไว้บน toolbar ตามที่คุยกันไว้\n\nถ้าโอเคแล้วพรุ่งนี้จะเริ่มทำ state ของ empty และ loading ต่อเลยค่ะ\n\nพลอย",
        at: 2 * HOUR + 41 * 60,
        read: false,
        flagged: false,
    },
    Seed {
        id: 2,
        mailbox: INBOX,
        from: ("Build Bot", "builds@example.dev"),
        subject: "Nightly build passed on all three platforms",
        body: "The nightly build of ore-desktop finished in 6m 12s.\n\nmacOS (arm64): passed\nWindows (x64): passed\nLinux (x64): passed\n\nNo new warnings.",
        at: HOUR + 15 * 60,
        read: false,
        flagged: false,
    },
    Seed {
        id: 3,
        mailbox: INBOX,
        from: ("Anan Thongdee", "anan@example.org"),
        subject: "Lunch on Friday?",
        body: "Hey!\n\nAre you free for lunch on Friday? There's a new khao soi place near the office that I've been wanting to try.\n\nAnan",
        at: -DAY + 5 * HOUR,
        read: true,
        flagged: false,
    },
    Seed {
        id: 4,
        mailbox: INBOX,
        from: ("Billing", "billing@example.net"),
        subject: "ใบแจ้งค่าบริการประจำเดือนพฤศจิกายน",
        body: "เรียนลูกค้า\n\nใบแจ้งค่าบริการประจำเดือนพฤศจิกายน 2569 พร้อมแล้ว ยอดชำระ 1,290.00 บาท ครบกำหนดวันที่ 15 ธันวาคม 2569\n\nขอบคุณที่ใช้บริการ",
        at: -2 * DAY + 3 * HOUR,
        read: true,
        flagged: true,
    },
    Seed {
        id: 5,
        mailbox: INBOX,
        from: ("Mika Lindqvist", "mika@example.com"),
        subject: "Notes from the sync",
        body: "Notes from today:\n\n1. Local-first stays the rule: the UI reads the store, never the network.\n2. Providers return raw RFC 5322; one MIME parser for all of them.\n3. Next week: IMAP idle and the outbox.\n\nMika",
        at: -3 * DAY + 7 * HOUR,
        read: true,
        flagged: false,
    },
    Seed {
        id: 6,
        mailbox: INBOX,
        from: ("", "calendar@example.com"),
        subject: "Invitation: Design review, Tue 10:00",
        body: "You have been invited to Design review.\n\nTuesday, 10:00 to 11:00\nRoom 4B and online",
        at: -5 * DAY + 2 * HOUR,
        read: true,
        flagged: false,
    },
    Seed {
        id: 7,
        mailbox: DRAFTS,
        from: ("Me", "me@example.com"),
        subject: "Re: Lunch on Friday?",
        body: "Friday works! 12:00?",
        at: -DAY + 6 * HOUR,
        read: true,
        flagged: false,
    },
    Seed {
        id: 8,
        mailbox: SENT,
        from: ("Me", "me@example.com"),
        subject: "Rune migration plan",
        body: "Attached is the plan for moving Ore to Rune: core first, then the three mail features, then providers.",
        at: -4 * DAY + 4 * HOUR,
        read: true,
        flagged: false,
    },
    Seed {
        id: 9,
        mailbox: ARCHIVE,
        from: ("Ploy Srisuk", "ploy@example.com"),
        subject: "สีของ signal กับ ink",
        body: "สรุปสีที่ใช้นะคะ\n\nink: #161616 (light) / #F2F2F2 (dark)\nsignal: #D2460F (light) / #E85A28 (dark)\n\nsignal ใช้เฉพาะ unread dot, flag และวันนี้ในปฏิทินเท่านั้น",
        at: -20 * DAY,
        read: true,
        flagged: false,
    },
];

fn messages() -> Vec<Message> {
    SEEDS
        .iter()
        .map(|s| Message {
            id: MessageId(s.id),
            mailbox: s.mailbox,
            from: Address::new(s.from.0, s.from.1),
            subject: s.subject.to_owned(),
            preview: preview(s.body),
            body: s.body.to_owned(),
            received: Timestamp::constant(DAY0 + s.at, 0),
            read: s.read,
            flagged: s.flagged,
        })
        .collect()
}

/// The body's text on one line, as a list row shows it under the subject.
fn preview(body: &str) -> String {
    body.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demo_store_builds_with_every_seed() {
        let store = demo();
        let total: usize = store.mailboxes().iter().map(|m| store.messages_in(m.id).len()).sum();
        assert_eq!(total, SEEDS.len());
        assert!(store.messages_in(TRASH).is_empty());
        assert_eq!(store.unread_count(INBOX), 2);
    }
}
