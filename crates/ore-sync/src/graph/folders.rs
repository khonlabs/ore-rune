//! The account's mail folders as Graph lists them, in the store's terms: what each is for, and where
//! it sits. Graph names the folder each role has by a name of its own (its well-known names), asked
//! with the first level of folders; each level under it is asked of every folder above with any.
//! Outbox and Sync Issues, with what is under them, are left out: Outlook sends from the one, and
//! keeps the conflicts it ran into in the other.

use std::collections::{HashMap, HashSet};

use ore_core::{MailboxRole, RemoteMailbox, RemoteMailboxId, ServerError};
use serde::Deserialize;

use super::api::{Api, Page, found, query, read, segment};
use super::batch::Item;

/// The folders Graph names that a role's mailbox is, by their well-known names.
const ROLES: [(&str, MailboxRole); 6] = [
    ("inbox", MailboxRole::Inbox),
    ("sentitems", MailboxRole::Sent),
    ("drafts", MailboxRole::Drafts),
    ("deleteditems", MailboxRole::Trash),
    ("junkemail", MailboxRole::Junk),
    ("archive", MailboxRole::Archive),
];
/// The folders Graph names that Ore leaves out, with what is under them.
const LEFT_OUT: [&str; 2] = ["outbox", "syncissues"];
/// What a listing asks of each folder.
const FIELDS: &str = "id,displayName,parentFolderId,childFolderCount";
/// How many folders one page of a listing holds.
const PAGE: &str = "250";
/// The most folders Ore reads, against a server that lists a folder as its own descendant.
const MOST: usize = 10_000;

/// A folder as Graph lists it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Folder {
    id: String,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    parent_folder_id: Option<String>,
    #[serde(default)]
    child_folder_count: Option<u32>,
}

/// The account's folders, as mailboxes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Folders {
    pub mailboxes: Vec<RemoteMailbox>,
    /// The ids of those Ore shows.
    shown: HashSet<RemoteMailboxId>,
}

impl Folders {
    /// Whether mail filed in `folder` is the account's mail Ore shows: one that wasn't listed with
    /// the rest (left out, or made since) is none of it until the folders are listed again.
    pub fn shows(&self, folder: &RemoteMailboxId) -> bool {
        self.shown.contains(folder)
    }

    /// What `folder` is for, when Ore shows it.
    pub fn role(&self, folder: &RemoteMailboxId) -> Option<MailboxRole> {
        self.mailboxes.iter().find(|mailbox| mailbox.id == *folder).map(|mailbox| mailbox.role)
    }
}

/// The account's folders, as mailboxes. A listing without the Inbox is garbled: every account has
/// one.
pub(super) fn list(api: &Api) -> Result<Folders, ServerError> {
    let names: Vec<&str> = ROLES.iter().map(|(name, _)| *name).chain(LEFT_OUT).collect();
    let mut items: Vec<Item> =
        names.iter().map(|name| Item::get(format!("/me/mailFolders/{name}{}", query(&[("$select", "id")])))).collect();
    items.push(Item::get(children(None)));
    let mut answers = api.batch(&items)?;
    let first_level = answers.pop().map(found).transpose()?.flatten();
    let mut named: HashMap<&str, String> = HashMap::new();
    for (name, answer) in names.iter().zip(answers) {
        #[derive(Deserialize)]
        struct Named {
            id: String,
        }
        // A mailbox needn't have each (one with no Archive yet).
        if let Some(body) = found(answer)? {
            named.insert(name, read::<Named>(&body)?.id);
        }
    }
    let first_level = first_level.ok_or_else(|| ServerError::Garbled("Outlook listed no folders.".to_owned()))?;
    let folders = every_folder(api, read(&first_level)?)?;
    mailboxes(&folders, &named)
}

/// What lists the folders under `parent`, or the first level of them.
fn children(parent: Option<&str>) -> String {
    let fields = query(&[("$top", PAGE), ("$select", FIELDS)]);
    match parent {
        Some(parent) => format!("/me/mailFolders/{}/childFolders{fields}", segment(parent)),
        None => format!("/me/mailFolders{fields}"),
    }
}

