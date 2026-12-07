//! Events listed under their days, as the schedule and the day beside the month and the year list
//! them: each one's time on that day, a dot of its colour, its title and place, a mark for a call
//! to join by video, and the person's answer.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::occurrence::Occurrence;
use ore_ui::{Scheme, icons, space};
use rune::{El, col, icon, row, text};

use crate::chips::{dot, label, title_text};
use crate::look::{Answer, FILL, Look};
use crate::when;

/// How wide an event's time is: room for "09:00 – 10:30" and "Until 23:30".
const TIME: f32 = 14.0 * space::GRID;
/// The mark of a call to join by video.
const VIDEO: f32 = 14.0;

/// `occurrence` listed under `day`, one of its days, read in `zone`. Its handler is the list's.
pub(crate) fn event(occurrence: &Occurrence, look: &Look, day: Date, zone: &TimeZone, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let (line, small) = (k.ty.ui, k.ty.small);
    // The time and the dot sit on the title's first line.
    let beside_title = |height: f32| (line.line_height - height).max(0.0) / 2.0;
    let mut words = col().grow(1.0).min_w(0.0).gap(2.0).child(title_text(look, line, k.c.text_base, 1));
    let location = occurrence.event.location.trim();
    if !location.is_empty() {
        words = words.child(text(location.to_owned()).font(small).color(k.c.text_muted).truncate());
    }
    let mut listed = row()
        .w_full()
        .items_start()
        .gap(space::SM)
        .padding(space::SM)
        .radius(k.radius.sm)
        .role("button")
        .label(label(occurrence, look, zone))
        .child(
            text(when::on_day(&occurrence.time, day, zone))
                .font(small)
                .color(k.c.text_muted)
                .w(TIME)
                .truncate()
                .mt(beside_title(small.line_height)),
        )
        .child(dot(look).mt(beside_title(space::SM)))
        .child(words);
    if occurrence.event.conference.as_ref().and_then(|call| call.video_link()).is_some() {
        let mark = icon(&icons::VIDEO, VIDEO).color(k.c.text_muted).help("Video call");
        listed = listed.child(mark.mt(beside_title(VIDEO)));
    }
    if let Some(answer) = answer(look.answer) {
        listed = listed.child(text(answer).font(small).color(k.c.text_muted).mt(beside_title(small.line_height)));
    }
    if look.picked {
        listed = listed.fill(look.tint.alpha(FILL));
    }
    k.interactive(listed.checked(look.picked).opacity(look.opacity()))
}

/// What a list says of the person's answer, when there is one to say.
fn answer(answer: Answer) -> Option<&'static str> {
    match answer {
        Answer::Awaiting => Some("Awaiting answer"),
        Answer::Maybe => Some("Maybe"),
        Answer::Declined => Some("Declined"),
        Answer::Confirmed => None,
    }
}
