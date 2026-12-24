//! A small, fixed set of mail for running Ore without an account: first launch, headless
//! snapshots and UI work. Two accounts, so every view that spans accounts has something to span:
//! a personal one filed in folders, and a work one with labels, as Gmail keeps mail.

mod plenty;

use jiff::Timestamp;

use std::sync::Arc;

use crate::{
    Account, AccountId, Address, Attachment, Body, Category, Enclosed, Enclosure, Flags, InlineImage, MailStore,
    Mailbox, MailboxId, MailboxRole, Message, NewMessage, Organization, OutgoingAttachment, Provider, Security, Server,
    Servers, Stamp, filename,
};

pub use plenty::plenty;

/// Servers for an IMAP account in tests and scenes, which no test connects to.
pub fn servers() -> Servers {
    Servers {
        imap: Server::new("imap.example.com", 993, Security::Tls, "me"),
        smtp: Server::new("smtp.example.com", 587, Security::StartTls, "me"),
    }
}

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
pub const WORK_IMPORTANT: MailboxId = MailboxId(29);

/// 2026-12-05 00:00 UTC.
pub const DAY0: Timestamp = Timestamp::constant(1_796_428_800, 0);
const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// The stamp of mail written at `date` in the fixtures: its unique number made of the date, so
/// each moment's is its own.
pub fn stamp(date: Timestamp) -> Stamp {
    Stamp { date, unique: u128::from(date.as_second().unsigned_abs()) }
}

/// A reply's quote of `said`, plain text alone, under `attribution`.
pub fn quote(attribution: &str, said: &str) -> Enclosure {
    Enclosure {
        kind: Enclosed::Quote,
        head: attribution.to_owned(),
        said: said.to_owned(),
        html: None,
        images: Vec::new(),
    }
}

/// A forward of `said`, plain text alone, under `block`.
pub fn forward(block: &str, said: &str) -> Enclosure {
    Enclosure { kind: Enclosed::Forward, ..quote(block, said) }
}

/// A picture for the person to write with: the one the demo's design conversation is about.
pub fn picture() -> OutgoingAttachment {
    OutgoingAttachment {
        name: READER.name.to_owned(),
        mime_type: READER.mime_type.to_owned(),
        data: Arc::from(READER.data),
    }
}

/// The person's answer to `answered`, mail of the work account, scheduled on Gmail's own page to go
/// at `at`: Gmail files it nowhere until it has gone.
pub fn scheduled(answered: &Message, at: Timestamp) -> NewMessage {
    let (name, email) = ME_WORK;
    NewMessage {
        account: WORK,
        from: Address::new(name, email).into(),
        to: [Address::clone(&answered.from)].into(),
        subject: answered.subject.clone(),
        preview: "Thank you, this looks right to me. Let’s go through it together then.".to_owned(),
        received: at,
        flags: Flags::SEEN,
        in_reply_to: answered.message_id.clone(),
        references: answered.message_id.iter().cloned().collect(),
        ..NewMessage::default()
    }
}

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
        let message = seed.message();
        let files: Vec<(String, &[u8])> = message
            .attachments
            .listed()
            .iter()
            .zip(seed.files)
            .map(|(file, seeded)| (file.part.clone(), seeded.data))
            .collect();
        let id = store.ingest(message)?;
        store.set_body(id, seed.content())?;
        for (part, data) in files {
            store.set_file(id, &part, Arc::from(data))?;
        }
    }
    Ok(store)
}

