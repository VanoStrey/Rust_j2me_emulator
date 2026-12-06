//! Native Model Context Protocol (MCP) Server (`j2me-cli --mcp`).
//!
//! Exposes a stateful `J2meEmulator` session with White-Box perception, `AnomalySentinel`,
//! `J2SS` time-travel slots, `Go-Explore` state discovery, and `G-07` replay export over
//! strict JSON-RPC 2.0 `stdio`.

pub mod protocol;
pub mod tools;

use protocol::{
    jsonrpc_error, jsonrpc_result, negotiate_protocol_version, read_rpc_frame, write_rpc_frame,
    FramingMode, RpcReadError, ERR_INVALID_PARAMS, ERR_INVALID_REQUEST, ERR_METHOD_NOT_FOUND,
    ERR_PARSE_ERROR, JSONRPC_VERSION,
};
use serde_json::{json, Value};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use tools::{tool_definitions, McpSession};

pub const MCP_SERVER_NAME: &str = "j2me-emulator-mcp";
pub const MCP_SERVER_VERSION: &str = "0.2.0";

/// Stateful MCP JSON-RPC 2.0 server wrapping a single `McpSession`.
pub struct McpServer {
    pub session: McpSession,
    pub initialized: bool,
}

impl Default for McpServer {
    fn default() -> Self {
        Self::new()
    }
}

impl McpServer {
    pub fn new() -> Self {
        Self {
            session: McpSession::new(),
            initialized: false,
        }
    }

    /// Processes a single parsed JSON-RPC 2.0 request or notification.
    /// Returns `None` for JSON-RPC notifications (messages without an `"id"` field).
    pub fn handle_message(&mut self, req: Value) -> Option<Value> {
        if let Some(batch) = req.as_array() {
            if batch.is_empty() {
                return Some(jsonrpc_error(
                    Value::Null,
                    ERR_INVALID_REQUEST,
                    "Invalid Request: empty JSON-RPC batch",
                    None,
                ));
            }
            let mut responses = Vec::new();
            for item in batch {
                if let Some(resp) = self.handle_single_object(item.clone()) {
                    responses.push(resp);
                }
            }
            return if responses.is_empty() {
                None
            } else {
                Some(Value::Array(responses))
            };
        }

        self.handle_single_object(req)
    }

