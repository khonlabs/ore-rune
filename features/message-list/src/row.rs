mod found;

use std::rc::Rc;

use ore_core::density::Density;
use ore_core::search::{Needle, word_ranges};
use ore_core::selection::Event as Choice;
use ore_core::{Attachment, Gathered, MailStore, Mailbox, Message, MessageId, Scope, Timestamp};
use ore_ui::face::{self, Face};
use ore_ui::{Scheme, format, icons, space, surface, widgets};
use rune::{Color, El, Mods, PointerPress, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::Kit;

use crate::search::Marks;
use crate::{MessageListHost, as_chosen, carrying, chosen_in, hover, row_height};
use found::{Found, Line};

/// The row's key in the virtual list: stable for the message wherever it sits.
pub(crate) fn key(id: MessageId) -> String {
    format!("message-{}", id.0)
}

/// The row of `id`. A virtual row is built lazily, so it looks its message up again rather than
/// trusting what the list saw when it was laid out. A draft's row goes on with it on a
/// double-click, as a file opens from a list of files, and any row is carried out of the list by a
/// press that travels ([`carrying`]). The pointer over a row shows what it offers ([`hover`]). How
/// much of its message it shows is the host's [`MessageListHost::density`].
pub(crate) fn build<H: MessageListHost>(host: &H, id: MessageId, scheme: &Rc<Scheme>, now: Timestamp) -> El {
    let store = host.store();
    let density = host.density();
    let Some(message) = store.message(id) else {
        return el().h(row_height(density));
    };
    let list = host.message_list();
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
    let gist = Gist::shown(host, message, now);
    // Ringed while unread: whose mail waits shows down the list before a word of it is read.
    let face_size = face_size(density);
    let face = Face::new(&message.from.initials())
        .tint(scheme.tint_of(&message.from.email))
        .logo(host.logo(&message.from.email))
        .size(face_size)
        .ringed(gist.unread)
        .build(scheme);
    let face = hover::face::<H>(id, face, face_size, look.checked, &scheme.kit);
    let actions = hover::actions(host, message, &gist, density, &scheme.kit);
    let found = list.search.shown().map(|found| Found::new(message, &gist.sender, &found.marks, &list.excerpts));
    let said = Said { message, gist: &gist, found, scheme, now };
    let lines = match density {
        Density::Full => said.full(),
        Density::Compact => said.compact(),
    };
    let content = frame::<H>(id, said.name(), look, face, lines, density, &scheme.kit).child(actions);
    let row = carrying::source::<H>(content, id, scheme);
    if store.is_draft(id) { row.on_double_press(move |host: &mut H| host.edit_draft(id)) } else { row }
}

/// What a row says of the message it stands for, or of the conversation: who wrote, how many
/// messages there are, whether any is unread, flagged, important or carries files, and when one
/// scheduled goes.
pub(crate) struct Gist<'a> {
    /// Who wrote: the sender, or each who wrote in the conversation, "me" among them.
    pub(crate) sender: String,
    /// How many messages the row stands for.
    pub(crate) count: usize,
    pub(crate) unread: bool,
    pub(crate) flagged: bool,
    /// Whether it is marked important; `None` where its account marks no importance.
    pub(crate) important: Option<bool>,
    pub(crate) files: bool,
    /// When its server sends what the person scheduled of it, the first to go; `None` where none
    /// waits.
    pub(crate) scheduled: Option<Timestamp>,
    /// The labels it, or any message of its conversation, wears but the one the list shows, as Gmail's
    /// chips before the subject.
    pub(crate) labels: Vec<&'a Mailbox>,
}

impl<'a> Gist<'a> {
    /// What the row of `message` says: of its conversation, while the list is by conversation.
    pub(crate) fn shown<H: MessageListHost>(host: &'a H, message: &Message, now: Timestamp) -> Self {
        let store = host.store();
        let gathered = if host.conversations() { store.gathered(message.id, now) } else { None };
        let gist = gathered.map_or_else(|| Self::of(store, message, now), |gathered| Self::gathered(store, gathered));
        let labels = gist.labels.into_iter().filter(|label| host.scope() != Scope::Mailbox(label.id)).collect();
        Self { labels, ..gist }
    }

    fn of(store: &'a MailStore, m: &Message, now: Timestamp) -> Self {
        let sender = m.from.display_name().to_owned();
        Self {
            sender,
            count: 1,
            unread: !m.is_read(),
            flagged: m.is_flagged(),
            important: store.importance(m),
            files: m.has_files(),
            scheduled: store.scheduled_for(m, now),
            labels: store.labels_of(&[m]),
        }
    }

