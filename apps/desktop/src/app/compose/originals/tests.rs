use ore_core::{MessageId, Missing, OutgoingAttachment};
use ore_feature_composer::{Enclosing, Original, Reads, Says};

/// The composers' ids are numbers here, in the order they opened.
type Originals = super::Originals<u64>;
type Effect = super::Effect<u64>;
type Event = super::Event<u64>;

const PLANS: MessageId = MessageId(7);
const OTHER: MessageId = MessageId(8);

/// What a message that says `text` says, read for an answer to it.
fn said(text: &str) -> Option<Says> {
    Some(Says::Enclosed(Enclosing { text: text.to_owned(), ..Enclosing::default() }))
}

/// What the disk reads of a message whose body is on this computer.
fn whole() -> Original {
    Original {
        says: said("The full plan is three pages long."),
        files: vec![OutgoingAttachment {
            name: "plan.pdf".to_owned(),
            mime_type: "application/pdf".to_owned(),
            data: b"%PDF".to_vec().into(),
        }],
        missing: Missing::Nothing,
    }
}

/// What the disk reads of a message whose body isn't: nothing of its text, nor of its files.
fn bodiless() -> Original {
    Original { missing: Missing::Named(vec!["plan.pdf".to_owned()]), ..Original::default() }
}

/// `originals` with `composer` opened on `message`, its files wanted.
fn opened(originals: &mut Originals, composer: u64, message: MessageId) {
    let effects = originals.step(Event::Open { composer, message, reads: Reads::Forwarded });
    assert_eq!(effects, [Effect::Read { composer, message, reads: Reads::Forwarded }], "the disk is asked first");
}

#[test]
fn a_message_on_this_computer_starts_its_composer_from_what_the_disk_read() {
    let composer = 1;
    let mut originals = Originals::default();
    opened(&mut originals, composer, PLANS);
    assert_eq!(originals.step(Event::Read(composer, whole())), [Effect::Start(composer, whole())]);
    assert!(originals.step(Event::Downloaded { message: PLANS, came: true }).is_empty(), "it waits no longer");
}

#[test]
fn a_message_whose_body_is_here_but_not_its_file_is_asked_of_its_server_once() {
    let composer = 1;
    let mut originals = Originals::default();
    opened(&mut originals, composer, PLANS);
    let fileless = Original { files: Vec::new(), missing: Missing::Named(vec!["plan.pdf".to_owned()]), ..whole() };
    assert_eq!(originals.step(Event::Read(composer, fileless.clone())), [Effect::Download(PLANS)], "it has the file");
    originals.step(Event::Downloaded { message: PLANS, came: true });
    assert_eq!(originals.step(Event::Read(composer, whole())), [Effect::Start(composer, whole())]);

    // Read again without it, or not given by the server, it starts without the file.
    opened(&mut originals, composer, PLANS);
    originals.step(Event::Read(composer, fileless.clone()));
    originals.step(Event::Downloaded { message: PLANS, came: true });
    assert_eq!(
        originals.step(Event::Read(composer, fileless.clone())),
        [Effect::Start(composer, fileless.clone())],
        "asked once"
    );
    opened(&mut originals, composer, PLANS);
    originals.step(Event::Read(composer, fileless.clone()));
    assert_eq!(originals.step(Event::Downloaded { message: PLANS, came: false }), [Effect::Start(composer, fileless)]);
}

#[test]
fn a_message_whose_body_isnt_here_is_asked_of_its_server_then_read_again() {
    let composer = 1;
    let mut originals = Originals::default();
    opened(&mut originals, composer, PLANS);
    assert_eq!(originals.step(Event::Read(composer, bodiless())), [Effect::Download(PLANS)]);
    assert!(originals.step(Event::Downloaded { message: OTHER, came: true }).is_empty(), "another message");

    let effects = originals.step(Event::Downloaded { message: PLANS, came: true });
    assert_eq!(
        effects,
        [Effect::Read { composer, message: PLANS, reads: Reads::Forwarded }],
        "the files it lists now with it"
    );
    assert_eq!(originals.step(Event::Read(composer, whole())), [Effect::Start(composer, whole())]);
}

#[test]
fn what_the_disk_reads_after_the_download_starts_the_composer_even_without_its_body() {
    let composer = 1;
    let mut originals = Originals::default();
    opened(&mut originals, composer, PLANS);
    originals.step(Event::Read(composer, bodiless()));
    originals.step(Event::Downloaded { message: PLANS, came: true });
    assert_eq!(
        originals.step(Event::Read(composer, bodiless())),
        [Effect::Start(composer, bodiless())],
        "not asked twice"
    );
}

