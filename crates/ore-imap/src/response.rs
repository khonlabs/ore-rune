//! What a server says, read into what it means: a command's outcome, the server's go-ahead, and
//! the untagged data that comes with or between them (RFC 3501 §7, with CONDSTORE, UIDPLUS,
//! ENABLE, the response codes of RFC 5530 and what Gmail says of its labels and conversations,
//! X-GM-EXT-1). Data Ore never reads is recognised and passed over ([`Data::Other`]), and so is what
//! it can do without in words it can't read. What it can't is garbled, and ends the conversation: a
//! search's finds or a mailbox left out would have mail Ore holds go.

use jiff::Timestamp;

use crate::Error;
use crate::parse::Cursor;
use crate::reader::{self, Received};
use crate::structure::{self, Structure};
use crate::uids::{UidRange, UidSet};

/// One response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Response {
    /// The go-ahead for the rest of a command: a literal's bytes, or AUTHENTICATE's next round.
    /// Its text (base64 during AUTHENTICATE).
    Continue(String),
    /// A command's outcome, under the tag the command was sent with.
    Tagged { tag: String, state: State },
    /// Data that came untagged.
    Untagged(Data),
}

/// A command's outcome, or a word from the server on its own (`* OK`, `* BYE`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub condition: Condition,
    pub code: Option<Code>,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    Ok,
    /// Refused: the server won't do it.
    No,
    /// Rejected: the server didn't understand it, or doesn't do it in this state.
    Bad,
    /// The server is closing the connection.
    Bye,
    /// Signed in already, by the connection itself (a greeting only).
    Preauth,
}

/// What a state's `[…]` says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Code {
    Alert,
    Capability(Vec<String>),
    PermanentFlags(Vec<String>),
    UidNext(u32),
    UidValidity(u32),
    HighestModSeq(u64),
    NoModSeq,
    AppendUid {
        validity: u32,
        uid: u32,
    },
    /// Where a copy or move filed what it named: the UIDs it was given (`from`) and, in step, the
    /// ones the copies have in the mailbox it filed them in (`to`), whose UIDVALIDITY is `validity`.
    CopyUid {
        validity: u32,
        from: UidSet,
        to: UidSet,
    },
    /// The credentials were wrong (RFC 5530 AUTHENTICATIONFAILED), or right but not allowed in
    /// (AUTHORIZATIONFAILED), or they expired (EXPIRED).
    SignInRefused,
    /// The server can't do it now, but may later (UNAVAILABLE, INUSE).
    Unavailable,
    /// What was asked is past a limit of the server's (LIMIT): how much it keeps, or, as Yahoo says
    /// it, how often it is asked.
    Limit,
    /// The server takes only so many messages at a time, the newest first, and did what was asked
    /// down to this UID (MESSAGELIMIT, RFC 9738): none when it doesn't say how far.
    MessageLimit(Option<u32>),
    /// What was named doesn't exist (NONEXISTENT, TRYCREATE).
    NonExistent,
    /// The account is out of space (OVERQUOTA), or, as Gmail says it, of what it lets one ask.
    OverQuota,
    /// The server asks to be asked less (THROTTLED, Gmail's own).
    Throttled,
    /// The server failed at a bug of its own (SERVERBUG).
    ServerBug,
    /// The server searches for no words in the charset they came in (BADCHARSET).
    BadCharset,
    /// Any other code, its name in capitals.
    Other(String),
}

/// Untagged data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Data {
    State(State),
    Capability(Vec<String>),
    Enabled(Vec<String>),
    List(ListItem),
    Flags(Vec<String>),
    Exists(u32),
    Expunge(u32),
    /// The messages of the mailbox chosen that are gone, by UID (RFC 7162 §3.2.10): what iCloud says for
    /// EXPUNGE, though Ore never enables QRESYNC.
    Vanished(UidSet),
    /// The UIDs or message numbers a search found, and the highest mod-sequence among them when
    /// the search asked about one.
    Search {
        numbers: Vec<u32>,
        modseq: Option<u64>,
    },
    Fetch(Fetch),
    Status(Status),
    /// What the names of the account's own mailboxes start with, where the server says.
    Namespace(Option<Vec<u8>>),
    /// Data Ore doesn't read (RECENT, LSUB, ID, …), named.
    Other(String),
}

