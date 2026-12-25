//! What a [`TestServer`](super::TestServer) answers each command with, as RFC 3501 and the
//! extensions it offers say.

use jiff::tz::TimeZone;
use ore_mime::part;
use ore_mime::transfer::decode_base64;

use super::connection::{Connection, Token};
use super::structure::{UNREADABLE, loosely, structure};
use super::{Idle, Mailbox, Message, State, Trouble, gmail};

/// The answer to `tokens`, a whole command, tag first.
pub(super) fn answer(state: &mut State, connection: &mut Connection, tokens: &[Token]) -> Vec<u8> {
    let tag = tokens.first().map(Token::text).unwrap_or_default();
    let word = |index: usize| tokens.get(index).map(|token| token.text().to_ascii_uppercase()).unwrap_or_default();
    let (name, args) = match word(1).as_str() {
        "UID" => (format!("UID {}", word(2)), tokens.get(3..).unwrap_or_default()),
        name => (name.to_owned(), tokens.get(2..).unwrap_or_default()),
    };
    if name == "IDLE" && state.offers("IDLE") {
        return idle(state, connection, &tag);
    }
    let mut out = Out { bytes: Vec::new() };
    if is_replaced(state, connection) {
        out.line("* BYE IMAP session state is inconsistent, please relogin.");
        connection.close();
        return out.bytes;
    }
    let part = part_of(state, connection, &name, args);
    let (args, limit) = part.as_ref().map_or((args, None), |(args, limit)| (&args[..], Some(limit)));
    let changes = ["UID STORE", "UID MOVE", "UID COPY"].contains(&name.as_str());
    let done = match name.as_str() {
        _ if changes && names_the_gone(state, connection, args) => {
            Err("NO [EXPUNGEISSUED] Some of the requested messages no longer exist".to_owned())
        }
        "CAPABILITY" => {
            out.line(&format!("* CAPABILITY {}", state.capabilities.join(" ")));
            Ok(String::new())
        }
        "AUTHENTICATE" => sign_in_plain(state, args),
        "LOGIN" => sign_in(state, &args[0].text(), &args[1].text()),
        "LIST" => {
            let pattern = args.get(1).map(Token::text).unwrap_or_default();
            let with_status = matches!(args.get(3), Some(Token::List(asked)) if asked[0].text() == "STATUS");
            for mailbox in state.mailboxes.iter().filter(|mailbox| pattern == "*" || mailbox.is(&pattern)) {
                out.line(&format!("* LIST ({}) \"/\" \"{}\"", mailbox.attributes.join(" "), mailbox.name));
                if with_status {
                    out.line(&status(state, mailbox));
                }
            }
            Ok(String::new())
        }
        "NAMESPACE" => {
            out.line(&format!("* NAMESPACE ((\"{}\" \"/\")) NIL NIL", state.prefix));
            Ok(String::new())
        }
        "CREATE" => {
            let name = args[0].text();
            if state.mailbox(&name).is_some() || !name.starts_with(state.prefix) {
                Err("NO [CANNOT] No mailbox can be made there".to_owned())
            } else {
                state.add_mailbox(&name, &[]);
                Ok(String::new())
            }
        }
        "DELETE" => match state.mailboxes.iter().position(|mailbox| mailbox.is(&args[0].text())) {
            Some(at) if !state.mailboxes[at].is("INBOX") => {
                state.mailboxes.remove(at);
                Ok(String::new())
            }
            _ => Err("NO [CANNOT] No such mailbox can be deleted".to_owned()),
        },
        "RENAME" => {
            let (from, to) = (args[0].text(), args[1].text());
            let is_free = state.mailbox(&to).is_none();
            match state.mailbox_mut(&from).filter(|mailbox| is_free && !mailbox.is("INBOX")) {
                Some(mailbox) => {
                    mailbox.name = to;
                    Ok(String::new())
                }
                None => Err("NO [CANNOT] It can’t be called that".to_owned()),
            }
        }
        "SUBSCRIBE" => Ok(String::new()),
        "STATUS" => opened(state, &args[0].text()).map(|mailbox| {
            out.line(&status(state, mailbox));
            String::new()
        }),
        "SELECT" => select(state, connection, &args[0].text(), &mut out).map(|()| "[READ-WRITE] ".to_owned()),
        "EXAMINE" => select(state, connection, &args[0].text(), &mut out).map(|()| "[READ-ONLY] ".to_owned()),
        "UID SEARCH" => search(state, connection, args, &mut out),
        "UID FETCH" => fetch(state, connection, args, &mut out),
        "UID STORE" => store(state, connection, args),
        "UID MOVE" if state.offers("MOVE") => copy(state, connection, args, true, &mut out),
        "UID COPY" if limit.is_some() => Err("NO [MESSAGELIMIT 1] Too many messages to copy".to_owned()),
        "UID COPY" => copy(state, connection, args, false, &mut out),
        "UID EXPUNGE" if state.offers("UIDPLUS") => expunge(state, connection, Some(&set(&args[0].text()))),
        "EXPUNGE" => expunge(state, connection, None),
        "APPEND" => append(state, args),
        "NOOP" | "ID" => Ok(String::new()),
        "LOGOUT" => {
            out.line("* BYE Logging out");
            connection.close();
            Ok(String::new())
        }
        _ => Err(format!("BAD {name} isn’t a command here")),
    };
    if state.arrives_at(&super::connection::written(tokens.get(1..).unwrap_or_default())) {
        out.line(&format!("* {} EXISTS", state.mailbox("INBOX").map_or(0, |inbox| inbox.messages.len())));
    }
    match done {
        Ok(code) => out.line(&format!("{tag} OK {}Done", limit.unwrap_or(&code))),
        Err(refusal) => out.line(&format!("{tag} {refusal}")),
    }
    out.bytes
}

