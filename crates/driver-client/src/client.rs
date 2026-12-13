use std::error::Error as _;
use std::fmt;
use std::time::{Duration, Instant};

use crampet_driver_api::{
    DriverCommand, DriverEndpoint, DriverError, DriverErrorCode, DriverRawBody, DriverRawCommand,
    DriverRequest, DriverResponse, EmptyPayload, HttpMethod, wire,
};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_primitives::wire::swift_duration;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use serde::de::DeserializeOwned;

/// The host's typed client for the driver's HTTP API (docs/08-interfaces.md §1):
/// `client.send(SnapshotCommand, SnapshotPayload::new(app)).await`.
///
/// Errors are `CrampetError`s: a `DriverError` maps to the matching code (`TARGET_NOT_FOUND`, …),
/// transport failures to `DRIVER_UNAVAILABLE` or `TIMEOUT`, an undecodable reply to
/// `DRIVER_PROTOCOL_MISMATCH`. Dropping a call's future cancels it.
#[derive(Clone)]
pub struct DriverClient {
    base_url: String,
    /// The HTTP timeout when a call doesn't pass its own.
    timeout: Duration,
    token: Option<String>,
    http: reqwest::Client,
}

impl DriverClient {
    pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);

    /// `base_url` is the driver's origin, e.g. `http://127.0.0.1:8100`.
    ///
    /// # Panics
    /// When the HTTP client can't be built, which without TLS only a broken system does.
    pub fn new(base_url: impl Into<String>, token: Option<String>, timeout: Duration) -> Self {
        let base_url = base_url.into().trim_end_matches('/').to_owned();
        // Loopback only, so never through a proxy; and the driver closes every connection after
        // one response, so there is nothing to pool.
        let http = reqwest::Client::builder()
            .no_proxy()
            .pool_max_idle_per_host(0)
            .build()
            .expect("an HTTP client without TLS builds");
        Self {
            base_url,
            timeout,
            token,
            http,
        }
    }

    /// A driver on `127.0.0.1:<port>`, with the default timeout.
    pub fn on_port(port: u16, token: Option<String>) -> Self {
        Self::new(
            format!("http://127.0.0.1:{port}"),
            token,
            Self::DEFAULT_TIMEOUT,
        )
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Sends one command, waiting up to `timeout` (or the client's). It never retries: a command
    /// whose outcome is unknown (a timeout or a dropped connection) may have run.
    pub async fn send<C: DriverCommand>(
        &self,
        command: C,
        payload: C::Payload,
        timeout: Option<Duration>,
    ) -> Result<C::Result, CrampetError> {
        let _ = command;
        let started = Instant::now();
        let answer = self.exchange::<C>(&payload, timeout).await;
        let status = answer.as_ref().ok().map(|answer| answer.status);
        let result = answer.and_then(|answer| answer.unwrap::<C, C::Result>());
        log_request::<C>(started, status, result.as_ref().err());
        result
    }

    /// Sends a command that answers raw bytes, e.g. `ScreenFrameCommand`.
    pub async fn send_raw<C: DriverRawCommand>(
        &self,
        command: C,
        payload: C::Payload,
        timeout: Option<Duration>,
    ) -> Result<C::Result, CrampetError> {
        let _ = command;
        // A raw command is a screen frame, polled many times a second: only a failure is logged.
        let answer = self
            .exchange::<C>(&payload, timeout)
            .await
            .inspect_err(|error| {
                tracing::debug!(
                    method = method_name::<C>(),
                    path = C::PATH,
                    error_code = %error.code,
                    "driver request failed"
                );
            })?;
        let content_type = answer.header(CONTENT_TYPE.as_str()).unwrap_or_default();
        if answer.status != 200 || !content_type.starts_with(C::Result::CONTENT_TYPE) {
            // A failure answers the envelope, with no data.
            answer.unwrap::<C, EmptyPayload>()?;
            return Err(CrampetError::new(
                Code::DriverProtocolMismatch,
                format!("{} answered {content_type}, not an error", what::<C>()),
            ));
        }
        let Answer { body, headers, .. } = answer;
        C::Result::from_raw(body, |name| {
            headers
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned)
        })
        .map_err(|error| error.into_crampet())
    }

    async fn exchange<C: DriverEndpoint>(
        &self,
        payload: &C::Payload,
        timeout: Option<Duration>,
    ) -> Result<Answer, CrampetError> {
        let timeout = timeout.unwrap_or(self.timeout);
        let url = format!("{}{}", self.base_url, C::PATH);
        let mut request = match C::METHOD {
            HttpMethod::Get => self.http.get(url),
            HttpMethod::Post => self.http.post(url),
        }
        .timeout(timeout);
        if let Some(token) = &self.token {
            request = request.header(AUTHORIZATION, format!("Bearer {token}"));
        }
        if C::METHOD == HttpMethod::Post {
            let body = wire::encode(&DriverRequest::new(payload)).map_err(|error| {
                CrampetError::new(
                    Code::Internal,
                    format!("Couldn't encode {}: {error}", what::<C>()),
                )
            })?;
            request = request.header(CONTENT_TYPE, "application/json").body(body);
        }
        let failed = |error: reqwest::Error| transport_error::<C>(&error, timeout);
        let response = request.send().await.map_err(failed)?;
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let body = response.bytes().await.map_err(failed)?.to_vec();
        Ok(Answer {
            status,
            headers,
            body,
        })
    }
}