/// A mailbox a LIST names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem {
    /// Its attributes, `\Noselect` and `\Sent` alike, as written.
    pub attributes: Vec<String>,
    /// What separates the levels of its name; none in a flat namespace.
    pub delimiter: Option<char>,
    /// Its name as the server writes it, which commands give back as it is.
    pub name: Vec<u8>,
}

/// How a mailbox stands, chosen or not (STATUS): what tells one that changed from one that didn't.
/// None of what the server didn't say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// The mailbox's name as the server writes it.
    pub name: Vec<u8>,
    /// How many messages it holds.
    pub messages: Option<u32>,
    /// How many of them are unread.
    pub unseen: Option<u32>,
    pub uid_next: Option<u32>,
    pub uid_validity: Option<u32>,
    /// The mod-sequence of its latest change (CONDSTORE): none too of a mailbox that keeps none.
    pub highest_modseq: Option<u64>,
    /// The largest message it takes, in bytes (APPENDLIMIT); none too where it has no limit.
    pub append_limit: Option<u64>,
}

/// What a FETCH said of one message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetch {
    /// Its message number, which changes as messages before it go.
    pub number: u32,
    pub items: Vec<FetchItem>,
}

impl Fetch {
    /// Whether the response holds more of the message than Ore could read
    /// ([`FetchItem::Unreadable`]).
    pub fn is_cut_short(&self) -> bool {
        self.items.contains(&FetchItem::Unreadable)
    }

    pub fn uid(&self) -> Option<u32> {
        self.items.iter().rev().find_map(|item| match item {
            FetchItem::Uid(uid) => Some(*uid),
            _ => None,
        })
    }

    pub fn flags(&self) -> Option<&[String]> {
        self.items.iter().rev().find_map(|item| match item {
            FetchItem::Flags(flags) => Some(flags.as_slice()),
            _ => None,
        })
    }

    pub fn internal_date(&self) -> Option<Timestamp> {
        self.items.iter().rev().find_map(|item| match item {
            FetchItem::InternalDate(date) => Some(*date),
            _ => None,
        })
    }

    pub fn size(&self) -> Option<u64> {
        self.items.iter().rev().find_map(|item| match item {
            FetchItem::Size(size) => Some(*size),
            _ => None,
        })
    }

    pub fn modseq(&self) -> Option<u64> {
        self.items.iter().rev().find_map(|item| match item {
            FetchItem::ModSeq(modseq) => Some(*modseq),
            _ => None,
        })
    }

    /// The message's MIME tree, as BODYSTRUCTURE described it.
    pub fn structure(&self) -> Option<&Structure> {
        self.items.iter().rev().find_map(|item| match item {
            FetchItem::Structure(structure) => Some(structure),
            _ => None,
        })
    }

    /// Gmail's labels on the message (X-GM-LABELS), as Gmail writes them.
    pub fn gmail_labels(&self) -> Option<&[Vec<u8>]> {
        self.items.iter().rev().find_map(|item| match item {
            FetchItem::GmailLabels(labels) => Some(labels.as_slice()),
            _ => None,
        })
    }

    /// Gmail's id for the conversation the message is in (X-GM-THRID).
    pub fn gmail_thread(&self) -> Option<u64> {
        self.items.iter().rev().find_map(|item| match item {
            FetchItem::GmailThread(thread) => Some(*thread),
            _ => None,
        })
    }

    /// Gmail's id for the message (X-GM-MSGID).
    pub fn gmail_message(&self) -> Option<u64> {
        self.items.iter().rev().find_map(|item| match item {
            FetchItem::GmailMessage(message) => Some(*message),
            _ => None,
        })
    }

    /// The bytes of the body section asked as `section` (`HEADER`, `` for the whole message), any
    /// case; none when the server didn't send it or sent NIL.
    pub fn body(&self, section: &str) -> Option<&[u8]> {
        self.items.iter().rev().find_map(|item| match item {
            FetchItem::Body { section: sent, data: Some(data) } if sent.eq_ignore_ascii_case(section) => {
                Some(data.as_slice())
            }
            _ => None,
        })
    }

    /// [`body`](Self::body), handed over whole: a message may be tens of megabytes.
    pub fn into_body(self, section: &str) -> Option<Vec<u8>> {
        self.items.into_iter().rev().find_map(|item| match item {
            FetchItem::Body { section: sent, data: Some(data) } if sent.eq_ignore_ascii_case(section) => Some(data),
            _ => None,
        })
    }
}

