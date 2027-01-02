use serde_json::{Value, json};

use super::*;
use crate::Turn;

const KEY: &str = "sk-test-key";

fn ready(provider: Provider, model: &str) -> Ready {
    let endpoint = Endpoint::parse(provider.base().unwrap_or("http://localhost:11434/v1")).unwrap();
    Ready { provider, model: model.to_owned(), endpoint, keyed: provider.needs_key() }
}

fn prompt() -> Prompt {
    Prompt::once("Be brief.", "Hello")
}

fn body(call: &Call) -> Value {
    serde_json::from_slice(&call.body).unwrap()
}

fn header<'a>(call: &'a Call, name: &str) -> Option<&'a str> {
    call.headers.iter().find(|(header, _)| *header == name).map(|(_, value)| value.as_str())
}

fn bytes(value: Value) -> Vec<u8> {
    value.to_string().into_bytes()
}

#[test]
fn openai_is_asked_through_chat_completions_with_a_bearer_key() {
    let call = ask(&ready(Provider::OpenAi, "gpt-x"), Some(&Secret::new(KEY)), &prompt());
    assert_eq!(call.method, Method::Post);
    assert_eq!(call.url, "https://api.openai.com/v1/chat/completions");
    assert_eq!(header(&call, "Authorization"), Some("Bearer sk-test-key"));
    assert_eq!(header(&call, "Content-Type"), Some("application/json"));
    assert_eq!(
        body(&call),
        json!({ "model": "gpt-x", "stream": true, "messages": [
            { "role": "system", "content": "Be brief." },
            { "role": "user", "content": "Hello" },
        ]})
    );
}

#[test]
fn a_compatible_server_without_a_key_is_asked_without_one() {
    let call = ask(&ready(Provider::Compatible, "llama3"), None, &prompt());
    assert_eq!(call.url, "http://localhost:11434/v1/chat/completions");
    assert_eq!(header(&call, "Authorization"), None);
    let blank = ask(&ready(Provider::Compatible, "llama3"), Some(&Secret::new("  ")), &prompt());
    assert_eq!(header(&blank, "Authorization"), None);
}

#[test]
fn claude_is_asked_through_messages_with_its_version_and_key() {
    let call = ask(&ready(Provider::Claude, "claude-x"), Some(&Secret::new(KEY)), &prompt());
    assert_eq!(call.url, "https://api.anthropic.com/v1/messages");
    assert_eq!(header(&call, "x-api-key"), Some(KEY));
    assert_eq!(header(&call, "anthropic-version"), Some("2023-06-01"));
    let sent = body(&call);
    assert_eq!(sent["system"], "Be brief.");
    assert_eq!(sent["max_tokens"], 16_000);
    assert_eq!(sent["stream"], true);
    assert_eq!(sent["messages"], json!([{ "role": "user", "content": "Hello" }]));
}

#[test]
fn gemini_is_asked_for_the_model_in_its_address() {
    let call = ask(&ready(Provider::Gemini, "models/gemini-x"), Some(&Secret::new(KEY)), &prompt());
    assert_eq!(
        call.url,
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-x:streamGenerateContent?alt=sse"
    );
    assert_eq!(header(&call, "x-goog-api-key"), Some(KEY));
    let sent = body(&call);
    assert_eq!(sent["systemInstruction"]["parts"][0]["text"], "Be brief.");
    assert_eq!(sent["contents"][0]["parts"][0]["text"], "Hello");
}

