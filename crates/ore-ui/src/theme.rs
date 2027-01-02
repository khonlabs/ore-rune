use std::hash::{Hash, Hasher};
use std::sync::Arc;

use rune::{Color, Cx, SystemAccent, TextStyle};
use rune_kit::{
    ButtonMetrics, BySize, DialogMetrics, FieldMetrics, IconButtonMetrics, Kit, PaletteFocus, PaletteSeed,
    PopupBackdrop, RadioLook, Radius, SegmentedMetrics, SwitchLook, TabStripMetrics,
};

use crate::surface::PaneStyle;

/// Ore's look: a window of near-black (or pale grey) with its panes lifted off it in steps of
/// lightness, *ink* for the one primary action in a context and for a control that is on, and one *signal* colour used
/// sparingly, for state worth noticing (the unread ring, a flag): ember, unless the person chose
/// an accent for their computer. Colour otherwise comes from the mail itself: the faces of
/// the people who wrote ([`Scheme::tints`]) and what their messages show.
///
/// Its shapes are rounded rectangles in a few steps of [`Radius`]: the smallest for a badge and a
/// button that is only a glyph, the next for a control, a tab or a row, then a card or a field, a
/// pane, a dialog; each a continuous corner a step smaller than the surface it lies in. Depth
/// reads from lightness and a hairline, with one soft shadow at most under what floats.
///
/// Its panes are set apart on the window or joined edge to edge, as the person chose
/// ([`PaneStyle`]); the colours are the same either way.
///
/// Every scheme is derived once, when the theme is made, and kept off the stack, shared by every
/// copy of the theme; views borrow the one matching the appearance, the contrast the system asks
/// for and the pane style.
#[derive(Clone)]
pub struct Theme {
    accent: Accent,
    light: Arc<Styles>,
    dark: Arc<Styles>,
}

/// The colour of the signal, and what fills a control that is on ([`Accent::fills`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Accent {
    /// Ember, Ore's own.
    Ore,
    /// The accent the person chose for their computer, which an app's own gives way to: on a Mac,
    /// one picked in System Settings › Appearance rather than Multicolor.
    Chosen(SystemAccent),
}

impl Accent {
    /// Ember on a light page, then on a dark one: a coal's orange, hot enough to find at once on
    /// near-black and deep enough to read on white.
    const EMBER: [u32; 2] = [0xE8501C, 0xFF6B3D];

    /// Its colour on a light page, then on a dark one.
    fn colors(self) -> [Color; 2] {
        match self {
            Self::Ore => Self::EMBER.map(srgb),
            Self::Chosen(chosen) => [chosen.accent(false), chosen.accent(true)],
        }
    }

    /// What fills a control that is on (a switch, a box checked), and what lies on that fill, on a
    /// light page, then on a dark one. Ore's own is ink: ember says mail is unread or flagged, and
    /// would say nothing in a page of switches. An accent the person chose fills them as it does
    /// every other app's.
    fn fills(self) -> [Fill; 2] {
        match self {
            Self::Ore => [0, 1].map(|of| Fill { color: srgb(INK[of]), over: srgb(PAGE[of]) }),
            Self::Chosen(_) => self.colors().map(|color| Fill { color, over: Color::WHITE }),
        }
    }
}

/// The fill of a control that is on, and the knob or the tick over it.
#[derive(Clone, Copy)]
struct Fill {
    color: Color,
    over: Color,
}

/// How strongly the window sets things apart: as Ore is designed, or more, where the system asks
/// for it (Increase Contrast on a Mac, a contrast theme on Windows, `prefers-contrast: more` on the
/// web).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Contrast {
    Standard,
    Increased,
}

impl Contrast {
    /// The contrast the system asks of the window `cx` draws.
    pub fn of<S>(cx: &Cx<S>) -> Self {
        if cx.system_increased_contrast() { Self::Increased } else { Self::Standard }
    }
}