fn personal() -> (Account, Vec<Mailbox>) {
    let mut account = Account::new(
        PERSONAL,
        Provider::Icloud(Servers::icloud("nok", "nok@example.com")),
        "nok@example.com",
        "Nok Chaiyo",
    );
    account.nickname = "Personal".to_owned();
    // iCloud mail is all Primary's until the person sorts a sender: they sorted the newsletter.
    account.sorted = account.sorting("news@rust-weekly.example", Some(Category::Promotions));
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
        mailbox(WORK_IMPORTANT, MailboxRole::Important, "[Gmail]/Important"),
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
    /// Where replies go, when not to the sender.
    reply_to: &'static [(&'static str, &'static str)],
    subject: &'static str,
    body: &'static str,
    /// Seconds after [`DAY0`]; negative is earlier.
    at: i64,
    flags: Flags,
    message_id: &'static str,
    in_reply_to: Option<&'static str>,
    /// The provider's conversation id, as Gmail gives one.
    thread: Option<&'static str>,
    /// The body as HTML, when it has one; `body` is then what it says in plain words.
    html: Option<&'static str>,
    /// The pictures `html` shows from among the message's own parts.
    pictures: &'static [Picture],
    /// The attached files.
    files: &'static [File],
    /// The tab its server sorted it into.
    category: Category,
}

/// A file attached to a message.
struct File {
    /// As its sender wrote it.
    name: &'static str,
    mime_type: &'static str,
    data: &'static [u8],
}

impl File {
    const fn new(name: &'static str, mime_type: &'static str, data: &'static [u8]) -> Self {
        Self { name, mime_type, data }
    }
}

/// A picture an HTML body shows from among its message's parts.
struct Picture {
    /// Bare, as the HTML names it after `cid:`.
    content_id: &'static str,
    name: &'static str,
    mime_type: &'static str,
    data: &'static [u8],
}

impl Seed {
    const BASE: Seed = Seed {
        account: WORK,
        mailboxes: &[],
        from: ("", ""),
        to: &[],
        cc: &[],
        reply_to: &[],
        subject: "",
        body: "",
        at: 0,
        flags: Flags::SEEN,
        message_id: "",
        in_reply_to: None,
        thread: None,
        html: None,
        pictures: &[],
        files: &[],
        category: Category::Primary,
    };

    fn message(&self) -> NewMessage {
        let people = |list: &[(&str, &str)]| list.iter().map(|(name, email)| Address::new(*name, *email)).collect();
        NewMessage {
            account: self.account,
            mailboxes: self.mailboxes.to_vec(),
            from: Address::new(self.from.0, self.from.1).into(),
            to: people(self.to),
            cc: people(self.cc),
            reply_to: people(self.reply_to),
            subject: self.subject.to_owned(),
            preview: preview(self.body),
            received: DAY0 + jiff::SignedDuration::from_secs(self.at),
            flags: self.flags,
            message_id: Some(self.message_id.into()),
            in_reply_to: self.in_reply_to.map(Arc::from),
            references: self.in_reply_to.into_iter().map(Arc::from).collect(),
            thread_hint: self.thread.map(Arc::from),
            size: None,
            attachments: self.attachments().into(),
            category: self.category,
            ..NewMessage::default()
        }
    }

    /// The attached files, then the pictures the body shows, each a part after the body's.
    fn attachments(&self) -> Vec<Attachment> {
        let files = self.files.iter().map(|file| {
            let name = filename::sanitized(file.name).unwrap_or_else(|| panic!("{:?} is no name", file.name));
            Attachment {
                part: String::new(),
                sent_as: filename::sent_as(file.name, &name),
                name,
                mime_type: file.mime_type.to_owned(),
                size: file.data.len() as u64,
                content_id: None,
                inline: false,
            }
        });
        let pictures = self.pictures.iter().map(|picture| Attachment {
            part: String::new(),
            sent_as: None,
            name: picture.name.to_owned(),
            mime_type: picture.mime_type.to_owned(),
            size: picture.data.len() as u64,
            content_id: Some(picture.content_id.to_owned()),
            inline: true,
        });
        files
            .chain(pictures)
            .enumerate()
            .map(|(i, attachment)| Attachment { part: (i + 2).to_string(), ..attachment })
            .collect()
    }

    fn content(&self) -> Body {
        let pictures = self.pictures.iter().map(|picture| InlineImage {
            content_id: picture.content_id.to_owned(),
            mime_type: picture.mime_type.to_owned(),
            data: Arc::from(picture.data),
        });
        Body { html: self.html.map(str::to_owned), images: pictures.collect(), ..Body::text(self.body) }
    }
}

