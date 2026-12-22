//! Adding a file, or a picture its HTML shows, to a message Outlook keeps, for a message too large
//! to make in one request: a small one in one request, a larger one through an upload session, a
//! few megabytes at a time. One in between, where Outlook's words for the least a session takes can
//! be read two ways, goes the other way when a session is refused it.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ore_core::{InlineImage, OutgoingAttachment, RemoteRef, ServerError};
use serde::Deserialize;
use serde_json::{Value, json};

use super::api::{Api, asked_again, read, segment};

/// The most bytes a request carries base64-encoded: Outlook's 4 MiB a request, less room for the
/// rest of it.
pub(super) const MOST_INLINE: usize = 3_000_000;

/// The fewest bytes a file may have for an upload session to be sure to take it. Outlook asks for
/// 3 MB, in megabytes of either kind (ErrorAttachmentSizeShouldNotBeLessThanMinimumSize).
const LEAST_UPLOAD: usize = 3 * 1024 * 1024;

/// How much of a file each request of an upload session carries: a multiple of 320 KiB, as
/// Outlook asks, inside its 4 MiB a request.
const CHUNK: usize = 12 * 320 * 1024;

/// What a message is given beside its source.
pub(super) enum Part {
    /// A file the person attached.
    File(OutgoingAttachment),
    /// A picture its HTML shows, by its Content-ID.
    Picture(InlineImage),
}

impl Part {
    fn data(&self) -> &[u8] {
        match self {
            Self::File(file) => &file.data,
            Self::Picture(picture) => &picture.data,
        }
    }

    /// The fields that describe it, which a file attachment and an upload's item name alike.
    fn described(&self) -> Value {
        match self {
            Self::File(file) => json!({ "name": file.name, "contentType": file.mime_type }),
            Self::Picture(picture) => json!({
                "name": picture_name(&picture.mime_type),
                "contentType": picture.mime_type,
                "contentId": picture.content_id,
                "isInline": true,
            }),
        }
    }
}

/// A name for a picture of `mime_type`, which Outlook wants and a picture in a message has none of:
/// a client that lists it among the files says what it is.
fn picture_name(mime_type: &str) -> String {
    let kind = mime_type.strip_prefix("image/").and_then(|kind| kind.split('+').next());
    kind.map_or_else(|| "image".to_owned(), |kind| format!("image.{kind}"))
}

/// Adds `part` to `message`. Asked again, it may add it twice: the caller deletes a message a part
/// failed to go into.
pub(super) fn attach(api: &Api, message: &RemoteRef, part: &Part) -> Result<(), ServerError> {
    let path = format!("/me/messages/{}/attachments", segment(message.as_str()));
    let size = part.data().len();
    if size <= MOST_INLINE {
        return in_one_request(api, &path, part);
    }
    match in_a_session(api, &path, part) {
        Err(ServerError::Refused(_)) if size < LEAST_UPLOAD => in_one_request(api, &path, part),
        attached => attached,
    }
}

/// Adds `part` to the attachments at `path` whole, in a request that describes it.
fn in_one_request(api: &Api, path: &str, part: &Part) -> Result<(), ServerError> {
    let mut described = part.described();
    described["@odata.type"] = json!("#microsoft.graph.fileAttachment");
    described["contentBytes"] = json!(STANDARD.encode(part.data()));
    api.create(path, "application/json", described.to_string().into_bytes()).map(drop).map_err(asked_again)
}

/// Adds `part` to the attachments at `path` through an upload session, a [`CHUNK`] at a time.
fn in_a_session(api: &Api, path: &str, part: &Part) -> Result<(), ServerError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct UploadSession {
        upload_url: String,
    }
    let data = part.data();
    let mut described = part.described();
    described["attachmentType"] = json!("file");
    described["size"] = json!(data.len());
    let item = json!({ "AttachmentItem": described });
    let opened = api.create(&format!("{path}/createUploadSession"), "application/json", item.to_string().into_bytes());
    let session: UploadSession = read(&opened.map_err(asked_again)?)?;
    for (index, chunk) in data.chunks(CHUNK).enumerate() {
        let start = index * CHUNK;
        let range = format!("bytes {start}-{}/{}", start + chunk.len() - 1, data.len());
        api.upload(&session.upload_url, range, chunk.to_vec())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