#[test]
fn what_was_said_before_goes_out_in_each_providers_own_roles() {
    let prompt = Prompt {
        system: "Be brief.".to_owned(),
        turns: vec![Turn::person("Who wrote?"), Turn::model("Ada."), Turn::person("When?")],
    };
    let openai = body(&ask(&ready(Provider::OpenAi, "gpt-x"), None, &prompt));
    assert_eq!(
        openai["messages"],
        json!([
            { "role": "system", "content": "Be brief." },
            { "role": "user", "content": "Who wrote?" },
            { "role": "assistant", "content": "Ada." },
            { "role": "user", "content": "When?" },
        ])
    );
    let claude = body(&ask(&ready(Provider::Claude, "claude-x"), None, &prompt));
    assert_eq!(
        claude["messages"],
        json!([
            { "role": "user", "content": "Who wrote?" },
            { "role": "assistant", "content": "Ada." },
            { "role": "user", "content": "When?" },
        ])
    );
    let gemini = body(&ask(&ready(Provider::Gemini, "gemini-x"), None, &prompt));
    assert_eq!(
        gemini["contents"],
        json!([
            { "role": "user", "parts": [{ "text": "Who wrote?" }] },
            { "role": "model", "parts": [{ "text": "Ada." }] },
            { "role": "user", "parts": [{ "text": "When?" }] },
        ])
    );
}

#[test]
fn a_model_name_cannot_reach_out_of_its_address() {
    let call = ask(&ready(Provider::Gemini, "../files?x=1"), Some(&Secret::new(KEY)), &prompt());
    assert_eq!(
        call.url,
        "https://generativelanguage.googleapis.com/v1beta/models/..%2Ffiles%3Fx%3D1:streamGenerateContent?alt=sse"
    );
}

#[test]
fn a_call_never_shows_its_key() {
    let call = ask(&ready(Provider::OpenAi, "gpt-x"), Some(&Secret::new(KEY)), &prompt());
    let shown = format!("{call:?}");
    assert!(!shown.contains(KEY), "{shown}");
    assert!(shown.contains("Authorization"));
}

#[test]
fn chat_answers_with_the_first_choice() {
    let said =
        json!({ "choices": [{ "message": { "role": "assistant", "content": " Hi! " }, "finish_reason": "stop" }] });
    assert_eq!(answer(Provider::OpenAi, 200, &bytes(said)), Ok("Hi!".to_owned()));
    let parts = json!({ "choices": [{ "message": { "content": [{ "type": "text", "text": "A" }, { "type": "text", "text": "B" }] } }] });
    assert_eq!(answer(Provider::Compatible, 200, &bytes(parts)), Ok("AB".to_owned()));
}

#[test]
fn chat_refusals_and_filters_are_declined() {
    let refusal = json!({ "choices": [{ "message": { "content": null, "refusal": "I can't help with that." } }] });
    assert_eq!(answer(Provider::OpenAi, 200, &bytes(refusal)), Err(Failure::Declined));
    let filtered = json!({ "choices": [{ "message": { "content": "" }, "finish_reason": "content_filter" }] });
    assert_eq!(answer(Provider::OpenAi, 200, &bytes(filtered)), Err(Failure::Declined));
}

#[test]
fn an_answer_with_nothing_in_it_is_empty() {
    let nothing = json!({ "choices": [{ "message": { "content": null }, "finish_reason": "length" }] });
    assert_eq!(answer(Provider::OpenAi, 200, &bytes(nothing)), Err(Failure::Empty));
    let blank = json!({ "content": [{ "type": "text", "text": "  " }], "stop_reason": "end_turn" });
    assert_eq!(answer(Provider::Claude, 200, &bytes(blank)), Err(Failure::Empty));
}

#[test]
fn an_answer_not_shaped_as_the_api_says_is_garbled() {
    assert_eq!(answer(Provider::OpenAi, 200, b"<html>"), Err(Failure::Garbled));
    assert_eq!(answer(Provider::OpenAi, 200, &bytes(json!({ "id": "x" }))), Err(Failure::Garbled));
    assert_eq!(answer(Provider::Claude, 200, &bytes(json!({ "id": "x" }))), Err(Failure::Garbled));
    assert_eq!(answer(Provider::Gemini, 200, &bytes(json!({ "usageMetadata": {} }))), Err(Failure::Garbled));
}

#[test]
fn claude_answers_with_its_text_blocks_its_thinking_left_out() {
    let said = json!({ "content": [
        { "type": "thinking", "thinking": "Hmm." },
        { "type": "text", "text": "Hello " },
        { "type": "text", "text": "there" },
    ], "stop_reason": "end_turn" });
    assert_eq!(answer(Provider::Claude, 200, &bytes(said)), Ok("Hello there".to_owned()));
    let refusal = json!({ "content": [], "stop_reason": "refusal" });
    assert_eq!(answer(Provider::Claude, 200, &bytes(refusal)), Err(Failure::Declined));
}

