//! (Tests only.) The Gmail in memory taking whole messages in, by uploads that may break off and go on
//! (<https://developers.google.com/workspace/gmail/api/guides/uploads#resumable>): each has a place of
//! its own, keeps what bytes of its message came, says how many when asked, and does what they came
//! for once, when it has them all. A test may break it off anywhere ([`Break`]).

use ore_net::{FetchError, Progress, Request, Response};
use serde_json::Value;

use super::routes::{HOST, Reply, refused, take_in};
use super::spec::Asked;
use super::{State, header};
use crate::web::testing::Query;

/// An upload opened.
pub(super) struct Upload {
    path: String,
    metadata: Value,
    size: usize,
    /// What came of the message, from its first byte on.
    came: Vec<u8>,
    /// What Gmail answered, having the message whole.
    done: Option<Reply>,
}

/// What goes wrong with a request at the place of an upload.
#[derive(Clone, Debug)]
pub(crate) enum Break {
    /// Nothing.
    Spared,
    /// The connection does, once this many bytes of what the request carries came, all there are if
    /// it carries fewer: Gmail does with them what it would, and no one hears of it.
    After(usize),
    /// Gmail answers this instead, doing nothing.
    With(u16),
    /// Gmail turns the message down with this, saying why, and says so there from then on.
    ForGood(u16, &'static str),
    /// Gmail has the message whole, and says no more than that.
    Stalled,
    /// Gmail answers this instead, having done it all the same.
    DoneWith(u16),
    /// Nothing gets there.
    Unreachable,
    /// Gmail has let go of the upload.
    Forgotten,
}

/// What Gmail answers `request`, one that opens an upload, or one at its place.
pub(super) fn answer(state: &mut State, request: &Request) -> Result<Progress, FetchError> {
    let (path, query) = Query::split(request.url.strip_prefix(HOST).unwrap_or(&request.url));
    let Some(path) = path.strip_prefix("/upload/gmail/v1/users/me") else {
        return Ok(Response::from(refused(404, "No such service.")).into());
    };
    let Some(name) = query.get("upload_id") else { return Ok(open(state, path, request)) };
    match state.breaks.pop_front() {
        None | Some(Break::Spared) => Ok(take(state, name, request, usize::MAX)),
        Some(Break::After(bytes)) => {
            take(state, name, request, bytes);
            Err(FetchError::Unanswered("connection reset".to_owned()))
        }
        Some(Break::With(status)) => Ok(Response::from(refused(status, "Backend Error")).into()),
        Some(Break::ForGood(status, why)) => {
            let upload = state.uploads.get_mut(name).expect("an upload yet to end");
            upload.done = Some(refused(status, why));
            Ok(take(state, name, request, 0))
        }
        Some(Break::Stalled) => {
            let size = state.uploads.get(name).map(|upload| upload.size as u64);
            Ok(Progress { response: nothing(308), place: None, taken: size })
        }
        Some(Break::DoneWith(status)) => {
            take(state, name, request, usize::MAX);
            Ok(Response::from(refused(status, "Backend Error")).into())
        }
        Some(Break::Unreachable) => Err(FetchError::Unreachable("no route to host".to_owned())),
        Some(Break::Forgotten) => {
            state.uploads.remove(name);
            Ok(take(state, name, request, usize::MAX))
        }
    }
}

/// Opens an upload to `path`: where it is taken, in the header of an answer that calls itself a page
/// and holds none, as Google's upload servers answer.
fn open(state: &mut State, path: &str, request: &Request) -> Progress {
    let asked = Asked::of(request.method, &request.url, header(request, "Content-Type"), &request.body)
        .unwrap_or_else(|why| panic!("{}: {why}", request.url));
    let refused = |status, message| Response::from(refused(status, message)).into();
    if header(request, "X-Upload-Content-Type") != Some("message/rfc822") {
        return refused(400, "Media type not supported.");
    }
    let Some(size) = header(request, "X-Upload-Content-Length").and_then(|size| size.parse().ok()) else {
        return refused(400, "How long it is must be said.");
    };
    if size > asked.largest() {
        return refused(413, "Request Entity Too Large");
    }
    let Ok(metadata) = serde_json::from_slice(&request.body) else { return refused(400, "Invalid JSON.") };
    let name = state.name("u");
    let place = format!("{}&upload_id={name}", request.url);
    state.uploads.insert(name, Upload { path: path.to_owned(), metadata, size, came: Vec::new(), done: None });
    Progress { response: nothing(200), place: Some(place), taken: None }
}

/// Takes in at most `most` bytes of what `request` carries to the upload `name`, and does what the
/// message is for once it is whole. What the upload has is said to a request that carries nothing.
fn take(state: &mut State, name: &str, request: &Request, most: usize) -> Progress {
    let refused = |status, message| Response::from(refused(status, message)).into();
    let Some(upload) = state.uploads.get_mut(name) else { return refused(404, "Not Found") };
    if let Some(done) = &upload.done {
        return Response::from(done.clone()).into();
    }
    let size = upload.size;
    let whole = format!("bytes 0-{}/{size}", size - 1);
    let range = header(request, "Content-Range").unwrap_or(&whole);
    if range != format!("bytes */{size}") {
        let from = range.strip_prefix("bytes ").and_then(|range| range.split('-').next()?.parse().ok());
        let Some(from) = from.filter(|&from: &usize| from <= upload.came.len()) else {
            return refused(400, "Those bytes don't come next.");
        };
        if range != format!("bytes {from}-{}/{size}", size - 1) || from + request.body.len() != size {
            return refused(400, "Those aren't the bytes said.");
        }
        upload.came.truncate(from);
        upload.came.extend(request.body.iter().take(most));
    }
    if upload.came.len() < size {
        let taken = u64::try_from(upload.came.len()).ok().filter(|&taken| taken > 0);
        return Progress { response: nothing(308), place: None, taken };
    }
    let (path, metadata, source) = (upload.path.clone(), upload.metadata.clone(), upload.came.clone());
    let done = take_in(state, &path, &metadata, source);
    if let Some(upload) = state.uploads.get_mut(name) {
        upload.done = Some(done.clone());
    }
    Response::from(done).into()
}

/// An answer that says all it does in its header.
fn nothing(status: u16) -> Response {
    Response { status, content_type: Some("text/html; charset=UTF-8".to_owned()), retry_after: None, body: Vec::new() }
}