/// Whether another mailbox has the name of the one chosen on `connection`, numbered anew or made in its
/// place: the server lets go of whoever still has the one there was, as Dovecot does.
fn is_replaced(state: &State, connection: &Connection) -> bool {
    let chosen = connection.selected.as_ref();
    chosen.is_some_and(|(name, validity)| state.mailbox(name).is_some_and(|mailbox| mailbox.validity != *validity))
}

/// What of a command named `name` that asks something of messages is done, by a server that does so
/// much at a time: `args` naming the newest of them alone, and the code that says how far down they
/// go. None when it is all done.
fn part_of(state: &mut State, connection: &Connection, name: &str, args: &[Token]) -> Option<(Vec<Token>, String)> {
    let most = state.at_a_time?;
    let at = match name {
        "UID SEARCH" => args.iter().position(|arg| arg.text().eq_ignore_ascii_case("UID")).map(|key| key + 1),
        "UID FETCH" | "UID STORE" | "UID MOVE" | "UID COPY" | "UID EXPUNGE" => Some(0),
        _ => return None,
    };
    let named = at.map_or_else(|| vec![(1, u32::MAX)], |at| set(&args[at].text()));
    let shown = selected(state, connection).ok()?.shown();
    let mut newest = shown.keys().rev().copied().filter(|&uid| in_set(&named, uid)).skip(most - 1);
    let (last, _) = (newest.next()?, newest.next()?);
    let within: Vec<String> = named
        .iter()
        .filter(|(_, end)| *end >= last)
        .map(|(start, end)| format!("{}:{end}", last.max(*start)))
        .collect();
    let within = Token::Text(within.join(",").into_bytes());
    let mut args = args.to_vec();
    match at {
        Some(at) => args[at] = within,
        None => args.extend([Token::Atom("UID".to_owned()), within]),
    }
    Some((args, format!("[MESSAGELIMIT {most} {last}] ")))
}

/// What is written back, line by line.
struct Out {
    bytes: Vec<u8>,
}

impl Out {
    fn line(&mut self, line: &str) {
        self.bytes.extend_from_slice(line.as_bytes());
        self.bytes.extend_from_slice(b"\r\n");
    }

    /// Tells a client that chose its mailbox that message `uid`, whose message number was `number`, went.
    fn went(&mut self, state: &State, number: Option<usize>, uid: u32) {
        match number {
            Some(_) if state.is_icloud => self.line(&format!("* VANISHED {uid}")),
            Some(number) => self.line(&format!("* {number} EXPUNGE")),
            None => {}
        }
    }
}

type Done = Result<String, String>;

