//! Shared CLI utilities: FIPS 180-4 SHA-256 hashing, unified J2ME key-code parsing,
//! and portable ROM / market / web directory resolution.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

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
    let mut padded = Vec::with_capacity(data.len().saturating_add(72));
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
            *word = u32::from_be_bytes([
                chunk[off],
                chunk[off + 1],
                chunk[off + 2],
                chunk[off + 3],
            ]);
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
        let _ = write!(&mut hex, "{word:08x}");
    }
    hex
}

/// Canonical display name for standard MIDP / Nokia J2ME key codes.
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

/// Parses a key name (e.g. `"FIRE"`, `"SOFT1"`, `"KEY_NUM5"`, `"5"`, `"*"`, `"-6"`)
/// into `(key_code, canonical_label)`.
pub fn parse_key_with_name(raw: &str) -> Result<(i32, String), String> {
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
        "FIRE" | "OK" | "ENTER" | "SELECT" | "SPACE" | "SOFT3" | "SOFTKEY3" => Some((-5, "FIRE")),
        "SOFT1" | "SOFT_1" | "LSK" | "LEFT_SOFT" | "SOFTLEFT" | "SOFTKEY1" => Some((-6, "SOFT1")),
        "SOFT2" | "SOFT_2" | "RSK" | "RIGHT_SOFT" | "SOFTRIGHT" | "SOFTKEY2" => {
            Some((-7, "SOFT2"))
        }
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

/// Parses a key name or raw numeric J2ME key code into an `Option<i32>`.
pub fn parse_key_code(raw: &str) -> Option<i32> {
    parse_key_with_name(raw).ok().map(|(code, _)| code)
}

/// Resolves the sibling `j2me_market` directory via `J2ME_MARKET_DIR` with portable fallbacks.
pub fn default_market_dir() -> PathBuf {
    if let Ok(val) = std::env::var("J2ME_MARKET_DIR") {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    for candidate in ["../j2me_market", "./j2me_market"] {
        let p = PathBuf::from(candidate);
        if p.is_dir() {
            return p;
        }
    }
    PathBuf::from("../j2me_market")
}

/// Resolves the root ROMs directory via `J2ME_ROMS_DIR` with sibling `../j2me_market/roms` fallback.
pub fn default_roms_root() -> PathBuf {
    if let Ok(val) = std::env::var("J2ME_ROMS_DIR") {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let sibling = default_market_dir().join("roms");
    if sibling.is_dir() {
        return sibling;
    }
    let local = PathBuf::from("roms");
    if local.is_dir() {
        return local;
    }
    sibling
}

/// Resolves the default ROM games directory (`<roms_root>/Games` or `J2ME_ROMS_DIR` directly).
pub fn default_games_dir() -> PathBuf {
    if let Ok(val) = std::env::var("J2ME_ROMS_DIR") {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            let games = p.join("Games");
            if games.is_dir() {
                return games;
            }
            return p;
        }
    }
    default_roms_root().join("Games")
}

/// Resolves a manifest `jar_path` that may be repo-relative (`web/...`) or ROM-root-relative (`Games/...`).
pub fn resolve_manifest_jar_path(raw: &str) -> PathBuf {
    let direct = Path::new(raw);
    if direct.is_absolute() || direct.is_file() {
        return direct.to_path_buf();
    }
    let under_roms = default_roms_root().join(raw);
    if under_roms.is_file() {
        return under_roms;
    }
    let under_games = default_games_dir().join(raw);
    if under_games.is_file() {
        return under_games;
    }
    direct.to_path_buf()
}

/// Resolves a named sample ROM checking `web/<name>`, `<roms_root>/raw/<name>`, `<games_dir>/<name>`.
pub fn resolve_sample_jar(name: &str) -> PathBuf {
    let web_candidate = PathBuf::from("web").join(name);
    if web_candidate.is_file() {
        return web_candidate;
    }
    let raw_candidate = default_roms_root().join("raw").join(name);
    if raw_candidate.is_file() {
        return raw_candidate;
    }
    let games_candidate = default_games_dir().join(name);
    if games_candidate.is_file() {
        return games_candidate;
    }
    web_candidate
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sha256_hex_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn test_parse_key_code_unified() {
        assert_eq!(parse_key_code("FIRE"), Some(-5));
        assert_eq!(parse_key_code("SPACE"), Some(-5));
        assert_eq!(parse_key_code("SOFT_1"), Some(-6));
        assert_eq!(parse_key_code("SOFTLEFT"), Some(-6));
        assert_eq!(parse_key_code("SOFTRIGHT"), Some(-7));
        assert_eq!(parse_key_code("KEY_NUM5"), Some(53));
        assert_eq!(parse_key_code("5"), Some(53));
        assert_eq!(parse_key_code("53"), Some(53));
        assert_eq!(parse_key_code("-5"), Some(-5));
        assert_eq!(parse_key_code("STAR"), Some(42));
        assert_eq!(parse_key_code("#"), Some(35));
        assert_eq!(parse_key_code("not_a_key"), None);
    }
}
