//! Small pieces every feature draws the same way.

use std::ops::Range;

use rune::{
    Align, AnimExt, Color, El, Icon, IntoPressHandler, Shadow, Span, TextEdit, TextStyle, Transition, Tx, col, el,
    icon, rich, row, text,
};
use rune_kit::{
    Button, ButtonMetrics, ButtonVariant, ControlSize, Dialog, DialogMetrics, IconButton, IconButtonMetrics,
    IconButtonVariant, Kit, Loader, SegmentedMetrics, TextArea,
};

use crate::{Scheme, icons, space};

/// The widest an empty state's words run before they wrap: a comfortable line to read.
const EMPTY_STATE_MEASURE: f32 = 52.0 * space::GRID;
/// How many letters of a word surely fit a line of a dialog's title, the narrowest dialog's too.
const LONG_WORD: usize = 24;
/// A place a line may end, zero wide.
const BREAK: char = '\u{200b}';

/// `text` the person can drag across to select and copy, its selection in the kit's colour, as
/// the kit's fields show theirs: on the page `k` draws, light or dark. Rune's own highlight is
/// white, which a light page doesn't show.
#[expect(clippy::disallowed_methods, reason = "the one place text is made selectable")]
pub fn selectable(k: &Kit, text: El) -> El {
    text.selectable(true).selection_color(k.selection())
}

/// A field for writing `edit` in, over as many lines as it takes: Return starts a new one, as in
/// every mail client and document. Rune's own field is a chat's, where Return sends.
#[expect(clippy::disallowed_methods, reason = "the one place a field to write in is made")]
pub fn writing_area(edit: &TextEdit) -> TextArea {
    TextArea::new(edit).return_inserts_newline(true)
}

/// What an empty pane says: a title and a line or two on why it is empty or what to do next,
/// centred, wrapping at a width that reads easily however wide the pane.
pub fn empty_state(k: &Kit, title: &str, detail: &str) -> El {
    col()
        .w_full()
        .h_full()
        .center()
        .gap(space::XS)
        .padding(space::LG)
        .child(text(title.to_owned()).font(k.ty.body_medium).color(k.c.text_base).align(Align::Center))
        .child(
            text(detail.to_owned())
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap()
                .align(Align::Center)
                .max_w(EMPTY_STATE_MEASURE),
        )
}

/// An [`empty_state`] with what the person can do about it: `actions`, a row of buttons, under
/// the words.
pub fn empty_state_with_actions(k: &Kit, title: &str, detail: &str, actions: El) -> El {
    empty_state(k, title, detail).child(actions.mt(space::MD))
}

/// `content` with the byte ranges `marks` in bold, which reads on any fill, a selected row's
/// included: the words a search found, say.
pub fn marked_text(content: String, marks: &[Range<usize>]) -> El {
    text(content).spans(marks.iter().map(|mark| Span::new(mark.start, mark.end).bold()).collect::<Vec<_>>())
}

/// The unread marker beside a row: a dot in the signal colour.
pub fn unread_dot(signal: Color) -> El {
    el().size(space::SM, space::SM).radius(space::XS).fill(signal)
}

/// How wide and tall an [`avatar`] is: the two lines of a name and what follows it.
pub const AVATAR: f32 = 4.0 * space::GRID;

/// A person shown by their `initials` on a quiet disc, where who they are is not mail's to
/// colour: one of the person's own accounts, a guest. It stands beside their name, which says who
/// they are to assistive technology, so the disc says nothing itself. Who wrote a message shows
/// as a [`crate::face::Face`].
pub fn avatar(k: &Kit, initials: &str) -> El {
    el().size(AVATAR, AVATAR)
        .radius(AVATAR / 2.0)
        .fill(k.c.layer_02)
        .center()
        .a11y_hidden()
        .child(text(initials.to_owned()).font(k.ty.small_medium).color(k.c.text_muted))
}

/// How round the corners of a [`glyph_tile`] and a [`file_tile`] are, for their side: 16 on the
/// welcome's 72.
const TILE_ROUNDING: f32 = 2.0 / 9.0;

