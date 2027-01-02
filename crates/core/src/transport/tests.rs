//! The client against a gateway on the loopback interface, which is a thread and a script.
//! What the gateway does is in the test, so that a test can hold it still: streaming is shown
//! by a gateway that will not send the second piece until the first has been read.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use async_trait::async_trait;

use super::*;

const PATIENCE: Duration = Duration::from_secs(5);

const STREAM_HEAD: &str =
    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nConnection: close\r\n\r\n";

/// A connection whose request has been read.
struct Call {
    socket: TcpStream,
    head: String,
    body: String,
}

impl Call {
    fn accept(listener: &TcpListener) -> Call {
        let (socket, _) = listener.accept().unwrap();
        socket.set_read_timeout(Some(PATIENCE)).unwrap();
        socket.set_nodelay(true).unwrap();
        let mut reader = BufReader::new(&socket);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            assert_ne!(reader.read_line(&mut head).unwrap(), 0, "request cut off");
        }
        let length = head
            .lines()
            .find_map(|l| {
                l.to_ascii_lowercase()
                    .strip_prefix("content-length: ")?
                    .parse()
                    .ok()
            })
            .unwrap_or(0);
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        Call {
            socket,
            head,
            body: String::from_utf8(body).unwrap(),
        }
    }

    fn bearer(&self) -> &str {
        self.head
            .lines()
            .find_map(|l| {
                let (name, value) = l.split_once(": ")?;
                name.eq_ignore_ascii_case("authorization").then_some(value)
            })
            .unwrap_or("none")
    }

    fn write(&mut self, text: &str) {
        self.socket.write_all(text.as_bytes()).unwrap();
    }

    fn respond(&mut self, status: &str, mime: &str, body: &str) {
        self.write(&format!(
            "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ));
    }
}

fn gateway<T: Send + 'static>(
    script: impl FnOnce(TcpListener) -> T + Send + 'static,
) -> (String, JoinHandle<T>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    (base, thread::spawn(move || script(listener)))
}

/// Vends `sk-example-token-1`, and the next number after each `invalidate`.
struct Counting {
    asked: AtomicUsize,
    invalidated: AtomicUsize,
}

impl Counting {
    fn new() -> Arc<Self> {
        Arc::new(Counting {
            asked: AtomicUsize::new(0),
            invalidated: AtomicUsize::new(0),
        })
    }

    fn counts(&self) -> (usize, usize) {
        (
            self.asked.load(Ordering::SeqCst),
            self.invalidated.load(Ordering::SeqCst),
        )
    }
}

#[async_trait]
impl CredentialProvider for Counting {
    async fn token(&self) -> Result<Token, AuthError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let n = self.invalidated.load(Ordering::SeqCst) + 1;
        Ok(Token {
            value: format!("sk-example-token-{n}").into(),
            expires_at: None,
        })
    }

    async fn invalidate(&self) {
        self.invalidated.fetch_add(1, Ordering::SeqCst);
    }
}

fn client(base: &str, credentials: Arc<dyn CredentialProvider>) -> ChatClient {
    ChatClient::new(Endpoint::parse(base).unwrap(), credentials).unwrap()
}

fn request() -> ChatRequest {
    ChatRequest {
        model: "example-model".into(),
        messages: vec![Message {
            role: Role::User,
            content: "say \"hi\"\n".into(),
        }],
    }
}

fn delta(text: &str) -> String {
    format!("data: {{\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"{text}\"}},\"finish_reason\":null}}]}}\n\n")
}

const STOP: &str =
    "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n";

fn text(s: &str) -> Option<ChatEvent> {
    Some(ChatEvent::Text(s.into()))
}

/// The events of a reply to one request, and the error that ended it, if one did.
async fn collect(base: &str) -> (Vec<ChatEvent>, Option<TransportError>) {
    let mut events = Vec::new();
    let mut stream = match client(base, Counting::new()).stream(&request()).await {
        Ok(stream) => stream,
        Err(e) => return (events, Some(e)),
    };
    loop {
        match stream.next().await {
            Ok(Some(event)) => events.push(event),
            Ok(None) => return (events, None),
            Err(e) => {
                assert_eq!(stream.next().await, Ok(None), "nothing follows an error");
                return (events, Some(e));
            }
        }
    }
}

