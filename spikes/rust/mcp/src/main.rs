//! Spike for #271: Crampet's agent tool endpoint on `rmcp`'s streamable HTTP server, called by a
//! real `claude -p` the way `ClaudeCodeCLI` calls it today (`--mcp-config`, `--strict-mcp-config`,
//! `--tools ""`, `--allowedTools mcp__crampet__*`).
//!
//! `cargo run -- <out-dir> [--model M] [--skip-claude] [--upstream <file>]` prints a report and
//! writes the JSON-RPC exchange to `<out-dir>/exchange-<rust|swift>.ndjson`. With `--upstream`,
//! the same server (paths, token checks) forwards to Swift's `AgentToolServer` instead of `rmcp`,
//! so one real `claude` run is recorded against each. Each `claude` run is one tool call on the
//! cheapest model; the wrong-token run is stopped at its `init` event, before any model call.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ErrorData,
    Implementation, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig,
    Tool,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{RoleServer, ServerHandler};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

/// The ref schema `DeviceTools.refSchema` builds, byte for byte.
const REF_SCHEMA: &str = r#"{"type":"object","properties":{"ref":{"type":"string","description":"An element's ref from the most recent screen, e.g. e3"}},"required":["ref"],"additionalProperties":false}"#;
const NO_ARGUMENTS: &str = r#"{"type":"object","properties":{},"additionalProperties":false}"#;

/// Two dummy tools shaped like Crampet's device tools (`DeviceTools.swift`).
#[derive(Clone, Default)]
struct DummyTools {
    calls: Arc<Mutex<Vec<(String, Value)>>>,
}

impl DummyTools {
    fn tools() -> Vec<Tool> {
        let schema = |text: &str| -> Arc<serde_json::Map<String, Value>> {
            Arc::new(serde_json::from_str(text).expect("a JSON object"))
        };
        vec![
            Tool::new(
                "observe",
                "Returns the current screen as an outline of elements with refs.",
                schema(NO_ARGUMENTS),
            ),
            Tool::new(
                "tap",
                "Taps an element by its ref from the most recent screen. Returns the screen once \
                 it settles, or says nothing changed.",
                schema(REF_SCHEMA),
            ),
        ]
    }
}

// The trait's methods return futures; these happen not to await.
#[allow(clippy::unused_async_trait_impl)]
impl ServerHandler for DummyTools {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("crampet", "0.1.0"))
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(Self::tools()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let arguments = Value::Object(request.arguments.clone().unwrap_or_default());
        self.calls
            .lock()
            .unwrap()
            .push((request.name.to_string(), arguments.clone()));
        // As `AgentToolServer`: an unknown tool or bad arguments is an error result the agent
        // sees, not a protocol error.
        let result = match (
            request.name.as_ref(),
            arguments.get("ref").and_then(Value::as_str),
        ) {
            ("observe", _) => CallToolResult::success(vec![ContentBlock::text(
                "Screen: Login\n- e3 button \"Sign in\"",
            )]),
            ("tap", Some(reference)) => CallToolResult::success(vec![ContentBlock::text(format!(
                "Tapped {reference}. Screen: Home"
            ))]),
            ("tap", None) => CallToolResult::error(vec![ContentBlock::text(
                "Invalid arguments for tap: missing ref",
            )]),
            (name, _) => {
                CallToolResult::error(vec![ContentBlock::text(format!("Unknown tool `{name}`"))])
            }
        };
        Ok(result.into())
    }
}

/// One tool session: its path, token and the exchange log.
#[derive(Clone)]
struct Session {
    id: String,
    token: String,
    exchange: Arc<Mutex<Vec<Value>>>,
}

/// `AgentToolServer.respond`'s checks: 404 for another path, 401 without the session's token.
async fn authorize(State(session): State<Session>, request: Request, next: Next) -> Response {
    let path = request.uri().path().to_owned();
    if path != format!("/mcp/{}", session.id) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let expected = format!("Bearer {}", session.token);
    let authorized = request
        .headers()
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| constant_time_eq(v.as_bytes(), expected.as_bytes()));
    if !authorized {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    record(&session, request, next).await
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Logs each request and response body, both JSON (`json_response`), for the comparison.
async fn record(session: &Session, request: Request, next: Next) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = to_bytes(body, 1 << 20).await.unwrap_or_default();
    let request_headers = interesting(&parts.headers);
    let method = parts.method.to_string();
    let response = next
        .run(Request::from_parts(parts, Body::from(bytes.clone())))
        .await;
    let (parts, body) = response.into_parts();
    let response_bytes = to_bytes(body, 1 << 24).await.unwrap_or_default();
    session.exchange.lock().unwrap().push(json!({
        "method": method,
        "request_headers": request_headers,
        "request": parse(&bytes),
        "status": parts.status.as_u16(),
        "response_headers": interesting(&parts.headers),
        "response": parse(&response_bytes),
    }));
    Response::from_parts(parts, Body::from(response_bytes))
}

