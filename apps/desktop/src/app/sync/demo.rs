//! The demo provider: a mail server in Ore's memory for each demo account, holding sample mail as
//! a real server holds mail. Each message is built whole, as RFC 5322 source, and listed from that
//! source, so what the list shows of it is what it says once downloaded. Mail the account sends
//! goes through the same server, which keeps it in Sent and delivers what the account sends itself.
//! Like a real server's first page, its first read lists only the newest mail; the older mail comes
//! as the person scrolls to it. It sorts mail into the Inbox's tabs as Gmail does, each sample
//! into the category it names. The server forgets all that changed on it when Ore quits.
//!
//! Each demo account's calendars are kept beside its mail, by a calendar service of its own in Ore's
//! memory ([`calendar`]).

use jiff::{SignedDuration, Timestamp};
use ore_core::fixture::DAY0;
use ore_core::{
    Account, AccountId, Address, Category, Flags, Header, MailboxRole, OutgoingAttachment, OutgoingMessage, Provider,
    RemoteMailbox, RemoteMailboxId, RemoteRef, Stamp,
};
use ore_mime::builder::{self, Purpose};
use ore_mime::message::ParsedMessage;
use ore_sync::demo::DemoServer;

mod calendar;

pub(crate) use calendar::calendar;

/// The demo account `--demo` opens beside the fixture's two.
pub(crate) const ACCOUNT: AccountId = AccountId(3);

/// The demo account `--demo` opens, its mailboxes and mail still on its server.
pub(crate) fn account() -> Account {
    let mut account = Account::new(ACCOUNT, Provider::Demo, "nok@demo.example", "Nok Chaiyo");
    account.nickname = "Demo".to_owned();
    account
}

/// The sprint review Ploy invites the account to by mail ("Invitation: Sprint review"), by the UID
/// its calendar file gives: the account's own calendar holds a copy, not answered yet, for the
/// invitation's card to answer.
pub(crate) const SPRINT_REVIEW: &str = "sprint-review@ore.example";

/// When the sprint review starts, as its calendar file says: 14:00 in Bangkok on Thursday 10
/// December 2026. It takes an hour.
pub(crate) const SPRINT_REVIEW_AT: Timestamp = Timestamp::constant(1_796_886_000, 0);

/// How many of the newest samples the server's first read lists: the older ones wait to be read
/// back, as a real server's older mail does.
const FIRST_READ: usize = 12;

/// A server for `owner`, its sample mail sent to and from it.
pub(crate) fn server(owner: &Account) -> DemoServer {
    let server = DemoServer::new(mailboxes()).receiving_at(owner.email.clone()).window(FIRST_READ);
    let me = Address::new(owner.display_name.clone(), owner.email.clone());
    // Each message built so far, by its sample's key: its Message-ID and the thread it continues.
    let mut built: Vec<(&str, String, Vec<String>)> = Vec::with_capacity(SAMPLES.len());
    for (n, sample) in (0u32..).zip(SAMPLES) {
        let answered = sample.answers.and_then(|key| built.iter().find(|(built, ..)| *built == key));
        let (in_reply_to, references) = match answered {
            // An answer continues the conversation its message continued, and names that message last.
            Some((_, id, earlier)) => (Some(id.clone()), earlier.iter().chain([id]).cloned().collect()),
            None => (None, Vec::new()),
        };
        let message = OutgoingMessage {
            draft: None,
            from: sample.from.address(&me),
            to: sample.to.iter().map(|who| who.address(&me)).collect(),
            cc: sample.cc.iter().map(|who| who.address(&me)).collect(),
            bcc: Vec::new(),
            reply_to: Vec::new(),
            subject: sample.subject.to_owned(),
            text: sample.text.to_owned(),
            formatting: ore_core::Formatting::default(),
            pictures: Vec::new(),
            html: sample.html.map(str::to_owned),
            enclosure: None,
            in_reply_to,
            references: references.clone(),
            attachments: sample.files.iter().map(SampleFile::attachment).collect(),
        };
        let received = DAY0 + SignedDuration::from_mins(sample.at);
        let whole =
            builder::build(&message, Purpose::Transmission, Stamp { date: received, unique: STAMP + u128::from(n) });
        let source = whole.bytes();
        let listed = ParsedMessage::parse(&source).listed(RemoteRef::new(format!("demo-{n}")), received);
        let header = Header {
            mailboxes: vec![RemoteMailboxId::new(sample.mailbox)],
            flags: sample.flags,
            category: sample.category,
            ..listed
        };
        server.put_whole(header, source);
        built.push((sample.key, whole.message_id, references));
    }
    server
}

