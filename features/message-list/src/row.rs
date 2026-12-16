use std::rc::Rc;

use ore_core::search::word_ranges;
use ore_core::selection::Event as Choice;
use ore_core::{Gathered, MailStore, Message, MessageId, Scope, Timestamp};
use ore_ui::face::Face;
use ore_ui::{Scheme, format, icons, space, surface, widgets};
use rune::{El, Mods, PointerPress, Tx, col, el, icon, row, text};

use crate::search::Marks;
use crate::{MessageListHost, ROW_HEIGHT, carrying, chosen_in, hover, rows};

/// The row's key in the virtual list: stable for the message wherever it sits.
pub(crate) fn key(id: MessageId) -> String {
    format!("message-{}", id.0)
}

/// What a search result marks: the words of each part in bold, and the excerpt of the body
/// where it has them, once cut, in place of the preview.
struct Found<'a> {
    marks: &'a Marks,
    excerpt: Option<&'a str>,
}

/// Row `i`. A virtual row is built lazily, so it looks its message up again rather than trusting
/// what the list saw when it was laid out. A draft's row goes on with it on a double-click, as a
/// file opens from a list of files, and any row is carried out of the list by a press that
/// travels ([`carrying`]). The pointer over a row shows what it offers ([`hover`]).
pub(crate) fn build<H: MessageListHost>(host: &H, i: usize, scheme: &Rc<Scheme>, now: Timestamp) -> El {
    let store = host.store();
    let Some(message) = rows(host).get(i).and_then(|id| store.message(*id)) else {
        return el().h(ROW_HEIGHT);
    };
    let list = host.message_list();
    let found = list
        .search
        .shown()
        .map(|found| Found { marks: &found.marks, excerpt: list.excerpts.get(&found.marks.body, message.id) });
    let id = message.id;
    // The message chosen of it: its own, or one of the conversation it stands for.
    let chosen_as = chosen_in(host, id);
    let chosen = chosen_as.is_some_and(|message| host.selection().contains(message));
    let look = Look {
        chosen,
        // Chosen with none open: Gmail's checked rows.
        checked: chosen && host.selection().open().is_none(),
        cursor: host.selection().cursor().is_some_and(|cursor| chosen_as == Some(cursor)),
        in_menu: host.menu_messages().contains(&id),
        carried: list.carried.contains(&id),
    };
    let mut gist = match host.conversations() {
        true => store.gathered(id).map_or_else(|| Gist::of(store, message), Gist::gathered),
        false => Gist::of(store, message),
    };
    // Ringed while unread: whose mail waits shows down the list before a word of it is read.
    let face = Face::new(&message.from.initials())
        .tint(scheme.tint_of(&message.from.email))
        .logo(host.logo(&message.from.email))
        .ringed(gist.unread)
        .build(scheme);
    gist.labels = store
        .labels_of(message)
        .into_iter()
        .filter(|label| host.scope() != Scope::Mailbox(label.id))
        .map(|label| label.title().to_owned())
        .collect();
    let face = hover::face::<H>(id, face, look.checked, &scheme.kit);
    let actions = hover::actions(host, message, &gist, &scheme.kit);
    let content = content::<H>(message, &gist, found, look, face, scheme, now).child(actions);
    let row = carrying::source::<H>(content, id, scheme);
    if store.is_draft(id) { row.on_double_press(move |host: &mut H| host.edit_draft(id)) } else { row }
}

/// What a row says of the message it stands for, or of the conversation: who wrote, how many
/// messages there are, and whether any is unread, flagged, important or carries files.
pub(crate) struct Gist {
    /// Who wrote: the sender, or each who wrote in the conversation, "me" among them.
    pub(crate) sender: String,
    /// How many messages the row stands for.
    pub(crate) count: usize,
    pub(crate) unread: bool,
    pub(crate) flagged: bool,
    /// Whether it is marked important; `None` where its account marks no importance.
    pub(crate) important: Option<bool>,
    pub(crate) files: bool,
    /// The labels it wears besides the one the list shows, as Gmail's chips before the subject.
    pub(crate) labels: Vec<String>,
}

impl Gist {
    fn of(store: &MailStore, m: &Message) -> Self {
        let sender = m.from.display_name().to_owned();
        Self {
            sender,
            count: 1,
            unread: !m.is_read(),
            flagged: m.is_flagged(),
            important: store.importance(m),
            files: m.has_files(),
            labels: Vec::new(),
        }
    }

    fn gathered(gathered: Gathered) -> Self {
        let Gathered { senders, count, unread, flagged, important, files } = gathered;
        Self { sender: senders.join(", "), count, unread, flagged, important, files, labels: Vec::new() }
    }
}

/// How a row stands out from the rest.
#[derive(Clone, Copy)]
struct Look {
    /// It is chosen: filled.
    chosen: bool,
    /// It is chosen with none open: a tick in place of its face.
    checked: bool,
    /// The keyboard is on it among several chosen rows (Gmail's x, j and k): edged.
    cursor: bool,
    /// A context menu acts on it: outlined.
    in_menu: bool,
    /// The pointer carries it out of the list: faint where it stays.
    carried: bool,
}