    fn handle_single_object(&mut self, req: Value) -> Option<Value> {
        let Some(obj) = req.as_object() else {
            return Some(jsonrpc_error(
                Value::Null,
                ERR_INVALID_REQUEST,
                "Invalid Request: expected JSON object",
                None,
            ));
        };

        let is_notification = !obj.contains_key("id");
        let id = obj.get("id").cloned().unwrap_or(Value::Null);

        match obj.get("jsonrpc").and_then(Value::as_str) {
            Some(JSONRPC_VERSION) => {}
            _ => {
                return if is_notification {
                    None
                } else {
                    Some(jsonrpc_error(
                        id,
                        ERR_INVALID_REQUEST,
                        "Invalid Request: missing or unsupported 'jsonrpc' version (expected '2.0')",
                        None,
                    ))
                };
            }
        }

        let Some(method) = obj.get("method").and_then(Value::as_str) else {
            return if is_notification {
                None
            } else {
                Some(jsonrpc_error(
                    id,
                    ERR_INVALID_REQUEST,
                    "Invalid Request: missing string 'method'",
                    None,
                ))
            };
        };

        // JSON-RPC notifications (no `id` field) must NEVER emit a response on stdout.
        if is_notification {
            if method == "notifications/initialized" || method == "initialized" {
                self.initialized = true;
            }
            return None;
        }

        let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));

        match method {
            "initialize" => {
                let client_ver = params.get("protocolVersion").and_then(Value::as_str);
                let negotiated = negotiate_protocol_version(client_ver);
                self.initialized = true;
                Some(jsonrpc_result(
                    id,
                    json!({
                        "protocolVersion": negotiated,
                        "capabilities": {
                            "tools": {
                                "listChanged": false
                            }
                        },
                        "serverInfo": {
                            "name": MCP_SERVER_NAME,
                            "version": MCP_SERVER_VERSION
                        }
                    }),
                ))
            }
            "ping" => Some(jsonrpc_result(id, json!({}))),
            "tools/list" => Some(jsonrpc_result(
                id,
                json!({
                    "tools": tool_definitions()
                }),
            )),
            "tools/call" => {
                let Some(tool_name) = params.get("name").and_then(Value::as_str) else {
                    return Some(jsonrpc_error(
                        id,
                        ERR_INVALID_PARAMS,
                        "Invalid params: 'tools/call' requires string field 'name'",
                        None,
                    ));
                };
                let arguments = match params.get("arguments") {
                    None | Some(Value::Null) => json!({}),
                    Some(v) if v.is_object() => v.clone(),
                    Some(_) => {
                        return Some(jsonrpc_error(
                            id,
                            ERR_INVALID_PARAMS,
                            "Invalid params: 'arguments' must be a JSON object",
                            None,
                        ));
                    }
                };
                let result = self.session.call_tool(tool_name, &arguments);
                Some(jsonrpc_result(id, result))
            }
            unknown => Some(jsonrpc_error(
                id,
                ERR_METHOD_NOT_FOUND,
                format!("Method not found: {unknown}"),
                None,
            )),
        }
    }

    /// Runs the JSON-RPC loop over arbitrary `BufRead` + `Write` streams.
    /// Automatically replies in the same framing (`NewlineDelimited` vs `ContentLength`) used by the client.
    pub fn run_with_io<R: BufRead, W: Write>(
        &mut self,
        reader: &mut R,
        writer: &mut W,
    ) -> Result<(), String> {
        loop {
            match read_rpc_frame(reader) {
                Ok(None) => break,
                Ok(Some((msg, framing))) => {
                    if let Some(resp) = self.handle_message(msg) {
                        write_rpc_frame(writer, &resp, framing)?;
                    }
                }
                Err(RpcReadError::ParseError { details, framing }) => {
                    eprintln!("[MCP WARN] Parse error: {details}");
                    let err_resp = jsonrpc_error(
                        Value::Null,
                        ERR_PARSE_ERROR,
                        format!("Parse error: {details}"),
                        None,
                    );
                    write_rpc_frame(writer, &err_resp, framing)?;
                }
                Err(RpcReadError::Io(io_err)) => {
                    return Err(io_err);
                }
            }
        }
        Ok(())
    }

    /// Runs the MCP server over process `stdin`/`stdout`.
    ///
    /// On Unix targets, duplicates file descriptor `1` for dedicated JSON-RPC framing and redirects
    /// fd `1` -> fd `2` (`stderr`) so that any `println!` inside guest `System.out` or emulator
    /// subsystems can never corrupt the MCP `stdout` stream.
    pub fn run_stdio(&mut self) -> Result<(), String> {
        let stdin = io::stdin();
        let mut reader = BufReader::new(stdin.lock());

        #[cfg(unix)]
        {
            let proto_file = detach_protocol_stdout()?;
            let mut writer = BufWriter::new(proto_file);
            self.run_with_io(&mut reader, &mut writer)
        }

        #[cfg(not(unix))]
        {
            let stdout = io::stdout();
            let mut writer = BufWriter::new(stdout.lock());
            let _ = FramingMode::NewlineDelimited;
            self.run_with_io(&mut reader, &mut writer)
        }
    }
}