    fn gathered(store: &'a MailStore, gathered: Gathered) -> Self {
        let Gathered { senders, count, unread, flagged, important, files, labels, scheduled } = gathered;
        let labels = labels.into_iter().filter_map(|label| store.mailbox(label)).collect();
        Self { sender: senders.join(", "), count, unread, flagged, important, files, scheduled, labels }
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

/// How large a row's face is: as tall as its three lines in full, as a line's height in compact.
pub(crate) fn face_size(density: Density) -> f32 {
    match density {
        Density::Full => face::SIZE,
        Density::Compact => face::SMALL,
    }
}

/// What a row says of its message, and how it marks what a search found in it.
struct Said<'a> {
    message: &'a Message,
    gist: &'a Gist<'a>,
    found: Option<Found<'a>>,
    scheme: &'a Scheme,
    now: Timestamp,
}

impl Said<'_> {
    /// In full, three lines: who wrote, what it is marked as and when, the subject, and the start
    /// of what it says.
    fn full(&self) -> El {
        let top = row()
            .w_full()
            .gap(space::XS)
            .center_y()
            .child(self.sender().shrink())
            .children(self.count())
            .child(el().grow(1.0))
            .children(self.ends());
        col().grow(1.0).shrink().child(top).child(self.subject_line().w_full()).child(self.preview().w_full())
    }

    /// Compact, one line, as Gmail's and Superhuman's: who wrote in a column of their own, the
    /// subject with the start of what it says after it in the faint ink, what it is marked as, and
    /// when. The subject keeps its room and the preview has what is left; but the file a search
    /// found it by, which says why it is here, keeps up to half of theirs.
    fn compact(&self) -> El {
        let m = self.message;
        let sender = row()
            .key(format!("message-{}-sender", m.id.0))
            .w(SENDER_COLUMN)
            .max_w_frac(SENDER_SHARE)
            .min_w(0.0)
            .gap(space::XS)
            .center_y()
            .child(self.sender().shrink())
            .children(self.count());
        let preview = match self.file_found() {
            Some(_) => self.preview().max_w_frac(FILE_SHARE),
            None => self.preview().grow(1.0).min_w(0.0),
        };
        let said = row()
            .grow(1.0)
            .min_w(0.0)
            .gap(space::SM)
            .center_y()
            .child(self.subject_line().shrink().min_w(0.0))
            .child(preview);
        row().grow(1.0).shrink().min_w(0.0).gap(space::SM).center_y().child(sender).child(said).children(self.ends())
    }

    /// The file a search found it by, where the row names one.
    fn file_found(&self) -> Option<&Attachment> {
        match self.found.as_ref()?.line {
            Line::File { file, .. } => Some(file),
            Line::Says(_) => None,
        }
    }

    /// The start of what it says, in the faint ink; or what a search found it by ([`Found`]).
    fn preview(&self) -> El {
        let k = &self.scheme.kit;
        let faint = |line: El| line.font(k.ty.small).color(k.c.text_faint).truncate();
        match self.found.as_ref().map(|found| &found.line) {
            None => faint(text(self.message.preview.clone())),
            Some(Line::Says(says)) => faint(self.marked(|marks| &marks.body, says)),
            Some(Line::File { name, .. }) => row()
                .gap(space::XS)
                .center_y()
                .child(icon(&icons::PAPERCLIP, MARK).color(k.c.icon_muted))
                .child(faint(self.marked(|marks| &marks.files, name)).shrink().min_w(0.0)),
        }
    }

    /// What closes the row's first line: a clock while any of it is scheduled, a paperclip while it
    /// carries files it doesn't name, what it is marked as, and when it came.
    fn ends(&self) -> impl Iterator<Item = El> {
        self.scheduled().into_iter().chain(self.files()).chain(self.marks()).chain([self.date()])
    }

    /// A clock while its server keeps any of it to send later, which says when under the pointer.
    /// Keyed `message-{id}-scheduled`.
    fn scheduled(&self) -> Option<El> {
        let said = format!("Scheduled for {}", format::coming(self.gist.scheduled?, self.now));
        let clock = icon(&icons::CLOCK, MARK).color(self.scheme.kit.c.icon_muted).label(said.clone()).help(said);
        Some(clock.key(format!("message-{}-scheduled", self.message.id.0)))
    }

    /// What it is marked as, only while it is, as Apple Mail and Notion Mail show it at the
    /// row's end, and as the reader's header does: important in the muted ink, flagged in the
    /// signal colour. Glyphs alone: the row's buttons turn either over ([`hover::actions`]).
    /// Keyed `message-{id}-marked-important` and `message-{id}-flagged`.
    fn marks(&self) -> impl Iterator<Item = El> {
        let (c, id) = (&self.scheme.kit.c, self.message.id.0);
        let important = (self.gist.important == Some(true)).then(|| {
            icon(&icons::IMPORTANT_FILLED, MARK)
                .color(c.icon_muted)
                .label("Important")
                .key(format!("message-{id}-marked-important"))
        });
        let flagged = self.gist.flagged.then(|| {
            icon(&icons::FLAG_FILLED, MARK)
                .color(self.scheme.signal)
                .label("Flagged")
                .key(format!("message-{id}-flagged"))
        });
        important.into_iter().chain(flagged)
    }

    /// Who wrote, heavier while any of it is unread.
    fn sender(&self) -> El {
        let k = &self.scheme.kit;
        let (weight, _) = self.weight();
        self.marked(|marks| &marks.sender, &self.gist.sender).font(weight).color(k.c.text_base).truncate().min_w(0.0)
    }

