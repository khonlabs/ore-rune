//! A Graph message in the store's terms. Graph describes a message by fields of its own (who wrote
//! it to whom, its subject, preview and flags), and keeps the header fields threading goes by among
//! its MAPI properties, read alongside. It never says how the message is made up: whether it carries
//! files, but not which, nor their parts. Its files are listed once it is read whole.

use std::mem;

use jiff::SignedDuration;
use ore_core::{
    Address, Attachments, Category, Change, DraftId, DraftVersion, Flags, Header, RemoteMailboxId, RemoteRef,
    ServerError, Timestamp, Traits, single_line,
};
use ore_mime::address::{message_ids, trim_references};
use ore_mime::text;
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

use super::api::{Api, query, read, segment};
use super::batch::Item;
use super::drafts::{self, ItemBody};

/// Graph's fields a message is listed by.
const FIELDS: &str = "parentFolderId,conversationId,receivedDateTime,createdDateTime,lastModifiedDateTime,subject,\
                      from,toRecipients,ccRecipients,bccRecipients,replyTo,internetMessageId,bodyPreview,\
                      hasAttachments,isRead,isDraft,changeKey,flag";

/// How long after a draft is made Exchange may go on with it by itself.
const MADE_WITHIN: SignedDuration = SignedDuration::from_mins(1);
/// The fewest bytes a second the files too large for the request that makes a draft are added to it at.
const LEAST_PACE: u64 = 32_000;

/// The MAPI properties a message is listed by besides its fields.
mod property {
    /// The Message-ID it answers (PidTagInReplyToId).
    pub const IN_REPLY_TO: &str = "String 0x1042";
    /// The conversation it continues (PidTagInternetReferences).
    pub const REFERENCES: &str = "String 0x1039";
    /// `X-Ore-Draft-ID`, which Exchange keeps among the internet header fields it was sent with.
    pub const DRAFT_ID: &str = "String {00020386-0000-0000-C000-000000000046} Name X-Ore-Draft-ID";
    /// The Message-ID it was handed over with, where Outlook sent it under one of its own.
    pub const ORIGINAL_ID: &str = "String {00020386-0000-0000-C000-000000000046} Name X-Microsoft-Original-Message-ID";
    /// How to stop a list's mail (PidTagListUnsubscribe): mail sent to many at once.
    pub const LIST_UNSUBSCRIBE: &str = "String 0x1045";

    /// `List-Id`, where Exchange keeps it among the internet header fields the message came with.
    pub const LIST_ID: &str = "String {00020386-0000-0000-C000-000000000046} Name List-Id";

    /// How many bytes Exchange keeps the message in (PidTagMessageSize): its text and its files, as
    /// they are rather than as they are sent, so somewhat fewer than its source is long.
    pub const SIZE: &str = "Integer 0x0E08";

    /// What was done with it last (PidTagLastVerbExecuted), one of [`verb`](super::verb)'s. A delta
    /// round can't be asked for it.
    pub const LAST_VERB: &str = "Integer 0x1081";
    /// The icon Outlook shows it by (PidTagIconIndex), kept in step with what was done with it last.
    pub const ICON: &str = "Integer 0x1080";

    pub const ALL: [&str; 8] =
        [IN_REPLY_TO, REFERENCES, DRAFT_ID, ORIGINAL_ID, LIST_UNSUBSCRIBE, LIST_ID, SIZE, LAST_VERB];

    /// Whether `answered` is the property `asked`: Graph writes a tag its own way in what it
    /// answers, `Integer 0xe08` for `Integer 0x0E08`.
    pub fn is_same(answered: &str, asked: &str) -> bool {
        answered.eq_ignore_ascii_case(asked)
            || match (tagged(answered), tagged(asked)) {
                (Some((answered, its_tag)), Some((asked, tag))) => {
                    its_tag == tag && answered.eq_ignore_ascii_case(asked)
                }
                _ => false,
            }
    }

    /// A property's type and its tag, when it goes by a tag.
    fn tagged(id: &str) -> Option<(&str, u32)> {
        let (kind, tag) = id.split_once(' ')?;
        let digits = tag.strip_prefix("0x").or_else(|| tag.strip_prefix("0X"))?;
        Some((kind, u32::from_str_radix(digits, 16).ok()?))
    }
}

