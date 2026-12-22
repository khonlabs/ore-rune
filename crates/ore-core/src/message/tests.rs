use super::{Attachment, Attachments, LARGEST_INVITATION};

fn file(part: &str, inline: bool) -> Attachment {
    Attachment { part: part.to_owned(), inline, ..Attachment::default() }
}

#[test]
fn files_are_listed_or_only_known_to_be_there() {
    let listed = Attachments::Listed(vec![file("2", false), file("3", true)]);
    assert!(listed.has_files());
    assert_eq!(listed.listed().len(), 2);
    assert!(!Attachments::Listed(vec![file("2", true)]).has_files(), "a picture the page shows is no file");

    let unlisted = Attachments::Unlisted { files: true };
    assert!(unlisted.has_files());
    assert!(unlisted.listed().is_empty(), "none is listed until the message is read whole");
    assert!(!Attachments::Unlisted { files: false }.has_files());
}

#[test]
fn what_is_known_best_of_the_files_stands_against_what_a_server_says_next() {
    let read = Attachments::Read(vec![file("2", true)]);
    let listed = Attachments::Listed(vec![file("2", false)]);
    let anew = Attachments::Listed(vec![file("2", false), file("3", false)]);
    let [some, none] = [true, false].map(|files| Attachments::Unlisted { files });
    for said in [&listed, &some, &none] {
        assert_eq!(read.told(said.clone()), read, "the message itself was read");
    }
    for said in [&some, &none] {
        assert_eq!(listed.told(said.clone()), listed, "a server that lists none says less");
    }
    assert_eq!(listed.told(anew.clone()), anew);
    assert_eq!(none.told(listed.clone()), listed);
    assert_eq!(none.told(some.clone()), some);
}

fn calendar_file(part: &str, mime_type: &str, name: &str, size: u64) -> Attachment {
    Attachment { mime_type: mime_type.to_owned(), name: name.to_owned(), size, ..file(part, false) }
}

#[test]
fn a_calendar_file_small_enough_to_read_is_an_invitation() {
    assert!(calendar_file("1.3", "text/calendar", "invite.ics", 2_000).is_invitation());
    assert!(calendar_file("2", "application/ics", "invite.ics", 2_000).is_invitation());
    assert!(calendar_file("2", "application/octet-stream", "Meeting.ICS", 2_000).is_invitation());
    assert!(!calendar_file("2", "text/plain", "notes.txt", 2_000).is_invitation());
    assert!(!calendar_file("2", "text/calendar", "huge.ics", LARGEST_INVITATION).is_invitation(), "too big to read");
}

#[test]
fn the_invitation_a_message_carries_is_its_text_calendar_part_before_another_calendar_file() {
    let attachment = calendar_file("2", "application/ics", "invite.ics", 2_000);
    let alternative = calendar_file("1.3", "text/calendar", "invite.ics", 2_000);
    let both = Attachments::Listed(vec![file("1.2", true), attachment.clone(), alternative.clone()]);
    assert_eq!(both.invitation(), Some(&alternative), "the version that says what it asks");
    assert_eq!(Attachments::Listed(vec![attachment.clone()]).invitation(), Some(&attachment));
    assert_eq!(Attachments::Listed(vec![file("2", false)]).invitation(), None);
    assert_eq!(Attachments::Unlisted { files: true }.invitation(), None, "none until the message is read whole");
}