/// Leaves out the token, so logs and test failures can't leak it.
impl fmt::Display for DriverClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "DriverClient(baseURL: {}, token: <redacted>)",
            self.base_url
        )
    }
}

impl fmt::Debug for DriverClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// What the driver answered.
struct Answer {
    status: u16,
    headers: reqwest::header::HeaderMap,
    body: Vec<u8>,
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }

    /// The envelope's data, or its `DriverError` as a `CrampetError`; `DRIVER_PROTOCOL_MISMATCH`
    /// when the body isn't an envelope.
    fn unwrap<C: DriverEndpoint, R: DeserializeOwned>(&self) -> Result<R, CrampetError> {
        let envelope: DriverResponse<R> = wire::decode(&self.body).map_err(|_| {
            CrampetError::new(
                Code::DriverProtocolMismatch,
                format!(
                    "{} answered HTTP {} with an unexpected body: {}",
                    what::<C>(),
                    self.status,
                    tail_text(&self.body, 500)
                ),
            )
        })?;
        envelope.get().map_err(|error| error.into_crampet())
    }
}

/// One line per request: never the body (typed text, element trees), headers or token.
fn log_request<C: DriverEndpoint>(
    started: Instant,
    status: Option<u16>,
    error: Option<&CrampetError>,
) {
    // The health check is polled until a starting driver answers; its caller logs the outcome.
    if C::PATH == crampet_driver_api::commands::HealthCommand::PATH && error.is_some() {
        return;
    }
    tracing::debug!(
        method = %method_name::<C>(),
        path = C::PATH,
        status,
        error_code = error.map(|error| error.code.to_string()),
        elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        "driver request"
    );
}

fn method_name<C: DriverEndpoint>() -> &'static str {
    match C::METHOD {
        HttpMethod::Get => "GET",
        HttpMethod::Post => "POST",
    }
}

/// `METHOD /path`, as messages name a command.
fn what<C: DriverEndpoint>() -> String {
    format!("{} {}", method_name::<C>(), C::PATH)
}

#[track_caller]
fn transport_error<C: DriverEndpoint>(error: &reqwest::Error, timeout: Duration) -> CrampetError {
    if error.is_timeout() {
        return CrampetError::new(
            Code::Timeout,
            format!(
                "The driver didn't answer {} in {}",
                what::<C>(),
                swift_duration::description(timeout)
            ),
        );
    }
    // reqwest's own message only names the URL; the cause (a refused connection) is below it.
    let mut message = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        message.push_str(": ");
        message.push_str(&cause.to_string());
        source = cause.source();
    }
    CrampetError::new(
        Code::DriverUnavailable,
        format!("Can't reach the driver for {}: {message}", what::<C>()),
    )
}

/// The last `max_length` bytes of `body` as text, trimmed, as Swift's `Data.tailText` gives them.
fn tail_text(body: &[u8], max_length: usize) -> String {
    let tail = &body[body.len().saturating_sub(max_length)..];
    String::from_utf8_lossy(tail).trim().to_owned()
}

/// A driver error as the `CrampetError` with the matching code, keeping its message and hint.
pub(crate) trait IntoCrampetError {
    #[track_caller]
    fn into_crampet(self) -> CrampetError;
}

impl IntoCrampetError for DriverError {
    #[track_caller]
    fn into_crampet(self) -> CrampetError {
        let code = match self.code {
            DriverErrorCode::AppNotRunning => Code::AppNotRunning,
            DriverErrorCode::TargetNotFound => Code::TargetNotFound,
            DriverErrorCode::TargetAmbiguous => Code::TargetAmbiguous,
            DriverErrorCode::TargetMoved => Code::TargetMoved,
            DriverErrorCode::TargetNotHittable => Code::TargetNotHittable,
            DriverErrorCode::NotFocused => Code::NotFocused,
            DriverErrorCode::KeyboardNotReady => Code::KeyboardNotReady,
            DriverErrorCode::AlertNotFound => Code::AlertNotFound,
            DriverErrorCode::XctestException => Code::XctestException,
            DriverErrorCode::Timeout => Code::Timeout,
            DriverErrorCode::InvalidArguments => Code::InvalidArguments,
            DriverErrorCode::Unsupported => Code::Unsupported,
            DriverErrorCode::Unauthorized => Code::DriverUnavailable,
            DriverErrorCode::UnknownCommand | DriverErrorCode::ProtocolMismatch => {
                Code::DriverProtocolMismatch
            }
            DriverErrorCode::Internal => Code::Internal,
        };
        let message = if self.code == DriverErrorCode::Unauthorized {
            format!("The driver rejected the token: {}", self.message)
        } else {
            self.message
        };
        let error = CrampetError::new(code, message);
        match self.hint {
            Some(hint) => error.with_hint(hint),
            None => error,
        }
    }
}
