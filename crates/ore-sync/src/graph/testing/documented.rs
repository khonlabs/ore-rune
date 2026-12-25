//! (Tests only.) What Microsoft documents of each request Ore makes of Graph: its method and path, the
//! permissions any of which allows it, what its query may ask, and what its body may say. The Outlook in
//! memory holds every request against it ([`hold`]), those within a batch too, so that a test has Ore ask
//! nothing that no page describes: a property misspelt, an option a list doesn't take, a permission the
//! person was never asked for. Each page is at `https://learn.microsoft.com/en-us/graph/api/`.

use std::collections::BTreeSet;

use ore_net::{Method, Request};
use serde_json::{Map, Value};

use crate::graph::SCOPES;
use crate::graph::api::ROOT;
use crate::web::testing::Query;

/// A request one of Microsoft's pages describes.
struct Documented {
    page: &'static str,
    method: Method,
    /// Its path under Graph's root, `{}` standing for an id or the name Graph knows a folder by.
    path: &'static str,
    allowed_by: &'static [&'static str],
    /// What its query may hold: OData's options, and the marks of a link Graph handed out.
    options: &'static [&'static str],
    /// The properties of what it answers, which its query may name.
    of: &'static [&'static str],
    says: Says,
}

/// What a request carries.
#[derive(Clone, Copy)]
enum Says {
    Nothing,
    /// These fields of JSON, those within an object written after it (`flag/flagStatus`).
    Fields(&'static [&'static str]),
    /// RFC 5322 source, base64-encoded, sent as `text/plain`.
    Mime,
}

const READ: &[&str] = &["Mail.ReadBasic", "Mail.Read", "Mail.ReadWrite"];
const WRITE: &[&str] = &["Mail.ReadWrite"];

const LIST: &[&str] = &["$select", "$expand", "$filter", "$orderby", "$search", "$top", "$skip"];
const ONE: &[&str] = &["$select", "$expand"];
const ROUND: &[&str] = &["$select", "$expand", "$filter", "$orderby", "$top", "$skiptoken", "$deltatoken"];

/// `resources/message`, with what `resources/outlookitem` gives it.
const MESSAGE: &[&str] = &[
    "bccRecipients",
    "body",
    "bodyPreview",
    "categories",
    "ccRecipients",
    "changeKey",
    "conversationId",
    "conversationIndex",
    "createdDateTime",
    "flag",
    "from",
    "hasAttachments",
    "id",
    "importance",
    "inferenceClassification",
    "internetMessageHeaders",
    "internetMessageId",
    "isDeliveryReceiptRequested",
    "isDraft",
    "isRead",
    "isReadReceiptRequested",
    "lastModifiedDateTime",
    "parentFolderId",
    "receivedDateTime",
    "replyTo",
    "sender",
    "sentDateTime",
    "subject",
    "toRecipients",
    "uniqueBody",
    "webLink",
];
/// `resources/mailfolder`.
const FOLDER: &[&str] =
    &["childFolderCount", "displayName", "id", "isHidden", "parentFolderId", "totalItemCount", "unreadItemCount"];
/// `resources/attachment`.
const ATTACHMENT: &[&str] = &["contentType", "id", "isInline", "lastModifiedDateTime", "name", "size"];

/// The paths whose answers name no message or folder, or say of what kind the names in them are.
const SAY_THEIR_NAMES: [&str; 2] = ["/me", "/me/translateExchangeIds"];

