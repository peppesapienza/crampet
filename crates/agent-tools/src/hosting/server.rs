use std::collections::HashMap;
use std::fmt;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use axum::body::Body;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use crampet_http::{HttpServer, Router};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, ErrorData, Implementation, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{RoleServer, ServerHandler};
use tokio_util::sync::CancellationToken;
use tracing::debug;

use super::budget::ToolBudget;
use super::scope::SecretScope;
use crate::tools::tool::{AgentTool, ToolOutput};

/// Where an agent reaches one tool session: an MCP endpoint and the bearer token it requires.
/// Printing it leaves the token out, so logs and test failures can't leak it.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ToolEndpoint {
    pub session_id: String,
    /// `http://127.0.0.1:<port>/mcp/<session_id>`.
    pub url: String,
    pub token: String,
}

impl fmt::Display for ToolEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ToolEndpoint(url: {}, token: <redacted>)", self.url)
    }
}

impl fmt::Debug for ToolEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Serves agent tools over MCP on 127.0.0.1. Each tool session gets its own MCP service, path and
/// bearer token, so an agent can only reach the tools of its session. rmcp's stateless transport
/// in JSON mode, as Swift's `StatelessHTTPServerTransport`: one JSON response per POST, no SSE
/// stream, no `Mcp-Session-Id` (docs/spikes/09-rust-mcp.md). Each request gets a fresh handler on
/// the session's tools, so a client initializing again (a resumed `claude`) needs nothing more:
/// the session's state is in the tools.
#[derive(Debug)]
pub struct AgentToolServer {
    name: String,
    version: String,
    sessions: Arc<Sessions>,
    http: tokio::sync::Mutex<Option<HttpServer>>,
}

type Service = StreamableHttpService<SessionTools, NeverSessionManager>;

#[derive(Default)]
struct Sessions(Mutex<HashMap<String, Session>>);

impl fmt::Debug for Sessions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sessions")
            .field("open", &self.lock().len())
            .finish()
    }
}

impl Sessions {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Session>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct Session {
    token: String,
    service: Arc<Service>,
    /// Ends the service's requests in flight when the session closes.
    shutdown: CancellationToken,
}

impl Default for AgentToolServer {
    fn default() -> Self {
        Self::new("crampet", "0.1.0")
    }
}

impl AgentToolServer {
    /// `name`: the server name agents see; Claude Code prefixes tool names with its config key,
    /// not this.
    pub fn new(name: &str, version: &str) -> Self {
        Self {
            name: name.to_owned(),
            version: version.to_owned(),
            sessions: Arc::default(),
            http: tokio::sync::Mutex::new(None),
        }
    }

    /// Opens a tool session serving `tools`, starting the HTTP listener on first use. Every
    /// result, errors included, is redacted of the secrets in `scope` at the time it's returned,
    /// whichever tool returned it (boundary 7); a screenshot's image can't be. With a `budget`,
    /// a call past it is refused before its tool runs.
    ///
    /// Fails with `INVALID_ARGS` when two tools share a name.
    pub async fn open_session(
        &self,
        tools: Vec<AgentTool>,
        scope: SecretScope,
        budget: Option<Arc<ToolBudget>>,
    ) -> Result<ToolEndpoint, CrampetError> {
        let mut by_name = HashMap::new();
        for (index, tool) in tools.iter().enumerate() {
            if by_name.insert(tool.name.clone(), index).is_some() {
                return Err(CrampetError::new(
                    Code::InvalidArguments,
                    format!("Two tools are named `{}`", tool.name),
                ));
            }
        }
        let port = self.listening().await?;
        let id = uuid::Uuid::new_v4().to_string();
        debug!(session = %id, port, tools = tools.len(), "tool session opened");
        let token = random_token()?;

        let handler = SessionTools {
            tools: Arc::new(tools),
            by_name: Arc::new(by_name),
            scope,
            budget,
            name: self.name.clone(),
            version: self.version.clone(),
        };
        let shutdown = CancellationToken::new();
        let config = StreamableHttpServerConfig::default()
            .with_legacy_session_mode(false)
            .with_json_response(true)
            .with_sse_keep_alive(None)
            .with_cancellation_token(shutdown.child_token());
        let service = StreamableHttpService::new(
            move || Ok(handler.clone()),
            Arc::new(NeverSessionManager::default()),
            config,
        );
        self.sessions.lock().insert(
            id.clone(),
            Session {
                token: token.clone(),
                service: Arc::new(service),
                shutdown,
            },
        );
        Ok(ToolEndpoint {
            url: format!("http://127.0.0.1:{port}/mcp/{id}"),
            session_id: id,
            token,
        })
    }