/// The body's text on one line, as a list row shows it under the subject.
fn preview(body: &str) -> String {
    body.split_whitespace().collect::<Vec<_>>().join(" ")
}

const UNREAD: Flags = Flags::empty();

/// The Reader page as Ploy drew it.
const READER: File = File::new("reader-round-2.png", "image/png", include_bytes!("fixture/files/reader-round-2.png"));

const SEEDS: &[Seed] = &[
    // Work: a conversation in Design, answered once and waiting on a second answer.
    Seed {
        mailboxes: &[WORK_INBOX, DESIGN, WORK_IMPORTANT],
        from: PLOY,
        to: &[ME_WORK],
        subject: "ร่างดีไซน์หน้า Reader รอบสอง",
        body: "สวัสดีค่ะ\n\nแนบร่างหน้า Reader รอบสองมาให้ดูค่ะ รอบนี้ปรับระยะหัวข้อกับเนื้อหาให้อยู่บน grid 8 pt ทั้งหมด และย้ายปุ่ม Archive ขึ้นไปไว้บน toolbar ตามที่คุยกันไว้\n\nพลอย",
        at: -DAY + 9 * HOUR + 20 * MINUTE,
        message_id: "reader-r2@ore.example",
        thread: Some("gm-reader"),
        files: &[READER],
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
        body: "เพิ่ม state ของ empty และ loading แล้วค่ะ ถ้าโอเคพรุ่งนี้จะเริ่มทำหน้า Composer ต่อเลย\n\n\
               • Empty: ยังไม่ได้เลือกข้อความ บอกว่ากล่องนี้มีกี่ข้อความ\n\
               • Loading: แสดง preview ไว้ก่อนจนเนื้อหาพร้อม\n\n\
               Reader: เสร็จแล้ว, วันนี้\nComposer: เริ่มพรุ่งนี้, 12 ธ.ค.\n\n\
               ไฟล์ทั้งหมดอยู่ในหน้า Reader รอบสองค่ะ\n\n\
               > สวยมากครับ ขอให้ลองเพิ่ม state ตอนยังโหลดเนื้อหาไม่เสร็จด้วยนะครับ\n\nพลอย",
        html: Some(READER_STATES_HTML),
        pictures: &[Picture {
            content_id: "reader-states@ore.example",
            name: "reader-states.svg",
            mime_type: "image/svg+xml",
            data: READER_STATES_SKETCH,
        }],
        at: 2 * HOUR + 41 * MINUTE,
        flags: UNREAD,
        message_id: "reader-r2-re2@ore.example",
        in_reply_to: Some("reader-r2-re1@ore.example"),
        thread: Some("gm-reader"),
        files: &[File::new("reader-states.png", "image/png", include_bytes!("fixture/files/reader-states.png"))],
        ..Seed::BASE
    },
    Seed {
        mailboxes: &[WORK_INBOX],
        from: ("Build Bot", "builds@ore.example"),
        category: Category::Updates,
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
        files: &[File::new("sync-notes.pdf", "application/pdf", include_bytes!("fixture/files/sync-notes.pdf"))],
        ..Seed::BASE
    },
    Seed {
        mailboxes: &[WORK_INBOX],
        from: ("Calendar", "calendar@ore.example"),
        category: Category::Updates,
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
        files: &[File::new(
            "migration-plan.pdf",
            "application/pdf",
            include_bytes!("fixture/files/migration-plan.pdf"),
        )],
        ..Seed::BASE
    },
    Seed {
        mailboxes: &[WORK_SENT],
        from: ME_WORK,
        to: &[MIKA],
        subject: "Sync notes",
        body: "Hi Mika,\n\nQuick notes from today. The sync engine now resumes from the last UID it saw, so a dropped connection costs seconds. Could you look at the retry timings when you have a moment?\n\nThanks,\nNok",
        at: -15 * DAY + 3 * HOUR,
        message_id: "sync-notes@ore.example",
        thread: Some("gm-sync-notes"),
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
        body: "Congratulations!\n\nYou have won a 7-night holiday. Claim your prize today at www.holidays.example \
               by sending your bank details.",
        html: Some(PRIZE_HTML),
        at: -6 * HOUR,
        flags: UNREAD,
        message_id: "prize@prizes.example",
        thread: Some("gm-prize"),
        // A page dressed as a PDF: its name reads "claim-formlmth.pdf" as sent.
        files: &[File::new(
            "claim-form\u{202E}fdp.html",
            "application/pdf",
            include_bytes!("fixture/files/claim-form.html"),
        )],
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
        category: Category::Updates,
        to: &[ME_PERSONAL],
        subject: "ใบแจ้งค่าบริการประจำเดือนพฤศจิกายน",
        body: "เรียนลูกค้า\n\nใบแจ้งค่าบริการประจำเดือนพฤศจิกายน 2569 พร้อมแล้ว ยอดชำระ 1,290.00 บาท ครบกำหนดวันที่ 15 ธันวาคม 2569\n\nขอบคุณที่ใช้บริการ",
        at: -2 * DAY + 3 * HOUR,
        flags: Flags::SEEN.union(Flags::FLAGGED),
        message_id: "bill-2611@example.net",
        files: &[File::new(
            "invoice-2569-11.pdf",
            "application/pdf",
            include_bytes!("fixture/files/invoice-2569-11.pdf"),
        )],
        ..Seed::BASE
    },
    Seed {
        account: PERSONAL,
        mailboxes: &[PERSONAL_INBOX],
        from: ("Rust Weekly", "news@rust-weekly.example"),
        category: Category::Promotions,
        to: &[ME_PERSONAL],
        reply_to: &[("Rust Weekly editors", "editors@rust-weekly.example")],
        subject: "This week in Rust: faster incremental builds",
        body: "Highlights: incremental builds got faster again, and two new crates for e-mail parsing landed.",
        html: Some(RUST_WEEKLY_HTML),
        at: -7 * HOUR,
        flags: UNREAD,
        message_id: "rw-49@rust-weekly.example",
        ..Seed::BASE
    },
    Seed {
        account: PERSONAL,
        mailboxes: &[RECEIPTS],
        from: ("Billing", "billing@example.net"),
        category: Category::Updates,
        to: &[ME_PERSONAL],
        subject: "ใบเสร็จรับเงินเดือนตุลาคม",
        body: "ได้รับชำระค่าบริการเดือนตุลาคม 2569 จำนวน 1,290.00 บาท เรียบร้อยแล้ว",
        at: -33 * DAY,
        message_id: "receipt-2610@example.net",
        files: &[File::new(
            "receipt-2569-10.pdf",
            "application/pdf",
            include_bytes!("fixture/files/receipt-2569-10.pdf"),
        )],
        ..Seed::BASE
    },
    Seed {
        account: PERSONAL,
        mailboxes: &[TRAVEL_JAPAN],
        from: ("Sky Air", "booking@skyair.example"),
        category: Category::Updates,
        to: &[ME_PERSONAL],
        subject: "Your booking to Osaka is confirmed",
        body: "Booking BKK–KIX on 3 April 2027 is confirmed. Seat 24A. Check in opens 24 hours before departure.",
        at: -12 * DAY,
        message_id: "booking-kix@skyair.example",
        files: &[File::new("e-ticket.pdf", "application/pdf", include_bytes!("fixture/files/e-ticket.pdf"))],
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
        category: Category::Promotions,
        to: &[ME_PERSONAL],
        subject: "Last chance: 11.11 sale ends tonight",
        body: "Everything 50% off until midnight.",
        at: -24 * DAY,
        message_id: "sale-1111@shop.example",
        ..Seed::BASE
    },
];

