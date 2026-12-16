//! A note's page, and what its pane has in its bar: the other notes, copying it, carrying it into
//! a message, and throwing it away.

use ore_core::NoteId;
use ore_ui::{Scheme, format, icons, space, surface};
use rune::{El, KeyEvent, TextStyle, Tx, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Menu, MenuItem, TextArea, TextAreaMetrics,
};

use crate::{NotesHost, Open, begin, focus, typed};

/// The widest the page's lines run.
const MEASURE: f32 = 88.0 * space::GRID;
/// The fewest lines the page has room for before it scrolls, however short its pane.
const LEAST_LINES: usize = 3;
/// How many notes the list offers.
const LISTED: usize = 12;
/// The widest the list gets.
const LIST: f32 = 36.0 * space::GRID;

/// How a note reads: a little larger than mail does, with room between its lines to think in.
fn hand(k: &Kit) -> TextStyle {
    let body = k.ty.body;
    TextStyle { line_height: (body.size * 1.6).round(), ..body }
}

/// The key of `part` of `note`'s page or bar: several notes are open side by side.
fn key(note: NoteId, part: &str) -> String {
    format!("note-{}-{part}", note.0)
}

pub(crate) fn view<H: NotesHost>(host: &H, note: NoteId, scheme: &Scheme) -> Option<El> {
    let k = &scheme.kit;
    let notes = host.notes();
    let writing = notes.writing(note)?;
    let mut page = k.clone();
    page.metrics.text_area = Some(TextAreaMetrics { style: hand(k), padding: space::LG });
    let area = TextArea::new(&writing.field)
        .plain()
        .rows(LEAST_LINES)
        .width(None)
        .label("Note")
        .placeholder("Jot something down…")
        .on_edit_opt(move |host: &mut H| host.notes_mut().writing_mut(note).map(|writing| &mut writing.field))
        .on_change(move |host: &mut H, tx: &mut Tx| typed(host, note, tx.clock()))
        .on_key(|_: &mut H, _: &KeyEvent, _: &mut Tx| false)
        .build(&page)
        .key(key(note, "field"));
    let held = el().w_full().max_w(MEASURE).grow(1.0).min_h(0.0).child(area.h_full());
    let asked = (notes.open == Open::Deleting(note)).then(|| deleting::<H>(note, k));
    let view = col().key(format!("note-{}", note.0)).w_full().h_full().min_h(0.0).items_center();
    Some(surface::dotted(k, view.children(asked).child(held)))
}

/// The question whether to delete `note`, over its page.
fn deleting<H: NotesHost>(note: NoteId, k: &Kit) -> El {
    let keep = Button::new("Cancel")
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .on_press(move |host: &mut H| {
            host.notes_mut().open = Open::Nothing;
            focus(host, note);
        })
        .build(k)
        .key(key(note, "keep"));
    let delete = Button::new("Delete")
        .variant(ButtonVariant::Danger)
        .control_size(ControlSize::Small)
        .on_press(move |host: &mut H| {
            let notes = host.notes_mut();
            notes.open = Open::Nothing;
            notes.forget(note);
            host.note_deleted(note);
        })
        .build(k)
        .key(key(note, "delete-confirm"));
    let asks = text("Delete this note for good?").font(k.ty.ui).color(k.c.text_base).truncate().shrink().min_w(0.0);
    row()
        .key(key(note, "deleting"))
        .w_full()
        .px(space::MD)
        .py(space::SM)
        .gap(space::SM)
        .center_y()
        .role("alertdialog")
        .label("Delete this note")
        .child(asks)
        .child(el().grow(1.0))
        .child(keep)
        .child(delete)
}

pub(crate) fn tools<H: NotesHost>(host: &H, note: NoteId, k: &Kit, layer: &mut Vec<El>) -> El {
    let blank = host.notes().writing(note).is_none_or(|writing| writing.note.is_blank());
    let tool = |glyph, label: &'static str| {
        let button = IconButton::new(glyph).variant(IconButtonVariant::GhostMuted).control_size(ControlSize::Small);
        button.label(label).help(label)
    };
    let copy = tool(&icons::DUPLICATE, "Copy Note");
    let copy = copy.disabled(blank).on_press(move |host: &mut H, tx: &mut Tx| {
        if let Some(writing) = host.notes().writing(note) {
            tx.copy(writing.note.text.clone());
        }
    });
    let write = tool(&icons::COMPOSE, "Use in a New Message");
    let write = write.disabled(blank || host.store().accounts().is_empty()).on_press(move |host: &mut H| {
        if let Some(text) = host.notes().writing(note).map(|writing| writing.note.text.clone()) {
            host.write_message(text);
        }
    });
    let delete = tool(&icons::TRASH, "Delete Note…");
    let delete = delete.disabled(blank).on_press(move |host: &mut H| host.notes_mut().open = Open::Deleting(note));
    row()
        .gap(space::XS)
        .center_y()
        .child(list(host, note, k, layer))
        .child(copy.build(k).key(key(note, "copy")))
        .child(write.build(k).key(key(note, "write")))
        .child(delete.build(k).key(key(note, "delete")))
}

/// The button that lists the notes, each a press away, and begins another.
fn list<H: NotesHost>(host: &H, note: NoteId, k: &Kit, layer: &mut Vec<El>) -> El {
    let notes = host.notes();
    let open = notes.open == Open::List(note);
    let trigger = IconButton::new(&icons::MESSAGE_LIST)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label("All Notes")
        .help("All Notes")
        .expanded(open)
        .on_press(move |host: &mut H| host.notes_mut().open = if open { Open::Nothing } else { Open::List(note) })
        .build(k)
        .key(key(note, "list"));
    let mut menu = Menu::new(key(note, "list-menu"))
        .label("All Notes")
        .trigger(trigger)
        .open(open)
        .max_width(LIST)
        .on_close(|host: &mut H| host.notes_mut().open = Open::Nothing)
        .item(MenuItem::new("New Note").key(key(note, "new")).icon(&icons::ADD).on_select(move |host: &mut H| {
            let new = begin(host);
            turn(host, note, new);
        }));
    let written = notes.written();
    if !written.is_empty() {
        menu = menu.separator();
    }
    let now = format::now();
    for other in written.into_iter().take(LISTED) {
        let id = other.id;
        menu = menu.item(
            MenuItem::new(other.title().unwrap_or_default())
                .key(key(note, &format!("list-{}", id.0)))
                .description(format::short_date(other.changed, now))
                .checked(id == note)
                .on_select(move |host: &mut H| turn(host, note, id)),
        );
    }
    menu.build(k, layer)
}

/// Shows `to` where `from` shows: one left blank goes.
fn turn<H: NotesHost>(host: &mut H, from: NoteId, to: NoteId) {
    host.notes_mut().open = Open::Nothing;
    if from != to {
        host.turn_note(from, to);
        crate::closed(host, from);
        // Where the other was open in a pane of its own, the one left blank had its pane still.
        if !host.notes().has(from) {
            host.note_deleted(from);
        }
    }
    focus(host, to);
}
