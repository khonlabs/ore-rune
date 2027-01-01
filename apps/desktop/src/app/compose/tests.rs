use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use ore_core::document::{Href, RemoteContent};
use ore_core::{
    Account, AccountId, Action, Address, Answer, Attachments, Body, Flags, Header, InlineImage, MailIntent,
    MailboxRole, MessageId, OutgoingAttachment, OutgoingMessage, Prefill, Provider, RemoteMailbox, RemoteMailboxId,
    RemoteRef, Scope, ServerError, Timestamp, fixture,
};
use ore_feature_assistant::Drafted;
use ore_feature_composer::{self as composer, Request, Unattached};
use ore_feature_settings::Choice;
use ore_mime::builder::{Purpose, build};
use ore_mime::document::taken_up;
use ore_mime::message::ParsedMessage;
use ore_mime::text::plain_text;
use ore_sync::demo::DemoServer;
use ore_ui::format;
use rune::{Key, QuitReason, QuitResponse, Runtime};

use super::originals::Originals;
use crate::app::App;
use crate::app::fake_web::FakeWeb;
use crate::app::sync::Providers;
use crate::testing::{
    SERVED, click, command, demo, inbox_server, photograph, press, reading, rows, sent_from, served, settle,
    shift_command, shows, texts, told, type_text, typing, window,
};

/// The subject of the answer written under the conversation, as its card is named.
fn composed_subject(rt: &Runtime<App>) -> String {
    let card = rt.elements().into_iter().find(|element| element.key.as_deref() == Some("composer-1-inline"));
    card.and_then(|card| card.label).expect("an answer written under its conversation")
}

fn drafts(app: &App, mailbox: ore_core::MailboxId) -> Vec<MessageId> {
    app.store.messages_in(Scope::Mailbox(mailbox))
}

#[test]
fn the_new_message_button_and_command_n_open_composers_with_the_keyboard_in_to() {
    let (mut rt, woken) = window(demo());
    click(&mut rt, &woken, "new-message");
    assert!(rt.find("composer-1-page").is_some());
    assert!(typing(&mut rt), "the keyboard is in To");

    // ⌘N works from inside a composer too.
    press(&mut rt, Key::Text("n".to_owned()), command());
    settle(&mut rt, &woken);
    assert!(rt.find("composer-2-page").is_some());
    assert!(rt.find("composer-1-page").is_none(), "the first waits minimized");
}

#[test]
fn a_draft_is_kept_once_typing_pauses_and_when_the_window_closes() {
    let (mut rt, woken) = window(demo());
    let before = drafts(&rt.state, fixture::PERSONAL_DRAFTS).len();
    click(&mut rt, &woken, "new-message");
    type_text(&mut rt, "ploy@ore.example");
    assert_eq!(drafts(&rt.state, fixture::PERSONAL_DRAFTS).len(), before, "not while typing");
    rt.frame(1.0);
    assert_eq!(drafts(&rt.state, fixture::PERSONAL_DRAFTS).len(), before + 1, "kept once it paused");

    click(&mut rt, &woken, "composer-1-title-bar");
    click(&mut rt, &woken, "composer-1-title-bar");
    type_text(&mut rt, ", nok@ore.example");
    rt.update(|app, tx| app.close(tx));
    let kept = drafts(&rt.state, fixture::PERSONAL_DRAFTS);
    let to: Vec<String> = kept
        .iter()
        .filter_map(|id| rt.state.store.message(*id))
        .flat_map(|m| m.to.iter().map(|a| a.email.clone()))
        .collect();
    assert!(to.contains(&"nok@ore.example".to_owned()), "what was typed last is kept as the window goes: {to:?}");
}

#[test]
fn quitting_asks_about_a_message_kept_nowhere_before_it_is_lost() {
    // The account it goes from has an Inbox alone: there is no Drafts to keep it in.
    let (mut rt, woken) = window(served(&inbox_server()));
    settle(&mut rt, &woken);
    let plans = Prefill { account: Some(SERVED), subject: "Plans for Friday".to_owned(), ..Prefill::default() };
    rt.update(|app, _| app.write(plans));
    settle(&mut rt, &woken);
    rt.update(|app, _| app.settings.open());
    settle(&mut rt, &woken);

    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    settle(&mut rt, &woken);
    assert!(!rt.state.settings.is_open(), "nothing covers what it asks");
    click(&mut rt, &woken, "composer-1-close-cancel");
    assert!(shows(&rt, "Plans for Friday") && !rt.quitted(), "Ore stays, and so does the message");

    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer, "it asks again");
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "composer-1-close-confirm");
    assert!(rt.state.dock.is_empty());
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Quit, "with nothing left to lose");
}

#[test]
fn a_reply_quotes_the_open_message_once_the_disk_has_read_it() {
    let (app, _) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    click(&mut rt, &woken, "reader-reply-all");
    assert!(rt.find("composer-1-page").is_some(), "settled, it has started");
    assert!(shows(&rt, "Re: ร่างดีไซน์หน้า Reader รอบสอง"));
    assert!(!shows(&rt, "Ploy Srisuk wrote:"), "its quote waits behind three dots, as Gmail's does");
    click(&mut rt, &woken, "composer-1-quoted");
    assert!(shows(&rt, "Ploy Srisuk wrote:"), "it quotes the message: {:?}", texts(&rt));
}