/// One appearance's tokens: rune-kit's semantic [`Kit`] plus Ore's own signal colour, and what a
/// logo stands on.
#[derive(Clone)]
pub struct Scheme {
    pub kit: Kit,
    /// How the window's panes meet: set apart on the window, or joined edge to edge.
    pub panes: PaneStyle,
    /// The kit the window's own shell is built with: `kit`, but for the page, which draws
    /// nothing, as the panes in the shell bring their own (`kit.c.bg_base`), for its edge, which
    /// draws nothing where the panes are set apart and a hairline where they are joined, and for
    /// the sidebar where it comes in over them: a step lighter than they are, with an edge and a
    /// shadow of its own.
    pub shell: Arc<Kit>,
    /// The kit the window's tabs are built with: `kit`, but a tab that is open or under the pointer
    /// is one solid piece on the window's [`ground`](Scheme::ground), as the strip paints the end
    /// of a tab over itself, and the open one is an elevated surface.
    pub tabs: Arc<Kit>,
    /// What a message with a colour scheme of its own is drawn on, in either appearance.
    pub pages: Pages,
    /// Unread marks and flags, nothing else.
    pub signal: Color,
    /// What the faces of people without a logo are drawn in, one each for as many people as it
    /// has before two share one: the one place the window takes colour from who wrote rather
    /// than from its own tokens.
    pub tints: [Tint; TINTS],
    /// What a logo stands on: white in either appearance, as logos are made for. Many are dark on
    /// nothing, and would vanish on a dark page.
    pub logo_ground: Color,
    /// The contrast it is made for. With [`Contrast::Increased`] muted words and icons come closer
    /// to the page's ink and edges are stronger ([`Kit::increased_contrast`]); a view that fades
    /// or outlines things by its own rules keeps them at full strength and outlined.
    pub contrast: Contrast,
    /// What a page drawn with it lies on ([`Scheme::page`]).
    lies_on: Under,
}

/// What a page lies on.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Under {
    /// A pane's own surface.
    Pane,
    /// The window itself.
    Window,
}

impl Scheme {
    /// The scheme drawn with `kit`, its panes set apart, its signal in `signal`, its messages on
    /// `pages`.
    fn new(kit: Kit, signal: Color, pages: Pages) -> Self {
        let panes = PaneStyle::Separate;
        Self {
            shell: Arc::new(shell(&kit, panes)),
            tabs: Arc::new(tabs(&kit, panes)),
            panes,
            kit,
            pages,
            signal,
            tints: Tint::all(),
            logo_ground: srgb(0xFFFFFF),
            contrast: Contrast::Standard,
            lies_on: Under::Pane,
        }
    }

    /// The tint that stands for `name`, such as a sender's address: the same one however the name is
    /// cased, on every launch and every computer, so that what it stands for is known by its colour
    /// wherever it shows.
    pub fn tint_of(&self, name: &str) -> Tint {
        // FNV-1a over the name's bytes, folded to ASCII lower case.
        const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
        const PRIME: u64 = 0x0000_0100_0000_01b3;
        let fold = |hash: u64, byte: u8| (hash ^ u64::from(byte.to_ascii_lowercase())).wrapping_mul(PRIME);
        let hash = name.trim().bytes().fold(OFFSET, fold);
        let which = usize::try_from(hash % TINTS as u64).unwrap_or(0);
        self.tints[which]
    }

    /// The tint that stands for files with `extension`: the colour people know a kind by, where
    /// they know it by one, as a sheet is green and a PDF red wherever its files show. Any other
    /// kind takes one as a name does.
    pub fn tint_of_kind(&self, extension: &str) -> Tint {
        let known = |(_, extensions): &&(usize, &[&str])| extensions.iter().any(|e| e.eq_ignore_ascii_case(extension));
        match KINDS.iter().find(known) {
            Some(&(tint, _)) => self.tints[tint],
            None => self.tint_of(extension),
        }
    }

    /// What fills the window behind everything: the window's own grey round panes set apart, the
    /// page itself where they are joined, so the sidebar and the top bar are of one surface with
    /// them.
    pub fn ground(&self) -> Color {
        ground(&self.kit, self.panes)
    }

    /// The scheme for a page that lies on the window itself, in no pane of its own.
    pub fn on_window(&self) -> Self {
        Self { lies_on: Under::Window, ..self.clone() }
    }

    /// What is behind the page that is drawn with it: what stays on that page while the rest
    /// scrolls under it is filled with this, to be of one surface with it.
    pub fn page(&self) -> Color {
        match self.lies_on {
            Under::Pane => self.kit.c.bg_base,
            Under::Window => self.ground(),
        }
    }

    /// The scheme with more contrast, for a system that asks for it.
    fn increased(&self) -> Self {
        let kit = self.kit.increased_contrast();
        Self {
            shell: Arc::new(shell(&kit, self.panes)),
            tabs: Arc::new(tabs(&kit, self.panes)),
            kit,
            pages: self.pages.increased(),
            contrast: Contrast::Increased,
            ..self.clone()
        }
    }