fn sign_in_plain(state: &State, args: &[Token]) -> Done {
    let token = decode_base64(args.get(1).map(Token::text).unwrap_or_default().as_bytes());
    let fields: Vec<String> =
        token.split(|&byte| byte == 0).map(|field| String::from_utf8_lossy(field).into_owned()).collect();
    match &fields[..] {
        [_, username, password] => sign_in(state, username, password),
        _ => Err("BAD That isn’t PLAIN".to_owned()),
    }
}

fn sign_in(state: &State, username: &str, password: &str) -> Done {
    if let Some(answer) = state.turned_away {
        return Err(answer.to_owned());
    }
    if username == state.username && password == state.password {
        Ok(String::new())
    } else {
        Err("NO [AUTHENTICATIONFAILED] Invalid credentials".to_owned())
    }
}

/// The mailbox `name`, when the server opens it.
fn opened<'s>(state: &'s State, name: &str) -> Result<&'s Mailbox, String> {
    let mailbox = state.mailbox(name).ok_or("NO [NONEXISTENT] No such mailbox")?;
    if mailbox.broken {
        return Err("NO [SERVERBUG] Something went wrong with that mailbox".to_owned());
    }
    let unselectable = mailbox.attributes.iter().any(|attribute| attribute.eq_ignore_ascii_case("\\Noselect"));
    if unselectable || mailbox.view.is_some() {
        return Err("NO [CANNOT] Ore’s test server doesn’t open that folder".to_owned());
    }
    Ok(mailbox)
}

fn select(state: &State, connection: &mut Connection, name: &str, out: &mut Out) -> Result<(), String> {
    connection.selected = None;
    let mailbox = opened(state, name)?;
    out.line("* FLAGS (\\Seen \\Answered \\Flagged \\Deleted \\Draft $Forwarded)");
    out.line(&format!("* {} EXISTS", mailbox.messages.len()));
    out.line(&format!("* OK [UIDVALIDITY {}] UIDs valid", mailbox.validity));
    out.line(&format!("* OK [UIDNEXT {}] Predicted next UID", mailbox.next_uid));
    if let Some(kept) = mailbox.kept_flags {
        out.line(&format!("* OK [PERMANENTFLAGS ({})] Flags kept", kept.join(" ")));
    }
    if state.offers("CONDSTORE") {
        out.line(&format!("* OK [HIGHESTMODSEQ {}] Highest", mailbox.highest_modseq));
    }
    connection.selected = Some((mailbox.name.clone(), mailbox.validity));
    Ok(())
}

/// What the server says of how `mailbox` stands.
fn status(state: &State, mailbox: &super::Mailbox) -> String {
    let unread = |message: &&Message| !message.flags.iter().any(|flag| flag.eq_ignore_ascii_case("\\Seen"));
    let modseq = state.offers("CONDSTORE").then(|| format!(" HIGHESTMODSEQ {}", mailbox.highest_modseq));
    format!(
        "* STATUS \"{}\" (MESSAGES {} UNSEEN {} UIDNEXT {} UIDVALIDITY {}{})",
        mailbox.name,
        mailbox.messages.len(),
        mailbox.messages.values().filter(unread).count(),
        mailbox.next_uid,
        mailbox.validity,
        modseq.unwrap_or_default()
    )
}