#[test]
fn an_email_the_assistant_wrote_goes_from_the_account_the_window_shows_as_a_new_message_does() {
    let (app, _) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    rt.update(|app, tx| app.write_drafted(Drafted::New, "Khao soi on Friday?".to_owned(), tx.clock()));
    settle(&mut rt, &woken);
    let work = rt.state.store.account(fixture::WORK).unwrap().address();
    assert_eq!(sent_from(&rt, 1), work.to_string());
}

/// The messages the reader shows of the conversation it shows, by the key of each one's card.
fn cards(rt: &Runtime<App>) -> Vec<MessageId> {
    let of = |key: &str| key.strip_prefix("reader-message-")?.parse().ok().map(MessageId);
    rt.elements().iter().filter(|element| !element.exiting).filter_map(|element| of(element.key.as_deref()?)).collect()
}

#[test]
fn an_answer_kept_while_it_is_written_shows_once_in_its_conversation() {
    let (app, _) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    let before = cards(&rt);
    let kept = drafts(&rt.state, fixture::WORK_DRAFTS).len();
    click(&mut rt, &woken, "reader-reply");
    type_text(&mut rt, "On it.");
    rt.frame(1.0);
    settle(&mut rt, &woken);
    assert_eq!(drafts(&rt.state, fixture::WORK_DRAFTS).len(), kept + 1, "kept once it paused");
    assert_eq!(cards(&rt), before, "the composer is where it shows: no card of its own beside it");
}

#[test]
fn a_draft_whose_answered_message_went_to_the_trash_shows_as_any_draft_does() {
    let (app, answered) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    let kept = drafts(&rt.state, fixture::WORK_DRAFTS);
    click(&mut rt, &woken, "reader-reply");
    type_text(&mut rt, "On it.");
    rt.frame(1.0);
    settle(&mut rt, &woken);
    let draft = drafts(&rt.state, fixture::WORK_DRAFTS).into_iter().find(|id| !kept.contains(id)).expect("kept");

    rt.update(|app, _| {
        app.perform(MailIntent::one(Action::Trash, answered));
        app.open_scope(Scope::Mailbox(fixture::WORK_DRAFTS));
        app.open_message(draft);
    });
    settle(&mut rt, &woken);
    assert!(rt.find("composer-1-inline").is_none(), "what it answers isn't here to write it under");
    assert!(cards(&rt).contains(&draft), "so the draft itself shows");
    click(&mut rt, &woken, "reader-edit-draft");
    assert!(rt.find("composer-1-panel").is_some(), "and going on with it brings its composer to the corner");
}

#[test]
fn a_reply_to_mail_written_in_html_alone_keeps_the_levels_of_what_it_quoted() {
    let (app, open) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    let html = "<p>Noon works.</p><blockquote>Lunch on Friday?<blockquote>Shall we meet?</blockquote></blockquote>";
    let body = Body { html: Some(html.to_owned()), plain: plain_text(html), ..Body::default() };
    rt.update(|app, _| app.store.set_body(open, body).unwrap());
    settle(&mut rt, &woken);

    click(&mut rt, &woken, "reader-reply");
    click(&mut rt, &woken, "composer-1-quoted");
    assert!(shows(&rt, "Noon works."), "shown as it was written: {:?}", texts(&rt));
    let writing = rt.state.dock.enclosures().map(|(_, enclosure)| enclosure.text()).next().expect("it quotes");
    assert!(writing.contains("\n>> Lunch on Friday?\n"), "its text, as the message's text part goes: {writing}");
    assert!(writing.contains("\n>>> Shall we meet?"), "each level it quoted stays a level deeper");
}

#[test]
fn option_command_r_and_shift_command_f_answer_the_open_message_while_nothing_takes_typing() {
    let (app, _) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    press(&mut rt, Key::Text("r".to_owned()), command());
    settle(&mut rt, &woken);
    assert!(rt.find("composer-1-page").is_none(), "⌘R gets new mail, and answers nothing");
    press(&mut rt, Key::Text("r".to_owned()), rune::Mods { alt: true, ..command() });
    settle(&mut rt, &woken);
    assert!(rt.find("composer-1-page").is_some(), "⌥⌘R replies");

    // Typing in the composer is typing, not a key of the window's.
    type_text(&mut rt, "f");
    assert!(rt.find("composer-2-page").is_none());

    rt.update(|app, _| app.dock = ore_feature_composer::Dock::default());
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Text("f".to_owned()), shift_command());
    settle(&mut rt, &woken);
    assert!(shows(&rt, "Forwarded message"), "⇧⌘F forwards");
}

#[test]
fn what_is_typed_as_a_reply_opens_is_written_in_it_and_acts_on_no_mail() {
    let (app, open) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    let filed = |rt: &Runtime<App>| rt.state.store.messages_in(Scope::Mailbox(fixture::WORK_INBOX)).contains(&open);
    // Before the disk has read what it quotes: each of these letters acts on the mail otherwise.
    press(&mut rt, Key::Text("r".to_owned()), rune::Mods::default());
    for letter in ["e", "c", "s"] {
        press(&mut rt, Key::Text(letter.to_owned()), rune::Mods::default());
    }
    settle(&mut rt, &woken);
    assert!(filed(&rt), "not archived");
    rt.update(|app, _| composer::leave_all(app));
    let says = |id: &MessageId| rt.state.store.draft(*id).is_some_and(|draft| draft.text.starts_with("ecs"));
    assert!(drafts(&rt.state, fixture::WORK_DRAFTS).iter().any(says), "all of it is in the reply");
}

