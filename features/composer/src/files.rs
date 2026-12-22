//! A composer's files: picked in the system's file dialog or dropped on the composer, read by the
//! host off the UI thread one after the other, and attached each as it comes; or, picked with
//! Insert Photo or dropped on the message, set among its words where they are pictures. Each shows as a
//! chip, with its name in its place while it is on its way ([`coming`]); sending waits for those, unless
//! the person stops them.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ore_core::{OutgoingAttachment, OutgoingMessage};
use ore_ui::{Scheme, format, icons, space};
use rune::machine::Attempt;
use rune::{El, FileDialogOptions, Tx, el, icon, row, text};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit, Loader};

use crate::ComposerHost;
use crate::asking::{Alert, tell};
use crate::dock::ComposerId;
use crate::leaving::go_on_closing;
use crate::start::listed;
use crate::writing::Writing;

pub(crate) mod coming;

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
}

/// The widest a chip grows: a long name is cut short within it, whole in its tooltip.
const CHIP_MAX_WIDTH: f32 = 30.0 * space::SM;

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

/// Files at `paths` were chosen or dropped for composer `id`, to go where `into` says: the host
/// reads them, and their names stand in for them meanwhile.
pub(crate) fn expect<H: ComposerHost>(host: &mut H, id: ComposerId, paths: Vec<PathBuf>, into: Place) {
    if paths.is_empty() {
        return;
    }
    let names = paths.iter().map(|path| name(path)).collect();
    let Some(writing) = host.dock_mut().writing_mut(id) else { return };
    let attempt = writing.expect(names, into);
    host.read_files(FileBatch { composer: id, attempt }, paths);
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
    waited_less(host, batch.composer, &unattached);
}

/// The person stopped file `index` of `batch` from coming, at `now`: a file slow to read, from a server
/// far away say, holds up neither sending nor the files behind it.
fn stop<H: ComposerHost>(host: &mut H, batch: FileBatch, index: usize, now: f64) {
    let Some(writing) = host.dock_mut().writing_mut(batch.composer) else { return };
    let unattached = writing.stop(batch.attempt, index, now);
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
/// said together, and a composer the person was closing goes on.
fn waited_less<H: ComposerHost>(host: &mut H, id: ComposerId, unattached: &[Unattached]) {
    if !unattached.is_empty() {
        tell(host, id, Alert::new("Couldn’t Attach", said(unattached)));
    }
    go_on_closing(host, id);
}

/// Why each of `unattached` isn't attached, a sentence or two for each reason.
fn said(unattached: &[Unattached]) -> String {
    let (mut unreadable, mut folders, mut too_large) = (Vec::new(), Vec::new(), Vec::new());
    for file in unattached {
        match file {
            Unattached::Unreadable(name) => unreadable.push(name.clone()),
            Unattached::Folder(name) => folders.push(name.clone()),
            Unattached::TooLarge(name) => too_large.push(name.clone()),
        }
    }
    let left_out = |names: &[String]| if names.len() == 1 { "it isn’t attached" } else { "they aren’t attached" };
    let mut sentences = Vec::new();
    if !unreadable.is_empty() {
        sentences.push(format!("Couldn’t read {}, so {}.", listed(&unreadable), left_out(&unreadable)));
    }
    match &folders[..] {
        [] => {}
        [folder] => sentences.push(format!("“{folder}” is a folder. Compress it, then attach the .zip.")),
        _ => sentences.push(format!("{} are folders. Compress them, then attach the .zip files.", listed(&folders))),
    }
    if !too_large.is_empty() {
        sentences.push(format!(
            "{} would take the message past {}, the most any mail service takes, so {}.",
            listed(&too_large),
            format::file_size(OutgoingMessage::MOST_FILES),
            left_out(&too_large)
        ));
    }
    sentences.join(" ")
}

/// The file's name, as its chip shows it until it comes.
fn name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// The chips of `writing`'s files, those attached and those on their way, side by side and
/// wrapping; nothing while it has none.
pub(crate) fn chips<H: ComposerHost>(id: ComposerId, writing: &Writing, scheme: &Scheme) -> Option<El> {
    if writing.draft.files.is_empty() && writing.coming.is_empty() {
        return None;
    }
    let k = &scheme.kit;
    let attached = writing.draft.files.iter().enumerate().map(|(index, file)| {
        let size = format::file_size(file.data.len() as u64);
        let data = Arc::clone(&file.data);
        let remove = IconButton::new(k.glyph.close)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .label(format!("Remove {}", file.name))
            .help("Remove Attachment")
            .on_press(move |host: &mut H, tx: &mut Tx| remove(host, id, &data, tx.clock()))
            .build(k)
            .key(id.key(&format!("file-{index}-remove")));
        let leading = icon(&icons::FILE, 16.0).color(k.c.icon_muted);
        chip(k, leading, &file.name, Some(&size), remove).key(id.key(&format!("file-{index}")))
    });
    let coming = writing.coming.files().map(|(attempt, index, name)| {
        let batch = FileBatch { composer: id, attempt };
        let key = format!("coming-{}-{index}", attempt.0);
        let stop = IconButton::new(k.glyph.close)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .label(format!("Stop Attaching {name}"))
            .help("Stop Attaching")
            .on_press(move |host: &mut H, tx: &mut Tx| stop(host, batch, index, tx.clock()))
            .build(k)
            .key(id.key(&format!("{key}-stop")));
        let loading = Loader::new().size(14.0).build(k);
        chip(k, loading, name, None, stop).label(format!("Attaching {name}")).key(id.key(&key))
    });
    Some(
        row()
            .key(id.key("files"))
            .w_full()
            .px(space::MD)
            .py(space::SM)
            .gap(space::SM)
            .flex_wrap()
            .children(attached)
            .children(coming),
    )
}

/// A file's chip: what it is or that it is coming (`leading`), its name, its size once it came, and
/// what takes it off (`trailing`).
fn chip(k: &Kit, leading: El, name: &str, size: Option<&str>, trailing: El) -> El {
    let c = &k.c;
    let mut line = row()
        .min_w(0.0)
        .gap(space::XS)
        .center_y()
        .help(name.to_owned())
        .child(el().size(16.0, 16.0).center().child(leading))
        .child(text(name.to_owned()).font(k.ty.small).color(c.text_base).truncate().shrink());
    if let Some(size) = size {
        line = line.child(text(size.to_owned()).font(k.ty.small).color(c.text_muted));
    }
    row()
        .max_w(CHIP_MAX_WIDTH)
        .center_y()
        .gap(space::XS)
        .pl(space::SM)
        .pr(space::XS)
        .py(space::XS / 2.0)
        .radius(k.radius.md)
        .border(1.0, c.border_muted)
        .child(line.grow(1.0))
        .child(trailing)
}

/// Takes the file holding `data` off composer `id`.
fn remove<H: ComposerHost>(host: &mut H, id: ComposerId, data: &Arc<[u8]>, now: f64) {
    if let Some(writing) = host.dock_mut().writing_mut(id) {
        writing.remove_file(data, now);
    }
}

#[cfg(test)]
mod tests;
