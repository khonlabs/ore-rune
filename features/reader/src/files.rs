//! A message's files: a chip for each that opens it when pressed, a button on it that saves it,
//! and the same two in its context menu. A file that could harm the person (it runs code, isn't
//! the kind of file its sender says, or opens as a web page) waits for their word before it
//! opens, as a link that could mislead does. The menu of a file a model can be given, a PDF, a
//! picture or text, also has the assistant read it, once the person has set one up.

use ore_ai::{GivenFile, Offer};
use ore_core::file_risk::{self, FileRisk};
use ore_core::{Attachment, MessageId, Platform};
use ore_ui::{Scheme, format, icons, space, widgets};
use rune::{El, PointerPress, Tx, col, el, icon, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Dialog, IconButton, IconButtonMetrics, IconButtonVariant, Kit, Loader, Menu,
    MenuItem,
};

use crate::{Asking, ReaderHost};

/// What is under way with a file, which its chip shows with a spinner in place of its Save button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileState {
    /// Nothing: it opens and saves as the person asks.
    #[default]
    Idle,
    /// It opens once its message is here from the server.
    Opening,
    /// It is on its way to where the person chose.
    Saving,
}

impl FileState {
    /// What is being done to file `name`; `None` when nothing is.
    fn doing(self, name: &str) -> Option<String> {
        match self {
            Self::Idle => None,
            Self::Opening => Some(format!("Opening {name}")),
            Self::Saving => Some(format!("Saving {name}")),
        }
    }
}

/// A file the person pressed, held because opening it could harm them, until they say whether to
/// open it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileCheck {
    message: MessageId,
    part: String,
    risk: FileRisk,
}

/// The menu of what can be done with a file, open where the person pressed it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FileMenu {
    message: MessageId,
    part: String,
    at: PointerPress,
}

impl FileMenu {
    /// Where the menu opened, when it is `message`'s file `part`'s.
    pub(crate) fn at_if_of(&self, message: MessageId, part: &str) -> Option<PointerPress> {
        (self.message == message && self.part == part).then_some(self.at)
    }
}

/// `message`'s files, a chip each, side by side and wrapping.
pub(crate) fn chips<H: ReaderHost>(host: &H, message: MessageId, files: &[&Attachment], scheme: &Scheme) -> El {
    let chips = files.iter().map(|file| chip(host, message, file, scheme));
    row().key(format!("reader-files-{}", message.0)).w_full().gap(space::SM).flex_wrap().children(chips)
}

/// One file: its name and size, which open it, and a button that saves it, a spinner in its
/// place while either is under way. Its context menu does the same.
fn chip<H: ReaderHost>(host: &H, message: MessageId, file: &Attachment, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let c = &k.c;
    let name = file.file_name(Platform::current());
    let size = format::file_size(file.size);
    let key = chip_key(message, &file.part);
    // The name as sent, hidden characters spelled out, when cleaning changed it.
    let help = match &file.sent_as {
        Some(sent_as) => format!("{name}\nSent as “{sent_as}”"),
        None => name.clone(),
    };
    let (open_part, menu_part) = (file.part.clone(), file.part.clone());
    let opens = row()
        .key(key.clone())
        .grow(1.0)
        .min_w(0.0)
        .gap(space::XS)
        .center_y()
        .pl(space::SM)
        .pr(space::XS)
        .py(space::XS)
        .role("button")
        .label(format!("Open {name}, {size}"))
        .help(help)
        .child(icon(&icons::FILE, 16.0).color(c.icon_muted))
        .child(text(name.clone()).font(k.ty.small).color(c.text_base).truncate().shrink())
        .child(text(size).font(k.ty.small).color(c.text_muted))
        .on_press(move |host: &mut H, tx: &mut Tx| open(host, message, &open_part, tx))
        .on_secondary_press(move |host: &mut H, at: PointerPress, _: &mut Tx| {
            host.reader_mut().asking = Some(Asking::FileMenu(FileMenu { message, part: menu_part.clone(), at }));
        });
    let at = host.reader().file_menu(message, &file.part);
    let opens = menu(host, message, &file.part, at, k.interactive(opens)).build_trigger(k);

    let trailing = if let Some(doing) = host.file_state(message, &file.part).doing(&name) {
        // The size of the button it stands in for, so nothing beside it moves.
        let side = k.metrics.icon_button.unwrap_or_else(|| IconButtonMetrics::kit(k)).get(ControlSize::Small).size;
        el().key(format!("{key}-busy")).size(side, side).center().label(doing).child(Loader::new().size(14.0).build(k))
    } else {
        let part = file.part.clone();
        IconButton::new(&icons::SAVE)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .label(format!("Save {name}…"))
            .help("Save…")
            .on_press(move |host: &mut H, tx: &mut Tx| host.save_file(message, &part, tx))
            .build(k)
            .key(format!("{key}-save"))
    };
    row()
        .max_w(CHIP_MAX_WIDTH)
        .center_y()
        .pr(space::XS)
        .radius(k.radius.md)
        .clip_rounded(k.radius.md)
        .border(1.0, c.border_muted)
        .child(opens)
        .child(trailing)
}