#[test]
fn gemini_answers_with_its_parts_its_thoughts_left_out() {
    let said = json!({ "candidates": [{ "content": { "parts": [
        { "text": "Thinking it over", "thought": true },
        { "text": "Hi there" },
    ] }, "finishReason": "STOP" }] });
    assert_eq!(answer(Provider::Gemini, 200, &bytes(said)), Ok("Hi there".to_owned()));
}

#[test]
fn gemini_blocks_are_declined() {
    let blocked = json!({ "promptFeedback": { "blockReason": "SAFETY" } });
    assert_eq!(answer(Provider::Gemini, 200, &bytes(blocked)), Err(Failure::Declined));
    let stopped = json!({ "candidates": [{ "finishReason": "PROHIBITED_CONTENT" }] });
    assert_eq!(answer(Provider::Gemini, 200, &bytes(stopped)), Err(Failure::Declined));
}

#[test]
fn refusals_are_told_apart_by_status() {
    let error = |message: &str| bytes(json!({ "error": { "message": message, "type": "x" } }));
    assert_eq!(
        answer(Provider::OpenAi, 401, &error("Incorrect API key")),
        Err(Failure::KeyRefused("Incorrect API key".to_owned()))
    );
    assert_eq!(
        answer(Provider::OpenAi, 404, &error("No such model")),
        Err(Failure::NoModel("No such model".to_owned()))
    );
    assert_eq!(
        answer(Provider::OpenAi, 429, &error("Quota exceeded")),
        Err(Failure::Limited("Quota exceeded".to_owned()))
    );
    assert_eq!(answer(Provider::Compatible, 402, &error("No credit")), Err(Failure::Limited("No credit".to_owned())));
    assert_eq!(answer(Provider::Claude, 529, &error("Overloaded")), Err(Failure::Busy("Overloaded".to_owned())));
    assert_eq!(answer(Provider::OpenAi, 400, &error("Bad request")), Err(Failure::Refused("Bad request".to_owned())));
    assert_eq!(answer(Provider::OpenAi, 502, b"<html>Bad gateway</html>"), Err(Failure::Busy(String::new())));
}

#[test]
fn too_much_to_read_is_too_long() {
    let openai = json!({ "error": { "message": "This model's maximum context length is 8192 tokens.", "code": "context_length_exceeded" } });
    assert!(matches!(answer(Provider::OpenAi, 400, &bytes(openai)), Err(Failure::TooLong(_))));
    let claude = json!({ "type": "error", "error": { "type": "invalid_request_error", "message": "prompt is too long: 250000 tokens > 200000 maximum" } });
    assert!(matches!(answer(Provider::Claude, 400, &bytes(claude)), Err(Failure::TooLong(_))));
    assert!(matches!(answer(Provider::Compatible, 413, b""), Err(Failure::TooLong(_))));
}

#[test]
fn gemini_says_which_key_it_refused_in_a_bad_request() {
    let said = json!({ "error": { "code": 400, "message": "API key not valid. Please pass a valid API key.", "status": "INVALID_ARGUMENT",
        "details": [{ "@type": "type.googleapis.com/google.rpc.ErrorInfo", "reason": "API_KEY_INVALID" }] } });
    assert_eq!(
        answer(Provider::Gemini, 400, &bytes(said)),
        Err(Failure::KeyRefused("API key not valid. Please pass a valid API key.".to_owned()))
    );
}

#[test]
fn compatible_servers_say_why_in_their_own_ways() {
    assert_eq!(said(&json!({ "error": "model 'x' not found" })), "model 'x' not found");
    assert_eq!(said(&json!({ "detail": "Not Found" })), "Not Found");
    assert_eq!(said(&json!({ "message": "Unauthorized" })), "Unauthorized");
    assert_eq!(said(&json!({ "error": { "code": 1 } })), "");
}