#[test]
fn a_forward_carries_the_files_of_the_message_it_forwards() {
    let (app, _) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    click(&mut rt, &woken, "reader-forward");
    assert!(rt.find("composer-1-inline").is_some(), "under the message it forwards");
    assert_eq!(composed_subject(&rt), "Fwd: Re: ร่างดีไซน์หน้า Reader รอบสอง");
    assert!(shows(&rt, "reader-states.png"), "its file is attached: {:?}", texts(&rt));
}

#[test]
fn a_forward_shows_the_message_it_forwards_as_it_was_written_with_its_pictures() {
    let (app, open) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    let html = r#"<p>The <b>new</b> reader, as drawn:</p><p><img src="cid:Sketch@ore" alt="Sketch"></p>"#;
    let sketch = InlineImage {
        content_id: "sketch@ore".to_owned(),
        mime_type: "image/svg+xml".to_owned(),
        data: Arc::from(&br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"/>"#[..]),
    };
    let body = Body { html: Some(html.to_owned()), plain: plain_text(html), images: vec![sketch], ..Body::default() };
    rt.update(|app, _| app.store.set_body(open, body).unwrap());
    settle(&mut rt, &woken);

    click(&mut rt, &woken, "reader-forward");
    assert!(rt.find("composer-1-enclosed-body").is_some(), "drawn as the reader draws it: {:?}", texts(&rt));
    assert!(shows(&rt, "The new reader, as drawn:"));
    assert!(rt.find("composer-1-enclosed-picture-0").is_some(), "with the picture it shows");
    let composer = rt.state.dock.enclosures().map(|(id, _)| id).next().expect("a forward encloses");
    let drawn = rt.state.bodies.enclosed_picture(composer, ore_core::document::SourceId(0));
    assert!(matches!(drawn, ore_feature_reader::Picture::Loaded(image) if image.is_ready()));

    rt.update(|app, _| app.dock = ore_feature_composer::Dock::default());
    settle(&mut rt, &woken);
    assert!(rt.state.bodies.enclosed_page(composer).is_none(), "let go once no composer shows it");
}

#[test]
fn what_a_forward_encloses_loads_from_the_web_only_where_reading_it_does() {
    let logo = "https://x.example/logo.svg";
    let web = Arc::new(FakeWeb::with(logo, br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"/>"#));
    let mut app = App::demo(web.clone(), None);
    app.open_scope(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let open = rows(&app)[0];
    app.open_message(open);
    let (mut rt, woken) = window(app);
    let html = format!(r#"<p>As we ship it:</p><p><img src="{logo}" alt="Logo"></p>"#);
    let body = Body { html: Some(html.clone()), plain: plain_text(&html), ..Body::default() };
    rt.update(|app, _| app.store.set_body(open, body).unwrap());
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "reader-forward");
    let composer = rt.state.dock.enclosures().map(|(id, _)| id).next().expect("a forward encloses");
    let loaded = |rt: &Runtime<App>| {
        let picture = rt.state.bodies.enclosed_picture(composer, ore_core::document::SourceId(0));
        matches!(picture, ore_feature_reader::Picture::Loaded(_))
    };
    assert!(!loaded(&rt) && web.asked().is_empty(), "the person hasn't let it");

    rt.update(|app, _| {
        app.make_choice(Choice::RemoteContent(RemoteContent::Load));
        app.store.apply(&MailIntent::one(Action::MarkJunk, open), format::now()).unwrap();
    });
    settle(&mut rt, &woken);
    assert!(!loaded(&rt) && web.asked().is_empty(), "nor does mail in Junk load them on its own");

    rt.update(|app, _| {
        app.store.apply(&MailIntent::one(Action::MoveToInbox, open), format::now()).unwrap();
    });
    settle(&mut rt, &woken);
    assert!(loaded(&rt), "in the composer already open too");
}

/// Whether element `key` stands in what shows of the page of `open`, once what moves has come to
/// rest.
fn shows_on_the_page(rt: &mut Runtime<App>, open: MessageId, key: &str) -> bool {
    for _ in 0..120 {
        rt.frame(1.0 / 60.0);
    }
    let rect = |key: &str| {
        let element = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key));
        element.unwrap_or_else(|| panic!("no {key}")).rect
    };
    let ([_, top, _, height], [_, at, _, tall]) = (rect(&format!("reader-{}", open.0)), rect(key));
    top <= at && at + tall <= top + height
}

#[test]
fn a_forward_of_a_long_message_shows_whom_it_goes_to_not_its_end() {
    let (app, open) = reading(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "reader-forward");
    assert!(shows_on_the_page(&mut rt, open, "composer-1-to"));
    assert!(shows_on_the_page(&mut rt, open, "composer-1-body"));
}

#[test]
fn an_answer_asked_for_before_the_message_is_read_shows_once_it_is() {
    for answer in [Answer::Reply, Answer::Forward] {
        let (mut app, open) = reading(Scope::Mailbox(fixture::PERSONAL_INBOX));
        assert!(composer::open(&mut app, Request::Answer(open, answer)));
        let (mut rt, woken) = window(app);
        settle(&mut rt, &woken);
        assert!(shows_on_the_page(&mut rt, open, "composer-1-body"), "{answer:?}");
    }
}

#[test]
fn a_draft_written_elsewhere_opens_from_the_reader_and_the_list() {
    let (app, draft) = reading(Scope::Mailbox(fixture::WORK_DRAFTS));
    let (mut rt, woken) = window(app);
    assert!(rt.find("reader-reply").is_none(), "a draft is gone on with, not answered");
    click(&mut rt, &woken, "reader-edit-draft");
    assert!(rt.find("composer-1-page").is_some());
    assert!(shows(&rt, "Outbox design"));
    assert!(shows(&rt, "every send gets an id before it leaves"), "its text, read from the disk");

    // Asking again brings that composer forward rather than opening another.
    rt.click(&format!("message-{}", draft.0));
    rt.click(&format!("message-{}", draft.0));
    settle(&mut rt, &woken);
    assert!(rt.find("composer-2-panel").is_none());
}

#[test]
fn a_draft_begun_in_gmail_goes_on_with_its_formatting_its_pictures_and_what_it_quotes() {
    let (app, draft) = reading(Scope::Mailbox(fixture::WORK_DRAFTS));
    let (mut rt, woken) = window(app);
    let picture = |content_id: &str| InlineImage {
        content_id: content_id.to_owned(),
        mime_type: "image/svg+xml".to_owned(),
        data: Arc::from(&br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"/>"#[..]),
    };
    let html = concat!(
        r#"<div dir="ltr">As <b>drawn</b>: <img src="cid:Sketch@ore" alt="Sketch"></div><br>"#,
        r#"<div class="gmail_quote"><div dir="ltr" class="gmail_attr">On Mon, Ploy wrote:<br></div>"#,
        r#"<blockquote class="gmail_quote"><p>Shall we <i>meet</i>? <img src="cid:logo@ore"></p></blockquote></div>"#,
    );
    let images = vec![picture("sketch@ore"), picture("logo@ore")];
    let body = Body { html: Some(html.to_owned()), plain: plain_text(html), images, ..Body::default() };
    rt.update(|app, _| app.store.set_body(draft, body).unwrap());
    settle(&mut rt, &woken);

    click(&mut rt, &woken, "reader-edit-draft");
    assert!(!shows(&rt, "Some Formatting Not Kept"), "{:?}", texts(&rt));
    click(&mut rt, &woken, "composer-1-quoted");
    assert!(shows(&rt, "Shall we meet?"), "quoted as it was written: {:?}", texts(&rt));
    click(&mut rt, &woken, "composer-1-body");
    type_text(&mut rt, " Now.");
    click(&mut rt, &woken, "composer-1-close");
    let kept = rt.state.store.draft(draft).expect("kept in its place").clone();
    let sent = kept.filed(rt.state.store.account(kept.account).unwrap());
    let built = build(&sent, Purpose::Draft, fixture::stamp(fixture::DAY0));
    let filed = ParsedMessage::parse(&built.bytes()).content().body;
    let html = filed.html.as_deref().expect("written with formatting");
    for part in ["<b>drawn</b>", "cid:sketch@ore", "On Mon, Ploy wrote:", "<i>meet</i>", "cid:logo@ore"] {
        assert!(html.contains(part), "{part} in {html}");
    }
    let again = taken_up(&filed, &HashSet::new());
    assert_eq!((&again.text, &again.formatting), (&kept.text, &kept.formatting), "read on another device");
    assert_eq!(again.pictures, kept.pictures);
    assert_eq!(again.enclosure.map(|quote| quote.images), kept.enclosure.map(|quote| quote.images));
}

#[test]
fn what_is_typed_as_a_draft_written_elsewhere_opens_acts_on_no_mail() {
    let (app, draft) = reading(Scope::Mailbox(fixture::WORK_DRAFTS));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    let kept = drafts(&rt.state, fixture::WORK_DRAFTS);
    rt.update(|app, _| {
        composer::open(app, Request::Edit(draft));
        // Its server takes its time: what the disk reads of it is for no one.
        app.originals = Originals::default();
    });
    rt.frame(1.0 / 60.0);
    // Each of these acts on the chosen message otherwise, the draft itself.
    for key in [Key::Text("s".to_owned()), Key::Text("c".to_owned()), Key::Backspace] {
        press(&mut rt, key, rune::Mods::default());
    }
    assert!(!rt.state.store.message(draft).unwrap().is_flagged());
    assert_eq!(drafts(&rt.state, fixture::WORK_DRAFTS), kept, "nor is it thrown away");
    assert!(rt.find("composer-2-page").is_none(), "nor another message started");

    press(&mut rt, Key::Text("n".to_owned()), command());
    assert!(rt.find("composer-2-page").is_some(), "the window's chords work from there");
}

#[test]
fn discarding_a_draft_takes_it_out_of_drafts_and_the_list() {
    let (app, draft) = reading(Scope::Mailbox(fixture::WORK_DRAFTS));
    let (mut rt, woken) = window(app);
    click(&mut rt, &woken, "reader-edit-draft");
    press(&mut rt, Key::Backspace, shift_command());
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "composer-1-discard-confirm");
    assert!(rt.state.store.message(draft).is_none(), "gone for good");
    assert!(!rows(&rt.state).contains(&draft));
    assert!(rt.find("composer-1-panel").is_none());
}

#[test]
fn files_dropped_on_a_composer_are_read_off_the_window_thread_and_attached() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("agenda.txt");
    std::fs::write(&path, "10:00 design review").unwrap();
    let (mut rt, woken) = window(demo());
    click(&mut rt, &woken, "new-message");
    let (x, y) = rt.find("composer-1-panel").unwrap();
    rt.drop_files(vec![path, folder.path().join("missing.pdf")], Some((x, y)));
    settle(&mut rt, &woken);
    assert!(shows(&rt, "agenda.txt"));
    assert!(shows(&rt, "Couldn’t read “missing.pdf”, so it isn’t attached."), "{:?}", texts(&rt));
}

#[test]
fn what_is_no_file_or_too_large_to_send_is_said_and_holds_nothing_up() {
    let folder = tempfile::tempdir().unwrap();
    let photos = folder.path().join("Photos");
    std::fs::create_dir(&photos).unwrap();
    // As large as it says, without taking the room.
    let film = folder.path().join("film.mov");
    std::fs::File::create(&film).unwrap().set_len(OutgoingMessage::MOST_FILES + 1).unwrap();
    let agenda = folder.path().join("agenda.txt");
    std::fs::write(&agenda, "10:00 design review").unwrap();
    let dropped = vec![photos, film, agenda];
    // A pipe never ends: reading it would hold the whole batch up for good.
    #[cfg(unix)]
    let dropped: Vec<_> = {
        let pipe = folder.path().join("pipe");
        assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
        std::iter::once(pipe).chain(dropped).collect()
    };
    let (mut rt, woken) = window(demo());
    click(&mut rt, &woken, "new-message");
    let (x, y) = rt.find("composer-1-panel").unwrap();
    rt.drop_files(dropped, Some((x, y)));
    settle(&mut rt, &woken);

    assert!(shows(&rt, "agenda.txt"), "{:?}", texts(&rt));
    #[cfg(unix)]
    let unreadable = "Couldn’t read “pipe”, so it isn’t attached. ";
    #[cfg(not(unix))]
    let unreadable = "";
    let said = format!(
        "{unreadable}“Photos” is a folder. Compress it, then attach the .zip. “film.mov” would take the message past \
         150 MB, the most any mail service takes, so it isn’t attached."
    );
    assert!(shows(&rt, &said), "{:?}", texts(&rt));
}

/// Reads as [`attaching::read_file`](super::attaching) does, but for `film.mov`, which is on a server that
/// stopped answering.
fn from_far_away(path: &Path, _: u64) -> Result<OutgoingAttachment, Unattached> {
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    if name == "film.mov" {
        loop {
            std::thread::park();
        }
    }
    Ok(OutgoingAttachment::read(name, Arc::from(&b"10:00 design review"[..])))
}

#[test]
fn stopping_a_file_that_hangs_lets_those_behind_it_come() {
    let (mut rt, woken) = window(demo());
    rt.state.attaching.reader = from_far_away;
    click(&mut rt, &woken, "new-message");
    let at = rt.find("composer-1-panel");
    rt.drop_files(["film.mov", "agenda.txt"].map(PathBuf::from).to_vec(), at);
    rt.frame(1.0 / 60.0);
    let coming = |rt: &Runtime<App>| -> Vec<String> {
        let shown = rt.elements().into_iter().filter(|element| !element.exiting);
        shown.filter_map(|element| element.label).filter(|label| label.starts_with("Attaching ")).collect()
    };
    assert_eq!(coming(&rt), ["Attaching film.mov", "Attaching agenda.txt"]);

    let stop = rt.elements().into_iter().find(|element| element.label.as_deref() == Some("Stop Attaching film.mov"));
    rt.click(&stop.and_then(|stop| stop.key).expect("a way to stop it"));
    settle(&mut rt, &woken);
    assert_eq!(coming(&rt), [""; 0]);
    assert!(rt.find("composer-1-file-0").is_some(), "attached: {:?}", texts(&rt));
}

/// Reads the file at `path` once it is there, as one far away comes in the end.
fn once_there(path: &Path, _: u64) -> Result<OutgoingAttachment, Unattached> {
    while !path.exists() {
        std::thread::sleep(Duration::from_millis(1));
    }
    Ok(OutgoingAttachment::read("film.mov".to_owned(), Arc::from(&b"film"[..])))
}

#[test]
fn quitting_waits_for_a_message_sent_whose_file_is_on_its_way_and_goes_on_once_it_went() {
    let folder = tempfile::tempdir().unwrap();
    let film = folder.path().join("film.mov");
    let (mut rt, woken) = window(demo());
    let before = rt.state.store.outbox().count();
    rt.state.attaching.reader = once_there;
    click(&mut rt, &woken, "new-message");
    type_text(&mut rt, "ploy@ore.example,");
    let at = rt.find("composer-1-panel");
    rt.drop_files(vec![film.clone()], at);
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Enter, command());
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    rt.frame(1.0 / 60.0);
    assert!(shows(&rt, "Sending your message before quitting…"), "{:?}", texts(&rt));
    assert!(rt.core_mut().take_quit_consent().is_none());

    std::fs::write(&film, "film").unwrap();
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "composer-1-send-anyway-confirm");
    let sent = rt.state.store.outbox().last().expect("it went");
    assert_eq!((rt.state.store.outbox().count(), sent.draft.files.len()), (before + 1, 1));
    let asked = rt.core_mut().take_quit_consent().map(|asked| format!("{asked:?}"));
    assert!(asked.is_some_and(|asked| asked.starts_with("Request")), "quitting goes on, to wait for what is sent");
}

