//! The request layer answers normally with spans on or off, and telemetry stays off without an endpoint.
use axum::{Router, body::Body, http::Request, routing::get};
use foliolum_api::telemetry::{init, init_with, trace_requests};
use tower::ServiceExt;

async fn status(traced: bool, uri: &str) -> u16 {
    let app = trace_requests(Router::new().route("/api/x/{id}", get(|| async { "ok" })), traced);
    app.oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap()).await.unwrap().status().as_u16()
}

#[tokio::test]
async fn requests_are_served_with_spans_on_or_off() {
    assert_eq!(status(true, "/api/x/1").await, 200);
    assert_eq!(status(false, "/api/x/1").await, 200);
    assert_eq!(status(true, "/missing").await, 404);
}

#[test]
fn without_an_endpoint_telemetry_is_off_and_shuts_down_cleanly() {
    init_with(None).shutdown();
    init_with(Some("  ")).shutdown();
    init().shutdown();
}
