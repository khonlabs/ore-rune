//! (Tests only.) Messages and folders as the Outlook in memory describes them: the fields a
//! request selects, every one it can when it selects none, and the MAPI properties it expands.

use ore_core::{Address, Timestamp};
use ore_mime::headers::Headers;
use ore_mime::message::{HeaderSummary, ParsedMessage};
use ore_mime::part::header_boundary;
use ore_mime::text::plain_text;
use serde_json::{Map, Value, json};

use super::{Folder, Kept, State, conversation};
use crate::web::testing::Query;

/// `X-Ore-Draft-ID` as Exchange names it.
const DRAFT_ID: &str = "String {00020386-0000-0000-C000-000000000046} Name X-Ore-Draft-ID";

/// What of a message a request asks for.
pub(super) struct Asked<'q> {
    /// The fields of `$select`; every one, for none.
    fields: Option<Vec<&'q str>>,
    /// What `$expand` asks for.
    expand: Option<&'q str>,
}

impl<'q> Asked<'q> {
    pub fn by(query: &'q Query) -> Self {
        Self { fields: query.get("$select").map(|fields| fields.split(',').collect()), expand: query.get("$expand") }
    }

    /// Whether it asks for `field`.
    pub fn names(&self, field: &str) -> bool {
        self.fields.as_ref().is_none_or(|fields| fields.contains(&field))
    }

    /// The whole of it but its properties: what Graph answers changing or making one.
    pub fn whole() -> Self {
        Self { fields: None, expand: None }
    }
}

/// `at` as Graph writes when a message came: in whole seconds, whatever it keeps.
fn written(at: Timestamp) -> String {
    Timestamp::from_second(at.as_second()).unwrap().to_string()
}

impl State {
    /// Message `id` as Graph describes it, with what `asked` asks for of it: its id always.
    pub fn describe(&self, id: &str, asked: &Asked) -> Option<Value> {
        let kept = self.messages.get(id)?;
        let mut described = json!({ "@odata.type": "#microsoft.graph.message", "id": id });
        let mut fields = self.fields(id, kept);
        if ["body", "bodyPreview"].iter().any(|field| asked.names(field)) {
            fields.extend(text(kept));
        }
        for (name, value) in fields {
            if asked.names(&name) {
                described[name.as_str()] = value;
            }
        }
        if let Some(expand) = asked.expand {
            described["singleValueExtendedProperties"] = Value::Array(properties(kept, expand));
        }
        Some(described)
    }

    fn fields(&self, id: &str, kept: &Kept) -> Map<String, Value> {
        let summary = HeaderSummary::of_message(&kept.source);
        let recipient =
            |address: &Address| json!({ "emailAddress": { "name": address.name, "address": address.email } });
        let recipients = |addresses: &[Address]| addresses.iter().map(recipient).collect::<Vec<_>>();
        let version = self.version(id);
        let fields = json!({
            "parentFolderId": kept.folder,
            "conversationId": conversation(&kept.source),
            "receivedDateTime": written(kept.received),
            "sentDateTime": written(kept.sent()),
            "createdDateTime": written(self.created(id)),
            "lastModifiedDateTime": written(self.modified(id)),
            "subject": summary.subject,
            "from": summary.from.first().map(recipient),
            "toRecipients": recipients(&summary.to),
            "ccRecipients": recipients(&summary.cc),
            "bccRecipients": recipients(&summary.bcc),
            "replyTo": recipients(&summary.reply_to),
            "internetMessageId": summary.message_id.as_ref().map(|id| format!("<{id}>")),
            "hasAttachments": summary.likely_has_attachments || !kept.files.is_empty(),
            "isRead": kept.read,
            "isDraft": kept.draft,
            "changeKey": version,
            "flag": { "flagStatus": if kept.flagged { "flagged" } else { "notFlagged" } },
        });
        object(fields)
    }

    /// Folder `folder` as Graph describes it.
    pub fn describe_folder(&self, folder: &Folder) -> Value {
        let held = self.messages.values().filter(|kept| kept.folder == folder.id);
        let (total, unread) = held.fold((0, 0), |(total, unread), kept| (total + 1, unread + u64::from(!kept.read)));
        let children = self.folders.iter().filter(|child| child.parent.as_ref() == Some(&folder.id) && !child.hidden);
        let mut described = json!({
            "id": folder.id,
            "displayName": folder.name,
            "parentFolderId": folder.parent,
            "childFolderCount": children.count(),
            "totalItemCount": total,
            "unreadItemCount": unread,
        });
        if folder.searches {
            described["@odata.type"] = json!("#microsoft.graph.mailSearchFolder");
        }
        described
    }
}

/// What `kept` says: how its text starts, and all of it.
fn text(kept: &Kept) -> Map<String, Value> {
    let body = ParsedMessage::parse(&kept.source).body().clone();
    let text = body.text.clone().or_else(|| body.html.as_deref().map(plain_text)).unwrap_or_default();
    let (kind, content) = body.html.map_or(("text", body.text), |html| ("html", Some(html)));
    object(json!({
        "bodyPreview": text.trim().chars().take(255).collect::<String>(),
        "body": { "contentType": kind, "content": content.unwrap_or_default() },
    }))
}

fn object(fields: Value) -> Map<String, Value> {
    let Value::Object(fields) = fields else { unreachable!("an object is written") };
    fields
}

/// The MAPI properties of `kept` that `expand` asks for, each named the way Graph writes it back.
fn properties(kept: &Kept, expand: &str) -> Vec<Value> {
    let summary = HeaderSummary::of_message(&kept.source);
    let header = Headers::parse(&kept.source[..header_boundary(&kept.source).0]);
    let bracketed = |ids: &[String]| ids.iter().map(|id| format!("<{id}>")).collect::<Vec<_>>().join(" ");
    let kept_ones = [
        ("String 0x1042", "String 0x1042", summary.in_reply_to.as_ref().map(|id| format!("<{id}>"))),
        ("String 0x1039", "String 0x1039", (!summary.references.is_empty()).then(|| bracketed(&summary.references))),
        (DRAFT_ID, DRAFT_ID, summary.draft_id.clone().filter(|_| kept.names_draft)),
        ("String 0x1045", "String 0x1045", header.get("List-Unsubscribe").map(str::to_owned)),
        (
            "String {00020386-0000-0000-C000-000000000046} Name List-Id",
            "String {00020386-0000-0000-C000-000000000046} Name List-Id",
            summary.list_id.clone(),
        ),
        ("Integer 0x0E08", "Integer 0xe08", Some(kept.size().to_string())),
        ("Integer 0x0E07", "Integer 0xe07", Some(message_flags(kept).to_string())),
        ("Integer 0x1081", "Integer 0x1081", kept.verb.map(|verb| verb.to_string())),
    ];
    let asked = |name: &str| expand.contains(&format!("id eq '{name}'"));
    kept_ones
        .into_iter()
        .filter(|(name, ..)| asked(name))
        .filter_map(|(_, written, value)| value.map(|value| json!({ "id": written, "value": value })))
        .collect()
}

/// Where `kept` stands, as Exchange keeps it (PidTagMessageFlags): read, handed in to be sent, not sent.
fn message_flags(kept: &Kept) -> i64 {
    i64::from(kept.read) | i64::from(kept.submitted) << 2 | i64::from(kept.draft) << 3
}