#[cfg(test)]
mod tests;

/// The HTML of Ploy's second answer on the Reader design: a little of everything a reader shows.
const READER_STATES_HTML: &str = r#"<html><body>
<p>เพิ่ม state ของ <b>empty</b> และ <b>loading</b> แล้วค่ะ ถ้าโอเคพรุ่งนี้จะเริ่มทำหน้า Composer ต่อเลย</p>
<ul>
<li><b>Empty</b>: ยังไม่ได้เลือกข้อความ บอกว่ากล่องนี้มีกี่ข้อความ</li>
<li><b>Loading</b>: แสดง preview ไว้ก่อนจนเนื้อหาพร้อม</li>
</ul>
<p><img src="cid:reader-states@ore.example" width="480" height="200" alt="ร่าง state ว่างและกำลังโหลดของหน้า Reader"></p>
<table width="100%">
<tr><th>หน้า</th><th>สถานะ</th><th>กำหนด</th></tr>
<tr><td>Reader</td><td>เสร็จแล้ว</td><td>วันนี้</td></tr>
<tr><td>Composer</td><td>เริ่มพรุ่งนี้</td><td>12 ธ.ค.</td></tr>
</table>
<p>ไฟล์ทั้งหมดอยู่ใน <a href="https://design.ore.example/reader/round-2">หน้า Reader รอบสอง</a>ค่ะ</p>
<blockquote><p>สวยมากครับ ขอให้ลองเพิ่ม state ตอนยังโหลดเนื้อหาไม่เสร็จด้วยนะครับ</p></blockquote>
<p>พลอย</p>
</body></html>"#;

