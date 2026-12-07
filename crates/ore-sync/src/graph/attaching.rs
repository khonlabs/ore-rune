//! Adding a file to a message Outlook keeps, for a message too large to make in one request: a
//! small file in one request, a larger one through an upload session, a few megabytes at a time.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ore_core::{OutgoingAttachment, RemoteRef, ServerError};
use serde::Deserialize;
use serde_json::json;

use super::api::{Api, asked_again, read, segment};

/// The most bytes a request carries base64-encoded: Outlook's 4 MiB a request, less room for the
/// rest of it.
pub(super) const MOST_INLINE: usize = 3_000_000;

/// How much of a file each request of an upload session carries: a multiple of 320 KiB, as
/// Outlook asks, inside its 4 MiB a request.
const CHUNK: usize = 12 * 320 * 1024;

/// Adds `file` to `message`. Asked again, it may add it twice: the caller deletes a message a
/// file failed to go into.
pub(super) fn attach(api: &Api, message: &RemoteRef, file: &OutgoingAttachment) -> Result<(), ServerError> {
    let path = format!("/me/messages/{}/attachments", segment(message.as_str()));
    if file.data.len() <= MOST_INLINE {
        let attachment = json!({
            "@odata.type": "#microsoft.graph.fileAttachment",
            "name": file.name,
            "contentType": file.mime_type,
            "contentBytes": STANDARD.encode(&file.data),
        });
        api.create(&path, "application/json", attachment.to_string().into_bytes()).map_err(asked_again)?;
        return Ok(());
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct UploadSession {
        upload_url: String,
    }
    let item = json!({ "AttachmentItem": {
        "attachmentType": "file",
        "name": file.name,
        "size": file.data.len(),
        "contentType": file.mime_type,
    }});
    let opened = api.create(&format!("{path}/createUploadSession"), "application/json", item.to_string().into_bytes());
    let session: UploadSession = read(&opened.map_err(asked_again)?)?;
    for (index, chunk) in file.data.chunks(CHUNK).enumerate() {
        let start = index * CHUNK;
        let range = format!("bytes {start}-{}/{}", start + chunk.len() - 1, file.data.len());
        api.upload(&session.upload_url, range, chunk.to_vec())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
