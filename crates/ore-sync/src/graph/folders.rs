//! The account's mail folders as Graph lists them, in the store's terms: what each is for, and where
//! it sits. Graph names the folder each role has by a name of its own (its well-known names), asked
//! with the first level of folders; each level under it is asked of every folder above with any.
//! Outbox and Sync Issues, with what is under them, are left out: Outlook sends from the one, and
//! keeps the conflicts it ran into in the other. So is where it keeps for a while what was deleted for
//! good, and a search folder, which lists what lies elsewhere.
//!
//! An account need not have an Archive: Outlook makes it as the first message goes there. Ore offers one
//! all the same, which a top-level folder called so is, or one yet to be ([`find_or_make_archive`]).
//!
//! The account's sessions and its watch go by one listing, the last any of them made ([`Cabinet`]).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ore_core::{Discarded, MailboxRole, RemoteMailbox, RemoteMailboxId, ServerError};
use serde::Deserialize;
use serde_json::json;

use super::api::{Api, Page, query, read, segment};
use super::batch::Item;
use super::changing::Made;

/// The folders Graph names that a role's mailbox is, by their well-known names.
const ROLES: [(&str, MailboxRole); 6] = [
    ("inbox", MailboxRole::Inbox),
    ("sentitems", MailboxRole::Sent),
    ("drafts", MailboxRole::Drafts),
    ("deleteditems", MailboxRole::Trash),
    ("junkemail", MailboxRole::Junk),
    (ARCHIVE, MailboxRole::Archive),
];
/// The one of them an account may be without, by its well-known name: what Ore calls it by until it is
/// made.
const ARCHIVE: &str = "archive";
/// What an Archive Outlook doesn't name is called.
const ARCHIVE_NAME: &str = "Archive";
/// The folders Graph names that Ore leaves out, with what is under them.
const LEFT_OUT: [&str; 3] = ["outbox", "syncissues", DUMPSTER];
/// Where what was deleted for good is kept for a while, out of every listing: Graph may not say.
const DUMPSTER: &str = "recoverableitemsdeletions";
/// What a listing asks of each folder.
const FIELDS: &str = "id,displayName,parentFolderId,childFolderCount,totalItemCount,unreadItemCount";
/// What a folder that lists what a search finds, and holds nothing, says it is.
const SEARCH_FOLDER: &str = "#microsoft.graph.mailSearchFolder";
/// How many folders one page of a listing holds.
const PAGE: &str = "250";
/// The most folders Ore reads, against a server that lists a folder as its own descendant.
const MOST: usize = 10_000;

/// A folder as Graph lists it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Folder {
    id: String,
    #[serde(rename = "@odata.type", default)]
    kind: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    parent_folder_id: Option<String>,
    #[serde(default)]
    child_folder_count: Option<u32>,
    #[serde(flatten)]
    counts: Counts,
}

impl Folder {
    /// Whether it is called as an Archive is, in whatever case: Exchange holds two names alike that differ
    /// in no more, and makes no second folder of them.
    fn is_called_archive(&self) -> bool {
        self.display_name.as_deref().is_some_and(|name| name.trim().eq_ignore_ascii_case(ARCHIVE_NAME))
    }
}

/// How many messages a folder holds, and how many of them are unread: what moves when mail comes,
/// goes or is read anywhere.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Counts {
    #[serde(default)]
    total_item_count: Option<u64>,
    #[serde(default)]
    unread_item_count: Option<u64>,
}

/// The account's folders, as mailboxes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Folders {
    pub mailboxes: Vec<RemoteMailbox>,
    /// How many messages each of them held as they were listed.
    pub counts: HashMap<RemoteMailboxId, Counts>,
    /// The folders listed with them that Ore leaves out.
    left_out: HashSet<RemoteMailboxId>,
    /// The ids of the folders Graph names that the account has, by their well-known names.
    named: HashMap<&'static str, String>,
}

impl Folders {
    /// Whether mail filed in `folder` is the account's mail Ore shows. None for a folder that wasn't
    /// listed with the rest: made since, or one Graph lists nowhere.
    pub fn shows(&self, folder: &RemoteMailboxId) -> Option<bool> {
        if self.counts.contains_key(folder) { Some(true) } else { self.left_out.contains(folder).then_some(false) }
    }

