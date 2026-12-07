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
fn files_listed_here_agree_with_a_server_that_lists_none() {
    let listed = Attachments::Listed(vec![file("2", false)]);
    assert!(listed.agrees_with(&Attachments::Unlisted { files: true }));
    assert!(listed.agrees_with(&Attachments::Unlisted { files: false }), "the server's word on files isn't Ore's");
    assert!(listed.agrees_with(&listed.clone()));
    assert!(!listed.agrees_with(&Attachments::Listed(vec![file("3", false)])));
    let none = Attachments::Unlisted { files: false };
    assert!(!none.agrees_with(&listed), "a list is news where there was none");
    assert!(!none.agrees_with(&Attachments::Unlisted { files: true }));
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
