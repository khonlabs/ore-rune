//! What a message came with, under what it says: a tile for each file, its kind on its colour, its
//! name over its size. Pressing one opens it ([`opening`]), the button at its end saves it, and its
//! context menu does the same ([`menu`]). A name too long for its tile is cut in the middle, where
//! it says least: how it starts, which version it is and its extension stay.
//!
//! Several files are counted and weighed over their tiles, and saved together there. Many of them
//! show their first few until the person asks for the rest, so the next message stays near.
//!
//! A message whose server says only that it has files (Microsoft Graph) lists them once it is read
//! whole. Until then, one tile stands where theirs will, and says how far they have come.

mod menu;
mod opening;

use ore_core::{Attachment, Message, MessageId, Platform, file_risk};
use ore_ui::prose::TextScale;
use ore_ui::widgets::{self, WORK_SHOWS_AFTER};
use ore_ui::{Scheme, format, icons, space, surface};
use rune::{El, PointerPress, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Loader};

use crate::{Asking, ReaderHost, Reading};

pub(crate) use menu::FileMenu;
pub use opening::ask_before_opening;
pub(crate) use opening::{FileCheck, open};

/// What is under way with a file, which its tile says in place of its size, a spinner in place of
/// its Save button's glyph.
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
    /// What is being done to the file, in a word; `None` when nothing is.
    fn doing(self) -> Option<&'static str> {
        match self {
            Self::Idle => None,
            Self::Opening => Some("Opening"),
            Self::Saving => Some("Saving"),
        }
    }
}

/// How many files show before the person asks for the rest. Past `most`, only the `first` do:
/// never so few left out that showing them would have taken hardly more room.
#[derive(Clone, Copy)]
pub(crate) struct Room {
    most: usize,
    first: usize,
}

impl Room {
    /// In a thread's card, two tiles or more to a row.
    pub(crate) const CARD: Self = Self { most: 12, first: 8 };
    /// In a chat's bubble, mostly one to a row, which keeps the messages round it in sight.
    pub(crate) const BUBBLE: Self = Self { most: 6, first: 4 };
}

/// How wide a tile is where there is room: two stand side by side in a card as the window opens,
/// one in a bubble. Narrower than this, a tile is as wide as what it stands in.
const TILE: f32 = 30.0 * space::GRID;
/// How large its kind is shown: as tall as its two lines.
const KIND: f32 = 4.0 * space::GRID;
/// The room it keeps at its end for the button that saves its file.
const SAVE_ROOM: f32 = 5.0 * space::GRID;

/// What `message` came with, as far as Ore knows, in the `room` it has: none when it came with
/// nothing.
pub(crate) fn view<H: ReaderHost>(host: &H, message: &Message, room: Room, scheme: &Scheme) -> Option<El> {
    let files: Vec<&Attachment> = message.files().collect();
    if files.is_empty() {
        return message.has_files().then(|| unlisted(host, message.id, scheme));
    }
    let id = message.id;
    let folds = files.len() > room.most;
    let all = !folds || host.reader().all_files.contains(&id);
    let shown = if all { files.len() } else { room.first };
    let tiles = files.iter().take(shown).map(|file| tile(host, id, file, scheme));
    let tiles = row().w_full().gap(space::SM).flex_wrap().children(tiles);
    let mut view = col().key(format!("reader-files-{}", id.0)).w_full().gap(space::SM);
    if files.len() > 1 {
        view = view.child(head::<H>(id, &files, scheme));
    }
    view = view.child(tiles);
    if folds {
        view = view.child(fold::<H>(id, files.len() - room.first, all, scheme));
    }
    Some(view)
}

/// How many `files` `message` came with and how large they are together, and the button that saves
/// them all.
fn head<H: ReaderHost>(message: MessageId, files: &[&Attachment], scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let size = format::file_size(files.iter().map(|file| file.size).sum());
    let save = Button::new("Save All…")
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .on_press(move |host: &mut H, tx: &mut Tx| host.save_files(message, tx))
        .build(k)
        .key(format!("reader-files-{}-save", message.0));
    row()
        .w_full()
        .gap(space::SM)
        .center_y()
        .child(text(format!("{} files · {size}", files.len())).font(k.ty.small).color(k.c.text_muted).truncate())
        .child(save)
}

/// The button under a message's first files that shows the `rest`, and puts them away again.
fn fold<H: ReaderHost>(message: MessageId, rest: usize, shown: bool, scheme: &Scheme) -> El {
    Button::new(if shown { "Show Fewer".to_owned() } else { format!("Show {rest} More") })
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .expanded(shown)
        .on_press(move |host: &mut H| host.reader_mut().turn_files(message))
        .build(&scheme.kit)
        .key(format!("reader-files-{}-more", message.0))
        .self_start()
}