/// Row `m` as it looks, saying `gist`, beside its sender's `face`.
fn content<H: MessageListHost>(
    m: &Message,
    gist: &Gist,
    found: Option<Found>,
    look: Look,
    face: El,
    scheme: &Scheme,
    now: Timestamp,
) -> El {
    let k = &scheme.kit;
    let c = &k.c;
    let sender = gist.sender.as_str();
    let subject = m.display_subject();
    let body = found.as_ref().and_then(|found| found.excerpt).unwrap_or(&m.preview);
    let marked = |words: fn(&Marks) -> &[String], line: &str| {
        let marks = found.as_ref().map(|found| word_ranges(words(found.marks), line)).unwrap_or_default();
        widgets::marked_text(line.to_owned(), &marks)
    };

    // An unread row reads heavier and in full ink; a read one steps back.
    let (weight, ink) = if gist.unread { (k.ty.ui_medium, c.text_base) } else { (k.ty.ui, c.text_muted) };
    let mut top = row().w_full().gap(space::XS).center_y();
    top =
        top.child(marked(|marks| &marks.sender, sender).font(weight).color(c.text_base).truncate().shrink().min_w(0.0));
    // How many messages a conversation holds, as Gmail counts them after its people.
    if gist.count > 1 {
        top = top.child(
            text(gist.count.to_string()).key(format!("message-{}-count", m.id.0)).font(k.ty.small).color(c.text_muted),
        );
    }
    top = top.child(el().grow(1.0));
    if gist.files {
        top = top.child(icon(&icons::PAPERCLIP, 12.0).color(c.icon_muted).label("Has attachments"));
    }
    if let Some(important) = gist.important {
        top = top.child(hover::importance::<H>(m.id, important, scheme));
    }
    top = top.child(hover::flag::<H>(m.id, gist, scheme));
    top = top.child(text(format::short_date(m.received, now)).font(k.ty.small).color(c.text_muted));

    let subject_line = gist
        .labels
        .iter()
        .take(MOST_CHIPS)
        .fold(row().w_full().gap(space::XS).center_y(), |line, label| line.child(chip(label, scheme)))
        .child(marked(|marks| &marks.subject, subject).font(weight).color(ink).truncate().grow(1.0).min_w(0.0));
    let lines = col()
        .grow(1.0)
        .shrink()
        .child(top)
        .child(subject_line)
        .child(marked(|marks| &marks.body, body).font(k.ty.small).color(c.text_faint).truncate());

    let id = m.id;
    // The ring says a row is unread to the eye; its name says so to assistive technology.
    let mut name = if gist.unread { format!("Unread, {sender}, {subject}") } else { format!("{sender}, {subject}") };
    if gist.count > 1 {
        name = format!("{name}, {} messages", gist.count);
    }
    if !gist.labels.is_empty() {
        name = format!("{name}, labelled {}", gist.labels.join(", "));
    }
    let mut r = row()
        .w_full()
        .h(ROW_HEIGHT)
        .px(space::SM + space::XS)
        .gap(space::SM + space::XS)
        .center_y()
        .radius(k.radius.md)
        .continuous_corners()
        .role("option")
        .checked(look.chosen)
        .label(name)
        .child(face)
        .child(lines)
        .on_press(move |host: &mut H, tx: &mut Tx| host.choose(choice(id, tx.mods())))
        .on_secondary_press(move |host: &mut H, at: PointerPress, _: &mut Tx| host.open_menu(id, at));
    // What it holds follows its edges as a pane beside it comes, goes or changes width.
    r = k.interactive(r).hover_group_pointer().animate_layout();
    if look.chosen {
        // Lifted off the page as the card it opens beside the list: the two read as one thing.
        r = r.fill(c.layer_02).border(1.0, surface::hairline(k));
    }
    if look.in_menu {
        // Just inside the row's edge, where the list's padding can't clip it.
        r = r.outline(MENU_OUTLINE, -MENU_OUTLINE, c.border_focus);
    } else if look.cursor {
        r = r.outline(CURSOR_OUTLINE, -CURSOR_OUTLINE, c.border_focus);
    }
    if look.carried {
        r = r.opacity(carrying::HELD);
    }
    r
}

/// How many label chips a row shows before its subject: more would leave the subject no room.
const MOST_CHIPS: usize = 2;

/// A label the message wears, as a quiet chip: its name, edged, in the muted ink.
fn chip(label: &str, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    text(label.to_owned())
        .font(k.ty.small)
        .color(k.c.text_muted)
        .truncate()
        .max_w(CHIP_WIDEST)
        .px(space::XS)
        .radius(k.radius.sm)
        .border(1.0, k.c.border_muted)
        .shrink()
}

/// How wide a chip grows before its name is cut short.
const CHIP_WIDEST: f32 = 96.0;

/// How thick the outline of a row a context menu acts on is.
const MENU_OUTLINE: f32 = 2.0;
/// How thick the edge of the row the keyboard is on among several is: finer than a menu's, as
/// it only says where the keyboard is.
const CURSOR_OUTLINE: f32 = 1.0;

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
