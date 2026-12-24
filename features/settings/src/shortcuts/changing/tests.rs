use ore_ui::keys::{Binding, Keymap};

use super::*;

const ARCHIVE: Binding<Reads> =
    Binding::new("archive", Reads::Mail, Keys::single('e').or(&[command('e').with(ChordMod::Alt)]));
const REPLY: Binding<Reads> = Binding::new("reply", Reads::Mail, Keys::single('r'));
const GO: Binding<Reads> = Binding::new("go", Reads::Mail, Keys::then('g', 'i'));
const UNDO: Binding<Reads> = Binding::new("undo", Reads::Window, Keys::chords(&[command('z')]));
const REFRESH: Binding<Reads> = Binding::new("refresh", Reads::Calendar, Keys::chords(&[command('r')]));
const COPY: Binding<Reads> = Binding::new("copy", Reads::Calendar, Keys::chords(&[command('c')]));
const BOLD: Binding<Reads> = Binding::new("bold", Reads::Writing, Keys::chords(&[command('b')]));

/// The page, with the keys the person has.
struct Page {
    keymap: Keymap,
    single_keys: bool,
    changing: Changing,
}

impl Page {
    fn new() -> Self {
        Self { keymap: Keymap::default(), single_keys: true, changing: Changing::Idle }
    }

    fn step(&mut self, event: Event) {
        let shortcuts = [ARCHIVE, REPLY, GO, UNDO, REFRESH, COPY, BOLD]
            .map(|binding| self.keymap.shortcut(&binding, binding.name, binding.command))
            .to_vec();
        for change in self.changing.step(event, &Board { shortcuts, single_keys: self.single_keys }) {
            self.keymap.change(change);
        }
    }

    /// Presses the line of `name`, then types `keys` for it.
    fn give(&mut self, name: &'static str, keys: &[Typed]) {
        self.step(Event::Record(name));
        for &typed in keys {
            self.step(Event::Typed(typed));
        }
    }

    fn heard(&self) -> Option<Heard> {
        match self.changing {
            Changing::Recording { heard, .. } => Some(heard),
            _ => None,
        }
    }

    fn asks_about(&self) -> &[&'static str] {
        match &self.changing {
            Changing::Asking(taking) => &taking.from,
            _ => &[],
        }
    }
}

/// `key` typed on its own.
fn key(key: char) -> Typed {
    Typed { single: Some(key), chord: Some(Chord::new(ChordKey::Char(key))), bare: true }
}

/// The keys of `chord` pressed together.
fn held(chord: Chord) -> Typed {
    Typed { single: None, chord: Some(chord), bare: false }
}

/// A key that types nothing, pressed on its own.
fn alone(key: ChordKey) -> Typed {
    Typed { single: None, chord: Some(Chord::new(key)), bare: true }
}

#[test]
fn a_key_on_its_own_takes_the_place_of_the_single_key_and_a_chord_that_of_the_chords() {
    let mut page = Page::new();
    page.give("archive", &[key('y')]);
    assert_eq!(page.changing, Changing::Idle, "nothing else had it");
    assert_eq!(page.keymap.keys(&ARCHIVE), Keys { single: Some('y'), ..ARCHIVE.keys });
    page.give("archive", &[held(command('k'))]);
    assert_eq!(page.keymap.keys(&ARCHIVE), Keys::single('y').or(&[command('k')]));
}

#[test]
fn a_lead_waits_for_the_key_after_it() {
    let mut page = Page::new();
    page.give("archive", &[key('g')]);
    assert_eq!(page.heard(), Some(Heard::Lead('g')));
    page.step(Event::Typed(key('e')));
    let archive = page.keymap.keys(&ARCHIVE);
    assert_eq!((archive.lead, archive.single), (Some('g'), Some('e')));

    // The calendar reads one key at a time, so there g is g.
    page.give("refresh", &[key('g')]);
    assert_eq!(page.keymap.keys(&REFRESH).single, Some('g'));
    // For what works in both, it would keep g then i and g then e from ever being typed.
    page.give("undo", &[key('g')]);
    assert_eq!(page.asks_about(), ["archive", "go", "refresh"]);
}

