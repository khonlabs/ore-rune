//! A composer's files: picked in the system's file dialog or dropped on the composer, read by the
//! host off the UI thread, and attached once they come. Each shows as a chip, with its name in
//! its place while it is on its way; sending waits for those.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ore_core::OutgoingAttachment;
use ore_ui::{Scheme, format, icons, space};
use rune::machine::Attempt;
use rune::{El, FileDialogOptions, Tx, el, icon, row, text};
use rune_kit::{ControlSize, IconButton, IconButtonMetrics, IconButtonVariant, Kit, Loader};

use crate::ComposerHost;
use crate::asking::{Asking, ask};
use crate::dock::ComposerId;
use crate::start::listed;
use crate::writing::Writing;

/// Files on their way into a composer: what the host hands back with what it read of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileBatch {
    composer: ComposerId,
    attempt: Attempt,
}

/// The widest a chip grows: a long name is cut short within it, whole in its tooltip.
const CHIP_MAX_WIDTH: f32 = 30.0 * space::SM;

/// Asks the person for files to attach to composer `id`, in the system's file dialog.
pub(crate) fn choose<H: ComposerHost>(id: ComposerId, tx: &mut Tx) {
    let options = FileDialogOptions { title: "Attach Files".to_owned(), ..FileDialogOptions::default() };
    tx.open_files(options, move |host: &mut H, chosen, _: &mut Tx| {
        if let Ok(Some(paths)) = chosen {
            expect(host, id, paths);
        }
    });
}

/// Files at `paths` were chosen or dropped for composer `id`: the host reads them, and their names
/// stand in for them meanwhile.
pub(crate) fn expect<H: ComposerHost>(host: &mut H, id: ComposerId, paths: Vec<PathBuf>) {
    if paths.is_empty() {
        return;
    }
    let names = paths.iter().map(|path| name(path)).collect();
    let Some(writing) = host.dock_mut().writing_mut(id) else { return };
    let attempt = writing.expect(names);
    host.read_files(FileBatch { composer: id, attempt }, paths);
}

/// `batch`'s files came: those the host read are attached, and those it couldn't, said. Nothing
/// happens for a composer that has closed meanwhile.
pub(crate) fn arrived<H: ComposerHost>(
    host: &mut H,
    batch: FileBatch,
    files: Vec<OutgoingAttachment>,
    unreadable: &[String],
    now: f64,
) {
    let Some(writing) = host.dock_mut().writing_mut(batch.composer) else { return };
    if !writing.arrived(batch.attempt) {
        return;
    }
    writing.attach(files, now);
    if !unreadable.is_empty() {
        let message = format!("Couldn’t read {}, so it isn’t attached.", listed(unreadable));
        ask(host, batch.composer, Asking::alert("Couldn’t Attach", message));
    }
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
            .on_press_tx(move |host: &mut H, tx: &mut Tx| remove(host, id, &data, tx.clock()))
            .build(k)
            .key(id.key(&format!("file-{index}-remove")));
        chip(k, &file.name, Some(&size), remove).key(id.key(&format!("file-{index}")))
    });
    let side = k.metrics.icon_button.unwrap_or_else(|| IconButtonMetrics::kit(k)).get(ControlSize::Small).size;
    let coming = writing.coming.iter().flat_map(|coming| &coming.names).map(|name| {
        let loading = el().size(side, side).center().child(Loader::new().size(14.0).build(k));
        chip(k, name, None, loading).label(format!("Attaching {name}"))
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
            .children(coming.collect::<Vec<_>>()),
    )
}

fn chip(k: &Kit, name: &str, size: Option<&str>, trailing: El) -> El {
    let c = &k.c;
    let mut line = row()
        .min_w(0.0)
        .gap(space::XS)
        .center_y()
        .help(name.to_owned())
        .child(icon(&icons::FILE, 16.0).color(c.icon_muted))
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
