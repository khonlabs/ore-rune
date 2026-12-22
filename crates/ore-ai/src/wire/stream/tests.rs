use serde_json::json;

use super::*;

/// The whole answer `provider` gave in `chunks`, each heard in turn, and the text each added.
fn heard(provider: Provider, chunks: &[&str]) -> (Vec<String>, Result<String, Failure>) {
    let mut listening = Listening::new(provider);
    let added = chunks.iter().map(|chunk| listening.hear(chunk.as_bytes())).collect();
    (added, listening.end(200))
}

fn event(value: &Value) -> String {
    format!("data: {value}\n\n")
}

#[test]
fn chat_completions_come_a_piece_at_a_time() {
    let first = event(&json!({ "choices": [{ "delta": { "role": "assistant", "content": "Hel" } }] }));
    let second = event(&json!({ "choices": [{ "delta": { "content": "lo" }, "finish_reason": null }] }));
    let last = format!("{}data: [DONE]\n\n", event(&json!({ "choices": [{ "delta": {}, "finish_reason": "stop" }] })));
    let (added, answer) = heard(Provider::OpenAi, &[&first, &second, &last]);
    assert_eq!(added, ["Hel", "lo", ""]);
    assert_eq!(answer, Ok("Hello".to_owned()));
}

#[test]
fn an_event_split_anywhere_reads_the_same() {
    let whole = format!(
        "{}{}",
        event(&json!({ "choices": [{ "delta": { "content": "สวัสดี" } }] })),
        event(&json!({ "choices": [{ "delta": { "content": " ครับ" } }] }))
    );
    for cut in 1..whole.len() {
        let mut listening = Listening::new(Provider::Compatible);
        let bytes = whole.as_bytes();
        let mut text = listening.hear(&bytes[..cut]);
        text.push_str(&listening.hear(&bytes[cut..]));
        assert_eq!(text, "สวัสดี ครับ", "cut at {cut}");
        assert_eq!(listening.so_far(), "สวัสดี ครับ");
        assert_eq!(listening.end(200), Ok("สวัสดี ครับ".to_owned()));
    }
}

#[test]
fn claude_writes_in_text_deltas_its_thinking_left_out() {
    let stream = [
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"Hmm.\"}}\n\n",
        "event: ping\ndata: {\"type\":\"ping\"}\n\n",
        "event: content_block_delta\r\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello\"}}\r\n\r\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\" there\"}}\n\n",
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
    ];
    let (added, answer) = heard(Provider::Claude, &stream);
    assert_eq!(added.concat(), "Hello there");
    assert_eq!(answer, Ok("Hello there".to_owned()));
}

#[test]
fn claude_declining_is_declined_whatever_it_wrote() {
    let stream = [
        "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"I\"}}\n\n",
        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"refusal\"}}\n\n",
    ];
    assert_eq!(heard(Provider::Claude, &stream).1, Err(Failure::Declined));
}

#[test]
fn an_answer_that_breaks_off_says_why() {
    let overloaded = [
        "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Hel\"}}\n\n",
        "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n",
    ];
    assert_eq!(heard(Provider::Claude, &overloaded).1, Err(Failure::Busy("Overloaded".to_owned())));
    let limited = [event(&json!({ "error": { "message": "Slow down", "type": "rate_limit_exceeded" } }))];
    let limited: Vec<&str> = limited.iter().map(String::as_str).collect();
    assert_eq!(heard(Provider::OpenAi, &limited).1, Err(Failure::Limited("Slow down".to_owned())));
    let gemini = [event(&json!({ "error": { "code": 503, "message": "Try later", "status": "UNAVAILABLE" } }))];
    let gemini: Vec<&str> = gemini.iter().map(String::as_str).collect();
    assert_eq!(heard(Provider::Gemini, &gemini).1, Err(Failure::Busy("Try later".to_owned())));
}

#[test]
fn gemini_writes_in_candidates_its_thoughts_left_out() {
    let first = event(&json!({ "candidates": [{ "content": { "parts": [
        { "text": "Thinking", "thought": true }, { "text": "Hi" },
    ] } }] }));
    let second =
        event(&json!({ "candidates": [{ "content": { "parts": [{ "text": " there" }] }, "finishReason": "STOP" }] }));
    let (added, answer) = heard(Provider::Gemini, &[&first, &second]);
    assert_eq!(added, ["Hi", " there"]);
    assert_eq!(answer, Ok("Hi there".to_owned()));
}

