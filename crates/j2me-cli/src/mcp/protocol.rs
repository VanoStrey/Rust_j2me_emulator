//! JSON-RPC 2.0 & MCP Framing Layer over `stdio`.
//!
//! Supports both:
//! 1. Standard MCP stdio framing (newline-delimited JSON lines starting with `{` or `[`).
//! 2. Optional `Content-Length: <N>\r\n\r\n` HTTP-like header framing (LSP-compatible).
//!
//! Strictly guarantees `stdout` purity: every frame written is single-line JSON (or exact
//! `Content-Length` payload) flushed immediately, while any diagnostic logging goes to `stderr`.

use serde_json::{json, Value};
use std::io::{BufRead, Write};

pub const JSONRPC_VERSION: &str = "2.0";
pub const DEFAULT_MCP_PROTOCOL_VERSION: &str = "2024-11-05";
pub const SUPPORTED_MCP_PROTOCOL_VERSIONS: &[&str] = &[
    "2024-11-05",
    "2025-03-26",
    "2025-06-18",
];

/// Maximum accepted JSON-RPC frame size (64 MiB) to guard against malformed `Content-Length`.
pub const MAX_RPC_FRAME_BYTES: usize = 64 * 1024 * 1024;

pub const ERR_PARSE_ERROR: i64 = -32700;
pub const ERR_INVALID_REQUEST: i64 = -32600;
pub const ERR_METHOD_NOT_FOUND: i64 = -32601;
pub const ERR_INVALID_PARAMS: i64 = -32602;
#[allow(dead_code)]
pub const ERR_INTERNAL_ERROR: i64 = -32603;

/// Wire framing detected from the incoming client message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FramingMode {
    NewlineDelimited,
    ContentLength,
}

/// Errors encountered while reading a single JSON-RPC frame from an input stream.
#[derive(Debug)]
pub enum RpcReadError {
    Io(String),
    ParseError {
        details: String,
        framing: FramingMode,
    },
}

/// Negotiates the MCP `protocolVersion` according to specification:
/// returns the client's requested version if recognized, otherwise `"2024-11-05"`.
pub fn negotiate_protocol_version(requested: Option<&str>) -> &'static str {
    if let Some(req) = requested {
        for &known in SUPPORTED_MCP_PROTOCOL_VERSIONS {
            if req == known {
                return known;
            }
        }
    }
    DEFAULT_MCP_PROTOCOL_VERSION
}

/// Constructs a canonical JSON-RPC 2.0 success response.
pub fn jsonrpc_result(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": id,
        "result": result,
    })
}

/// Constructs a canonical JSON-RPC 2.0 error response.
pub fn jsonrpc_error(id: Value, code: i64, message: impl Into<String>, data: Option<Value>) -> Value {
    let mut err_obj = json!({
        "code": code,
        "message": message.into(),
    });
    if let Some(d) = data {
        if let Some(map) = err_obj.as_object_mut() {
            map.insert("data".to_string(), d);
        }
    }
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": id,
        "error": err_obj,
    })
}

/// Constructs a standard MCP `tools/call` text result (`isError = false`).
pub fn mcp_tool_json_ok(payload: &Value) -> Value {
    let text = serde_json::to_string_pretty(payload).unwrap_or_else(|_| payload.to_string());
    json!({
        "content": [
            {
                "type": "text",
                "text": text,
            }
        ],
        "isError": false,
    })
}

/// Constructs a standard MCP `tools/call` error result (`isError = true`) so LLM clients
/// receive actionable validation/state feedback without dropping the JSON-RPC session.
pub fn mcp_tool_error(message: impl Into<String>) -> Value {
    json!({
        "content": [
            {
                "type": "text",
                "text": message.into(),
            }
        ],
        "isError": true,
    })
}

