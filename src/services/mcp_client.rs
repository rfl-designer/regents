//! The Streamable HTTP client for the `McpServer`s of a catalog. Each use opens its own session.

use std::time::Duration;

use laravel::http::client;
use serde_json::{Value, json};

const PROTOCOL: &str = "2025-06-18";
const LIST_TIMEOUT: Duration = Duration::from_secs(8);
const CALL_TIMEOUT: Duration = Duration::from_secs(120);
const PAGES: usize = 20;

/// The messages never carry the URL query, a header or a body of the server: they reach the CLI and the pages.
#[derive(Debug, thiserror::Error)]
pub enum McpError {
    #[error("o servidor não respondeu")]
    Unreachable,
    #[error("o servidor respondeu {0}")]
    Status(u16),
    #[error("o servidor respondeu algo que não é MCP")]
    Garbled,
    #[error("{0}")]
    Refused(String),
}

pub async fn list_tools(url: &str, credential: Option<&str>) -> Result<Vec<Value>, McpError> {
    let session = Session::open(url, credential, LIST_TIMEOUT).await?;
    let mut tools = Vec::new();
    let mut cursor = Value::Null;
    for _ in 0..PAGES {
        let params = match cursor.as_str() {
            Some(cursor) => json!({ "cursor": cursor }),
            None => json!({}),
        };
        let mut result = session.request("tools/list", params).await?;
        match result["tools"].take() {
            Value::Array(page) => tools.extend(page),
            _ => return Err(McpError::Garbled),
        }
        cursor = result["nextCursor"].take();
        if cursor.is_null() {
            break;
        }
    }

    Ok(tools)
}

pub async fn call_tool(url: &str, credential: Option<&str>, name: &str, arguments: &Value) -> Result<Value, McpError> {
    let session = Session::open(url, credential, CALL_TIMEOUT).await?;

    session
        .request("tools/call", json!({ "name": name, "arguments": arguments }))
        .await
}

struct Session<'a> {
    url: &'a str,
    credential: Option<&'a str>,
    id: Option<String>,
    timeout: Duration,
}

impl<'a> Session<'a> {
    async fn open(url: &'a str, credential: Option<&'a str>, timeout: Duration) -> Result<Self, McpError> {
        let mut session = Self {
            url,
            credential,
            id: None,
            timeout,
        };
        let hello = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": PROTOCOL,
                "capabilities": {},
                "clientInfo": { "name": "regents", "version": env!("CARGO_PKG_VERSION") },
            },
        });
        let response = session.post(hello).await?;
        session.id = response.header("mcp-session-id").map(str::to_owned);
        session
            .post(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .await?;

        Ok(session)
    }

    async fn request(&self, method: &str, params: Value) -> Result<Value, McpError> {
        let response = self
            .post(json!({ "jsonrpc": "2.0", "id": 2, "method": method, "params": params }))
            .await?;
        let mut reply = reply_to(&response.text(), 2).ok_or(McpError::Garbled)?;
        if let Some(error) = reply.get("error") {
            let message = error["message"].as_str().unwrap_or("o servidor recusou o pedido");
            return Err(McpError::Refused(message.chars().take(300).collect()));
        }

        Ok(reply["result"].take())
    }

    async fn post(&self, body: Value) -> Result<client::Response, McpError> {
        let mut request = client::post(self.url)
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", PROTOCOL)
            .timeout(self.timeout)
            .json(body);
        if let Some(credential) = self.credential {
            request = request.token(credential);
        }
        if let Some(id) = &self.id {
            request = request.header("Mcp-Session-Id", id);
        }
        let response = request.await.map_err(|_| McpError::Unreachable)?;
        if !response.successful() {
            return Err(McpError::Status(response.status().as_u16()));
        }

        Ok(response)
    }
}

/// The JSON-RPC reply `id` of a plain JSON body or of the `data:` lines of an event stream.
// shortcut: reads the whole event stream before parsing it; stream it if a server keeps the stream open after the reply.
fn reply_to(body: &str, id: u64) -> Option<Value> {
    let events = body.lines().filter_map(|line| line.strip_prefix("data:"));
    std::iter::once(body)
        .chain(events)
        .filter_map(|text| serde_json::from_str::<Value>(text.trim()).ok())
        .find(|message| message["id"] == id)
}
