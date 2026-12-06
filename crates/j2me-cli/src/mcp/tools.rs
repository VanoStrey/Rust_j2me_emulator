//! Native MCP Tool Registry & White-Box Session State (`9` tools).
//!
//! Bridges LLM/VLM agents directly to `J2meEmulator`, White-Box UI/OCR/Coverage introspection,
//! `AnomalySentinel` health & causal reaction checks, `J2SS` in-memory time-travel slots,
//! `Go-Explore` coverage-guided state discovery, and `G-07` (`DifferentialScenario`) replay export.

use crate::fuzzer::anomaly_sentinel::{
    compute_scene_hash, AnomalyReport, AnomalySentinel,
};
use crate::fuzzer::explorer::{explore_emulator, ExploreStrategy, ExplorerConfig};
use crate::fuzzer::replay_recorder::{FuzzAction, ReplayEvent};
use crate::mcp::protocol::{mcp_tool_error, mcp_tool_json_ok};
use crate::scenario::{DifferentialScenario, ScenarioInputEvent, ScenarioResolution};
use j2me_core::heap::object::ObjectData;
use j2me_core::threads::green_thread::ThreadState;
use j2me_stdlib::bridge::whitebox::FrameTextEntry;
use j2me_stdlib::midp::lcdui::image::Image;
use j2me_stdlib::J2meEmulator;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const TICK_STEP_MS: f64 = 16.66667;
pub const MAX_STEP_TICKS: usize = 10_000;
pub const MAX_EXPLORE_TICKS: usize = 50_000;

