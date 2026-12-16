//! The window's tabs and panes, over the app's state: what each pane is called, what it puts in
//! its bar and what it shows, each from the feature whose it is.

use ore_core::{MessageId, Scope, Selection};
use ore_feature_assistant as assistant;
use ore_feature_autopilot as autopilot;
use ore_feature_calendar as calendar;
use ore_feature_composer as composer;
use ore_feature_home as home;
use ore_feature_message_list as message_list;
use ore_feature_notes as notes;
use ore_feature_overview as overview;
use ore_feature_reader as reader;
use ore_feature_sidebar as sidebar;
use ore_feature_workspace::{Adds, Face, Pane, Place, Shows, Tab, TabId, Way, Workspace, WorkspaceHost};
use ore_ui::face::Face as Person;
use ore_ui::{Scheme, icons, space};
use rune::{El, Icon, Transition, el, icon, row};

use crate::App;
use crate::shell::keys;

/// The key of the room the calendar's bar has to spare between its two ends.
const CALENDAR_SPARE: &str = "calendar-spare";

impl WorkspaceHost for App {
    fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    fn workspace_mut(&mut self) -> &mut Workspace {
        &mut self.workspace
    }

    fn face(&self, shows: Shows, scheme: &Scheme) -> Face {
        let named =
            |title: &str, glyph| Face { title: title.to_owned(), mark: mark(glyph, scheme), detail: None, named: true };
        match shows {
            Shows::List => {
                let of = match message_list::searched(self).is_empty() {
                    true => self.scope_face(self.scope, scheme),
                    false => named("", &icons::SEARCH),
                };
                Face { title: message_list::title(self).to_owned(), detail: Some(message_list::count(self)), ..of }
            }
            // A conversation says its subject itself, larger, until that has scrolled out of sight.
            Shows::Page => {
                let named = self.selection.open().is_some_and(|open| self.reader.is_past_subject(open));
                Face { named, ..self.page_face(&self.selection, scheme) }
            }
            Shows::Chat => named("Chat", &icons::CHAT),
            Shows::Glance => named("At a Glance", &icons::GLANCE),
            Shows::Calendar => Face { named: false, ..named("Calendar", &icons::CALENDAR) },
            Shows::Autopilot => named("Autopilot", &icons::AUTOPILOT),
            Shows::Note(note) => named(&self.notes.title(note), &icons::NOTE),
            Shows::Draft(number) => {
                let title = self.dock.numbered(number).map_or("New Message", |id| self.dock.title(id));
                named(title, &icons::COMPOSE)
            }
        }
    }

    fn tab_face(&self, tab: &Tab, scheme: &Scheme) -> Face {
        let shown = tab.id == self.workspace.tab().id;
        let place = if shown { &self.place() } else { tab.left() };
        self.named_by(tab, place, scheme)
    }

    fn tools(&self, shows: Shows, scheme: &Scheme, layer: &mut Vec<El>) -> Option<El> {
        match shows {
            Shows::Page if self.selection.is_empty() => None,
            Shows::Page => {
                let hint = keys::ASSISTANT.hint(self.choices.single_keys);
                let ask = assistant::button(self, scheme, hint);
                Some(row().gap(space::XS).center_y().child(reader::actions(self, scheme)).children(ask))
            }
            Shows::Chat => Some(assistant::tools(self, scheme, layer)),
            Shows::Calendar => Some(self.calendar_tools(scheme, layer)),
            Shows::Note(note) => Some(notes::tools(self, note, scheme, layer)),
            Shows::List | Shows::Glance | Shows::Autopilot | Shows::Draft(_) => None,
        }
    }

    fn body(&self, shows: Shows, scheme: &Scheme, layer: &mut Vec<El>) -> El {
        let blank = || el().w_full().h_full();
        match shows {
            Shows::List => message_list::view(self, scheme),
            // A message opens at once, as fast as it was chosen; closed, home fades up in its place.
            Shows::Page => reader::view(self, scheme)
                .unwrap_or_else(|| home::view(self, scheme, layer).transition(Transition::opacity())),
            Shows::Chat => assistant::view(self, scheme, layer),
            Shows::Glance => overview::view(self, scheme),
            Shows::Calendar => calendar::view(self, scheme, layer),
            Shows::Draft(number) => {
                let composer = self.dock.numbered(number);
                composer.and_then(|id| composer::view(self, id, scheme, layer)).unwrap_or_else(blank)
            }
            Shows::Autopilot => autopilot::view(self, scheme),
            Shows::Note(note) => notes::view(self, note, scheme).unwrap_or_else(blank),
        }
    }

