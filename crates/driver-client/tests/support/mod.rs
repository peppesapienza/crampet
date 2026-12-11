//! A fake driver on 127.0.0.1 for the tests: Swift's `DriverRouter` semantics (bearer token,
//! 404 `UNKNOWN_COMMAND`, 400 `INVALID_ARGS`, the envelope) over handlers the test sets, or a
//! handler that answers whatever bytes the test wants.

#![allow(dead_code, reason = "each test binary uses some of the support")]

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, Method, Response, Uri};
use crampet_driver_api::{
    DriverCommand, DriverEndpoint, DriverError, DriverErrorCode, DriverRawBody, DriverRawCommand,
    DriverRequest, DriverResponse, EmptyPayload, HttpMethod, RawNode, wire,
};
use crampet_driver_client::{DriverClient, Enclosing, HttpUIDriver, SnapshotRules};
use crampet_primitives::Role;
use serde::de::DeserializeOwned;
use tokio::task::JoinHandle;

pub const TOKEN: &str = "secret";

/// Snapshot rules that know no platform: these tests check the transport, and a platform's
/// rules are its adapter's (`IosRules` is crampet-device-ios's).
#[derive(Debug, Clone, Copy)]
pub struct PlainRules;

impl SnapshotRules for PlainRules {
    fn role(&self, _node: &RawNode, _enclosing: Option<Enclosing>) -> Role {
        Role::Unknown
    }

    fn text(&self, _node: &RawNode, _role: Role) -> Option<String> {
        None
    }

    fn goes_back(&self, _node: &RawNode, _role: Role, _enclosing: Option<Enclosing>) -> bool {
        false
    }
}

/// An answer, as bytes on the wire.
#[derive(Debug, Clone, Default)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn json(status: u16, body: Vec<u8>) -> Self {
        Self {
            status,
            headers: vec![("Content-Type".into(), "application/json".into())],
            body,
        }
    }

    fn error(error: &DriverError) -> Self {
        let status = match error.code {
            DriverErrorCode::Unauthorized => 401,
            DriverErrorCode::UnknownCommand => 404,
            DriverErrorCode::InvalidArguments => 400,
            _ => 200,
        };
        Self::json(
            status,
            wire::encode(&DriverResponse::<EmptyPayload>::failure(error.clone())).unwrap(),
        )
    }
}

/// A request as it arrived.
#[derive(Debug, Clone)]
pub struct Recorded {
    pub method: String,
    pub path: String,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

type Handler = Arc<dyn Fn(Recorded) -> Pin<Box<dyn Future<Output = Reply> + Send>> + Send + Sync>;

/// Routes by method and path, as `DriverRouter` does.
#[derive(Default)]
pub struct Router {
    routes: HashMap<(String, String), Handler>,
}

fn method<E: DriverEndpoint>() -> &'static str {
    match E::METHOD {
        HttpMethod::Get => "GET",
        HttpMethod::Post => "POST",
    }
}

/// The request's payload; an empty body is an empty payload, as `DriverRouter` takes it.
fn payload<P: DeserializeOwned>(body: &[u8]) -> Result<P, DriverError> {
    let body = if body.is_empty() {
        &br#"{"payload":{}}"#[..]
    } else {
        body
    };
    wire::decode::<DriverRequest<P>>(body)
        .map(|request| request.payload)
        .map_err(|error| {
            DriverError::new(
                DriverErrorCode::InvalidArguments,
                format!("Bad request body: {error}"),
            )
        })
}

impl Router {
    pub fn new() -> Self {
        Self::default()
    }

    /// Answers `C` with what `body` returns for its payload.
    pub fn handle<C, F, Fut>(&mut self, _command: C, body: F) -> &mut Self
    where
        C: DriverCommand,
        C::Payload: Send + 'static,
        C::Result: Send + 'static,
        F: Fn(C::Payload) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<C::Result, DriverError>> + Send + 'static,
    {
        let body = Arc::new(body);
        self.answer::<C>(move |request| {
            let body = body.clone();
            Box::pin(async move {
                let result = match payload::<C::Payload>(&request.body) {
                    Ok(payload) => body(payload).await,
                    Err(error) => Err(error),
                };
                match result {
                    Ok(data) => {
                        Reply::json(200, wire::encode(&DriverResponse::success(data)).unwrap())
                    }
                    Err(error) => Reply::error(&error),
                }
            })
        })
    }