#[test]
fn what_a_provider_said_is_cut_short() {
    let long = "word ".repeat(200);
    let cut = said(&json!({ "error": { "message": long } }));
    assert!(cut.chars().count() <= MOST_SAID + 1);
    assert!(cut.ends_with('…'));
}

#[test]
fn each_provider_lists_its_models_where_it_keeps_them() {
    let key = Secret::new(KEY);
    let openai = list_models(Provider::OpenAi, &ready(Provider::OpenAi, "").endpoint, Some(&key));
    assert_eq!((openai.method, openai.url.as_str()), (Method::Get, "https://api.openai.com/v1/models"));
    assert!(openai.body.is_empty());
    let gemini = list_models(Provider::Gemini, &ready(Provider::Gemini, "").endpoint, Some(&key));
    assert_eq!(gemini.url, "https://generativelanguage.googleapis.com/v1beta/models?pageSize=1000");
    let claude = list_models(Provider::Claude, &ready(Provider::Claude, "").endpoint, Some(&key));
    assert_eq!(claude.url, "https://api.anthropic.com/v1/models?limit=1000");
    assert_eq!(header(&claude, "x-api-key"), Some(KEY));
    let local = list_models(Provider::Compatible, &ready(Provider::Compatible, "").endpoint, None);
    assert_eq!(local.url, "http://localhost:11434/v1/models");
    assert!(local.headers.is_empty());
}

#[test]
fn openai_models_come_newest_first_without_those_that_dont_write() {
    let said = json!({ "object": "list", "data": [
        { "id": "gpt-old", "created": 100 },
        { "id": "text-embedding-3-large", "created": 300 },
        { "id": "gpt-new", "created": 200 },
        { "id": "whisper-1", "created": 50 },
        { "id": "gpt-image-1", "created": 400 },
        { "id": "gpt-new", "created": 200 },
    ] });
    assert_eq!(models(Provider::OpenAi, 200, &bytes(said)), Ok(vec!["gpt-new".to_owned(), "gpt-old".to_owned()]));
}

#[test]
fn openai_models_its_chat_completions_doesnt_take_are_left_out() {
    let names = ["gpt-6.3-astra", "gpt-live-1.2", "gpt-5.5-pro", "gpt-5.5", "gpt-5.3-codex", "o3-deep-research"];
    let listed: Vec<Value> = names.iter().map(|id| json!({ "id": id, "created": 100 })).collect();
    let said = bytes(json!({ "data": listed }));
    assert_eq!(models(Provider::OpenAi, 200, &said), Ok(vec!["gpt-6.3-astra".to_owned(), "gpt-5.5".to_owned()]));
    // Another server takes them all as it lists them.
    assert_eq!(models(Provider::Compatible, 200, &said).map(|names| names.len()), Ok(6));
}

#[test]
fn claude_models_keep_the_order_listed() {
    let said = json!({ "data": [
        { "type": "model", "id": "claude-newer", "created_at": "2026-01-01T00:00:00Z" },
        { "type": "model", "id": "claude-older", "created_at": "2025-01-01T00:00:00Z" },
    ], "has_more": false });
    assert_eq!(
        models(Provider::Claude, 200, &bytes(said)),
        Ok(vec!["claude-newer".to_owned(), "claude-older".to_owned()])
    );
}

#[test]
fn gemini_models_are_those_that_generate_content() {
    let said = json!({ "models": [
        { "name": "models/gemini-pro", "supportedGenerationMethods": ["generateContent", "countTokens"] },
        { "name": "models/text-embedding-004", "supportedGenerationMethods": ["embedContent"] },
        { "name": "models/gemini-flash-preview-tts", "supportedGenerationMethods": ["generateContent"] },
        { "name": "models/gemini-flash", "supportedGenerationMethods": ["generateContent"] },
    ] });
    assert_eq!(
        models(Provider::Gemini, 200, &bytes(said)),
        Ok(vec!["gemini-pro".to_owned(), "gemini-flash".to_owned()])
    );
    assert_eq!(models(Provider::Gemini, 200, b"{}"), Ok(Vec::new()));
}