#[test]
fn files_are_attached_only_as_far_as_a_message_can_carry_them_together() {
    let folder = tempfile::tempdir().unwrap();
    let films = [1, 2, 3].map(|n| folder.path().join(format!("film-{n}.mov")));
    for film in &films {
        std::fs::File::create(film).unwrap().set_len(OutgoingMessage::MOST_FILES / 5 * 2).unwrap();
    }
    let (mut rt, woken) = window(demo());
    click(&mut rt, &woken, "new-message");
    let at = rt.find("composer-1-panel");
    rt.drop_files(films.to_vec(), at);
    settle(&mut rt, &woken);
    let said =
        "“film-3.mov” would take the message past 150 MB, the most any mail service takes, so it isn’t attached.";
    assert!(shows(&rt, said), "{:?}", texts(&rt));
    assert!(rt.find("composer-1-file-1").is_some() && rt.find("composer-1-file-2").is_none());
}

#[test]
fn what_only_calls_itself_a_picture_is_attached_not_set_among_the_words() {
    let folder = tempfile::tempdir().unwrap();
    let photo = folder.path().join("IMG_2031.jpg");
    std::fs::write(&photo, b"\0\0\0\x24ftypheic\0\0\0\0mif1heic").unwrap();
    let (mut rt, woken) = window(demo());
    click(&mut rt, &woken, "new-message");
    let at = rt.find("composer-1-body");
    rt.drop_files(vec![photo], at);
    settle(&mut rt, &woken);
    assert_eq!(rt.state.dock.pictures().count(), 0, "a HEIC photograph under a JPEG’s name shows in no mail");
    assert!(rt.find("composer-1-file-0").is_some());
}

