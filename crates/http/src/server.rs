//! The server, on axum.

use std::future::Future;
use std::net::{Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::http::header::{CONNECTION, CONTENT_LENGTH};
use axum::http::{HeaderName, HeaderValue, StatusCode};
use axum::response::Response;
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use tokio::net::TcpListener;
use tokio::sync::oneshot;

use crate::message::{HttpRequest, HttpResponse};

/// The one handler a server answers every request with.
pub type Handler =
    Arc<dyn Fn(HttpRequest) -> Pin<Box<dyn Future<Output = HttpResponse> + Send>> + Send + Sync>;

/// An HTTP/1.1 server on 127.0.0.1 that answers every request with one async handler, or with an
/// axum [`Router`] (the MCP endpoint's, 13 §4).
///
/// Requests are read whole (up to [`Self::MAX_REQUEST_SIZE`]) before the handler runs.
/// Connections are kept alive when the client asks for it; requests on one connection are answered
/// in order, and different connections concurrently.
#[derive(Debug)]
pub struct HttpServer {
    requested_port: u16,
    router: Router,
    listening: Mutex<Option<Listening>>,
}

#[derive(Debug)]
struct Listening {
    port: u16,
    shutdown: oneshot::Sender<()>,
}

impl HttpServer {
    /// The largest request body accepted; bigger ones get 413 and the connection is closed.
    pub const MAX_REQUEST_SIZE: usize = 16 << 20;

    /// `port` 0 lets the system pick one: read it from `port()` once `start` has returned.
    pub fn new<F, Fut>(port: u16, handler: F) -> Self
    where
        F: Fn(HttpRequest) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = HttpResponse> + Send + 'static,
    {
        let handler: Handler = Arc::new(move |request| Box::pin(handler(request)));
        let router =
            Router::new().fallback(move |request: Request| answer(handler.clone(), request));
        Self::serving(port, router)
    }

    /// Serves `router` instead of one handler.
    pub fn serving(port: u16, router: Router) -> Self {
        Self {
            requested_port: port,
            router,
            listening: Mutex::new(None),
        }
    }

    /// The port the server listens on once `start` has returned; before that, the requested port.
    pub fn port(&self) -> u16 {
        self.lock()
            .as_ref()
            .map_or(self.requested_port, |listening| listening.port)
    }

    /// Binds to 127.0.0.1 and starts serving in the background; returns once it's listening.
    pub async fn start(&self) -> Result<(), CrampetError> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, self.requested_port));
        let listener = TcpListener::bind(address)
            .await
            .map_err(|error| listen_failed(address, error))?;
        let port = listener
            .local_addr()
            .map_err(|error| listen_failed(address, error))?
            .port();
        let (shutdown, stopped) = oneshot::channel::<()>();
        let serving = axum::serve(listener, self.router.clone()).with_graceful_shutdown(async {
            let _ = stopped.await;
        });
        // Serves until `stop()`, long after this call returns.
        tokio::spawn(async move {
            let _ = serving.await;
        });
        tracing::debug!(%address, port, "http server listening");
        if let Some(previous) = self.lock().replace(Listening { port, shutdown }) {
            let _ = previous.shutdown.send(());
        }
        Ok(())
    }

    /// Stops listening at once. Idle connections close; a request in flight is still answered,
    /// then its connection closes (Swift's dropped it). Doesn't wait for either.
    pub fn stop(&self) {
        if let Some(listening) = self.lock().take() {
            let _ = listening.shutdown.send(());
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Listening>> {
        self.listening
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        self.stop();
    }
}

#[track_caller]
fn listen_failed(address: SocketAddr, error: std::io::Error) -> CrampetError {
    CrampetError::new(
        Code::Internal,
        format!("Can't listen on {address}: {error}"),
    )
    .with_source(error)
}

async fn answer(handler: Handler, request: Request) -> Response {
    let started = Instant::now();
    let (parts, body) = request.into_parts();
    // Over the limit, or a body the client stopped sending: either way there's no request.
    let Ok(body) = axum::body::to_bytes(body, HttpServer::MAX_REQUEST_SIZE).await else {
        let mut response = Response::new(Body::empty());
        *response.status_mut() = StatusCode::PAYLOAD_TOO_LARGE;
        response
            .headers_mut()
            .insert(CONNECTION, HeaderValue::from_static("close"));
        return response;
    };
    let headers = parts.headers.iter().map(|(name, value)| {
        (
            name.as_str(),
            String::from_utf8_lossy(value.as_bytes()).into_owned(),
        )
    });
    let request = HttpRequest::new(parts.method.as_str(), parts.uri.path(), headers, body);
    let response = handler(request).await;
    tracing::debug!(
        method = %parts.method,
        path = parts.uri.path(),
        status = response.status,
        elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        "http request answered"
    );
    response.into()
}

impl From<HttpResponse> for Response {
    /// hyper sets `Content-Length` and `Connection`, so the handler's are dropped, as Swift
    /// replaced them. A name or value HTTP can't carry is dropped too.
    fn from(answer: HttpResponse) -> Self {
        let mut response = Response::new(Body::from(answer.body));
        *response.status_mut() =
            StatusCode::from_u16(answer.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        for (name, value) in answer.headers {
            if let (Ok(name), Ok(value)) =
                (HeaderName::try_from(name), HeaderValue::try_from(value))
                && name != CONTENT_LENGTH
                && name != CONNECTION
            {
                response.headers_mut().append(name, value);
            }
        }
        response
    }
}