/// The widest a chip grows: a long name is cut short within it, whole in its tooltip.
const CHIP_MAX_WIDTH: f32 = 40.0 * space::SM;

fn chip_key(message: MessageId, part: &str) -> String {
    format!("reader-file-{}-{part}", message.0)
}

/// The context menu of `message`'s file `part`, on `trigger`: open where the person pressed
/// when `at` is some, closed otherwise. It has the assistant read the file too, where one is set
/// up and the file is of a kind a model is given.
fn menu<H: ReaderHost>(host: &H, message: MessageId, part: &str, at: Option<PointerPress>, trigger: El) -> Menu {
    let asks = host.assistant().offer() == Offer::Ready
        && host.store().attachment(message, part).is_ok_and(|file| GivenFile::of(message, file).is_some());
    let (open_part, save_part, ask_part) = (part.to_owned(), part.to_owned(), part.to_owned());
    let menu = rune_kit::context_menu(format!("{}-menu", chip_key(message, part)), trigger, at)
        .label("File")
        .item(MenuItem::new("Open").key("reader-file-menu-open").on_select_tx(move |host: &mut H, tx: &mut Tx| {
            dismiss(host);
            open(host, message, &open_part, tx);
        }))
        .item(MenuItem::new("Save…").key("reader-file-menu-save").on_select_tx(move |host: &mut H, tx: &mut Tx| {
            dismiss(host);
            host.save_file(message, &save_part, tx);
        }))
        .on_close(dismiss::<H>);
    if !asks {
        return menu;
    }
    menu.separator().item(
        MenuItem::new("Add to Assistant").key("reader-file-menu-assistant").icon(&icons::SPARKLES).on_select(
            move |host: &mut H| {
                dismiss(host);
                host.add_file_to_assistant(message, &ask_part);
            },
        ),
    )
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

/// What the reader lays over the window for files: the open context menu, and the question
/// whether to open a file that could harm the person.
pub(crate) fn overlays<H: ReaderHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    let k = &scheme.kit;
    match &host.reader().asking {
        Some(Asking::FileMenu(open)) => {
            menu(host, open.message, &open.part, Some(open.at), el()).build_overlay(k, layer);
        }
        Some(Asking::OpenFile(check)) => {
            if let Ok(file) = host.store().attachment(check.message, &check.part) {
                dialog::<H>(check, file, k, layer);
            }
        }
        _ => {}
    }
}

/// Whether to open a file that could harm the person, and why it could. Staying is the default,
/// as for a link: Cancel is the emphasised button, where a dialog's default goes, and Return
/// presses it. Only a deliberate press of Open Anyway opens the file.
fn dialog<H: ReaderHost>(check: &FileCheck, file: &Attachment, k: &Kit, layer: &mut Vec<El>) {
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

fn dismiss<H: ReaderHost>(host: &mut H) {
    host.reader_mut().stop_asking();
}

#[cfg(test)]
mod tests;
