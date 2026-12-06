//! What a [`TestServer`](super::TestServer) answers each command with, as RFC 3501 and the
//! extensions it offers say.

use jiff::tz::TimeZone;
use ore_mime::part::{self, Part};
use ore_mime::transfer::decode_base64;

use super::connection::{Connection, Token};
use super::{Idle, Message, State};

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
    let done = match name.as_str() {
        "CAPABILITY" => {
            out.line(&format!("* CAPABILITY {}", state.capabilities.join(" ")));
            Ok(String::new())
        }
        "AUTHENTICATE" => sign_in_plain(state, args),
        "LOGIN" => sign_in(state, &args[0].text(), &args[1].text()),
        "LIST" => {
            let pattern = args.get(1).map(Token::text).unwrap_or_default();
            for mailbox in state.mailboxes.iter().filter(|mailbox| pattern == "*" || mailbox.is(&pattern)) {
                out.line(&format!("* LIST ({}) \"/\" \"{}\"", mailbox.attributes.join(" "), mailbox.name));
            }
            Ok(String::new())
        }
        "SELECT" => select(state, connection, &args[0].text(), &mut out).map(|()| "[READ-WRITE] ".to_owned()),
        "EXAMINE" => select(state, connection, &args[0].text(), &mut out).map(|()| "[READ-ONLY] ".to_owned()),
        "UID SEARCH" => search(state, connection, args, &mut out),
        "UID FETCH" => fetch(state, connection, args, &mut out),
        "UID STORE" => store(state, connection, args),
        "UID MOVE" if state.offers("MOVE") => copy(state, connection, args, true, &mut out),
        "UID COPY" => copy(state, connection, args, false, &mut out),
        "UID EXPUNGE" if state.offers("UIDPLUS") => expunge(state, connection, Some(&set(&args[0].text()))),
        "EXPUNGE" => expunge(state, connection, None),
        "APPEND" => append(state, args),
        "NOOP" => Ok(String::new()),
        "LOGOUT" => {
            out.line("* BYE Logging out");
            connection.close();
            Ok(String::new())
        }
        _ => Err(format!("BAD {name} isn’t a command here")),
    };
    match done {
        Ok(code) => out.line(&format!("{tag} OK {code}Done")),
        Err(refusal) => out.line(&format!("{tag} {refusal}")),
    }
    out.bytes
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
    if username == state.username && password == state.password {
        Ok(String::new())
    } else {
        Err("NO [AUTHENTICATIONFAILED] Invalid credentials".to_owned())
    }
}

fn select(state: &State, connection: &mut Connection, name: &str, out: &mut Out) -> Result<(), String> {
    connection.selected = None;
    let mailbox = state.mailbox(name).ok_or("NO [NONEXISTENT] No such mailbox")?;
    out.line("* FLAGS (\\Seen \\Answered \\Flagged \\Deleted \\Draft $Forwarded)");
    out.line(&format!("* {} EXISTS", mailbox.messages.len()));
    out.line(&format!("* OK [UIDVALIDITY {}] UIDs valid", mailbox.validity));
    out.line(&format!("* OK [UIDNEXT {}] Predicted next UID", mailbox.next_uid));
    if state.offers("CONDSTORE") {
        out.line(&format!("* OK [HIGHESTMODSEQ {}] Highest", mailbox.highest_modseq));
    }
    connection.selected = Some(mailbox.name.clone());
    Ok(())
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
        connection
            .selected
            .as_deref()
            .is_some_and(|selected| state.mailbox(mailbox).is_some_and(|m| m.name == selected))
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
            if let Some(number) = number {
                out.line(&format!("* {number} EXPUNGE"));
            }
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

fn selected<'s>(state: &'s mut State, connection: &Connection) -> Result<&'s mut super::Mailbox, String> {
    let name = connection.selected.clone().ok_or("BAD No mailbox is chosen")?;
    state.mailbox_mut(&name).ok_or_else(|| "NO [NONEXISTENT] The mailbox is gone".to_owned())
}