#[test]
fn notices_keep_clear_of_the_composer_in_the_corner() {
    let (mut rt, woken) = window(demo());
    click(&mut rt, &woken, "new-message");
    rt.update(|app, _| app.tell("Couldn’t keep your draft: disk full.".to_owned()));
    rt.frame(1.0 / 60.0);
    let [id] = told(&rt).iter().map(|(id, _)| *id).collect::<Vec<_>>()[..] else { panic!("one notice") };
    let notice = rt.presented(&format!("notice-{id}")).unwrap().0;
    let composer = rt.presented("composer-1-panel").unwrap().0;
    assert!(notice[0] + notice[2] <= composer[0], "the notice {notice:?} ends before the composer {composer:?}");
}

#[test]
fn a_mailto_link_in_a_message_opens_a_composer_filled_in_as_it_asks() {
    let (app, _) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    let link = Href::parse("mailto:ploy@ore.example?subject=Reader%20notes&body=Two%20things").unwrap();
    rt.update(|app, tx| app.open_link(&link, tx));
    settle(&mut rt, &woken);

    assert!(rt.find("composer-1-page").is_some(), "Ore writes it itself");
    assert!(shows(&rt, "Reader notes") && shows(&rt, "Two things"));
    assert!(told(&rt).is_empty(), "nothing went to the system: {:?}", told(&rt));
}