    /// Closes a tool session; later calls to its endpoint get 404.
    pub fn close_session(&self, endpoint: &ToolEndpoint) {
        if let Some(session) = self.sessions.lock().remove(&endpoint.session_id) {
            session.shutdown.cancel();
            debug!(session = %endpoint.session_id, "tool session closed");
        }
    }

    /// Closes every session and stops listening.
    pub async fn stop(&self) {
        for (_, session) in self.sessions.lock().drain() {
            session.shutdown.cancel();
        }
        if let Some(http) = self.http.lock().await.take() {
            http.stop();
        }
    }

    /// The listener's port, starting it first when it isn't listening.
    async fn listening(&self) -> Result<u16, CrampetError> {
        let mut http = self.http.lock().await;
        if let Some(http) = &*http {
            return Ok(http.port());
        }
        let sessions = self.sessions.clone();
        let router =
            Router::new().fallback(move |request: Request| respond(sessions.clone(), request));
        let server = HttpServer::serving(0, router);
        server.start().await?;
        let port = server.port();
        debug!(address = %format!("127.0.0.1:{port}"), "tool endpoint listening");
        *http = Some(server);
        Ok(port)
    }
}

/// 404 for anything but `/mcp/<an open session>`, 401 without its bearer token; the session's
/// MCP service answers the rest.
async fn respond(sessions: Arc<Sessions>, request: Request) -> Response {
    let parts: Vec<&str> = request
        .uri()
        .path()
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    let session = match parts.as_slice() {
        ["mcp", id] => sessions
            .lock()
            .get(*id)
            .map(|session| (session.token.clone(), session.service.clone())),
        _ => None,
    };
    let Some((token, service)) = session else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let expected = format!("Bearer {token}");
    let authorized = request
        .headers()
        .get("authorization")
        .is_some_and(|value| constant_time_eq(value.as_bytes(), expected.as_bytes()));
    if !authorized {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    service.handle(request).await.map(Body::new)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// 32 random bytes from the system's generator as lowercase hex, for bearer tokens.
fn random_token() -> Result<String, CrampetError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| {
        CrampetError::new(
            Code::Internal,
            format!("Can't make a session token: {error}"),
        )
    })?;
    Ok(bytes.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    }))
}

/// One session's tools as an MCP server.
#[derive(Clone)]
struct SessionTools {
    tools: Arc<Vec<AgentTool>>,
    by_name: Arc<HashMap<String, usize>>,
    scope: SecretScope,
    budget: Option<Arc<ToolBudget>>,
    name: String,
    version: String,
}

impl SessionTools {
    async fn output(&self, request: CallToolRequestParams) -> ToolOutput {
        let Some(tool) = self
            .by_name
            .get(request.name.as_ref())
            .map(|&index| &self.tools[index])
        else {
            debug!(tool = %request.name, outcome = "error", code = %Code::InvalidArguments, "tool call");
            return ToolOutput::error(format!("Unknown tool `{}`", request.name));
        };
        let ends = self.tools.iter().filter(|tool| tool.ends_turn);
        if !tool.ends_turn
            && let Some(refusal) = self
                .budget
                .as_ref()
                .and_then(|budget| budget.refusal(ends.map(|tool| tool.name.as_str())))
        {
            debug!(tool = %tool.name, outcome = "error", code = %refusal.code, "tool call");
            return ToolOutput::error(refusal.to_string());
        }
        let started = Instant::now();
        let output = tool.call(request.arguments.unwrap_or_default()).await;
        debug!(
            tool = %tool.name,
            outcome = if output.is_error { "error" } else { "ok" },
            elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            "tool call"
        );
        // Read after the call: `fill_secret` adds to the scope while it runs.
        output.redacting(&self.scope.redaction())
    }
}

#[expect(
    clippy::unused_async_trait_impl,
    reason = "the trait's methods return futures; `list_tools` happens not to await"
)]
impl ServerHandler for SessionTools {
    fn get_info(&self) -> ServerConfig {
        let mut capabilities = ServerCapabilities::builder().enable_tools().build();
        if let Some(tools) = &mut capabilities.tools {
            tools.list_changed = Some(false);
        }
        ServerConfig::new(capabilities)
            .with_server_info(Implementation::new(self.name.clone(), self.version.clone()))
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(
            self.tools.iter().map(AgentTool::definition).collect(),
        ))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        Ok(self.output(request).await.result().into())
    }
}

impl fmt::Debug for SessionTools {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionTools")
            .field("tools", &self.tools.len())
            .field("scope", &self.scope)
            .finish_non_exhaustive()
    }
}