/// Reads the next JSON-RPC message from `reader`, auto-detecting either newline-delimited JSON
/// or `Content-Length: <N>\r\n\r\n` framing. Returns `Ok(None)` on clean EOF.
pub fn read_rpc_frame<R: BufRead>(reader: &mut R) -> Result<Option<(Value, FramingMode)>, RpcReadError> {
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader
            .read_line(&mut line)
            .map_err(|e| RpcReadError::Io(format!("stdio read error: {e}")))?;
        if n == 0 {
            return Ok(None);
        }

        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        // 1. Standard MCP newline-delimited JSON
        if trimmed.starts_with('{') || trimmed.starts_with('[') {
            if trimmed.len() > MAX_RPC_FRAME_BYTES {
                return Err(RpcReadError::ParseError {
                    details: format!(
                        "JSON-RPC line exceeds maximum allowed size ({} bytes)",
                        MAX_RPC_FRAME_BYTES
                    ),
                    framing: FramingMode::NewlineDelimited,
                });
            }
            let val: Value = serde_json::from_str(trimmed).map_err(|e| RpcReadError::ParseError {
                details: format!("Invalid JSON frame: {e}"),
                framing: FramingMode::NewlineDelimited,
            })?;
            return Ok(Some((val, FramingMode::NewlineDelimited)));
        }

        // 2. Optional Content-Length: <N>\r\n\r\n header framing
        let lower = trimmed.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("content-length:") {
            let len_str = rest.trim();
            let content_len: usize = len_str.parse().map_err(|_| RpcReadError::ParseError {
                details: format!("Invalid Content-Length header value: '{len_str}'"),
                framing: FramingMode::ContentLength,
            })?;
            if content_len > MAX_RPC_FRAME_BYTES {
                return Err(RpcReadError::ParseError {
                    details: format!(
                        "Content-Length {content_len} exceeds maximum allowed size ({MAX_RPC_FRAME_BYTES})"
                    ),
                    framing: FramingMode::ContentLength,
                });
            }

            // Consume remaining header lines until the blank separator line (`\r\n` or `\n`)
            let mut hdr_line = String::new();
            loop {
                hdr_line.clear();
                let hn = reader
                    .read_line(&mut hdr_line)
                    .map_err(|e| RpcReadError::Io(format!("header read error: {e}")))?;
                if hn == 0 {
                    return Err(RpcReadError::Io(
                        "Unexpected EOF before end of Content-Length headers".to_string(),
                    ));
                }
                if hdr_line.trim_end_matches(['\r', '\n']).is_empty() {
                    break;
                }
            }

            let mut body = vec![0u8; content_len];
            reader
                .read_exact(&mut body)
                .map_err(|e| RpcReadError::Io(format!("payload read_exact error: {e}")))?;
            let val: Value = serde_json::from_slice(&body).map_err(|e| RpcReadError::ParseError {
                details: format!("Invalid JSON in Content-Length body: {e}"),
                framing: FramingMode::ContentLength,
            })?;
            return Ok(Some((val, FramingMode::ContentLength)));
        }

        // Unknown non-JSON line
        return Err(RpcReadError::ParseError {
            details: format!("Unrecognized frame prefix: '{}'", trimmed.chars().take(32).collect::<String>()),
            framing: FramingMode::NewlineDelimited,
        });
    }
}

/// Writes a single JSON-RPC 2.0 response frame using the matching `FramingMode` and flushes immediately.
pub fn write_rpc_frame<W: Write>(
    writer: &mut W,
    response: &Value,
    mode: FramingMode,
) -> Result<(), String> {
    let serialized = serde_json::to_string(response)
        .map_err(|e| format!("Failed to serialize JSON-RPC response: {e}"))?;
    match mode {
        FramingMode::NewlineDelimited => {
            writer
                .write_all(serialized.as_bytes())
                .and_then(|_| writer.write_all(b"\n"))
                .and_then(|_| writer.flush())
                .map_err(|e| format!("Failed to write newline JSON-RPC frame: {e}"))?;
        }
        FramingMode::ContentLength => {
            let header = format!("Content-Length: {}\r\n\r\n", serialized.len());
            writer
                .write_all(header.as_bytes())
                .and_then(|_| writer.write_all(serialized.as_bytes()))
                .and_then(|_| writer.flush())
                .map_err(|e| format!("Failed to write Content-Length JSON-RPC frame: {e}"))?;
        }
    }
    Ok(())
}