#[test]
fn a_new_message_goes_from_the_account_of_the_mailbox_shown_or_the_first() {
    let (mut rt, woken) = window(demo());
    rt.update(|app, _| app.open_scope(Scope::Mailbox(fixture::WORK_INBOX)));
    click(&mut rt, &woken, "new-message");
    assert_eq!(sent_from(&rt, 1), "Nok Chaiyo <nok@ore.example>", "Work's own Inbox shows");

    rt.update(|app, _| app.open_scope(Scope::AllInboxes));
    click(&mut rt, &woken, "new-message");
    assert_eq!(sent_from(&rt, 2), "Nok Chaiyo <nok@example.com>", "every account's mail shows");
}

#[test]
fn a_mailto_link_from_the_system_closes_settings_and_goes_from_the_account_of_the_mailbox_shown() {
    let (mut rt, woken) = window(demo());
    rt.update(|app, _| {
        app.open_scope(Scope::Mailbox(fixture::WORK_INBOX));
        app.settings.open();
    });
    rt.update(|app, tx| app.open_url("mailto:ploy@ore.example?subject=Lunch%20plans", tx));
    settle(&mut rt, &woken);

    assert!(!rt.state.settings.is_open(), "the composer doesn't sit behind Settings");
    assert!(rt.find("composer-1-page").is_some() && shows(&rt, "Lunch plans"));
    assert_eq!(sent_from(&rt, 1), "Nok Chaiyo <nok@ore.example>");
}

/// The account whose server has the message answered, beside the demo's own.
const SYNCED: AccountId = AccountId(3);

/// "Plans", whose body and file are on its server alone: in a Trash, where no one fetches mail
/// ahead, its file not listed (as Outlook lists none).
fn plans() -> Header {
    Header {
        reference: RemoteRef::new("plans"),
        mailboxes: vec![RemoteMailboxId::new("Trash")],
        from: Address::new("Ploy", "ploy@example.com"),
        to: vec![Address::new("Me", "me@demo.example")],
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: Vec::new(),
        subject: "Plans".to_owned(),
        preview: "The full plan is three pages".to_owned(),
        received: Timestamp::from_second(1_796_428_800).unwrap(),
        flags: Flags::empty(),
        message_id: Some("<plans@example.com>".to_owned()),
        original_message_id: None,
        in_reply_to: None,
        references: Vec::new(),
        thread_hint: None,
        size: None,
        attachments: Attachments::Unlisted { files: true },
        draft_id: None,
        version: None,
        revised: false,
        list_id: None,
        category: ore_core::Category::Primary,
    }
}

/// The whole of "Plans": more than its preview says, and a file.
const PLANS: &str = "Subject: Plans\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"cut\"\r\n\
\r\n\
--cut\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
The full plan is three pages long, the budget on the last.\r\n\
--cut\r\n\
Content-Type: application/pdf; name=\"plan.pdf\"\r\n\
Content-Disposition: attachment; filename=\"plan.pdf\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
JVBERi0xLjQK\r\n\
--cut--\r\n";

