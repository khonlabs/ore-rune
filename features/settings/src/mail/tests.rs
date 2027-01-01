use std::time::Duration;

use ore_core::chat::{ChatOrder, ConversationView};
use ore_core::density::Density;
use ore_core::document::RemoteContent;
use ore_core::newer::Reveal;
use ore_core::renderer::Renderer;
use ore_core::{Category, Tabs};
use rune::Runtime;

use crate::Choice;
use crate::tests::{Host, opened, pick, pick_of, press, settle, shown};

/// Settings open on Mail.
fn mail() -> Runtime<Host> {
    let mut rt = opened();
    pick(&mut rt, "Mail");
    rt
}

#[test]
fn the_message_list_shows_rows_in_full_or_compact_as_chosen() {
    let mut rt = mail();
    assert_eq!(rt.state.choices.list_density, Density::Full);
    pick(&mut rt, "Compact");
    assert_eq!(rt.state.made, [Choice::ListDensity(Density::Compact)]);
    assert_eq!(rt.state.choices.list_density, Density::Compact);
    pick(&mut rt, "Full");
    assert_eq!(rt.state.choices.list_density, Density::Full);
}

#[test]
fn what_shows_designed_mail_is_chosen_where_the_system_has_a_web_view() {
    let mut rt = mail();
    assert!(rt.find("settings-renderer").is_none(), "nothing to choose between");
    rt.update(|host, _| host.has_web_view = true);
    settle(&mut rt);
    assert_eq!(rt.state.choices.renderer, Renderer::Ore);
    pick(&mut rt, "Web View");
    pick(&mut rt, "Automatic");
    assert_eq!(rt.state.made, [Choice::Renderer(Renderer::WebView), Choice::Renderer(Renderer::Automatic)]);
    assert_eq!(rt.state.choices.renderer, Renderer::Automatic);
}

#[test]
fn the_switch_loads_pictures_on_the_web_unasked_and_again_on_request() {
    let mut rt = mail();
    press(&mut rt, "settings-remote-content");
    assert_eq!(rt.state.choices.remote_content, RemoteContent::Load);
    press(&mut rt, "settings-remote-content");
    assert_eq!(rt.state.made, [Choice::RemoteContent(RemoteContent::Load), Choice::RemoteContent(RemoteContent::Ask)]);
}

#[test]
fn conversations_read_as_threads_or_as_chats_newest_first_or_last() {
    let mut rt = mail();
    assert!(!shown(&rt, "settings-chat-newest-first"), "a thread reads one way");
    pick(&mut rt, "Chat");
    assert_eq!(rt.state.choices.conversation_view, ConversationView::Chat);
    press(&mut rt, "settings-chat-newest-first");
    assert_eq!(rt.state.choices.chat_order, ChatOrder::OldestFirst);
    pick(&mut rt, "Thread");
    assert_eq!(
        rt.state.made,
        [
            Choice::ConversationView(ConversationView::Chat),
            Choice::ChatOrder(ChatOrder::OldestFirst),
            Choice::ConversationView(ConversationView::Thread),
        ]
    );
}

#[test]
fn new_mail_above_the_list_brings_a_button_or_scrolls_up_to_it() {
    let mut rt = mail();
    assert_eq!(rt.state.choices.newer_mail, Reveal::Button);
    pick_of(&mut rt, "settings-newer-mail", "Scroll Up");
    assert_eq!(rt.state.choices.newer_mail, Reveal::Scroll);
    pick_of(&mut rt, "settings-newer-mail", "Show Button");
    assert_eq!(rt.state.made, [Choice::NewerMail(Reveal::Scroll), Choice::NewerMail(Reveal::Button)]);
}

#[test]
fn each_category_but_primary_has_a_tab_to_turn_on_or_off() {
    let mut rt = mail();
    assert!(rt.find("settings-inbox-tab-primary").is_none(), "Primary shows while any tab is on");
    press(&mut rt, "settings-inbox-tab-forums");
    press(&mut rt, "settings-inbox-tab-promotions");
    let tabs = Tabs::DEFAULT.with(Category::Forums, true).with(Category::Promotions, false);
    assert_eq!(rt.state.choices.inbox_tabs, tabs);
    for category in [Category::Social, Category::Updates, Category::Forums] {
        press(&mut rt, &format!("settings-inbox-tab-{}", category.name()));
    }
    assert_eq!(rt.state.choices.inbox_tabs, Tabs::NONE, "all off, the Inbox is one list");
}

#[test]
fn the_hold_to_take_a_message_back_is_off_or_up_to_thirty_seconds() {
    let mut rt = mail();
    pick_of(&mut rt, "settings-undo-send", "Off");
    assert_eq!(rt.state.choices.undo_send, Duration::ZERO);
    pick_of(&mut rt, "settings-undo-send", "30 s");
    assert_eq!(rt.state.made, [Choice::UndoSend(Duration::ZERO), Choice::UndoSend(Duration::from_secs(30))]);
}