/// One item of a FETCH.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchItem {
    Uid(u32),
    Flags(Vec<String>),
    InternalDate(Timestamp),
    Size(u64),
    ModSeq(u64),
    /// The message's MIME tree: BODYSTRUCTURE, or BODY without a section, its shorter form.
    Structure(Structure),
    /// A body section: what was asked (`HEADER`, `` for the whole message) and its bytes, none
    /// for NIL.
    Body {
        section: String,
        data: Option<Vec<u8>>,
    },
    /// The labels Gmail files the message under (X-GM-LABELS): its own places as it writes them
    /// (`\Inbox`, `\Important`), the person's by name, as their mailboxes are named.
    GmailLabels(Vec<Vec<u8>>),
    /// Gmail's id for the conversation the message is in (X-GM-THRID).
    GmailThread(u64),
    /// Gmail's id for the message, the same in each of its mailboxes the message shows in
    /// (X-GM-MSGID).
    GmailMessage(u64),
    /// An item Ore didn't ask for, or a date, a size or flags in words it can't read, named.
    Other(String),
    /// An item Ore can't read, a MIME tree most often, the last of its response: where it ends
    /// can't be told, so what follows it goes unread too. It costs this message alone, not the
    /// conversation: the response was read off the connection whole.
    Unreadable,
}

/// What `received` says.
pub(crate) fn parse(received: Received) -> Result<Response, Error> {
    let mut cursor = Cursor::new(&received.line, received.literals);
    // Some servers pad a response before it starts.
    while cursor.eat(0) {}
    let response = if cursor.eat(b'+') {
        cursor.eat(b' ');
        Response::Continue(cursor.rest())
    } else if cursor.eat(b'*') {
        cursor.space()?;
        Response::Untagged(data(&mut cursor)?)
    } else {
        let tag = cursor.atom()?.to_owned();
        cursor.space()?;
        Response::Tagged { tag, state: state(&mut cursor)? }
    };
    cursor.spaces();
    if cursor.at_end() { Ok(response) } else { Err(cursor.garbled("the line’s end")) }
}

fn data(cursor: &mut Cursor<'_>) -> Result<Data, Error> {
    if cursor.peek().is_some_and(|byte| byte.is_ascii_digit()) {
        let number = cursor.number32()?;
        cursor.space()?;
        let kind = cursor.atom()?.to_ascii_uppercase();
        return match kind.as_str() {
            "EXISTS" => Ok(Data::Exists(number)),
            "EXPUNGE" => Ok(Data::Expunge(number)),
            "FETCH" => {
                cursor.space()?;
                Ok(Data::Fetch(Fetch { number, items: fetch_items(cursor)? }))
            }
            _ => {
                cursor.rest();
                Ok(Data::Other(kind))
            }
        };
    }
    let kind = cursor.atom()?.to_ascii_uppercase();
    if let Some(condition) = condition(&kind) {
        return state_after(cursor, condition).map(Data::State);
    }
    match kind.as_str() {
        "CAPABILITY" => Ok(Data::Capability(cursor.atoms_to_end()?)),
        "ENABLED" => Ok(Data::Enabled(cursor.atoms_to_end()?)),
        "ESEARCH" => esearch(cursor),
        "FLAGS" => Ok(or_passed_over(cursor, kind, |cursor| spaced(cursor, Cursor::flag_list).map(Data::Flags))),
        "LIST" => {
            cursor.space()?;
            list_item(cursor).map(Data::List)
        }
        "NAMESPACE" => {
            cursor.space()?;
            Ok(Data::Namespace(namespace(cursor)))
        }
        "SEARCH" => search(cursor),
        "STATUS" => Ok(or_passed_over(cursor, kind, |cursor| spaced(cursor, status).map(Data::Status))),
        "VANISHED" => Ok(or_passed_over(cursor, kind, |cursor| {
            // Said of what went before the mailbox was chosen, or since.
            cursor.eat_word(b" (EARLIER)");
            spaced(cursor, uid_set).map(Data::Vanished)
        })),
        _ => {
            cursor.rest();
            Ok(Data::Other(kind))
        }
    }
}