#[test]
fn keys_another_shortcut_has_go_to_the_new_one_only_when_the_person_agrees() {
    let mut page = Page::new();
    page.give("archive", &[key('r')]);
    assert_eq!(page.asks_about(), ["reply"]);
    page.step(Event::Cancel);
    assert_eq!((&page.changing, &page.keymap), (&Changing::Idle, &Keymap::default()));

    page.give("archive", &[key('r')]);
    page.step(Event::Agree);
    assert_eq!(page.keymap.keys(&ARCHIVE).single, Some('r'));
    assert!(page.keymap.keys(&REPLY).is_none());
}

#[test]
fn the_mail_and_the_calendar_may_have_the_same_keys() {
    let mut page = Page::new();
    page.give("archive", &[held(command('r'))]);
    assert_eq!(page.changing, Changing::Idle);
    assert!(page.keymap.keys(&ARCHIVE).shares(&page.keymap.keys(&REFRESH)));
}

#[test]
fn given_back_the_keys_it_comes_with_a_shortcut_asks_for_those_others_took() {
    let mut page = Page::new();
    page.give("archive", &[key('r')]);
    page.step(Event::Agree);
    page.give("reply", &[]);
    page.step(Event::Restore);
    assert_eq!(page.asks_about(), ["archive"]);
    let Changing::Asking(taking) = &page.changing else { unreachable!() };
    assert_eq!((taking.restoring, taking.keys), (true, Keys::single('r')), "only what they lose is named");
    page.step(Event::Agree);
    assert_eq!(page.keymap.keys(&REPLY), REPLY.keys);
    assert_eq!(page.keymap.keys(&ARCHIVE), Keys { single: None, ..ARCHIVE.keys }, "it keeps its chord");
}

#[test]
fn a_shortcut_can_be_left_with_no_keys_and_given_some_again() {
    let mut page = Page::new();
    page.give("archive", &[]);
    page.step(Event::Remove);
    assert!(page.keymap.keys(&ARCHIVE).is_none());
    page.give("archive", &[]);
    page.step(Event::Restore);
    assert_eq!(page.keymap, Keymap::default());
}

#[test]
fn every_shortcut_goes_back_to_its_own_keys_at_once() {
    let mut page = Page::new();
    page.give("archive", &[key('r')]);
    page.step(Event::Agree);
    page.give("bold", &[held(command('k'))]);
    page.step(Event::RestoreAll);
    assert_ne!(page.keymap, Keymap::default(), "asked first");
    page.step(Event::Agree);
    assert_eq!((&page.changing, &page.keymap), (&Changing::Idle, &Keymap::default()));
}

#[test]
fn keys_a_shortcut_cant_have_are_refused_and_it_waits_for_others() {
    let mut page = Page::new();
    let refused = |page: &mut Page, name, typed| {
        page.give(name, &[typed]);
        match page.heard() {
            Some(Heard::Refused(why)) => why,
            heard => panic!("{name} heard {heard:?}"),
        }
    };
    assert_eq!(refused(&mut page, "archive", key(' ')), Refusal::Presses);
    assert_eq!(refused(&mut page, "archive", held(command('c'))), Refusal::Kept(command('c')));
    assert_eq!(refused(&mut page, "bold", key('b')), Refusal::Types);
    assert_eq!(refused(&mut page, "bold", alone(ChordKey::Enter)), Refusal::Types);
    page.single_keys = false;
    assert_eq!(refused(&mut page, "archive", key('y')), Refusal::SingleKeysOff);
    assert_eq!(page.keymap, Keymap::default());

    page.step(Event::Typed(held(command('k'))));
    assert_eq!(page.keymap.keys(&ARCHIVE), Keys::single('e').or(&[command('k')]), "the next keys are its");
}

#[test]
fn a_shortcut_may_have_back_a_key_kept_for_text_that_it_came_with() {
    let mut page = Page::new();
    page.give("copy", &[held(command('k'))]);
    page.give("copy", &[held(command('c'))]);
    assert_eq!(page.keymap, Keymap::default());
}

#[test]
fn the_keys_it_has_already_change_nothing() {
    let mut page = Page::new();
    page.give("archive", &[key('e')]);
    assert_eq!((&page.changing, &page.keymap), (&Changing::Idle, &Keymap::default()));
}

#[test]
fn a_press_that_is_no_key_leaves_it_waiting() {
    let mut page = Page::new();
    page.give("archive", &[key('g'), Typed { single: None, chord: None, bare: true }]);
    assert_eq!(page.heard(), Some(Heard::Lead('g')));
}
