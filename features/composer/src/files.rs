//! A composer's files: picked in the system's file dialog or dropped on the composer, read by the
//! host off the UI thread one after the other, and attached each as it comes; or, picked with
//! Insert Photo or dropped on the message, set among its words where they are pictures. Sending waits for
//! those on their way ([`coming`]), unless the person stops them. All of them show at the composer's foot
//! ([`shelf`]), where the person opens one ([`opening`]) or takes it off, and ⌘Z gives it back
//! ([`removed`]).

use std::path::PathBuf;
use std::sync::Arc;

use ore_core::{OutgoingAttachment, OutgoingMessage, filename};
use ore_ui::format;
use rune::machine::Attempt;
use rune::{FileDialogOptions, Tx};

use crate::ComposerHost;
use crate::asking::{Alert, tell};
use crate::dock::{ComposerId, Stage};
use crate::leaving::go_on_leaving;
use crate::pictures;
use crate::preparing::{self, Given};

pub(crate) mod coming;
pub(crate) mod opening;
pub(crate) mod removed;
pub(crate) mod shelf;

pub(crate) use coming::Place;

/// Files on their way into a composer: what the host hands back with what it read of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileBatch {
    pub(crate) composer: ComposerId,
    pub(crate) attempt: Attempt,
}

/// A file that isn't attached, by its name, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unattached {
    /// It couldn't be read: gone, locked, or nothing that can be read to its end.
    Unreadable(String),
    /// It is a folder, or what a Mac shows as a document and keeps as one.
    Folder(String),
    /// With it the message would be larger than any service takes
    /// ([`OutgoingMessage::MOST_FILES`]).
    TooLarge(String),
    /// A picture pasted along with words couldn't be had from where they were copied: its name stands for
    /// it among them.
    Unavailable,
}

/// Asks the person for files to attach to composer `id`, in the system's file dialog.
pub(crate) fn choose<H: ComposerHost>(id: ComposerId, tx: &mut Tx) {
    let options = FileDialogOptions { title: "Attach Files".to_owned(), ..FileDialogOptions::default() };
    tx.open_files(options, move |host: &mut H, chosen, _: &mut Tx| {
        if let Ok(Some(paths)) = chosen {
            expect(host, id, paths, Place::Files);
        }
    });
}

/// Asks the person for pictures to set among composer `id`'s words where the caret is, in the
/// system's file dialog, as Gmail's Insert Photo does.
pub(crate) fn choose_pictures<H: ComposerHost>(id: ComposerId, tx: &mut Tx) {
    let kinds = ["png", "jpg", "jpeg", "gif", "webp"].map(str::to_owned).to_vec();
    let options = FileDialogOptions {
        title: "Insert Photo".to_owned(),
        filters: vec![("Pictures".to_owned(), kinds)],
        ..FileDialogOptions::default()
    };
    tx.open_files(options, move |host: &mut H, chosen, _: &mut Tx| {
        if let Ok(Some(paths)) = chosen {
            expect(host, id, paths, Place::Text);
        }
    });
}

/// Files at `paths` were chosen, dropped or pasted for composer `id`, to go where `into` says: the host
/// reads them, and their names stand in for them meanwhile. One that has yet to start keeps them until it
/// does.
pub(crate) fn expect<H: ComposerHost>(host: &mut H, id: ComposerId, paths: Vec<PathBuf>, into: Place) {
    if paths.is_empty() {
        return;
    }
    match host.dock_mut().composer_mut(id).map(|composer| &mut composer.stage) {
        Some(Stage::Preparing(preparing)) => {
            preparing.given.extend(paths.into_iter().map(|path| Given::File(path, into)));
        }
        Some(Stage::Writing(writing)) => {
            let attempt = writing.expect(paths.iter().map(|path| filename::of_path(path)).collect(), into);
            host.read_files(FileBatch { composer: id, attempt }, paths);
        }
        None => {}
    }
}