/// Pure-Rust RFC 4648 standard Base64 encoder (zero external crate dependencies).
pub fn base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(ALPHABET[((triple >> 18) & 0x3F) as usize] as char);
        out.push(ALPHABET[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Pure-Rust RFC 4648 standard Base64 decoder (used for roundtrip verification).
#[cfg(test)]
pub fn base64_decode(encoded: &str) -> Result<Vec<u8>, String> {
    fn val(b: u8) -> Result<u8, String> {
        match b {
            b'A'..=b'Z' => Ok(b - b'A'),
            b'a'..=b'z' => Ok(b - b'a' + 26),
            b'0'..=b'9' => Ok(b - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err(format!("Invalid base64 byte: 0x{b:02x}")),
        }
    }
    let clean: Vec<u8> = encoded
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if !clean.len().is_multiple_of(4) {
        return Err("Base64 length is not a multiple of 4".to_string());
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for quad in clean.chunks(4) {
        let v0 = val(quad[0])? as u32;
        let v1 = val(quad[1])? as u32;
        let pad2 = quad[2] == b'=';
        let pad3 = quad[3] == b'=';
        if pad2 && !pad3 {
            return Err("Invalid base64 padding".to_string());
        }
        let v2 = if pad2 { 0 } else { val(quad[2])? as u32 };
        let v3 = if pad3 { 0 } else { val(quad[3])? as u32 };
        let triple = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
        out.push(((triple >> 16) & 0xFF) as u8);
        if !pad2 {
            out.push(((triple >> 8) & 0xFF) as u8);
        }
        if !pad3 {
            out.push((triple & 0xFF) as u8);
        }
    }
    Ok(out)
}

/// Pure-Rust FIPS 180-4 SHA-256 hex digest (zero external crate dependencies).
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while !(padded.len() + 8).is_multiple_of(64) {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            let off = i * 4;
            *word = u32::from_be_bytes([chunk[off], chunk[off + 1], chunk[off + 2], chunk[off + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut hex = String::with_capacity(64);
    for word in h {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{word:08x}");
    }
    hex
}

/// FNV-1a exact pixel hash matching `AnomalySentinel`'s internal frame hash.
#[inline]
pub fn compute_frame_hash(fb: &[u32]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for &p in fb {
        h ^= p as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[inline]
fn has_live_thread(emu: &J2meEmulator) -> bool {
    emu.scheduler.threads.iter().any(|t| {
        matches!(
            t.state,
            ThreadState::Ready
                | ThreadState::Running
                | ThreadState::Sleeping { .. }
                | ThreadState::Waiting { .. }
        )
    })
}

/// Resolves a key name or integer `Value` into `(key_code, canonical_name)`.
pub fn parse_key_value(v: &Value) -> Result<(i32, String), String> {
    if let Some(code) = v.as_i64() {
        let code_i32 = i32::try_from(code).map_err(|_| format!("Key code out of i32 range: {code}"))?;
        let label = canonical_key_name(code_i32).unwrap_or_else(|| code_i32.to_string());
        return Ok((code_i32, label));
    }
    if let Some(raw) = v.as_str() {
        return parse_key_str(raw);
    }
    Err("Key must be a string name (e.g. \"FIRE\", \"SOFT1\", \"UP\", \"5\") or integer key code".to_string())
}

pub fn parse_key_str(raw: &str) -> Result<(i32, String), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Key string cannot be empty".to_string());
    }
    let upper = trimmed.to_ascii_uppercase();
    let stripped = upper.strip_prefix("KEY_").unwrap_or(&upper);

    let mapped = match stripped {
        "UP" | "UP_ARROW" => Some((-1, "UP")),
        "DOWN" | "DOWN_ARROW" => Some((-2, "DOWN")),
        "LEFT" | "LEFT_ARROW" => Some((-3, "LEFT")),
        "RIGHT" | "RIGHT_ARROW" => Some((-4, "RIGHT")),
        "FIRE" | "OK" | "ENTER" | "SELECT" | "SOFT3" | "SOFTKEY3" => Some((-5, "FIRE")),
        "SOFT1" | "LSK" | "LEFT_SOFT" | "SOFTKEY1" => Some((-6, "SOFT1")),
        "SOFT2" | "RSK" | "RIGHT_SOFT" | "SOFTKEY2" => Some((-7, "SOFT2")),
        "CLEAR" | "BACK" | "BACKSPACE" | "C" => Some((-8, "CLEAR")),
        "SEND" | "CALL" => Some((-10, "SEND")),
        "END" => Some((-11, "END")),
        "0" | "NUM0" => Some((48, "0")),
        "1" | "NUM1" => Some((49, "1")),
        "2" | "NUM2" => Some((50, "2")),
        "3" | "NUM3" => Some((51, "3")),
        "4" | "NUM4" => Some((52, "4")),
        "5" | "NUM5" => Some((53, "5")),
        "6" | "NUM6" => Some((54, "6")),
        "7" | "NUM7" => Some((55, "7")),
        "8" | "NUM8" => Some((56, "8")),
        "9" | "NUM9" => Some((57, "9")),
        "*" | "STAR" | "ASTERISK" => Some((42, "*")),
        "#" | "POUND" | "HASH" => Some((35, "#")),
        _ => None,
    };

    if let Some((code, canon)) = mapped {
        return Ok((code, canon.to_string()));
    }

    if let Ok(code) = trimmed.parse::<i32>() {
        let label = canonical_key_name(code).unwrap_or_else(|| code.to_string());
        return Ok((code, label));
    }

    Err(format!(
        "Unrecognized key '{raw}'. Supported keys: UP, DOWN, LEFT, RIGHT, FIRE/OK/ENTER, SOFT1/LSK, SOFT2/RSK, CLEAR/BACK, 0..9, */STAR, #/POUND, or integer key code."
    ))
}

pub fn canonical_key_name(code: i32) -> Option<String> {
    let s = match code {
        -1 => "UP",
        -2 => "DOWN",
        -3 => "LEFT",
        -4 => "RIGHT",
        -5 => "FIRE",
        -6 => "SOFT1",
        -7 => "SOFT2",
        -8 => "CLEAR",
        -10 => "SEND",
        -11 => "END",
        35 => "#",
        42 => "*",
        48..=57 => return Some(((code as u8) as char).to_string()),
        _ => return None,
    };
    Some(s.to_string())
}

/// Returns the complete MCP `tools/list` schema array for all 9 emulator tools.
pub fn tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "emu_load",
            "description": "Load a J2ME MIDlet .jar archive into a fresh emulator instance with White-Box UI/OCR/Coverage perception enabled. Automatically loads an adjacent <stem>.jad descriptor if present, auto-detects native screen resolution unless overridden, computes SHA-256 for G-07 replay verification, and saves an 'initial' J2SS slot.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "jar_path": {
                        "type": "string",
                        "description": "Filesystem path to the .jar file (absolute or relative to the workspace)."
                    },
                    "width": {
                        "type": "integer",
                        "minimum": 16,
                        "maximum": 2048,
                        "description": "Optional explicit screen width in pixels. Omit to auto-detect native resolution from Manifest/JAD/assets."
                    },
                    "height": {
                        "type": "integer",
                        "minimum": 16,
                        "maximum": 2048,
                        "description": "Optional explicit screen height in pixels. Omit to auto-detect native resolution from Manifest/JAD/assets."
                    },
                    "strict_mode": {
                        "type": "boolean",
                        "default": true,
                        "description": "When true (default), uncaught guest Java exceptions fail strictly without silent auto-healing."
                    }
                },
                "required": ["jar_path"]
            }
        }),
        json!({
            "name": "emu_step",
            "description": "Advance the J2ME emulator by `ticks` frames (16.67ms/tick at 60Hz slice cadence) with optional scheduled key events, draining synthesized audio through AnomalySentinel and returning frame/coverage/exception deltas.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ticks": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_STEP_TICKS,
                        "description": "Number of ticks to execute (1..=10000; 60 ticks ~= 1 second)."
                    },
                    "inputs": {
                        "type": "array",
                        "description": "Optional timed input events scheduled relative to the start of this step (offset_tick = 0 fires on the first tick of this call).",
                        "items": {
                            "type": "object",
                            "properties": {
                                "offset_tick": {
                                    "type": "integer",
                                    "minimum": 0,
                                    "default": 0,
                                    "description": "0-based tick offset within `0..ticks` when the key action fires."
                                },
                                "key": {
                                    "description": "Key name (FIRE, OK, ENTER, SOFT1, LSK, SOFT2, RSK, UP, DOWN, LEFT, RIGHT, CLEAR, BACK, 0..9, *, #) or raw MIDP integer key code.",
                                    "anyOf": [
                                        { "type": "string" },
                                        { "type": "integer" }
                                    ]
                                },
                                "action": {
                                    "type": "string",
                                    "enum": ["press", "release", "down", "up", "tap"],
                                    "default": "tap",
                                    "description": "Key action: 'press'/'down', 'release'/'up', or 'tap' (press then release after hold_ticks)."
                                },
                                "hold_ticks": {
                                    "type": "integer",
                                    "minimum": 1,
                                    "default": 5,
                                    "description": "Hold duration in ticks when action is 'tap'."
                                }
                            },
                            "required": ["key"]
                        }
                    }
                },
                "required": ["ticks"]
            }
        }),
        json!({
            "name": "emu_press",
            "description": "High-level key press-hold-release-wait helper for playing J2ME games and navigating menus. Presses `key`, runs `hold_ticks` frames, releases `key`, runs `wait_ticks` frames, records both events in the G-07 causal replay log, and returns immediate visual/UI/OCR feedback.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "key": {
                        "description": "Key name (FIRE, OK, ENTER, SOFT1, LSK, SOFT2, RSK, UP, DOWN, LEFT, RIGHT, CLEAR, BACK, 0..9, */STAR, #/POUND) or integer key code.",
                        "anyOf": [
                            { "type": "string" },
                            { "type": "integer" }
                        ]
                    },
                    "hold_ticks": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 1000,
                        "default": 5,
                        "description": "Number of ticks to keep the key held down before releasing (default: 5)."
                    },
                    "wait_ticks": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": 5000,
                        "default": 15,
                        "description": "Number of ticks to advance after releasing the key so animations/menus settle (default: 15)."
                    }
                },
                "required": ["key"]
            }
        }),
        json!({
            "name": "emu_screenshot",
            "description": "Capture the current emulator LCD framebuffer as a lossless PNG image (native MCP image content block) plus frame metadata (dimensions, tick, scene_hash) for multimodal VLM inspection.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "required": []
            }
        }),
        json!({
            "name": "emu_inspect",
            "description": "Inspect the full White-Box state of the running MIDlet without OCR latency: active Displayable (Canvas/List/Form/Alert/TextBox), bound SOFT1/SOFT2 commands and command types (OK/BACK/EXIT/SCREEN), List items & selected_index, rendered frame_texts (0-ms OCR), green threads, heap/GC stats, bytecode edge coverage, recent exceptions/unhandled APIs, audio energy, AnomalySentinel verdict, and G-08 observability report.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "required": []
            }
        }),
        json!({
            "name": "emu_savestate",
            "description": "Save an instant in-memory J2SS VM snapshot under `slot`, preserving heap, threads, RMS, framebuffer, current_tick, and the exact G-07 causal input history up to this point.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "slot": {
                        "type": "string",
                        "description": "Non-empty slot identifier (e.g. 'menu', 'level1_start', 'before_jump')."
                    }
                },
                "required": ["slot"]
            }
        }),
        json!({
            "name": "emu_loadstate",
            "description": "Restore a previously saved in-memory J2SS snapshot from `slot`, rolling back VM state, framebuffer, current_tick, and the G-07 causal input log so subsequent replay exports remain a clean causal branch without discarded actions.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "slot": {
                        "type": "string",
                        "description": "Name of a slot created via `emu_savestate`, `'initial'`, or `'explore_*'` from `emu_explore`."
                    }
                },
                "required": ["slot"]
            }
        }),
        json!({
            "name": "emu_explore",
            "description": "Run the fast Rust Go-Explore coverage-guided explorer from the current emulator state for `budget_ticks`, automatically registering discovered checkpoints as `'explore_<id>'` (and `'explore_best'`) slots for `emu_loadstate` and advancing the session to the highest-scoring state.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "budget_ticks": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_EXPLORE_TICKS,
                        "description": "Total tick budget allocated to coverage-guided state exploration (1..=50000)."
                    },
                    "strategy": {
                        "type": "string",
                        "enum": ["balanced", "menu_breakthrough", "bug_hunter"],
                        "default": "balanced",
                        "description": "Exploration heuristic: 'balanced', 'menu_breakthrough' (prioritize entering Level 1), or 'bug_hunter' (stress edge cases)."
                    },
                    "seed": {
                        "type": "integer",
                        "default": 42,
                        "description": "Deterministic PRNG seed for exploration."
                    }
                },
                "required": ["budget_ticks"]
            }
        }),
        json!({
            "name": "emu_export_replay",
            "description": "Export the current session's clean causal input history as a deterministic G-07 DifferentialScenario JSON file runnable directly via `j2me-cli --scenario <output_path>`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "output_path": {
                        "type": "string",
                        "description": "Destination file path for the exported G-07 scenario JSON."
                    },
                    "scenario_type": {
                        "type": "string",
                        "default": "GAMEPLAY",
                        "description": "Canonical G-07 scenario classification ('INIT', 'INPUT_SMOKE', 'GAMEPLAY', or 'LONGRUNNING')."
                    },
                    "description": {
                        "type": "string",
                        "description": "Human-readable description of what this replay proves (e.g. 'Enters Level 1 and collects first ring')."
                    }
                },
                "required": ["output_path"]
            }
        }),
    ]
}