fn interesting(headers: &HeaderMap) -> BTreeMap<String, String> {
    headers
        .iter()
        .filter(|(name, _)| {
            let name = name.as_str();
            name.starts_with("mcp-") || name == "content-type" || name == "accept"
        })
        .map(|(name, value)| (name.to_string(), value.to_str().unwrap_or("?").to_owned()))
        .collect()
}

fn parse(bytes: &[u8]) -> Value {
    if bytes.is_empty() {
        return Value::Null;
    }
    serde_json::from_slice(bytes)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(bytes).into_owned()))
}

fn random_token() -> String {
    use rand::RngExt as _;
    let bytes: [u8; 32] = rand::rng().random();
    bytes.iter().fold(String::new(), |mut hex, b| {
        let _ = std::fmt::Write::write_fmt(&mut hex, format_args!("{b:02x}"));
        hex
    })
}

struct Server {
    port: u16,
    session: Session,
    tools: DummyTools,
    shutdown: CancellationToken,
    serving: tokio::task::JoinHandle<std::io::Result<()>>,
}

/// Swift's `AgentToolServer`, to which `--upstream` forwards every request (the recording proxy
/// for the comparison).
#[derive(Clone)]
struct Upstream {
    port: u16,
    path: String,
    token: String,
}

impl Upstream {
    /// Reads `<url> <token>` as the temporary Swift host wrote it.
    fn read(file: &Path) -> Self {
        let text = std::fs::read_to_string(file).expect("the Swift host's endpoint file");
        let (url, token) = text.trim().split_once(' ').expect("<url> <token>");
        let rest = url
            .strip_prefix("http://127.0.0.1:")
            .expect("a loopback URL");
        let (port, path) = rest.split_once('/').expect("a path");
        Self {
            port: port.parse().unwrap(),
            path: format!("/{path}"),
            token: token.into(),
        }
    }
}

/// Forwards a request to Swift's server with its token, over plain HTTP/1.1.
async fn forward(State(upstream): State<Upstream>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap_or_default();
    let mut head = format!(
        "{} {} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\n",
        parts.method, upstream.path, upstream.port, upstream.token
    );
    for (name, value) in &parts.headers {
        let name = name.as_str();
        if name.starts_with("mcp-") || name == "content-type" || name == "accept" {
            let _ = write!(head, "{name}: {}\r\n", value.to_str().unwrap_or_default());
        }
    }
    let _ = write!(
        head,
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let mut stream = TcpStream::connect(("127.0.0.1", upstream.port))
        .await
        .unwrap();
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.write_all(&body).await.unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("a response head");
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let mut body = raw[split + 4..].to_vec();
    let mut lines = head.split("\r\n");
    let status: u16 = lines
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(502);
    let mut response = Response::builder().status(status);
    let mut chunked = false;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        if name == "transfer-encoding" {
            chunked = value.trim().eq_ignore_ascii_case("chunked");
        } else if name != "content-length" && name != "connection" {
            response = response.header(name, value.trim());
        }
    }
    if chunked {
        body = dechunk(&body);
    }
    response.body(Body::from(body)).unwrap()
}

fn dechunk(mut bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(end) = bytes.windows(2).position(|w| w == b"\r\n") {
        let size =
            usize::from_str_radix(String::from_utf8_lossy(&bytes[..end]).trim(), 16).unwrap_or(0);
        if size == 0 {
            break;
        }
        out.extend_from_slice(&bytes[end + 2..end + 2 + size]);
        bytes = &bytes[end + 2 + size + 2..];
    }
    out
}

async fn serve(upstream: Option<Upstream>) -> Server {
    let tools = DummyTools::default();
    let shutdown = CancellationToken::new();
    // Stateless and JSON, as Swift's `StatelessHTTPServerTransport`: one JSON response per POST,
    // no SSE stream, no `Mcp-Session-Id`.
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_sse_keep_alive(None)
        .with_cancellation_token(shutdown.child_token());
    let factory = {
        let tools = tools.clone();
        move || Ok(tools.clone())
    };
    let service =
        StreamableHttpService::new(factory, Arc::new(NeverSessionManager::default()), config);
    let session = Session {
        id: "0b8f1c9e-5d3a-4e7b-9a21-6c4d2f8e1a07".into(),
        token: random_token(),
        exchange: Arc::default(),
    };
    let path = format!("/mcp/{}", session.id);
    let router = match upstream {
        Some(upstream) => Router::new()
            .route(&path, any(forward))
            .with_state(upstream),
        None => Router::new().route_service(&path, service),
    }
    .layer(middleware::from_fn_with_state(session.clone(), authorize));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().unwrap().port();
    let stop = shutdown.clone();
    // The listener lives until `shutdown`; `serve` returns once in-flight requests are done.
    let serving = tokio::spawn(async move {
        axum::serve(listener, router)
            .with_graceful_shutdown(stop.cancelled_owned())
            .await
    });
    Server {
        port,
        session,
        tools,
        shutdown,
        serving,
    }
}

