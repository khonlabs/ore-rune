use ore_core::Address;

use super::*;

/// What a `mailto:` link to `email` asks for.
fn to(email: &str) -> Prefill {
    Prefill { to: vec![Address { name: String::new(), email: email.to_owned() }], ..Prefill::default() }
}

fn opening() -> Mail {
    Mail::Opening(Vec::new())
}

fn unopened() -> Unopened {
    Unopened { path: PathBuf::from("/home/me/Ore/Mail.sqlite"), why: "It is damaged.".to_owned() }
}

/// `mail` after `event`, and what it asks of the app.
fn after(mut mail: Mail, event: MailEvent) -> (Mail, MailEffect) {
    let effect = step(&mut mail, event);
    (mail, effect)
}

#[test]
fn the_disk_says_whether_the_mail_opened() {
    assert_eq!(after(opening(), MailEvent::Loaded), (Mail::Open, MailEffect::None));
    assert_eq!(after(opening(), MailEvent::Unopened(unopened())), (Mail::Unopened(unopened()), MailEffect::None));
    // A thread that stopped while the mail was open.
    assert_eq!(
        after(Mail::Open, MailEvent::Failed("Gone.".to_owned())),
        (Mail::Failed("Gone.".to_owned()), MailEffect::None)
    );
}

#[test]
fn a_file_that_couldnt_be_opened_is_opened_again() {
    assert_eq!(after(Mail::Unopened(unopened()), MailEvent::TryAgain), (opening(), MailEffect::Open(unopened().path)));
}

#[test]
fn a_file_another_ore_has_open_is_opened_again_and_never_set_aside() {
    let path = unopened().path;
    let in_use = Mail::InUse(path.clone());
    assert_eq!(after(opening(), MailEvent::InUse(path.clone())), (in_use.clone(), MailEffect::None));
    for event in [MailEvent::AskToStartOver, MailEvent::KeepFile, MailEvent::StartOver] {
        assert_eq!(after(in_use.clone(), event.clone()), (in_use.clone(), MailEffect::None), "{event:?}");
    }
    assert_eq!(after(in_use, MailEvent::TryAgain), (opening(), MailEffect::Open(path)));
}

#[test]
fn starting_over_waits_for_the_person_to_confirm() {
    let (asking, effect) = after(Mail::Unopened(unopened()), MailEvent::AskToStartOver);
    assert_eq!((&asking, effect), (&Mail::ConfirmingStartOver(unopened()), MailEffect::None));

    assert_eq!(after(asking.clone(), MailEvent::KeepFile), (Mail::Unopened(unopened()), MailEffect::None));
    assert_eq!(after(asking, MailEvent::StartOver), (opening(), MailEffect::StartOver(unopened().path)));
}

#[test]
fn a_choice_with_no_file_to_make_it_about_changes_nothing() {
    for mail in [opening(), Mail::Open, Mail::Failed("No folder.".to_owned())] {
        for event in [MailEvent::TryAgain, MailEvent::AskToStartOver, MailEvent::KeepFile, MailEvent::StartOver] {
            assert_eq!(after(mail.clone(), event.clone()), (mail.clone(), MailEffect::None), "{event:?}");
        }
    }
    // Starting over is only ever confirmed, never done straight from the failure.
    assert_eq!(after(Mail::Unopened(unopened()), MailEvent::StartOver), (Mail::Unopened(unopened()), MailEffect::None));
    assert_eq!(
        after(Mail::ConfirmingStartOver(unopened()), MailEvent::TryAgain),
        (Mail::ConfirmingStartOver(unopened()), MailEffect::None)
    );
}

#[test]
fn a_message_asked_for_while_the_mail_opens_is_written_once_it_has() {
    let (waiting, effect) = after(opening(), MailEvent::Write(Box::new(to("ploy@ore.example"))));
    assert_eq!((&waiting, effect), (&Mail::Opening(vec![to("ploy@ore.example")]), MailEffect::None));
    let (waiting, _) = after(waiting, MailEvent::Write(Box::new(to("pim@ore.example"))));

    let both = vec![to("ploy@ore.example"), to("pim@ore.example")];
    assert_eq!(after(waiting, MailEvent::Loaded), (Mail::Open, MailEffect::Write(both)), "in the order asked");
}

#[test]
fn a_message_asked_for_with_the_mail_open_is_written_at_once() {
    assert_eq!(
        after(Mail::Open, MailEvent::Write(Box::new(to("ploy@ore.example")))),
        (Mail::Open, MailEffect::Write(vec![to("ploy@ore.example")]))
    );
}

#[test]
fn a_message_asked_for_with_no_mail_to_write_from_is_dropped_and_the_person_told() {
    for mail in
        [Mail::Failed("No folder.".to_owned()), Mail::Unopened(unopened()), Mail::ConfirmingStartOver(unopened())]
    {
        assert_eq!(
            after(mail.clone(), MailEvent::Write(Box::new(to("ploy@ore.example")))),
            (mail, MailEffect::Unwritten)
        );
    }
    // The mail couldn't be opened after all: what waited for it goes with it.
    let waiting = Mail::Opening(vec![to("ploy@ore.example")]);
    assert_eq!(
        after(waiting.clone(), MailEvent::Unopened(unopened())),
        (Mail::Unopened(unopened()), MailEffect::Unwritten)
    );
    assert_eq!(
        after(waiting, MailEvent::Failed("No folder.".to_owned())),
        (Mail::Failed("No folder.".to_owned()), MailEffect::Unwritten)
    );
    // With nothing waiting there is nothing to say.
    assert_eq!(after(opening(), MailEvent::Unopened(unopened())), (Mail::Unopened(unopened()), MailEffect::None));
}