/// `glyph` in the accent colour, `mark` points across, on a quiet tile `side` points square: what
/// a welcome or a sheet is about, at a glance. Words beside it say so to assistive technology,
/// so the tile says nothing itself.
pub fn glyph_tile(k: &Kit, glyph: &'static Icon, side: f32, mark: f32) -> El {
    quiet_tile(k, side).child(icon(glyph, mark).color(k.c.icon_accent))
}

/// `letters`, three at most, where a [`glyph_tile`] has its glyph: what stands for something known by
/// its name.
pub fn letter_tile(k: &Kit, letters: &str, side: f32) -> El {
    let size = if letters.chars().count() > 2 { LETTERS } else { FEW_LETTERS };
    let letters = text(letters.to_owned()).font(TextStyle::new(side * size, LETTERS_WEIGHT));
    quiet_tile(k, side).child(letters.color(k.c.icon_accent))
}

fn quiet_tile(k: &Kit, side: f32) -> El {
    el().size(side, side).radius(side * TILE_ROUNDING).fill(k.c.layer_02).center().a11y_hidden()
}

/// The longest extension a [`file_tile`] spells out: a longer one, or none, shows the glyph of a
/// file.
const SPELLED: usize = 4;
/// How large a tile's letters are, for its side: four wide ones, as of "DOCX", stand within it.
const LETTERS: f32 = 0.28;
/// How large one or two are, which have it to themselves.
const FEW_LETTERS: f32 = 0.42;
/// How heavy they are: as a face's initials, which stand on the same colours.
const LETTERS_WEIGHT: f32 = 600.0;

/// A file by its kind, `side` points square: its `extension` spelled out on the colour that stands
/// for it, so files of one kind are known at a glance, or the glyph of a file where it has none
/// worth spelling. The file's name beside it says so to assistive technology.
pub fn file_tile(scheme: &Scheme, extension: Option<&str>, side: f32) -> El {
    let k = &scheme.kit;
    let tile = el().size(side, side).radius(side * TILE_ROUNDING).continuous_corners().center().a11y_hidden();
    match extension.filter(|extension| extension.chars().count() <= SPELLED) {
        Some(extension) => {
            let tint = scheme.tint_of_kind(extension);
            let letters = TextStyle::new(side * LETTERS, LETTERS_WEIGHT);
            tile.fill(tint.fill).child(text(extension.to_uppercase()).font(letters).color(tint.ink))
        }
        None => tile.fill(k.c.layer_02).child(icon(&icons::FILE, side / 2.0).color(k.c.icon_muted)),
    }
}

/// How tall a [`chip`] is: a line of small words and its padding, on the 8 pt grid.
pub const CHIP: f32 = 3.0 * space::GRID;

/// A few words on a quiet badge, `glyph` before them where one helps: something true of what it
/// stands on, as how many messages a conversation has, or that it came with files. It says, and
/// takes no press.
pub fn chip(k: &Kit, glyph: Option<&'static Icon>, says: impl Into<String>) -> El {
    row()
        .h(CHIP)
        .px(space::SM)
        .gap(space::XS)
        .center_y()
        .radius(k.radius.xs)
        .continuous_corners()
        .fill(k.c.layer_02)
        .children(glyph.map(|glyph| icon(glyph, CHIP / 2.0).color(k.c.icon_muted)))
        .child(text(says.into()).font(k.ty.small_medium).color(k.c.text_muted))
}

/// Three dots on a quiet pill where something was left out, keyed `key`: pressed, it shows what
/// was left out in its place and hides it again, as Gmail's "Show trimmed content" does. `shown`
/// says whether it shows now: the pill then holds its pressed fill and reads to assistive
/// technology as expanded. `name` names what it shows, as "Trimmed Content": the pill is "Show
/// {name}" or "Hide {name}", to assistive technology and in its tooltip.
pub fn ellipsis_toggle<S: 'static>(
    k: &Kit,
    key: impl rune::IntoMemoKey,
    name: &str,
    shown: bool,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    let size = ControlSize::Mini;
    let radius = k.metrics.button.unwrap_or_else(|| ButtonMetrics::kit(k)).get(size).radius;
    let button = Button::new(format!("{} {name}", if shown { "Hide" } else { "Show" }))
        .variant(ButtonVariant::GhostMuted)
        .control_size(size)
        .label_with(|_, ink| icon(&icons::ELLIPSIS, ELLIPSIS).color(ink))
        .expanded(shown)
        .on_press(on_press)
        .build(k)
        .key(key);
    // The button's own washes on hover and press, and its held fill while shown, fall on the
    // quiet fill under it: a pill at rest.
    el().radius(radius).fill(k.c.layer_02).child(button)
}