/// What makes each sample's Message-ID and MIME boundaries its own, counting up from here.
const STAMP: u128 = 0xde40_0000;

fn mailboxes() -> Vec<RemoteMailbox> {
    let folder = |name: &str, role| RemoteMailbox::new(RemoteMailboxId::new(name), role, name);
    vec![
        folder(INBOX, MailboxRole::Inbox),
        folder("Drafts", MailboxRole::Drafts),
        folder(SENT, MailboxRole::Sent),
        folder(ARCHIVE, MailboxRole::Archive),
        folder(JUNK, MailboxRole::Junk),
        folder(TRASH, MailboxRole::Trash),
        folder(PROJECTS, MailboxRole::Custom),
        RemoteMailbox::nested(RemoteMailboxId::new(PROJECTS_ORE), vec![PROJECTS.to_owned(), "Ore".to_owned()]),
    ]
}

const INBOX: &str = "INBOX";
const SENT: &str = "Sent";
const ARCHIVE: &str = "Archive";
const JUNK: &str = "Junk";
const TRASH: &str = "Trash";
const PROJECTS: &str = "Projects";
const PROJECTS_ORE: &str = "Projects/Ore";

/// Someone mail goes from or to.
#[derive(Clone, Copy)]
enum Who {
    /// The account's owner.
    Me,
    Them(&'static str, &'static str),
}

impl Who {
    fn address(self, me: &Address) -> Address {
        match self {
            Self::Me => me.clone(),
            Self::Them(name, email) => Address::new(name, email),
        }
    }
}

const PLOY: Who = Who::Them("Ploy Srisuk", "ploy@ore.example");
const MIKA: Who = Who::Them("Mika Lindqvist", "mika@ore.example");
const ANAN: Who = Who::Them("Anan Thongdee", "anan@example.org");

/// One message on the server, as plain data.
struct Sample {
    /// How a later sample names it, to answer it.
    key: &'static str,
    /// The server's name for the mailbox it is filed in.
    mailbox: &'static str,
    from: Who,
    to: &'static [Who],
    cc: &'static [Who],
    subject: &'static str,
    /// What it says, lines broken by LF.
    text: &'static str,
    /// The same as HTML, when it has a page.
    html: Option<&'static str>,
    /// Minutes after [`DAY0`] it came; negative is earlier.
    at: i64,
    flags: Flags,
    /// The key of the sample it answers.
    answers: Option<&'static str>,
    files: &'static [SampleFile],
    /// The tab of the Inbox the server sorts it into.
    category: Category,
}

/// A file attached to a sample.
struct SampleFile {
    name: &'static str,
    mime_type: &'static str,
    data: &'static str,
}

impl SampleFile {
    fn attachment(&self) -> OutgoingAttachment {
        OutgoingAttachment {
            name: self.name.to_owned(),
            mime_type: self.mime_type.to_owned(),
            data: self.data.as_bytes().into(),
        }
    }
}

const MINUTE: i64 = 1;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// What each sample is unless it says otherwise: in the Inbox, to the owner, unread, answering
/// nothing, with no page or files, in Primary. Each says who it is from.
const MAIL: Sample = Sample {
    key: "",
    mailbox: INBOX,
    from: Who::Me,
    to: &[Who::Me],
    cc: &[],
    subject: "",
    text: "",
    html: None,
    at: 0,
    flags: Flags::empty(),
    answers: None,
    files: &[],
    category: Category::Primary,
};