/// Composer `id` takes `picture`, which the person pasted at `now`: among its words or as a file, as `into`
/// says, or once it has started.
pub(crate) fn take<H: ComposerHost>(host: &mut H, id: ComposerId, picture: OutgoingAttachment, into: Place, now: f64) {
    match host.dock_mut().composer_mut(id).map(|composer| &mut composer.stage) {
        Some(Stage::Preparing(preparing)) => preparing.given.push(Given::Picture(picture, into)),
        Some(Stage::Writing(writing)) => writing.take_pasted(picture, into, now),
        None => {}
    }
}

/// File `index` of `batch` came, at `now`: it goes in the message when the host read it. Nothing happens
/// for a file the person stopped, or a composer that has closed meanwhile.
pub(crate) fn came<H: ComposerHost>(
    host: &mut H,
    batch: FileBatch,
    index: usize,
    read: Result<OutgoingAttachment, Unattached>,
    now: f64,
) {
    let Some(writing) = host.dock_mut().writing_mut(batch.composer) else { return };
    let unattached = writing.came(batch.attempt, index, read, now);
    pictures::bring_along(host, batch.composer, now);
    waited_less(host, batch.composer, &unattached);
}

/// The person stopped file `index` of `batch` from coming: a file slow to read, from a server far away say,
/// holds up neither sending nor the files behind it.
fn stop<H: ComposerHost>(host: &mut H, batch: FileBatch, index: usize, tx: &mut Tx) {
    let Some(writing) = host.dock_mut().writing_mut(batch.composer) else { return };
    let unattached = writing.stop(batch.attempt, index, tx.clock());
    hand_on(host, batch.composer, tx);
    waited_less(host, batch.composer, &unattached);
}

/// Puts what waited to go in composer `id`'s message there at `now`, if it can go now
/// ([`Writing::take_in`]). True when anything did.
pub(crate) fn take_in<H: ComposerHost>(host: &mut H, id: ComposerId, now: f64) -> bool {
    let Some(writing) = host.dock_mut().writing_mut(id).filter(|writing| writing.coming.held() > 0) else {
        return false;
    };
    let held = writing.coming.held();
    let unattached = writing.take_in(now);
    let went = writing.coming.held() < held;
    waited_less(host, id, &unattached);
    went
}

/// Composer `id` waits for fewer files than it did, `unattached` those that couldn't be attached: they are
/// said together, and a composer the person was closing or sending goes on.
fn waited_less<H: ComposerHost>(host: &mut H, id: ComposerId, unattached: &[Unattached]) {
    if !unattached.is_empty() {
        let only_pictures = unattached.iter().all(|file| matches!(file, Unattached::Unavailable));
        let title = if only_pictures { "Couldn’t Paste Pictures" } else { "Couldn’t Attach" };
        tell(host, id, Alert::new(title, said(unattached)));
    }
    go_on_leaving(host, id);
}

/// Why each of `unattached` isn't attached, a sentence or two for each reason.
fn said(unattached: &[Unattached]) -> String {
    let (mut unreadable, mut folders, mut too_large, mut unavailable) = (Vec::new(), Vec::new(), Vec::new(), 0);
    for file in unattached {
        match file {
            Unattached::Unreadable(name) => unreadable.push(name.clone()),
            Unattached::Folder(name) => folders.push(name.clone()),
            Unattached::TooLarge(name) => too_large.push(name.clone()),
            Unattached::Unavailable => unavailable += 1,
        }
    }
    let left_out = |names: &[String]| if names.len() == 1 { "it isn’t attached" } else { "they aren’t attached" };
    let mut sentences = Vec::new();
    if !unreadable.is_empty() {
        sentences.push(format!("Couldn’t read {}, so {}.", format::quoted(&unreadable), left_out(&unreadable)));
    }
    match &folders[..] {
        [] => {}
        [folder] => sentences.push(format!("“{folder}” is a folder. Compress it, then attach the .zip.")),
        _ => sentences
            .push(format!("{} are folders. Compress them, then attach the .zip files.", format::quoted(&folders))),
    }
    if !too_large.is_empty() {
        sentences.push(format!(
            "{} would take the message past {}, the most any mail service takes, so {}.",
            format::quoted(&too_large),
            format::file_size(OutgoingMessage::MOST_FILES),
            left_out(&too_large)
        ));
    }
    match unavailable {
        0 => {}
        1 => sentences.push(
            "One picture couldn’t be downloaded from where you copied it, so its name is in its place. Copy it on its \
             own to add it."
                .to_owned(),
        ),
        many => sentences.push(format!(
            "{many} pictures couldn’t be downloaded from where you copied them, so their names are in their places. \
             Copy each on its own to add it."
        )),
    }
    sentences.join(" ")
}

