use super::*;

const A: MessageId = MessageId(1);
const B: MessageId = MessageId(2);

fn source(text: &str) -> Result<Arc<[u8]>, String> {
    Ok(Arc::from(text.as_bytes()))
}

fn forwarding(sources: &mut Sources) {
    let names = vec!["Plans.eml".to_owned(), "Plans (2).eml".to_owned()];
    let effects = sources.step(Event::Asked { messages: vec![A, B], wanted: Wanted::Forward { names } });
    assert!(effects.is_empty());
}

#[test]
fn a_forward_waits_for_every_source_then_carries_each_as_a_message_file() {
    let mut sources = Sources::default();
    forwarding(&mut sources);
    assert!(sources.step(Event::Sourced(Sourced { message: B, source: source("b") })).is_empty(), "A is on its way");
    assert!(sources.waits_for(A) && !sources.waits_for(B));
    let effects = sources.step(Event::Sourced(Sourced { message: A, source: source("a") }));
    let [Effect::Forward { messages, files }] = &effects[..] else { panic!("{effects:?}") };
    assert_eq!(messages, &[A, B], "in the order asked");
    let names: Vec<&str> = files.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(names, ["Plans.eml", "Plans (2).eml"]);
    assert!(files.iter().all(|file| file.mime_type == "message/rfc822"));
    assert_eq!(&*files[0].data, b"a");
    assert!(sources.is_idle());
}

/// Forwarding a message that was sent never tells whoever gets it who else had it unseen, while the
/// person's own download keeps it.
#[test]
fn a_forward_leaves_the_bcc_behind_and_a_download_keeps_it() {
    let sent = "To: ann@example.com\r\nBcc: boss@example.com\r\nX-Ore-Draft-ID: 7f3a\r\n\r\nHi\r\n";
    let mut sources = Sources::default();
    let to = Destination::Chosen { path: "/tmp/plans.eml".into(), extension: None };
    let save = Wanted::Save { to, name: "Plans.eml".to_owned() };
    sources.step(Event::Asked { messages: vec![A], wanted: save });
    sources.step(Event::Asked { messages: vec![A], wanted: Wanted::Forward { names: vec!["Plans.eml".to_owned()] } });
    let effects = sources.step(Event::Sourced(Sourced { message: A, source: source(sent) }));
    let [Effect::Save { data: saved, .. }, Effect::Forward { files, .. }] = &effects[..] else { panic!("{effects:?}") };
    assert_eq!(&**saved, sent.as_bytes());
    assert_eq!(&*files[0].data, b"To: ann@example.com\r\n\r\nHi\r\n");
}

#[test]
fn a_source_not_to_be_had_is_said_and_the_rest_still_go() {
    let mut sources = Sources::default();
    forwarding(&mut sources);
    sources.step(Event::Sourced(Sourced { message: A, source: Err("No connection.".to_owned()) }));
    let effects = sources.step(Event::Sourced(Sourced { message: B, source: source("b") }));
    assert_eq!(effects.len(), 2, "{effects:?}");
    assert!(matches!(&effects[0], Effect::Forward { messages, .. } if messages == &[B]));
    assert_eq!(effects[1], Effect::Tell("Couldn’t forward “Plans.eml”. No connection.".to_owned()));

    forwarding(&mut sources);
    sources.step(Event::Sourced(Sourced { message: A, source: Err("Gone".to_owned()) }));
    let effects = sources.step(Event::Sourced(Sourced { message: B, source: Err("Gone".to_owned()) }));
    assert!(effects.iter().all(|effect| matches!(effect, Effect::Tell(_))), "nothing to forward: {effects:?}");
}

#[test]
fn one_source_serves_every_request_waiting_for_it() {
    let mut sources = Sources::default();
    let to = Destination::Chosen { path: "/tmp/plans.eml".into(), extension: None };
    let save = Wanted::Save { to: to.clone(), name: "Plans.eml".to_owned() };
    sources.step(Event::Asked { messages: vec![A], wanted: save });
    sources.step(Event::Asked { messages: vec![A], wanted: Wanted::Forward { names: vec!["Plans.eml".to_owned()] } });
    let effects = sources.step(Event::Sourced(Sourced { message: A, source: source("a") }));
    assert_eq!(effects.len(), 2);
    assert_eq!(effects[0], Effect::Save { name: "Plans.eml".to_owned(), data: Arc::from(&b"a"[..]), to });
    assert!(matches!(effects[1], Effect::Forward { .. }));
}

#[test]
fn a_message_file_is_named_for_its_subject_and_apart_from_the_others() {
    assert_eq!(
        file_names(&["Plans", "  ", "Plans", "plans"]),
        ["Plans.eml", "Message.eml", "Plans (2).eml", "plans (3).eml"]
    );
    assert!(!file_names(&["Q3/Q4: plans"])[0].contains('/'), "a name the disk takes");
}

/// Messages of one conversation share its subject, also one longer than a name may be.
#[test]
fn messages_of_one_long_subject_are_each_named_apart() {
    let subject = "ก".repeat(300);
    let names = file_names(&[&subject, &subject, &subject]);
    assert!(names[1].ends_with(" (2).eml") && names[2].ends_with(" (3).eml"), "{names:?}");
}