/// The answer to IDLE, under `tag`: the connection waits, and the next thing scripted to happen
/// while one does happens now, told of where it changes the mailbox chosen. With nothing left to
/// happen, the server hangs up.
fn idle(state: &mut State, connection: &mut Connection, tag: &str) -> Vec<u8> {
    let mut out = Out { bytes: Vec::new() };
    let Some(event) = state.idle.pop_front() else {
        connection.close();
        return out.bytes;
    };
    out.line("+ idling");
    connection.idling = Some(tag.to_owned());
    let chosen = |mailbox: &str| {
        let selected = connection.selected.as_ref();
        selected.is_some_and(|(selected, _)| state.mailbox(mailbox).is_some_and(|m| m.name == *selected))
    };
    match event {
        Idle::Quiet => {}
        Idle::Deliver { mailbox, source } => {
            let told = chosen(mailbox);
            state.deliver(mailbox, &source, &[]);
            if told {
                let count = state.mailbox(mailbox).map_or(0, |held| held.messages.len());
                out.line(&format!("* {count} EXISTS"));
            }
        }
        Idle::Flag { mailbox, uid, flags } => {
            let told = chosen(mailbox);
            state.set_flags(mailbox, uid, flags);
            let number = state.mailbox(mailbox).and_then(|held| held.number(uid));
            if let Some(number) = number.filter(|_| told) {
                out.line(&format!("* {number} FETCH (UID {uid} FLAGS ({}))", flags.join(" ")));
            }
        }
        Idle::Expunge { mailbox, uid } => {
            let number = state.mailbox(mailbox).and_then(|held| held.number(uid)).filter(|_| chosen(mailbox));
            state.expunge(mailbox, uid);
            out.went(state, number, uid);
        }
        Idle::Label { uid, labels } => state.set_labels(gmail::ALL_MAIL, uid, labels),
        Idle::Move { mailbox, uid, to } => {
            let number = state.mailbox(mailbox).and_then(|held| held.number(uid)).filter(|_| chosen(mailbox));
            state.move_message(mailbox, uid, to);
            out.went(state, number, uid);
        }
        Idle::Bye => {
            out.line("* BYE Autologout; idle for too long");
            connection.close();
        }
    }
    out.bytes
}

/// The UIDs a set names: `4:7,9`.
fn set(written: &str) -> Vec<(u32, u32)> {
    written
        .split(',')
        .filter_map(|range| {
            let (first, last) = range.split_once(':').unwrap_or((range, range));
            let (first, last): (u32, u32) = (first.parse().ok()?, last.parse().ok()?);
            Some((first.min(last), first.max(last)))
        })
        .collect()
}

fn in_set(ranges: &[(u32, u32)], uid: u32) -> bool {
    ranges.iter().any(|&(first, last)| (first..=last).contains(&uid))
}

/// Whether the server refuses to change the messages `args` names, one of them being gone.
fn names_the_gone(state: &mut State, connection: &Connection, args: &[Token]) -> bool {
    let named: Vec<u32> =
        set(&args[0].text()).into_iter().filter(|(_, last)| *last != u32::MAX).flat_map(|(a, b)| a..=b).collect();
    state.refuses_gone
        && selected(state, connection).is_ok_and(|mailbox| named.iter().any(|uid| !mailbox.messages.contains_key(uid)))
}

/// The mailbox chosen on `connection`: one of its name that is numbered otherwise is another.
fn selected<'s>(state: &'s mut State, connection: &Connection) -> Result<&'s mut super::Mailbox, String> {
    let (name, validity) = connection.selected.clone().ok_or("BAD No mailbox is chosen")?;
    let mailbox = state.mailbox_mut(&name).filter(|mailbox| mailbox.validity == validity);
    mailbox.ok_or_else(|| "NO [NONEXISTENT] The mailbox is gone".to_owned())
}

fn search(state: &mut State, connection: &Connection, args: &[Token], out: &mut Out) -> Done {
    let is_icloud = state.is_icloud;
    let mailbox = selected(state, connection)?;
    let mut tokens = args.iter().peekable();
    if tokens.peek().is_some_and(|token| token.text().eq_ignore_ascii_case("CHARSET")) {
        tokens.next();
        let charset = tokens.next().map(Token::text).unwrap_or_default();
        if !charset.eq_ignore_ascii_case("UTF-8") {
            return Err("NO [BADCHARSET (UTF-8)] Only UTF-8".to_owned());
        }
    }
    let mut keys = Vec::new();
    while tokens.peek().is_some() {
        keys.push(search_key(&mut tokens)?);
    }
    let shown = mailbox.shown().iter().filter(|(_, message)| message.trouble != Some(Trouble::Unseen));
    let still_found = mailbox.still_found.iter().flatten().map(|(uid, message)| (uid, message));
    let found = shown.chain(still_found).filter(|(uid, message)| keys.iter().all(|key| key.matches(**uid, message)));
    let uids: String = found.map(|(uid, _)| format!(" {uid}")).collect();
    if !(uids.is_empty() && is_icloud) {
        out.line(&format!("* SEARCH{uids}"));
    }
    Ok(String::new())
}