    /// The scheme with its panes meeting as `panes` has them.
    fn with_panes(&self, panes: PaneStyle) -> Self {
        Self { shell: Arc::new(shell(&self.kit, panes)), tabs: Arc::new(tabs(&self.kit, panes)), panes, ..self.clone() }
    }
}

/// By the tokens everything else in it is made from: what is drawn in one scheme stands for as long as
/// the next hashes the same ([`rune::memo`]).
impl Hash for Scheme {
    fn hash<Into: Hasher>(&self, into: &mut Into) {
        let k = &self.kit;
        (k.dark, k.c, k.ty, k.radius, self.signal, self.contrast, self.panes, self.lies_on).hash(into);
    }
}

/// The pages a message is drawn on, whichever the window's appearance: the light appearance's
/// tokens for one whose colours were chosen for a light page, as most mail's are, and the dark
/// appearance's for one whose colours were chosen for a dark page. A message's colours read as its
/// sender meant only on the page they were chosen for.
#[derive(Clone)]
pub struct Pages {
    pub light: Arc<Kit>,
    pub dark: Arc<Kit>,
}

impl Pages {
    /// The pages with more contrast, at the contrast of the scheme they belong to.
    fn increased(&self) -> Self {
        Self { light: Arc::new(self.light.increased_contrast()), dark: Arc::new(self.dark.increased_contrast()) }
    }
}

/// How many colours faces and kinds of file take between them.
const TINTS: usize = 8;

/// Which of [`Tint::HUES`] the kinds of file take that people know by a colour, by extension.
const KINDS: [(usize, &[&str]); 7] = [
    // Coral: pages as they print.
    (0, &["pdf"]),
    // Amber: slides.
    (1, &["key", "odp", "pot", "potx", "pps", "ppsx", "ppt", "pptx"]),
    // Green: sheets.
    (2, &["csv", "numbers", "ods", "tsv", "xls", "xlsm", "xlsx"]),
    // Sky: writing.
    (4, &["doc", "docm", "docx", "odt", "pages", "rtf"]),
    // Indigo: files packed into one.
    (5, &["7z", "bz2", "gz", "rar", "tar", "tgz", "xz", "zip"]),
    // Violet: pictures.
    (6, &["avif", "bmp", "gif", "heic", "heif", "jpeg", "jpg", "png", "svg", "tif", "tiff", "webp"]),
    // Rose: sound and film.
    (7, &["aac", "aiff", "avi", "flac", "m4a", "m4v", "mkv", "mov", "mp3", "mp4", "ogg", "wav", "webm"]),
];

/// The colours of one person's face, or of a kind of file: a disc or a tile of `fill`, one flat
/// colour, the initials or the extension on it in `ink`. Vivid enough to tell one sender from the
/// next at a glance down the list, in either appearance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    pub fill: Color,
    pub ink: Color,
}

impl Tint {
    /// The hues they take, in degrees round OKLCH's wheel: coral, amber, green, teal, sky,
    /// indigo, violet, rose.
    const HUES: [f32; TINTS] = [30.0, 70.0, 150.0, 190.0, 235.0, 275.0, 310.0, 355.0];

    fn all() -> [Tint; TINTS] {
        Self::HUES.map(|hue| Tint { fill: oklch(0.62, 0.15, hue), ink: srgb(0xFFFFFF) })
    }
}

/// An opaque colour from OKLCH: lightness, chroma, and hue in degrees.
fn oklch(lightness: f32, chroma: f32, hue: f32) -> Color {
    let (sin, cos) = hue.to_radians().sin_cos();
    Color::from_oklab([lightness, chroma * cos, chroma * sin, 1.0])
}

/// The window around its panes, the page the panes are made of, and the ink on it: in the light
/// appearance, then the dark. Pure neutral greys, so the faces and the signal are the only colour
/// in the window, the page a step over the window in either appearance.
const WINDOW: [u32; 2] = [0xEBEBEB, 0x0E0E0E];
pub(crate) const PAGE: [u32; 2] = [0xFFFFFF, 0x161616];
/// A card on the page, and the elevated surfaces like it: as far a step from a white page as from
/// a near-black one.
const CARD: [u32; 2] = [0xF5F5F5, 0x1F1F1F];
/// Soft rather than pure: a calm white on near-black, a near-black on white.
const INK: [u32; 2] = [0x141414, 0xEDEDED];

/// What says less than the ink: the words and icons beside what is read first, then those a glance
/// may pass over. Both read at 4.5:1 or more on every surface they lie on, the chosen row's too, in
/// the light appearance as in the dark: the quietest words still read.
const MUTED: [u32; 2] = [0x525252, 0xAEAEAE];
const FAINT: [u32; 2] = [0x666666, 0x939393];