    /// Answers the raw command `C` with what `body` returns for its payload.
    pub fn handle_raw<C, F, Fut>(&mut self, _command: C, body: F) -> &mut Self
    where
        C: DriverRawCommand,
        C::Payload: Send + 'static,
        C::Result: Send + 'static,
        F: Fn(C::Payload) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<C::Result, DriverError>> + Send + 'static,
    {
        let body = Arc::new(body);
        self.answer::<C>(move |request| {
            let body = body.clone();
            Box::pin(async move {
                let result = match payload::<C::Payload>(&request.body) {
                    Ok(payload) => body(payload).await,
                    Err(error) => Err(error),
                };
                match result {
                    Ok(raw) => Reply {
                        status: 200,
                        headers: raw
                            .headers()
                            .into_iter()
                            .chain([(
                                "Content-Type".to_owned(),
                                C::Result::CONTENT_TYPE.to_owned(),
                            )])
                            .collect(),
                        body: raw.body().to_vec(),
                    },
                    Err(error) => Reply::error(&error),
                }
            })
        })
    }

    /// Answers `E`'s method and path with whatever `reply` returns, past the token check.
    pub fn answer<E: DriverEndpoint>(
        &mut self,
        reply: impl Fn(Recorded) -> Pin<Box<dyn Future<Output = Reply> + Send>> + Send + Sync + 'static,
    ) -> &mut Self {
        self.routes.insert(
            (method::<E>().to_owned(), E::PATH.to_owned()),
            Arc::new(reply),
        );
        self
    }
}

/// A server running until it's dropped.
pub struct Server {
    pub port: u16,
    requests: Arc<Mutex<Vec<Recorded>>>,
    task: JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Server {
    /// Every request that arrived, in order.
    pub fn requests(&self) -> Vec<Recorded> {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn client(&self) -> DriverClient {
        DriverClient::on_port(self.port, Some(TOKEN.to_owned()))
    }

    pub fn driver(&self) -> HttpUIDriver {
        HttpUIDriver::new(self.client(), PlainRules)
    }
}

struct Shared {
    respond: Handler,
    requests: Arc<Mutex<Vec<Recorded>>>,
}

/// Serves `router` behind the bearer `token`, as a `DriverRouter` would.
pub async fn serve_router(token: Option<&str>, table: Router) -> Server {
    let token = token.map(str::to_owned);
    let routes = Arc::new(table.routes);
    let check = token.clone();
    serve(move |request: Recorded| {
        let routes = routes.clone();
        let token = check.clone();
        Box::pin(async move {
            if let Some(token) = token {
                let authorization = request
                    .headers
                    .get("authorization")
                    .and_then(|value| value.to_str().ok());
                if authorization != Some(&format!("Bearer {token}")) {
                    return Reply::error(&DriverError::new(
                        DriverErrorCode::Unauthorized,
                        "Missing or wrong token",
                    ));
                }
            }
            let key = (request.method.clone(), request.path.clone());
            match routes.get(&key) {
                Some(handler) => handler(request).await,
                None => Reply::error(&DriverError::new(
                    DriverErrorCode::UnknownCommand,
                    format!("{} {}", request.method, request.path),
                )),
            }
        })
    })
    .await
}

/// Serves `respond` for every request, as Swift's `withServer` does.
pub async fn serve(
    respond: impl Fn(Recorded) -> Pin<Box<dyn Future<Output = Reply> + Send>> + Send + Sync + 'static,
) -> Server {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let shared = Arc::new(Shared {
        respond: Arc::new(respond),
        requests: requests.clone(),
    });
    let app = axum::Router::new().fallback(answer).with_state(shared);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    Server {
        port,
        requests,
        task,
    }
}

async fn answer(
    State(shared): State<Arc<Shared>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    let request = Recorded {
        method: method.as_str().to_owned(),
        path: uri.path().to_owned(),
        headers,
        body: body.to_vec(),
    };
    shared
        .requests
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(request.clone());
    let reply = (shared.respond)(request).await;
    let mut response = Response::builder().status(reply.status);
    for (name, value) in &reply.headers {
        response = response.header(name, value);
    }
    response.body(Body::from(reply.body)).unwrap()
}

/// A loopback port nothing listens on.
pub async fn free_port() -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    listener.local_addr().unwrap().port()
}

/// A recorder of what a handler received.
pub fn recorder<T>() -> Arc<Mutex<Vec<T>>> {
    Arc::new(Mutex::new(Vec::new()))
}

pub fn taken<T: Clone>(recorder: &Arc<Mutex<Vec<T>>>) -> Vec<T> {
    recorder
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}