/// A search key as the test server reads it.
enum Key {
    All,
    Uids(Vec<(u32, u32)>),
    /// Text in the named header fields.
    Holds(Vec<String>, String),
    /// Text in the body.
    Body(String),
    Since(jiff::civil::Date),
    Before(jiff::civil::Date),
    Flag(&'static str, bool),
    Not(Box<Key>),
    Or(Box<Key>, Box<Key>),
    /// Gmail's search words (X-GM-RAW).
    GmailWords(String),
    /// Under Gmail's label (X-GM-LABELS).
    GmailLabel(String),
    /// Gmail's id for the message (X-GM-MSGID), or for its conversation (X-GM-THRID).
    GmailId(u64),
    GmailThread(u64),
    /// More bytes than this, or fewer (RFC822.SIZE).
    Larger(usize),
    Smaller(usize),
}

impl Key {
    fn matches(&self, uid: u32, message: &Message) -> bool {
        let day = || message.date.to_zoned(TimeZone::UTC).date();
        match self {
            Self::All => true,
            Self::Uids(ranges) => in_set(ranges, uid),
            Self::Holds(fields, text) => {
                let names: Vec<&str> = fields.iter().map(String::as_str).collect();
                is_said_in(&header_fields(&message.source, &names), text)
            }
            Self::Body(text) => is_said_in(&message.source[part::header_boundary(&message.source).1..], text),
            Self::Since(since) => day() >= *since,
            Self::Before(before) => day() < *before,
            Self::Flag(flag, set) => message.flags.iter().any(|f| f.eq_ignore_ascii_case(flag)) == *set,
            Self::Not(key) => !key.matches(uid, message),
            Self::Or(one, other) => one.matches(uid, message) || other.matches(uid, message),
            Self::GmailWords(query) => gmail::holds_words(message, query),
            Self::GmailLabel(label) => message.labels.iter().any(|on| on.eq_ignore_ascii_case(label)),
            Self::GmailId(id) => message.gmail_id == *id,
            Self::GmailThread(thread) => message.thread == *thread,
            Self::Larger(size) => message.source.len() > *size,
            Self::Smaller(size) => message.source.len() < *size,
        }
    }
}

/// Whether `text` is said in `bytes`, any letters in any case.
fn is_said_in(bytes: &[u8], text: &str) -> bool {
    String::from_utf8_lossy(bytes).to_lowercase().contains(&text.to_lowercase())
}

/// The next whole key of a search.
fn search_key<'t>(tokens: &mut std::iter::Peekable<impl Iterator<Item = &'t Token>>) -> Result<Key, String> {
    let word = tokens.next().map(Token::text).unwrap_or_default().to_ascii_uppercase();
    let mut text = || tokens.next().map(Token::text).ok_or_else(|| format!("BAD {word} wants a string"));
    let holds = |fields: &[&str], text: String| Key::Holds(fields.iter().map(|f| (*f).to_owned()).collect(), text);
    Ok(match word.as_str() {
        "ALL" => Key::All,
        "UID" => Key::Uids(set(&text()?)),
        "HEADER" => {
            let field = text()?;
            holds(&[field.as_str()], text()?)
        }
        "BODY" => Key::Body(text()?),
        "FROM" => holds(&["From"], text()?),
        "TO" => holds(&["To"], text()?),
        "CC" => holds(&["Cc"], text()?),
        "BCC" => holds(&["Bcc"], text()?),
        "LARGER" => Key::Larger(text()?.parse().map_err(|_| "BAD A size".to_owned())?),
        "SMALLER" => Key::Smaller(text()?.parse().map_err(|_| "BAD A size".to_owned())?),
        "SUBJECT" => holds(&["Subject"], text()?),
        "SINCE" => Key::Since(imap_day(&text()?)?),
        "BEFORE" => Key::Before(imap_day(&text()?)?),
        "SEEN" => Key::Flag("\\Seen", true),
        "UNSEEN" => Key::Flag("\\Seen", false),
        "FLAGGED" => Key::Flag("\\Flagged", true),
        "UNFLAGGED" => Key::Flag("\\Flagged", false),
        "DELETED" => Key::Flag("\\Deleted", true),
        "UNDELETED" => Key::Flag("\\Deleted", false),
        "X-GM-RAW" => Key::GmailWords(text()?),
        "X-GM-LABELS" => Key::GmailLabel(text()?),
        "X-GM-MSGID" => Key::GmailId(text()?.parse().map_err(|_| "BAD An id".to_owned())?),
        "X-GM-THRID" => Key::GmailThread(text()?.parse().map_err(|_| "BAD An id".to_owned())?),
        "NOT" => Key::Not(Box::new(search_key(tokens)?)),
        "OR" => {
            let one = search_key(tokens)?;
            Key::Or(Box::new(one), Box::new(search_key(tokens)?))
        }
        other => return Err(format!("BAD Ore’s test server doesn’t search by {other}")),
    })
}