/// How strongly what the pointer is over, and what is pressed, wash in the ink: barely, so a state
/// changes the surface without leaving it.
const HOVER: f32 = 0.05;
const PRESSED: f32 = 0.08;
/// How much of the ink an edge takes: a quiet one between surfaces, then the edge of a control.
const EDGE_MUTED: f32 = 0.08;
const EDGE: f32 = 0.12;

/// How round surfaces are: a badge or a glyph's button, a control or a row, a card or a field, a
/// pane, a dialog. What lies inside another shares its centre of rounding, so each is as much
/// rounder than the next as that one stands in from it: a card 8 points inside a pane (20 − 8), or
/// 16 inside a dialog (28 − 16).
const RADIUS: Radius = Radius { xs: 6.0, sm: 10.0, md: 12.0, lg: 20.0, xl: 28.0 };

/// A dialog's title, its line as tall as the button that closes the dialog beside it.
const DIALOG_TITLE: f32 = 15.0;
const DIALOG_TITLE_LINE: f32 = 24.0;

/// How much of what lies behind a menu or a popover shows through it, blurred: glass is for what
/// floats over the mail, never for the mail.
const POPUP_BLUR: f32 = 24.0;
const POPUP_FILL: f32 = 0.88;

/// What words are set in: controls, lists and fields at the size of running text, the words
/// beside them a step smaller, each on a line about one and a half times as tall as its letters.
const COMPACT: (f32, f32) = (14.0, 18.0);
const SMALL: (f32, f32) = (11.0, 16.0);

/// The tokens of the light appearance, or the dark, with a control that is on in `on`, which is
/// rune-kit's accent.
fn kit(dark: bool, on: Fill) -> Kit {
    let of = |colors: [u32; 2]| srgb(colors[usize::from(dark)]);
    // Focus is a thin outline in the quieter ink, light on the dark page: it says where the
    // keyboard is without a colour of its own.
    let seed = PaletteSeed { bg: of(PAGE), fg: of(INK), accent: on.color };
    let mut kit = Kit::from_palette_focus(seed, PaletteFocus::Custom(of(MUTED)));
    kit.c.layer_01 = of(CARD);
    // The window shows around its panes, a step under the page they are made of.
    kit.c.bg_deep = of(WINDOW);
    quieten(&mut kit, of(MUTED), of(FAINT));
    settle(&mut kit);
    kit.radius = RADIUS;
    flat(&mut kit, on.over);
    soften(&mut kit);
    shapes(&mut kit);
    words(&mut kit);
    kit.metrics.dialog = Some(DialogMetrics {
        radius: RADIUS.xl,
        title: Some(TextStyle { size: DIALOG_TITLE, ..kit.ty.ui_medium }.lh(DIALOG_TITLE_LINE)),
        ..DialogMetrics::kit(&kit)
    });
    kit.metrics.popup_backdrop = Some(PopupBackdrop::frosted(POPUP_BLUR, POPUP_FILL));
    // A popover closes on Escape wherever focus is, as a Mac's does.
    kit.popover_escape = true;
    // A segmented control with room for all its labels shows them whole, giving a long one
    // more of the width than its neighbours, rather than cutting it to an equal share.
    kit.segments_fit_labels = true;
    kit
}

/// Has `kit` say in `muted` and `faint` what says less than its ink.
fn quieten(kit: &mut Kit, muted: Color, faint: Color) {
    let c = &mut kit.c;
    (c.text_muted, c.text_weak, c.icon_muted, c.std_icon) = (muted, muted, muted, muted);
    (c.text_faint, c.icon_faint, c.icon_weaker) = (faint, faint, faint);
}

/// Has `kit`'s states and edges as quiet as Ore's: what the pointer is over and what is pressed
/// a faint wash of the ink, edges one thin line of it.
fn settle(kit: &mut Kit) {
    let ink = kit.c.text_base;
    kit.c.hover = kit.alpha(ink, HOVER);
    kit.c.pressed = kit.alpha(ink, PRESSED);
    kit.c.surface_hover = kit.c.hover;
    kit.c.border_muted = kit.alpha(ink, EDGE_MUTED);
    kit.c.border_base = kit.alpha(ink, EDGE);
}

