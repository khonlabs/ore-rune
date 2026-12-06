use super::{Attachment, Attachments};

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
