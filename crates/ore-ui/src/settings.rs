//! How a page of settings is laid out: titled groups, each a card of rows, a row saying what the
//! setting is and does beside the control that changes it. Settings' own pages use it, and the
//! pages features hand Settings.

use crate::space;
use rune::{El, col, row, text};
use rune_kit::{Divider, Kit, SegmentedControl, Switch};

/// A titled group of settings: the rows in one card, a hairline between each.
pub fn section(k: &Kit, title: &str, rows: Vec<El>) -> El {
    let mut lines = col().w_full();
    for (at, setting) in rows.into_iter().enumerate() {
        if at > 0 {
            lines = lines.child(hairline(k).key(format!("line-{at}")));
        }
        lines = lines.child(setting);
    }
    col()
        .w_full()
        .gap(space::SM)
        .child(text(title).font(k.ty.small_medium).color(k.c.text_muted).px(space::MD))
        .child(card(k, lines))
        .key(format!("section-{title}"))
}

/// The card a group of settings lies in.
pub fn card(k: &Kit, content: El) -> El {
    col().w_full().radius(k.radius.md).border(1.0, k.c.border_muted).child(content)
}

/// A setting the person changes with a control of the kit's: its name, which its control goes by
/// too, and what it does. `key` is its control's.
pub struct Setting<'a> {
    pub key: &'a str,
    pub name: &'a str,
    pub detail: &'a str,
}

impl Setting<'_> {
    /// Turned `on` or off with a switch: `turn` is told which.
    pub fn switch<S: 'static>(self, k: &Kit, on: bool, turn: impl Fn(&mut S, bool) + 'static) -> El {
        let control = Switch::new(on).label(self.name).hide_label().on_toggle(move |s: &mut S| turn(s, !on)).build(k);
        self.row(k, control)
    }

    /// One of `all`, `chosen` for now, picked from their titles side by side: `pick` is told which.
    pub fn picker<S: 'static, T: Copy + PartialEq>(
        self,
        k: &Kit,
        all: &'static [T],
        title: fn(T) -> &'static str,
        chosen: T,
        pick: impl Fn(&mut S, T) + Clone + 'static,
    ) -> El {
        let titles: Vec<&str> = all.iter().map(|&one| title(one)).collect();
        let control = SegmentedControl::new(&titles, all.iter().position(|&one| one == chosen))
            .label(self.name)
            .fit()
            .on_pick(move |s: &mut S, picked, _| {
                if let Some(&one) = all.get(picked) {
                    pick(s, one);
                }
            })
            .build(k);
        self.row(k, control)
    }

    fn row(self, k: &Kit, control: El) -> El {
        setting(k, self.name, self.detail, control.key(self.key.to_owned()))
    }
}

/// A setting: its name, and what it does, beside the control that changes it.
pub fn setting(k: &Kit, name: &str, detail: &str, control: El) -> El {
    setting_with_detail(k, name, caption(k, detail, false), control)
}

/// Small words under a setting's name, or under the card it lies in: quiet ones, or, where it
/// `warns`, in the warning's colour.
pub fn caption(k: &Kit, words: impl Into<String>, warns: bool) -> El {
    text(words.into()).font(k.ty.caption()).color(if warns { k.c.warning.fg } else { k.c.text_muted }).wrap()
}

/// A setting with a [`caption`] of its own under its name, as a warning, or more than words there;
/// one with nothing to change for now has no control. It goes by its name among the others of its
/// card, so one that comes or goes leaves the rest as they are.
pub fn setting_with_detail(k: &Kit, name: &str, detail: El, control: impl Into<Option<El>>) -> El {
    row()
        .w_full()
        .gap(space::MD)
        .px(space::MD)
        .py(space::SM)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                // An address, or what a filter looks for, may be longer than the row and hold no space.
                .child(text(name).font(k.ty.ui).color(k.c.text_base).wrap_anywhere())
                .child(detail),
        )
        .children(control.into())
        .key(format!("setting-{name}"))
}

/// How thick the outline of a setting the person was sent to is: as a row a menu acts on.
const MARK: f32 = 2.0;

/// `setting`, outlined as the one the person was sent to, in its card's corners, for them to find it.
pub fn marked(k: &Kit, setting: El) -> El {
    setting.radius(k.radius.md).outline(MARK, -MARK, k.c.border_focus)
}

/// The hairline between two rows of a card, inset as the rows are.
fn hairline(k: &Kit) -> El {
    row().w_full().px(space::MD).child(Divider::horizontal().build(k))
}
