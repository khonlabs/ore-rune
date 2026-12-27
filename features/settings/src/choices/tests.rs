use ore_core::chat::{ChatOrder, ConversationView};
use ore_core::density::Density;
use ore_core::newer::Reveal;
use ore_core::outbox::LONGEST_HOLD;

use super::*;

#[test]
fn the_defaults_follow_the_system_ask_before_loading_and_hold_five_seconds() {
    let choices = Choices::default();
    assert_eq!(choices, Choices::DEFAULT);
    assert_eq!(choices.appearance, Appearance::System);
    assert!(choices.window_tabs, "the window works in tabs until the person turns them off");
    assert_eq!(choices.list_density, Density::Full, "as Ore always listed");
    assert_eq!(choices.renderer, Renderer::Ore, "as Ore always drew it");
    assert_eq!(choices.remote_content, RemoteContent::Ask);
    assert!(choices.sender_logos);
    assert_eq!(choices.conversation_view, ConversationView::Thread, "as Ore always read");
    assert_eq!(choices.chat_order, ChatOrder::NewestFirst);
    assert_eq!(choices.newer_mail, Reveal::Button, "moving nothing the person reads");
    assert_eq!(choices.undo_send, Duration::from_secs(5));
    assert!(choices.unread_badge);
    assert_eq!(choices.notify_new_mail, Notify::Primary, "as Gmail tells");
    assert!(choices.single_keys);
}

#[test]
fn an_appearance_is_dark_as_chosen_or_as_the_system_is() {
    assert!(Appearance::System.is_dark(true));
    assert!(!Appearance::System.is_dark(false));
    assert!(!Appearance::Light.is_dark(true));
    assert!(Appearance::Dark.is_dark(false));
    assert_eq!(Appearance::Dark.color_scheme(), ColorScheme::Dark);
    assert_eq!(Appearance::System.color_scheme(), ColorScheme::System);
}

#[test]
fn an_appearance_reads_back_by_its_name_and_by_nothing_else() {
    for appearance in Appearance::ALL {
        assert_eq!(Appearance::named(appearance.name()), Some(appearance));
    }
    assert_eq!(Appearance::named("Dark"), None);
    assert_eq!(Appearance::named("sepia"), None);
}

#[test]
fn settings_offers_no_hold_or_five_to_thirty_seconds() {
    let seconds: Vec<u64> = UNDO_SEND_CHOICES.iter().map(Duration::as_secs).collect();
    assert_eq!(seconds, [0, 5, 10, 20, 30]);
    let titles: Vec<String> = UNDO_SEND_CHOICES.into_iter().map(undo_send_title).collect();
    assert_eq!(titles, ["Off", "5 seconds", "10 seconds", "20 seconds", "30 seconds"]);
    let longest = UNDO_SEND_CHOICES.into_iter().max().unwrap();
    assert!(longest <= LONGEST_HOLD.unsigned_abs(), "a longer one the outbox takes for a clock set back");
}

#[test]
fn a_choice_changes_only_what_it_names() {
    let mut choices = Choices::DEFAULT;
    choices.apply(Choice::Appearance(Appearance::Dark));
    choices.apply(Choice::UndoSend(Duration::ZERO));
    assert_eq!(choices, Choices { appearance: Appearance::Dark, undo_send: Duration::ZERO, ..Choices::DEFAULT },);
    choices.apply(Choice::RemoteContent(RemoteContent::Load));
    choices.apply(Choice::SingleKeys(false));
    choices.apply(Choice::SenderLogos(false));
    choices.apply(Choice::WindowTabs(false));
    choices.apply(Choice::Panes(PaneStyle::Joined));
    choices.apply(Choice::ListDensity(Density::Compact));
    choices.apply(Choice::Renderer(Renderer::Automatic));
    assert!(!choices.window_tabs);
    assert_eq!(choices.list_density, Density::Compact);
    assert_eq!(choices.renderer, Renderer::Automatic);
    assert_eq!(choices.panes, PaneStyle::Joined);
    assert_eq!(choices.remote_content, RemoteContent::Load);
    assert!(!choices.single_keys);
    assert!(!choices.sender_logos);
    assert_eq!(choices.appearance, Appearance::Dark);
}
