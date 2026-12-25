//! Drafts read whole, for one written on elsewhere to be told from the copy Ore uploaded. Outlook
//! changes a draft in place: written on, or sent, it goes by the id it had. Its `changeKey` is another
//! whenever anything of it changes, were it how it is flagged or something Exchange does itself after
//! making one, and a listing says only how its text starts. So the version of a draft read whole says
//! besides its key what the draft says ([`DraftVersion::saying`]): whom it goes to, its subject, its
//! text without how that is set, and its files.

use ore_core::{DraftVersion, SavedCopy, ServerError, Wording};
use ore_mime::text;
use serde::Deserialize;

use super::api::{Api, Outcome, Page, query, read, segment};
use super::batch::Item;
use super::making::MadeDraft;
use super::messages::{Message, Recipient, header, listed_with};

/// What a message says, in the form it is kept in.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ItemBody {
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
}

/// A file a draft carries.
#[derive(Deserialize)]
struct File {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    size: Option<u64>,
}

/// What came of reading each of the messages `ids` names whole, with what it says: none for one Outlook
/// hasn't.
pub(super) fn read_whole(api: &Api, ids: &[&str]) -> Result<Vec<Result<Option<Message>, ServerError>>, ServerError> {
    let fields = listed_with("body");
    let fields: Vec<(&str, &str)> = fields.iter().map(|(name, value)| (*name, value.as_str())).collect();
    let items = ids.iter().flat_map(|id| {
        let path = format!("/me/messages/{}", segment(id));
        let files = Item::get(format!("{path}/attachments{}", query(&[("$select", "name,size")])));
        [Item::get(format!("{path}{}", query(&fields))), files]
    });
    let mut answers = api.batch(&items.collect::<Vec<_>>())?.into_iter();
    let mut messages = Vec::new();
    while let (Some(message), Some(files)) = (answers.next(), answers.next()) {
        let whole = |message: Vec<u8>| read(&message).map(|message| told(api, message, files));
        messages.push(message.and_then(|message| message.map(whole).transpose()));
    }
    Ok(messages)
}

/// `message` with what it says, where its files, which `files` starts to list, could be read too.
fn told(api: &Api, mut message: Message, files: Outcome) -> Message {
    let files = files.ok().flatten().and_then(|files| read::<Page<File>>(&files).ok());
    let files = files.and_then(|files| api.list_on(files, usize::MAX).ok());
    message.says = files.map(|files| says(&message, &files));
    message
}

/// `message`, as Outlook answered that it made it, with what it says, where it carries no file. Whether it
/// does, as Outlook says it, leaves out the pictures its text shows
/// (<https://learn.microsoft.com/en-us/graph/api/resources/message>).
fn told_alone(mut message: Message) -> Message {
    let text = message.body.as_ref().and_then(|body| body.content.as_deref()).unwrap_or_default();
    if message.has_attachments == Some(false) && !text.contains("cid:") {
        message.says = Some(says(&message, &[]));
    }
    message
}

/// What stands for all `message` says, carrying `files`: the same for two that say the same.
fn says(message: &Message, files: &[File]) -> String {
    let mut said = String::new();
    let mut say = |part: &str| said.extend([part, "\n"]);
    for recipients in [&message.to_recipients, &message.cc_recipients, &message.bcc_recipients] {
        recipients.iter().filter_map(Recipient::email).for_each(&mut say);
        say("");
    }
    say(message.subject.as_deref().unwrap_or_default());
    say(&text_of(message.body.as_ref()));
    for File { name, size } in files {
        say(&format!("{} {}", name.as_deref().unwrap_or_default(), size.unwrap_or_default()));
    }
    format!("{:016x}", fnv_1a(said.as_bytes()))
}

/// The words of `body`, one space between each: how Exchange sets them may change without anyone
/// having written on.
fn text_of(body: Option<&ItemBody>) -> String {
    let Some(content) = body.and_then(|body| body.content.as_deref()) else { return String::new() };
    let is_html =
        body.and_then(|body| body.content_type.as_deref()).is_some_and(|kind| kind.eq_ignore_ascii_case("html"));
    let text = if is_html { text::plain_text(content) } else { content.to_owned() };
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The FNV-1a hash of `bytes`: it is kept from one Ore to the next, which the standard library's isn't
/// made for.
fn fnv_1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

/// `made`, the copy of a draft Outlook has just made, as it keeps it. Whether it can be read back or not, it
/// was made, and says what Outlook answered then: nothing known of it, one written on elsewhere before Ore
/// hears of it again would pass for what Ore uploaded.
pub(super) fn as_saved(api: &Api, made: MadeDraft) -> SavedCopy {
    let MadeDraft { name: reference, answered } = made;
    let read = read_whole(api, &[reference.as_str()]).ok().and_then(|mut read| read.pop()?.ok()?);
    let kept = read.or_else(|| answered.map(told_alone));
    match kept.and_then(|message| Some(header(&message, message.folder()?))) {
        Some(header) => SavedCopy { reference, wording: Some(Wording::of(&header)), version: header.version },
        None => reference.into(),
    }
}

/// Whether `message`, read whole, is a draft still, saying what it said in version `known`; where that isn't
/// known, one never changed since it was made. None where Outlook wouldn't say now all that it carries.
pub(super) fn is_as_known(message: &Message, known: Option<&DraftVersion>) -> Option<bool> {
    match (message.version(), known) {
        (None, _) => Some(false),
        (Some(_), None) => Some(!message.is_revised()),
        (Some(version), Some(known)) => version.says_as(known).or_else(|| message.says.as_ref().map(|_| false)),
    }
}

#[cfg(test)]
mod tests;
