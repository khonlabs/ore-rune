use ore_core::{Action, Labeled, MailboxId, MessageId};

use super::toggled;

const LABEL: MailboxId = MailboxId(7);

#[test]
fn a_label_every_message_wears_comes_off_and_any_other_goes_on_all() {
    let messages = [MessageId(1), MessageId(2)];
    let off = toggled(LABEL, Labeled::Every, &messages);
    assert_eq!(off.action, Action::Labels { add: Vec::new(), remove: vec![LABEL] });
    assert_eq!(off.messages, messages);
    for labeled in [Labeled::Some, Labeled::No] {
        let on = toggled(LABEL, labeled, &messages);
        assert_eq!(on.action, Action::Labels { add: vec![LABEL], remove: Vec::new() }, "{labeled:?}");
    }
}
