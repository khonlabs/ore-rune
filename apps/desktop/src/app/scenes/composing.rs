//! Messages being written and on their way: drafts, and what the Outbox lists.

use jiff::SignedDuration;
use ore_core::formatting::{Mark, Marked};
use ore_core::later::SendLater;
use ore_core::outbox::Failure;
use ore_core::{
    AccountId, Address, Answer, Attachment, Draft, InlineImage, OutboxId, OutgoingAttachment, Phase, Prefill,
    RemoteRef, SaveOutcome, fixture, picture_label,
};
use ore_feature_composer::{self as composer, Request};
use ore_feature_reader as reader;
use ore_ui::format;

use super::{scene_outlook_account, scene_reading};
use crate::app::sync::demo;
use crate::app::{App, Notice, Quitting, stamp};

/// A draft open in its composer that has left Drafts since, sent from the person's phone say: the
/// composer asks whether to go on with it.
pub(super) fn draft_left(s: &mut App) {
    scene_reading(s, fixture::WORK_INBOX);
    let Some(draft) = scene_draft(s, "Quarterly plan", "Pim <pim@ore.example>") else { return };
    let id = draft.id.clone();
    let Some(kept) = s.save_draft(draft, None) else { return };
    composer::open(s, Request::Edit(kept));
    s.store.discard_draft(&id, None, format::now());
}

/// A message being written from an alias its account sends from no more.
pub(super) fn from_gone(s: &mut App) {
    scene_reading(s, fixture::WORK_INBOX);
    let Some(mut draft) = scene_draft(s, "Quarterly plan", "Pim <pim@ore.example>") else { return };
    draft.from = "sales@ore.example".to_owned();
    composer::go_on(s, draft, None);
}

/// A message that was scheduled, taken back to be changed.
pub(super) fn taken_back(s: &mut App) {
    scene_reading(s, fixture::WORK_INBOX);
    let Some(draft) = scene_draft(s, "Quarterly plan", "Pim <pim@ore.example>") else { return };
    composer::go_on(s, draft, Some(SendLater::MondayMorning.at(format::now(), &format::zone())));
}

/// A message that may have gone, taken out of the Outbox to be changed and sent again: the composer asks first.
pub(super) fn sent_again(s: &mut App) {
    scene_reading(s, fixture::WORK_INBOX);
    let Some(mut draft) = scene_draft(s, "Quarterly plan", "Pim <pim@ore.example>") else { return };
    draft.maybe_sent_as.push("quarterly-plan@ore.example".to_owned());
    composer::go_on(s, draft, None);
    composer::send(s);
}

/// A forward of a message with a file that is neither here nor to be had from its server.
pub(super) fn forward_incomplete(s: &mut App) {
    scene_reading(s, fixture::WORK_INBOX);
    let Some(open) = s.selection.open() else { return };
    let contract = Attachment {
        part: "9".to_owned(),
        name: "สัญญาเช่า 2570.pdf".to_owned(),
        mime_type: "application/pdf".to_owned(),
        size: 2_360_000,
        ..Attachment::default()
    };
    if let Err(err) = s.store.read_files(open, vec![contract]) {
        return s.report(err);
    }
    reader::answer(s, Answer::Forward);
}

/// A message being written with `count` files attached, the first of `step` bytes and each larger by that
/// than the one before.
pub(super) fn with_files(s: &mut App, count: usize, step: usize) {
    scene_reading(s, fixture::PERSONAL_INBOX);
    let names = [
        "รายงานการประชุมคณะกรรมการบริหารโครงการพัฒนาระบบสารสนเทศ ครั้งที่ 12 ประจำปี 2569.pdf",
        "Budget.xlsx",
        "IMG_2031.HEIC",
        "Quarterly plan and staffing for the Chiang Mai office, final (2).docx",
        "notes",
        "ใบเสนอราคา.pdf",
        "clip.mp4",
    ];
    let files = names.into_iter().cycle().take(count).enumerate();
    let files = files.map(|(n, name)| OutgoingAttachment::read(name.to_owned(), vec![0; step * (n + 1)].into()));
    let prefill = Prefill {
        to: vec![Address::new("Ploy Srisuk", "ploy@ore.example")],
        subject: "เอกสารประกอบการประชุม".to_owned(),
        body: "สวัสดีค่ะ\n\nส่งเอกสารตามที่คุยกันไว้นะคะ".to_owned(),
        ..Prefill::default()
    };
    composer::open_with_files(s, &prefill, files.collect());
}