/// Has everything `kit` lifts lifted by its edge and one soft shadow at most
/// ([`crate::surface::lift`]): depth reads from lightness, not from a cast shadow.
fn soften(kit: &mut Kit) {
    let lift = crate::surface::lift(kit.dark);
    let e = &mut kit.elevation;
    for layers in [&mut e.raised, &mut e.floating, &mut e.overlay, &mut e.md, &mut e.elements] {
        let cast = layers.iter().any(|layer| layer.blur > 0.0 && !layer.inset);
        layers.retain(|layer| layer.blur == 0.0 || layer.inset);
        if cast {
            layers.push(lift);
        }
    }
}

/// What fills the window of `kit` behind everything, its panes meeting as `panes` has them.
fn ground(kit: &Kit, panes: PaneStyle) -> Color {
    match panes {
        PaneStyle::Separate => kit.c.bg_deep,
        PaneStyle::Joined => kit.c.bg_base,
    }
}

/// `kit` for the window's shell, whose page draws nothing. Its edge, where the content meets the
/// sidebar and the top bar, draws nothing round panes set apart, which bring their own, and a
/// hairline where they are joined, the one line between two parts of one surface. What it fills
/// with its ground and lifts is the sidebar over the panes alone: a step lighter than they are,
/// with an edge stronger than a pane's, as it crosses them.
fn shell(kit: &Kit, panes: PaneStyle) -> Kit {
    let mut shell = kit.clone();
    shell.c.bg_base = Color::TRANSPARENT;
    shell.c.border_muted = match panes {
        PaneStyle::Separate => Color::TRANSPARENT,
        PaneStyle::Joined => crate::surface::hairline(kit),
    };
    shell.c.bg_deep = kit.c.layer_01;
    for layer in shell.elevation.floating.iter_mut().filter(|layer| layer.blur == 0.0) {
        layer.color = kit.c.border_base;
    }
    shell
}

/// `kit` for the window's tabs, each one solid piece on the window's ground: the open one the
/// elevated surface a card is, the one under the pointer the colour its wash makes there.
fn tabs(kit: &Kit, panes: PaneStyle) -> Kit {
    let mut tabs = kit.clone();
    tabs.c.hover = rune_kit::over(kit.c.hover, ground(kit, panes));
    tabs.c.pressed = open_tab(kit, panes);
    tabs
}

/// The fill of the tab that is open, so it stands apart from the window's ground in either
/// appearance: on the window's grey, the elevated surface in the dark and the page's white in the
/// light; on the page itself, where panes are joined, the card a step off it.
fn open_tab(kit: &Kit, panes: PaneStyle) -> Color {
    match panes {
        PaneStyle::Separate if !kit.dark => kit.c.bg_base,
        PaneStyle::Separate | PaneStyle::Joined => kit.c.layer_01,
    }
}

/// Has every control of `kit` filled with one flat colour: no sheen on a solid button, a switch or
/// a radio, and `over` the fill of one that is on. What slides in a switch that is off is white in
/// the light; in the dark, where the fill of one that is on is as good as white, it is a quiet grey,
/// so the bright switches of a page are those that are on.
fn flat(kit: &mut Kit, over: Color) {
    kit.c.submit_highlight = Color::TRANSPARENT;
    let off = if kit.dark { kit.c.text_muted } else { Color::WHITE };
    (kit.c.knob, kit.c.knob_on) = (off, over);
    kit.metrics.switch_look = Some(SwitchLook::flat(kit));
    kit.metrics.radio_look = Some(RadioLook::flat(kit));
}

/// Gives every control of `kit` the shape Ore's have, from [`RADIUS`]: a button, a tab or a
/// switch between views the control's corner, a button that is only a glyph the badge's smaller
/// one, a field the card's larger one. None is rounder than half as tall as it is.
fn shapes(kit: &mut Kit) {
    let r = kit.radius;
    let button = |m: ButtonMetrics| ButtonMetrics { radius: r.sm.min(m.height / 2.0), ..m };
    let glyph = |m: IconButtonMetrics| IconButtonMetrics { radius: r.xs.min(m.size / 2.0), ..m };
    kit.metrics.button = Some(by_size(ButtonMetrics::kit(kit), button));
    kit.metrics.icon_button = Some(by_size(IconButtonMetrics::kit(kit), glyph));
    let field = FieldMetrics::kit(kit);
    kit.metrics.field = Some(FieldMetrics { radius: r.md, padding_x: SEGMENT_INSET * 6.0, ..field });
    // The chosen segment stands in from its track, so the track is as much rounder as that.
    let segmented = SegmentedMetrics::kit(kit);
    kit.metrics.segmented = Some(SegmentedMetrics {
        height: segmented.height + 2.0 * SEGMENT_INSET,
        radius: r.sm,
        inset: SEGMENT_INSET,
        ..segmented
    });
    kit.metrics.tab_strip = Some(TabStripMetrics { radius: r.sm });
}

