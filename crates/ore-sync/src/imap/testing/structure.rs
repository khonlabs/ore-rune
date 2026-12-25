//! A message's MIME tree as a [`TestServer`](super::TestServer) describes it (BODYSTRUCTURE), written
//! as RFC 3501 §9 has servers write it: a multipart's parts, and the addresses of an attached
//! message's envelope, run together with no space between them.

use ore_core::Address;
use ore_mime::message::HeaderSummary;
use ore_mime::part::{self, Part};

/// A structure no client can read, as a server that drops an empty value writes it: which of the strings
/// are names, and which values, is anyone's guess.
pub(super) const UNREADABLE: &str = r#"("TEXT" "PLAIN" ("CHARSET" "NAME" "plan.txt") NIL NIL "7BIT" 12 1)"#;

/// `part` as iCloud describes it: a quote in a string as it is, and nothing but a space where a list would
/// end with parameters it hasn't.
pub(super) fn loosely(part: &Part<'_>) -> String {
    let written = structure(part).replace("\\\"", "\"");
    ["INLINE", "ATTACHMENT", "inline", "attachment"]
        .iter()
        .fold(written, |written, value| written.replace(&format!("(\"{value}\" NIL)"), &format!("(\"{value}\" )")))
}

/// `part` as BODYSTRUCTURE describes it, the tree inside an attached message included.
pub(super) fn structure(part: &Part<'_>) -> String {
    if part.is_multipart() {
        let parts: String = part.children.iter().map(structure).collect();
        let subtype = part.mime_type().trim_start_matches("multipart/");
        let params =
            parameters(&[("BOUNDARY", part.content_type.get("boundary")), ("START", part.content_type.get("start"))]);
        return format!("({parts} {} {params})", quoted(subtype));
    }
    let (kind, subtype) = part.mime_type().split_once('/').unwrap_or(("text", "plain"));
    let params = parameters(&[("CHARSET", part.charset()), ("NAME", part.content_type.get("name"))]);
    let id = nstring(part.headers.get("Content-ID"));
    let encoding = part.headers.get("Content-Transfer-Encoding").unwrap_or("7BIT");
    let mut fields =
        format!("{} {} {params} {id} NIL {} {}", quoted(kind), quoted(subtype), quoted(encoding), part.body.len());
    let lines = part.body.iter().filter(|&&byte| byte == b'\n').count();
    if kind == "text" {
        fields += &format!(" {lines}");
    } else if part.mime_type() == "message/rfc822" {
        let attached = part::parse(&part.body);
        fields += &format!(" {} {} {lines}", envelope(&attached), structure(&attached));
    }
    let disposition = part.disposition.as_ref().map_or_else(
        || "NIL".to_owned(),
        |disposition| {
            format!("({} {})", quoted(&disposition.value), parameters(&[("FILENAME", disposition.get("filename"))]))
        },
    );
    format!("({fields} NIL {disposition} NIL NIL)")
}

/// `message`'s envelope: its date and subject, who it is from and for, and the ids it names.
fn envelope(message: &Part<'_>) -> String {
    let summary = HeaderSummary::new(&message.headers);
    let field = |name: &str| nstring(message.headers.get(name));
    let from = addresses(&summary.from);
    let answered = if summary.reply_to.is_empty() { from.clone() } else { addresses(&summary.reply_to) };
    let people = [&from, &from, &answered, &addresses(&summary.to), &addresses(&summary.cc), &addresses(&summary.bcc)]
        .map(String::as_str)
        .join(" ");
    format!("({} {} {people} {} {})", field("Date"), field("Subject"), field("In-Reply-To"), field("Message-ID"))
}

fn addresses(people: &[Address]) -> String {
    let written = people.iter().map(|person| {
        let (user, host) = person.email.split_once('@').unwrap_or((&person.email, ""));
        let name = nstring(Some(person.name.as_str()).filter(|name| !name.is_empty()));
        format!("({name} NIL {} {})", quoted(user), quoted(host))
    });
    if people.is_empty() { "NIL".to_owned() } else { format!("({})", written.collect::<String>()) }
}

fn parameters(params: &[(&str, Option<&str>)]) -> String {
    let written: Vec<String> = params
        .iter()
        .filter_map(|(name, value)| Some(format!("{} {}", quoted(name), quoted(value.as_ref()?))))
        .collect();
    if written.is_empty() { "NIL".to_owned() } else { format!("({})", written.join(" ")) }
}

fn nstring(text: Option<&str>) -> String {
    text.map_or_else(|| "NIL".to_owned(), quoted)
}

/// `text` as an IMAP string: quoted, or a literal when it isn't plain ASCII.
pub(super) fn quoted(text: &str) -> String {
    if text.bytes().all(|byte| (0x20..0x7f).contains(&byte)) {
        format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        format!("{{{}}}\r\n{text}", text.len())
    }
}