/// How large the dots of an [`ellipsis_toggle`] are drawn: at an icon's size.
const ELLIPSIS: f32 = space::MD;

/// Seconds a check of an account's server runs before a loader says so: the checks Ore makes
/// every few minutes mostly end sooner, and so never flash one.
pub const CHECK_SHOWS_AFTER: f32 = 1.0;

/// Seconds what the person asked for goes on before a loader says so: what is on this computer
/// comes sooner, what a server has to give mostly later.
pub const WORK_SHOWS_AFTER: f32 = 0.5;

/// `resting`, and `working` over it while some work has gone on for `after` seconds: the one
/// leaves as the other comes, not before, and work that ends sooner shows nothing at all.
/// `working` is none while nothing goes on. The two are keyed apart, and the caller sizes the slot,
/// in which neither takes room of its own.
pub fn work_slot(resting: El, working: Option<El>, after: f32) -> El {
    let fade = Transition::opacity();
    match working {
        Some(working) => el()
            .child(working.absolute(0.0, 0.0).transition(fade).enter_delay(after))
            .child_exit_motion(fade.springs.exit.delay(after)),
        None => el().child(resting.absolute(0.0, 0.0).transition(fade)),
    }
}

/// `glyph` as large as a button of `size` draws it, and a loader in its place while `working` has
/// gone on for `after` seconds ([`work_slot`]): what goes in a button that stays the one button, and
/// keeps the keys, while its work goes on.
pub fn working_glyph(k: &Kit, glyph: &'static Icon, size: ControlSize, working: bool, after: f32) -> El {
    let side = k.metrics.icon_button.unwrap_or_else(|| IconButtonMetrics::kit(k)).get(size).icon;
    let ink = k.c.icon_muted;
    let loader = working.then(|| Loader::new().size(side).color(ink).build(k).key("loader"));
    work_slot(icon(glyph, side).color(ink).key("glyph"), loader, after).size(side, side)
}

/// A quiet button of `glyph` alone, which `says` what it does in its tooltip and to assistive
/// technology. Name it with `IconButton::label` where the tooltip alone doesn't: where it explains
/// rather than names, or where others on the page say the same.
pub fn quiet_button(glyph: &'static Icon, says: impl Into<String>) -> IconButton {
    IconButton::new(glyph).variant(IconButtonVariant::GhostMuted).help(says)
}

/// A [`quiet_button`] with a loader in place of its glyph while what it was pressed for is `coming`:
/// a summary, a translation.
pub fn coming_button(k: &Kit, glyph: &'static Icon, coming: bool, says: impl Into<String>) -> IconButton {
    if !coming {
        return quiet_button(glyph, says);
    }
    let loader = Loader::new().size(space::MD).color(k.c.icon_muted).build(k);
    IconButton::from_el(loader).variant(IconButtonVariant::GhostMuted).help(says)
}

/// A quiet button that has servers checked, as Get Mail's does: `glyph`, and a loader in its place
/// while `working` has gone on for [`CHECK_SHOWS_AFTER`]. The caller names it and says what a press
/// does.
pub fn working_button(k: &Kit, glyph: &'static Icon, working: bool) -> IconButton {
    let glyph = working_glyph(k, glyph, ControlSize::Regular, working, CHECK_SHOWS_AFTER);
    IconButton::from_el(glyph).variant(IconButtonVariant::GhostMuted)
}

/// A line that a list's foot tells, small and centred.
pub fn note(k: &Kit, line: impl Into<String>) -> El {
    text(line.into()).font(k.ty.small).color(k.c.text_muted).wrap().align(Align::Center)
}

/// A small spinner, read out as `label`.
pub fn loader(k: &Kit, label: &str) -> El {
    Loader::new().size(space::MD).color(k.c.icon_faint).build(k).label(label.to_owned())
}