/// Has `kit` set its words as Ore's are: what fields, lists, menus and tabs say at the size of
/// running text, and the small words beside them on a line with room to breathe.
fn words(kit: &mut Kit) {
    let ty = &mut kit.ty;
    ty.ui_compact = TextStyle { size: COMPACT.0, ..ty.ui }.lh(COMPACT.1);
    ty.small = ty.small.lh(SMALL.1);
    ty.small_medium = ty.small_medium.lh(SMALL.1);
    debug_assert_eq!(ty.small.size, SMALL.0);
}

/// How far a segmented control's chosen segment stands in from the track it slides along.
const SEGMENT_INSET: f32 = 2.0;

/// Each size's metrics, changed by `change`.
fn by_size<T: Copy>(sizes: BySize<T>, change: impl Fn(T) -> T) -> BySize<T> {
    BySize {
        mini: change(sizes.mini),
        small: change(sizes.small),
        regular: change(sizes.regular),
        large: change(sizes.large),
        extra_large: change(sizes.extra_large),
    }
}

/// One appearance's scheme at each contrast.
#[derive(Clone)]
struct Contrasts {
    standard: Scheme,
    increased: Scheme,
}

impl Contrasts {
    fn new(standard: Scheme) -> Self {
        Self { increased: standard.increased(), standard }
    }

    /// The scheme at `contrast`.
    fn at(&self, contrast: Contrast) -> &Scheme {
        match contrast {
            Contrast::Standard => &self.standard,
            Contrast::Increased => &self.increased,
        }
    }
}

/// One appearance's schemes for each pane style, at each contrast.
#[derive(Clone)]
struct Styles {
    separate: Contrasts,
    joined: Contrasts,
}

impl Styles {
    fn new(separate: Scheme) -> Self {
        let joined = Contrasts::new(separate.with_panes(PaneStyle::Joined));
        Self { separate: Contrasts::new(separate), joined }
    }

    /// The schemes for `panes`.
    fn of(&self, panes: PaneStyle) -> &Contrasts {
        match panes {
            PaneStyle::Separate => &self.separate,
            PaneStyle::Joined => &self.joined,
        }
    }
}

impl Theme {
    /// Ore's look with its own ember.
    pub fn ore() -> Self {
        Self::new(Accent::Ore)
    }

    /// Ore's look with its signal in `accent`.
    pub fn new(accent: Accent) -> Self {
        let [light, dark] = accent.colors();
        let [light_on, dark_on] = accent.fills();
        let (light_kit, dark_kit) = (kit(false, light_on), kit(true, dark_on));
        let pages = Pages { light: Arc::new(light_kit.clone()), dark: Arc::new(dark_kit.clone()) };
        let light = Scheme::new(light_kit, light, pages.clone());
        let dark = Scheme::new(dark_kit, dark, pages);
        Self { accent, light: Arc::new(Styles::new(light)), dark: Arc::new(Styles::new(dark)) }
    }

    /// The accent its signal is in.
    pub fn accent(&self) -> Accent {
        self.accent
    }

    /// The scheme of a dark window or a light one, at `contrast`, its panes meeting as `panes`
    /// has them.
    pub fn scheme(&self, dark: bool, contrast: Contrast, panes: PaneStyle) -> &Scheme {
        let appearance = if dark { &self.dark } else { &self.light };
        appearance.of(panes).at(contrast)
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::ore()
    }
}

/// An opaque colour from its `0xRRGGBB` sRGB value, decoded to the linear light [`Color`] holds.
pub fn srgb(rgb: u32) -> Color {
    let channel = |shift: u32| rune::color::srgb_decode(((rgb >> shift) & 0xFF) as f32 / 255.0);
    Color { r: channel(16), g: channel(8), b: channel(0), a: 1.0 }
}

/// `color`'s red, green, blue and alpha, as a picture's pixels and a page's styles have them: in sRGB.
pub fn rgba(color: Color) -> [u8; 4] {
    let byte = |value: f32| (value * 255.0).round() as u8;
    let channel = |light: f32| byte(rune::color::srgb_encode(light));
    [channel(color.r), channel(color.g), channel(color.b), byte(color.a)]
}

#[cfg(test)]
mod tests;
