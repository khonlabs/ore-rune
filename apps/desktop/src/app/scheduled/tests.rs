use std::time::Duration;

use ore_core::{Scope, fixture};
use ore_ui::format;

use crate::testing::{reading, settle, window};

#[test]
fn the_window_wakes_to_say_a_message_waits_no_more_once_its_time_comes() {
    let (mut app, open) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let answer = fixture::scheduled(app.store.message(open).unwrap(), format::now() + Duration::from_secs(2));
    let answer = app.store.ingest(answer).unwrap();
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    let mark = format!("reader-message-{}-scheduled", answer.0);
    assert!(rt.find(&mark).is_some(), "it waits");

    std::thread::sleep(Duration::from_millis(2_050));
    // Nothing but the wake asks for the frame that comes then.
    rt.frame(2.1);
    settle(&mut rt, &woken);
    assert!(rt.find(&mark).is_none(), "its time has come");
}
