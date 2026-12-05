use super::*;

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
    assert_eq!(after(Mail::Opening, MailEvent::Loaded), (Mail::Open, MailEffect::None));
    assert_eq!(after(Mail::Opening, MailEvent::Unopened(unopened())), (Mail::Unopened(unopened()), MailEffect::None));
    // A thread that stopped while the mail was open.
    assert_eq!(
        after(Mail::Open, MailEvent::Failed("Gone.".to_owned())),
        (Mail::Failed("Gone.".to_owned()), MailEffect::None)
    );
}

#[test]
fn a_file_that_couldnt_be_opened_is_opened_again() {
    assert_eq!(
        after(Mail::Unopened(unopened()), MailEvent::TryAgain),
        (Mail::Opening, MailEffect::Open(unopened().path))
    );
}

#[test]
fn starting_over_waits_for_the_person_to_confirm() {
    let (asking, effect) = after(Mail::Unopened(unopened()), MailEvent::AskToStartOver);
    assert_eq!((&asking, effect), (&Mail::ConfirmingStartOver(unopened()), MailEffect::None));

    assert_eq!(after(asking.clone(), MailEvent::KeepFile), (Mail::Unopened(unopened()), MailEffect::None));
    assert_eq!(after(asking, MailEvent::StartOver), (Mail::Opening, MailEffect::StartOver(unopened().path)));
}

#[test]
fn a_choice_with_no_file_to_make_it_about_changes_nothing() {
    for mail in [Mail::Opening, Mail::Open, Mail::Failed("No folder.".to_owned())] {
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
