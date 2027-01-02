//! What Ore takes with large pages and letters: to open, scroll and point at a shop's page and a
//! long conversation, to type in an answer to them, and to take in the pictures of a page.

use std::sync::{Arc, mpsc};
use std::time::Duration;

use ore_core::chat::ConversationView;
use ore_core::document::{RemoteContent, SourceId};
use ore_core::{
    Address, Answer, Attachments, Body, Category, Flags, InlineImage, MessageId, NewMessage, Prefill, Scope, fixture,
};
use ore_feature_composer::{self as composer, Command, Field};
use ore_feature_reader::{self as reader, Picture, ReaderHost as _};
use ore_feature_sidebar::SidebarHost as _;
use rune::Runtime;

use super::{measured, now, once, tell, times};
use crate::app::App;
use crate::app::fake_web::FakeWeb;
use crate::shell;
use crate::testing::{demo_window, photograph, settle, type_key, window};

/// How many messages the long conversation holds.
const LONG: usize = 60;

/// How many products the shop's page shows.
const PRODUCTS: usize = 60;

/// What a page's words are made of.
const WORDS: &str = "budget review launch notes contract photos receipt design weekly travel invoice update question \
                     summer fresh order ship today reading offer people market story";

#[test]
#[ignore = "it measures, and checks nothing"]
fn scale_of_pages() {
    let (mut rt, woken) = window(crate::testing::demo());
    settle(&mut rt, &woken);
    let (rt, woken) = (&mut rt, &woken);

    let page = shop(PRODUCTS);
    println!("a shop's page of {} KB", page.len() / 1024);
    let page = arrived(&mut rt.state, "shop", page);
    let letters: Vec<MessageId> = (0..LONG).map(|_| arrived(&mut rt.state, "long", letter())).collect();
    rt.update(|app, _| app.select_scope(Scope::Mailbox(fixture::PERSONAL_INBOX)));
    settle(rt, woken);
    for (name, message) in [("open the shop's page", page), ("open a long conversation", letters[LONG - 1])] {
        once(name, || {
            rt.update(|app, _| app.open_message(message));
            settle(rt, woken);
        });
        scroll(rt);
        times(rt, "point at it", |rt, nth| {
            rt.pointer_move(800.0 + nth as f32 * 7.0, 300.0 + nth as f32 * 11.0);
            rt.frame(1.0 / 60.0);
        });
        times(rt, "the menu bar on it", |rt, _| drop(shell::menu_bar(&rt.state)));
        for (name, answer) in [("reply to it", Answer::Reply), ("forward it", Answer::Forward)] {
            once(name, || {
                rt.update(|app, _| _ = reader::answer(app, answer));
                settle(rt, woken);
            });
            write(rt, woken);
        }
    }
    once("read it as a chat", || {
        rt.update(|app, _| app.choose_conversation_view(ConversationView::Chat));
        settle(rt, woken);
    });
    scroll(rt);
    let body = format!("{}\n\n", words(60)).repeat(60);
    once("open a long draft", || {
        rt.update(|app, _| app.write(Prefill { body, ..Prefill::default() }));
        settle(rt, woken);
    });
    write(rt, woken);
}

#[test]
#[ignore = "it measures, and checks nothing"]
fn scale_of_pictures() {
    // Made for a dense display, as shops make them, no two alike.
    let sold = (0..PRODUCTS).map(|nth| (format!("https://shop.example/{nth}.png"), photograph(1200 + nth as u32, 860)));
    let (mut rt, woken) = demo_window(Arc::new(FakeWeb::holding(sold)));
    rt.state.choices.remote_content = RemoteContent::Load;
    settle(&mut rt, &woken);
    let (rt, woken) = (&mut rt, &woken);

    let page = arrived(&mut rt.state, "shop", shop(PRODUCTS));
    // As a phone takes them, each in a part of the message.
    let taken = (0..6).map(|nth| InlineImage {
        content_id: format!("{nth}@phone"),
        mime_type: "image/png".to_owned(),
        data: photograph(4032, 3024 + nth).into(),
    });
    let html = (0..6).map(|nth| format!("<p>{}</p><img src=\"cid:{nth}@phone\">", words(12))).collect();
    let album = arrived_with(&mut rt.state, "album", html, taken.collect());
    rt.update(|app, _| app.select_scope(Scope::Mailbox(fixture::PERSONAL_INBOX)));
    settle(rt, woken);
    for (name, message) in [("the shop's pictures", page), ("a phone's photographs", album)] {
        rt.update(|app, _| app.open_message(message));
        let took = frames(rt, woken);
        println!(
            "{name}: {} frames until all are here, {:.0} MB of pixels kept",
            took.len(),
            pixels(&rt.state, message)
        );
        tell("one of the frames", &took);
        tell("all of them", &[took.iter().sum()]);
        scroll(rt);
    }
}

/// Scrolls the page open in the reader: a page at a time, and as a hand does.
fn scroll(rt: &mut Runtime<App>) {
    let way = |nth: usize| if nth % 12 < 6 { -1.0 } else { 1.0 };
    times(rt, "scroll it", |rt, nth| {
        rt.wheel(1000.0, 500.0, way(nth) * 900.0);
        rt.frame(1.0 / 60.0);
    });
    times(rt, "scroll it half a second", |rt, nth| {
        for _ in 0..30 {
            rt.wheel(1000.0, 500.0, way(nth) * 20.0);
            rt.frame(1.0 / 60.0);
        }
    });
}