#[test]
fn a_message_its_server_doesnt_give_starts_its_composer_from_what_the_disk_had() {
    let composer = 1;
    let mut originals = Originals::default();
    opened(&mut originals, composer, PLANS);
    let preview = Original { says: said("Hi"), ..bodiless() };
    originals.step(Event::Read(composer, preview.clone()));
    assert_eq!(originals.step(Event::Downloaded { message: PLANS, came: false }), [Effect::Start(composer, preview)]);
    assert!(originals.step(Event::Read(composer, whole())).is_empty(), "it waits no longer");
}

#[test]
fn a_download_that_overtakes_the_first_read_is_read_again_rather_than_asked_for_twice() {
    let composer = 1;
    let mut originals = Originals::default();
    opened(&mut originals, composer, PLANS);
    assert!(originals.step(Event::Downloaded { message: PLANS, came: true }).is_empty(), "the disk is still reading");
    let effects = originals.step(Event::Read(composer, bodiless()));
    assert_eq!(effects, [Effect::Read { composer, message: PLANS, reads: Reads::Forwarded }]);
    assert_eq!(originals.step(Event::Read(composer, whole())), [Effect::Start(composer, whole())]);

    // A read that had it already starts at once.
    let again = 2;
    opened(&mut originals, again, PLANS);
    originals.step(Event::Downloaded { message: PLANS, came: true });
    assert_eq!(originals.step(Event::Read(again, whole())), [Effect::Start(again, whole())]);
}

#[test]
fn a_download_that_fails_while_the_disk_reads_leaves_the_server_to_be_asked_again() {
    let composer = 1;
    let mut originals = Originals::default();
    opened(&mut originals, composer, PLANS);
    assert!(originals.step(Event::Downloaded { message: PLANS, came: false }).is_empty());
    assert_eq!(originals.step(Event::Read(composer, bodiless())), [Effect::Download(PLANS)], "its own try");
}

#[test]
fn every_composer_waiting_for_a_message_moves_on_in_the_order_they_opened() {
    let [reply, forward, other] = [1, 2, 3];
    let mut originals = Originals::default();
    for (composer, message) in [(forward, PLANS), (reply, PLANS), (other, OTHER)] {
        opened(&mut originals, composer, message);
        originals.step(Event::Read(composer, bodiless()));
    }
    let effects = originals.step(Event::Downloaded { message: PLANS, came: false });
    assert_eq!(effects, [Effect::Start(reply, bodiless()), Effect::Start(forward, bodiless())]);
    assert_eq!(originals.step(Event::Downloaded { message: OTHER, came: false }), [Effect::Start(other, bodiless())]);
}

#[test]
fn a_composer_whose_disk_cant_be_asked_starts_without_its_original() {
    let composer = 1;
    let mut originals = Originals::default();
    opened(&mut originals, composer, PLANS);
    assert_eq!(originals.step(Event::Unreadable(composer)), [Effect::Start(composer, Original::default())]);
    assert!(originals.step(Event::Unreadable(composer)).is_empty(), "once");
}

#[test]
fn a_composer_closed_while_it_waited_is_forgotten() {
    let [kept, closed] = [1, 2];
    let mut originals = Originals::default();
    for composer in [kept, closed] {
        opened(&mut originals, composer, PLANS);
        originals.step(Event::Read(composer, bodiless()));
    }
    originals.retain(|composer| composer == kept);
    let effects = originals.step(Event::Downloaded { message: PLANS, came: true });
    assert_eq!(effects, [Effect::Read { composer: kept, message: PLANS, reads: Reads::Forwarded }]);
    assert!(originals.step(Event::Read(closed, whole())).is_empty(), "nothing awaited of the disk for it");
}

#[test]
fn a_message_said_anew_while_it_downloads_starts_its_composer_once_the_new_one_came() {
    let (composer, anew) = (1, MessageId(9));
    let mut originals = Originals::default();
    opened(&mut originals, composer, PLANS);
    originals.step(Event::Read(composer, Original::default()));
    originals.rename(|message| if message == PLANS { anew } else { message });
    let read = Effect::Read { composer, message: anew, reads: Reads::Forwarded };
    assert_eq!(originals.step(Event::Downloaded { message: anew, came: true }), [read]);
    assert_eq!(originals.step(Event::Read(composer, whole())), [Effect::Start(composer, whole())]);
}