/// A message being written with a picture among its words, as one pasted there stands.
pub(super) fn with_picture(s: &mut App) {
    scene_reading(s, fixture::WORK_INBOX);
    let OutgoingAttachment { name, mime_type, data } = fixture::picture();
    let label = picture_label(&name);
    let Some(mut draft) = scene_draft(s, "ร่างดีไซน์หน้า Reader รอบสอง", "Ploy Srisuk <ploy@ore.example>")
    else {
        return;
    };
    let Some(content_id) = draft.new_picture_ids().next() else { return };
    let says = "พลอยครับ\n\nเทียบกับรอบแรกแล้ว แบบนี้อ่านง่ายกว่าเยอะ\n";
    draft.text = format!("{says}{label}\nฝากดูระยะตรงหัวข้ออีกนิดนะครับ");
    let picture = Mark::Picture { id: content_id.clone(), width: Some(400) };
    draft.formatting.marks = vec![Marked { range: says.len()..says.len() + label.len(), mark: picture }];
    draft.pictures = vec![InlineImage { content_id, mime_type, data }];
    composer::go_on(s, draft, None);
}

/// A message from the work account to `to` about `subject`, for a scene.
pub(super) fn scene_draft(s: &mut App, subject: &str, to: &str) -> Option<Draft> {
    draft_from(s, fixture::WORK, subject, to)
}

/// A draft to `to` from `account`.
fn draft_from(s: &mut App, account: AccountId, subject: &str, to: &str) -> Option<Draft> {
    let id = s.new_draft_id();
    let account = s.store.account(account)?;
    let mut draft = Draft::start(id, &Prefill::default(), account);
    draft.to = to.to_owned();
    draft.subject = subject.to_owned();
    draft.text.insert_str(0, "Here it is, as we said.");
    Some(draft)
}

/// A reply just sent.
pub(super) fn sending(s: &mut App) {
    scene_reading(s, fixture::WORK_INBOX);
    if let Some(draft) = scene_draft(s, "Re: ร่างดีไซน์หน้า Reader รอบสอง", "Ploy Srisuk <ploy@ore.example>")
    {
        s.send(draft);
    }
}

/// Everything said of messages sent, at once: one can't go, one hasn't gone yet, one went, and one is on
/// its way.
pub(super) fn told_of(s: &mut App) {
    sending(s);
    let why = "Couldn’t send “Quarterly plan”. 550 5.1.1 pim@ore.example: no such user here.";
    s.notices.say(Notice::Unsent { said: why.to_owned(), reconnects: None });
    let why = "“สัญญาเช่าออฟฟิศ” hasn’t been sent yet. No connection. Ore keeps trying while it’s open.";
    s.notices.say(Notice::Late { message: OutboxId(8), why: why.to_owned() });
    let what = "Sent “Minutes of Monday’s stand-up, with what each team is to bring to the next one”".to_owned();
    s.notices.say(Notice::Sent { message: OutboxId(9), what, account: fixture::WORK, copy: None });
}

/// Ore quitting as a message is on its way, and saying so.
pub(super) fn quitting(s: &mut App) {
    scene_reading(s, fixture::WORK_INBOX);
    let Some(draft) = scene_draft(s, "Site photos, all 214", "Ploy Srisuk <ploy@ore.example>") else { return };
    let now = format::now();
    // Held longer than anyone looks at the scene.
    if let Err(err) = s.store.queue(draft, stamp(now), now + SignedDuration::from_hours(1)) {
        return s.report(err);
    }
    s.quitting = Quitting::Saying;
}

/// Ore quitting with messages that can't go yet, and asking whether to.
pub(super) fn quitting_unsent(s: &mut App) {
    scene_reading(s, fixture::WORK_INBOX);
    let now = format::now();
    for subject in ["Contract, signed", "Site photos, all 214"] {
        let Some(draft) = scene_draft(s, subject, "Ploy Srisuk <ploy@ore.example>") else { return };
        let queued = s.store.queue(draft, stamp(now), now);
        s.store.ask_due(now);
        let offline = Failure::Later("The Internet connection appears to be offline.".to_owned());
        match queued {
            Ok(id) => drop(s.store.not_delivered(id, offline, now + SignedDuration::from_hours(1))),
            Err(err) => return s.report(err),
        }
    }
    s.quitting = Quitting::Asking;
}

