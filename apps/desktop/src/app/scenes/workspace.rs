//! The scenes of the window's own pages and panes: home and what is asked there, notes, the
//! autopilot, and several of them side by side.

use ore_core::fixture;
use ore_feature_autopilot as autopilot;
use ore_feature_home as home;
use ore_feature_message_list as message_list;
use ore_feature_notes as notes;
use ore_feature_workspace::{Adds, Shows};

use super::super::App;
use super::super::recents::Recents;
use super::assistant::claude;
use super::scene_reading;

/// A new tab beside the one the person reads in: home, the keyboard in its field.
pub(super) fn home(s: &mut App) {
    claude(s);
    scene_reading(s, fixture::WORK_INBOX);
    s.new_tab();
}

/// Home once several conversations were read, of which some have more to read since.
pub(super) fn recents(s: &mut App) {
    claude(s);
    let read = message_list::rows(s).iter().map(|message| message.0).collect();
    s.recents = Recents::kept(read);
    s.new_tab();
}

/// …something typed in it, and what that could mean.
pub(super) fn typed(s: &mut App) {
    home(s);
    home::type_in(s, "design");
}

/// …and the conversation open in the other tab added to the question.
pub(super) fn attached(s: &mut App) {
    claude(s);
    scene_reading(s, fixture::WORK_INBOX);
    let open = s.selection.open();
    s.new_tab();
    if let Some(open) = open {
        home::attach(s, open);
    }
}

/// Home with no assistant: it searches, and begins what needs none.
pub(super) fn without_assistant(s: &mut App) {
    s.new_tab();
}

/// A note beside the conversation it is about.
pub(super) fn note(s: &mut App) {
    claude(s);
    scene_reading(s, fixture::WORK_INBOX);
    s.workspace.close(Shows::List);
    blank_note(s);
    if let Some(note) = noted(s) {
        let says = "Reader, round two\n\nSpacing is on the grid now. Ask Ploy about the empty state on a narrow \
                    window.\n\n- Archive moves to the toolbar\n- Composer starts tomorrow, due 12 Dec";
        notes::write(s, note, says, 0.0);
    }
}

/// A note just begun, beside the list.
pub(super) fn blank_note(s: &mut App) {
    s.add(Adds::Note);
}

/// The note the person is in.
fn noted(s: &App) -> Option<ore_core::NoteId> {
    match s.workspace.tab().focused()?.shows {
        Shows::Note(note) => Some(note),
        _ => None,
    }
}

/// The autopilot beside the list, asked nothing yet.
pub(super) fn autopilot(s: &mut App) {
    claude(s);
    s.workspace.close(Shows::Page);
    s.add(Adds::Pane(Shows::Autopilot));
}

/// …what it suggests for the inbox.
pub(super) fn suggested(s: &mut App) {
    autopilot(s);
    autopilot::begin(s, "Tidy my inbox.");
}

/// Everything at once: the list, the conversation, the chat about it and a note, on a wide screen.
pub(super) fn side_by_side(s: &mut App) {
    claude(s);
    scene_reading(s, fixture::WORK_INBOX);
    s.add(Adds::Pane(Shows::Chat));
    s.add(Adds::Note);
}