#[cfg(unix)]
fn detach_protocol_stdout() -> Result<std::fs::File, String> {
    use std::os::unix::io::FromRawFd;
    extern "C" {
        fn dup(oldfd: i32) -> i32;
        fn dup2(oldfd: i32, newfd: i32) -> i32;
    }

    let _ = io::stdout().flush();
    // SAFETY: `dup(1)` duplicates the live stdout descriptor for exclusive JSON-RPC writing,
    // and `dup2(2, 1)` redirects standard fd 1 to stderr (fd 2) so any library/guest `println!`
    // is routed cleanly to stderr instead of corrupting the JSON-RPC pipe.
    unsafe {
        let dedicated_fd = dup(1);
        if dedicated_fd < 0 {
            return Err("Failed to duplicate stdout file descriptor via dup(1)".to_string());
        }
        if dup2(2, 1) < 0 {
            return Err("Failed to redirect fd 1 to stderr via dup2(2, 1)".to_string());
        }
        let _ = FramingMode::NewlineDelimited;
        Ok(std::fs::File::from_raw_fd(dedicated_fd))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::tools::{base64_decode, base64_encode, sha256_hex};
    use crate::scenario::{sha256_bytes, DifferentialScenario};
    use std::io::Cursor;

    fn extract_tool_payload(resp: &Value) -> Value {
        assert_eq!(resp["jsonrpc"], "2.0");
        assert!(
            resp.get("error").is_none(),
            "Unexpected JSON-RPC error: {resp}"
        );
        let result = &resp["result"];
        assert_eq!(
            result["isError"], false,
            "Unexpected MCP tool error: {result}"
        );
        let text = result["content"][0]["text"]
            .as_str()
            .expect("Expected text content in tool response");
        serde_json::from_str(text).expect("Tool text payload must be valid JSON")
    }

    #[test]
    fn test_base64_and_sha256_primitives() {
        for sample in [
            b"".as_slice(),
            b"f".as_slice(),
            b"fo".as_slice(),
            b"foo".as_slice(),
            b"foobar".as_slice(),
            b"\x89PNG\r\n\x1a\n\x00\xff\x12\x34".as_slice(),
        ] {
            let enc = base64_encode(sample);
            let dec = base64_decode(&enc).expect("Valid base64 decode");
            assert_eq!(dec, sample);
            assert_eq!(sha256_hex(sample), sha256_bytes(sample));
        }
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn test_mcp_full_session_lifecycle_and_replay_export() {
        let mut server = McpServer::new();

        // 1. initialize
        let init_resp = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2025-03-26",
                    "capabilities": {},
                    "clientInfo": { "name": "antigravity-test", "version": "1.0.0" }
                }
            }))
            .expect("initialize must return a response");
        assert_eq!(init_resp["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(
            init_resp["result"]["serverInfo"]["name"],
            "j2me-emulator-mcp"
        );
        assert_eq!(init_resp["result"]["serverInfo"]["version"], "0.2.0");
        assert_eq!(
            init_resp["result"]["capabilities"]["tools"]["listChanged"],
            false
        );

        // Fallback protocol version check
        let fallback_init = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": "init-fallback",
                "method": "initialize",
                "params": { "protocolVersion": "1999-01-01" }
            }))
            .expect("initialize fallback response");
        assert_eq!(fallback_init["result"]["protocolVersion"], "2024-11-05");

        // 2. notifications/initialized -> MUST return None (strictly silent on stdout)
        let notif_resp = server.handle_message(json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }));
        assert!(notif_resp.is_none());

        // 3. tools/list -> verify all 9 tools & JSON Schema contracts
        let list_resp = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/list",
                "params": {}
            }))
            .expect("tools/list must return a response");
        let tools_arr = list_resp["result"]["tools"]
            .as_array()
            .expect("tools must be an array");
        let tool_names: Vec<&str> = tools_arr
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert_eq!(
            tool_names,
            vec![
                "emu_load",
                "emu_step",
                "emu_press",
                "emu_screenshot",
                "emu_inspect",
                "emu_savestate",
                "emu_loadstate",
                "emu_explore",
                "emu_export_replay",
            ]
        );
        for t in tools_arr {
            assert_eq!(t["inputSchema"]["type"], "object");
            assert!(t["description"].as_str().is_some_and(|d| d.len() > 20));
        }

        // 4. emu_load("../../web/bounce_tales.jar")
        let load_resp = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "emu_load",
                    "arguments": {
                        "jar_path": "../../web/bounce_tales.jar",
                        "strict_mode": true
                    }
                }
            }))
            .expect("emu_load response");
        let load_json = extract_tool_payload(&load_resp);
        assert_eq!(load_json["whitebox_enabled"], true);
        assert_eq!(load_json["strict_mode"], true);
        assert!(load_json["class_count"].as_u64().unwrap_or(0) > 0);
        let jar_sha = load_json["jar_sha256"].as_str().expect("jar_sha256 str");
        assert_eq!(jar_sha.len(), 64);

        // 5. emu_step
        let step1_resp = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "emu_step",
                    "arguments": { "ticks": 90 }
                }
            }))
            .expect("emu_step response");
        let step1_json = extract_tool_payload(&step1_resp);
        assert_eq!(step1_json["ticks_executed"], 90);
        assert_eq!(step1_json["current_tick"], 90);
        assert_eq!(step1_json["has_live_thread"], true);
        assert!(step1_json["coverage_edges_after"].as_u64().unwrap_or(0) > 0);

        // 6. emu_press("FIRE")
        let press_resp = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "emu_press",
                    "arguments": {
                        "key": "FIRE",
                        "hold_ticks": 5,
                        "wait_ticks": 15
                    }
                }
            }))
            .expect("emu_press response");
        let press_json = extract_tool_payload(&press_resp);
        assert_eq!(press_json["key_code"], -5);
        assert_eq!(press_json["current_tick"], 110);

        // 7. emu_screenshot -> verify native MCP image block + PNG magic header `\x89PNG\r\n\x1a\n`
        let shot_resp = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "tools/call",
                "params": {
                    "name": "emu_screenshot",
                    "arguments": {}
                }
            }))
            .expect("emu_screenshot response");
        let shot_content = shot_resp["result"]["content"]
            .as_array()
            .expect("screenshot content array");
        assert_eq!(shot_content.len(), 2);
        assert_eq!(shot_content[0]["type"], "image");
        assert_eq!(shot_content[0]["mimeType"], "image/png");
        let b64_png = shot_content[0]["data"]
            .as_str()
            .expect("base64 png string");
        let raw_png = base64_decode(b64_png).expect("decode screenshot base64");
        assert!(
            raw_png.starts_with(b"\x89PNG\r\n\x1a\n"),
            "Decoded image must begin with canonical PNG signature"
        );
        assert_eq!(shot_content[1]["type"], "text");
        let shot_meta: Value =
            serde_json::from_str(shot_content[1]["text"].as_str().unwrap()).unwrap();
        assert_eq!(shot_meta["tick"], 110);
        assert!(shot_meta["width"].as_u64().unwrap_or(0) > 0);

        // 8. emu_inspect -> verify White-Box UI, coverage, threads, sentinel & observability
        let inspect_resp = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "tools/call",
                "params": {
                    "name": "emu_inspect",
                    "arguments": {}
                }
            }))
            .expect("emu_inspect response");
        let inspect_json = extract_tool_payload(&inspect_resp);
        assert_eq!(inspect_json["enabled"], true);
        assert_eq!(inspect_json["current_tick"], 110);
        assert!(inspect_json["ui"].is_object());
        assert!(inspect_json["threads"].is_array());
        assert!(inspect_json["observability"].is_object());
        assert!(inspect_json["sentinel_verdict"].is_string());

        // 9. emu_savestate("s1")
        let save_resp = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 8,
                "method": "tools/call",
                "params": {
                    "name": "emu_savestate",
                    "arguments": { "slot": "s1" }
                }
            }))
            .expect("emu_savestate response");
        let save_json = extract_tool_payload(&save_resp);
        let saved_hash = save_json["frame_hash"]
            .as_str()
            .expect("saved frame_hash")
            .to_string();
        assert_eq!(save_json["current_tick"], 110);
        assert_eq!(save_json["recorded_inputs"], 2);

        // 10. Advance emulator & mutate input log on a throwaway branch
        let branch_resp = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 9,
                "method": "tools/call",
                "params": {
                    "name": "emu_step",
                    "arguments": {
                        "ticks": 45,
                        "inputs": [
                            { "offset_tick": 2, "key": "DOWN", "action": "tap", "hold_ticks": 4 }
                        ]
                    }
                }
            }))
            .expect("branch emu_step response");
        let branch_json = extract_tool_payload(&branch_resp);
        assert_eq!(branch_json["current_tick"], 155);
        assert_eq!(server.session.inputs.len(), 4);

        // 11. emu_loadstate("s1") -> bitwise match of frame_hash AND clean rollback of G-07 inputs!
        let restore_resp = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "tools/call",
                "params": {
                    "name": "emu_loadstate",
                    "arguments": { "slot": "s1" }
                }
            }))
            .expect("emu_loadstate response");
        let restore_json = extract_tool_payload(&restore_resp);
        assert_eq!(restore_json["frame_hash"], saved_hash);
        assert_eq!(restore_json["restored_tick"], 110);
        assert_eq!(restore_json["restored_inputs"], 2);

        // 12. emu_explore
        let explore_resp = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 11,
                "method": "tools/call",
                "params": {
                    "name": "emu_explore",
                    "arguments": {
                        "budget_ticks": 60,
                        "strategy": "menu_breakthrough"
                    }
                }
            }))
            .expect("emu_explore response");
        let explore_json = extract_tool_payload(&explore_resp);
        assert!(explore_json["summary"].is_object());
        assert!(explore_json["available_slots"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|v| v == "s1")));

        // 13. emu_export_replay -> verify valid G-07 DifferentialScenario JSON
        let tmp_replay_path = std::env::temp_dir().join(format!(
            "j2me_mcp_test_replay_{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&tmp_replay_path);

        let export_resp = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 12,
                "method": "tools/call",
                "params": {
                    "name": "emu_export_replay",
                    "arguments": {
                        "output_path": tmp_replay_path.to_string_lossy(),
                        "scenario_type": "INPUT_SMOKE",
                        "description": "MCP integration test replay"
                    }
                }
            }))
            .expect("emu_export_replay response");
        let export_json = extract_tool_payload(&export_resp);
        assert_eq!(export_json["scenario_type"], "INPUT_SMOKE");

        let raw_scenario =
            std::fs::read_to_string(&tmp_replay_path).expect("Replay JSON written to disk");
        let parsed_scenario: DifferentialScenario =
            serde_json::from_str(&raw_scenario).expect("Valid G-07 DifferentialScenario schema");
        assert_eq!(parsed_scenario.game_id, "bounce_tales");
        assert_eq!(parsed_scenario.jar_sha256.as_deref(), Some(jar_sha));
        assert!(
            parsed_scenario.inputs.len() >= 2,
            "Expected >= 2 causal inputs after emu_explore, got {}",
            parsed_scenario.inputs.len()
        );
        assert_eq!(parsed_scenario.inputs[0].key, -5);
        assert_eq!(parsed_scenario.inputs[0].action, "press");
        assert_eq!(parsed_scenario.inputs[1].key, -5);
        assert_eq!(parsed_scenario.inputs[1].action, "release");
        assert!(parsed_scenario
            .inputs
            .windows(2)
            .all(|w| w[0].tick <= w[1].tick));
        assert!(!parsed_scenario.snapshot_ticks.is_empty());

        // 14. Roll back to slot "s1" and verify exported G-07 replay contains strictly the 2 pre-branch inputs
        let restore_s1_again = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 13,
                "method": "tools/call",
                "params": {
                    "name": "emu_loadstate",
                    "arguments": { "slot": "s1" }
                }
            }))
            .expect("emu_loadstate(s1) response");
        let restore_s1_json = extract_tool_payload(&restore_s1_again);
        assert_eq!(restore_s1_json["frame_hash"], saved_hash);
        assert_eq!(restore_s1_json["restored_inputs"], 2);

        let export_s1_resp = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 14,
                "method": "tools/call",
                "params": {
                    "name": "emu_export_replay",
                    "arguments": {
                        "output_path": tmp_replay_path.to_string_lossy(),
                        "scenario_type": "INPUT_SMOKE",
                        "description": "MCP s1 rollback replay"
                    }
                }
            }))
            .expect("emu_export_replay(s1) response");
        let _ = extract_tool_payload(&export_s1_resp);
        let raw_s1 = std::fs::read_to_string(&tmp_replay_path).expect("s1 replay JSON written");
        let parsed_s1: DifferentialScenario =
            serde_json::from_str(&raw_s1).expect("Valid s1 DifferentialScenario");
        assert_eq!(parsed_s1.inputs.len(), 2);

        let _ = std::fs::remove_file(&tmp_replay_path);
    }

    #[test]
    fn test_stdio_framing_newline_and_content_length_and_errors() {
        let mut server = McpServer::new();

        let ping_body = r#"{"jsonrpc":"2.0","id":101,"method":"ping"}"#;
        let notif_line = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        let unknown_line = r#"{"jsonrpc":"2.0","id":102,"method":"nonexistent/method"}"#;
        let unloaded_step = r#"{"jsonrpc":"2.0","id":103,"method":"tools/call","params":{"name":"emu_step","arguments":{"ticks":10}}}"#;

        let input_stream = format!(
            "{notif_line}\nContent-Length: {}\r\n\r\n{ping_body}{unknown_line}\n{unloaded_step}\n",
            ping_body.len()
        );
        let mut reader = Cursor::new(input_stream.into_bytes());
        let mut output = Vec::new();

        server
            .run_with_io(&mut reader, &mut output)
            .expect("run_with_io succeeded");

        let mut out_reader = Cursor::new(output);

        // Response 1: Content-Length reply for id=101 (notification produced 0 frames!)
        let (r1, mode1) = read_rpc_frame(&mut out_reader)
            .expect("frame 1 ok")
            .expect("frame 1 present");
        assert_eq!(mode1, FramingMode::ContentLength);
        assert_eq!(r1["id"], 101);
        assert_eq!(r1["result"], json!({}));

        // Response 2: Newline-delimited JSON-RPC -32601 error for id=102
        let (r2, mode2) = read_rpc_frame(&mut out_reader)
            .expect("frame 2 ok")
            .expect("frame 2 present");
        assert_eq!(mode2, FramingMode::NewlineDelimited);
        assert_eq!(r2["id"], 102);
        assert_eq!(r2["error"]["code"], ERR_METHOD_NOT_FOUND);

        // Response 3: MCP tool error (isError: true) for unloaded emu_step on id=103
        let (r3, mode3) = read_rpc_frame(&mut out_reader)
            .expect("frame 3 ok")
            .expect("frame 3 present");
        assert_eq!(mode3, FramingMode::NewlineDelimited);
        assert_eq!(r3["id"], 103);
        assert_eq!(r3["result"]["isError"], true);

        // EOF afterwards
        assert!(read_rpc_frame(&mut out_reader).expect("eof ok").is_none());
    }
}
