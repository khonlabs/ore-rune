use jiff::Timestamp;
use jiff::civil::date;
use ore_calendar::Window;
use serde_json::json;

use super::*;
use crate::google::testing::{Scripted, answer, authorization, refusing, tokens};
use crate::quota::testing::Stopwatch;

const CALENDAR_URL: &str =
    "https://www.googleapis.com/calendar/v3/calendars/en.th%23holiday%40group.v.calendar.google.com";

fn api(google: &Arc<Scripted>) -> Api {
    Api::new(google.clone(), tokens(google.clone()), Stopwatch::new())
}

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn header<'a>(request: &'a Request, name: &str) -> Option<&'a str> {
    request.headers.iter().find(|(header, _)| *header == name).map(|(_, value)| value.as_str())
}

#[test]
fn ids_go_into_paths_escaped_and_reads_say_what_they_read() {
    let page = r#"{"items":[],"nextSyncToken":"s1"}"#;
    let google = Scripted::answering(vec![answer(200, page), answer(200, page), answer(200, page), answer(200, page)]);
    let api = api(&google);
    let holidays = "en.th#holiday@group.v.calendar.google.com";
    let window = Window::new(at("2026-11-30T00:00:00Z"), at("2027-01-04T00:00:00Z"));
    api.events(holidays, &EventRead::Between(window), None).unwrap();
    api.events(holidays, &EventRead::Since(at("2025-12-06T00:00:00Z")), Some("p2")).unwrap();
    api.events(holidays, &EventRead::Changes("s0".to_owned()), None).unwrap();
    api.calendar_list(Some("c0"), Some("p1")).unwrap();
    let urls: Vec<String> = google.asked().into_iter().map(|request| request.url).collect();
    assert_eq!(
        urls,
        [
            format!("{CALENDAR_URL}/events?maxResults=500&timeMin=2026-11-30T00%3A00%3A00Z&timeMax=2027-01-04T00%3A00%3A00Z"),
            format!("{CALENDAR_URL}/events?maxResults=500&timeMin=2025-12-06T00%3A00%3A00Z&pageToken=p2"),
            format!("{CALENDAR_URL}/events?maxResults=500&syncToken=s0"),
            "https://www.googleapis.com/calendar/v3/users/me/calendarList?maxResults=250&showDeleted=true&showHidden=true&syncToken=c0&pageToken=p1".to_owned(),
        ]
    );
    assert_eq!(authorization(&google.asked()[0]), Some("Bearer token-1"));
}

