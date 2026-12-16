use std::sync::Arc;
use std::sync::mpsc::Receiver;

use ore_core::document::Href;
use ore_core::{
    Account, AccountId, Address, Answer, Attachments, Body, Flags, Header, InlineImage, MailboxRole, MessageId,
    OutgoingAttachment, Provider, RemoteMailbox, RemoteMailboxId, RemoteRef, Scope, ServerError, Timestamp, fixture,
};
use ore_feature_composer::{self as composer, Request};
use ore_feature_workspace::Shows;
use ore_mime::text::plain_text;
use ore_sync::demo::DemoServer;
use rune::{Key, Runtime};

use crate::app::App;
use crate::app::sync::Providers;
use crate::testing::{
    begin_message, click, command, demo, press, reading, rows, sent_from, settle, shift_command, shows, texts, told,
    type_text, typing, window,
};

fn drafts(app: &App, mailbox: ore_core::MailboxId) -> Vec<MessageId> {
    app.store.messages_in(Scope::Mailbox(mailbox)).into_owned()
}

#[test]
fn add_and_command_n_open_composers_side_by_side_with_the_keyboard_in_to() {
    let (mut rt, woken) = window(demo());
    begin_message(&mut rt, &woken);
    assert!(rt.find("composer-1-page").is_some());
    assert!(typing(&mut rt), "the keyboard is in To");

    // ⌘N works from inside a composer too.
    press(&mut rt, Key::Text("n".to_owned()), command());
    settle(&mut rt, &woken);
    assert!(rt.find("composer-2-page").is_some());
    let drafts = |rt: &Runtime<App>| {
        let panes = rt.state.workspace.tab().panes().iter();
        panes.filter(|pane| matches!(pane.shows, Shows::Draft(_))).map(|pane| pane.shows).collect::<Vec<_>>()
    };
    assert_eq!(drafts(&rt), [Shows::Draft(1), Shows::Draft(2)], "each in a pane of its own");
}

#[test]
fn a_draft_is_kept_once_typing_pauses_and_when_the_window_closes() {
    let (mut rt, woken) = window(demo());
    let before = drafts(&rt.state, fixture::PERSONAL_DRAFTS).len();
    begin_message(&mut rt, &woken);
    type_text(&mut rt, "ploy@ore.example");
    assert_eq!(drafts(&rt.state, fixture::PERSONAL_DRAFTS).len(), before, "not while typing");
    rt.frame(1.0);
    assert_eq!(drafts(&rt.state, fixture::PERSONAL_DRAFTS).len(), before + 1, "kept once it paused");

    // Away in the top bar and back, the keyboard is where it was.
    let pane = rt.state.workspace.tab().pane_showing(Shows::Draft(1)).expect("its pane");
    click(&mut rt, &woken, &pane.key("minimize"));
    click(&mut rt, &woken, &pane.key("pill"));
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
fn the_reply_bar_stands_aside_for_an_answer_beside_it_alone() {
    let (app, open) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    rt.update(|app, _| {
        app.new_message();
    });
    settle(&mut rt, &woken);
    assert!(rt.presented("reader-bar").is_some(), "a message of its own answers nothing here");

    click(&mut rt, &woken, "reader-reply-all");
    assert!(rt.presented("reader-bar").is_none(), "its answer is being written beside it");

    rt.update(move |app, _| app.open_in_tab(open));
    settle(&mut rt, &woken);
    assert!(rt.presented("reader-bar").is_some(), "the answer is in the other tab");
}

#[test]
fn command_r_and_r_answer_the_open_message_while_nothing_takes_typing() {
    let (app, _) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    press(&mut rt, Key::Text("r".to_owned()), command());
    settle(&mut rt, &woken);
    assert!(rt.find("composer-1-page").is_some(), "⌘R replies");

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
fn a_forward_carries_the_files_of_the_message_it_forwards() {
    let (app, _) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    click(&mut rt, &woken, "reader-forward");
    assert!(shows(&rt, "Fwd: Re: ร่างดีไซน์หน้า Reader รอบสอง"));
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
    begin_message(&mut rt, &woken);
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
    std::fs::File::create(&film).unwrap().set_len(OutgoingAttachment::LARGEST + 1).unwrap();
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
    begin_message(&mut rt, &woken);
    let (x, y) = rt.find("composer-1-panel").unwrap();
    rt.drop_files(dropped, Some((x, y)));
    settle(&mut rt, &woken);

    assert!(shows(&rt, "agenda.txt"), "{:?}", texts(&rt));
    #[cfg(unix)]
    let unreadable = "Couldn’t read “pipe” and “Photos”, so they aren’t attached.";
    #[cfg(not(unix))]
    let unreadable = "Couldn’t read “Photos”, so it isn’t attached.";
    let said = format!("{unreadable} “film.mov” is too large to send by email, so it isn’t attached.");
    assert!(shows(&rt, &said), "{:?}", texts(&rt));
}

#[test]
fn notices_keep_clear_of_what_is_pressed_along_the_foot_of_a_composer() {
    let (mut rt, woken) = window(demo());
    begin_message(&mut rt, &woken);
    rt.update(|app, _| app.tell("Couldn’t keep your draft: disk full.".to_owned()));
    settle(&mut rt, &woken);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let [id] = told(&rt).iter().map(|(id, _)| *id).collect::<Vec<_>>()[..] else { panic!("one notice") };
    let notice = rt.presented(&format!("notice-{id}")).unwrap().0;
    let send = rt.presented("composer-1-send").unwrap().0;
    assert!(notice[1] + notice[3] <= send[1], "the notice {notice:?} ends over Send {send:?}");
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
    begin_message(&mut rt, &woken);
    assert_eq!(sent_from(&rt, 1), "Nok Chaiyo <nok@ore.example>", "Work's own Inbox shows");

    rt.update(|app, _| app.open_scope(Scope::AllInboxes));
    begin_message(&mut rt, &woken);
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
        in_reply_to: None,
        references: Vec::new(),
        thread_hint: None,
        size: None,
        attachments: Attachments::Unlisted { files: true },
        draft_id: None,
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

/// A server with an Inbox and a Trash, "Plans" in the Trash.
fn keeping_plans() -> DemoServer {
    let server = DemoServer::new(vec![
        RemoteMailbox::new(RemoteMailboxId::new("INBOX"), MailboxRole::Inbox, "INBOX"),
        RemoteMailbox::new(RemoteMailboxId::new("Trash"), MailboxRole::Trash, "Trash"),
    ]);
    server.put_whole(plans(), PLANS.as_bytes().to_vec());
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
    assert!(shows(&rt, "Re: Plans"));
    click(&mut rt, &woken, "composer-1-quoted");
    assert!(texts(&rt).iter().filter(|text| text.contains("the budget on the last")).count() >= 2, "shown and quoted");
    assert_eq!(server.calls(), before + 1, "downloaded once");
}