/// Work going on in the place of what it will bring: a small spinner, and `says` beside it.
pub fn working(k: &Kit, says: impl Into<String>) -> El {
    row()
        .gap(space::SM)
        .center_y()
        .child(Loader::new().size(space::MD).color(k.c.icon_faint).build(k))
        .child(text(says.into()).font(k.ty.ui).color(k.c.text_muted))
}

/// `controls` side by side on the quiet track a rune-kit `SegmentedControl` stands on, at its
/// height, ringed as it is: buttons that read as one row with tabs beside them, the calendar's
/// ‹ Today › with its views. Each control is as tall as the track: `ControlSize::Large`.
pub fn track(k: &Kit, controls: impl IntoIterator<Item = El>) -> El {
    let m = segmented(k);
    row()
        .h(m.height)
        .center_y()
        .radius(m.radius)
        .fill(k.c.layer_01)
        .padding(m.inset)
        .gap(m.gap)
        .box_shadow(Shadow { spread: 0.5, color: k.c.border_base, ..Shadow::default() })
        .children(controls)
}

/// How wide a rune-kit `SegmentedControl` of `labels` stands with each segment as wide as its
/// label: give it to `SegmentedControl::width` for tabs sized to their names rather than each as
/// wide as the widest, as the kit sizes them once an equal share would cut one
/// (`Kit::segments_fit_labels`, on in Ore's theme).
pub fn segments_width(k: &Kit, labels: &[&str]) -> f32 {
    let m = segmented(k);
    let segments: f32 =
        labels.iter().map(|label| rune::text::measure(label, &[], k.ty.ui, None).0 + 2.0 * m.padding_x).sum();
    segments + 2.0 * m.inset + m.gap * labels.len().saturating_sub(1) as f32
}

/// How much of what a [`drop_target`] covers it hides: enough for its words to read over anything.
const DROP_VEIL: f32 = 0.85;

/// What covers a surface while something it takes is held over it: the whole of it takes what is
/// let go, and `says` what letting go there does, under `glyph`. What it covers shows through
/// only faintly, so the words read over anything. The surface it lies on places its children by
/// itself, as a column or a row does.
pub fn drop_target(k: &Kit, glyph: &'static Icon, says: &str) -> El {
    let c = &k.c;
    let taking = col()
        .w_full()
        .h_full()
        .center()
        .gap(space::SM)
        .radius(k.radius.lg)
        .fill(k.alpha(c.bg_accent, 0.12))
        .border(2.0, c.border_focus)
        .child(icon(glyph, 24.0).color(c.icon_accent))
        .child(text(says.to_owned()).font(k.ty.ui_medium).color(c.text_accent));
    col()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(k.radius.lg)
        .fill(k.alpha(c.bg_base, DROP_VEIL))
        .a11y_hidden()
        .child(taking)
}

/// How the kit draws a `SegmentedControl`.
fn segmented(k: &Kit) -> SegmentedMetrics {
    k.metrics.segmented.unwrap_or_else(|| SegmentedMetrics::kit(k))
}

/// A dialog's content, inset to line up with its title and its buttons. A rune-kit `Dialog`
/// pads its header and footer by its metrics but leaves its body to what goes in it. The content keeps the
/// padding of its own, as a field's round its text.
pub fn dialog_body(k: &Kit, content: El) -> El {
    let inset = dialog_inset(k);
    col().w_full().shrink().px(inset).pb(inset).child(content.w_full())
}

/// A dialog's content where it is words alone, wrapped within the dialog.
pub fn dialog_text(k: &Kit, says: impl Into<String>) -> El {
    dialog_body(k, text(says.into()).font(k.ty.ui).color(k.c.text_base).wrap())
}

/// `words` as a dialog's title, which wraps between words alone: a word longer than a narrow dialog
/// is wide, as an address may be, is let break anywhere, so it stays within the dialog.
pub fn dialog_title(words: &str) -> String {
    let mut title = String::with_capacity(words.len());
    for word in words.split_inclusive(char::is_whitespace) {
        let long = word.len() > LONG_WORD;
        let mut before = ' ';
        for letter in word.chars() {
            // Between plain letters: another script's may belong together, and has breaks of its own.
            if long && before.is_ascii_graphic() && letter.is_ascii_graphic() {
                title.push(BREAK);
            }
            title.push(letter);
            before = letter;
        }
    }
    title
}

