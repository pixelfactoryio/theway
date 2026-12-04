//! The dashboard's app on a fixed port, a route that fails, the body limit, the stream of the home's changes, and the
//! history's line counts.

use axum::Router;
use axum::response::Response;
use axum::routing::get;
use regex::Regex;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast::{Sender, channel};

use crate::dashboard::server::{HandlerError, Log, app, app_with};
use crate::dashboard::watch::watch;
use crate::dashboard::write::line_counts;

const TOKEN: &str = "abababababababababababababababababababababababababababababababab";

/// A response read off the wire: its status, its headers (names lowercased) and its body.
struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// Serves `router` on `127.0.0.1:0` and returns the address it listens on.
async fn serve(router: Router) -> std::net::SocketAddr {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    addr
}

/// A raw HTTP/1.1 `GET <path>` with `Host: <host>`, read to the end.
async fn get_raw(addr: std::net::SocketAddr, path: &str, host: &str) -> Answer {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let headers = lines
        .filter_map(|l| l.split_once(": "))
        .map(|(n, v)| (n.to_lowercase(), v.to_string()))
        .collect();
    Answer {
        status,
        headers,
        body: body.to_string(),
    }
}

/// A sink that keeps every line it gets.
fn sink() -> (Log, Arc<Mutex<Vec<String>>>) {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let kept = lines.clone();
    let log: Log = Arc::new(move |m: &str| kept.lock().unwrap().push(m.to_string()));
    (log, lines)
}

/// A channel of changes nothing sends to.
fn quiet() -> Sender<()> {
    channel(1).0
}

#[tokio::test]
async fn on_port_80_a_loopback_host_with_no_port_is_served_a_foreign_host_still_gets_403() {
    let home = tempfile::tempdir().unwrap();
    let (log, _) = sink();
    let addr = serve(app(
        home.path().to_path_buf(),
        None,
        80,
        None,
        TOKEN.to_string(),
        quiet(),
        log,
    ))
    .await;
    for host in ["127.0.0.1", "localhost", "127.0.0.1:80", "localhost:80"] {
        assert_eq!(
            get_raw(addr, "/api/projects", host).await.status,
            200,
            "{host}"
        );
    }
    for host in ["example.com", "example.com:80"] {
        let res = get_raw(addr, "/api/projects", host).await;
        assert_eq!(res.status, 403, "{host}");
        assert_eq!(res.body, r#"{"error":"forbidden host"}"#);
        assert!(
            res.header("content-security-policy")
                .unwrap_or("")
                .contains("default-src 'none'")
        );
    }
}

#[tokio::test]
async fn an_error_thrown_past_a_route_answers_a_json_500_and_one_escaped_theway_line() {
    let home = tempfile::tempdir().unwrap();
    let (log, lines) = sink();
    let extra = Router::new().route(
        "/api/boom",
        get(|| async { Err::<Response, HandlerError>(HandlerError("first\nsecond".to_string())) }),
    );
    let addr = serve(app_with(
        home.path().to_path_buf(),
        None,
        4870,
        None,
        TOKEN.to_string(),
        log,
        extra,
    ))
    .await;
    let res = get_raw(addr, "/api/boom", "127.0.0.1:4870").await;
    assert_eq!(res.status, 500);
    assert_eq!(
        res.header("content-type"),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(res.header("cache-control"), Some("no-store"));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&res.body).unwrap(),
        serde_json::json!({ "error": "first\nsecond" })
    );
    let lines = lines.lock().unwrap().clone();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(lines[0], "GET /api/boom: first\\nsecond");
    assert!(
        Regex::new(r"^GET /api/boom 500 \d+ms$")
            .unwrap()
            .is_match(&lines[1])
    );
}

#[test]
fn line_counts_of_two_versions() {
    // The newest version against the one before it, the oldest against an empty file.
    let text = |i: usize| format!("line\n{}", "x\n".repeat(i));
    assert_eq!(line_counts(&text(20), &text(21)), (1, 0));
    assert_eq!(line_counts("", &text(2)), (3, 0));
}

#[tokio::test]
async fn a_body_past_the_collect_limit_gets_413_one_that_cannot_be_read_400() {
    use crate::dashboard::server::guards::over_limit;
    use axum::body::{Body, to_bytes};
    let limited = to_bytes(Body::from(vec![0u8; 3]), 2).await.unwrap_err();
    assert!(over_limit(&limited));
    let home = tempfile::tempdir().unwrap();
    let (log, _) = sink();
    let addr = serve(app(
        home.path().to_path_buf(),
        None,
        4870,
        None,
        TOKEN.to_string(),
        quiet(),
        log,
    ))
    .await;
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let request = format!(
        "POST /api/changes/check HTTP/1.1\r\nHost: 127.0.0.1:4870\r\nOrigin: http://127.0.0.1:4870\r\n\
         X-Theway-Token: {TOKEN}\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n"
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw);
    assert!(text.starts_with("HTTP/1.1 400 "), "{text}");
    assert!(text.ends_with(r#"{"error":"invalid body"}"#), "{text}");
}

#[tokio::test]
async fn a_file_written_under_the_home_once_the_stream_is_open_is_sent_as_changed() {
    let home = tempfile::tempdir().unwrap();
    let (changed, _) = channel(16);
    let _watch = watch(home.path(), changed.clone()).unwrap();
    let (log, _) = sink();
    let addr = serve(app(
        home.path().to_path_buf(),
        None,
        4870,
        None,
        TOKEN.to_string(),
        changed,
        log,
    ))
    .await;
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(b"GET /api/events HTTP/1.1\r\nHost: 127.0.0.1:4870\r\n\r\n")
        .await
        .unwrap();
    let mut reader = BufReader::new(stream);
    let mut head = Vec::new();
    let mut line = String::new();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            line.clear();
            reader.read_line(&mut line).await.unwrap();
            if line == "\r\n" {
                break;
            }
            head.push(line.trim_end().to_lowercase());
        }
    })
    .await
    .unwrap();
    assert!(head[0].starts_with("http/1.1 200 "), "{head:?}");
    assert!(
        head.contains(&"content-type: text/event-stream".to_string()),
        "{head:?}"
    );
    assert!(
        head.contains(&"cache-control: no-store".to_string()),
        "{head:?}"
    );
    std::fs::write(home.path().join("dashboard.json"), "{}").unwrap();
    let got = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            line.clear();
            if reader.read_line(&mut line).await.unwrap() == 0 {
                return false;
            }
            if line.contains("event: changed") {
                return true;
            }
        }
    })
    .await;
    assert_eq!(got, Ok(true));
}
