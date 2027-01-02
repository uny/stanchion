//! The client for an OpenAI-compatible gateway: `/chat/completions`, streamed.
//!
//! [`ChatClient::stream`] asks the credential provider for a token per request and returns
//! once the gateway has accepted it. [`ChatStream::next`] then yields each piece of the reply
//! as it arrives: nothing is collected first, and dropping the stream closes the connection.
//!
//! **Where the credential goes.** To the [`Endpoint`] the client was built with and nowhere
//! else. Redirects are not followed, since the address in one is the gateway's to choose;
//! cleartext HTTP is accepted only for a loopback address; and text that a gateway or the
//! HTTP library supplied has the token taken out of it before it becomes part of a
//! [`TransportError`], because a gateway may quote the credential it rejects.
//!
//! **Which executor.** The caller's. The core starts none, but the HTTP client is built on
//! tokio, so these futures have to be polled inside a tokio runtime with its I/O and time
//! drivers enabled. No type of the HTTP library appears in this module's interface.

use std::collections::VecDeque;
use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use reqwest::header::{HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use reqwest::{redirect, retry, Client, Response, StatusCode, Url};
use zeroize::Zeroizing;

use crate::backend::claude_code::json::Value;
use crate::credential::{AuthError, CredentialProvider, ExposeSecret, SecretString, Token};

mod sse;
#[cfg(test)]
mod tests;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// How long the gateway may send nothing at all, before its first byte or between two. Long,
/// because a model that reasons before it answers may be silent for minutes.
const SILENCE_TIMEOUT: Duration = Duration::from_secs(600);

/// How long an error body may take. The status is known by then, and is what matters.
const ERROR_BODY_TIMEOUT: Duration = Duration::from_secs(2);

/// How much of an error body is read. One that is longer is reported by its status alone.
const MAX_ERROR_BODY: usize = 64 * 1024;

/// How much of a gateway's own message an error carries.
const MAX_MESSAGE_CHARS: usize = 1000;

/// Where requests go: a gateway's base URL, `https://gateway.example.com/v1`, to which
/// `/chat/completions` is added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    chat: Url,
    loopback: bool,
}

impl Endpoint {
    /// Refuses a URL a credential must not be sent to, or that carries one itself.
    pub fn parse(base: &str) -> Result<Self, TransportError> {
        let refuse = |why| Err(TransportError::Endpoint(why));
        let Ok(mut chat) = Url::parse(base) else {
            return refuse("is not a URL");
        };
        let loopback = chat.host_str().is_some_and(is_loopback);
        match chat.scheme() {
            "https" => {}
            "http" if loopback => {}
            "http" => return refuse("would send the credential unencrypted; use https"),
            _ => return refuse("is not an https URL"),
        }
        if !chat.username().is_empty() || chat.password().is_some() {
            return refuse("contains a user name or password");
        }
        if chat.query().is_some() || chat.fragment().is_some() {
            return refuse("contains a query or a fragment");
        }
        match chat.path_segments_mut() {
            Ok(mut path) => path.pop_if_empty().extend(["chat", "completions"]),
            Err(()) => return refuse("has no path"),
        };
        Ok(Endpoint { chat, loopback })
    }
}

fn is_loopback(host: &str) -> bool {
    let address = host.trim_start_matches('[').trim_end_matches(']');
    host == "localhost" || address.parse::<IpAddr>().is_ok_and(|a| a.is_loopback())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    System,
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub role: Role,
    pub content: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<Message>,
}

impl ChatRequest {
    fn to_json(&self) -> String {
        let text = |s: &str| Value::String(s.to_owned());
        let messages = self
            .messages
            .iter()
            .map(|message| {
                let role = match message.role {
                    Role::System => "system",
                    Role::User => "user",
                    Role::Assistant => "assistant",
                };
                Value::Object(vec![
                    ("role".into(), text(role)),
                    ("content".into(), text(&message.content)),
                ])
            })
            .collect();
        Value::Object(vec![
            ("model".into(), text(&self.model)),
            ("messages".into(), Value::Array(messages)),
            ("stream".into(), Value::Bool(true)),
        ])
        .to_json()
    }
}

/// One piece of a reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatEvent {
    /// Text to append to what came before.
    Text(String),
    /// The model stopped, and why, in the gateway's word: `stop`, `length`.
    Finished(String),
}