/// One file: its kind, its name and its size, which open it, and over their end the button that
/// saves it. The two stand beside each other for the keys and for assistive technology, which
/// take a button in a button for one.
fn tile<H: ReaderHost>(host: &H, message: MessageId, file: &Attachment, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let c = &k.c;
    let words = Words::of(host.text_scale(), k);
    let name = file.file_name(Platform::current());
    let size = format::file_size(file.size);
    let key = file_key(message, &file.part);
    let doing = host.file_state(message, &file.part).doing();

    let said = |says: String| text(says).font(words.detail).color(c.text_muted).truncate().w_full();
    let detail = widgets::work_slot(
        said(size.clone()).key("size"),
        doing.map(|doing| said(format!("{doing}…")).key("doing")),
        WORK_SHOWS_AFTER,
    );
    let lines = col()
        .grow(1.0)
        .min_w(0.0)
        .child(
            text(name.clone()).font(words.name).color(c.text_base).truncate_middle().help_when_truncated(name.clone()),
        )
        .child(detail.w_full().h(words.detail.line_height));

    let (open_part, menu_part) = (file.part.clone(), file.part.clone());
    let mut opens = row()
        .key(key.clone())
        .w_full()
        .gap(space::SM)
        .center_y()
        .padding(space::SM)
        // Clear of the button at its end.
        .pr(SAVE_ROOM)
        .radius(k.radius.md)
        .continuous_corners()
        .role("button")
        .focusable(true)
        // As a file does in the system's own lists.
        .press_on_return()
        .label(match doing {
            Some(doing) => format!("{doing} {name}"),
            None => format!("Open {name}, {size}"),
        })
        .child(widgets::file_tile(scheme, file_risk::extension(&name).as_deref(), words.scale.length(KIND)))
        .child(lines)
        .on_press(move |host: &mut H, tx: &mut Tx| open(host, message, &open_part, tx))
        .on_secondary_press(move |host: &mut H, at: PointerPress, _: &mut Tx| {
            menu::open_menu(host, message, &menu_part, at);
        });
    if let Some(sent_as) = &file.sent_as {
        // Hidden characters spelled out: cleaning took them from the name it shows.
        opens = opens.help(format!("{name}\nSent as “{sent_as}”"));
    }
    let opens = menu::trigger(host, message, &file.part, k.interactive(opens), scheme);

    let part = file.part.clone();
    let glyph = widgets::working_glyph(k, &icons::SAVE, ControlSize::Small, doing.is_some(), WORK_SHOWS_AFTER);
    let save = IconButton::from_el(glyph)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label(format!("Save {name}…"))
        .help("Save…")
        .on_press(move |host: &mut H, tx: &mut Tx| host.save_file(message, &part, tx))
        .build(k)
        .key(format!("{key}-save"));
    frame(words.scale, scheme)
        .child(opens.w_full())
        .child(row().pin(None, Some(0.0), Some(space::SM), Some(0.0)).center_y().child(save))
}

/// What stands where `message`'s files will: that it has some, and how far they have come, which
/// is as far as the message has.
fn unlisted<H: ReaderHost>(host: &H, message: MessageId, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let c = &k.c;
    let (says, comes) = match host.reading(message) {
        Reading::Pending => ("Coming with the message", true),
        // What it says was known already, and it is asked for whole beside it, or was in vain.
        Reading::Read(_) => ("Not downloaded yet", false),
        Reading::Failed(_) => ("Not downloaded", false),
        Reading::Unavailable => ("Not on this computer", false),
    };
    let words = Words::of(host.text_scale(), k);
    let (kind, mark) = (words.scale.length(KIND), words.scale.length(space::MD));
    let glyph = widgets::work_slot(
        icon(&icons::PAPERCLIP, mark).color(c.icon_muted).key("glyph"),
        comes.then(|| Loader::new().size(mark).color(c.icon_muted).build(k).key("loader")),
        WORK_SHOWS_AFTER,
    );
    let lines = col()
        .grow(1.0)
        .min_w(0.0)
        .child(text("Files").font(words.name).color(c.text_base))
        .child(text(says).font(words.detail).color(c.text_muted).truncate());
    let line = row()
        .w_full()
        .gap(space::SM)
        .center_y()
        .padding(space::SM)
        .child(el().size(kind, kind).center().child(glyph.size(mark, mark)))
        .child(lines);
    frame(words.scale, scheme).key(format!("reader-files-{}-unlisted", message.0)).child(line)
}

/// How a tile's words are set: as large as the person reads what came with them, the tile with
/// them.
struct Words {
    scale: TextScale,
    name: TextStyle,
    detail: TextStyle,
}

impl Words {
    fn of(scale: TextScale, k: &Kit) -> Self {
        Self { scale, name: scale.style(k.ty.small_medium), detail: scale.style(k.ty.small) }
    }
}

/// A tile, empty, for words at `scale`.
fn frame(scale: TextScale, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    el().w(scale.length(TILE))
        .min_w(0.0)
        .shrink()
        .radius(k.radius.md)
        .continuous_corners()
        .border(surface::LINE, surface::hairline(k))
}

fn file_key(message: MessageId, part: &str) -> String {
    format!("reader-file-{}-{part}", message.0)
}

/// What the reader lays over the window for files: the open context menu, and the question
/// whether to open a file that could harm the person.
pub(crate) fn overlays<H: ReaderHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    match &host.reader().asking {
        Some(Asking::FileMenu(open)) => menu::overlay(host, open, scheme, layer),
        Some(Asking::OpenFile(check)) => {
            if let Some(file) = check.file(host.store()) {
                opening::dialog::<H>(check, file, &scheme.kit, layer);
            }
        }
        _ => {}
    }
}

fn dismiss<H: ReaderHost>(host: &mut H) {
    host.reader_mut().stop_asking();
}

#[cfg(test)]
mod tests;