/// What Outlook keeps as done with a message last ([MS-OXOMSG] 2.2.1.4), and the icon that goes with it
/// ([MS-OXOMSG] 2.2.1.5).
mod verb {
    pub const ANSWERED: i64 = 102;
    pub const ANSWERED_ALL: i64 = 103;
    pub const FORWARDED: i64 = 104;

    pub const ANSWERED_ICON: i64 = 261;
    pub const FORWARDED_ICON: i64 = 262;
}

/// A message as Graph describes it: as much as the request asked for of it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Message {
    pub id: String,
    #[serde(default)]
    pub parent_folder_id: Option<String>,
    #[serde(default)]
    pub conversation_id: Option<String>,
    #[serde(default)]
    pub received_date_time: Option<String>,
    #[serde(default)]
    pub sent_date_time: Option<String>,
    #[serde(default)]
    pub created_date_time: Option<String>,
    #[serde(default)]
    pub last_modified_date_time: Option<String>,
    #[serde(default)]
    pub subject: Option<String>,
    #[serde(default)]
    pub from: Option<Recipient>,
    #[serde(default, deserialize_with = "nullable")]
    pub to_recipients: Vec<Recipient>,
    #[serde(default, deserialize_with = "nullable")]
    pub cc_recipients: Vec<Recipient>,
    #[serde(default, deserialize_with = "nullable")]
    pub bcc_recipients: Vec<Recipient>,
    #[serde(default, deserialize_with = "nullable")]
    pub reply_to: Vec<Recipient>,
    #[serde(default)]
    pub internet_message_id: Option<String>,
    #[serde(default)]
    pub body_preview: Option<String>,
    #[serde(default)]
    pub has_attachments: Option<bool>,
    #[serde(default)]
    pub is_read: Option<bool>,
    #[serde(default)]
    pub is_draft: Option<bool>,
    #[serde(default)]
    pub change_key: Option<String>,
    #[serde(default)]
    pub flag: Option<FollowUp>,
    #[serde(default, deserialize_with = "nullable")]
    pub single_value_extended_properties: Vec<Property>,
    /// What it says, where that was asked for ([`drafts`]).
    #[serde(default)]
    pub body: Option<ItemBody>,
    /// What stands for all a draft says, once it was read whole ([`drafts`]).
    #[serde(skip)]
    pub says: Option<String>,
    /// Set on an entry of a delta round for a message gone from the folder: deleted, or moved out.
    #[serde(rename = "@removed", default)]
    pub removed: Option<Value>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Recipient {
    #[serde(default)]
    pub email_address: Option<EmailAddress>,
}