/// "Plans" as Apple Mail writes it: a page that shows a logo of its own, and a photo after it.
const ILLUSTRATED: &str = "Subject: Plans\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"cut\"\r\n\
\r\n\
--cut\r\n\
Content-Type: multipart/related; boundary=\"in\"\r\n\
\r\n\
--in\r\n\
Content-Type: text/html; charset=utf-8\r\n\
\r\n\
<p>The full plan</p><img src=\"cid:My%20Logo@x\">\r\n\
--in\r\n\
Content-Type: image/png; name=\"logo.png\"\r\n\
Content-ID: <My Logo@x>\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
iVBORw==\r\n\
--in--\r\n\
--cut\r\n\
Content-Type: image/jpeg; name=\"beach.jpg\"\r\n\
Content-Disposition: inline; filename=\"beach.jpg\"\r\n\
Content-ID: <Beach@x>\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
/9j/4AAQ\r\n\
--cut--\r\n";

/// A server with an Inbox and a Trash, "Plans" in the Trash.
fn keeping_plans() -> DemoServer {
    keeping(PLANS)
}

/// The same server, `source` the whole of "Plans".
fn keeping(source: &str) -> DemoServer {
    let server = DemoServer::new(vec![
        RemoteMailbox::new(RemoteMailboxId::new("INBOX"), MailboxRole::Inbox, "INBOX"),
        RemoteMailbox::new(RemoteMailboxId::new("Trash"), MailboxRole::Trash, "Trash"),
    ]);
    server.put_whole(plans(), source.as_bytes().to_vec());
    server
}

/// The demo with a third account kept up to date with `server`, its first pass done.
fn synced(server: &DemoServer) -> (Runtime<App>, Receiver<()>) {
    let mut app = demo().syncing_with(Box::new(Providers::default().serving(SYNCED, server)));
    app.store.add_account(Account::new(SYNCED, Provider::Demo, "me@demo.example", "Me"), Vec::new()).unwrap();
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    (rt, woken)
}

/// Answers "Plans" as `answer` says without showing it, as a notification's Reply does, and lets
/// the composer start.
fn answer_plans(rt: &mut Runtime<App>, woken: &Receiver<()>, answer: Answer) {
    let plans = rt.state.store.message_named(SYNCED, &RemoteRef::new("plans")).unwrap();
    rt.update(|app, _| assert!(composer::open(app, Request::Answer(plans, answer))));
    settle(rt, woken);
}

#[test]
fn a_reply_to_mail_whose_body_is_on_its_server_waits_for_it_and_quotes_it_whole() {
    let server = keeping_plans();
    let (mut rt, woken) = synced(&server);
    let before = server.calls();

    answer_plans(&mut rt, &woken, Answer::Reply);
    assert!(shows(&rt, "Re: Plans"));
    click(&mut rt, &woken, "composer-1-quoted");
    assert!(shows(&rt, "the budget on the last"), "all of it is quoted: {:?}", texts(&rt));
    assert!(!shows(&rt, "Reply Incomplete"));
    assert_eq!(server.calls(), before + 1, "downloaded once");
}

#[test]
fn a_forward_of_mail_on_its_server_carries_the_file_its_server_didnt_list() {
    let server = keeping_plans();
    let (mut rt, woken) = synced(&server);

    answer_plans(&mut rt, &woken, Answer::Forward);
    assert!(shows(&rt, "Fwd: Plans"));
    assert!(shows(&rt, "the budget on the last"));
    assert!(shows(&rt, "plan.pdf"), "its file is attached: {:?}", texts(&rt));
    assert!(!shows(&rt, "Forward Incomplete"));
}

#[test]
fn a_forward_carries_each_picture_once_in_its_page_or_as_a_file() {
    let server = keeping(ILLUSTRATED);
    let (mut rt, woken) = synced(&server);

    answer_plans(&mut rt, &woken, Answer::Forward);
    assert!(shows(&rt, "beach.jpg"), "the photo is a file of its own: {:?}", texts(&rt));
    assert!(!shows(&rt, "logo.png"), "what the page shows is not");
    let (_, enclosure) = rt.state.dock.enclosures().next().expect("a forward encloses");
    let html = "<p>The full plan</p><img src=\"cid:my=20logo@x\">";
    assert_eq!(enclosure.html.as_deref().map(str::trim), Some(html), "the photo is not in the page too");
    let named: Vec<&str> = enclosure.images.iter().map(|image| image.content_id.as_str()).collect();
    assert_eq!(named, ["my=20logo@x"], "under the name the page shows it by");
}

#[test]
fn a_forward_carries_a_file_under_the_name_its_sender_gave_it() {
    // Longer than a disk takes a name, in Thai's three bytes a letter.
    let name = format!("{}.pdf", "รายงานการประชุม".repeat(7));
    let server = keeping(&PLANS.replace("plan.pdf", &name));
    let (mut rt, woken) = synced(&server);

    answer_plans(&mut rt, &woken, Answer::Forward);
    type_text(&mut rt, "ploy@ore.example,");
    click(&mut rt, &woken, "composer-1-send");
    let sent = rt.state.store.outbox().find(|sent| sent.draft.subject == "Fwd: Plans").expect("sent");
    let names: Vec<&str> = sent.draft.files.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(names, [name]);
}