/// In-memory `J2SS` checkpoint paired with exact `G-07` causal replay lineage.
#[derive(Debug, Clone)]
pub struct SavedMcpSlot {
    pub bytes: Vec<u8>,
    pub current_tick: usize,
    pub inputs: Vec<ScenarioInputEvent>,
    pub sentinel: AnomalySentinel,
    pub last_anomaly: Option<AnomalyReport>,
    pub frame_texts: Vec<FrameTextEntry>,
    pub frame_hash: u64,
    pub scene_hash: u64,
}

/// Stateful emulator session backing `McpServer`.
pub struct McpSession {
    pub emu: Option<J2meEmulator>,
    pub sentinel: AnomalySentinel,
    pub last_anomaly: Option<AnomalyReport>,
    pub current_tick: usize,
    pub inputs: Vec<ScenarioInputEvent>,
    pub slots: HashMap<String, SavedMcpSlot>,
    pub game_id: String,
    pub jar_path: String,
    pub jar_sha256: String,
    audio_scratch: Vec<f32>,
}

impl Default for McpSession {
    fn default() -> Self {
        Self::new()
    }
}

impl McpSession {
    pub fn new() -> Self {
        Self {
            emu: None,
            sentinel: AnomalySentinel::new(),
            last_anomaly: None,
            current_tick: 0,
            inputs: Vec::new(),
            slots: HashMap::new(),
            game_id: String::new(),
            jar_path: String::new(),
            jar_sha256: String::new(),
            audio_scratch: vec![0.0f32; 4096],
        }
    }

    pub fn call_tool(&mut self, name: &str, args: &Value) -> Value {
        let res = match name {
            "emu_load" => self.tool_load(args),
            "emu_step" => self.tool_step(args),
            "emu_press" => self.tool_press(args),
            "emu_screenshot" => return self.tool_screenshot(args),
            "emu_inspect" => self.tool_inspect(args),
            "emu_savestate" => self.tool_savestate(args),
            "emu_loadstate" => self.tool_loadstate(args),
            "emu_explore" => self.tool_explore(args),
            "emu_export_replay" => self.tool_export_replay(args),
            other => Err(format!(
                "Unknown tool '{other}'. Call tools/list to inspect the 9 available emulator tools."
            )),
        };

        match res {
            Ok(payload) => mcp_tool_json_ok(&payload),
            Err(err_msg) => mcp_tool_error(err_msg),
        }
    }

    fn resolve_jar_candidate(raw_path: &str) -> Result<PathBuf, String> {
        let direct = PathBuf::from(raw_path);
        if direct.is_file() {
            return Ok(direct);
        }
        for prefix in ["web", "../web", "../../web"] {
            let cand = Path::new(prefix).join(raw_path);
            if cand.is_file() {
                return Ok(cand);
            }
        }
        Err(format!("JAR file not found: '{raw_path}'"))
    }