#[tokio::test]
async fn each_piece_is_yielded_before_the_gateway_sends_the_next() {
    let (seen, wait) = mpsc::channel::<()>();
    let (base, server) = gateway(move |listener| {
        let mut call = Call::accept(&listener);
        call.write(STREAM_HEAD);
        for piece in ["one", "two", "three"] {
            call.write(&delta(piece));
            // A client that collects the reply never gets here in time.
            if wait.recv_timeout(PATIENCE).is_err() {
                return None;
            }
        }
        call.write(STOP);
        call.write("data: [DONE]\n\n");
        Some(call)
    });

    let mut stream = client(&base, Counting::new())
        .stream(&request())
        .await
        .unwrap();
    for piece in ["one", "two", "three"] {
        assert_eq!(stream.next().await.unwrap(), text(piece));
        seen.send(()).unwrap();
    }
    assert_eq!(
        stream.next().await.unwrap(),
        Some(ChatEvent::Finished("stop".into()))
    );
    assert_eq!(stream.next().await.unwrap(), None);
    assert_eq!(stream.next().await.unwrap(), None);

    let call = server.join().unwrap().expect("the reply was held back");
    assert!(call
        .head
        .starts_with("POST /v1/chat/completions HTTP/1.1\r\n"));
    assert_eq!(call.bearer(), "Bearer sk-example-token-1");
    assert_eq!(
        call.body,
        r#"{"model":"example-model","messages":[{"role":"user","content":"say \"hi\"\n"}],"stream":true}"#
    );
}

#[tokio::test]
async fn a_rejected_token_is_invalidated_and_the_request_sent_once_more() {
    let (base, server) = gateway(|listener| {
        let mut first = Call::accept(&listener);
        first.respond("401 Unauthorized", "application/json", "{}");
        let mut second = Call::accept(&listener);
        second.write(STREAM_HEAD);
        second.write(&delta("hi"));
        second.write("data: [DONE]\n\n");
        assert_eq!(first.body, second.body);
        [first.bearer().to_owned(), second.bearer().to_owned()]
    });

    let credentials = Counting::new();
    let mut stream = client(&base, credentials.clone())
        .stream(&request())
        .await
        .unwrap();
    assert_eq!(stream.next().await.unwrap(), text("hi"));
    assert_eq!(stream.next().await.unwrap(), None);
    assert_eq!(credentials.counts(), (2, 1));
    assert_eq!(
        server.join().unwrap(),
        ["Bearer sk-example-token-1", "Bearer sk-example-token-2"]
    );
}

