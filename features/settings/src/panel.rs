//! The panel itself: whether it is open, the page it shows, the setting it was opened at, and the
//! dialog it lies in.

use ore_ui::{Scheme, space, widgets};
use rune::{El, ScrollSpec, Tx, col, row};
use rune_kit::{Dialog, SegmentedControl};

use ore_core::{Account, AccountId};

use crate::accounts::Accounts;
use crate::ai::AiPage;
use crate::shortcuts::{self, Changing};
use crate::{SettingsHost, account, accounts, ai, general, mail};

/// The panel's size, in points: room for a setting's words beside its control. The window's
/// margin caps its height.
const WIDTH: f32 = 640.0;
const HEIGHT: f32 = 560.0;

/// One of Settings' pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    General,
    Accounts,
    Mail,
    /// The calendar's choices, as the host's calendar lays them out
    /// ([`SettingsHost::calendar_settings`]).
    Calendar,
    /// The assistant: its provider, the person's key for it, and its model.
    Ai,
    Shortcuts,
}

impl Page {
    /// Every page, in the order of the panel's tabs.
    const ALL: [Self; 6] = [Self::General, Self::Accounts, Self::Mail, Self::Calendar, Self::Ai, Self::Shortcuts];

    fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Accounts => "Accounts",
            Self::Mail => "Mail",
            Self::Calendar => "Calendar",
            Self::Ai => "AI",
            Self::Shortcuts => "Shortcuts",
        }
    }

    /// How element keys name it.
    fn name(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Accounts => "accounts",
            Self::Mail => "mail",
            Self::Calendar => "calendar",
            Self::Ai => "ai",
            Self::Shortcuts => "shortcuts",
        }
    }
}

/// A setting the window sends the person to, where they change what they asked about there: Settings
/// opens on its page with it marked, so they know where to change it back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// Whether the window works in tabs: where the tabs' menu sends the person to turn them off.
    WindowTabs,
}

impl Spot {
    /// The page it is on.
    fn page(self) -> Page {
        match self {
            Self::WindowTabs => Page::General,
        }
    }

    /// The key of its row.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::WindowTabs => "settings-window-tabs-row",
        }
    }
}

/// Whether Settings is open, and on which page; on Accounts, the account open, if one is.
#[derive(Clone, Debug, Default)]
pub struct Settings {
    state: State,
    /// Back at its list each time the person leaves the page.
    accounts: Accounts,
    ai: AiPage,
    /// Nothing under way each time they leave the page.
    changing: Changing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Out of sight: it opens again on `last`, the page the person left it on.
    Closed { last: Page },
    Open {
        page: Page,
        /// The setting on `page` it was opened at, marked until the person leaves the page.
        spot: Option<Spot>,
    },
}

impl Default for State {
    fn default() -> Self {
        Self::Closed { last: Page::default() }
    }
}

impl Settings {
    /// Opens the panel on the page the person last left it on; open already, it stays as it is.
    pub fn open(&mut self) {
        if let State::Closed { last } = self.state {
            self.state = State::Open { page: last, spot: None };
        }
    }

    /// Opens the panel at `spot`, marked on its page, whichever page it showed or was left on.
    pub fn open_at(&mut self, spot: Spot) {
        self.open();
        self.show(spot.page());
        if let State::Open { spot: marked, .. } = &mut self.state {
            *marked = Some(spot);
        }
    }

    /// Closes the panel, remembering its page. What the page shown has written and not yet kept goes
    /// with it: [`close`] keeps that first.
    pub fn close(&mut self) {
        if let State::Open { page, .. } = self.state {
            self.state = State::Closed { last: page };
            self.accounts.back();
            self.ai.close();
            self.changing = Changing::Idle;
        }
    }

    pub fn is_open(&self) -> bool {
        matches!(self.state, State::Open { .. })
    }

    /// The page shown, while the panel is open.
    pub fn page(&self) -> Option<Page> {
        match self.state {
            State::Open { page, .. } => Some(page),
            State::Closed { .. } => None,
        }
    }

    /// The setting the panel was opened at, while its page shows.
    pub fn spot(&self) -> Option<Spot> {
        match self.state {
            State::Open { spot, .. } => spot,
            State::Closed { .. } => None,
        }
    }

    /// Shows `page`, while the panel is open.
    pub fn show(&mut self, page: Page) {
        if let State::Open { page: shown, spot } = &mut self.state
            && *shown != page
        {
            *shown = page;
            *spot = None;
            self.accounts.back();
            self.ai.close();
            self.changing = Changing::Idle;
        }
    }

    /// Opens `account`'s page, while the panel is open.
    pub fn open_account(&mut self, account: &Account) {
        if self.is_open() {
            self.show(Page::Accounts);
            self.accounts.open(account);
        }
    }