    fn parse_optional_dim(args: &Value, field: &str) -> Result<Option<u32>, String> {
        match args.get(field) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => {
                let n = v
                    .as_u64()
                    .ok_or_else(|| format!("Parameter '{field}' must be a positive integer"))?;
                if !(16..=2048).contains(&n) {
                    return Err(format!(
                        "Parameter '{field}' must be between 16 and 2048 (got {n})"
                    ));
                }
                Ok(Some(n as u32))
            }
        }
    }

    fn capture_slot_from_current(&self, emu: &J2meEmulator) -> SavedMcpSlot {
        let bytes = emu.export_savestate();
        let fb = &emu.context.framebuffer;
        let w = emu.context.screen_width as usize;
        let h = emu.context.screen_height as usize;
        let frame_texts = emu
            .context
            .whitebox
            .as_ref()
            .map(|wb| wb.current_frame_texts().to_vec())
            .unwrap_or_default();
        SavedMcpSlot {
            bytes,
            current_tick: self.current_tick,
            inputs: self.inputs.clone(),
            sentinel: self.sentinel.clone(),
            last_anomaly: self.last_anomaly.clone(),
            frame_texts,
            frame_hash: compute_frame_hash(fb),
            scene_hash: compute_scene_hash(fb, w, h),
        }
    }

    /// Executes a single emulator tick (`16.66667` ms), draining audio and updating `AnomalySentinel`.
    fn advance_one_tick(&mut self) -> Option<AnomalyReport> {
        let emu = self.emu.as_mut()?;
        self.current_tick = self.current_tick.saturating_add(1);
        emu.tick(TICK_STEP_MS);
        let n_samples = emu.read_audio_samples(&mut self.audio_scratch);
        let detected =
            self.sentinel
                .check_tick(self.current_tick, emu, &self.audio_scratch[..n_samples]);
        if let Some(ref anom) = detected {
            self.last_anomaly = Some(anom.clone());
        }
        detected
    }

    /// Delivers a key press/release scheduled right before `self.current_tick + 1` (exact `G-07` tick alignment).
    fn deliver_key_for_next_tick(&mut self, key_code: i32, pressed: bool, free_key: Option<String>) {
        let target_tick = self.current_tick.saturating_add(1);
        if let Some(emu) = self.emu.as_mut() {
            if pressed {
                let baseline_hash = compute_frame_hash(&emu.context.framebuffer);
                self.sentinel.note_input_probe(target_tick, baseline_hash);
            } else {
                self.sentinel.note_input_delivered();
            }
            emu.key_event(key_code, pressed);
        }
        self.inputs.push(ScenarioInputEvent {
            tick: target_tick,
            key: key_code,
            action: if pressed {
                "press".to_string()
            } else {
                "release".to_string()
            },
            free_key,
        });
    }

    fn tool_load(&mut self, args: &Value) -> Result<Value, String> {
        let raw_jar_path = args
            .get("jar_path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Missing required non-empty string parameter 'jar_path'".to_string())?;

        let explicit_w = Self::parse_optional_dim(args, "width")?;
        let explicit_h = Self::parse_optional_dim(args, "height")?;
        let strict_mode = match args.get("strict_mode") {
            None | Some(Value::Null) => true,
            Some(v) => v
                .as_bool()
                .ok_or_else(|| "Parameter 'strict_mode' must be a boolean".to_string())?,
        };

        let resolved_path = Self::resolve_jar_candidate(raw_jar_path)?;
        let jar_bytes = fs::read(&resolved_path)
            .map_err(|e| format!("Failed to read JAR '{}': {e}", resolved_path.display()))?;
        let jar_sha256 = sha256_hex(&jar_bytes);

        let init_w = explicit_w.unwrap_or(240);
        let init_h = explicit_h.unwrap_or(320);
        let mut emu = J2meEmulator::new(init_w, init_h, 44100);
        emu.set_strict_mode(strict_mode);
        emu.set_whitebox_enabled(true);

        // Automatically load adjacent <stem>.jad if present alongside the .jar
        let jad_path = resolved_path.with_extension("jad");
        let mut jad_loaded = false;
        if jad_path.is_file() {
            if let Ok(jad_bytes) = fs::read(&jad_path) {
                emu.load_jad(&jad_bytes);
                jad_loaded = true;
            }
        }

        let filename = resolved_path.file_name().and_then(|s| s.to_str());
        let app_name = emu.load_jar_with_filename(&jar_bytes, filename)?;

        // Honor explicit user resolution override if width and/or height were provided
        if explicit_w.is_some() || explicit_h.is_some() {
            let final_w = explicit_w.unwrap_or(emu.context.screen_width);
            let final_h = explicit_h.unwrap_or(emu.context.screen_height);
            emu.set_screen_size(final_w, final_h);
        }
        emu.set_strict_mode(strict_mode);
        emu.set_whitebox_enabled(true);

        let midlet_name = emu
            .get_app_property("MIDlet-Name")
            .map(str::to_string)
            .unwrap_or(app_name);
        let midlet_vendor = emu.get_app_property("MIDlet-Vendor").map(str::to_string);
        let midlet_version = emu.get_app_property("MIDlet-Version").map(str::to_string);
        let main_class = emu
            .midlet_obj
            .and_then(|id| match emu.heap.get(id) {
                Some(ObjectData::Instance(inst)) => Some(inst.class_name.clone()),
                _ => None,
            })
            .or_else(|| {
                emu.context
                    .jar
                    .as_ref()
                    .and_then(|j| j.manifest.as_ref())
                    .and_then(|m| m.get_primary_midlet_class())
            });
        let class_count = emu.class_loader.classes.len();
        let screen_width = emu.context.screen_width;
        let screen_height = emu.context.screen_height;

        let canonical_jar = fs::canonicalize(&resolved_path)
            .unwrap_or_else(|_| resolved_path.clone())
            .to_string_lossy()
            .into_owned();
        let game_id = resolved_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("j2me_game")
            .to_string();

        self.sentinel = AnomalySentinel::new();
        self.last_anomaly = None;
        self.current_tick = 0;
        self.inputs.clear();
        self.slots.clear();
        self.game_id = game_id.clone();
        self.jar_path = canonical_jar.clone();
        self.jar_sha256 = jar_sha256.clone();

        let initial_slot = self.capture_slot_from_current(&emu);
        self.slots.insert("initial".to_string(), initial_slot);
        self.emu = Some(emu);

        Ok(json!({
            "game_id": game_id,
            "jar_path": canonical_jar,
            "jar_sha256": jar_sha256,
            "jad_loaded": jad_loaded,
            "midlet_name": midlet_name,
            "midlet_vendor": midlet_vendor,
            "midlet_version": midlet_version,
            "main_class": main_class,
            "class_count": class_count,
            "screen_width": screen_width,
            "screen_height": screen_height,
            "strict_mode": strict_mode,
            "whitebox_enabled": true,
            "available_slots": ["initial"]
        }))
    }

    fn tool_step(&mut self, args: &Value) -> Result<Value, String> {
        if self.emu.is_none() {
            return Err("No JAR loaded. Call 'emu_load' before 'emu_step'.".to_string());
        }

        let ticks_u64 = args
            .get("ticks")
            .and_then(Value::as_u64)
            .ok_or_else(|| "Missing required integer parameter 'ticks' (1..=10000)".to_string())?;
        if ticks_u64 == 0 || ticks_u64 > MAX_STEP_TICKS as u64 {
            return Err(format!(
                "Parameter 'ticks' must be in range 1..={MAX_STEP_TICKS} (got {ticks_u64})"
            ));
        }
        let ticks = ticks_u64 as usize;

        // Parse and validate scheduled step inputs before mutating state
        // Map: step_offset (0..ticks) -> Vec<(key_code, pressed, key_label)>
        let mut scheduled: HashMap<usize, Vec<(i32, bool, String)>> = HashMap::new();
        let mut trailing_releases: Vec<(i32, String)> = Vec::new();

        if let Some(inputs_val) = args.get("inputs") {
            if !inputs_val.is_null() {
                let arr = inputs_val
                    .as_array()
                    .ok_or_else(|| "Parameter 'inputs' must be an array of input objects".to_string())?;
                for (idx, item) in arr.iter().enumerate() {
                    let obj = item.as_object().ok_or_else(|| {
                        format!("inputs[{idx}] must be an object with 'key' and optional 'offset_tick'/'action'")
                    })?;
                    let offset = match obj.get("offset_tick") {
                        None | Some(Value::Null) => 0usize,
                        Some(v) => {
                            let n = v.as_u64().ok_or_else(|| {
                                format!("inputs[{idx}].offset_tick must be a non-negative integer")
                            })? as usize;
                            if n >= ticks {
                                return Err(format!(
                                    "inputs[{idx}].offset_tick ({n}) must be less than ticks ({ticks})"
                                ));
                            }
                            n
                        }
                    };
                    let key_val = obj
                        .get("key")
                        .ok_or_else(|| format!("inputs[{idx}] is missing required field 'key'"))?;
                    let (key_code, key_label) = parse_key_value(key_val)?;
                    let action_raw = obj
                        .get("action")
                        .and_then(Value::as_str)
                        .unwrap_or("tap")
                        .trim()
                        .to_ascii_lowercase();

                    match action_raw.as_str() {
                        "press" | "down" => {
                            scheduled
                                .entry(offset)
                                .or_default()
                                .push((key_code, true, key_label));
                        }
                        "release" | "up" => {
                            scheduled
                                .entry(offset)
                                .or_default()
                                .push((key_code, false, key_label));
                        }
                        "tap" => {
                            let hold = match obj.get("hold_ticks") {
                                None | Some(Value::Null) => 5usize,
                                Some(v) => {
                                    let h = v.as_u64().ok_or_else(|| {
                                        format!("inputs[{idx}].hold_ticks must be a positive integer")
                                    })? as usize;
                                    if h == 0 {
                                        return Err(format!("inputs[{idx}].hold_ticks must be >= 1"));
                                    }
                                    h
                                }
                            };
                            scheduled
                                .entry(offset)
                                .or_default()
                                .push((key_code, true, key_label.clone()));
                            let rel_offset = offset.saturating_add(hold);
                            if rel_offset < ticks {
                                scheduled
                                    .entry(rel_offset)
                                    .or_default()
                                    .push((key_code, false, key_label));
                            } else if ticks > offset + 1 {
                                // Release before final tick of this batch so key never stays stuck
                                scheduled
                                    .entry(ticks - 1)
                                    .or_default()
                                    .push((key_code, false, key_label));
                            } else {
                                trailing_releases.push((key_code, key_label));
                            }
                        }
                        other => {
                            return Err(format!(
                                "inputs[{idx}].action '{other}' is invalid. Expected 'press', 'release', 'down', 'up', or 'tap'."
                            ));
                        }
                    }
                }
            }
        }

        let (frame_hash_before, coverage_edges_before, vm_tick_before) = {
            let emu = self.emu.as_ref().ok_or("Emulator unavailable")?;
            (
                compute_frame_hash(&emu.context.framebuffer),
                emu.coverage_edge_count(),
                emu.context.tick_count,
            )
        };

        let mut step_anomaly: Option<AnomalyReport> = None;
        for step_idx in 0..ticks {
            if let Some(events) = scheduled.remove(&step_idx) {
                for (key_code, pressed, label) in events {
                    self.deliver_key_for_next_tick(key_code, pressed, Some(label));
                }
            }
            if let Some(anom) = self.advance_one_tick() {
                if step_anomaly.is_none() {
                    step_anomaly = Some(anom);
                }
            }
        }

        if !trailing_releases.is_empty() {
            for (key_code, label) in trailing_releases {
                self.deliver_key_for_next_tick(key_code, false, Some(label));
            }
            if let Some(anom) = self.advance_one_tick() {
                if step_anomaly.is_none() {
                    step_anomaly = Some(anom);
                }
            }
        }

        let emu = self.emu.as_ref().ok_or("Emulator unavailable")?;
        let frame_hash_after = compute_frame_hash(&emu.context.framebuffer);
        let scene_hash_after = compute_scene_hash(
            &emu.context.framebuffer,
            emu.context.screen_width as usize,
            emu.context.screen_height as usize,
        );
        let coverage_edges_after = emu.coverage_edge_count();
        let wb = emu.whitebox_snapshot();
        let new_exceptions: Vec<_> = wb
            .recent_exceptions
            .into_iter()
            .filter(|e| e.tick > vm_tick_before)
            .collect();
        let effective_anomaly = step_anomaly.or_else(|| self.last_anomaly.clone());
        let (verdict, flags) =
            self.sentinel
                .evaluate_verdict(emu, self.current_tick, &effective_anomaly);

        Ok(json!({
            "ticks_executed": ticks,
            "current_tick": self.current_tick,
            "frame_hash_before": format!("{frame_hash_before:016x}"),
            "frame_hash_after": format!("{frame_hash_after:016x}"),
            "frame_changed": frame_hash_before != frame_hash_after,
            "scene_hash": format!("{scene_hash_after:016x}"),
            "coverage_edges_before": coverage_edges_before,
            "coverage_edges_after": coverage_edges_after,
            "coverage_edges_delta": coverage_edges_after.saturating_sub(coverage_edges_before),
            "unique_native_calls": emu.coverage_native_count(),
            "new_exceptions": new_exceptions,
            "anomaly": effective_anomaly,
            "sentinel_verdict": verdict.to_string(),
            "sentinel_flags": flags,
            "has_live_thread": has_live_thread(emu),
        }))
    }

    fn tool_press(&mut self, args: &Value) -> Result<Value, String> {
        if self.emu.is_none() {
            return Err("No JAR loaded. Call 'emu_load' before 'emu_press'.".to_string());
        }

        let key_val = args
            .get("key")
            .ok_or_else(|| "Missing required parameter 'key'".to_string())?;
        let (key_code, key_name) = parse_key_value(key_val)?;

        let hold_ticks = match args.get("hold_ticks") {
            None | Some(Value::Null) => 5usize,
            Some(v) => {
                let n = v
                    .as_u64()
                    .ok_or_else(|| "Parameter 'hold_ticks' must be a positive integer".to_string())?
                    as usize;
                if !(1..=1_000).contains(&n) {
                    return Err(format!("Parameter 'hold_ticks' must be in 1..=1000 (got {n})"));
                }
                n
            }
        };

        let wait_ticks = match args.get("wait_ticks") {
            None | Some(Value::Null) => 15usize,
            Some(v) => {
                let n = v
                    .as_u64()
                    .ok_or_else(|| "Parameter 'wait_ticks' must be a non-negative integer".to_string())?
                    as usize;
                if n > 5_000 {
                    return Err(format!("Parameter 'wait_ticks' must be <= 5000 (got {n})"));
                }
                n
            }
        };

        let (frame_hash_before, scene_hash_before, coverage_before) = {
            let emu = self.emu.as_ref().ok_or("Emulator unavailable")?;
            let fb = &emu.context.framebuffer;
            (
                compute_frame_hash(fb),
                compute_scene_hash(
                    fb,
                    emu.context.screen_width as usize,
                    emu.context.screen_height as usize,
                ),
                emu.coverage_edge_count(),
            )
        };

        let mut press_anomaly: Option<AnomalyReport> = None;

        // 1. Key Down + hold_ticks
        self.deliver_key_for_next_tick(key_code, true, Some(key_name.clone()));
        for _ in 0..hold_ticks {
            if let Some(anom) = self.advance_one_tick() {
                if press_anomaly.is_none() {
                    press_anomaly = Some(anom);
                }
            }
        }

        // 2. Key Up + settle ticks (at least 1 tick so release is deterministically processed on G-07 replay)
        self.deliver_key_for_next_tick(key_code, false, Some(key_name.clone()));
        let settle_ticks = wait_ticks.max(1);
        for _ in 0..settle_ticks {
            if let Some(anom) = self.advance_one_tick() {
                if press_anomaly.is_none() {
                    press_anomaly = Some(anom);
                }
            }
        }

        let emu = self.emu.as_ref().ok_or("Emulator unavailable")?;
        let fb = &emu.context.framebuffer;
        let frame_hash_after = compute_frame_hash(fb);
        let scene_hash_after = compute_scene_hash(
            fb,
            emu.context.screen_width as usize,
            emu.context.screen_height as usize,
        );
        let coverage_after = emu.coverage_edge_count();
        let wb = emu.whitebox_snapshot();

        Ok(json!({
            "key_code": key_code,
            "key_name": key_name,
            "hold_ticks": hold_ticks,
            "wait_ticks": settle_ticks,
            "current_tick": self.current_tick,
            "frame_changed": frame_hash_before != frame_hash_after,
            "scene_changed": scene_hash_before != scene_hash_after,
            "coverage_edges_delta": coverage_after.saturating_sub(coverage_before),
            "frame_texts": wb.frame_texts,
            "ui": {
                "displayable_kind": wb.ui.displayable_kind,
                "title": wb.ui.title,
                "soft1": wb.ui.soft1,
                "soft2": wb.ui.soft2,
                "selected_index": wb.ui.selected_index,
                "list_items": wb.ui.list_items,
            },
            "anomaly": press_anomaly.or_else(|| self.last_anomaly.clone()),
        }))
    }

    fn tool_screenshot(&self, _args: &Value) -> Value {
        let Some(emu) = self.emu.as_ref() else {
            return mcp_tool_error("No JAR loaded. Call 'emu_load' before 'emu_screenshot'.");
        };

        let w = emu.context.screen_width;
        let h = emu.context.screen_height;
        let fb = &emu.context.framebuffer;
        let png_bytes = Image::encode_png(fb, w, h);
        let b64 = base64_encode(&png_bytes);
        let scene_hash = compute_scene_hash(fb, w as usize, h as usize);
        let frame_hash = compute_frame_hash(fb);
        let non_black_pixels = fb.iter().filter(|&&p| (p & 0x00FFFFFF) != 0).count();

        let meta_text = json!({
            "width": w,
            "height": h,
            "tick": self.current_tick,
            "scene_hash": format!("{scene_hash:016x}"),
            "frame_hash": format!("{frame_hash:016x}"),
            "non_black_pixels": non_black_pixels,
        })
        .to_string();

        json!({
            "content": [
                {
                    "type": "image",
                    "data": b64,
                    "mimeType": "image/png"
                },
                {
                    "type": "text",
                    "text": meta_text
                }
            ],
            "isError": false
        })
    }

    fn tool_inspect(&self, _args: &Value) -> Result<Value, String> {
        let emu = self
            .emu
            .as_ref()
            .ok_or_else(|| "No JAR loaded. Call 'emu_load' before 'emu_inspect'.".to_string())?;

        let wb = emu.whitebox_snapshot();
        let observability = emu.evaluate_observability(false);
        let (verdict, flags) =
            self.sentinel
                .evaluate_verdict(emu, self.current_tick, &self.last_anomaly);
        let fb = &emu.context.framebuffer;
        let frame_hash = compute_frame_hash(fb);
        let scene_hash = compute_scene_hash(
            fb,
            emu.context.screen_width as usize,
            emu.context.screen_height as usize,
        );

        let mut root = serde_json::to_value(&wb)
            .map_err(|e| format!("Failed to serialize WhiteBoxSnapshot: {e}"))?;
        if let Some(obj) = root.as_object_mut() {
            obj.insert("current_tick".to_string(), json!(self.current_tick));
            obj.insert(
                "screen_width".to_string(),
                json!(emu.context.screen_width),
            );
            obj.insert(
                "screen_height".to_string(),
                json!(emu.context.screen_height),
            );
            obj.insert("gc_count".to_string(), json!(emu.gc_count));
            obj.insert("frame_hash".to_string(), json!(format!("{frame_hash:016x}")));
            obj.insert("scene_hash".to_string(), json!(format!("{scene_hash:016x}")));
            obj.insert(
                "audio_energy".to_string(),
                json!(self.sentinel.total_audio_energy),
            );
            obj.insert(
                "sentinel_verdict".to_string(),
                json!(verdict.to_string()),
            );
            obj.insert("sentinel_flags".to_string(), json!(flags));
            obj.insert("last_anomaly".to_string(), json!(self.last_anomaly));
            obj.insert("observability".to_string(), json!(observability));
        }
        Ok(root)
    }

    fn tool_savestate(&mut self, args: &Value) -> Result<Value, String> {
        let slot_name = args
            .get("slot")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Missing required non-empty string parameter 'slot'".to_string())?
            .to_string();

        let emu = self
            .emu
            .as_ref()
            .ok_or_else(|| "No JAR loaded. Call 'emu_load' before 'emu_savestate'.".to_string())?;

        let slot = self.capture_slot_from_current(emu);
        let byte_len = slot.bytes.len();
        let frame_hash = slot.frame_hash;
        let scene_hash = slot.scene_hash;
        let recorded_inputs = slot.inputs.len();
        self.slots.insert(slot_name.clone(), slot);

        let mut available: Vec<String> = self.slots.keys().cloned().collect();
        available.sort();

        Ok(json!({
            "slot": slot_name,
            "byte_len": byte_len,
            "current_tick": self.current_tick,
            "recorded_inputs": recorded_inputs,
            "frame_hash": format!("{frame_hash:016x}"),
            "scene_hash": format!("{scene_hash:016x}"),
            "available_slots": available,
        }))
    }

    fn tool_loadstate(&mut self, args: &Value) -> Result<Value, String> {
        let slot_name = args
            .get("slot")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Missing required non-empty string parameter 'slot'".to_string())?;

        if self.emu.is_none() {
            return Err("No JAR loaded. Call 'emu_load' before 'emu_loadstate'.".to_string());
        }

        let slot = self.slots.get(slot_name).cloned().ok_or_else(|| {
            let mut keys: Vec<String> = self.slots.keys().cloned().collect();
            keys.sort();
            format!(
                "Slot '{slot_name}' not found. Available slots: {:?}",
                keys
            )
        })?;

        let emu = self.emu.as_mut().ok_or("Emulator unavailable")?;
        emu.import_savestate(&slot.bytes)?;
        if let Some(wb) = emu.context.whitebox.as_mut() {
            wb.staging_frame_texts.clear();
            wb.last_frame_texts = slot.frame_texts.clone();
        }

        self.current_tick = slot.current_tick;
        self.inputs = slot.inputs;
        self.sentinel = slot.sentinel;
        self.last_anomaly = slot.last_anomaly;

        let fb = &emu.context.framebuffer;
        let frame_hash = compute_frame_hash(fb);
        let scene_hash = compute_scene_hash(
            fb,
            emu.context.screen_width as usize,
            emu.context.screen_height as usize,
        );

        Ok(json!({
            "slot": slot_name,
            "restored_tick": self.current_tick,
            "restored_inputs": self.inputs.len(),
            "frame_hash": format!("{frame_hash:016x}"),
            "scene_hash": format!("{scene_hash:016x}"),
            "screen_width": emu.context.screen_width,
            "screen_height": emu.context.screen_height,
        }))
    }

    fn convert_trace_events(
        base_tick: usize,
        base_inputs: &[ScenarioInputEvent],
        cp_tick: usize,
        summary_ticks: usize,
        trace_events: &[ReplayEvent],
    ) -> (usize, Vec<ScenarioInputEvent>) {
        let mut combined = base_inputs.to_vec();
        let events_are_relative =
            base_tick > 0 && trace_events.iter().all(|ev| ev.tick <= summary_ticks.max(cp_tick));
        for ev in trace_events {
            if let FuzzAction::Key { key, pressed } = ev.action {
                let effective_tick = if events_are_relative {
                    base_tick.saturating_add(ev.tick.max(1))
                } else {
                    ev.tick.max(base_tick.saturating_add(1))
                };
                combined.push(ScenarioInputEvent {
                    tick: effective_tick,
                    key,
                    action: if pressed {
                        "press".to_string()
                    } else {
                        "release".to_string()
                    },
                    free_key: canonical_key_name(key),
                });
            }
        }
        let max_ev_tick = combined.iter().map(|i| i.tick).max().unwrap_or(base_tick);
        let total_tick = if base_tick > 0 && cp_tick <= summary_ticks {
            base_tick.saturating_add(cp_tick)
        } else {
            cp_tick.max(base_tick)
        }
        .max(max_ev_tick);
        (total_tick, combined)
    }

    fn tool_explore(&mut self, args: &Value) -> Result<Value, String> {
        if self.emu.is_none() {
            return Err("No JAR loaded. Call 'emu_load' before 'emu_explore'.".to_string());
        }

        let budget_u64 = args
            .get("budget_ticks")
            .and_then(Value::as_u64)
            .ok_or_else(|| "Missing required integer parameter 'budget_ticks'".to_string())?;
        if budget_u64 == 0 || budget_u64 > MAX_EXPLORE_TICKS as u64 {
            return Err(format!(
                "Parameter 'budget_ticks' must be in range 1..={MAX_EXPLORE_TICKS} (got {budget_u64})"
            ));
        }
        let budget_ticks = budget_u64 as usize;
        let strategy = ExploreStrategy::from_str_opt(args.get("strategy").and_then(Value::as_str));
        let seed = args.get("seed").and_then(Value::as_u64).unwrap_or(42);

        let base_tick = self.current_tick;
        let base_inputs = self.inputs.clone();
        let base_sentinel = self.sentinel.clone();

        let cfg = ExplorerConfig {
            budget_ticks,
            seed,
            strategy,
            game_id: self.game_id.clone(),
            jar_path: self.jar_path.clone(),
            ..ExplorerConfig::default()
        };

        let summary = {
            let emu = self.emu.as_mut().ok_or("Emulator unavailable")?;
            explore_emulator(emu, &cfg)?
        };

        if let Some(first_anom) = summary.detected_anomalies.first() {
            self.last_anomaly = Some(first_anom.clone());
        }

        let mut registered_slots = Vec::new();
        let mut chosen_best_idx: Option<usize> = None;

        for (idx, cp) in summary.checkpoints.iter().enumerate() {
            if cp.savestate_bytes.is_empty() {
                continue;
            }
            let (cp_total_tick, cp_inputs) = Self::convert_trace_events(
                base_tick,
                &base_inputs,
                cp.tick,
                summary.ticks_executed,
                &cp.trace_events,
            );
            let frame_texts: Vec<FrameTextEntry> = cp
                .visible_texts
                .iter()
                .enumerate()
                .map(|(i, t)| FrameTextEntry {
                    text: t.clone(),
                    x: 0,
                    y: (i as i32) * 12,
                    anchor: 0,
                    target: "Display".to_string(),
                })
                .collect();
            let slot_name = format!("explore_{}", cp.id);
            let slot = SavedMcpSlot {
                bytes: cp.savestate_bytes.clone(),
                current_tick: cp_total_tick,
                inputs: cp_inputs,
                sentinel: base_sentinel.clone(),
                last_anomaly: self.last_anomaly.clone(),
                frame_texts,
                frame_hash: 0,
                scene_hash: cp.scene_hash,
            };
            self.slots.insert(slot_name.clone(), slot);
            registered_slots.push(slot_name);

            if summary.best_checkpoint_id == Some(cp.id)
                || chosen_best_idx.is_none_or(|prev| cp.score > summary.checkpoints[prev].score)
            {
                chosen_best_idx = Some(idx);
            }
        }

        if let Some(best_idx) = chosen_best_idx {
            let best_cp = &summary.checkpoints[best_idx];
            let best_slot_key = format!("explore_{}", best_cp.id);
            if let Some(mut best_slot) = self.slots.get(&best_slot_key).cloned() {
                if let Some(emu) = self.emu.as_mut() {
                    let _ = emu.import_savestate(&best_slot.bytes);
                    best_slot.frame_hash = compute_frame_hash(&emu.context.framebuffer);
                    if let Some(wb) = emu.context.whitebox.as_mut() {
                        wb.staging_frame_texts.clear();
                        wb.last_frame_texts = best_slot.frame_texts.clone();
                    }
                }
                self.current_tick = best_slot.current_tick;
                self.inputs = best_slot.inputs.clone();
                self.slots.insert(best_slot_key, best_slot.clone());
                self.slots.insert("explore_best".to_string(), best_slot);
                registered_slots.push("explore_best".to_string());
            }
        } else {
            self.current_tick = base_tick.saturating_add(summary.ticks_executed);
        }

        let mut available_slots: Vec<String> = self.slots.keys().cloned().collect();
        available_slots.sort();

        Ok(json!({
            "summary": summary,
            "registered_slots": registered_slots,
            "available_slots": available_slots,
            "active_tick": self.current_tick,
            "recorded_inputs": self.inputs.len(),
        }))
    }

    fn build_snapshot_ticks(total_ticks: usize, inputs: &[ScenarioInputEvent]) -> Vec<usize> {
        let mut ticks = Vec::new();
        if total_ticks == 0 {
            return vec![1];
        }
        ticks.push(1);
        if total_ticks >= 30 {
            ticks.push(30);
        }
        if total_ticks >= 2 {
            ticks.push((total_ticks / 2).max(1));
        }
        if let Some(last_in) = inputs.iter().map(|e| e.tick).max() {
            if (1..=total_ticks).contains(&last_in) {
                ticks.push(last_in);
                if last_in < total_ticks {
                    let mid_post = last_in + (total_ticks - last_in) / 2;
                    if (1..=total_ticks).contains(&mid_post) {
                        ticks.push(mid_post);
                    }
                }
            }
        }
        ticks.push(total_ticks);
        ticks.sort_unstable();
        ticks.dedup();
        ticks
    }

    fn tool_export_replay(&self, args: &Value) -> Result<Value, String> {
        let emu = self.emu.as_ref().ok_or_else(|| {
            "No JAR loaded. Call 'emu_load' before 'emu_export_replay'.".to_string()
        })?;

        let output_path_str = args
            .get("output_path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Missing required non-empty string parameter 'output_path'".to_string())?;

        let scenario_type = args
            .get("scenario_type")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("GAMEPLAY")
            .to_string();

        let description = args
            .get("description")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                format!(
                    "Deterministic G-07 MCP session replay for '{}' ({} ticks, {} input events)",
                    self.game_id,
                    self.current_tick.max(1),
                    self.inputs.len()
                )
            });

        let max_input_tick = self.inputs.iter().map(|e| e.tick).max().unwrap_or(0);
        let total_ticks = self.current_tick.max(max_input_tick).max(1);
        let snapshot_ticks = Self::build_snapshot_ticks(total_ticks, &self.inputs);

        let scenario = DifferentialScenario {
            schema_version: "1.0".to_string(),
            game_id: self.game_id.clone(),
            jar_file: self.jar_path.clone(),
            jar_sha256: Some(self.jar_sha256.clone()),
            resolution: ScenarioResolution {
                width: emu.context.screen_width,
                height: emu.context.screen_height,
            },
            scenario_type: scenario_type.clone(),
            description,
            total_ticks,
            tick_step_ms: TICK_STEP_MS,
            inputs: self.inputs.clone(),
            snapshot_ticks: snapshot_ticks.clone(),
            expected_behavior: Some(
                "Deterministic visual evolution and causal input progression without uncaught guest exceptions"
                    .to_string(),
            ),
            expected_checkpoints: Vec::new(),
        };

        let out_path = Path::new(output_path_str);
        if let Some(parent) = out_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!(
                        "Failed to create parent directory '{}': {e}",
                        parent.display()
                    )
                })?;
            }
        }

        let serialized = serde_json::to_string_pretty(&scenario)
            .map_err(|e| format!("Failed to serialize DifferentialScenario: {e}"))?;
        fs::write(out_path, serialized)
            .map_err(|e| format!("Failed to write replay file '{}': {e}", out_path.display()))?;

        Ok(json!({
            "output_path": output_path_str,
            "schema_version": scenario.schema_version,
            "game_id": scenario.game_id,
            "jar_file": scenario.jar_file,
            "jar_sha256": self.jar_sha256,
            "scenario_type": scenario_type,
            "total_ticks": total_ticks,
            "input_events_count": scenario.inputs.len(),
            "snapshot_ticks": snapshot_ticks,
        }))
    }
}