#[tokio::test]
async fn a_second_rejection_is_surfaced_and_not_retried() {
    let (base, server) = gateway(|listener| {
        for _ in 0..2 {
            let mut call = Call::accept(&listener);
            // A gateway that quotes the credential it rejects.
            let body = format!(r#"{{"error":{{"message":"bad key: {}"}}}}"#, call.bearer());
            call.respond("401 Unauthorized", "application/json", &body);
        }
        listener
    });

    let credentials = Counting::new();
    let error = client(&base, credentials.clone())
        .stream(&request())
        .await
        .err()
        .unwrap();
    assert_eq!(credentials.counts(), (2, 1));
    assert_eq!(
        error,
        TransportError::Status {
            status: 401,
            message: Some("bad key: Bearer [REDACTED]".into())
        }
    );
    let printed = format!("{error} {error:?}");
    assert!(!printed.contains("sk-example"), "{printed}");
    // A third request would have been made before the error was returned.
    let listener = server.join().unwrap();
    listener.set_nonblocking(true).unwrap();
    assert!(listener.accept().is_err(), "retried twice");
}

#[tokio::test]
async fn no_other_status_is_retried() {
    for status in ["403 Forbidden", "429 Too Many Requests", "500 Internal"] {
        let (base, server) = gateway(move |listener| {
            Call::accept(&listener).respond(status, "text/html", "<p>no</p>");
        });
        let credentials = Counting::new();
        let error = client(&base, credentials.clone())
            .stream(&request())
            .await
            .err();
        let code = status[..3].parse().unwrap();
        assert_eq!(
            error,
            Some(TransportError::Status {
                status: code,
                message: None
            })
        );
        assert_eq!(credentials.counts(), (1, 0));
        server.join().unwrap();
    }
}

#[tokio::test]
async fn a_redirect_is_not_followed() {
    let elsewhere = TcpListener::bind("127.0.0.1:0").unwrap();
    let target = elsewhere.local_addr().unwrap();
    let (base, server) = gateway(move |listener| {
        Call::accept(&listener).write(&format!(
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://{target}/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        ));
    });
    // Nobody answers at the target, so a client that follows waits for it.
    let (_, error) = tokio::time::timeout(PATIENCE, collect(&base))
        .await
        .expect("the redirect was followed");
    assert_eq!(
        error,
        Some(TransportError::Status {
            status: 307,
            message: None
        })
    );
    server.join().unwrap();
    elsewhere.set_nonblocking(true).unwrap();
    assert!(elsewhere.accept().is_err(), "the redirect was followed");
}

/// One reply with a success status, written whole.
async fn reply(mime: &'static str, body: String) -> (Vec<ChatEvent>, Option<TransportError>) {
    let (base, server) = gateway(move |listener| {
        Call::accept(&listener).write(&format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nConnection: close\r\n\r\n{body}"
        ));
    });
    let result = collect(&base).await;
    server.join().unwrap();
    result
}

#[tokio::test]
async fn a_reply_that_stops_without_saying_so_is_truncated() {
    let hi = ChatEvent::Text("hi".into());
    let stop = ChatEvent::Finished("stop".into());
    let sse = "text/event-stream";

    let cut = reply(sse, delta("hi")).await;
    assert_eq!(cut, (vec![hi.clone()], Some(TransportError::Truncated)));
    let cut = reply(sse, delta("hi") + "data: {\"choi").await;
    assert_eq!(cut, (vec![hi.clone()], Some(TransportError::Truncated)));

    // Complete, by either of the two things that say so.
    let whole = reply(sse, delta("hi") + STOP).await;
    assert_eq!(whole, (vec![hi.clone(), stop], None));
    let whole = reply(sse, delta("hi") + "data: [DONE]").await;
    assert_eq!(whole, (vec![hi], None));
}

#[tokio::test]
async fn a_connection_that_breaks_is_a_network_error() {
    // A chunked body that stops without its terminator.
    async fn broken_after(body: String) -> (Vec<ChatEvent>, Option<TransportError>) {
        let (base, server) = gateway(move |listener| {
            let mut call = Call::accept(&listener);
            call.write("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n");
            call.write(&format!("{:x}\r\n{body}\r\n", body.len()));
        });
        let result = collect(&base).await;
        server.join().unwrap();
        result
    }
    let hi = ChatEvent::Text("hi".into());
    let (events, error) = broken_after(delta("hi")).await;
    assert_eq!(events, std::slice::from_ref(&hi));
    assert!(
        matches!(error, Some(TransportError::Network(_))),
        "{error:?}"
    );

    // Unless the model was done: then there is nothing more to lose.
    let whole = broken_after(delta("hi") + STOP).await;
    assert_eq!(whole, (vec![hi, ChatEvent::Finished("stop".into())], None));
}

#[tokio::test]
async fn a_finished_reply_does_not_wait_for_the_gateway_to_hang_up() {
    let (done, wait) = mpsc::channel::<()>();
    let (base, server) = gateway(move |listener| {
        let mut call = Call::accept(&listener);
        call.write(STREAM_HEAD);
        // No `[DONE]`, and what follows the stop reason cannot undo the reply.
        call.write(&(delta("hi") + STOP + "data: {nope\n\n"));
        let _ = wait.recv_timeout(PATIENCE * 2);
    });
    let whole = tokio::time::timeout(PATIENCE, collect(&base))
        .await
        .expect("waited for the gateway");
    let finished = ChatEvent::Finished("stop".into());
    assert_eq!(whole, (vec![ChatEvent::Text("hi".into()), finished], None));
    done.send(()).unwrap();
    server.join().unwrap();
}

#[tokio::test]
async fn an_error_body_that_does_not_end_does_not_hold_back_the_status() {
    let (done, wait) = mpsc::channel::<()>();
    let (base, server) = gateway(move |listener| {
        let mut call = Call::accept(&listener);
        call.write("HTTP/1.1 502 Bad Gateway\r\nContent-Length: 100\r\n\r\n{");
        let _ = wait.recv_timeout(PATIENCE * 2);
    });
    let (_, error) = tokio::time::timeout(PATIENCE, collect(&base))
        .await
        .expect("waited for the body");
    assert_eq!(
        error,
        Some(TransportError::Status {
            status: 502,
            message: None
        })
    );
    done.send(()).unwrap();
    server.join().unwrap();
}

#[tokio::test]
async fn an_error_half_way_ends_the_reply_without_quoting_the_token() {
    let body = delta("hi")
        + "data: {\"error\":{\"message\":\"upstream refused sk-example-token-1\"}}\n\n"
        + &delta("no");
    let (events, error) = reply("text/event-stream", body).await;
    assert_eq!(events, [ChatEvent::Text("hi".into())]);
    assert_eq!(
        error,
        Some(TransportError::Gateway(Some(
            "upstream refused [REDACTED]".into()
        )))
    );
}

#[tokio::test]
async fn what_is_not_a_stream_or_not_an_event_is_an_error() {
    let (_, error) = reply("text/html", "<p>sign in</p>".into()).await;
    assert_eq!(error, Some(TransportError::NotAStream));
    let (_, error) = reply("text/event-stream", "data: {nope\n\n".into()).await;
    assert_eq!(error, Some(TransportError::Malformed("is not valid JSON")));
}

#[tokio::test]
async fn a_chunk_with_nothing_to_show_yields_nothing() {
    let body = [
        "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"\"}}]}\n\n",
        "data: {\"choices\":[],\"usage\":{\"total_tokens\":3}}\n\n",
        ": keep-alive\n\n",
        "data:\n\n",
        "data: [DONE]\n\n",
    ];
    assert_eq!(
        reply("text/event-stream", body.concat()).await,
        (vec![], None)
    );
}

#[tokio::test]
async fn a_provider_without_a_token_sends_nothing() {
    struct Empty;
    #[async_trait]
    impl CredentialProvider for Empty {
        async fn token(&self) -> Result<Token, AuthError> {
            Err(AuthError::Interrupted)
        }
        async fn invalidate(&self) {}
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let error = client(&base, Arc::new(Empty))
        .stream(&request())
        .await
        .err();
    assert_eq!(
        error,
        Some(TransportError::Credential(AuthError::Interrupted))
    );
    listener.set_nonblocking(true).unwrap();
    assert!(listener.accept().is_err());
}

/// Two runs on one provider and one client, each with its own request (`docs/decisions.md`,
/// "A run is a value, not the application's mode").
#[tokio::test]
async fn two_requests_at_once_keep_their_own_content() {
    let (base, server) = gateway(|listener| {
        let mut calls = [Call::accept(&listener), Call::accept(&listener)];
        for call in &mut calls {
            let model = if call.body.contains("\"model\":\"a\"") {
                "a"
            } else {
                "b"
            };
            call.write(STREAM_HEAD);
            call.write(&(delta(model) + "data: [DONE]\n\n"));
        }
    });
    let client = client(&base, Counting::new());
    let ask = |model: &str| {
        let request = ChatRequest {
            model: model.into(),
            ..request()
        };
        let client = &client;
        async move { client.stream(&request).await.unwrap().next().await.unwrap() }
    };
    let (a, b) = tokio::join!(ask("a"), ask("b"));
    assert_eq!((a, b), (text("a"), text("b")));
    server.join().unwrap();
}

#[test]
fn an_endpoint_a_credential_must_not_go_to_is_refused() {
    for (base, chat) in [
        (
            "https://gateway.example.com/v1",
            "https://gateway.example.com/v1/chat/completions",
        ),
        (
            "https://gateway.example.com/v1/",
            "https://gateway.example.com/v1/chat/completions",
        ),
        (
            "https://gateway.example.com",
            "https://gateway.example.com/chat/completions",
        ),
        (
            "http://127.0.0.1:4000/v1",
            "http://127.0.0.1:4000/v1/chat/completions",
        ),
        ("http://[::1]:4000", "http://[::1]:4000/chat/completions"),
        (
            "http://localhost:4000",
            "http://localhost:4000/chat/completions",
        ),
    ] {
        assert_eq!(Endpoint::parse(base).unwrap().chat.as_str(), chat);
    }
    for base in [
        "gateway.example.com",
        "file:///etc/hosts",
        "http://gateway.example.com/v1",
        "http://localhost.example.com",
        "http://127.0.0.1.example.com",
        "https://user:sk-example@gateway.example.com",
        "https://gateway.example.com/v1?key=sk-example",
        "https://gateway.example.com/#x",
    ] {
        let error = Endpoint::parse(base).unwrap_err();
        assert!(matches!(error, TransportError::Endpoint(_)), "{base}");
        assert!(!format!("{error} {error:?}").contains("sk-example"));
    }
}