#[test]
fn gemini_stopping_for_safety_is_declined_only_when_it_wrote_nothing() {
    let blocked = event(&json!({ "promptFeedback": { "blockReason": "SAFETY" } }));
    assert_eq!(heard(Provider::Gemini, &[&blocked]).1, Err(Failure::Declined));
    let stopped = event(&json!({ "candidates": [{ "finishReason": "SAFETY" }] }));
    assert_eq!(heard(Provider::Gemini, &[&stopped]).1, Err(Failure::Declined));
    let wrote = event(&json!({ "candidates": [{ "content": { "parts": [{ "text": "Some of it" }] } }] }));
    assert_eq!(heard(Provider::Gemini, &[&wrote, &stopped]).1, Ok("Some of it".to_owned()));
}

#[test]
fn chat_refusals_and_filters_are_declined() {
    let refusal = event(&json!({ "choices": [{ "delta": { "refusal": "I can't help with that." } }] }));
    assert_eq!(heard(Provider::OpenAi, &[&refusal]).1, Err(Failure::Declined));
    let filtered = event(&json!({ "choices": [{ "delta": {}, "finish_reason": "content_filter" }] }));
    assert_eq!(heard(Provider::OpenAi, &[&filtered]).1, Err(Failure::Declined));
}

#[test]
fn a_server_that_answers_in_one_piece_is_read_whole() {
    let whole = json!({ "choices": [{ "message": { "content": " Hi! " }, "finish_reason": "stop" }] }).to_string();
    let (added, answer) = heard(Provider::Compatible, &[&whole[..10], &whole[10..]]);
    assert_eq!(added, ["", ""]);
    assert_eq!(answer, Ok("Hi!".to_owned()));
}

#[test]
fn a_refusal_is_read_from_its_status_and_what_it_says() {
    let mut listening = Listening::new(Provider::OpenAi);
    listening.hear(json!({ "error": { "message": "Incorrect API key" } }).to_string().as_bytes());
    assert_eq!(listening.end(401), Err(Failure::KeyRefused("Incorrect API key".to_owned())));
    assert_eq!(Listening::new(Provider::Claude).end(529), Err(Failure::Busy(String::new())));
}

#[test]
fn events_that_say_nothing_are_an_empty_answer() {
    let done = "data: [DONE]\n\n";
    assert_eq!(heard(Provider::OpenAi, &[done]).1, Err(Failure::Empty));
    let blank = event(&json!({ "choices": [{ "delta": { "content": "  " } }] }));
    assert_eq!(heard(Provider::OpenAi, &[&blank]).1, Err(Failure::Empty));
}

#[test]
fn the_last_event_counts_without_a_blank_line_after_it() {
    let cut = "data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}";
    assert_eq!(heard(Provider::OpenAi, &[cut]).1, Ok("Hi".to_owned()));
}

#[test]
fn an_answer_the_model_had_no_room_to_finish_is_cut_short_not_whole() {
    let cut = |text: &str| Err(Failure::CutShort(text.to_owned()));
    let first = event(&json!({ "choices": [{ "delta": { "content": "Dear Ploy, the" } }] }));
    let last = event(&json!({ "choices": [{ "delta": {}, "finish_reason": "length" }] }));
    assert_eq!(heard(Provider::OpenAi, &[&first, &last, "data: [DONE]\n\n"]).1, cut("Dear Ploy, the"));

    // Some end with the words that were the last to fit.
    let last = event(&json!({ "choices": [{ "delta": { "content": " deck" }, "finish_reason": "length" }] }));
    assert_eq!(heard(Provider::Compatible, &[&first, &last]).1, cut("Dear Ploy, the deck"));
    let candidate = json!({ "content": { "parts": [{ "text": "Dear Ploy, " }] }, "finishReason": "MAX_TOKENS" });
    assert_eq!(heard(Provider::Gemini, &[&event(&json!({ "candidates": [candidate] }))]).1, cut("Dear Ploy,"));

    let first = event(&json!({ "type": "content_block_delta", "delta": { "type": "text_delta", "text": "Dear" } }));
    for reason in ["max_tokens", "model_context_window_exceeded"] {
        let last = event(&json!({ "type": "message_delta", "delta": { "stop_reason": reason } }));
        assert_eq!(heard(Provider::Claude, &[&first, &last]).1, cut("Dear"));
    }

    // All its room went to thinking.
    let last = event(&json!({ "type": "message_delta", "delta": { "stop_reason": "max_tokens" } }));
    assert_eq!(heard(Provider::Claude, &[&last]).1, cut(""));
}
