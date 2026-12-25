//! The keys of the composer in front, while the keyboard is anywhere in it, before its fields see
//! them: ⌘Return (as in Gmail) or ⇧⌘D (as in Apple Mail) sends, ⇧⌘A attaches files, ⇧⌘⌫ discards the
//! draft, ⌘J opens or closes the writing assistant, whose own field takes the key that sends, and ⌥⌘1 to
//! ⌥⌘4 go to To, Cc, Bcc and Subject. In the message, Gmail's formatting keys format it ([`Format`]): ⌘B, ⌘I and ⌘U,
//! ⇧⌘X strikethrough, ⇧⌘7 and ⇧⌘8 numbered and bulleted lists, ⌘[ and ⌘] indent less and more,
//! ⇧⌘9 quote, ⌘\ remove formatting, and ⌘K a link; elsewhere they are the field's. ⌘Z gives back a
//! file taken off, when that was done last, and ⇧⌘Z takes it off again. Its fields keep every other
//! key, ⌘⌫ deleting to the start of the line among them. The menu bar offers the same [`Command`]s,
//! on the composer in front wherever the keyboard is ([`offers`], [`run`]).

use ore_ui::keys::{Binding, Keymap, Keys, Offer, Press, Reads, Shortcut};
use rune::{Chord, ChordKey, ChordMod, Key, KeyEvent, Mods, TextEdit, Tx};

use crate::dock::{ComposerId, Dock, Seat};
use crate::formatting::{self, Format};
use crate::leaving::{ask_to_discard, discard, send};
use crate::writing::Field;
use crate::{ComposerHost, files};
use crate::{assist, link};

/// Send, as Gmail has it, ⌘Return (Ctrl+Enter off a Mac), or as Apple Mail does.
pub(crate) const SEND: Binding<Command> = Binding::new(
    "writing.send",
    Command::Send,
    Keys::chords(&[Chord::new(ChordKey::Enter).with(ChordMod::Primary), command_shift(ChordKey::Char('d'))]),
);
pub(crate) const ATTACH: Binding<Command> =
    Binding::new("writing.attach", Command::Attach, Keys::chords(&[command_shift(ChordKey::Char('a'))]));
pub(crate) const DISCARD: Binding<Command> =
    Binding::new("writing.discard", Command::Discard, Keys::chords(&[command_shift(ChordKey::Backspace)]));
/// ⌘J: the writing assistant, the window's key for the assistant beside the mail.
pub const ASSIST: Binding<Command> = Binding::new("writing.assist", Command::Assist, Keys::chords(&[command('j')]));

/// Taking back, as every editor has it: its fields' own, but for a file taken off last.
const UNDO: Keys = Keys::chords(&[command('z')]);
const REDO: Keys = Keys::chords(&[command_shift(ChordKey::Char('z'))]);

/// What the composer's keys do, and the keys, in the order Settings lists them.
const KEYS: [Binding<Command>; 19] = [
    SEND,
    ATTACH,
    DISCARD,
    ASSIST,
    Binding::new("writing.go-to-to", Command::GoTo(Field::To), Keys::chords(&[command_option('1')])),
    Binding::new("writing.go-to-cc", Command::GoTo(Field::Cc), Keys::chords(&[command_option('2')])),
    Binding::new("writing.go-to-bcc", Command::GoTo(Field::Bcc), Keys::chords(&[command_option('3')])),
    Binding::new("writing.go-to-subject", Command::GoTo(Field::Subject), Keys::chords(&[command_option('4')])),
    Binding::new("writing.bold", Command::Format(Format::Bold), Keys::chords(&[command('b')])),
    Binding::new("writing.italic", Command::Format(Format::Italic), Keys::chords(&[command('i')])),
    Binding::new("writing.underline", Command::Format(Format::Underline), Keys::chords(&[command('u')])),
    Binding::new(
        "writing.strikethrough",
        Command::Format(Format::Strike),
        Keys::chords(&[command_shift(ChordKey::Char('x'))]),
    ),
    Binding::new(
        "writing.numbered-list",
        Command::Format(Format::Numbered),
        Keys::chords(&[command_shift(ChordKey::Char('7'))]),
    ),
    Binding::new(
        "writing.bulleted-list",
        Command::Format(Format::Bulleted),
        Keys::chords(&[command_shift(ChordKey::Char('8'))]),
    ),
    Binding::new("writing.indent-less", Command::Format(Format::IndentLess), Keys::chords(&[command('[')])),
    Binding::new("writing.indent-more", Command::Format(Format::IndentMore), Keys::chords(&[command(']')])),
    Binding::new("writing.quote", Command::Format(Format::Quote), Keys::chords(&[command_shift(ChordKey::Char('9'))])),
    Binding::new("writing.remove-formatting", Command::Format(Format::Clear), Keys::chords(&[command('\\')])),
    Binding::new("writing.link", Command::Link, Keys::chords(&[command('k')])),
];