    /// `folder` as a mailbox, when Ore shows it.
    pub fn mailbox(&self, folder: &RemoteMailboxId) -> Option<&RemoteMailbox> {
        self.mailboxes.iter().find(|mailbox| mailbox.id == *folder)
    }
}

/// Where the account's folders are kept as they were last listed, for each of its sessions and its
/// watch to go by. Every clone is the same cabinet.
#[derive(Clone, Default)]
pub(super) struct Cabinet(Arc<Mutex<Kept>>);

#[derive(Default)]
struct Kept {
    /// The folders as last listed: none until they first are.
    folders: Option<Arc<Folders>>,
    /// The folders mail was found in since that Graph lists nowhere: they were looked for.
    nowhere: HashSet<RemoteMailboxId>,
}

impl Cabinet {
    /// The account's folders, listed now. Those Graph listed nowhere stay so while it goes on not to:
    /// each is looked for once, however many there are.
    pub fn list(&self, api: &Api) -> Result<Arc<Folders>, ServerError> {
        let folders = Arc::new(list(api)?);
        let mut kept = self.kept();
        kept.folders = Some(Arc::clone(&folders));
        kept.nowhere.retain(|folder| folders.shows(folder).is_none());
        Ok(folders)
    }

    /// The account's folders as they were last listed: now, where they never were.
    pub fn folders(&self, api: &Api) -> Result<Arc<Folders>, ServerError> {
        let kept = self.kept().folders.clone();
        kept.map_or_else(|| self.list(api), Ok)
    }

