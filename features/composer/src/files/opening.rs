//! Opening a file attached to a message, for the person to see what they send. It opens from what the
//! message holds, as it will go. One that could harm them waits for their word, as in the reader: a
//! forward carries files other people sent.

use std::sync::Arc;

use ore_core::file_risk::{self, FileRisk};
use ore_core::{OutgoingAttachment, Platform};
use rune::Tx;

use crate::ComposerHost;
use crate::asking::{Asking, Confirm, ask};
use crate::dock::ComposerId;

/// The person asked to open the file holding `data`, of composer `id`'s: it opens, or waits for their word
/// when that could harm them.
pub(crate) fn open<H: ComposerHost>(host: &mut H, id: ComposerId, data: &Arc<[u8]>, tx: &mut Tx) {
    let Some(composer) = host.dock().composer(id) else { return };
    let Some(writing) = composer.writing() else { return };
    let Some(file) = writing.draft.files.iter().find(|file| Arc::ptr_eq(&file.data, data)).cloned() else { return };
    match risk(&file, composer.carrying.carries(&file)) {
        None => host.open_file(file, tx),
        Some(risk) => {
            // What it asks shows over the composer in front.
            host.dock_mut().bring_forward(id);
            ask(host, id, Asking::OpenFile { file, risk });
        }
    }
}

/// How opening `file` could harm the person. A web page of their own is no risk; one a forward carries, as
/// `is_carried` says, may stand in for a site.
fn risk(file: &OutgoingAttachment, is_carried: bool) -> Option<FileRisk> {
    let platform = Platform::current();
    file_risk::assess(&file.file_name(platform), &file.mime_type, platform)
        .filter(|risk| is_carried || *risk != FileRisk::OpensInBrowser)
}

/// What the person is asked before `file` opens, `risk` being how that could harm them.
pub(crate) fn question(file: &OutgoingAttachment, risk: FileRisk) -> Confirm {
    let name = &file.name;
    let is = match risk {
        FileRisk::RunsCode => {
            let kind = file_risk::kind(name).map(|kind| format!(", {kind},")).unwrap_or_default();
            format!("“{name}”{kind} can run code or open another app.")
        }
        FileRisk::Mislabeled { sent_as, opens_as } => {
            format!("“{name}” was sent as {sent_as}, but opens as {opens_as}.")
        }
        FileRisk::OpensInBrowser => {
            format!("“{name}” opens as a web page in your browser, where it can look like any site.")
        }
    };
    Confirm {
        key: "open-file",
        title: "Open this file?",
        said: format!("{is} Open it only if you know where it came from.").into(),
        act: "Open Anyway",
        keep: "Cancel",
    }
}

/// The person said to open the file composer `id` asked about.
pub(crate) fn go_ahead<H: ComposerHost>(host: &mut H, id: ComposerId, tx: &mut Tx) {
    let asked = host.dock_mut().composer_mut(id).and_then(|composer| composer.questions.settle());
    if let Some(Asking::OpenFile { file, .. }) = asked {
        host.open_file(file, tx);
    }
}

#[cfg(test)]
mod tests;
