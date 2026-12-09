//! With an endpoint set, a finished span reaches the collector as an OTLP/HTTP POST to /v1/traces.
//! This is the check that the exporter works under tokio's runtime (no reactor panic on the SDK's
//! export threads).
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

#[tokio::test(flavor = "multi_thread")]
async fn a_span_is_posted_to_the_collector() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut s = stream.unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..n]).lines().next().unwrap_or("").to_string();
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            let _ = tx.send(head);
        }
    });
    let telemetry = foliolum_api::telemetry::init_with(Some(&format!("http://127.0.0.1:{port}")));
    tracing::info_span!("probe").in_scope(|| tracing::info!("hello"));
    telemetry.shutdown();
    let mut heads = Vec::new();
    while let Ok(h) = rx.recv_timeout(Duration::from_secs(10)) {
        heads.push(h);
        if heads.iter().any(|h| h.contains("/v1/traces")) {
            break;
        }
    }
    assert!(heads.iter().any(|h| h.starts_with("POST /v1/traces")), "got {heads:?}");
}