#[test]
fn a_listing_refused_says_why() {
    let said = json!({ "error": { "message": "Invalid key" } });
    assert_eq!(models(Provider::OpenAi, 401, &bytes(said)), Err(Failure::KeyRefused("Invalid key".to_owned())));
    assert_eq!(models(Provider::Compatible, 200, &bytes(json!({ "models": [] }))), Err(Failure::Garbled));
}

/// A question that brings a PDF and a picture.
fn with_files() -> Prompt {
    use crate::Enclosure;
    use crate::files::Format;
    let files = vec![
        Enclosure { name: "invoice.pdf".to_owned(), format: Format::Pdf, data: b"%PDF-1.7".to_vec().into() },
        Enclosure { name: "stamp.png".to_owned(), format: Format::Png, data: b"\x89PNG".to_vec().into() },
    ];
    Prompt {
        system: "Be brief.".to_owned(),
        turns: vec![Turn { files, ..Turn::person("What is the total?") }, Turn::model("120."), Turn::person("Sure?")],
    }
}

#[test]
fn openai_takes_a_pdf_as_a_file_and_a_picture_as_an_image_ahead_of_the_words() {
    let call = ask(&ready(Provider::OpenAi, "gpt-x"), Some(&Secret::new(KEY)), &with_files());
    let messages = &body(&call)["messages"];
    assert_eq!(
        messages[1],
        json!({ "role": "user", "content": [
            { "type": "file", "file": { "filename": "invoice.pdf", "file_data": "data:application/pdf;base64,JVBERi0xLjc=" } },
            { "type": "image_url", "image_url": { "url": "data:image/png;base64,iVBORw==" } },
            { "type": "text", "text": "What is the total?" },
        ] })
    );
    // A turn that brings none is its words alone, as every compatible server takes it.
    assert_eq!(messages[2], json!({ "role": "assistant", "content": "120." }));
    assert_eq!(messages[3], json!({ "role": "user", "content": "Sure?" }));
}

#[test]
fn claude_takes_a_pdf_as_a_document_and_a_picture_as_an_image_ahead_of_the_words() {
    let call = ask(&ready(Provider::Claude, "claude-x"), Some(&Secret::new(KEY)), &with_files());
    let messages = &body(&call)["messages"];
    assert_eq!(
        messages[0],
        json!({ "role": "user", "content": [
            { "type": "document", "source": { "type": "base64", "media_type": "application/pdf", "data": "JVBERi0xLjc=" } },
            { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "iVBORw==" } },
            { "type": "text", "text": "What is the total?" },
        ] })
    );
    assert_eq!(messages[1], json!({ "role": "assistant", "content": "120." }));
}

#[test]
fn gemini_takes_files_inline_ahead_of_the_words() {
    let call = ask(&ready(Provider::Gemini, "gemini-x"), Some(&Secret::new(KEY)), &with_files());
    let contents = &body(&call)["contents"];
    assert_eq!(
        contents[0],
        json!({ "role": "user", "parts": [
            { "inlineData": { "mimeType": "application/pdf", "data": "JVBERi0xLjc=" } },
            { "inlineData": { "mimeType": "image/png", "data": "iVBORw==" } },
            { "text": "What is the total?" },
        ] })
    );
    assert_eq!(contents[1], json!({ "role": "model", "parts": [{ "text": "120." }] }));
}

#[test]
fn an_answer_that_came_whole_yet_unfinished_is_cut_short() {
    let cut = Err(Failure::CutShort("Dear Ploy, the".to_owned()));
    let choice = json!({ "message": { "content": "Dear Ploy, the " }, "finish_reason": "length" });
    assert_eq!(answer(Provider::OpenAi, 200, &bytes(json!({ "choices": [choice] }))), cut);
    let claude = json!({ "content": [{ "type": "text", "text": "Dear Ploy, the" }], "stop_reason": "max_tokens" });
    assert_eq!(answer(Provider::Claude, 200, &bytes(claude)), cut);
    let candidate = json!({ "content": { "parts": [{ "text": "Dear Ploy, the" }] }, "finishReason": "MAX_TOKENS" });
    assert_eq!(answer(Provider::Gemini, 200, &bytes(json!({ "candidates": [candidate] }))), cut);
}