#[test]
fn a_forward_carries_the_pictures_of_a_page_too_deep_to_go_with_it_as_files() {
    let page = "<p>The full plan</p><img src=\"cid:My%20Logo@x\">";
    let deep = format!("{}{page}{}", "<div>".repeat(600), "</div>".repeat(600));
    let server = keeping(&ILLUSTRATED.replace(page, &deep));
    let (mut rt, woken) = synced(&server);

    answer_plans(&mut rt, &woken, Answer::Forward);
    assert_eq!(rt.state.dock.enclosures().count(), 0, "no page: it goes as text");
    assert!(shows(&rt, "logo.png") && shows(&rt, "beach.jpg"), "{:?}", texts(&rt));
}

#[test]
fn a_forward_of_mail_its_server_cant_give_says_its_files_arent_there_and_asks_before_it_goes() {
    let server = keeping_plans();
    let (mut rt, woken) = synced(&server);
    server.fail_with(Some(ServerError::Unavailable("No connection.".to_owned())));

    answer_plans(&mut rt, &woken, Answer::Forward);
    assert!(shows(&rt, "Forward Incomplete"));
    let said = "only its preview is included, and its files couldn’t be attached.";
    assert!(texts(&rt).iter().any(|text| text.contains(said)), "{:?}", texts(&rt));
    click(&mut rt, &woken, "composer-1-alert-ok");
    type_text(&mut rt, "ploy@ore.example,");
    let outgoing = rt.state.store.outbox().count();
    click(&mut rt, &woken, "composer-1-send");
    assert!(texts(&rt).iter().any(|text| text.contains("Send an incomplete forward?")), "{:?}", texts(&rt));
    assert_eq!(rt.state.store.outbox().count(), outgoing);
    click(&mut rt, &woken, "composer-1-send-anyway-confirm");
    assert_eq!(rt.state.store.outbox().count(), outgoing + 1, "the person said it may");
}

#[test]
fn an_answer_to_mail_its_server_cant_give_starts_from_its_preview_and_says_so() {
    let server = keeping_plans();
    let (mut rt, woken) = synced(&server);
    server.fail_with(Some(ServerError::Unavailable("No connection.".to_owned())));

    answer_plans(&mut rt, &woken, Answer::Reply);
    assert!(shows(&rt, "Re: Plans"), "it started all the same");
    assert!(shows(&rt, "Reply Incomplete"));
    click(&mut rt, &woken, "composer-1-alert-ok");
    click(&mut rt, &woken, "composer-1-quoted");
    assert!(shows(&rt, "The full plan is three pages") && !shows(&rt, "the budget on the last"), "its preview");
    assert!(rt.state.is_settled(), "nothing left on its way");
}

#[test]
fn a_message_opened_and_answered_at_once_downloads_once_for_both() {
    let server = keeping_plans();
    let (mut rt, woken) = synced(&server);
    let before = server.calls();
    let plans = rt.state.store.message_named(SYNCED, &RemoteRef::new("plans")).unwrap();
    let trash = rt.state.store.mailbox_with_role(SYNCED, MailboxRole::Trash).unwrap().id;

    rt.update(|app, _| {
        app.open_scope(Scope::Mailbox(trash));
        app.open_message(plans);
        assert!(composer::open(app, Request::Answer(plans, Answer::Reply)));
    });
    settle(&mut rt, &woken);
    assert_eq!(composed_subject(&rt), "Re: Plans");
    click(&mut rt, &woken, "composer-1-quoted");
    assert!(texts(&rt).iter().filter(|text| text.contains("the budget on the last")).count() >= 2, "shown and quoted");
    assert_eq!(server.calls(), before + 1, "downloaded once");
}

/// What Ore says a message comes to is what its builder makes of it, near enough to hold against what
/// a service takes.
#[test]
fn a_message_comes_to_what_it_is_said_to() {
    let file = |mime_type: &str, data: Vec<u8>| OutgoingAttachment {
        name: "a file".to_owned(),
        mime_type: mime_type.to_owned(),
        data: data.into(),
    };
    let mail = "Subject: Lunch\r\n\r\nFriday?\r\n".repeat(20_000);
    let message = OutgoingMessage {
        from: Address::new("Nok", "nok@ore.example"),
        to: vec![Address::new("Ploy", "ploy@ore.example")],
        subject: "แผนงานประจำเดือน".to_owned(),
        text: "ส่งแผนงานมาให้ครับ\n".repeat(2_000),
        attachments: vec![file("application/pdf", vec![7; 1_000_000]), file("message/rfc822", mail.into_bytes())],
        ..OutgoingMessage::default()
    };
    let built = build(&message, Purpose::Transmission, fixture::stamp(fixture::DAY0)).bytes().len() as f64;
    let said = message.sent_size() as f64;
    assert!((said / built - 1.0).abs() < 0.02, "said to be {said} bytes, it is {built}");
}

#[test]
fn a_photograph_off_a_camera_shows_among_the_words_it_was_dropped_on() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("DSC_0001.png");
    std::fs::write(&path, photograph(6000, 4000)).unwrap();
    let (mut rt, woken) = window(demo());
    click(&mut rt, &woken, "new-message");
    let message = rt.find("composer-1-body");
    rt.drop_files(vec![path], message);
    settle(&mut rt, &woken);
    let (composer, picture) = rt.state.dock.pictures().next().expect("set among its words");
    let shown = rt.state.bodies.drafted_picture(composer, &picture.content_id);
    let ore_feature_reader::Picture::Loaded(shown) = shown else { panic!("it is there") };
    assert_eq!(shown.wait(), Ok([2048, 1365]), "scaled down to what is drawn");
    assert_eq!(&picture.data[16..24], [6000u32.to_be_bytes(), 4000u32.to_be_bytes()].concat(), "and goes whole");
}