/// Every request Ore makes of Graph.
const REQUESTS: &[Documented] = &[
    Documented {
        page: "user-get",
        method: Method::Get,
        path: "/me",
        allowed_by: &["User.Read"],
        options: &["$select"],
        of: &["displayName", "id", "mail", "userPrincipalName"],
        says: Says::Nothing,
    },
    Documented {
        page: "user-translateexchangeids",
        method: Method::Post,
        path: "/me/translateExchangeIds",
        allowed_by: &["User.ReadBasic", "User.Read", "User.ReadWrite"],
        options: &[],
        of: &[],
        says: Says::Fields(&["inputIds", "sourceIdType", "targetIdType"]),
    },
    Documented {
        page: "user-list-mailfolders",
        method: Method::Get,
        path: "/me/mailFolders",
        allowed_by: READ,
        options: LIST,
        of: FOLDER,
        says: Says::Nothing,
    },
    Documented {
        page: "user-post-mailfolders",
        method: Method::Post,
        path: "/me/mailFolders",
        allowed_by: WRITE,
        options: &[],
        of: FOLDER,
        says: Says::Fields(&["displayName", "isHidden"]),
    },
    Documented {
        page: "mailfolder-get",
        method: Method::Get,
        path: "/me/mailFolders/{}",
        allowed_by: READ,
        options: ONE,
        of: FOLDER,
        says: Says::Nothing,
    },
    Documented {
        page: "mailfolder-list-childfolders",
        method: Method::Get,
        path: "/me/mailFolders/{}/childFolders",
        allowed_by: READ,
        options: LIST,
        of: FOLDER,
        says: Says::Nothing,
    },
    Documented {
        page: "mailfolder-list-messages",
        method: Method::Get,
        path: "/me/mailFolders/{}/messages",
        allowed_by: READ,
        options: LIST,
        of: MESSAGE,
        says: Says::Nothing,
    },
    Documented {
        page: "message-delta",
        method: Method::Get,
        path: "/me/mailFolders/{}/messages/delta",
        allowed_by: READ,
        options: ROUND,
        of: MESSAGE,
        says: Says::Nothing,
    },
    Documented {
        page: "user-post-messages",
        method: Method::Post,
        path: "/me/mailFolders/{}/messages",
        allowed_by: WRITE,
        options: &[],
        of: MESSAGE,
        says: Says::Mime,
    },
    Documented {
        page: "user-list-messages",
        method: Method::Get,
        path: "/me/messages",
        allowed_by: READ,
        options: LIST,
        of: MESSAGE,
        says: Says::Nothing,
    },
    Documented {
        page: "message-get",
        method: Method::Get,
        path: "/me/messages/{}",
        allowed_by: READ,
        options: ONE,
        of: MESSAGE,
        says: Says::Nothing,
    },
    Documented {
        page: "message-get",
        method: Method::Get,
        path: "/me/messages/{}/$value",
        allowed_by: &["Mail.Read", "Mail.ReadWrite"],
        options: &[],
        of: &[],
        says: Says::Nothing,
    },
    // Of what can be updated, what a message that isn't a draft takes too.
    Documented {
        page: "message-update",
        method: Method::Patch,
        path: "/me/messages/{}",
        allowed_by: WRITE,
        options: &[],
        of: MESSAGE,
        says: Says::Fields(&[
            "categories",
            "flag/completedDateTime",
            "flag/dueDateTime",
            "flag/flagStatus",
            "flag/startDateTime",
            "importance",
            "inferenceClassification",
            "isRead",
            "isReadReceiptRequested",
            "singleValueExtendedProperties/id",
            "singleValueExtendedProperties/value",
        ]),
    },
    Documented {
        page: "message-delete",
        method: Method::Delete,
        path: "/me/messages/{}",
        allowed_by: WRITE,
        options: &[],
        of: &[],
        says: Says::Nothing,
    },
    Documented {
        page: "message-permanentdelete",
        method: Method::Post,
        path: "/me/messages/{}/permanentDelete",
        allowed_by: WRITE,
        options: &[],
        of: &[],
        says: Says::Nothing,
    },
    Documented {
        page: "message-move",
        method: Method::Post,
        path: "/me/messages/{}/move",
        allowed_by: WRITE,
        options: &[],
        of: MESSAGE,
        says: Says::Fields(&["destinationId"]),
    },
    Documented {
        page: "message-send",
        method: Method::Post,
        path: "/me/messages/{}/send",
        allowed_by: &["Mail.Send"],
        options: &[],
        of: &[],
        says: Says::Nothing,
    },
    Documented {
        page: "message-list-attachments",
        method: Method::Get,
        path: "/me/messages/{}/attachments",
        allowed_by: READ,
        options: LIST,
        of: ATTACHMENT,
        says: Says::Nothing,
    },
    Documented {
        page: "message-post-attachments",
        method: Method::Post,
        path: "/me/messages/{}/attachments",
        allowed_by: WRITE,
        options: &[],
        of: ATTACHMENT,
        says: Says::Fields(&["@odata.type", "contentBytes", "contentId", "contentType", "isInline", "name"]),
    },
    Documented {
        page: "attachment-createuploadsession",
        method: Method::Post,
        path: "/me/messages/{}/attachments/createUploadSession",
        allowed_by: WRITE,
        options: &[],
        of: &[],
        says: Says::Fields(&[
            "AttachmentItem/attachmentType",
            "AttachmentItem/contentId",
            "AttachmentItem/contentType",
            "AttachmentItem/isInline",
            "AttachmentItem/name",
            "AttachmentItem/size",
        ]),
    },
];