/// Why a request or its reply failed. Carries no credential: see the module's documentation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransportError {
    /// The base URL was refused. Says why and does not repeat the URL, which may hold a
    /// password.
    Endpoint(&'static str),
    /// The provider had no token to give.
    Credential(AuthError),
    /// The gateway could not be reached, or the connection failed.
    Network(String),
    /// The gateway answered with a status other than success, and what it said, if it said it
    /// in a shape the client knows. A 401 here is the second in a row.
    Status {
        status: u16,
        message: Option<String>,
    },
    /// The gateway reported an error after the reply had started.
    Gateway(Option<String>),
    /// The gateway answered with success and something that is not an event stream.
    NotAStream,
    /// An event could not be read. Says what was wrong with it and not what it held.
    Malformed(&'static str),
    /// The reply ended before the gateway said that it was complete.
    Truncated,
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = |m: &Option<String>| m.as_ref().map_or(String::new(), |m| format!(": {m}"));
        match self {
            TransportError::Endpoint(why) => write!(f, "the base URL {why}"),
            TransportError::Credential(e) => e.fmt(f),
            TransportError::Network(what) => write!(f, "the gateway could not be reached: {what}"),
            TransportError::Status { status, message: m } => {
                write!(f, "the gateway answered {status}{}", message(m))
            }
            TransportError::Gateway(m) => {
                write!(f, "the gateway reported an error{}", message(m))
            }
            TransportError::NotAStream => {
                f.write_str("the gateway answered with something other than an event stream")
            }
            TransportError::Malformed(what) => {
                write!(f, "the gateway sent an event that {what}")
            }
            TransportError::Truncated => f.write_str("the reply was cut off"),
        }
    }
}

impl std::error::Error for TransportError {}

/// A client for one endpoint, with the provider of the credential it takes. Usable by any
/// number of runs at once.
pub struct ChatClient {
    http: Client,
    endpoint: Endpoint,
    credentials: Arc<dyn CredentialProvider>,
}

impl ChatClient {
    pub fn new(
        endpoint: Endpoint,
        credentials: Arc<dyn CredentialProvider>,
    ) -> Result<Self, TransportError> {
        let mut http = Client::builder()
            .redirect(redirect::Policy::none())
            // The only retry is the one `stream` makes.
            .retry(retry::never())
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(SILENCE_TIMEOUT)
            // Another crate in the build may switch decompression on, and a decoder holds
            // bytes back until it has a block.
            .no_gzip()
            .no_brotli()
            .no_zstd()
            .no_deflate();
        if endpoint.loopback {
            // A proxy named in the environment would be sent a cleartext request whole, with
            // the credential in it.
            http = http.no_proxy();
        }
        Ok(ChatClient {
            http: http
                .build()
                .map_err(|e| TransportError::Network(describe(e)))?,
            endpoint,
            credentials,
        })
    }

    /// Sends `request` and returns once the gateway has started to answer it.
    ///
    /// On a 401 the provider's token is invalidated and the request is sent once more. This
    /// is settled before any of the reply is yielded, so a retry never repeats text.
    pub async fn stream(&self, request: &ChatRequest) -> Result<ChatStream, TransportError> {
        let body = request.to_json();
        let (mut response, mut token) = self.send(&body).await?;
        if response.status() == StatusCode::UNAUTHORIZED {
            drop(response);
            self.credentials.invalidate().await;
            (response, token) = self.send(&body).await?;
        }
        let status = response.status();
        if !status.is_success() {
            return Err(TransportError::Status {
                status: status.as_u16(),
                message: tokio::time::timeout(
                    ERROR_BODY_TIMEOUT,
                    read_error(response, &token.value),
                )
                .await
                .unwrap_or(None),
            });
        }
        if !is_event_stream(&response) {
            return Err(TransportError::NotAStream);
        }
        Ok(ChatStream {
            response: Some(response),
            decoder: sse::Decoder::default(),
            events: VecDeque::new(),
            ready: VecDeque::new(),
            finished: false,
            token: token.value,
        })
    }

    async fn send(&self, body: &str) -> Result<(Response, Token), TransportError> {
        let token = self
            .credentials
            .token()
            .await
            .map_err(TransportError::Credential)?;
        let bearer = Zeroizing::new(format!("Bearer {}", token.value.expose_secret()));
        let mut bearer = HeaderValue::from_str(&bearer).map_err(|_| {
            TransportError::Credential(AuthError::Malformed("cannot be sent in a header"))
        })?;
        bearer.set_sensitive(true);
        let response = self
            .http
            .post(self.endpoint.chat.clone())
            .header(AUTHORIZATION, bearer)
            .header(CONTENT_TYPE, "application/json")
            .header(ACCEPT, "text/event-stream")
            .body(body.to_owned())
            .send()
            .await
            .map_err(|e| TransportError::Network(redact(describe(e), &token.value)))?;
        Ok((response, token))
    }
}