/// How far a dialog's title and buttons sit in from its edges, for what goes in its body to line
/// up with them.
pub fn dialog_inset(k: &Kit) -> f32 {
    k.metrics.dialog.unwrap_or_else(|| DialogMetrics::kit(k)).padding
}

/// A question over the window that waits for one of two answers: to go ahead, or to stay, which leaves
/// things as they are. Staying is the default: Return presses it, as does Space, as it holds the
/// focus, and Escape closes the dialog as it does. Only a deliberate press goes ahead.
pub struct Confirm<'a> {
    pub key: &'a str,
    pub title: String,
    /// What it says under its title ([`dialog_text`], [`dialog_body`]), where that isn't all.
    pub body: Option<El>,
    pub go: Answer<'a>,
    pub stay: Answer<'a>,
    /// Whether staying comes first: at the end, otherwise, where a dialog's default goes.
    pub stay_first: bool,
}

/// One of the answers to a [`Confirm`], a button that says `says`.
pub struct Answer<'a> {
    pub says: &'a str,
    pub key: &'a str,
    pub variant: ButtonVariant,
}

impl Answer<'_> {
    fn button<M>(&self, k: &Kit, press: impl IntoPressHandler<M>) -> El {
        Button::new(self.says).variant(self.variant).on_press(press).build(k).key(self.key.to_owned())
    }
}

impl Confirm<'_> {
    /// Lays the dialog over the window in `layer`: `go` goes ahead, `stay` leaves things as they are.
    pub fn build<S: 'static, M>(
        self,
        k: &Kit,
        go: impl IntoPressHandler<M>,
        stay: impl Fn(&mut S, &mut Tx) + Clone + 'static,
        layer: &mut Vec<El>,
    ) {
        let stays = self.stay.button(k, stay.clone()).default_button().autofocus();
        let mut answers = [self.go.button(k, go), stays];
        if self.stay_first {
            answers.reverse();
        }
        let mut dialog = Dialog::new(self.key.to_owned(), self.title);
        if let Some(body) = self.body {
            dialog = dialog.child(body);
        }
        dialog.footer(row().gap(space::SM).children(answers)).fit().open(true).on_close_tx(stay).build(k, layer);
    }
}

/// Asks whether to open a link that could mislead, saying why (`reasons`, a sentence each) over
/// where it really goes: `address`, its host (`host`, a range of it) in full ink and bold as an
/// address bar sets it apart, the rest muted. Staying is the default, as in a browser's warning.
/// Keyed `{key}-check`, its address `{key}-address` and its buttons `{key}-open` and `{key}-cancel`.
pub struct LinkCheckDialog<'a> {
    pub key: &'a str,
    pub address: &'a str,
    pub host: Option<Range<usize>>,
    pub reasons: Vec<String>,
}

impl LinkCheckDialog<'_> {
    /// Lays the dialog over the window in `layer`: `open` opens the link, `cancel` closes the
    /// dialog.
    pub fn build<S: 'static>(
        self,
        k: &Kit,
        open: impl Fn(&mut S, &mut Tx) + 'static,
        cancel: impl Fn(&mut S) + Clone + 'static,
        layer: &mut Vec<El>,
    ) {
        let key = self.key;
        let reasons = self.reasons.into_iter().map(|reason| text(reason).font(k.ty.ui).color(k.c.text_base).wrap());
        let host = self.host.map(|range| Span::new(range.start, range.end).bold().color(k.c.text_base));
        let address = rich(self.address.to_owned(), host.into_iter().collect())
            .key(format!("{key}-address"))
            .font(k.ty.mono)
            .color(k.c.text_muted)
            .wrap_anywhere();
        let address = selectable(k, address);
        Confirm {
            key: &format!("{key}-check"),
            title: "Open this link?".to_owned(),
            body: Some(dialog_body(k, col().gap(space::SM).children(reasons).child(address))),
            go: Answer { says: "Open Link", key: &format!("{key}-open"), variant: ButtonVariant::Neutral },
            stay: Answer { says: "Cancel", key: &format!("{key}-cancel"), variant: ButtonVariant::Submit },
            stay_first: false,
        }
        .build(k, open, move |state: &mut S, _: &mut Tx| cancel(state), layer);
    }
}

#[cfg(test)]
mod tests;