/// Holds `request` against what Microsoft documents, each request of a batch on its own.
///
/// # Panics
///
/// Where no page describes such a request.
pub(crate) fn hold(request: &Request) {
    let Some(at) = request.url.strip_prefix(ROOT) else { return };
    let headers = |name: &str| {
        let given = request.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name));
        given.map(|(_, value)| value.clone())
    };
    if at != "/$batch" {
        return Asked { method: request.method, at, headers: &headers, body: &request.body }.hold();
    }
    assert_eq!((request.method, headers("Content-Type").as_deref()), (Method::Post, Some("application/json")));
    let batch: Value = serde_json::from_slice(&request.body).unwrap();
    let mut ids = BTreeSet::new();
    for item in batch["requests"].as_array().unwrap() {
        assert!(ids.insert(item["id"].as_str().expect("an id is a string")), "two requests of a batch by one id");
        let headers = |name: &str| {
            let given = item["headers"].as_object()?.iter().find(|(key, _)| key.eq_ignore_ascii_case(name))?;
            given.1.as_str().map(str::to_owned)
        };
        // A batch's request that could say something and says nothing sends an empty object.
        let body = item.get("body").filter(|body| **body != Value::Object(Map::new()));
        let body = body.map(|body| body.to_string().into_bytes()).unwrap_or_default();
        let method = super::routes::method(item).expect("a method Graph takes");
        Asked { method, at: item["url"].as_str().unwrap(), headers: &headers, body: &body }.hold();
    }
}

/// A request, on its own or in a batch.
struct Asked<'r> {
    method: Method,
    /// Its path under Graph's root, with its query.
    at: &'r str,
    headers: &'r dyn Fn(&str) -> Option<String>,
    body: &'r [u8],
}