/// `1-Feb-2026`, an IMAP day.
fn imap_day(written: &str) -> Result<jiff::civil::Date, String> {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let bad = || format!("BAD “{written}” isn’t a day");
    let mut fields = written.split('-');
    let day: i8 = fields.next().and_then(|d| d.parse().ok()).ok_or_else(bad)?;
    let month =
        fields.next().and_then(|m| MONTHS.iter().position(|name| name.eq_ignore_ascii_case(m))).ok_or_else(bad)?;
    let year: i16 = fields.next().and_then(|y| y.parse().ok()).ok_or_else(bad)?;
    jiff::civil::Date::new(year, i8::try_from(month + 1).map_err(|_| bad())?, day).map_err(|_| bad())
}

fn fetch(state: &mut State, connection: &Connection, args: &[Token], out: &mut Out) -> Done {
    let ranges = set(&args[0].text());
    let items = match &args[1] {
        Token::List(items) => items.iter().map(Token::text).collect(),
        item => vec![item.text()],
    };
    let changed_since = match args.get(2) {
        Some(Token::List(modifier)) if modifier.first().is_some_and(|word| word.text() == "CHANGEDSINCE") => {
            Some(modifier[1].text().parse::<u64>().map_err(|_| "BAD A mod-sequence".to_owned())?)
        }
        _ => None,
    };
    let is_icloud = state.is_icloud;
    let mailbox = selected(state, connection)?;
    for (number, (uid, message)) in mailbox.shown().iter().enumerate() {
        if !in_set(&ranges, *uid) || changed_since.is_some_and(|since| message.modseq <= since) {
            continue;
        }
        match message.trouble {
            Some(Trouble::Refused) => return Err("NO [SERVERBUG] A message couldn’t be read".to_owned()),
            Some(Trouble::Unseen) => continue,
            _ => {}
        }
        let mut line = format!("* {} FETCH (", number + 1).into_bytes();
        for (index, item) in items.iter().enumerate() {
            if index > 0 {
                line.push(b' ');
            }
            line.extend(fetch_item(*uid, message, item, is_icloud));
        }
        if changed_since.is_some() {
            line.extend(format!(" MODSEQ ({})", message.modseq).into_bytes());
        }
        line.push(b')');
        out.bytes.extend(line);
        out.bytes.extend(b"\r\n");
    }
    Ok(String::new())
}

fn fetch_item(uid: u32, message: &Message, item: &str, is_icloud: bool) -> Vec<u8> {
    let upper = item.to_ascii_uppercase();
    match upper.as_str() {
        "UID" => format!("UID {uid}").into_bytes(),
        "FLAGS" => format!("FLAGS ({})", message.flags.join(" ")).into_bytes(),
        "INTERNALDATE" if message.trouble == Some(Trouble::Blank) => b"INTERNALDATE \"\"".to_vec(),
        "INTERNALDATE" => {
            let date = message.date.to_zoned(TimeZone::UTC).strftime("%d-%b-%Y %H:%M:%S +0000");
            format!("INTERNALDATE \"{date}\"").into_bytes()
        }
        "RFC822.SIZE" => format!("RFC822.SIZE {}", message.source.len()).into_bytes(),
        "BODYSTRUCTURE" if message.trouble == Some(Trouble::Garbled) => {
            format!("BODYSTRUCTURE {UNREADABLE}").into_bytes()
        }
        "BODYSTRUCTURE" => {
            let describe = if is_icloud { loosely } else { structure };
            format!("BODYSTRUCTURE {}", describe(&part::parse(&message.source))).into_bytes()
        }
        "X-GM-LABELS" => gmail::labels_item(message).into_bytes(),
        "X-GM-MSGID" => format!("X-GM-MSGID {}", message.gmail_id).into_bytes(),
        "X-GM-THRID" => format!("X-GM-THRID {}", message.thread).into_bytes(),
        _ => {
            let Some(section) = upper.strip_prefix("BODY.PEEK[").or_else(|| upper.strip_prefix("BODY[")) else {
                return format!("{item} NIL").into_bytes();
            };
            let (section, partial) = section.split_once(']').unwrap_or((section, ""));
            if message.trouble == Some(Trouble::Blank) {
                return format!("BODY[{section}] NIL").into_bytes();
            }
            let mut bytes = section_bytes(&message.source, section);
            let mut origin = String::new();
            if let Some((start, length)) = partial
                .trim_matches(['<', '>'])
                .split_once('.')
                .and_then(|(s, l)| Some((s.parse::<usize>().ok()?, l.parse::<usize>().ok()?)))
            {
                bytes = bytes.get(start..).unwrap_or_default().iter().take(length).copied().collect();
                origin = format!("<{start}>");
            }
            let mut written = format!("BODY[{section}]{origin} {{{}}}\r\n", bytes.len()).into_bytes();
            written.extend(bytes);
            written
        }
    }
}