/// Draws a frame each time something the window asked for comes, until all of it is here: how long each took.
fn frames(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>) -> Vec<Duration> {
    let mut took = Vec::new();
    loop {
        let started = now();
        measured(rt, took.len(), &mut |rt, _| _ = rt.frame(1.0 / 60.0));
        took.push(now() - started);
        if rt.state.is_settled() {
            return took;
        }
        woken.recv_timeout(Duration::from_secs(30)).expect("finished work wakes the window");
    }
}

/// How many MB of pixels are kept for the pictures of `message`: all there are with no screen to hold them.
fn pixels(app: &App, message: MessageId) -> f64 {
    let pictures = app.bodies.reading(message).document().map_or(0, |document| document.sources().len());
    let kept = (0..pictures as u32).map(|nth| match app.bodies.picture(message, SourceId(nth)) {
        Picture::Loaded(image) => image.decoded_bytes(),
        Picture::Pending | Picture::Unavailable => 0,
    });
    kept.sum::<usize>() as f64 / 1e6
}

/// Types in the letter being written, then puts it away.
fn write(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>) {
    rt.update(|app, tx| _ = composer::run(app, Command::GoTo(Field::Body), tx));
    settle(rt, woken);
    times(rt, "type a letter in it", |rt, nth| type_key(rt, char::from(b'a' + (nth % 26) as u8)));
    rt.update(|app, _| composer::leave_all(app));
    settle(rt, woken);
}

/// A message about `subject` saying `html`, as it comes in the personal Inbox.
fn arrived(app: &mut App, subject: &str, html: String) -> MessageId {
    arrived_with(app, subject, html, Vec::new())
}

/// As [`arrived`], carrying `images`.
fn arrived_with(app: &mut App, subject: &str, html: String, images: Vec<InlineImage>) -> MessageId {
    let new = NewMessage {
        account: fixture::PERSONAL,
        mailboxes: vec![fixture::PERSONAL_INBOX],
        from: Address::new("Shop", "news@shop.example").into(),
        to: vec![Address::new("Me", "me@demo.example")].into(),
        cc: Vec::new().into(),
        bcc: Vec::new().into(),
        reply_to: Vec::new().into(),
        subject: subject.to_owned(),
        preview: words(12),
        received: ore_ui::format::now(),
        flags: Flags::SEEN,
        message_id: None,
        in_reply_to: None,
        references: [].into(),
        thread_hint: Some(subject.into()),
        size: None,
        list_id: None,
        attachments: Attachments::default(),
        category: Category::Primary,
    };
    let message = app.store.ingest(new).unwrap();
    let body = Body { html: Some(html), text: None, images, ..Body::text(words(200)) };
    app.store.set_body(message, body).unwrap();
    message
}

/// The first `count` of [`WORDS`], going round.
fn words(count: usize) -> String {
    WORDS.split_whitespace().cycle().take(count).collect::<Vec<_>>().join(" ")
}

/// A shop's page of `products`, two to a row, dressed as the tools shops write with dress them: tables
/// in tables, everything said inline, and a long style sheet beside it.
fn shop(products: usize) -> String {
    let rule = |nth: usize| {
        let (pad, size) = (nth % 12, 12 + nth % 8);
        format!(
            ".c{nth} {{ padding: {pad}px; font-size: {size}px; }}\n.c{nth} a, table td.c{nth} > p {{ color: #0a66c2 !important; }}\n"
        )
    };
    let product = |nth: usize| {
        let (name, about) = (words(5), words(24));
        format!(
            r##"<td class="c{nth}" width="280" valign="top" style="width:280px;padding:10px;font-family:Helvetica,Arial,sans-serif;">
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="border:1px solid #e5e5e5;border-radius:8px;">
<tr><td align="center" style="padding:0;"><a href="https://shop.example/{nth}" style="text-decoration:none;color:#111;"><img src="https://shop.example/{nth}.png" width="280" height="200" alt="{name}" style="display:block;width:100%;max-width:280px;border:0;"></a></td></tr>
<tr><td style="padding:12px 16px 0;font-size:16px;line-height:22px;color:#111111;font-weight:bold;">{name}</td></tr>
<tr><td style="padding:6px 16px;font-size:14px;line-height:20px;color:#555555;"><p style="margin:0 0 8px;">{about} <a href="https://shop.example/{nth}/more" style="color:#0a66c2;">read more</a></p></td></tr>
<tr><td style="padding:4px 16px 16px;"><a href="https://shop.example/{nth}/buy" style="display:inline-block;padding:10px 22px;border-radius:20px;background:#111111;color:#ffffff;text-decoration:none;">Shop now</a> <s style="color:#999;">$30</s> <strong>$20</strong></td></tr>
</table></td>"##
        )
    };
    let rules: String = (0..160).map(rule).collect();
    let rows: String = (0..products / 2)
        .map(|row| {
            format!(
                "<table width=\"600\" align=\"center\"><tr>{}{}</tr></table>",
                product(2 * row),
                product(2 * row + 1)
            )
        })
        .collect();
    format!(
        "<html><head><style>{rules}</style></head><body style=\"margin:0;background:#f4f4f4;\"><center>{rows}</center></body></html>"
    )
}

/// A letter carrying the thirty before it, each quoted inside the next.
fn letter() -> String {
    (0..30).fold(format!("<div>{}</div>", words(40)), |before, _| {
        let said = words(30);
        format!(
            "<div dir=\"ltr\"><p>{said}</p><p>{said}</p></div><div class=\"gmail_quote\"><div class=\"gmail_attr\">On \
             Monday someone wrote:</div><blockquote class=\"gmail_quote\" style=\"margin:0 0 0 0.8ex;border-left:1px \
             solid #ccc;padding-left:1ex\">{before}</blockquote></div>"
        )
    })
}