/// A reply in progress. Dropping it closes the connection, which is how a run is interrupted.
pub struct ChatStream {
    /// `None` once the reply has ended, however it ended.
    response: Option<Response>,
    decoder: sse::Decoder,
    /// Events received and not yet read.
    events: VecDeque<Vec<u8>>,
    /// Pieces read from an event and not yet yielded.
    ready: VecDeque<ChatEvent>,
    /// The model said why it stopped.
    finished: bool,
    /// Kept to take it out of an error the gateway reports half way.
    token: SecretString,
}

impl ChatStream {
    /// The next piece of the reply, as soon as it is there; `None` when the reply is
    /// complete. After an error or the end there is nothing more.
    pub async fn next(&mut self) -> Result<Option<ChatEvent>, TransportError> {
        let result = self.advance().await;
        if !matches!(result, Ok(Some(_))) {
            self.response = None;
            self.events.clear();
        }
        result
    }

    async fn advance(&mut self) -> Result<Option<ChatEvent>, TransportError> {
        loop {
            if let Some(event) = self.ready.pop_front() {
                return Ok(Some(event));
            }
            // The reply is whole once the model has said why it stopped. A gateway may leave
            // out the marker and keep the connection open, so nothing more is waited for. What
            // may still come, such as token counts, is not read today.
            if self.finished {
                return Ok(None);
            }
            if let Some(data) = self.events.pop_front() {
                if data == b"[DONE]" {
                    return Ok(None);
                }
                // An event with nothing in it is a way to keep the connection open.
                if !data.trim_ascii().is_empty() {
                    self.read_event(&data)?;
                }
                continue;
            }
            let Some(response) = &mut self.response else {
                return Ok(None);
            };
            match response.chunk().await {
                Ok(Some(bytes)) => self
                    .decoder
                    .push(&bytes, &mut self.events)
                    .map_err(|sse::TooLong| TransportError::Malformed("is too long"))?,
                Ok(None) => {
                    // A gateway may leave out the blank line after the marker.
                    let last = std::mem::take(&mut self.decoder).finish();
                    return if last.as_deref() == Some(b"[DONE]") {
                        Ok(None)
                    } else {
                        Err(TransportError::Truncated)
                    };
                }
                Err(e) => return Err(TransportError::Network(redact(describe(e), &self.token))),
            }
        }
    }

    fn read_event(&mut self, data: &[u8]) -> Result<(), TransportError> {
        let text =
            std::str::from_utf8(data).map_err(|_| TransportError::Malformed("is not text"))?;
        let chunk =
            Value::parse(text).map_err(|_| TransportError::Malformed("is not valid JSON"))?;
        if chunk.get("error").is_some_and(|e| *e != Value::Null) {
            return Err(TransportError::Gateway(error_message(&chunk, &self.token)));
        }
        // A chunk without a choice carries something else, such as token counts.
        let choice = chunk
            .get("choices")
            .and_then(Value::as_array)
            .and_then(<[Value]>::first);
        let Some(choice) = choice else {
            return Ok(());
        };
        let text = choice
            .get("delta")
            .and_then(|delta| delta.get("content"))
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty());
        if let Some(text) = text {
            self.ready.push_back(ChatEvent::Text(text.to_owned()));
        }
        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
            self.finished = true;
            self.ready.push_back(ChatEvent::Finished(reason.to_owned()));
        }
        Ok(())
    }
}

fn is_event_stream(response: &Response) -> bool {
    response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("text/event-stream"))
}

/// What the gateway said was wrong, from the body of a response that is not a success. A body
/// that is too long, cut off or not JSON says nothing: the status is reported on its own.
async fn read_error(mut response: Response, token: &SecretString) -> Option<String> {
    let mut body = Vec::new();
    while let Some(bytes) = response.chunk().await.ok()? {
        if body.len() + bytes.len() > MAX_ERROR_BODY {
            return None;
        }
        body.extend_from_slice(&bytes);
    }
    error_message(&Value::parse(std::str::from_utf8(&body).ok()?).ok()?, token)
}

/// The message in `{"error": {"message": …}}`, or in `{"error": …}` where that is text.
fn error_message(body: &Value, token: &SecretString) -> Option<String> {
    let error = body.get("error")?;
    let message = error.get("message").unwrap_or(error).as_str()?;
    // Redacted whole and then cut, so that the cut cannot leave half a token behind.
    let message = redact(message.to_owned(), token);
    Some(message.chars().take(MAX_MESSAGE_CHARS).collect())
}

fn redact(text: String, token: &SecretString) -> String {
    match token.expose_secret() {
        // An empty pattern matches between every two characters.
        "" => text,
        token => text.replace(token, "[REDACTED]"),
    }
}

/// An error of the HTTP library with its causes, and without the URL.
fn describe(error: reqwest::Error) -> String {
    let error = error.without_url();
    let mut text = error.to_string();
    let mut source = std::error::Error::source(&error);
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}