/// What the person does with the composer they are writing in, from a key or the menu bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Send,
    /// Asks which files to attach.
    Attach,
    /// Throws the draft away, asking first when there is anything in it to lose.
    Discard,
    /// Opens the writing assistant, or closes it; sends the person to Settings while it isn't set
    /// up.
    Assist,
    /// Gives the keyboard to a field, showing Bcc first if need be.
    GoTo(Field),
    /// Formats the message where the keyboard is in it, or what is typed next.
    Format(Format),
    /// Asks where a link in the message goes.
    Link,
}

impl Command {
    /// What it does, as a list of shortcuts names it.
    fn title(self) -> &'static str {
        match self {
            Self::Send => "Send",
            Self::Attach => "Attach Files…",
            Self::Discard => "Discard Draft",
            Self::Assist => "Write with AI…",
            Self::GoTo(Field::To) => "Go to To",
            Self::GoTo(Field::Cc) => "Go to Cc",
            Self::GoTo(Field::Bcc) => "Go to Bcc",
            Self::GoTo(Field::Subject) => "Go to Subject",
            Self::GoTo(Field::Body) => "Go to Message",
            Self::Format(format) => format.title(),
            Self::Link => "Insert Link…",
        }
    }
}

/// The composer's keys as `keymap` has them, as Settings lists them.
pub(crate) fn shortcuts(keymap: &Keymap) -> Vec<Shortcut> {
    KEYS.iter().map(|binding| keymap.shortcut(binding, binding.command.title(), Reads::Writing)).collect()
}

/// Whether the keyboard is in a composer that is open: in one of its fields, or on a button of it, where
/// Tab takes it. What the person types there is meant for their message, so it acts on none of
/// the mail behind it.
pub fn holds_keyboard(dock: &Dock, tx: &Tx) -> bool {
    dock.composers().iter().any(|composer| match composer.seat {
        Seat::Corner => dock.expanded() == Some(composer.id) && tx.focus_within(&composer.id.key("panel")),
        Seat::Inline => tx.focus_within(&composer.id.key("inline")),
    })
}

/// Keeps the keyboard in composer `id`, whose frame is keyed `frame`, where a key would take it out:
/// Tab and ⇧Tab go from one of its fields and buttons to the next and stop at the last and the first,
/// and Escape leaves the field as it is. Past them is the mail behind it, where the words the
/// person types on with would be the window's keys: archiving it, throwing it away. An answer under its
/// conversation goes by Escape instead while it holds nothing of the person's, which leaves the
/// keyboard to the conversation. The people a field suggests take these keys first, and in a list of
/// the message Tab moves the item in. True for a key that goes no further.
pub(crate) fn stay<H: ComposerHost>(host: &mut H, id: ComposerId, frame: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let shift = ev.mods.shift;
    if ev.mods != (Mods { shift, ..Mods::default() }) {
        return false;
    }
    let Some(composer) = host.dock().composer(id) else { return false };
    let writing = composer.writing();
    let suggests = writing.is_some_and(|writing| writing.suggesting.is_some());
    let indents = writing.is_some_and(|writing| indents(writing.edit(Field::Body), shift));
    match ev.key {
        Key::Tab if indents || (suggests && !shift) => return false,
        Key::Tab if shift => tx.focus_previous_in(id.key(frame), true),
        Key::Tab => tx.focus_next_in(id.key(frame), true),
        Key::Escape if shift || suggests => return false,
        Key::Escape if composer.seat == Seat::Inline && !composer.holds_theirs() => discard(host, id),
        Key::Escape => {}
        _ => return false,
    }
    true
}

