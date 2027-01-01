//! The server, over real connections made with `reqwest`.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use crampet_http::{HttpRequest, HttpResponse, HttpServer};
use tokio::sync::Barrier;

#[tokio::test(flavor = "multi_thread")]
async fn a_request_reaches_the_handler_on_a_free_port_and_its_response_comes_back() {
    // Given a server on port 0 that echoes what it was sent
    let server = HttpServer::new(0, |request: HttpRequest| async move {
        let token = request.headers.get("x-token").cloned().unwrap_or_default();
        HttpResponse::new(201)
            .with_header("Content-Type", "text/plain")
            .with_header("X-Path", request.path)
            .with_header("X-Method", request.method)
            .with_header("X-Token", token)
            .with_body(request.body)
    });
    assert_eq!(server.port(), 0);
    server.start().await.unwrap();

    // When a request with a query, a header and a body arrives
    let url = format!("http://127.0.0.1:{}/v1/act?x=1", server.port());
    let response = reqwest::Client::new()
        .post(url)
        .header("X-Token", "secret")
        .body("hello")
        .send()
        .await
        .unwrap();

    // Then the handler saw it, without the query, and its answer arrived
    assert_ne!(server.port(), 0);
    assert_eq!(response.status().as_u16(), 201);
    let header = |name: &str| response.headers()[name].to_str().unwrap().to_owned();
    assert_eq!(header("X-Path"), "/v1/act");
    assert_eq!(header("X-Method"), "POST");
    assert_eq!(header("X-Token"), "secret");
    assert_eq!(header("Content-Length"), "5");
    assert_eq!(response.text().await.unwrap(), "hello");
    server.stop();
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_requests_are_answered_at_the_same_time() {
    // Given a handler that answers only once ten requests are in it together
    let barrier = Arc::new(Barrier::new(10));
    let server = HttpServer::new(0, move |request: HttpRequest| {
        let barrier = barrier.clone();
        async move {
            barrier.wait().await;
            HttpResponse::new(200).with_body(request.path)
        }
    });
    server.start().await.unwrap();

    // When ten requests are sent at once
    let client = reqwest::Client::new();
    let mut requests = tokio::task::JoinSet::new();
    for index in 0..10 {
        let (client, port) = (client.clone(), server.port());
        requests.spawn(async move {
            let url = format!("http://127.0.0.1:{port}/{index}");
            let request = client.get(url).timeout(Duration::from_secs(5));
            request.send().await?.text().await
        });
    }
    let mut paths = BTreeSet::new();
    while let Some(path) = requests.join_next().await {
        paths.insert(path.unwrap().unwrap());
    }

    // Then each got its own answer
    assert_eq!(paths, (0..10).map(|i| format!("/{i}")).collect());
    server.stop();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_server_refuses_new_connections() {
    // Given a server that has answered a request
    let server = HttpServer::new(0, |_| async { HttpResponse::new(200) });
    server.start().await.unwrap();
    let url = format!("http://127.0.0.1:{}/", server.port());
    reqwest::get(&url).await.unwrap();

    // When it stops
    server.stop();

    // Then the listener closes; a new client each time, so no kept-alive connection is reused.
    // Windows retries a refused connection for about 2 s before it says so.
    let refused = async {
        while reqwest::Client::new().get(&url).send().await.is_ok() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), refused)
        .await
        .expect("still listening");
}

#[test]
fn header_names_are_lowercased_and_repeats_joined() {
    // Given headers that differ only in case
    let headers = [("Accept", "a"), ("accept", "b"), ("X-Id", "1")];

    // When a request is made of them
    let request = HttpRequest::new("GET", "/", headers, Vec::new());

    // Then there is one of each name, holding every value
    assert_eq!(request.headers["x-id"], "1");
    let mut accepted: Vec<&str> = request.headers["accept"].split(", ").collect();
    accepted.sort_unstable();
    assert_eq!(accepted, ["a", "b"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_body_over_the_limit_gets_413() {
    // Given a server
    let server = HttpServer::new(0, |_| async { HttpResponse::new(200) });
    server.start().await.unwrap();
    let url = format!("http://127.0.0.1:{}/", server.port());

    // When a body one byte too long is posted
    let body = vec![b'x'; HttpServer::MAX_REQUEST_SIZE + 1];
    let response = reqwest::Client::new()
        .post(url)
        .body(body)
        .send()
        .await
        .unwrap();

    // Then it's refused
    assert_eq!(response.status().as_u16(), 413);
    server.stop();
}

/// The MCP endpoint is an axum router (13 §4).
#[tokio::test(flavor = "multi_thread")]
async fn a_router_serves_its_routes_and_404s_the_rest() {
    // Given a server made of a router with one route
    let router = crampet_http::Router::new().route("/mcp", axum::routing::post(|| async { "ok" }));
    let server = HttpServer::serving(0, router);
    server.start().await.unwrap();
    let base = format!("http://127.0.0.1:{}", server.port());
    let client = reqwest::Client::new();

    // When the route and another path are posted to
    let ok = client.post(format!("{base}/mcp")).send().await.unwrap();
    let missing = client.post(format!("{base}/other")).send().await.unwrap();

    // Then only the route answers
    assert_eq!(ok.text().await.unwrap(), "ok");
    assert_eq!(missing.status().as_u16(), 404);
    server.stop();
}
