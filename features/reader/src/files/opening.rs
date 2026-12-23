//! Opening a message's file, and the question that comes first where it could harm the person: a
//! file that runs code, isn't the kind of file its sender says, or opens as a web page waits for
//! their word before it opens, as a link that could mislead does.

use ore_core::file_risk::{self, FileRisk};
use ore_core::{Attachment, MailStore, MessageId, Platform};
use ore_ui::{space, widgets};
use rune::{El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Kit};

use super::dismiss;
use crate::{Asking, ReaderHost};

/// A file the person pressed, held because opening it could harm them, until they say whether to
/// open it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileCheck {
    message: MessageId,
    part: String,
    risk: FileRisk,
}

impl FileCheck {
    /// The file it asks about, while its message has it.
    pub(crate) fn file<'s>(&self, store: &'s MailStore) -> Option<&'s Attachment> {
        store.attachment(self.message, &self.part).ok()
    }

    pub(crate) fn rename(&mut self, now: impl Fn(MessageId) -> MessageId) {
        self.message = now(self.message);
    }
}

/// The person asked to open `message`'s file `part`: it opens, or waits for their word when
/// opening it could harm them.
pub(crate) fn open<H: ReaderHost>(host: &mut H, message: MessageId, part: &str, tx: &mut Tx) {
    if !ask_before_opening(host, message, part) {
        host.open_file(message, part, tx);
    }
}

/// Asks the person whether to open `message`'s file `part`, when opening it could harm them:
/// judged by the name it is written under, whose extension decides the app that opens it. False
/// when it couldn't, and nothing is asked.
pub fn ask_before_opening<H: ReaderHost>(host: &mut H, message: MessageId, part: &str) -> bool {
    let Ok(file) = host.store().attachment(message, part) else { return false };
    let platform = Platform::current();
    let Some(risk) = file_risk::assess(&file.file_name(platform), &file.mime_type, platform) else { return false };
    host.reader_mut().asking = Some(Asking::OpenFile(FileCheck { message, part: part.to_owned(), risk }));
    true
}

/// Whether to open a file that could harm the person, and why it could. Staying is the default,
/// as for a link: Cancel is the emphasised button, where a dialog's default goes, and Return
/// presses it. Only a deliberate press of Open Anyway opens the file.
pub(super) fn dialog<H: ReaderHost>(check: &FileCheck, file: &Attachment, k: &Kit, layer: &mut Vec<El>) {
    let lines = reasons(check.risk, file).into_iter().enumerate().map(|(i, line)| {
        let line = text(line).font(k.ty.ui).wrap();
        // The first says what the file is; the rest why that matters.
        if i == 0 { line.color(k.c.text_base) } else { line.color(k.c.text_muted) }
    });
    let footer = row()
        .gap(space::SM)
        .child(
            Button::new("Open Anyway")
                .variant(ButtonVariant::Danger)
                .on_press(open_anyway::<H>)
                .build(k)
                .key("reader-file-open-anyway"),
        )
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Submit)
                .on_press(dismiss::<H>)
                .build(k)
                .key("reader-file-cancel")
                .default_button()
                .autofocus(),
        );
    Dialog::new("reader-file-check", "Open this file?")
        .child(widgets::dialog_body(k, col().gap(space::SM).children(lines)))
        .footer(footer)
        .fit()
        .open(true)
        .on_close(dismiss::<H>)
        .build(k, layer);
}

/// What the risk of opening `file` is, a sentence each: what the file is, what its extension
/// does, the name it was sent as when cleaning changed it, and what to weigh.
fn reasons(risk: FileRisk, file: &Attachment) -> Vec<String> {
    let name = file.file_name(Platform::current());
    let extension = file_risk::extension(&name).unwrap_or_default();
    let mut lines = match risk {
        FileRisk::RunsCode => {
            let kind = file_risk::kind(&name).map(|kind| format!(" ({kind})")).unwrap_or_default();
            vec![format!("“{name}” can run code or open another app."), format!("Its extension is .{extension}{kind}.")]
        }
        FileRisk::Mislabeled { sent_as, opens_as } => vec![
            format!("“{name}” isn’t the kind of file the sender says it is."),
            format!("The sender labelled it {sent_as}, but its extension .{extension} opens it as {opens_as}."),
        ],
        FileRisk::OpensInBrowser => vec![
            format!("“{name}” opens as a web page in your browser."),
            "A page opened from this computer can look like any site, a sign-in form included. Don’t enter a \
             password or card number in it."
                .to_owned(),
        ],
    };
    if let Some(sent_as) = &file.sent_as {
        lines.push(format!("The sender named it “{sent_as}”."));
    }
    lines.push("Open it only if you trust the sender and were expecting this file.".to_owned());
    lines
}

fn open_anyway<H: ReaderHost>(host: &mut H, tx: &mut Tx) {
    if let Some(Asking::OpenFile(check)) = host.reader_mut().asking.take() {
        host.open_file(check.message, &check.part, tx);
    }
}

#[cfg(test)]
mod tests;