/// Whether Tab moves the item of a list the keyboard is in, in `body`, a level in, or ⇧Tab one out.
fn indents(body: &TextEdit, out: bool) -> bool {
    body.focused && if out { body.can_outdent_list() } else { body.selection_in_list() }
}

/// The commands the menu bar offers, with whether each would do anything now: Send, Attach Files…,
/// Discard Draft and Write with AI…, then going to each field, named as its label names it. All act
/// on the composer in front, once it is written in: none is while none is in front, or
/// the one in front is still getting ready. Send is there all the same, to say why the message can't go
/// yet ([`NotYet`](crate::ready::NotYet)); Write with AI… waits for the person to choose a provider.
pub fn offers<H: ComposerHost>(host: &H) -> Vec<Offer<Command>> {
    let front = host.dock().front();
    let writing = front.and_then(|id| host.dock().writing(id));
    let keymap = host.keyboard().keymap;
    KEYS.iter()
        .map(|binding| {
            let command = binding.command;
            let (title, enabled) = match command {
                Command::Send => (command.title(), front.is_some()),
                Command::Assist => {
                    (command.title(), writing.is_some() && host.assistant().offer() != ore_ai::Offer::Off)
                }
                Command::GoTo(field) => (field.name(), writing.is_some()),
                _ => (command.title(), writing.is_some()),
            };
            Offer { command, title, keys: keymap.keys(binding), enabled }
        })
        .collect()
}

/// Runs `command` on the composer in front, from the menu bar. False when none is.
pub fn run<H: ComposerHost>(host: &mut H, command: Command, tx: &mut Tx) -> bool {
    let Some(id) = host.dock().front() else { return false };
    run_on(host, id, command, tx);
    true
}

/// Runs what `ev` asks of composer `id`. True when the key is one of its own, even held down: it
/// acts once, and the field the keyboard is in never sees the key. The key that sends, pressed as the
/// person tells the assistant what to write, has it write that. A composer yet to start takes that key
/// alone, to say so.
pub(crate) fn on_key<H: ComposerHost>(host: &mut H, id: ComposerId, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let press = Press::new(ev, None);
    if UNDO.matches(press, tx) {
        return files::undo_removal(host, id, tx.clock());
    }
    if REDO.matches(press, tx) {
        return files::redo_removal(host, id, tx.clock());
    }
    let Some(command) = host.keyboard().keymap.find(&KEYS, press, tx) else { return false };
    let writing = host.dock().writing(id);
    let takes = match command {
        Command::Send => true,
        Command::Format(_) | Command::Link => writing.is_some_and(|writing| writing.edit(Field::Body).focused),
        _ => writing.is_some(),
    };
    let tells_assistant = command == Command::Send && writing.is_some_and(|writing| writing.assist.is_told());
    if takes && !tx.key_repeat() {
        if tells_assistant { assist::write(host, id) } else { run_on(host, id, command, tx) }
    }
    takes
}

fn run_on<H: ComposerHost>(host: &mut H, id: ComposerId, command: Command, tx: &mut Tx) {
    match command {
        Command::Send => send(host, id),
        Command::Attach => files::choose::<H>(id, tx),
        Command::Discard => ask_to_discard(host, id),
        Command::Assist => assist::toggle(host, id),
        Command::GoTo(field) => {
            // Only the corner shows the subject: an answer under its conversation goes there.
            if field == Field::Subject {
                host.dock_mut().pop_out(id);
            }
            if let Some(writing) = host.dock_mut().writing_mut(id) {
                writing.focus(field);
            }
        }
        Command::Format(format) => formatting::apply(host, id, format, tx.clock()),
        Command::Link => link::ask_for(host, id),
    }
}

/// ⌘ and `key` on a Mac, Ctrl and `key` elsewhere.
const fn command(key: char) -> Chord {
    Chord::new(ChordKey::Char(key)).with(ChordMod::Primary)
}

/// ⇧⌘ and `key` on a Mac, Ctrl+Shift and `key` elsewhere.
const fn command_shift(key: ChordKey) -> Chord {
    Chord::new(key).with(ChordMod::Primary).with(ChordMod::Shift)
}

/// ⌥⌘ and `key` on a Mac, Ctrl+Alt and `key` elsewhere.
const fn command_option(key: char) -> Chord {
    Chord::new(ChordKey::Char(key)).with(ChordMod::Primary).with(ChordMod::Alt)
}

#[cfg(test)]
mod tests;