/// What `read` reads of the rest of a line, data of `kind` that Ore can do without: the line passed
/// over, where it says that in words Ore can't read.
fn or_passed_over<'a>(
    cursor: &mut Cursor<'a>,
    kind: String,
    read: impl FnOnce(&mut Cursor<'a>) -> Result<Data, Error>,
) -> Data {
    let data = cursor.attempt(|cursor| {
        let data = read(cursor)?;
        cursor.spaces();
        if cursor.at_end() { Ok(data) } else { Err(cursor.garbled("the line’s end")) }
    });
    data.unwrap_or_else(|| {
        cursor.rest();
        Data::Other(kind)
    })
}

/// `OK`, `NO` or `BAD`, then the text, as a command's outcome.
fn state(cursor: &mut Cursor<'_>) -> Result<State, Error> {
    let word = cursor.atom()?.to_ascii_uppercase();
    match condition(&word) {
        Some(condition @ (Condition::Ok | Condition::No | Condition::Bad)) => state_after(cursor, condition),
        _ => Err(cursor.garbled("OK, NO or BAD")),
    }
}

fn condition(word: &str) -> Option<Condition> {
    Some(match word {
        "OK" => Condition::Ok,
        "NO" => Condition::No,
        "BAD" => Condition::Bad,
        "BYE" => Condition::Bye,
        "PREAUTH" => Condition::Preauth,
        _ => return None,
    })
}

/// A state's code and text, after its condition.
fn state_after(cursor: &mut Cursor<'_>, condition: Condition) -> Result<State, Error> {
    // Some servers end a bare "OK" without the space and text RFC 3501 asks for.
    if !cursor.eat(b' ') {
        return Ok(State { condition, code: None, text: cursor.rest() });
    }
    // A bracket that opens no code Ore can follow is the start of the text.
    let code = cursor.attempt(code);
    Ok(State { condition, code, text: cursor.rest().trim().to_owned() })
}

/// A code, brackets and all, and the space after it. One whose name Ore knows but not what it
/// says goes by its name alone: it costs what it would have told, not the conversation.
fn code(cursor: &mut Cursor<'_>) -> Result<Code, Error> {
    cursor.expect(b'[')?;
    let name = cursor.atom()?.to_ascii_uppercase();
    let code = cursor.attempt(|cursor| known(cursor, &name)).unwrap_or(Code::Other(name));
    // Whatever else the code carries, Ore doesn't read.
    cursor.past_bracket()?;
    cursor.eat(b' ');
    Ok(code)
}

/// The code named `name`, in capitals, with what it carries.
fn known(cursor: &mut Cursor<'_>, name: &str) -> Result<Code, Error> {
    Ok(match name {
        "ALERT" => Code::Alert,
        "CAPABILITY" => Code::Capability(cursor.atoms_to_end()?),
        "PERMANENTFLAGS" => Code::PermanentFlags(spaced(cursor, Cursor::flag_list)?),
        "UIDNEXT" => Code::UidNext(spaced(cursor, Cursor::number32)?),
        "UIDVALIDITY" => Code::UidValidity(spaced(cursor, Cursor::number32)?),
        "HIGHESTMODSEQ" => Code::HighestModSeq(spaced(cursor, Cursor::number)?),
        "NOMODSEQ" => Code::NoModSeq,
        "APPENDUID" => {
            let validity = spaced(cursor, Cursor::number32)?;
            Code::AppendUid { validity, uid: spaced(cursor, Cursor::number32)? }
        }
        "COPYUID" => {
            let validity = spaced(cursor, Cursor::number32)?;
            let from = spaced(cursor, uid_set)?;
            Code::CopyUid { validity, from, to: spaced(cursor, uid_set)? }
        }
        "AUTHENTICATIONFAILED" | "AUTHORIZATIONFAILED" | "EXPIRED" => Code::SignInRefused,
        "UNAVAILABLE" | "INUSE" => Code::Unavailable,
        "LIMIT" => Code::Limit,
        "MESSAGELIMIT" => Code::MessageLimit(cursor.attempt(|cursor| {
            spaced(cursor, Cursor::number)?;
            spaced(cursor, Cursor::number32)
        })),
        "NONEXISTENT" | "TRYCREATE" => Code::NonExistent,
        "OVERQUOTA" => Code::OverQuota,
        "THROTTLED" => Code::Throttled,
        "SERVERBUG" => Code::ServerBug,
        "BADCHARSET" => Code::BadCharset,
        _ => Code::Other(name.to_owned()),
    })
}