/// The bytes of `section` of `source`: the whole of it, its header block, some of its fields, or
/// one part's body as sent.
fn section_bytes(source: &[u8], section: &str) -> Vec<u8> {
    let (_, body_start) = part::header_boundary(source);
    match section {
        "" => source.to_vec(),
        "HEADER" => source[..body_start].to_vec(),
        fields if fields.starts_with("HEADER.FIELDS") => {
            let names: Vec<&str> =
                fields.trim_start_matches("HEADER.FIELDS").trim().trim_matches(['(', ')']).split(' ').collect();
            let mut block = header_fields(source, &names);
            block.extend(b"\r\n");
            block
        }
        part_id => {
            let root = part::parse(source);
            let leaf = root.leaves().into_iter().find(|leaf| leaf.part_id() == part_id);
            leaf.map(|leaf| leaf.body.to_vec()).unwrap_or_default()
        }
    }
}

/// The fields of `source`'s header named any of `names`, folded lines and all.
fn header_fields(source: &[u8], names: &[&str]) -> Vec<u8> {
    let (header_end, _) = part::header_boundary(source);
    let header = String::from_utf8_lossy(&source[..header_end]);
    let mut kept = String::new();
    let mut keeping = false;
    for line in header.split("\r\n") {
        if !line.starts_with([' ', '\t']) {
            let name = line.split(':').next().unwrap_or_default();
            keeping = names.iter().any(|wanted| wanted.eq_ignore_ascii_case(name));
        }
        if keeping {
            kept += line;
            kept += "\r\n";
        }
    }
    kept.into_bytes()
}

fn store(state: &mut State, connection: &Connection, args: &[Token]) -> Done {
    let ranges = set(&args[0].text());
    let change = args[1].text().to_ascii_uppercase();
    let change = change.strip_suffix(".SILENT").unwrap_or(&change);
    let (adding, labels) = match change {
        "+FLAGS" => (true, false),
        "-FLAGS" => (false, false),
        "+X-GM-LABELS" if state.offers("X-GM-EXT-1") => (true, true),
        "-X-GM-LABELS" if state.offers("X-GM-EXT-1") => (false, true),
        other => return Err(format!("BAD {other}")),
    };
    let Token::List(names) = &args[2] else { return Err("BAD Flags come in a list".to_owned()) };
    let names: Vec<String> = names.iter().map(Token::text).collect();
    let modseq = state.next_modseq();
    let mailbox = selected(state, connection)?;
    let is_kept = |flag: &String| {
        mailbox.kept_flags.is_none_or(|kept| kept.iter().any(|kept| *kept == "\\*" || kept.eq_ignore_ascii_case(flag)))
    };
    if !labels && !names.iter().all(is_kept) {
        // Dovecot passes over a system flag the person may not set, and answers OK all the same.
        let passed_over = names.iter().all(|flag| flag.starts_with('\\'));
        return if passed_over {
            Ok(String::new())
        } else {
            Err("NO [CANNOT] No such keyword is kept here".to_owned())
        };
    }
    for (uid, message) in &mut mailbox.messages {
        if !in_set(&ranges, *uid) {
            continue;
        }
        if labels {
            gmail::store_labels(message, &names, adding);
        } else {
            for flag in &names {
                message.flags.retain(|kept| !kept.eq_ignore_ascii_case(flag));
                if adding {
                    message.flags.push(flag.clone());
                }
            }
        }
        message.modseq = modseq;
        mailbox.highest_modseq = modseq;
    }
    Ok(String::new())
}