fn search(state: &mut State, connection: &Connection, args: &[Token], out: &mut Out) -> Done {
    let mailbox = selected(state, connection)?;
    let mut found: Vec<u32> = mailbox.messages.keys().copied().collect();
    let mut keys = args.iter();
    while let Some(key) = keys.next() {
        match key.text().to_ascii_uppercase().as_str() {
            "ALL" => {}
            "UID" => {
                let ranges = set(&keys.next().map(Token::text).unwrap_or_default());
                found.retain(|&uid| in_set(&ranges, uid));
            }
            "HEADER" => {
                let field = keys.next().map(Token::text).unwrap_or_default();
                let value = keys.next().map(Token::text).unwrap_or_default().to_ascii_lowercase();
                found.retain(|uid| {
                    let fields = header_fields(&mailbox.messages[uid].source, &[field.as_str()]);
                    String::from_utf8_lossy(&fields).to_ascii_lowercase().contains(&value)
                });
            }
            other => return Err(format!("BAD Ore’s test server doesn’t search by {other}")),
        }
    }
    let uids: String = found.iter().map(|uid| format!(" {uid}")).collect();
    out.line(&format!("* SEARCH{uids}"));
    Ok(String::new())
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
    let mailbox = selected(state, connection)?;
    for (number, (uid, message)) in mailbox.messages.iter().enumerate() {
        if !in_set(&ranges, *uid) || changed_since.is_some_and(|since| message.modseq <= since) {
            continue;
        }
        let mut line = format!("* {} FETCH (", number + 1).into_bytes();
        for (index, item) in items.iter().enumerate() {
            if index > 0 {
                line.push(b' ');
            }
            line.extend(fetch_item(*uid, message, item));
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

fn fetch_item(uid: u32, message: &Message, item: &str) -> Vec<u8> {
    let upper = item.to_ascii_uppercase();
    match upper.as_str() {
        "UID" => format!("UID {uid}").into_bytes(),
        "FLAGS" => format!("FLAGS ({})", message.flags.join(" ")).into_bytes(),
        "INTERNALDATE" => {
            let date = message.date.to_zoned(TimeZone::UTC).strftime("%d-%b-%Y %H:%M:%S +0000");
            format!("INTERNALDATE \"{date}\"").into_bytes()
        }
        "RFC822.SIZE" => format!("RFC822.SIZE {}", message.source.len()).into_bytes(),
        "BODYSTRUCTURE" => format!("BODYSTRUCTURE {}", structure(&part::parse(&message.source))).into_bytes(),
        _ => {
            let Some(section) = upper.strip_prefix("BODY.PEEK[").or_else(|| upper.strip_prefix("BODY[")) else {
                return format!("{item} NIL").into_bytes();
            };
            let (section, partial) = section.split_once(']').unwrap_or((section, ""));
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

/// `part` as BODYSTRUCTURE describes it.
fn structure(part: &Part<'_>) -> String {
    if part.is_multipart() {
        let parts: String = part.children.iter().map(structure).collect();
        let subtype = part.mime_type().trim_start_matches("multipart/");
        let params =
            parameters(&[("BOUNDARY", part.content_type.get("boundary")), ("START", part.content_type.get("start"))]);
        return format!("({parts} {} {params})", quoted(subtype));
    }
    let (kind, subtype) = part.mime_type().split_once('/').unwrap_or(("text", "plain"));
    let params = parameters(&[("CHARSET", part.charset()), ("NAME", part.content_type.get("name"))]);
    let id = part.headers.get("Content-ID").map_or_else(|| "NIL".to_owned(), quoted);
    let encoding = part.headers.get("Content-Transfer-Encoding").unwrap_or("7BIT");
    let mut fields =
        format!("{} {} {params} {id} NIL {} {}", quoted(kind), quoted(subtype), quoted(encoding), part.body.len());
    if kind == "text" {
        fields += &format!(" {}", part.body.iter().filter(|&&byte| byte == b'\n').count());
    } else if part.mime_type() == "message/rfc822" {
        fields += " NIL (\"TEXT\" \"PLAIN\" NIL NIL NIL \"7BIT\" 0 0) 0";
    }
    let disposition = part.disposition.as_ref().map_or_else(
        || "NIL".to_owned(),
        |disposition| {
            format!("({} {})", quoted(&disposition.value), parameters(&[("FILENAME", disposition.get("filename"))]))
        },
    );
    format!("({fields} NIL {disposition} NIL NIL)")
}

fn parameters(params: &[(&str, Option<&str>)]) -> String {
    let written: Vec<String> = params
        .iter()
        .filter_map(|(name, value)| Some(format!("{} {}", quoted(name), quoted(value.as_ref()?))))
        .collect();
    if written.is_empty() { "NIL".to_owned() } else { format!("({})", written.join(" ")) }
}

/// `text` as an IMAP string: quoted, or a literal when it isn't plain ASCII.
fn quoted(text: &str) -> String {
    if text.bytes().all(|byte| (0x20..0x7f).contains(&byte)) {
        format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        format!("{{{}}}\r\n{text}", text.len())
    }
}

fn store(state: &mut State, connection: &Connection, args: &[Token]) -> Done {
    let ranges = set(&args[0].text());
    let adding = match args[1].text().to_ascii_uppercase().as_str() {
        "+FLAGS.SILENT" | "+FLAGS" => true,
        "-FLAGS.SILENT" | "-FLAGS" => false,
        other => return Err(format!("BAD {other}")),
    };
    let Token::List(flags) = &args[2] else { return Err("BAD Flags come in a list".to_owned()) };
    let flags: Vec<String> = flags.iter().map(Token::text).collect();
    let modseq = state.next_modseq();
    let mailbox = selected(state, connection)?;
    for (uid, message) in &mut mailbox.messages {
        if !in_set(&ranges, *uid) {
            continue;
        }
        for flag in &flags {
            message.flags.retain(|kept| !kept.eq_ignore_ascii_case(flag));
            if adding {
                message.flags.push(flag.clone());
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
            from.messages.remove(uid);
        }
        from.highest_modseq = modseq;
        for number in numbers.iter().rev() {
            out.line(&format!("* {number} EXPUNGE"));
        }
    }
    let to = state.mailbox_mut(&target).ok_or("NO [TRYCREATE] No such mailbox")?;
    let mut copied = (Vec::new(), Vec::new());
    for (uid, message) in picked {
        copied.0.push(uid.to_string());
        copied.1.push(to.add(Message { modseq, ..message }).to_string());
    }
    let code = if uidplus && !copied.0.is_empty() {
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
    mailbox.messages.retain(|uid, message| {
        let named = ranges.is_none_or(|ranges| in_set(ranges, *uid));
        !(named && message.flags.iter().any(|flag| flag.eq_ignore_ascii_case("\\Deleted")))
    });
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
    let modseq = state.next_modseq();
    let uidplus = state.offers("UIDPLUS");
    let mailbox = state.mailbox_mut(&target).ok_or("NO [TRYCREATE] No such mailbox")?;
    let date = ore_core::Timestamp::from_second(1_790_000_000 + i64::from(mailbox.next_uid)).unwrap_or_default();
    let uid = mailbox.add(Message { flags, modseq, date, source });
    Ok(if uidplus { format!("[APPENDUID {} {uid}] ", mailbox.validity) } else { String::new() })
}