/// `read` after a space.
fn spaced<'a, T>(cursor: &mut Cursor<'a>, read: fn(&mut Cursor<'a>) -> Result<T, Error>) -> Result<T, Error> {
    cursor.space()?;
    read(cursor)
}

/// A UID set (`4:7,9`).
fn uid_set(cursor: &mut Cursor<'_>) -> Result<UidSet, Error> {
    let mut ranges = Vec::new();
    loop {
        let first = cursor.number32()?;
        let last = if cursor.eat(b':') { cursor.number32()? } else { first };
        ranges.push(UidRange { first, last });
        if !cursor.eat(b',') {
            return Ok(UidSet::of_ranges(ranges));
        }
    }
}

fn list_item(cursor: &mut Cursor<'_>) -> Result<ListItem, Error> {
    let attributes = cursor.flag_list()?;
    cursor.space()?;
    let delimiter = match cursor.nstring()? {
        Some(bytes) => match bytes.as_slice() {
            [] => None,
            [byte] if byte.is_ascii() => Some(char::from(*byte)),
            _ => return Err(cursor.garbled("one character between levels")),
        },
        None => None,
    };
    cursor.space()?;
    let is_string = matches!(cursor.peek(), Some(b'"' | b'{'));
    let name = match cursor.attempt(listed_name) {
        Some(name) => name,
        None if is_string => return Err(cursor.garbled("a mailbox’s name")),
        // Exchange leaves a name with a tab in it unquoted, and others one with a space.
        None => cursor.rest_as_sent().trim_ascii_end().to_vec(),
    };
    Ok(ListItem { attributes, delimiter, name })
}

/// The name a LIST ends with, but for what LIST-EXTENDED may follow it with, which Ore doesn't read.
fn listed_name(cursor: &mut Cursor<'_>) -> Result<Vec<u8>, Error> {
    let name = cursor.astring()?;
    cursor.spaces();
    while cursor.peek() == Some(b'(') {
        cursor.skip_value()?;
        cursor.spaces();
    }
    if cursor.at_end() { Ok(name) } else { Err(cursor.garbled("the line’s end")) }
}

/// What the names of the account's own mailboxes start with: the prefix of its first personal
/// namespace. The rest of what the server says of them, as those shared with others, Ore doesn't
/// need.
fn namespace(cursor: &mut Cursor<'_>) -> Option<Vec<u8>> {
    let prefix = cursor.attempt(|cursor| {
        cursor.expect(b'(')?;
        cursor.expect(b'(')?;
        cursor.astring()
    });
    cursor.rest();
    prefix
}

fn status(cursor: &mut Cursor<'_>) -> Result<Status, Error> {
    let mut status = Status { name: cursor.astring()?, ..Status::default() };
    cursor.space()?;
    cursor.expect(b'(')?;
    cursor.spaces();
    while !cursor.eat(b')') {
        let item = cursor.atom()?.to_ascii_uppercase();
        cursor.space()?;
        match item.as_str() {
            "MESSAGES" => status.messages = Some(cursor.number32()?),
            "UNSEEN" => status.unseen = Some(cursor.number32()?),
            "UIDNEXT" => status.uid_next = Some(cursor.number32()?),
            "UIDVALIDITY" => status.uid_validity = Some(cursor.number32()?),
            // A mailbox that keeps none stands at 0 (RFC 7162 §3.1.7).
            "HIGHESTMODSEQ" => status.highest_modseq = Some(cursor.number()?).filter(|&modseq| modseq > 0),
            "APPENDLIMIT" => status.append_limit = if cursor.eat_word(b"NIL") { None } else { Some(cursor.number()?) },
            _ => cursor.skip_value()?,
        }
        cursor.spaces();
    }
    Ok(status)
}

fn search(cursor: &mut Cursor<'_>) -> Result<Data, Error> {
    let mut numbers = Vec::new();
    let mut modseq = None;
    while cursor.eat(b' ') {
        cursor.spaces();
        if cursor.at_end() {
            break;
        }
        if cursor.eat(b'(') {
            if !cursor.eat_word(b"MODSEQ ") {
                return Err(cursor.garbled("MODSEQ"));
            }
            cursor.spaces();
            modseq = Some(cursor.number()?);
            cursor.expect(b')')?;
        } else {
            numbers.push(cursor.number32()?);
        }
    }
    Ok(Data::Search { numbers, modseq })
}