    fn closing_hint(&self, pane: &Pane) -> Option<String> {
        let closes = self.workspace.tab().focused().is_some_and(|used| used.id == pane.id);
        closes.then(|| keys::CLOSE.hint(self.choices.single_keys)).flatten()
    }

    fn new_tab(&mut self) {
        App::new_tab(self);
    }

    fn show_tab(&mut self, tab: TabId) {
        App::show_tab(self, tab);
    }

    fn close_tab(&mut self, tab: TabId) {
        App::close_tab(self, tab);
    }

    fn close_pane(&mut self, shows: Shows) {
        App::close_pane(self, shows);
    }

    fn minimize_pane(&mut self, shows: Shows) {
        if let Some(pane) = self.workspace.tab().pane_showing(shows) {
            self.workspace.minimize(pane);
        }
    }

    fn go(&mut self, way: Way) {
        App::go(self, way);
    }

    fn add(&mut self, what: Adds) {
        App::add(self, what);
    }
}

impl App {
    /// What `tab` is called, the person at `place` in its mail: the message open, else the
    /// mailbox in its list, else what its pane used last is.
    fn named_by(&self, tab: &Tab, place: &Place, scheme: &Scheme) -> Face {
        let has = |shows| tab.pane_showing(shows).is_some();
        let opens_mail = has(Shows::Page) && !place.selection.is_empty();
        if opens_mail {
            return self.page_face(&place.selection, scheme);
        }
        if has(Shows::List) || has(Shows::Glance) {
            return self.scope_face(place.scope, scheme);
        }
        match tab.focused() {
            Some(pane) if pane.shows != Shows::Page => self.face(pane.shows, scheme),
            _ => self.page_face(&Selection::None, scheme),
        }
    }

    fn scope_face(&self, scope: Scope, scheme: &Scheme) -> Face {
        let glyph = sidebar::scope_icon(&self.store, scope);
        Face { title: self.store.title(scope).to_owned(), mark: mark(glyph, scheme), detail: None, named: true }
    }

    /// What the page is called with `selection` chosen: the message open, by its sender's face.
    fn page_face(&self, selection: &Selection, scheme: &Scheme) -> Face {
        let home = || Face { title: "Home".to_owned(), mark: mark(&icons::HOME, scheme), detail: None, named: true };
        match selection {
            Selection::None | Selection::Closed(_) => home(),
            Selection::One(open) => self.message_face(*open, scheme).unwrap_or_else(home),
            Selection::Several(_) => {
                let title = format!("{} selected", selection.messages().count());
                Face { title, mark: mark(&icons::MESSAGE_LIST, scheme), detail: None, named: true }
            }
        }
    }

    fn message_face(&self, message: MessageId, scheme: &Scheme) -> Option<Face> {
        let message = self.store.message(message)?;
        let from = &message.from;
        let face = Person::new(&from.initials())
            .tint(scheme.tint_of(&from.email))
            .logo(self.logo(&from.email))
            .size(space::MD)
            .build(scheme);
        Some(Face { title: message.display_subject().to_owned(), mark: face, detail: None, named: true })
    }

    /// What the calendar puts in the bar over it: the buttons that refresh the calendars and add an
    /// event in a sentence, its field hanging in `layer`, the page it shows, which opens Go to
    /// Date…'s month in `layer`, then the way to the pages around it and the views.
    fn calendar_tools(&self, scheme: &Scheme, layer: &mut Vec<El>) -> El {
        // None to spare before its first layout.
        let spare = rune::memo::layout_with(CALENDAR_SPARE, |rect| rect[2]).unwrap_or(0.0);
        row()
            .w_full()
            .min_w(0.0)
            .gap(space::SM)
            .center_y()
            .child(calendar::heading(self, scheme, layer))
            .child(calendar::new_event_button(self, scheme, layer))
            .child(el().key(CALENDAR_SPARE).grow(1.0).min_w(0.0).a11y_hidden())
            .child(calendar::navigation(self, scheme, spare, layer))
    }
}

/// `glyph` as the window's bars show what something is.
fn mark(glyph: &'static Icon, scheme: &Scheme) -> El {
    icon(glyph, space::MD).color(scheme.kit.c.icon_muted).a11y_hidden()
}
