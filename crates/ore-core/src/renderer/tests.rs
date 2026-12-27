use super::*;
use crate::document::ColorScheme;

#[test]
fn each_renderer_reads_back_by_the_name_it_is_kept_under() {
    for renderer in Renderer::ALL {
        assert_eq!(Renderer::named(renderer.name()), Some(renderer));
    }
    assert_eq!(Renderer::named("chromium"), None);
}

#[test]
fn a_web_view_shows_what_the_person_chose_it_for_and_only_what_a_sender_designed() {
    let letter = || Document::default().read_in_part(true);
    let designed = |is_partial| Document::default().drawn_in(ColorScheme::Light).read_in_part(is_partial);
    for (renderer, whole, partial) in
        [(Renderer::Ore, false, false), (Renderer::WebView, true, true), (Renderer::Automatic, false, true)]
    {
        assert_eq!(renderer.in_web_view(&designed(false)), whole, "{renderer:?}");
        assert_eq!(renderer.in_web_view(&designed(true)), partial, "{renderer:?}");
        assert!(!renderer.in_web_view(&letter()), "{renderer:?}");
    }
    assert_eq!(Renderer::default(), Renderer::Ore, "as Ore always drew it");
}