/// Takes the file holding `data` off composer `id`, now in front if it wasn't, for ⌘Z to give the file back.
fn remove<H: ComposerHost>(host: &mut H, id: ComposerId, data: &Arc<[u8]>, tx: &mut Tx) {
    let Some(writing) = host.dock_mut().writing_mut(id) else { return };
    writing.remove_file(data, tx.clock());
    hand_on(host, id, tx);
    if host.dock().front() != Some(id) {
        host.dock_mut().bring_forward(id);
    }
}

/// Hands on the keyboard, where it was on the × that took something off composer `id`'s shelf. The file
/// behind it has moved up under that ×, which so keeps it; where it was the last, that of the one before it
/// has it; and with none left, the field it was in last.
fn hand_on<H: ComposerHost>(host: &mut H, id: ComposerId, tx: &mut Tx) {
    let Some(composer) = host.dock_mut().composer_mut(id) else { return };
    let left = shelf::tiles(composer);
    if tx.focused() != Some(shelf::removes(id, left).as_str()) {
        return;
    }
    match (left.checked_sub(1), &mut composer.stage) {
        (Some(last), _) => {
            let last = shelf::removes(id, last);
            tx.scroll_into_view(last.as_str());
            tx.focus(last, true);
        }
        (None, Stage::Writing(writing)) => writing.refocus(),
        (None, Stage::Preparing(_)) => tx.focus(preparing::typed_in(id, composer.opened_for), false),
    }
}

/// ⌘Z in composer `id` at `now`: gives back the file taken off last, when that is what the person did last
/// there. False when it isn't, for the field the keyboard is in to take back its own.
pub(crate) fn undo_removal<H: ComposerHost>(host: &mut H, id: ComposerId, now: f64) -> bool {
    let Some(writing) = host.dock_mut().writing_mut(id).filter(|writing| !writing.assist.is_told()) else {
        return false;
    };
    match writing.undo_removal(now) {
        Ok(came_back) => came_back,
        Err(no_room) => {
            tell(host, id, Alert::new("Couldn’t Attach", said(&[no_room])));
            true
        }
    }
}

/// ⇧⌘Z in composer `id` at `now`: takes off again the file ⌘Z gave back, when that is what the person did last
/// there.
pub(crate) fn redo_removal<H: ComposerHost>(host: &mut H, id: ComposerId, now: f64) -> bool {
    let writing = host.dock_mut().writing_mut(id).filter(|writing| !writing.assist.is_told());
    writing.is_some_and(|writing| writing.redo_removal(now))
}

/// The person let go of what they attached `index`th to composer `id` before it started.
fn forget<H: ComposerHost>(host: &mut H, id: ComposerId, index: usize, tx: &mut Tx) {
    if let Some(Stage::Preparing(preparing)) = host.dock_mut().composer_mut(id).map(|composer| &mut composer.stage)
        && index < preparing.given.len()
    {
        preparing.given.remove(index);
        hand_on(host, id, tx);
    }
}

#[cfg(test)]
mod tests;
