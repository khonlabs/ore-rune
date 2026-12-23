use ore_core::file_risk::FileRisk;
use ore_core::{Answer, OutgoingAttachment};
use rune::Runtime;

use super::risk;
use crate::start::Original;
use crate::tests::{Host, attached, click, file, message, says, settle, window, writing_new};
use crate::{Request, open, read};

/// The names of the files opened.
fn opened(rt: &Runtime<Host>) -> Vec<&str> {
    rt.state.opened.iter().map(|file| file.name.as_str()).collect()
}

/// The lunch message forwarded, which came with `files`.
fn forwarding(files: Vec<OutgoingAttachment>) -> Runtime<Host> {
    let mut rt = window();
    let lunch = message(&rt.state.store, "lunch@example.org");
    rt.update(|host, _| assert!(open(host, Request::Answer(lunch, Answer::Forward))));
    settle(&mut rt);
    let composer = rt.state.reads[0].0;
    rt.update(|host, _| read(host, composer, Original { text: Some("Lunch?".into()), files, ..Original::default() }));
    settle(&mut rt);
    rt
}

#[test]
fn an_attached_file_opens_as_it_will_go() {
    let mut rt = writing_new();
    attached(&mut rt, vec![file("plan.pdf", "application/pdf"), file("menu.pdf", "application/pdf")]);
    click(&mut rt, "composer-1-file-1");
    assert_eq!(opened(&rt), ["menu.pdf"]);
    rt.update(|_, tx| tx.focus("composer-1-file-0", true));
    settle(&mut rt);
    rt.key(rune::KeyEvent { key: rune::Key::Enter, mods: rune::Mods::default() });
    settle(&mut rt);
    assert_eq!(opened(&rt), ["menu.pdf", "plan.pdf"], "and with the keyboard");
}

#[test]
fn a_file_that_could_harm_opens_only_at_the_persons_word() {
    let mut rt = forwarding(vec![file("invoice.exe", "application/octet-stream")]);
    click(&mut rt, "composer-1-file-0");
    assert!(says(&rt, "Open this file?"));
    click(&mut rt, "composer-1-open-file-cancel");
    assert!(opened(&rt).is_empty() && !says(&rt, "Open this file?"));
    click(&mut rt, "composer-1-file-0");
    click(&mut rt, "composer-1-open-file-confirm");
    assert_eq!(opened(&rt), ["invoice.exe"]);
    assert!(!says(&rt, "Open this file?"));
}

#[test]
fn a_web_page_someone_else_sent_is_asked_about_and_the_persons_own_isnt() {
    let page = file("report.html", "text/html");
    assert_eq!(risk(&page, true), Some(FileRisk::OpensInBrowser));
    assert_eq!(risk(&page, false), None);

    let mut rt = forwarding(vec![page.clone()]);
    click(&mut rt, "composer-1-file-0");
    assert!(says(&rt, "Open this file?") && opened(&rt).is_empty());

    let mut rt = writing_new();
    attached(&mut rt, vec![page]);
    click(&mut rt, "composer-1-file-0");
    assert_eq!(opened(&rt), ["report.html"]);
}
