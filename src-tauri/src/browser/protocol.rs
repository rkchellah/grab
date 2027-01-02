//! The messages with the extension (docs/PLANNING.md, "Contract for C2"): JSON,
//! each after its length, as Chrome frames them.
//! https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging#native-messaging-host-protocol

use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::downloads::{Cookie, SignIn};

/// The most one message may hold. Chrome allows far more.
pub const LIMIT: usize = 256 * 1024;
const LONGEST_LINK: usize = 8192;
const VERSION: u64 = 1;

#[derive(Debug, PartialEq, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Request {
    Ping {},
    /// From the button or the menu: open the add dialog.
    Send {
        url: String,
        /// The YouTube sign-in, when the user has switched it on.
        #[serde(default)]
        cookies: Vec<Cookie>,
    },
    /// A download Chrome was about to make.
    Catch {
        url: String,
        file_name: Option<String>,
        size: Option<u64>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Refusal {
    GrabClosed,
    InvalidLink,
    BadMessage,
    TooLarge,
    NewerVersion,
    Refused,
}

pub fn parse(bytes: &[u8]) -> Result<Request, Refusal> {
    let mut message: Value = serde_json::from_slice(bytes).map_err(|_| Refusal::BadMessage)?;
    let version = message.as_object_mut().and_then(|map| map.remove("v"));
    match version.as_ref().and_then(Value::as_u64) {
        Some(VERSION) => {}
        Some(newer) if newer > VERSION => return Err(Refusal::NewerVersion),
        _ => return Err(Refusal::BadMessage),
    }
    let request: Request = serde_json::from_value(message).map_err(|_| Refusal::BadMessage)?;
    match &request {
        Request::Send { url, .. } | Request::Catch { url, .. } if url.len() > LONGEST_LINK => {
            Err(Refusal::InvalidLink)
        }
        Request::Send { url, cookies } if !SignIn::accepts(url, cookies) => {
            Err(Refusal::BadMessage)
        }
        _ => Ok(request),
    }
}

pub fn reply(outcome: Result<(), Refusal>) -> Vec<u8> {
    let message = match outcome {
        Ok(()) => json!({ "v": VERSION, "type": "ok" }),
        Err(kind) => json!({ "v": VERSION, "type": "error", "kind": kind }),
    };
    message.to_string().into_bytes()
}

/// One message. A length over the limit is refused without reading the rest.
pub fn read_frame(input: &mut impl Read) -> Result<Vec<u8>, Refusal> {
    let mut length = [0; 4];
    input
        .read_exact(&mut length)
        .map_err(|_| Refusal::BadMessage)?;
    let length = length_of(length)?;
    let mut body = vec![0; length];
    input
        .read_exact(&mut body)
        .map_err(|_| Refusal::BadMessage)?;
    Ok(body)
}

pub fn length_of(prefix: [u8; 4]) -> Result<usize, Refusal> {
    let length = u32::from_ne_bytes(prefix) as usize;
    if length > LIMIT {
        return Err(Refusal::TooLarge);
    }
    Ok(length)
}

pub fn frame(body: &[u8]) -> Vec<u8> {
    let mut framed = (body.len() as u32).to_ne_bytes().to_vec();
    framed.extend_from_slice(body);
    framed
}

pub fn write_frame(output: &mut impl Write, body: &[u8]) -> io::Result<()> {
    output.write_all(&frame(body))?;
    output.flush()
}

#[cfg(test)]
mod tests {
    use super::{LIMIT, LONGEST_LINK, Refusal, Request, frame, parse, read_frame, reply};

    #[test]
    fn only_the_messages_of_the_contract_are_read() {
        let read = |text: &str| parse(text.as_bytes());
        assert_eq!(read(r#"{"v":1,"type":"ping"}"#), Ok(Request::Ping {}));
        assert_eq!(
            read(r#"{"v":1,"type":"catch","url":"u","fileName":"a.zip","size":5}"#),
            Ok(Request::Catch {
                url: "u".into(),
                file_name: Some("a.zip".into()),
                size: Some(5),
            })
        );
        assert_eq!(
            read(r#"{"v":2,"type":"ping","new":1}"#),
            Err(Refusal::NewerVersion)
        );
        for bad in [
            "",
            "[]",
            r#"{"type":"ping"}"#,
            r#"{"v":1}"#,
            r#"{"v":1,"type":"run"}"#,
            r#"{"v":1,"type":"ping","url":"u"}"#,
            r#"{"v":1,"type":"send"}"#,
            // Cookies go only with YouTube.
            r#"{"v":1,"type":"send","url":"https://a.test/","cookies":[{"name":"a","value":"b","domain":".youtube.com","path":"/","secure":true}]}"#,
            r#"{"v":1,"type":"send","url":"https://youtu.be/a","cookies":[{"name":"a"}]}"#,
            r#"{"v":1,"type":"catch","url":"https://youtu.be/a","cookies":[]}"#,
            r#"{"v":1,"type":"catch","url":"u","size":-1}"#,
        ] {
            assert_eq!(read(bad), Err(Refusal::BadMessage), "{bad}");
        }
        let long = format!(
            r#"{{"v":1,"type":"send","url":"{}"}}"#,
            "x".repeat(LONGEST_LINK + 1)
        );
        assert_eq!(read(&long), Err(Refusal::InvalidLink));
    }

    #[test]
    fn a_message_is_framed_by_its_length_and_limited() {
        assert_eq!(read_frame(&mut &frame(b"{}")[..]), Ok(b"{}".to_vec()));
        let huge = (LIMIT as u32 + 1).to_ne_bytes();
        assert_eq!(read_frame(&mut &huge[..]), Err(Refusal::TooLarge));
        let cut = &frame(b"{}")[..5];
        assert_eq!(read_frame(&mut &cut[..]), Err(Refusal::BadMessage));
        assert_eq!(
            reply(Err(Refusal::GrabClosed)),
            br#"{"kind":"grabClosed","type":"error","v":1}"#
        );
    }
}