impl Asked<'_> {
    fn hold(&self) {
        let (path, query) = Query::split(self.at);
        let is_it = |known: &&Documented| known.method == self.method && is_path(path, known.path);
        let what = format!("{:?} {}", self.method, self.at);
        let known = REQUESTS.iter().find(is_it).unwrap_or_else(|| panic!("no page describes {what}"));
        let page = known.page;
        assert!(known.allowed_by.iter().any(|by| SCOPES.contains(by)), "{page}: nothing Ore asks for allows {what}");
        // The names of messages and folders are those that outlive a move, asked for each time: but of a
        // search, which has none, and may be refused for it.
        let prefers = (self.headers)("Prefer").unwrap_or_default().contains(r#"IdType="ImmutableId""#);
        if query.get("$search").is_some() {
            assert!(!prefers, "{page}: a search has no names that last, asked for by {what}");
        } else {
            assert!(prefers || SAY_THEIR_NAMES.contains(&path), "{page}: {what} names what may change");
        }
        for (option, value) in query.pairs() {
            assert!(known.options.contains(&option), "{page} takes no {option}: {what}");
            assert_eq!(stranger(option, value, known.of), None, "{page} knows no such thing: {what}");
        }
        self.hold_body(known, &what);
    }

    fn hold_body(&self, known: &Documented, what: &str) {
        let page = known.page;
        let kind = (self.headers)("Content-Type");
        match known.says {
            Says::Nothing => assert!(self.body.is_empty(), "{page} takes nothing: {what}"),
            Says::Mime => assert_eq!(kind.as_deref(), Some("text/plain"), "{page}: {what}"),
            Says::Fields(fields) => {
                assert_eq!(kind.as_deref(), Some("application/json"), "{page}: {what}");
                let said: Value = serde_json::from_slice(self.body).unwrap();
                let mut names = Vec::new();
                leaves(&said, "", &mut names);
                let stranger = names.iter().find(|name| !fields.contains(&name.as_str()));
                assert_eq!(stranger, None, "{page} takes no such field: {what}");
            }
        }
    }
}

/// Whether `path` is one `known` describes.
fn is_path(path: &str, known: &str) -> bool {
    let (mut path, mut known) = (path.split('/'), known.split('/'));
    loop {
        match (path.next(), known.next()) {
            (None, None) => return true,
            (Some(id), Some("{}")) if !id.is_empty() => {}
            (Some(part), Some(known)) if part == known => {}
            _ => return false,
        }
    }
}

/// What `value`, an `option` of a query, names that isn't a property in `of`; or what it asks that Graph
/// wouldn't read. A MAPI property is expanded, by its type and tag, or by its type, its set and its name
/// (`resources/singlevaluelegacyextendedproperty`).
fn stranger<'v>(option: &str, value: &'v str, of: &[&str]) -> Option<&'v str> {
    let isnt_of = |name: &&str| !of.contains(name);
    let field = |clause: &'v str| clause.split(['/', ' ']).next().unwrap_or_default();
    match option {
        "$select" => value.split(',').find(isnt_of),
        "$orderby" => value.split(',').map(field).find(isnt_of),
        "$filter" => value.split(" and ").map(field).find(isnt_of),
        "$expand" => {
            let ids =
                value.strip_prefix("singleValueExtendedProperties($filter=").and_then(|ids| ids.strip_suffix(')'));
            let isnt_one = |clause: &&str| !clause.strip_prefix("id eq ").is_some_and(is_property);
            ids.map_or(Some(value), |ids| ids.split(" or ").find(isnt_one))
        }
        "$search" => {
            Some(value).filter(|search| !(search.len() > 2 && search.starts_with('"') && search.ends_with('"')))
        }
        "$top" => Some(value).filter(|top| !top.parse().is_ok_and(|top: u32| (1..=1000).contains(&top))),
        _ => None,
    }
}

/// Whether `literal` names a MAPI property the way Graph takes one.
fn is_property(literal: &str) -> bool {
    let id = literal.strip_prefix('\'').and_then(|id| id.strip_suffix('\'')).unwrap_or_default();
    let Some((kind, rest)) = id.split_once(' ') else { return false };
    let is_tag = rest.strip_prefix("0x").is_some_and(|tag| u32::from_str_radix(tag, 16).is_ok());
    let is_named = rest.strip_prefix('{').and_then(|rest| rest.split_once("} Name ")).is_some();
    ["String", "Integer"].contains(&kind) && (is_tag || is_named)
}

/// The fields `said` holds, each after those it is within.
fn leaves(said: &Value, within: &str, names: &mut Vec<String>) {
    match said {
        Value::Object(fields) => {
            for (name, value) in fields {
                leaves(value, &format!("{within}/{name}"), names);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| leaves(item, within, names)),
        _ => names.push(within.trim_start_matches('/').to_owned()),
    }
}

#[cfg(test)]
mod tests;