impl Recipient {
    /// Their address: none where Outlook has none.
    pub fn email(&self) -> Option<&str> {
        let written = self.email_address.as_ref()?.address.as_deref()?;
        Some(written.trim()).filter(|email| !email.is_empty())
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
pub(super) struct EmailAddress {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub address: Option<String>,
}

/// A message's follow-up flag.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct FollowUp {
    #[serde(default)]
    pub flag_status: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub(super) struct Property {
    pub id: String,
    #[serde(default)]
    pub value: Option<String>,
}

/// A list Graph may write as `null`, read as an empty one.
fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(deserializer: D) -> Result<T, D::Error> {
    Option::<T>::deserialize(deserializer).map(Option::unwrap_or_default)
}

impl Message {
    fn property(&self, id: &str) -> Option<&str> {
        self.single_value_extended_properties
            .iter()
            .find(|property| property::is_same(&property.id, id))
            .and_then(|property| property.value.as_deref())
    }

    /// Its flags: read, flagged for follow-up (one marked complete is no longer flagged), a draft, and
    /// answered or forwarded, whichever was done last, where its properties were asked for
    /// ([`Provider::flags_unsaid`](ore_core::Provider::flags_unsaid)).
    pub fn flags(&self) -> Flags {
        let mut flags = Flags::empty();
        if self.is_read == Some(true) {
            flags = flags.union(Flags::SEEN);
        }
        if self.is_flagged() == Some(true) {
            flags = flags.union(Flags::FLAGGED);
        }
        if self.is_draft == Some(true) {
            flags = flags.union(Flags::DRAFT);
        }
        let last = self.property(property::LAST_VERB).and_then(|verb| verb.trim().parse::<i64>().ok());
        flags.union(match last {
            Some(verb::ANSWERED | verb::ANSWERED_ALL) => Flags::ANSWERED,
            Some(verb::FORWARDED) => Flags::FORWARDED,
            _ => Flags::empty(),
        })
    }

    /// Whether it is flagged for follow-up, where that was said.
    fn is_flagged(&self) -> Option<bool> {
        Some(self.flag.as_ref()?.flag_status.as_deref()?.eq_ignore_ascii_case("flagged"))
    }

    /// What it says of how it is flagged, and of nothing else: a delta round may name of a message what
    /// changed alone.
    pub fn flags_said(&self) -> Change<RemoteMailboxId> {
        let mut said = Change { set: Flags::empty(), clear: Flags::empty(), refile: None };
        for (flag, on) in [(Flags::SEEN, self.is_read), (Flags::FLAGGED, self.is_flagged())] {
            match on {
                Some(true) => said.set = said.set.union(flag),
                Some(false) => said.clear = said.clear.union(flag),
                None => {}
            }
        }
        said
    }

    /// When it came, where that was said.
    pub fn received(&self) -> Option<Timestamp> {
        self.received_date_time.as_deref()?.parse().ok()
    }

    /// When it was sent, where that was said.
    pub fn sent(&self) -> Option<Timestamp> {
        self.sent_date_time.as_deref()?.parse().ok()
    }

    /// Which version of a draft it is, saying what it says where it was read whole: none of what is no
    /// draft.
    pub fn version(&self) -> Option<DraftVersion> {
        let version = DraftVersion::new(self.change_key.as_deref().filter(|_| self.is_draft == Some(true))?);
        Some(self.says.as_ref().map(|says| version.saying(says)).unwrap_or(version))
    }

    /// Whether it is a draft that was changed once making it was over, however long adding its files took.
    pub fn is_revised(&self) -> bool {
        let at = |said: &Option<String>| said.as_deref()?.parse::<Timestamp>().ok();
        let (Some(made), Some(changed)) = (at(&self.created_date_time), at(&self.last_modified_date_time)) else {
            return false;
        };
        let adding = i64::try_from(self.size().unwrap_or_default() / LEAST_PACE).unwrap_or(i64::MAX);
        let making = MADE_WITHIN.saturating_add(SignedDuration::from_secs(adding));
        self.is_draft == Some(true) && changed.duration_since(made) > making
    }

    /// How many bytes Exchange keeps it in, where that was said.
    fn size(&self) -> Option<u64> {
        self.property(property::SIZE)?.trim().parse().ok()
    }

    /// The folder it is filed in.
    pub fn folder(&self) -> Option<RemoteMailboxId> {
        self.parent_folder_id.as_deref().map(RemoteMailboxId::new)
    }
}

/// The fields that have Outlook keep what `set` says was done with a message as the last thing done
/// with it: none when it says nothing of that. Answered goes before forwarded, as Outlook keeps one of
/// them.
pub(super) fn done_with(set: Flags) -> Option<Value> {
    let (verb, icon) = if set.contains(Flags::ANSWERED) {
        (verb::ANSWERED, verb::ANSWERED_ICON)
    } else if set.contains(Flags::FORWARDED) {
        (verb::FORWARDED, verb::FORWARDED_ICON)
    } else {
        return None;
    };
    let kept = |id: &str, value: i64| json!({ "id": id, "value": value.to_string() });
    Some(json!({ "singleValueExtendedProperties": [kept(property::LAST_VERB, verb), kept(property::ICON, icon)] }))
}

/// What a request for a message, or a listing of messages, asks Graph for to list each: its fields,
/// and the properties beside them.
pub(super) fn listed_fields() -> Vec<(&'static str, String)> {
    selecting(FIELDS.to_owned())
}

/// [`listed_fields`], asking for the field `more` besides.
pub(super) fn listed_with(more: &str) -> Vec<(&'static str, String)> {
    selecting(format!("{FIELDS},{more}"))
}

fn selecting(fields: String) -> Vec<(&'static str, String)> {
    let properties: Vec<String> = property::ALL.iter().map(|id| format!("id eq '{id}'")).collect();
    vec![
        ("$select", fields),
        ("$expand", format!("singleValueExtendedProperties($filter={})", properties.join(" or "))),
    ]
}

/// What Graph said of messages it was asked for by their ids.
#[derive(Default)]
pub(super) struct Fetched {
    pub found: Vec<Message>,
    /// The ids of those it hasn't.
    pub missing: Vec<String>,
    /// The ids of those it wouldn't or couldn't describe, there or gone: that is about each alone, and
    /// keeps no other from being read.
    pub unsaid: Vec<String>,
}

/// The messages `ids` names, described as far as Ore lists them, many at a time in batches, the drafts
/// among them read whole ([`drafts`]).
pub(super) fn fetch(api: &Api, ids: &[String]) -> Result<Fetched, ServerError> {
    let fields = listed_fields();
    let pairs: Vec<(&str, &str)> = fields.iter().map(|(name, value)| (*name, value.as_str())).collect();
    let items: Vec<Item> =
        ids.iter().map(|id| Item::get(format!("/me/messages/{}{}", segment(id), query(&pairs)))).collect();
    let mut fetched = Fetched::default();
    for (id, answer) in ids.iter().zip(api.batch(&items)?) {
        match answer.and_then(|body| body.map(|body| read::<Message>(&body)).transpose()) {
            Ok(Some(message)) => fetched.found.push(message),
            Ok(None) => fetched.missing.push(id.clone()),
            Err(_) => fetched.unsaid.push(id.clone()),
        }
    }
    let mut listed: Vec<&mut Message> = fetched.found.iter_mut().filter(|m| m.is_draft == Some(true)).collect();
    let ids: Vec<String> = listed.iter().map(|draft| draft.id.clone()).collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    for (draft, whole) in listed.iter_mut().zip(drafts::read_whole(api, &ids)?) {
        **draft = whole.ok().flatten().unwrap_or_else(|| mem::take(draft));
    }
    Ok(fetched)
}

/// The header Ore lists `message` by, filed in `folder`. Outlook dates what it keeps; one it says no
/// date of came when it was made, or long ago: listed so, it holds up no other.
pub(super) fn header(message: &Message, folder: RemoteMailboxId) -> Header {
    let made = || message.created_date_time.as_deref()?.parse().ok();
    let received = message.received().or_else(made).unwrap_or(Timestamp::UNIX_EPOCH);
    let preview = message.body_preview.as_deref().map(|preview| text::snippet(preview, text::PREVIEW_LEN));
    let first_id = |raw: Option<&str>| raw.and_then(|raw| message_ids(raw).into_iter().next());
    let from = message.from.as_ref().and_then(address).unwrap_or_default();
    let subject = message.subject.as_deref().map(single_line).unwrap_or_default();
    // Outlook sorts by Focused and Other, not by Gmail's categories: Ore guesses them, from what
    // Graph says of how the message was sent.
    let traits = Traits { bulk: message.property(property::LIST_UNSUBSCRIBE).is_some(), ..Traits::default() };
    let category = Category::guess(&from, &subject, traits);
    Header {
        reference: RemoteRef::new(message.id.as_str()),
        mailboxes: vec![folder],
        from,
        to: addresses(&message.to_recipients),
        cc: addresses(&message.cc_recipients),
        bcc: addresses(&message.bcc_recipients),
        reply_to: addresses(&message.reply_to),
        subject,
        preview: preview.unwrap_or_default(),
        received,
        flags: message.flags(),
        message_id: first_id(message.internet_message_id.as_deref()),
        original_message_id: first_id(message.property(property::ORIGINAL_ID)),
        in_reply_to: first_id(message.property(property::IN_REPLY_TO)),
        references: message.property(property::REFERENCES).map(message_ids).map(trim_references).unwrap_or_default(),
        thread_hint: message.conversation_id.clone(),
        size: message.size(),
        list_id: message.property(property::LIST_ID).map(single_line).filter(|id| !id.trim().is_empty()),
        attachments: Attachments::Unlisted { files: message.has_attachments == Some(true) },
        draft_id: message.property(property::DRAFT_ID).map(str::trim).filter(|id| !id.is_empty()).map(DraftId::new),
        version: message.version(),
        revised: message.is_revised(),
        category,
    }
}

fn addresses(recipients: &[Recipient]) -> Vec<Address> {
    recipients.iter().filter_map(address).collect()
}

/// `recipient` as an address: without its name when that is only the address again. None without
/// an address.
fn address(recipient: &Recipient) -> Option<Address> {
    let (written, email) = (recipient.email_address.as_ref()?, recipient.email()?);
    let name = written.name.as_deref().map(single_line).map(|name| name.trim().to_owned()).unwrap_or_default();
    Some(if name.eq_ignore_ascii_case(email) { Address::email(email) } else { Address::new(name, email) })
}

#[cfg(test)]
mod tests;