/// A file `name` of `size` bytes, holding nothing.
fn scene_file(name: &str, size: usize) -> OutgoingAttachment {
    OutgoingAttachment {
        name: name.to_owned(),
        mime_type: "application/octet-stream".to_owned(),
        data: vec![0; size].into(),
    }
}

/// Three messages sent whose first tries failed: refused, lost on the way with the contract it
/// carried, and turned back for now. Each with whether it may have arrived.
pub(super) fn scene_outbox(s: &mut App) -> Vec<(bool, OutboxId)> {
    let now = format::now();
    let tries = [
        (
            fixture::WORK,
            "Quarterly plan",
            "pim@ore.example",
            Vec::new(),
            Failure::Refused("550 5.1.1 pim@ore.example: no such user here.".to_owned()),
        ),
        (
            // Its server can't be asked what came of it.
            fixture::PERSONAL,
            "สัญญาเช่าออฟฟิศ",
            "Ploy Srisuk <ploy@ore.example>, anan@example.org",
            vec![scene_file("สัญญาเช่า 2570.pdf", 2_360_000)],
            Failure::Uncertain("The connection closed before the server answered.".to_owned()),
        ),
        (
            fixture::WORK,
            "Release notes 0.4",
            "team@ore.example",
            Vec::new(),
            Failure::Later("The server didn’t answer.".to_owned()),
        ),
    ];
    let mut sent = Vec::new();
    for (account, subject, to, files, failure) in tries {
        let Some(mut draft) = draft_from(s, account, subject, to) else { continue };
        draft.files = files;
        let stamp = stamp(now);
        match s.store.queue(draft, stamp, now) {
            Ok(id) => {
                s.store.ask_due(now);
                s.store.not_delivered(id, failure, now);
                let maybe_sent =
                    matches!(s.store.queued(id).map(|q| &q.phase), Some(Phase::Unsent { maybe_sent: true, .. }));
                sent.push((maybe_sent, id));
            }
            Err(err) => s.report(err),
        }
    }
    sent
}

/// A message sent from an Outlook account whose server never said whether it took it: Ore is finding
/// out.
pub(super) fn scene_unsettled(s: &mut App) {
    let now = format::now();
    let Some(outlook) = scene_outlook_account(s) else { return };
    let mut draft = Draft::start(s.new_draft_id(), &Prefill::default(), &outlook);
    draft.to = "Pim <pim@ore.example>".to_owned();
    draft.subject = "Offsite agenda".to_owned();
    match s.store.queue(draft, stamp(now), now) {
        Ok(id) => {
            s.store.ask_due(now);
            s.store.prepared(id, RemoteRef::new("offsite-agenda"), now);
            let lost = Failure::Uncertain("The connection closed before Outlook answered.".to_owned());
            s.store.not_delivered(id, lost, now);
        }
        Err(err) => s.report(err),
    }
}

/// A draft of the demo account's that its server refused to keep, as one too large to keep.
pub(super) fn scene_unsaved(s: &mut App) {
    let now = format::now();
    let id = s.new_draft_id();
    let Some(account) = s.store.account(demo::ACCOUNT) else { return };
    let mut draft = Draft::start(id, &Prefill::default(), account);
    draft.to = "Ploy Srisuk <ploy@ore.example>".to_owned();
    draft.subject = "Site photos, all 214".to_owned();
    draft.files = vec![scene_file("Site photos 1.zip", 14_200_000), scene_file("Site photos 2.zip", 12_900_000)];
    // Long enough ago for its upload to be due, which waits longer the larger the draft.
    let saved = stamp(now - SignedDuration::from_hours(1));
    if let Err(err) = s.store.save_draft(draft, None, saved) {
        return s.report(err);
    }
    let why = "552 5.3.4 The message is larger than the server keeps in Drafts.";
    for save in s.store.claim_saves(demo::ACCOUNT, now) {
        s.store.answer_save(&save, SaveOutcome::Refused(why.to_owned()), now);
    }
}
