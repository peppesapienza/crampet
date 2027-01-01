//! A scripted agent's way to the device tools.

use std::sync::atomic::{AtomicU64, Ordering};

use crampet_agents::claude_code::McpServer;
use serde_json::{Value, json};

/// An MCP client over HTTP, as `claude` connects to a tool session.
pub struct Client {
    http: reqwest::Client,
    url: String,
    token: String,
    next_id: AtomicU64,
}

impl Client {
    pub async fn connected(server: &McpServer) -> Self {
        let client = Self {
            http: reqwest::Client::new(),
            url: server.url.clone(),
            token: server.token.clone(),
            next_id: AtomicU64::new(1),
        };
        client
            .request(
                "initialize",
                json!({"protocolVersion": "2025-06-18", "capabilities": {},
                       "clientInfo": {"name": "test", "version": "1"}}),
            )
            .await;
        client
            .post(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
            .await;
        client
    }

    async fn post(&self, message: &Value) -> Value {
        let response = self
            .http
            .post(&self.url)
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", "2025-06-18")
            .body(message.to_string())
            .send()
            .await
            .unwrap();
        serde_json::from_slice(&response.bytes().await.unwrap()).unwrap_or(Value::Null)
    }

    async fn request(&self, method: &str, params: Value) -> Value {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.post(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await
    }

    /// Calls `tool` and returns its text, whether or not it's an error result.
    pub async fn call(&self, tool: &str, arguments: Value) -> String {
        let response = self
            .request("tools/call", json!({"name": tool, "arguments": arguments}))
            .await;
        response["result"]["content"]
            .as_array()
            .map_or_else(String::new, |content| {
                content
                    .iter()
                    .filter_map(|block| block["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
    }
}