/// Every folder, from the first page of the first level down, parents before their children.
fn every_folder(api: &Api, first: Page<Folder>) -> Result<Vec<Folder>, ServerError> {
    let mut folders: Vec<Folder> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut pages = vec![first];
    while !pages.is_empty() && folders.len() < MOST {
        let mut level: Vec<Folder> = Vec::new();
        for page in pages {
            level.extend(whole(api, page)?);
        }
        level.retain(|folder| seen.insert(folder.id.clone()));
        let parents: Vec<Item> = level
            .iter()
            .filter(|folder| folder.child_folder_count.unwrap_or(0) > 0)
            .map(|folder| Item::get(children(Some(&folder.id))))
            .collect();
        folders.extend(level);
        pages = Vec::new();
        for answer in api.batch(&parents)? {
            // A folder gone since it was listed has nothing under it.
            if let Some(body) = found(answer)? {
                pages.push(read(&body)?);
            }
        }
    }
    folders.truncate(MOST);
    Ok(folders)
}

/// The folders `page` lists, with those of the pages after it.
fn whole(api: &Api, mut page: Page<Folder>) -> Result<Vec<Folder>, ServerError> {
    let mut folders = std::mem::take(&mut page.value);
    while let Some(next) = page.next_link.take() {
        page = api.get(&next)?.ok_or_else(|| ServerError::Garbled("Outlook lost a listing of folders.".to_owned()))?;
        folders.append(&mut page.value);
    }
    Ok(folders)
}

/// `folders` as mailboxes, `named` giving the id of each folder Graph names that the account has.
fn mailboxes(folders: &[Folder], named: &HashMap<&str, String>) -> Result<Folders, ServerError> {
    let role_of: HashMap<&str, MailboxRole> =
        ROLES.iter().filter_map(|(name, role)| named.get(name).map(|id| (id.as_str(), *role))).collect();
    let left_out: HashSet<&str> = LEFT_OUT.iter().filter_map(|name| named.get(name).map(String::as_str)).collect();
    let by_id: HashMap<&str, &Folder> = folders.iter().map(|folder| (folder.id.as_str(), folder)).collect();
    let name = |id: &String| {
        let named = by_id.get(id.as_str()).and_then(|folder| folder.display_name.as_deref()).map(str::trim);
        named.filter(|name| !name.is_empty()).unwrap_or("Folder").to_owned()
    };
    let mut mailboxes = Vec::new();
    for folder in folders {
        let ids = path_ids(folder, &by_id);
        if ids.iter().any(|id| left_out.contains(id.as_str())) {
            continue;
        }
        let mut path: Vec<String> = ids.iter().map(name).collect();
        let id = RemoteMailboxId::new(folder.id.as_str());
        let mailbox = match role_of.get(folder.id.as_str()) {
            Some(&role) => RemoteMailbox::new(id, role, path.pop().unwrap_or_default()),
            None => {
                // A folder under the Inbox sits as one at the top, as on any server.
                if path.len() > 1 && role_of.get(ids[0].as_str()) == Some(&MailboxRole::Inbox) {
                    path.remove(0);
                }
                RemoteMailbox::nested(id, path)
            }
        };
        mailboxes.push(mailbox);
    }
    if !mailboxes.iter().any(|mailbox| mailbox.role == MailboxRole::Inbox) {
        return Err(ServerError::Garbled("Outlook listed no Inbox.".to_owned()));
    }
    let shown = mailboxes.iter().map(|mailbox| mailbox.id.clone()).collect();
    Ok(Folders { mailboxes, shown })
}

/// The ids of `folder` and the folders above it that were listed, the top first.
fn path_ids(folder: &Folder, by_id: &HashMap<&str, &Folder>) -> Vec<String> {
    let mut ids = vec![folder.id.clone()];
    let mut parent = folder.parent_folder_id.as_deref();
    while let Some(above) = parent.and_then(|id| by_id.get(id)) {
        if ids.contains(&above.id) {
            break;
        }
        ids.push(above.id.clone());
        parent = above.parent_folder_id.as_deref();
    }
    ids.reverse();
    ids
}

#[cfg(test)]
mod tests;
