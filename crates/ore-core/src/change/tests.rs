use crate::{Flags, MailboxId, Organization, RemoteMailboxId};

use super::{Change, Placement, Refile};

const INBOX: MailboxId = MailboxId(1);
const ARCHIVE: MailboxId = MailboxId(2);
const JUNK: MailboxId = MailboxId(3);
const DESIGN: MailboxId = MailboxId(4);
const TRAVEL: MailboxId = MailboxId(5);

fn placed(mailboxes: &[MailboxId], flags: Flags) -> Placement {
    Placement { mailboxes: mailboxes.to_vec(), flags }
}

#[test]
fn the_same_placement_takes_no_change() {
    let here = placed(&[INBOX], Flags::SEEN);
    assert_eq!(Change::between(&here, &here, Organization::Folders), None);
    assert_eq!(Change::between(&here, &here, Organization::Labels), None);
}

#[test]
fn flags_change_as_what_was_set_and_cleared() {
    let from = placed(&[INBOX], Flags::SEEN);
    let to = placed(&[INBOX], Flags::FLAGGED);
    let change = Change::between(&from, &to, Organization::Folders).unwrap();
    assert_eq!(change, Change { set: Flags::FLAGGED, clear: Flags::SEEN, refile: None });

    // Shown over a server that answered it meanwhile, the change still sets and clears only its
    // own flags.
    let answered = placed(&[INBOX], Flags::SEEN | Flags::ANSWERED);
    assert_eq!(change.applied_to(&answered), placed(&[INBOX], Flags::FLAGGED | Flags::ANSWERED));
}

#[test]
fn a_folder_move_says_where_the_message_ends_up() {
    let change =
        Change::between(&placed(&[INBOX], Flags::SEEN), &placed(&[ARCHIVE], Flags::SEEN), Organization::Folders)
            .unwrap();
    assert_eq!(change.refile, Some(Refile::To(vec![ARCHIVE])));

    // Moved elsewhere on the server meanwhile, it still ends up where it was moved here.
    assert_eq!(change.applied_to(&placed(&[JUNK], Flags::empty())), placed(&[ARCHIVE], Flags::empty()));
}

#[test]
fn labels_change_as_what_was_put_on_and_taken_off() {
    let from = placed(&[INBOX, DESIGN], Flags::empty());
    let to = placed(&[ARCHIVE, DESIGN], Flags::empty());
    let change = Change::between(&from, &to, Organization::Labels).unwrap();
    assert_eq!(change.refile, Some(Refile::Labels { add: vec![ARCHIVE], remove: vec![INBOX] }));

    // A label put on and one taken off on the server meanwhile stay so.
    let elsewhere = placed(&[TRAVEL, INBOX], Flags::empty());
    assert_eq!(change.applied_to(&elsewhere), placed(&[ARCHIVE, TRAVEL], Flags::empty()));
}

#[test]
fn a_change_names_its_mailboxes_as_the_server_does_or_not_at_all() {
    let change = Change {
        set: Flags::SEEN,
        clear: Flags::empty(),
        refile: Some(Refile::Labels { add: vec![DESIGN], remove: vec![INBOX] }),
    };
    assert_eq!(change.mailboxes().copied().collect::<Vec<_>>(), [DESIGN, INBOX]);

    let remote = |id: &MailboxId| (*id != TRAVEL).then(|| RemoteMailboxId::new(format!("Label_{}", id.0)));
    assert_eq!(
        change.named(remote),
        Some(Change {
            set: Flags::SEEN,
            clear: Flags::empty(),
            refile: Some(Refile::Labels {
                add: vec![RemoteMailboxId::new("Label_4")],
                remove: vec![RemoteMailboxId::new("Label_1")],
            }),
        })
    );
    let unnamed = Change { refile: Some(Refile::To(vec![TRAVEL])), ..change };
    assert_eq!(unnamed.named(remote), None);
}

#[test]
fn a_change_taken_back_keeps_each_part_the_mailboxes_left_allow() {
    let labels = |add: &[MailboxId], remove: &[MailboxId]| Change {
        set: Flags::empty(),
        clear: Flags::empty(),
        refile: Some(Refile::Labels { add: add.to_vec(), remove: remove.to_vec() }),
    };
    let there = |mailbox: &MailboxId| *mailbox != TRAVEL;
    assert_eq!(labels(&[INBOX, TRAVEL], &[DESIGN]).within(there), Some(labels(&[INBOX], &[DESIGN])));
    assert_eq!(labels(&[TRAVEL], &[]).within(there), None);

    let moved = Change { set: Flags::SEEN, clear: Flags::empty(), refile: Some(Refile::To(vec![TRAVEL])) };
    assert_eq!(moved.clone().within(there), Some(Change { refile: None, ..moved }), "read, and where it is");
}