    /// Whether mail filed in `folder` is the account's mail Ore shows. One that wasn't listed with the
    /// rest has them listed again: it may have been made since.
    pub fn shows(&self, api: &Api, folder: &RemoteMailboxId) -> Result<bool, ServerError> {
        if let Some(shows) = self.folders(api)?.shows(folder) {
            return Ok(shows);
        }
        if self.kept().nowhere.contains(folder) {
            return Ok(false);
        }
        let shows = self.list(api)?.shows(folder);
        if shows.is_none() {
            self.kept().nowhere.insert(folder.clone());
        }
        Ok(shows == Some(true))
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The account's folders, as mailboxes. A listing without the Inbox is garbled: every account has
/// one.
fn list(api: &Api) -> Result<Folders, ServerError> {
    let names: Vec<&'static str> = ROLES.iter().map(|(name, _)| *name).chain(LEFT_OUT).collect();
    let mut items: Vec<Item> =
        names.iter().map(|name| Item::get(format!("/me/mailFolders/{name}{}", query(&[("$select", "id")])))).collect();
    items.push(Item::get(children(None)));
    let mut answers = api.batch(&items)?;
    let first_level = answers.pop().transpose()?.flatten();
    let mut named: HashMap<&'static str, String> = HashMap::new();
    for (name, answer) in names.into_iter().zip(answers) {
        let answer = if name == DUMPSTER { answer.unwrap_or_default() } else { answer? };
        // A mailbox needn't have each (one with no Archive yet).
        if let Some(body) = answer {
            named.insert(name, read::<Made>(&body)?.id);
        }
    }
    let first_level = first_level.ok_or_else(|| ServerError::Garbled("Outlook listed no folders.".to_owned()))?;
    mailboxes(&every_folder(api, read(&first_level)?)?, named)
}

/// The account's folders listed again since `before`, as one question for each folder with any under
/// it, and one more: those Graph names go by the ids they had.
pub(super) fn list_again(api: &Api, before: &Folders) -> Result<Folders, ServerError> {
    mailboxes(&every_folder(api, first_level(api)?)?, before.named.clone())
}

/// The first page of the folders at the top.
fn first_level(api: &Api) -> Result<Page<Folder>, ServerError> {
    api.get(&children(None))?.ok_or_else(|| ServerError::Garbled("Outlook listed no folders.".to_owned()))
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
        level.retain(|folder| folder.kind.as_deref() != Some(SEARCH_FOLDER) && seen.insert(folder.id.clone()));
        let parents: Vec<Item> = level
            .iter()
            .filter(|folder| folder.child_folder_count.unwrap_or(0) > 0)
            .map(|folder| Item::get(children(Some(&folder.id))))
            .collect();
        folders.extend(level);
        pages = Vec::new();
        for answer in api.batch(&parents)? {
            // A folder gone since it was listed has nothing under it.
            if let Some(body) = answer? {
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
fn mailboxes(folders: &[Folder], named: HashMap<&'static str, String>) -> Result<Folders, ServerError> {
    let mut role_of: HashMap<&str, MailboxRole> =
        ROLES.iter().filter_map(|(name, role)| named.get(name).map(|id| (id.as_str(), *role))).collect();
    let names_left_out: HashSet<&str> =
        LEFT_OUT.iter().filter_map(|name| named.get(name)).map(String::as_str).collect();
    let by_id: HashMap<&str, &Folder> = folders.iter().map(|folder| (folder.id.as_str(), folder)).collect();
    let name = |id: &String| {
        let named = by_id.get(id.as_str()).and_then(|folder| folder.display_name.as_deref()).map(str::trim);
        named.filter(|name| !name.is_empty()).unwrap_or("Folder").to_owned()
    };
    if !named.contains_key(ARCHIVE) {
        let stands_in = |folder: &&Folder| path_ids(folder, &by_id).len() == 1 && folder.is_called_archive();
        role_of.extend(folders.iter().find(stands_in).map(|folder| (folder.id.as_str(), MailboxRole::Archive)));
    }
    let mut listed =
        Folders { left_out: names_left_out.iter().map(|id| RemoteMailboxId::new(*id)).collect(), ..Folders::default() };
    for folder in folders {
        let ids = path_ids(folder, &by_id);
        let id = RemoteMailboxId::new(folder.id.as_str());
        if ids.iter().any(|id| names_left_out.contains(id.as_str())) {
            listed.left_out.insert(id);
            continue;
        }
        let mut path: Vec<String> = ids.iter().map(name).collect();
        let mailbox = match role_of.get(folder.id.as_str()) {
            Some(&role) => {
                let mailbox = RemoteMailbox::new(id, role, path.pop().unwrap_or_default());
                if role == MailboxRole::Archive { mailbox.once_called(RemoteMailboxId::new(ARCHIVE)) } else { mailbox }
            }
            None => {
                // A folder under the Inbox sits as one at the top, as on any server.
                if path.len() > 1 && role_of.get(ids[0].as_str()) == Some(&MailboxRole::Inbox) {
                    path.remove(0);
                }
                let place = |above: &String| role_of.get(above.as_str())?.discarded();
                let within: Option<Discarded> = ids.iter().find_map(place);
                RemoteMailbox::nested(id, path).lying_in(within)
            }
        };
        listed.counts.insert(mailbox.id.clone(), folder.counts);
        listed.mailboxes.push(mailbox);
    }
    if !listed.mailboxes.iter().any(|mailbox| mailbox.role == MailboxRole::Inbox) {
        return Err(ServerError::Garbled("Outlook listed no Inbox.".to_owned()));
    }
    if !listed.mailboxes.iter().any(|mailbox| mailbox.role == MailboxRole::Archive) {
        listed.mailboxes.push(RemoteMailbox::new(RemoteMailboxId::new(ARCHIVE), MailboxRole::Archive, ARCHIVE_NAME));
    }
    Ok(Folders { named, ..listed })
}

/// Whether `folder` is the Archive of an account that had none as its folders were listed.
pub(super) fn is_yet_to_be(folder: &RemoteMailboxId) -> bool {
    folder.as_str() == ARCHIVE
}

/// The id of the Archive of an account that had none as its folders were listed: the folder called so
/// since then, or the one made now.
pub(super) fn find_or_make_archive(api: &Api) -> Result<String, ServerError> {
    if let Some(folder) = whole(api, first_level(api)?)?.into_iter().find(Folder::is_called_archive) {
        return Ok(folder.id);
    }
    let made = [Item::post("/me/mailFolders".to_owned(), json!({ "displayName": ARCHIVE_NAME }))];
    match api.batch(&made)?.pop().transpose()?.flatten() {
        Some(folder) => read::<Made>(&folder).map(|folder| folder.id),
        None => Err(ServerError::Refused("Outlook wouldn’t make an Archive folder.".to_owned())),
    }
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