impl Server {
    fn url(&self) -> String {
        format!("http://127.0.0.1:{}/mcp/{}", self.port, self.session.id)
    }
}

/// A raw HTTP/1.1 request, so the checks see exactly what the server answers.
async fn http(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: &str,
) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connect");
    let auth = token.map_or_else(String::new, |t| format!("Authorization: Bearer {t}\r\n"));
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{auth}Content-Type: application/json\r\n\
         Accept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    let status = response
        .split(' ')
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (status, response)
}

/// The `--mcp-config` file `ClaudeCodeCLI.Turn.mcpConfig` writes: sorted keys, unescaped slashes,
/// owner-only.
fn write_mcp_config(directory: &Path, url: &str, token: &str) -> PathBuf {
    let config = json!({
        "mcpServers": { "crampet": {
            "headers": { "Authorization": format!("Bearer {token}") },
            "type": "http",
            "url": url,
        }}
    });
    let path = directory.join(format!("mcp-{}.json", &token[..8]));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&path).unwrap();
    file.write_all(serde_json::to_string(&config).unwrap().as_bytes())
        .unwrap();
    path
}

/// `claude -p` with `ClaudeCodeCLI.Turn.arguments()`'s flags and the configuration's environment
/// allow-list (no `CLAUDE_CONFIG_DIR`: the default `~/.claude` login, ADR-0017).
fn claude(
    prompt: &str,
    mcp_config: &Path,
    model: &str,
    directory: &Path,
) -> tokio::process::Command {
    const INHERITED: &[&str] = &[
        "PATH",
        "HOME",
        "TMPDIR",
        "USER",
        "LOGNAME",
        "SHELL",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "NO_PROXY",
        "https_proxy",
        "http_proxy",
        "no_proxy",
        "SSL_CERT_FILE",
        "NODE_EXTRA_CA_CERTS",
        "SYSTEMROOT",
        "APPDATA",
        "LOCALAPPDATA",
        "USERPROFILE",
    ];
    let mut command = tokio::process::Command::new("claude");
    command
        .args(["-p", prompt, "--output-format", "stream-json", "--verbose"])
        .args([
            "--permission-mode",
            "dontAsk",
            "--tools",
            "",
            "--model",
            model,
        ])
        .args(["--max-turns", "3", "--strict-mcp-config", "--mcp-config"])
        .arg(mcp_config)
        .args(["--allowedTools", "mcp__crampet__*"])
        .env_clear()
        .envs(std::env::vars().filter(|(k, _)| INHERITED.contains(&k.as_str())))
        .current_dir(directory)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command
}

/// Runs `claude`, returning its stream-json events; stops at the `init` event when `until_init`.
async fn run_claude(
    mut command: tokio::process::Command,
    until_init: bool,
) -> (Vec<Value>, String) {
    let mut child = command.spawn().expect("claude on PATH");
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut events = Vec::new();
    let reading = async {
        while let Ok(Some(line)) = lines.next_line().await {
            let Ok(event) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let init = event["type"] == "system" && event["subtype"] == "init";
            events.push(event);
            if until_init && init {
                break;
            }
        }
    };
    let _ = tokio::time::timeout(Duration::from_secs(180), reading).await;
    let _ = child.start_kill();
    let mut stderr = String::new();
    if let Some(mut pipe) = child.stderr.take() {
        let _ =
            tokio::time::timeout(Duration::from_secs(5), pipe.read_to_string(&mut stderr)).await;
    }
    let _ = child.wait().await;
    (events, stderr)
}

fn mcp_status(events: &[Value]) -> String {
    events
        .iter()
        .find(|e| e["type"] == "system" && e["subtype"] == "init")
        .and_then(|e| e["mcp_servers"].as_array())
        .and_then(|servers| servers.iter().find(|s| s["name"] == "crampet"))
        .map_or_else(|| "not listed".into(), |s| s["status"].to_string())
}