/// What a search found, as a server that speaks IMAP4rev2 alone says it (RFC 9051 §7.3.4):
/// `(TAG "a4") UID ALL 4:18,21`, with no ALL where it found nothing.
fn esearch(cursor: &mut Cursor<'_>) -> Result<Data, Error> {
    let mut numbers = Vec::new();
    let mut modseq = None;
    while cursor.eat(b' ') {
        cursor.spaces();
        if cursor.at_end() {
            break;
        }
        if cursor.peek() == Some(b'(') {
            // The command it answers: the one under way.
            cursor.skip_value()?;
            continue;
        }
        let name = cursor.atom()?.to_ascii_uppercase();
        match name.as_str() {
            "UID" => {}
            "ALL" => {
                let found = spaced(cursor, uid_set)?;
                let many: u64 = found.ranges().iter().map(|range| u64::from(range.last - range.first) + 1).sum();
                if many > MOST_FOUND {
                    return Err(cursor.garbled("fewer messages"));
                }
                numbers.extend(found.uids());
            }
            "MODSEQ" => modseq = Some(spaced(cursor, Cursor::number)?),
            _ => spaced(cursor, Cursor::skip_value)?,
        }
    }
    Ok(Data::Search { numbers, modseq })
}

/// The most messages a search finds: as many as a SEARCH that names each has room for.
const MOST_FOUND: u64 = (reader::MAX_LINE / 2) as u64;

fn fetch_items(cursor: &mut Cursor<'_>) -> Result<Vec<FetchItem>, Error> {
    cursor.expect(b'(')?;
    cursor.spaces();
    let mut items = Vec::new();
    while !cursor.eat(b')') {
        let Ok(item) = fetch_item(cursor) else {
            items.push(FetchItem::Unreadable);
            cursor.rest();
            break;
        };
        items.push(item);
        cursor.spaces();
    }
    Ok(items)
}

fn fetch_item(cursor: &mut Cursor<'_>) -> Result<FetchItem, Error> {
    let name = cursor.atom()?.to_ascii_uppercase();
    let section = if cursor.eat(b'[') { Some(cursor.section_to_bracket()?.to_owned()) } else { None };
    if section.is_some() {
        cursor.origin()?;
    }
    cursor.space()?;
    Ok(match (name.as_str(), section) {
        ("BODY", Some(section)) => FetchItem::Body { section, data: cursor.nstring()? },
        ("UID", None) => FetchItem::Uid(cursor.number32()?),
        ("BODYSTRUCTURE" | "BODY", None) => FetchItem::Structure(structure::structure(cursor)?),
        ("X-GM-LABELS", None) => FetchItem::GmailLabels(cursor.astring_list()?),
        ("X-GM-THRID", None) => FetchItem::GmailThread(cursor.number()?),
        ("X-GM-MSGID", None) => FetchItem::GmailMessage(cursor.number()?),
        _ => {
            if let Some(item) = cursor.attempt(|cursor| said_of_it(cursor, &name)) {
                return Ok(item);
            }
            cursor.skip_value()?;
            FetchItem::Other(name)
        }
    })
}

/// What the item `name` says of a message in a word or two, which a server may have none of to say (NIL):
/// that costs the message the item alone.
fn said_of_it(cursor: &mut Cursor<'_>, name: &str) -> Result<FetchItem, Error> {
    match name {
        "FLAGS" => cursor.flag_list().map(FetchItem::Flags),
        "RFC822.SIZE" => cursor.number().map(FetchItem::Size),
        "INTERNALDATE" => {
            let date = internal_date(&cursor.string()?);
            date.map(FetchItem::InternalDate).ok_or_else(|| cursor.garbled("a date"))
        }
        "MODSEQ" => {
            cursor.expect(b'(')?;
            let modseq = cursor.number()?;
            cursor.expect(b')')?;
            Ok(FetchItem::ModSeq(modseq))
        }
        _ => Err(cursor.garbled("an item Ore reads")),
    }
}

/// An INTERNALDATE: `17-Jul-1996 02:44:25 -0700`, its day maybe padded with a space.
fn internal_date(bytes: &[u8]) -> Option<Timestamp> {
    let text = std::str::from_utf8(bytes).ok()?.trim();
    jiff::fmt::strtime::parse("%d-%b-%Y %H:%M:%S %z", text).ok()?.to_timestamp().ok()
}

#[cfg(test)]
mod tests;