fn copy(state: &mut State, connection: &mut Connection, args: &[Token], moving: bool, out: &mut Out) -> Done {
    let ranges = set(&args[0].text());
    let target = args[1].text();
    let (held, label) = state.filed_in(&target).ok_or("NO [TRYCREATE] No such mailbox")?;
    let modseq = state.next_modseq();
    let uidplus = state.offers("UIDPLUS");
    let from = selected(state, connection)?;
    let picked: Vec<(u32, Message)> = from
        .messages
        .iter()
        .filter(|(uid, _)| in_set(&ranges, **uid))
        .map(|(uid, message)| (*uid, message.clone()))
        .collect();
    if moving {
        let numbers: Vec<usize> =
            from.messages.keys().enumerate().filter(|(_, uid)| in_set(&ranges, **uid)).map(|(n, _)| n + 1).collect();
        for (uid, _) in &picked {
            from.remove(*uid);
        }
        from.highest_modseq = modseq;
        for number in numbers.iter().rev() {
            out.line(&format!("* {number} EXPUNGE"));
        }
    }
    let to = state.mailbox_mut(&held).ok_or("NO [TRYCREATE] No such mailbox")?;
    let mut copied = (Vec::new(), Vec::new());
    for (uid, message) in picked {
        let mut message = Message { modseq, ..message };
        if let Some(label) = label.as_ref().filter(|label| !message.labels.contains(label)) {
            message.labels.push(label.clone());
        }
        copied.0.push(uid.to_string());
        copied.1.push(to.add(message).to_string());
    }
    // Gmail names what went to a label's folder as that folder does, which isn't All Mail.
    let code = if uidplus && label.is_none() && !copied.0.is_empty() {
        format!("[COPYUID {} {} {}] ", to.validity, copied.0.join(","), copied.1.join(","))
    } else {
        String::new()
    };
    if moving && !code.is_empty() {
        out.line(&format!("* OK {code}Moved"));
        return Ok(String::new());
    }
    Ok(code)
}

fn expunge(state: &mut State, connection: &Connection, ranges: Option<&[(u32, u32)]>) -> Done {
    let modseq = state.next_modseq();
    let mailbox = selected(state, connection)?;
    let is_expunged = |(uid, message): &(&u32, &Message)| {
        ranges.is_none_or(|ranges| in_set(ranges, **uid))
            && message.flags.iter().any(|flag| flag.eq_ignore_ascii_case("\\Deleted"))
    };
    let expunged: Vec<u32> = mailbox.messages.iter().filter(is_expunged).map(|(uid, _)| *uid).collect();
    expunged.into_iter().for_each(|uid| mailbox.remove(uid));
    mailbox.highest_modseq = modseq;
    Ok(String::new())
}

fn append(state: &mut State, args: &[Token]) -> Done {
    let target = args[0].text();
    let flags = match args.get(1) {
        Some(Token::List(flags)) => flags.iter().map(Token::text).collect(),
        _ => Vec::new(),
    };
    let source = match args.last() {
        Some(Token::Text(source)) => source.clone(),
        _ => return Err("BAD A message comes last".to_owned()),
    };
    let uidplus = state.offers("UIDPLUS");
    let (held, label) = state.filed_in(&target).ok_or("NO [TRYCREATE] No such mailbox")?;
    let uid = state.file(&held, flags, None, source);
    let mailbox = state.mailbox_mut(&held).ok_or("NO [TRYCREATE] No such mailbox")?;
    if let Some(label) = label {
        if let Some(message) = mailbox.messages.get_mut(&uid) {
            message.labels.push(label);
        }
        // Gmail names the message as its label's folder does, which isn't All Mail.
        return Ok(String::new());
    }
    Ok(if uidplus { format!("[APPENDUID {} {uid}] ", mailbox.validity) } else { String::new() })
}
