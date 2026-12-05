//! `HTTPTests/HTTPServerTests.swift`, case by case; `reqwest` stands in for `URLSession`.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use crampet_http::{HttpRequest, HttpResponse, HttpServer};

#[tokio::test(flavor = "multi_thread")]
async fn port_zero_picks_a_free_port() {
    let server = HttpServer::new(0, |_| async { HttpResponse::new(204) });
    assert_eq!(server.port(), 0);
    server.start().await.unwrap();
    assert_ne!(server.port(), 0);
    server.stop();
}

#[tokio::test(flavor = "multi_thread")]
async fn passes_the_request_and_returns_the_response() {
    let server = HttpServer::new(0, |request: HttpRequest| async move {
        let token = request.headers.get("x-token").cloned().unwrap_or_default();
        HttpResponse::new(201)
            .with_header("Content-Type", "text/plain")
            .with_header("X-Path", request.path)
            .with_header("X-Method", request.method)
            .with_header("X-Token", token)
            .with_body(request.body)
    });
    server.start().await.unwrap();

    let url = format!("http://127.0.0.1:{}/v1/act?x=1", server.port());
    let response = reqwest::Client::new()
        .post(url)
        .header("X-Token", "secret")
        .body("hello")
        .send()
        .await
        .unwrap();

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
async fn answers_concurrent_requests() {
    let server = HttpServer::new(0, |request: HttpRequest| async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        HttpResponse::new(200).with_body(request.path)
    });
    server.start().await.unwrap();

    let started = Instant::now();
    let client = reqwest::Client::new();
    let mut requests = tokio::task::JoinSet::new();
    for index in 0..10 {
        let (client, port) = (client.clone(), server.port());
        requests.spawn(async move {
            let url = format!("http://127.0.0.1:{port}/{index}");
            client.get(url).send().await?.text().await
        });
    }
    let mut paths = BTreeSet::new();
    while let Some(path) = requests.join_next().await {
        paths.insert(path.unwrap().unwrap());
    }
    assert_eq!(paths, (0..10).map(|i| format!("/{i}")).collect());
    assert!(started.elapsed() < Duration::from_secs(1));
    server.stop();
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_closes_the_listener() {
    let server = HttpServer::new(0, |_| async { HttpResponse::new(200) });
    server.start().await.unwrap();
    let url = format!("http://127.0.0.1:{}/", server.port());
    reqwest::get(&url).await.unwrap();

    server.stop();
    tokio::time::sleep(Duration::from_millis(100)).await;
    // A new client, so no kept-alive connection is reused (Swift's ephemeral session).
    assert!(reqwest::Client::new().get(&url).send().await.is_err());
}

#[test]
fn header_names_are_lowercased_and_repeats_joined() {
    let request = HttpRequest::new(
        "GET",
        "/",
        [("Accept", "a"), ("accept", "b"), ("X-Id", "1")],
        Vec::new(),
    );
    assert_eq!(request.headers["x-id"], "1");
    let mut accepted: Vec<&str> = request.headers["accept"].split(", ").collect();
    accepted.sort_unstable();
    assert_eq!(accepted, ["a", "b"]);
}

/// New: Swift's limit had no test.
#[tokio::test(flavor = "multi_thread")]
async fn a_body_over_the_limit_gets_413() {
    let server = HttpServer::new(0, |_| async { HttpResponse::new(200) });
    server.start().await.unwrap();
    let url = format!("http://127.0.0.1:{}/", server.port());
    let response = reqwest::Client::new()
        .post(url)
        .body(vec![b'x'; HttpServer::MAX_REQUEST_SIZE + 1])
        .send()
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 413);
    server.stop();
}

/// New: the MCP endpoint is an axum router (13 §4).
#[tokio::test(flavor = "multi_thread")]
async fn serves_a_router() {
    let router = crampet_http::Router::new().route("/mcp", axum::routing::post(|| async { "ok" }));
    let server = HttpServer::serving(0, router);
    server.start().await.unwrap();
    let base = format!("http://127.0.0.1:{}", server.port());
    let client = reqwest::Client::new();
    let ok = client.post(format!("{base}/mcp")).send().await.unwrap();
    assert_eq!(ok.text().await.unwrap(), "ok");
    let missing = client.post(format!("{base}/other")).send().await.unwrap();
    assert_eq!(missing.status().as_u16(), 404);
    server.stop();
}