#[test]
fn changes_say_who_is_told_and_keep_calls_and_files() {
    let event = r#"{"id":"a"}"#;
    let google = Scripted::answering(vec![
        answer(200, event),
        answer(200, event),
        Response { status: 204, content_type: None, retry_after: None, body: Vec::new() },
        answer(200, event),
        answer(200, r#"{"id":"c"}"#),
        answer(200, r#"{"items":[{"id":"s_20261207"}]}"#),
    ]);
    let api = api(&google);
    let body = json!({ "summary": "Hi" });
    assert!(matches!(api.insert("c", &json!({ "id": "a" }), Telling::Everyone).unwrap(), Reply::Done(_)));
    assert!(matches!(api.patch("c", "a/b", &body, Telling::Outsiders, Some("\"7\"")).unwrap(), Reply::Done(_)));
    assert!(matches!(api.delete("c", "a", Telling::Everyone).unwrap(), Reply::Done(())));
    assert!(matches!(
        api.move_to("c", "a", "team@group.calendar.google.com", Telling::Nobody).unwrap(),
        Reply::Done(_)
    ));
    assert!(matches!(api.patch_calendar("c", &json!({ "selected": false })).unwrap(), Reply::Done(_)));
    let instance = api.instance("c", "s", InstanceStart::Day(date(2026, 12, 7))).unwrap();
    assert_eq!(instance.map(|instance| instance.id).as_deref(), Some("s_20261207"));

    let asked = google.asked();
    let base = "https://www.googleapis.com/calendar/v3";
    assert_eq!(
        (asked[0].method, asked[0].url.as_str()),
        (
            Method::Post,
            format!("{base}/calendars/c/events?sendUpdates=all&conferenceDataVersion=1&supportsAttachments=true")
                .as_str()
        )
    );
    assert_eq!(serde_json::from_slice::<Value>(&asked[0].body).unwrap(), json!({ "id": "a" }));
    assert_eq!(header(&asked[0], "Content-Type"), Some("application/json; charset=UTF-8"));
    assert_eq!(
        (asked[1].method, asked[1].url.as_str()),
        (
            Method::Patch,
            format!(
                "{base}/calendars/c/events/a%2Fb?sendUpdates=externalOnly&conferenceDataVersion=1&supportsAttachments=true"
            )
            .as_str()
        )
    );
    assert_eq!(header(&asked[1], "If-Match"), Some("\"7\""));
    assert_eq!(
        (asked[2].method, asked[2].url.as_str()),
        (Method::Delete, format!("{base}/calendars/c/events/a?sendUpdates=all").as_str())
    );
    assert_eq!(
        asked[3].url,
        format!("{base}/calendars/c/events/a/move?destination=team%40group.calendar.google.com&sendUpdates=none")
    );
    assert_eq!(asked[4].url, format!("{base}/users/me/calendarList/c?colorRgbFormat=true"));
    assert_eq!(
        asked[5].url,
        format!("{base}/calendars/c/events/s/instances?originalStart=2026-12-07&showDeleted=true")
    );
}

#[test]
fn what_is_gone_or_conflicts_is_told_apart_from_a_refusal() {
    let throttled = refusing(403, "rateLimitExceeded", "Rate Limit Exceeded");
    let mut answers = vec![
        refusing(404, "notFound", "Not Found"),
        refusing(410, "deleted", "Resource has been deleted"),
        refusing(409, "duplicate", "The requested identifier already exists."),
        refusing(412, "conditionNotMet", "Precondition Failed"),
        refusing(403, "requiredAccessLevel", "You need to have writer access to this calendar."),
    ];
    // Asked again while Google Calendar turns it down for asking too much, up to the last try.
    answers.extend(std::iter::repeat_n(throttled, crate::quota::TRIES as usize));
    answers.push(answer(200, r#"{"id":7}"#));
    let google = Scripted::answering(answers);
    let api = api(&google);
    assert!(matches!(api.event("c", "a").unwrap(), Reply::Gone));
    assert!(matches!(api.event("c", "a").unwrap(), Reply::Gone));
    assert!(matches!(api.insert("c", &json!({}), Telling::Nobody).unwrap(), Reply::Conflict));
    assert!(matches!(api.patch("c", "a", &json!({}), Telling::Nobody, Some("\"1\"")).unwrap(), Reply::Conflict));
    assert_eq!(
        api.event("c", "a").unwrap_err(),
        ServerError::Refused("You need to have writer access to this calendar.".to_owned())
    );
    assert_eq!(
        api.event("c", "a").unwrap_err(),
        ServerError::RateLimited("Google Calendar asked Ore to slow down for a while.".to_owned())
    );
    assert_eq!(
        api.event("c", "a").unwrap_err(),
        ServerError::Garbled("Google Calendar answered in a way Ore couldn’t read.".to_owned())
    );
}

#[test]
fn a_change_past_what_google_calendar_lets_an_account_make_fails_alone() {
    let used_up = refusing(403, "quotaExceeded", "Calendar usage limits exceeded.");
    let google = Scripted::answering(vec![used_up; crate::quota::TRIES as usize]);
    let turned_down = api(&google).insert("c", &json!({}), Telling::Everyone);
    assert_eq!(turned_down.unwrap_err(), ServerError::Unavailable(TOO_MANY_CHANGES.to_owned()));
}

#[test]
fn what_isnt_in_google_calendars_words_says_nothing_of_an_event() {
    // Something on the way answering for it: the event isn't taken for gone, nor changed since.
    for status in [404, 410, 409, 412] {
        for body in ["", "Not Found", "{}"] {
            let google = Scripted::answering(vec![answer(status, body), answer(status, body)]);
            let api = api(&google);
            let event = api.event("c", "a");
            assert!(matches!(event, Err(ServerError::Unavailable(_))), "{status} {body:?}: {event:?}");
            let events = api.events("c", &EventRead::Changes("s1".to_owned()), None);
            assert!(matches!(events, Err(ServerError::Unavailable(_))), "{status} {body:?}: {events:?}");
        }
    }
}

#[test]
fn a_sync_token_google_calendar_no_longer_takes_reads_the_calendar_whole() {
    let changes = EventRead::Changes("s1".to_owned());
    let since = EventRead::Since(at("2025-12-06T00:00:00Z"));
    let run_out = refusing(410, "fullSyncRequired", "Sync token is no longer valid, a full sync is required.");
    let unread = refusing(400, "invalid", "Invalid sync token value.");
    let google = Scripted::answering(vec![run_out, unread.clone(), unread]);
    let api = api(&google);
    assert!(matches!(api.events("c", &changes, None), Ok(Events::Expired)));
    assert!(matches!(api.events("c", &changes, None), Ok(Events::Expired)));
    assert_eq!(
        api.events("c", &since, None).unwrap_err(),
        ServerError::Refused("Invalid sync token value.".to_owned()),
        "a read by no token has none to lose"
    );
}

#[test]
fn a_patch_spends_three_times_what_any_other_request_does_of_the_accounts_quota() {
    // How many requests in a row Ore asks before it waits for the account's quota.
    let in_a_minute = |ask: fn(&Api)| {
        let google = Scripted::answering(vec![answer(200, r#"{"id":"a"}"#); 1000]);
        let stopwatch = Stopwatch::new();
        let api = Api::new(google.clone(), tokens(google.clone()), stopwatch.clone());
        while stopwatch.waits().is_empty() {
            ask(&api);
        }
        google.asked().len() - 1
    };
    let reads = in_a_minute(|api| drop(api.event("c", "a")));
    let patches = in_a_minute(|api| drop(api.patch("c", "a", &json!({}), Telling::Nobody, None)));
    assert_eq!(patches, reads / 3);
}

#[test]
fn a_token_turned_down_is_put_in_google_calendars_words() {
    let google = Scripted::answering(vec![answer(401, "{}"), answer(401, "{}")]);
    assert_eq!(
        api(&google).colors().unwrap_err(),
        ServerError::SignInRefused("Google no longer lets Ore reach this account’s calendars.".to_owned())
    );
    let scope = r#"{"error":{"code":403,"details":[{"reason":"ACCESS_TOKEN_SCOPE_INSUFFICIENT"}]}}"#;
    let google = Scripted::answering(vec![answer(403, scope)]);
    assert_eq!(
        api(&google).colors().unwrap_err(),
        ServerError::SignInRefused(
            "Google didn’t let Ore see and change this account’s calendars: sign in again, and allow it.".to_owned()
        )
    );
}