    /// Opens `account`'s page with a new filter of `criteria` being written over it, while the
    /// panel is open: as "Filter Messages Like This" starts one.
    pub fn new_filter(&mut self, account: &Account, criteria: &ore_core::filter::Criteria) {
        if self.is_open() {
            self.open_account(account);
            self.accounts.write_filter(crate::filters::Draft::new(criteria));
        }
    }

    /// The account whose page is open.
    pub fn opened_account(&self) -> Option<AccountId> {
        self.accounts.opened().map(|editor| editor.id())
    }

    /// The AI page, which the host fills from what it kept ([`AiPage::load`]) and tells of the
    /// models it lists ([`AiPage::models_sent`]).
    pub fn ai(&self) -> &AiPage {
        &self.ai
    }

    pub fn ai_mut(&mut self) -> &mut AiPage {
        &mut self.ai
    }

    pub(crate) fn changing(&self) -> &Changing {
        &self.changing
    }

    pub(crate) fn changing_mut(&mut self) -> &mut Changing {
        &mut self.changing
    }

    pub(crate) fn accounts(&self) -> &Accounts {
        &self.accounts
    }

    pub(crate) fn accounts_mut(&mut self) -> &mut Accounts {
        &mut self.accounts
    }
}

/// Closes the panel, remembering its page, once what that has written is kept.
pub fn close<H: SettingsHost>(host: &mut H) {
    leave_page(host);
    host.settings_mut().close();
}

/// Keeps what the page shown has written and not yet kept, and closes what the calendar's has open,
/// before the person goes on from it.
fn leave_page<H: SettingsHost>(host: &mut H) {
    account::keep_aliases(host);
    ai::keep_written(host);
    host.close_calendar_settings();
}

/// Shows `page`, while the panel is open, keeping first what the page before it has written.
fn show<H: SettingsHost>(host: &mut H, page: Page) {
    if host.settings().page() != Some(page) {
        leave_page(host);
    }
    host.settings_mut().show(page);
}

/// Opens the panel at `spot`, marked on its page and scrolled to, keeping first what the page
/// before it has written.
pub fn open_at<H: SettingsHost>(host: &mut H, spot: Spot, tx: &mut Tx) {
    if host.settings().page().is_some_and(|page| page != spot.page()) {
        leave_page(host);
    }
    host.settings_mut().open_at(spot);
    tx.scroll_into_view(spot.key());
}

/// The key of what scrolls while `page` shows: one of its own for each page, and for each account's, so
/// that each opens at its top.
fn scrolled(settings: &Settings, page: Page) -> String {
    let account = settings.opened_account().map(|id| format!("-{}", id.0)).unwrap_or_default();
    format!("settings-page-{}{account}", page.name())
}

/// The panel, while open: its tabs above the page they show, which scrolls when it is taller than
/// the window allows; each page opens at its top. Escape, the close button or a click outside
/// close it.
pub fn overlay<H: SettingsHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    let Some(page) = host.settings().page() else { return };
    let k = &scheme.kit;
    let titles = Page::ALL.map(Page::title);
    let shown = Page::ALL.iter().position(|&each| each == page);
    // Six pages in interface type always fit the panel, whose width is fixed and narrower than the
    // window's least: they never scroll, and keep the groove's edge, which scrolling clips.
    let tabs = SegmentedControl::new(&titles, shown)
        .label("Settings pages")
        .as_tabs()
        .fit()
        .scrolls(false)
        .on_pick(|host: &mut H, picked, _| {
            if let Some(&page) = Page::ALL.get(picked) {
                show(host, page);
            }
        })
        .build(k)
        .key("settings-tabs");
    // What the page lays over the panel, as its menus, goes over it once the panel is laid.
    let mut over_page = Vec::new();
    let content = match page {
        Page::General => general::view(host, k),
        Page::Accounts => accounts::view(host, k),
        Page::Mail => mail::view(host, k),
        Page::Calendar => host.calendar_settings(k, &mut over_page),
        Page::Ai => ai::view(host, k, &mut over_page),
        Page::Shortcuts => shortcuts::view(host, k),
    };
    let body = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(space::MD)
        .child(row().w_full().px(widgets::dialog_inset(k)).child(tabs))
        .child(
            col()
                .key(scrolled(host.settings(), page))
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(widgets::dialog_body(k, content)),
        );
    Dialog::new("settings", "Settings")
        .width(WIDTH)
        .height(HEIGHT)
        .child(body)
        .open(true)
        .on_close(close::<H>)
        .build(k, layer);
    layer.extend(over_page);
    match page {
        Page::Accounts => accounts::overlay(host, k, layer),
        Page::Shortcuts => shortcuts::overlay(host, k, layer),
        Page::General | Page::Mail | Page::Calendar | Page::Ai => {}
    }
}