#[tokio::main]
#[allow(clippy::too_many_lines)] // A spike's script, top to bottom.
async fn main() {
    let mut arguments = std::env::args().skip(1);
    let out = PathBuf::from(
        arguments
            .next()
            .unwrap_or_else(|| "target/spike-mcp".into()),
    );
    let rest: Vec<String> = arguments.collect();
    let model = rest
        .iter()
        .position(|a| a == "--model")
        .and_then(|i| rest.get(i + 1).cloned())
        .unwrap_or_else(|| "haiku".into());
    let skip_claude = rest.iter().any(|a| a == "--skip-claude");
    let upstream = rest
        .iter()
        .position(|a| a == "--upstream")
        .and_then(|i| rest.get(i + 1))
        .map(|file| Upstream::read(Path::new(file)));
    let label = if upstream.is_some() { "swift" } else { "rust" };
    std::fs::create_dir_all(&out).unwrap();
    let out = out.canonicalize().unwrap();
    let server = serve(upstream).await;
    println!("serving {} (token redacted)", server.url());

    // Plain HTTP checks.
    let path = format!("/mcp/{}", server.session.id);
    let initialize = r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"probe","version":"0"}}}"#;
    let checks = [
        (
            "POST without a token",
            http(server.port, "POST", &path, None, initialize).await.0,
            401,
        ),
        (
            "POST with a wrong token",
            http(server.port, "POST", &path, Some("wrong"), initialize)
                .await
                .0,
            401,
        ),
        (
            "POST to another session",
            http(
                server.port,
                "POST",
                "/mcp/other",
                Some(&server.session.token),
                initialize,
            )
            .await
            .0,
            404,
        ),
        (
            "GET with the token",
            http(server.port, "GET", &path, Some(&server.session.token), "")
                .await
                .0,
            405,
        ),
        (
            "POST initialize with the token",
            http(
                server.port,
                "POST",
                &path,
                Some(&server.session.token),
                initialize,
            )
            .await
            .0,
            200,
        ),
    ];
    for (name, status, expected) in checks {
        let verdict = if status == expected {
            "ok"
        } else {
            "UNEXPECTED"
        };
        println!("check: {name}: {status} (expected {expected}) {verdict}");
    }
    server.session.exchange.lock().unwrap().clear();

    if !skip_claude {
        let wrong = write_mcp_config(&out, &server.url(), "0000000000000000wrong");
        let started = Instant::now();
        let (events, _) = run_claude(claude("Reply with ok.", &wrong, &model, &out), true).await;
        println!(
            "claude, wrong token: crampet server {} (stopped at init after {:.1}s)",
            mcp_status(&events),
            started.elapsed().as_secs_f64()
        );
        let _ = std::fs::remove_file(wrong);

        let config = write_mcp_config(&out, &server.url(), &server.session.token);
        let started = Instant::now();
        let prompt = "Call the tap tool with ref e3, then reply with the one word: done.";
        let (events, stderr) = run_claude(claude(prompt, &config, &model, &out), false).await;
        let _ = std::fs::remove_file(config);
        println!(
            "claude, right token: crampet server {}",
            mcp_status(&events)
        );
        if let Some(init) = events.iter().find(|e| e["subtype"] == "init") {
            println!("  tools offered: {}", init["tools"]);
        }
        for event in &events {
            for block in event["message"]["content"].as_array().into_iter().flatten() {
                match block["type"].as_str() {
                    Some("tool_use") => {
                        println!("  tool_use: {} {}", block["name"], block["input"]);
                    }
                    Some("tool_result") => println!("  tool_result: {}", block["content"]),
                    _ => {}
                }
            }
            if event["type"] == "result" {
                println!(
                    "  result: {} {} turns={} cost=${} in {:.1}s",
                    event["subtype"],
                    event["result"],
                    event["num_turns"],
                    event["total_cost_usd"],
                    started.elapsed().as_secs_f64()
                );
            }
        }
        if !stderr.trim().is_empty() {
            println!("  stderr: {}", stderr.trim());
        }
        let mut file = std::fs::File::create(out.join(format!("events-{label}.ndjson"))).unwrap();
        for event in &events {
            writeln!(file, "{event}").unwrap();
        }
    }
    println!("server saw calls: {:?}", server.tools.calls.lock().unwrap());

    let mut file = std::fs::File::create(out.join(format!("exchange-{label}.ndjson"))).unwrap();
    for entry in server.session.exchange.lock().unwrap().iter() {
        writeln!(file, "{entry}").unwrap();
    }

    // Shutdown: cancelling stops the listener; `serve` returns once in-flight requests finish.
    let started = Instant::now();
    server.shutdown.cancel();
    let stopped = tokio::time::timeout(Duration::from_secs(5), server.serving).await;
    let refused = TcpStream::connect(("127.0.0.1", server.port))
        .await
        .is_err();
    println!(
        "shutdown: serve returned {:?} in {} ms; new connections refused: {refused}",
        stopped.map(|joined| joined.map(|served| served.is_ok())),
        started.elapsed().as_millis()
    );
}
