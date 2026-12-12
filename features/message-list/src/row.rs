use std::rc::Rc;

use ore_core::search::word_ranges;
use ore_core::selection::Event as Choice;
use ore_core::{Message, MessageId, Timestamp};
use ore_ui::face::Face;
use ore_ui::{Scheme, format, icons, space, surface, widgets};
use rune::{El, Mods, PointerPress, Tx, col, el, icon, row, text};

use crate::search::Marks;
use crate::{MessageListHost, ROW_HEIGHT, card, carrying, rows};

/// How a message shows in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shape {
    /// A row of the queue beside the stage: three lines, one message under another.
    Row,
    /// A card on the board, side by side with the next.
    Card,
}

impl Shape {
    /// How tall each is.
    pub(crate) fn height(self) -> f32 {
        match self {
            Self::Row => ROW_HEIGHT,
            Self::Card => card::HEIGHT,
        }
    }
}

/// The row's key in the virtual list: stable for the message wherever it sits.
pub(crate) fn key(id: MessageId) -> String {
    format!("message-{}", id.0)
}

/// What a search result marks: the words of each part in bold, and the excerpt of the body
/// where it has them, once cut, in place of the preview.
pub(crate) struct Found<'a> {
    marks: &'a Marks,
    pub(crate) excerpt: Option<&'a str>,
}

/// `line` with the words a search looks for in that part of a message in bold: plain while no
/// search is shown.
pub(crate) fn marked(found: Option<&Found>, words: fn(&Marks) -> &[String], line: &str) -> El {
    let marks = found.map(|found| word_ranges(words(found.marks), line)).unwrap_or_default();
    widgets::marked_text(line.to_owned(), &marks)
}

/// Message `i` as `shape` shows it. It is built lazily, so it looks its message up again rather
/// than trusting what the list saw when it was laid out. A draft's goes on with it on a
/// double-click, as a file opens from a list of files, and any is carried out of the list by a
/// press that travels ([`carrying`]).
pub(crate) fn build<H: MessageListHost>(host: &H, i: usize, shape: Shape, scheme: &Rc<Scheme>, now: Timestamp) -> El {
    let store = host.store();
    let Some(message) = rows(host).get(i).and_then(|id| store.message(*id)) else {
        return el().h(shape.height());
    };
    let list = host.message_list();
    let found = list
        .search
        .shown()
        .map(|found| Found { marks: &found.marks, excerpt: list.excerpts.get(&found.marks.body, message.id) });
    let id = message.id;
    let look = Look {
        chosen: host.selection().contains(id),
        in_menu: host.menu_messages().contains(&id),
        carried: list.carried.contains(&id),
    };
    // Ringed while unread: whose mail waits shows down the list before a word of it is read.
    let face = Face::new(&message.from.initials())
        .tint(scheme.tint_of(&message.from.email))
        .logo(host.logo(&message.from.email))
        .ringed(!message.is_read())
        .build(scheme)
        .key(format!("message-{}-face", id.0));
    let shown = match shape {
        Shape::Row => content(message, found.as_ref(), face, scheme, now),
        Shape::Card => card::content(message, found.as_ref(), face, store.conversation(id).len(), scheme, now),
    };
    let row = carrying::source::<H>(entry::<H>(shown, message, look, shape, scheme), id, scheme);
    if store.is_draft(id) { row.on_double_press(move |host: &mut H| host.edit_draft(id)) } else { row }
}

/// How a row stands out from the rest.
#[derive(Clone, Copy)]
struct Look {
    /// It is chosen: filled.
    chosen: bool,
    /// A context menu acts on it: outlined.
    in_menu: bool,
    /// The pointer carries it out of the list: faint where it stays.
    carried: bool,
}

/// Row `m` as it looks, beside its sender's `face`.
fn content(m: &Message, found: Option<&Found>, face: El, scheme: &Scheme, now: Timestamp) -> El {
    let k = &scheme.kit;
    let c = &k.c;
    let body = found.and_then(|found| found.excerpt).unwrap_or(&m.preview);
    let marked = |words, line: &str| marked(found, words, line);

    // An unread row reads heavier and in full ink; a read one steps back.
    let (weight, ink) = if m.is_read() { (k.ty.ui, c.text_muted) } else { (k.ty.ui_medium, c.text_base) };
    let mut top = row().w_full().gap(space::XS).center_y().child(
        marked(|marks| &marks.sender, m.from.display_name())
            .font(if m.is_read() { k.ty.ui } else { k.ty.ui_medium })
            .color(c.text_base)
            .truncate()
            .grow(1.0),
    );
    if m.has_files() {
        top = top.child(icon(&icons::PAPERCLIP, 12.0).color(c.icon_muted).label("Has attachments"));
    }
    if m.is_flagged() {
        top = top.child(icon(&icons::FLAG_FILLED, 12.0).color(scheme.signal).label("Flagged"));
    }
    top = top.child(text(format::short_date(m.received, now)).font(k.ty.small).color(c.text_muted));

    let lines = col()
        .grow(1.0)
        .shrink()
        .child(top)
        .child(marked(|marks| &marks.subject, m.display_subject()).font(weight).color(ink).truncate())
        .child(marked(|marks| &marks.body, body).font(k.ty.small).color(c.text_faint).truncate());
    row()
        .w_full()
        .h(ROW_HEIGHT)
        .px(space::SM + space::XS)
        .gap(space::SM + space::XS)
        .center_y()
        .radius(k.radius.md)
        .continuous_corners()
        .child(face)
        .child(lines)
}

/// `shown`, message `m` as a row or a card, as an entry of the list: named, chosen by a press as
/// the keys held with it say, asked for its menu by a secondary one, and standing out as `look`
/// says.
fn entry<H: MessageListHost>(shown: El, m: &Message, look: Look, shape: Shape, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let c = &k.c;
    let id = m.id;
    let (sender, subject) = (m.from.display_name(), m.display_subject());
    // The ring says a message is unread to the eye; its name says so to assistive technology.
    let name = if m.is_read() { format!("{sender}, {subject}") } else { format!("Unread, {sender}, {subject}") };
    let mut r = shown
        .role("option")
        .checked(look.chosen)
        .label(name)
        .on_press(move |host: &mut H, tx: &mut Tx| host.choose(choice(id, tx.mods())))
        .on_secondary_press(move |host: &mut H, at: PointerPress, _: &mut Tx| host.open_menu(id, at));
    r = k.interactive(r);
    if look.chosen {
        // Lifted off the page as the stage it is read on beside the queue: the two read as one thing.
        r = match shape {
            Shape::Row => r.fill(c.layer_02).border(1.0, surface::hairline(k)),
            Shape::Card => r.border(1.0, c.border_focus),
        };
    }
    if look.in_menu {
        // Just inside the entry's edge, where the list's padding can't clip it.
        r = r.outline(MENU_OUTLINE, -MENU_OUTLINE, c.border_focus);
    }
    if look.carried {
        r = r.opacity(carrying::HELD);
    }
    r
}

/// How thick the outline of a row a context menu acts on is.
const MENU_OUTLINE: f32 = 2.0;

/// What a press on row `message` chooses, by the keys held with it: ⇧ runs to it, ⌘ (Ctrl off
/// a Mac) adds it or takes it out, and a plain press chooses it on its own.
fn choice(message: MessageId, mods: Mods) -> Choice {
    if mods.shift {
        Choice::ExtendTo(message)
    } else if mods.cmd {
        Choice::Toggle(message)
    } else {
        Choice::Choose(message)
    }
}
