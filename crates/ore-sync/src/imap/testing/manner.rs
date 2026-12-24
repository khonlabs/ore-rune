//! What a [`TestServer`](super::TestServer) answers, said as another server might say it. RFC 3501
//! §7 and §9 leave a server free to: its words come in any case, a string as a literal, what it
//! says of a message in any order and in more responses than one, messages and mailboxes in any
//! order, and what it wasn't asked at any time.

use super::connection::{Token, tokens};

/// `answer`, the responses to one command, and `news` the server has to tell beside them, in
/// another server's words.
pub(super) fn freely(answer: &[u8], news: &[String]) -> Vec<u8> {
    let mut untagged = responses(answer);
    let Some(outcome) = untagged.pop() else { return Vec::new() };
    let kind = |response: &[u8]| tokens(response).iter().take(3).map(|token| token.text()).collect::<Vec<_>>();
    // Each EXPUNGE numbers the messages as the one before left them.
    if !untagged.iter().any(|response| kind(response).last().is_some_and(|word| word == "EXPUNGE")) {
        untagged.reverse();
    }
    let mut out = b"* OK Still here\r\n* 0 recent\r\n".to_vec();
    let mut later = Vec::new();
    for response in untagged {
        let words = tokens(response);
        match (kind(response).as_slice(), words.last()) {
            ([_, _, fetch], Some(Token::List(items))) if fetch == "FETCH" => {
                let (uid, rest): (Vec<_>, Vec<_>) = items.chunks(2).partition(|item| item[0].text() == "UID");
                let (one, other) = rest.split_at(rest.len() / 2);
                out.extend(line(&words[..3], &[&uid, one].concat()));
                later.push(line(&words[..3], &[other, &uid].concat()));
            }
            ([_, status, _], Some(Token::List(items))) if status == "STATUS" => {
                out.extend(line(&words[..3], &items.chunks(2).rev().collect::<Vec<_>>()));
            }
            // Its prefix is a string, whose letters are the server's own.
            ([_, namespace, _], _) if namespace == "NAMESPACE" => {
                out.extend(said(&words));
                out.extend(b"\r\n");
            }
            ([_, list, _], _) if list == "LIST" => {
                out.extend(said(&words));
                out.extend(b" (\"CHILDINFO\" (\"SUBSCRIBED\"))\r\n");
            }
            _ => {
                out.extend(response.to_ascii_lowercase());
                out.extend(b"\r\n");
            }
        }
    }
    out.extend(news.iter().flat_map(|news| news.bytes().chain(*b"\r\n")));
    out.extend(later.into_iter().rev().flatten());
    // The tag is the client's own: it comes back as it was sent.
    let tag = outcome.iter().position(|&byte| byte == b' ').unwrap_or_default();
    out.extend(&outcome[..tag]);
    out.extend(outcome[tag..].to_ascii_lowercase());
    out.extend(b"\r\n");
    out
}

/// The response of `words`, then a list of `items`, each a name and its value.
fn line(words: &[Token], items: &[&[Token]]) -> Vec<u8> {
    let mut line = said(words);
    line.push(b' ');
    line.extend(said(&[Token::List(items.concat())]));
    line.extend(b"\r\n");
    line
}

/// `tokens`, their words in small letters and their strings as literals.
fn said(tokens: &[Token]) -> Vec<u8> {
    let mut said = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        // The parts of a multipart, and the addresses of an envelope, run together.
        let runs_on = tokens[..=index].iter().all(|token| matches!(token, Token::List(_)));
        if index > 0 && !runs_on {
            said.push(b' ');
        }
        match token {
            Token::Atom(word) => said.extend(word.to_ascii_lowercase().bytes()),
            Token::Text(bytes) => {
                said.extend(format!("{{{}}}\r\n", bytes.len()).bytes());
                said.extend(bytes);
            }
            Token::List(items) => {
                said.push(b'(');
                said.extend(self::said(items));
                said.push(b')');
            }
        }
    }
    said
}

/// `answer` a response at a time, literals and all, without its line end.
fn responses(answer: &[u8]) -> Vec<&[u8]> {
    let mut responses = Vec::new();
    let (mut start, mut at) = (0, 0);
    while let Some(end) = answer[at..].windows(2).position(|pair| pair == b"\r\n").map(|found| at + found) {
        let announced = answer[at..end].strip_suffix(b"}").and_then(|line| {
            let open = line.iter().rposition(|&byte| byte == b'{')?;
            std::str::from_utf8(&line[open + 1..]).ok()?.parse::<usize>().ok()
        });
        at = end + 2 + announced.unwrap_or_default();
        if announced.is_none() {
            responses.push(&answer[start..end]);
            start = at;
        }
    }
    responses
}