/// The spam's HTML: a link that reads as one site and goes to another, and a picture on the web
/// that would tell the sender the message was opened.
const PRIZE_HTML: &str = r#"<h2>Congratulations!</h2>
<p>You have won a <b>7-night holiday</b>. Claim your prize today at
<a href="https://prize-claims.example/win?id=48213">www.holidays.example</a> by sending your bank details.</p>
<p><img src="http://track.prize-claims.example/open.gif?id=48213" width="600" height="240" alt="A beach resort"></p>"#;

/// The newsletter's HTML, designed as newsletters are: a sheet of classes, tables laying out a
/// centred card, figures side by side, circles drawn by their corners, a row set out by flex, a
/// table of data and a button that is a link. It reads in light and dark, as it says, with a dark
/// theme of its own whose classes outweigh the colours set inline.
const RUST_WEEKLY_HTML: &str = r##"<!DOCTYPE html>
<html><head>
<meta name="color-scheme" content="light dark">
<meta name="supported-color-schemes" content="light dark">
<style>
.card { background: #ffffff; border: 1px solid #dadce0; border-radius: 8px; }
.label { color: #5f6368; font-size: 13px; line-height: 20px; }
.figure { color: #202124; font-size: 28px; line-height: 36px; font-weight: bold; }
.up { color: #188038; font-size: 13px; line-height: 20px; }
h1 { margin: 0; color: #202124; font-size: 22px; line-height: 28px; }
@media (prefers-color-scheme: dark) {
  .canvas { background: #202124; }
  .card { background: #292a2d; border-color: #3c4043; }
  .label, .quiet { color: #9aa0a6 !important; }
  .figure, .ink, h1 { color: #e8eaed !important; }
  .up { color: #81c995; }
  .badge { background: #3d3424 !important; color: #fdd663 !important; }
  .rule { border-top-color: #3c4043 !important; }
}
</style></head>
<body style="margin:0">
<table class="canvas" width="100%" cellpadding="0" cellspacing="0" bgcolor="#f1f3f4"><tr><td align="center" style="padding:24px 12px">
<table width="560" cellpadding="0" cellspacing="0" style="max-width:560px">
<tr><td align="center" style="padding-bottom:16px">
<div style="width:40px; height:40px; border-radius:50%; background:#b7410e; color:#ffffff; font-size:18px; line-height:40px; font-weight:bold; text-align:center">R</div>
<p class="label" style="margin:8px 0 0">Rust Weekly &middot; Issue 49</p>
</td></tr>
<tr><td class="card" style="padding:24px">
<h1>Your month in crates</h1>
<p class="label" style="margin:8px 0 20px">What changed for the crates you follow, 1 to 30 November.</p>
<table width="100%" cellpadding="0" cellspacing="0"><tr>
<td width="33%" valign="top"><div class="label">Releases</div><div class="figure">14</div><div class="up">4 more than October</div></td>
<td width="33%" valign="top"><div class="label">Downloads</div><div class="figure">2.3M</div><div class="up">12% up</div></td>
<td width="34%" valign="top"><div class="label">Open issues</div><div class="figure">87</div><div class="label">9 closed</div></td>
</tr></table>
</td></tr>
<tr><td style="height:16px"></td></tr>
<tr><td class="card" style="padding:24px">
<div style="display:flex; align-items:center; gap:16px">
<div class="badge" style="width:48px; height:48px; border-radius:50%; background:#fef7e0; color:#b06000; font-size:22px; line-height:48px; font-weight:bold; text-align:center">1</div>
<div style="flex:1"><div class="label">Most downloaded this month</div><div class="ink" style="color:#202124; font-size:18px; line-height:24px; font-weight:bold">mail-parser 0.11</div></div>
</div>
<table class="rule" width="100%" cellpadding="8" cellspacing="0" style="margin-top:20px; border-top:1px solid #dadce0">
<tr><th align="left" class="label">Crate</th><th align="right" class="label">Downloads</th><th align="right" class="label">Change</th></tr>
<tr><td>mail-parser</td><td align="right">912K</td><td align="right" class="up">+18%</td></tr>
<tr><td>lettre</td><td align="right">640K</td><td align="right" class="up">+6%</td></tr>
<tr><td>imap-proto</td><td align="right">205K</td><td align="right" class="label">-2%</td></tr>
</table>
</td></tr>
<tr><td align="center" style="padding:24px 0">
<a href="https://rust-weekly.example/49" style="display:inline-block; padding:10px 24px; border-radius:20px; background:#b7410e; color:#ffffff; font-weight:bold; text-decoration:none">Read issue 49</a>
<p class="label" style="margin:16px 0 0">You get this because you follow crates on Rust Weekly. <a class="quiet" href="https://rust-weekly.example/settings" style="color:#5f6368">Settings</a></p>
</td></tr>
</table>
</td></tr></table>
</body></html>"##;

/// A sketch of the two states, empty and loading, side by side.
const READER_STATES_SKETCH: &[u8] =
    br##"<svg xmlns="http://www.w3.org/2000/svg" width="480" height="200" viewBox="0 0 480 200">
<rect width="480" height="200" rx="8" fill="#F4F4F5"/>
<rect x="16.5" y="16.5" width="215" height="167" rx="6" fill="#FFFFFF" stroke="#E4E4E7"/>
<circle cx="124" cy="82" r="20" fill="#E4E4E7"/>
<rect x="84" y="118" width="80" height="8" rx="4" fill="#D4D4D8"/>
<rect x="98" y="134" width="52" height="6" rx="3" fill="#E4E4E7"/>
<rect x="248.5" y="16.5" width="215" height="167" rx="6" fill="#FFFFFF" stroke="#E4E4E7"/>
<rect x="264" y="36" width="120" height="10" rx="5" fill="#D4D4D8"/>
<rect x="264" y="60" width="184" height="6" rx="3" fill="#E4E4E7"/>
<rect x="264" y="74" width="168" height="6" rx="3" fill="#E4E4E7"/>
<rect x="264" y="88" width="176" height="6" rx="3" fill="#E4E4E7"/>
<rect x="264" y="110" width="184" height="6" rx="3" fill="#E4E4E7"/>
<rect x="264" y="124" width="120" height="6" rx="3" fill="#E4E4E7"/>
</svg>"##;