    /// How many messages a conversation holds, as Gmail counts them after its people.
    fn count(&self) -> Option<El> {
        let k = &self.scheme.kit;
        (self.gist.count > 1).then(|| {
            text(self.gist.count.to_string())
                .key(format!("message-{}-count", self.message.id.0))
                .font(k.ty.small)
                .color(k.c.text_muted)
        })
    }

    /// The labels it wears as chips, then its subject.
    fn subject_line(&self) -> El {
        let (weight, ink) = self.weight();
        let subject = self.message.display_subject();
        self.gist
            .labels
            .iter()
            .take(MOST_CHIPS)
            .fold(row().gap(space::XS).center_y(), |line, label| line.child(chip(label.title(), self.scheme)))
            .child(self.marked(|marks| &marks.subject, subject).font(weight).color(ink).truncate().shrink().min_w(0.0))
    }

    /// A paperclip while it carries files, unless one stands by the file it names.
    fn files(&self) -> Option<El> {
        let c = &self.scheme.kit.c;
        (self.gist.files && self.file_found().is_none())
            .then(|| icon(&icons::PAPERCLIP, MARK).color(c.icon_muted).label("Has attachments"))
    }

    fn date(&self) -> El {
        let k = &self.scheme.kit;
        text(format::short_date(self.message.received, self.now)).font(k.ty.small).color(k.c.text_muted)
    }

    /// An unread row reads heavier and in full ink; a read one steps back.
    fn weight(&self) -> (TextStyle, Color) {
        let k = &self.scheme.kit;
        if self.gist.unread { (k.ty.ui_medium, k.c.text_base) } else { (k.ty.ui, k.c.text_muted) }
    }

    /// What the row is called to assistive technology: who wrote and what about, and in words all
    /// that its ring, its marks and its chips say to the eye.
    fn name(&self) -> String {
        let Gist { sender, count, unread, flagged, important, files, scheduled, labels } = self.gist;
        let mut name = if *unread { "Unread, ".to_owned() } else { String::new() };
        name.push_str(&format!("{sender}, {}", self.message.display_subject()));
        if *count > 1 {
            name.push_str(&format!(", {count} messages"));
        }
        match self.file_found() {
            Some(file) => name.push_str(&format!(", has {}", file.name)),
            None if *files => name.push_str(", has attachments"),
            None => {}
        }
        if *important == Some(true) {
            name.push_str(", important");
        }
        if *flagged {
            name.push_str(", flagged");
        }
        if scheduled.is_some() {
            name.push_str(", scheduled");
        }
        if !labels.is_empty() {
            let labels: Vec<&str> = labels.iter().map(|label| label.title()).collect();
            name.push_str(&format!(", labelled {}", labels.join(", ")));
        }
        name
    }

    /// `line` with the words a search found in it, of the part `words` names, in bold.
    fn marked(&self, words: fn(&Marks) -> &[Needle], line: &str) -> El {
        let marks = self.found.as_ref().map(|found| word_ranges(words(found.marks), line)).unwrap_or_default();
        widgets::marked_text(line.to_owned(), &marks)
    }
}

/// How wide the sender's column of a compact row is, where the row has room for it.
const SENDER_COLUMN: f32 = 20.0 * space::GRID;
/// The most of a compact row the sender's column takes, so a narrow list keeps room for subjects.
const SENDER_SHARE: f32 = 1.0 / 3.0;
/// The most of what a compact row says that the file a search found it by takes.
const FILE_SHARE: f32 = 0.5;
/// How large the glyphs at the end of a row's first line are: the paperclip and the marks.
const MARK: f32 = 12.0;

/// The row of `id`, called `name`, as it looks: its `lines` beside its sender's `face`, standing
/// out as `look` says.
fn frame<H: MessageListHost>(
    id: MessageId,
    name: String,
    look: Look,
    face: El,
    lines: El,
    density: Density,
    k: &Kit,
) -> El {
    let c = &k.c;
    let mut r = row()
        .w_full()
        .h(row_height(density))
        .px(space::SM + space::XS)
        .gap(space::SM + space::XS)
        .center_y()
        .radius(k.radius.sm)
        .continuous_corners()
        .role("option")
        .checked(look.chosen)
        .label(name)
        .child(face)
        .child(lines)
        .on_press(move |host: &mut H, tx: &mut Tx| host.choose(choice(host, id, tx.mods())))
        .on_secondary_press(move |host: &mut H, at: PointerPress, _: &mut Tx| host.open_menu(as_chosen(host, id), at));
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
        .radius(k.radius.xs)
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

/// What a press on `row` chooses, by the keys held with it: ⇧ runs to it, ⌘ (Ctrl off a Mac) adds
/// it or takes it out, both of what is chosen of it ([`as_chosen`]), and a plain press chooses it
/// on its own.
fn choice<H: MessageListHost>(host: &H, row: MessageId, mods: Mods) -> Choice {
    if mods.shift {
        Choice::ExtendTo(as_chosen(host, row))
    } else if mods.cmd {
        Choice::Toggle(as_chosen(host, row))
    } else {
        Choice::Choose(row)
    }
}

#[cfg(test)]
mod tests;