/// The sample mail, oldest first.
const SAMPLES: &[Sample] = &[
    Sample {
        key: "aboard",
        mailbox: ARCHIVE,
        from: PLOY,
        subject: "Welcome aboard!",
        text: "So glad you’re joining us. Your desk is the one by the window, and the coffee machine is \
               yours to look after now.\n\nPloy",
        at: -40 * DAY,
        flags: Flags::SEEN,
        ..MAIL
    },
    Sample {
        key: "ticket",
        mailbox: ARCHIVE,
        from: Who::Them("RustConf Asia", "tickets@conf.example"),
        category: Category::Updates,
        subject: "Your ticket for RustConf Asia",
        text: "Thanks for registering! Your ticket is attached: show it at the door.\n\n\
               Bangkok, 18–19 March 2027\n\nRustConf Asia",
        at: -20 * DAY,
        flags: Flags::SEEN,
        files: &[SampleFile {
            name: "ticket.txt",
            mime_type: "text/plain",
            data: "RustConf Asia 2027\nBangkok, 18-19 March\nTicket RCA-2027-0417, one attendee\n",
        }],
        ..MAIL
    },
    Sample {
        key: "lease",
        mailbox: ARCHIVE,
        from: Who::Them("Somchai Property", "leases@somchai.example"),
        subject: "Lease renewal for 2027",
        text: "Dear tenant,\n\nYour lease ends on 31 January 2027. To renew it for another year at the same \
               rent, answer this message by 15 December.\n\nSomchai Property",
        at: -12 * DAY,
        flags: Flags::SEEN,
        ..MAIL
    },
    Sample {
        key: "roadmap",
        mailbox: PROJECTS,
        from: MIKA,
        subject: "Roadmap draft",
        text: "First pass at next year’s roadmap:\n\n\
               Q1: accounts and sync\nQ2: calendar\nQ3: search on the server\nQ4: whatever we learn by then\n\n\
               Comments welcome.\n\nMika",
        at: -5 * DAY,
        flags: Flags::SEEN,
        ..MAIL
    },
    Sample {
        key: "storage",
        mailbox: TRASH,
        from: Who::Them("Demo Cloud", "noreply@cloud.example"),
        category: Category::Updates,
        subject: "Your weekly storage summary",
        text: "You’re using 2.1 GB of your 15 GB.",
        at: -4 * DAY,
        flags: Flags::SEEN,
        ..MAIL
    },
    Sample {
        key: "checklist",
        mailbox: PROJECTS_ORE,
        from: PLOY,
        subject: "Release checklist",
        text: "The checklist for Friday’s release is attached. Tick what you own.\n\nPloy",
        at: -3 * DAY,
        flags: Flags::SEEN.union(Flags::FLAGGED),
        files: &[SampleFile {
            name: "checklist.md",
            mime_type: "text/markdown",
            data: "# Release checklist\n\n- [ ] Tests green on all three platforms\n- [ ] Notes written\n\
                   - [ ] Snapshots checked, dark and light\n- [ ] Tag and publish\n",
        }],
        ..MAIL
    },
    Sample {
        key: "kickoff",
        from: PLOY,
        cc: &[MIKA],
        subject: "Kickoff notes",
        text: "Thanks for joining the kickoff. The short version:\n\n\
               1. We ship the reader first, then search.\n2. Mika owns the sync tests.\n\
               3. Next check-in is Thursday at 14:00.\n\nShout if I missed anything.\n\nPloy",
        at: -2 * DAY - 3 * HOUR,
        flags: Flags::SEEN.union(Flags::ANSWERED),
        ..MAIL
    },
    Sample {
        key: "kickoff-answer",
        mailbox: SENT,
        from: Who::Me,
        to: &[PLOY],
        cc: &[MIKA],
        subject: "Re: Kickoff notes",
        text: "Looks right to me. I’ll send the reader mock-ups before Thursday.\n\nNok",
        at: -2 * DAY - 2 * HOUR,
        flags: Flags::SEEN,
        answers: Some("kickoff"),
        ..MAIL
    },
    Sample {
        key: "kickoff-sync",
        from: MIKA,
        to: &[Who::Me, PLOY],
        subject: "Re: Kickoff notes",
        text: "The sync tests are on their way. I’ll bring numbers to the check-in.\n\nMika",
        at: -DAY - HOUR,
        answers: Some("kickoff-answer"),
        ..MAIL
    },
    Sample {
        key: "review",
        from: PLOY,
        subject: "Invitation: Sprint review, Thu 14:00",
        text: "Sprint review\nThursday 10 December, 14:00 to 15:00\nRoom 4B, or the call in the invitation\n\n\
               Ploy",
        at: -DAY + 2 * HOUR,
        flags: Flags::SEEN,
        files: &[SampleFile {
            name: "invite.ics",
            mime_type: "text/calendar",
            data: "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Ore//Demo//EN\r\nMETHOD:REQUEST\r\n\
                   BEGIN:VEVENT\r\nUID:sprint-review@ore.example\r\nDTSTAMP:20261204T020000Z\r\n\
                   DTSTART:20261210T070000Z\r\nDTEND:20261210T080000Z\r\nSUMMARY:Sprint review\r\n\
                   LOCATION:Room 4B\r\nORGANIZER;CN=Ploy Srisuk:mailto:ploy@ore.example\r\n\
                   END:VEVENT\r\nEND:VCALENDAR\r\n",
        }],
        ..MAIL
    },
    Sample {
        key: "mock-ups",
        mailbox: SENT,
        from: Who::Me,
        to: &[PLOY],
        subject: "Reader mock-ups",
        text: "Here’s where the reader is going: one column, the conversation oldest first, each message’s \
               files under it.\n\nHappy to walk through it on Thursday.\n\nNok",
        at: -DAY + 5 * HOUR,
        flags: Flags::SEEN,
        ..MAIL
    },
    Sample {
        key: "trip",
        from: ANAN,
        subject: "ค่าใช้จ่ายทริปเชียงใหม่",
        text: "สวัสดีครับ\n\nสรุปค่าใช้จ่ายทริปเชียงใหม่อยู่ในไฟล์แนบนะครับ หารสี่คนแล้วตกคนละ 2,350 บาท \
               โอนได้ภายในสิ้นเดือนครับ\n\nอนันต์",
        at: -15 * HOUR,
        files: &[SampleFile {
            name: "expenses.csv",
            mime_type: "text/csv",
            data: "item,baht\nที่พัก 2 คืน,5600\nรถเช่า,2400\nอาหาร,1400\nรวม,9400\n",
        }],
        ..MAIL
    },
    Sample {
        key: "parcel",
        from: Who::Them("Lamp & Co.", "orders@lamp.example"),
        category: Category::Updates,
        subject: "Your parcel is on its way",
        text: "Good news: your order #4821 left our warehouse this morning.\n\n\
               Desk lamp, oak: 1\nLED bulb, warm white: 2\n\n\
               It should reach you by Tuesday. Track it any time from your order page.\n\nLamp & Co.",
        html: Some(
            "<p>Good news: your order <b>#4821</b> left our warehouse this morning.</p>\
             <table><tr><td>Desk lamp, oak</td><td>1</td></tr>\
             <tr><td>LED bulb, warm white</td><td>2</td></tr></table>\
             <p>It should reach you by Tuesday. \
             <a href=\"https://lamp.example/orders/4821\">Track your parcel</a></p>\
             <p>Lamp &amp; Co.</p>",
        ),
        at: -11 * HOUR,
        flags: Flags::SEEN,
        ..MAIL
    },
    Sample {
        key: "digest",
        from: Who::Them("Local-first Weekly", "digest@weekly.example"),
        category: Category::Promotions,
        subject: "Local-first Weekly: sync without a server in the middle",
        text: "This week:\n\n\
               - Why your app should work on a plane\n\
               - Conflict-free merging, explained with sticky notes\n\
               - Keeping a mail client fast with a million messages\n\n\
               Local-first Weekly",
        html: Some(
            "<h2>This week</h2>\
             <ul>\
             <li><a href=\"https://weekly.example/plane\">Why your app should work on a plane</a></li>\
             <li><a href=\"https://weekly.example/merge\">Conflict-free merging, explained with sticky \
             notes</a></li>\
             <li><a href=\"https://weekly.example/million\">Keeping a mail client fast with a million \
             messages</a></li>\
             </ul>\
             <p>Local-first Weekly</p>",
        ),
        at: -7 * HOUR,
        flags: Flags::SEEN,
        ..MAIL
    },
    Sample {
        key: "prize",
        mailbox: JUNK,
        from: Who::Them("Prize Desk", "winner@prizes.example"),
        category: Category::Promotions,
        subject: "Claim your prize today!!!",
        text: "Congratulations! You have been selected. Answer with your bank details to claim your prize.",
        at: -6 * HOUR,
        ..MAIL
    },
    Sample {
        key: "numbers",
        from: MIKA,
        subject: "Numbers for the check-in",
        text: "Sync numbers from last night’s run are attached. The first sync of three accounts takes \
               about six seconds; each sync after that, under a tenth of one.\n\nMika",
        at: -5 * HOUR,
        flags: Flags::FLAGGED,
        files: &[SampleFile {
            name: "sync-numbers.csv",
            mime_type: "text/csv",
            data: "accounts,messages,first sync (s),next sync (ms)\n1,5000,2.1,40\n3,15000,6.4,95\n",
        }],
        ..MAIL
    },
    Sample {
        key: "coffee",
        from: Who::Them("Pim Rattana", "pim@studio.example"),
        subject: "Coffee next week?",
        text: "Hi Nok,\n\nI’m in town from Tuesday to Friday. Coffee one of those mornings? I’d love to hear \
               how the new mail app is going.\n\nPim",
        at: -2 * HOUR,
        ..MAIL
    },
    Sample {
        key: "sign-in",
        from: Who::Them("Demo Security", "security@demo.example"),
        category: Category::Updates,
        subject: "New sign-in to your account",
        text: "Your demo account was signed in to from Ore on a new device.\n\n\
               If this was you, there’s nothing to do. This server is pretend, so it was.",
        at: -HOUR,
        flags: Flags::SEEN,
        ..MAIL
    },
    Sample {
        key: "welcome",
        from: Who::Them("Ore", "hello@demo.example"),
        subject: "Welcome to your demo account",
        text: "Hello,\n\n\
               This account keeps in step with a mail server that lives in Ore’s memory, the way your own \
               accounts keep in step with theirs.\n\n\
               - Archive, flag or move a message: the change goes to the server, and each sync brings back \
               what the server says.\n\
               - Open a message: it downloads from the server the first time, then stays on this computer.\n\
               - New mail downloads ahead, Inbox first, so it opens at once.\n\
               - Write a message: its draft is kept in the server’s Drafts too, as on your other devices.\n\
               - Get Mail asks the server what changed, right away.\n\n\
               The server forgets it all when Ore quits, so try anything.\n\n\
               The Ore team",
        html: Some(
            "<p>Hello,</p>\
             <p>This account keeps in step with a mail server that lives in Ore’s memory, the way your own \
             accounts keep in step with theirs.</p>\
             <ul>\
             <li><b>Archive, flag or move</b> a message: the change goes to the server, and each sync brings \
             back what the server says.</li>\
             <li><b>Open</b> a message: it downloads from the server the first time, then stays on this \
             computer.</li>\
             <li><b>New mail</b> downloads ahead, Inbox first, so it opens at once.</li>\
             <li><b>Write</b> a message: its draft is kept in the server’s Drafts too, as on your other \
             devices.</li>\
             <li><b>Get Mail</b> asks the server what changed, right away.</li>\
             </ul>\
             <p>The server forgets it all when Ore quits, so try anything.</p>\
             <p>The Ore team</p>",
        ),
        at: -5 * MINUTE,
        ..MAIL
    },
];

#[cfg(test)]
mod tests;
