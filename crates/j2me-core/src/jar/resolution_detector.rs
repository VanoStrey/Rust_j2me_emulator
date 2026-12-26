//! Resolution Detector for J2ME MIDlets.
//!
//! Provides resolution-agnostic auto-detection prioritizing:
//! 1. Application Manifest / JAD attributes
//! 2. JAR / JAD filename conventions and patterns
//! 3. Embedded graphic assets inspection (PNG IHDR headers of splash/title/bg)
//! 4. Safe fallback default (240x320 QVGA)

use super::jad::Jad;
use super::jar_loader::JarArchive;
use super::manifest::Manifest;

/// Known standard J2ME display resolutions (portrait and landscape).
pub const STANDARD_RESOLUTIONS: &[(u32, u32)] = &[
    (128, 128), // Nokia Series 40 v1
    (128, 160), // Nokia Series 40 v2 / Motorola
    (176, 208), // Nokia Series 60 v1/v2 / N-Gage
    (208, 176), // Landscape S60 v1/v2
    (176, 220), // Sony Ericsson K700/K750, Motorola E398
    (220, 176), // Landscape SE K700/K750
    (208, 208), // Nokia 6230 / Series 40 square
    (240, 320), // Standard QVGA (Nokia N73/N95, SE K800i)
    (320, 240), // Landscape QVGA (Nokia E61/E71)
    (240, 400), // WQVGA touch (Samsung Star / LG Cookie)
    (400, 240), // Landscape WQVGA touch
    (352, 416), // Nokia Series 60 v3 high-res (Nokia N90)
    (360, 640), // Symbian^1 / S60v5 touch (Nokia 5800 / N97)
    (640, 360), // Landscape Symbian^1 / S60v5 touch (Nokia 5800 / N97 / Gameloft HD)
    (480, 800), // High-end WVGA
    (800, 480), // Landscape WVGA
    (176, 144), // Sub-QCIF
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolutionSource {
    Manifest,
    FileName,
    AssetInspection,
    BytecodeInspection,
    FallbackDefault,
}

impl std::fmt::Display for ResolutionSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ResolutionSource::Manifest => write!(f, "MANIFEST"),
            ResolutionSource::FileName => write!(f, "FILENAME"),
            ResolutionSource::AssetInspection => write!(f, "ASSET_INSPECTION"),
            ResolutionSource::BytecodeInspection => write!(f, "BYTECODE_INSPECTION"),
            ResolutionSource::FallbackDefault => write!(f, "FALLBACK_DEFAULT"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DetectedResolution {
    pub width: u32,
    pub height: u32,
    pub source: ResolutionSource,
}

pub struct ResolutionDetector;

impl ResolutionDetector {
    /// Detect screen resolution using the full priority hierarchy.
    pub fn detect(
        manifest: Option<&Manifest>,
        jad: Option<&Jad>,
        file_name: Option<&str>,
        jar: Option<&JarArchive>,
    ) -> DetectedResolution {
        // Priority 1: Manifest / JAD Attributes
        if let Some((w, h)) = Self::detect_from_manifest_or_jad(manifest, jad) {
            return DetectedResolution {
                width: w,
                height: h,
                source: ResolutionSource::Manifest,
            };
        }

        // Priority 2: File Name Heuristics (refined by PNG assets when shorthand width matches)
        if let Some(name) = file_name {
            if let Some((w, h)) = Self::detect_from_file_name(name) {
                if let Some(archive) = jar {
                    if let Some((aw, ah)) = Self::detect_from_assets(archive) {
                        if aw == w && ah != h {
                            return DetectedResolution {
                                width: aw,
                                height: ah,
                                source: ResolutionSource::AssetInspection,
                            };
                        }
                    }
                }
                return DetectedResolution {
                    width: w,
                    height: h,
                    source: ResolutionSource::FileName,
                };
            }
        }

        // Priority 3: Inspection of Graphical Resources (PNG IHDR in splash/bg/title)
        if let Some(archive) = jar {
            if let Some((w, h)) = Self::detect_from_assets(archive) {
                return DetectedResolution {
                    width: w,
                    height: h,
                    source: ResolutionSource::AssetInspection,
                };
            }
            // Priority 4: Inspection of hardcoded full-screen bytecode dimensions
            // (e.g., fillRect(0,0,W,H) / setClip(0,0,W,H) / Image.createImage(W,H))
            if let Some((w, h)) = Self::detect_from_bytecode(archive) {
                return DetectedResolution {
                    width: w,
                    height: h,
                    source: ResolutionSource::BytecodeInspection,
                };
            }
        }

        // Priority 5: Fallback Default (240x320 QVGA)
        DetectedResolution {
            width: 240,
            height: 320,
            source: ResolutionSource::FallbackDefault,
        }
    }

    /// Helper to detect directly from raw JAR bytes and optional file/JAD context.
    pub fn detect_from_jar_bytes(
        jar_bytes: &[u8],
        file_name: Option<&str>,
        jad_str: Option<&str>,
    ) -> DetectedResolution {
        let jad = jad_str.map(Jad::parse);
        match JarArchive::parse(jar_bytes) {
            Ok(jar) => Self::detect(
                jar.manifest.as_ref(),
                jad.as_ref(),
                file_name,
                Some(&jar),
            ),
            Err(_) => {
                // If JAR parse fails, still try filename and jad
                Self::detect(None, jad.as_ref(), file_name, None)
            }
        }
    }

    fn detect_from_props<'a>(get: impl Fn(&str) -> Option<&'a str>) -> Option<(u32, u32)> {
        // Properties with combined WxH or W,H
        const COMBINED_KEYS: &[&str] = &[
            "Nokia-MIDlet-Original-Display-Size",
            "Nokia-MIDlet-Target-Display-Size",
            "SEMC-Screen-Size",
            "SEMC-MIDlet-Original-Display-Size",
            "SEMC-MIDlet-Target-Display-Size",
            "MIDlet-Screen-Size",
            "MIDlet-ScreenSize",
            "SE-MIDlet-Original-Display-Size",
            "SE-MIDlet-Target-Display-Size",
            "Resolution",
            "Screen-Size",
            "ScreenSize",
            "MIDlet-Display-Size",
            "MIDlet-Resolution",
        ];

        for &key in COMBINED_KEYS {
            if let Some(val) = get(key) {
                if let Some((w, h)) = Self::parse_dimension_str(val) {
                    return Some((w, h));
                }
            }
        }

        // Check separate Width & Height keys
        const WIDTH_KEYS: &[&str] = &[
            "MIDlet-Screen-Width",
            "MIDlet-Target-Width",
            "Nokia-MIDlet-Original-Display-Width",
            "Display-Width",
        ];
        const HEIGHT_KEYS: &[&str] = &[
            "MIDlet-Screen-Height",
            "MIDlet-Target-Height",
            "Nokia-MIDlet-Original-Display-Height",
            "Display-Height",
        ];

        for &w_key in WIDTH_KEYS {
            if let Some(w_str) = get(w_key) {
                if let Ok(w) = w_str.trim().parse::<u32>() {
                    for &h_key in HEIGHT_KEYS {
                        if let Some(h_str) = get(h_key) {
                            if let Ok(h) = h_str.trim().parse::<u32>() {
                                if (32..=1920).contains(&w) && (32..=1920).contains(&h) {
                                    return Some((w, h));
                                }
                            }
                        }
                    }
                }
            }
        }

        None
    }

    /// Priority 1: Check ALL JAD properties before falling back to Manifest properties.
    pub fn detect_from_manifest_or_jad(
        manifest: Option<&Manifest>,
        jad: Option<&Jad>,
    ) -> Option<(u32, u32)> {
        if let Some(j) = jad {
            if let Some(dims) = Self::detect_from_props(|k| j.get(k)) {
                return Some(dims);
            }
        }
        if let Some(m) = manifest {
            if let Some(dims) = Self::detect_from_props(|k| m.get(k)) {
                return Some(dims);
            }
        }
        None
    }

    /// Priority 2: Extract resolution from file name.
    pub fn detect_from_file_name(file_name: &str) -> Option<(u32, u32)> {
        let base_name = std::path::Path::new(file_name)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(file_name);

        // Strip known extensions
        let clean_name = base_name
            .trim_end_matches(".jar")
            .trim_end_matches(".jad")
            .trim_end_matches(".JAR")
            .trim_end_matches(".JAD");

        // 1. Search for 2D patterns: WxH (e.g. 240x320, 176_208, 176-220, 320*240, 240×320)
        if let Some((w, h)) = Self::find_2d_resolution_in_string(clean_name) {
            return Some((w, h));
        }

        // 2. Search for common single-dimension shorthand suffixes:
        // e.g. "Game-208", "Game_208", "Game-128", "Game_128", "Game-160", "Game-176", "Game-220", "Game-240"
        Self::find_shorthand_suffix(clean_name)
    }

    /// Search for WxH patterns inside an arbitrary string.
    fn find_2d_resolution_in_string(s: &str) -> Option<(u32, u32)> {
        let chars: Vec<char> = s.chars().collect();
        let len = chars.len();
        let mut i = 0;

        while i < len {
            // Find start of a number (width)
            if chars[i].is_ascii_digit() {
                let start_w = i;
                while i < len && chars[i].is_ascii_digit() {
                    i += 1;
                }
                let end_w = i;
                let w_digits = end_w - start_w;

                // Typical width is 3 or 4 digits (e.g. 128, 176, 240, 320, 480, 800)
                if (3..=4).contains(&w_digits) {
                    let preceded_by_alpha = start_w > 0 && chars[start_w - 1].is_ascii_alphabetic();
                    let w = chars[start_w..end_w]
                        .iter()
                        .fold(0u32, |acc, &c| acc * 10 + (c as u32 - b'0' as u32));
                    // Check separator: 'x', 'X', '×', '*', '_', '-'
                    if i < len {
                        let sep = chars[i];
                        let is_explicit_mul =
                            sep == 'x' || sep == 'X' || sep == '×' || sep == '*';
                        let is_sep = is_explicit_mul || sep == '_' || sep == '-';
                        // Do not glue model numbers like "i900-400" or "W900-240" into WxH
                        if is_sep && !(sep == '-' && preceded_by_alpha) {
                            i += 1; // skip separator
                            let start_h = i;
                            while i < len && chars[i].is_ascii_digit() {
                                i += 1;
                            }
                            let end_h = i;
                            let h_digits = end_h - start_h;
                            let valid_h_digits = if is_explicit_mul {
                                (2..=4).contains(&h_digits)
                            } else {
                                (3..=4).contains(&h_digits)
                            };
                            if valid_h_digits {
                                let h = chars[start_h..end_h]
                                    .iter()
                                    .fold(0u32, |acc, &c| acc * 10 + (c as u32 - b'0' as u32));
                                let valid_dims = if sep == '-' {
                                    STANDARD_RESOLUTIONS
                                        .iter()
                                        .any(|&(sw, sh)| sw == w && sh == h)
                                } else {
                                    Self::is_plausible_resolution(w, h)
                                };
                                if valid_dims {
                                    return Some((w, h));
                                }
                            }
                            // Roll back to `start_h` so a failed pair like `2005_240` in
                            // `FIFA_2005_240x320.jar` does not consume `240` before `240x320`.
                            i = start_h;
                        }
                    }
                }
            } else {
                i += 1;
            }
        }

        None
    }

    /// Detect common single-dimension shorthand markers in filenames.
    fn find_shorthand_suffix(s: &str) -> Option<(u32, u32)> {
        let lower = s.to_lowercase();

        // Shorthand rules ordered by specificity
        let shorthand_rules: &[(&[&str], u32, u32)] = &[
            (&["e6-00", "e6_00", "e600"], 640, 480), // Nokia E6-00 QWERTY Landscape VGA
            (&["-208", "_208", " 208"], 176, 208),   // Nokia Series 60 v1/v2
            (&["-128", "_128", " 128", "7210"], 128, 128),   // Nokia Series 40 v1 (incl. 7210)
            (&["-160", "_160", " 160"], 128, 160),   // Nokia Series 40 v2
            (&["-220", "_220", " 220"], 176, 220),   // Sony Ericsson / Motorola
            (&["-176", "_176", " 176"], 176, 220),   // Mid-range default
            (&["-320", "_320", " 320"], 240, 320),   // QVGA Portrait
            (&["-240", "_240", " 240"], 240, 320),   // QVGA
            (&["-352", "_352", " 352"], 352, 416),   // Nokia S60v3 high-res
            (&["-400", "_400", " 400", "i900"], 240, 400), // WQVGA (Samsung SGH-i900 / Star)
            (&["-416", "_416", " 416"], 352, 416),   // High-res Nokia
            (&["-480", "_480", " 480"], 480, 800),   // WVGA
            (&["-640", "_640", " 640"], 360, 640),   // Symbian Touch
            (&["-800", "_800", " 800"], 480, 800),   // WVGA
            (&["s40v2"], 128, 160),                  // Nokia S40v2
        ];

        for (markers, w, h) in shorthand_rules {
            for marker in *markers {
                if let Some(pos) = lower.find(marker) {
                    // Check boundary: end of string or non-digit follows
                    let end_pos = pos + marker.len();
                    let boundary = end_pos == lower.len()
                        || !lower.as_bytes()[end_pos].is_ascii_digit();
                    if boundary {
                        return Some((*w, *h));
                    }
                }
            }
        }

        None
    }

    /// Priority 3: Scan archive for PNG headers in splash / background / menu / title images.
    pub fn detect_from_assets(jar: &JarArchive) -> Option<(u32, u32)> {
        // Collect PNG dimensions, prioritizing background/splash images
        let mut prioritized_dims: Vec<(u32, u32)> = Vec::new();
        let mut general_dims: Vec<(u32, u32)> = Vec::new();
        let mut max_raw_w = 0u32;
        let mut max_raw_h = 0u32;
        let mut png_count = 0u32;
        let has_m3g = jar
            .entries
            .keys()
            .any(|k| k.to_ascii_lowercase().ends_with(".m3g"));

        for (name, data) in &jar.entries {
            let l_name = name.to_lowercase();
            let base_name = l_name.rsplit('/').next().unwrap_or(&l_name);
            let is_mbp = base_name.ends_with(".mbp");
            if !is_mbp && !base_name.ends_with(".png") && base_name.contains('.') {
                continue;
            }
            let is_priority_name = l_name.contains("splash")
                || l_name.contains("bg")
                || l_name.contains("title")
                || l_name.contains("menu")
                || l_name.contains("intro")
                || l_name.contains("background")
                || l_name.contains("screen")
                || l_name.contains("main")
                || l_name.contains("karma");

            // Inspect PNG IHDR or Karma .mbp little-endian header
            let dims = if is_mbp {
                Self::extract_mbp_dimensions(data)
            } else {
                Self::extract_png_ihdr_dimensions(data)
            };
            if let Some((w, h)) = dims {
                if !is_mbp && base_name.ends_with(".png") && w <= 800 && h <= 800 {
                    png_count += 1;
                    max_raw_w = max_raw_w.max(w);
                    max_raw_h = max_raw_h.max(h);
                }
                if Self::is_plausible_resolution(w, h) {
                    if is_priority_name {
                        prioritized_dims.push((w, h));
                    } else {
                        general_dims.push((w, h));
                    }
                }
            }
        }

        // In 3D/M3G or multi-asset games, 128x128 is very commonly a square texture
        // (e.g. street_128X128.png / fen.png). Avoid misclassifying as 128x128 when
        // wider UI images or M3G models with wider assets exist.
        let ignore_128_texture = (has_m3g && max_raw_w > 128) || max_raw_w >= 176;

        let best_standard_match = |dims: &[(u32, u32)]| -> Option<(u32, u32)> {
            let mut best: Option<(u32, u32)> = None;
            let mut best_area: u64 = 0;
            for &(sw, sh) in STANDARD_RESOLUTIONS {
                if sw == 128 && sh == 128 && ignore_128_texture {
                    continue;
                }
                if dims.iter().any(|&(w, h)| w == sw && h == sh) {
                    let area = (sw as u64) * (sh as u64);
                    if area > best_area {
                        best_area = area;
                        best = Some((sw, sh));
                    }
                }
            }
            best
        };

        // 1. Check exact match in prioritized images with standard resolutions (largest area wins)
        if let Some(res) = best_standard_match(&prioritized_dims) {
            return Some(res);
        }

        // 2. Check exact match in general images with standard resolutions (largest area wins)
        if let Some(res) = best_standard_match(&general_dims) {
            return Some(res);
        }

        // 3. Compact MIDP-1.0 / S40 128x128 asset envelope with no wider dimensions in bytecode
        if png_count >= 10 && (88..=128).contains(&max_raw_w) && max_raw_h <= 128 {
            let mut has_larger_dim_const = false;
            for (name, bytes) in &jar.entries {
                if !name.ends_with(".class") || bytes.len() < 4 {
                    continue;
                }
                for i in 0..=bytes.len() - 3 {
                    if bytes[i] == 0x11 {
                        let v = u16::from_be_bytes([bytes[i + 1], bytes[i + 2]]) as u32;
                        if matches!(v, 160 | 176 | 208 | 220 | 240 | 320 | 352 | 416) {
                            has_larger_dim_const = true;
                            break;
                        }
                    }
                }
                if has_larger_dim_const {
                    break;
                }
            }
            if !has_larger_dim_const {
                return Some((128, 128));
            }
        }

        None
    }

    /// Priority 4: Inspect `.class` bytecode for dominant hardcoded full-screen
    /// standard resolution calls (`fillRect(0, 0, W, H)`, `setClip(0, 0, W, H)`,
    /// `Image.createImage(W, H)`). Used when manifest, filename, and loose PNGs
    /// do not declare a resolution (common in packed-asset MIDP 1.0/2.0 games).
    pub fn detect_from_bytecode(jar: &JarArchive) -> Option<(u32, u32)> {
        let mut scores = [0u32; STANDARD_RESOLUTIONS.len()];

        for (name, bytes) in &jar.entries {
            if !name.ends_with(".class") || bytes.len() < 8 {
                continue;
            }
            let n = bytes.len();

            // Pattern A: iconst_0 (0x03), iconst_0 (0x03), sipush W (0x11 hi lo),
            // sipush H (0x11 hi lo), invokevirtual (0xB6) -> fillRect/setClip(0,0,W,H)
            if n >= 9 {
                for i in 0..=n - 9 {
                    if bytes[i] == 0x03
                        && bytes[i + 1] == 0x03
                        && bytes[i + 2] == 0x11
                        && bytes[i + 5] == 0x11
                        && bytes[i + 8] == 0xB6
                    {
                        let w = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
                        let h = u16::from_be_bytes([bytes[i + 6], bytes[i + 7]]) as u32;
                        if let Some(idx) = STANDARD_RESOLUTIONS
                            .iter()
                            .position(|&(sw, sh)| sw == w && sh == h)
                        {
                            scores[idx] = scores[idx].saturating_add(3);
                        }
                    }
                }
            }

            // Pattern B: sipush W (0x11 hi lo), sipush H (0x11 hi lo), invokestatic (0xB8)
            // -> Image.createImage(W, H)
            for i in 0..=n - 7 {
                if bytes[i] == 0x11 && bytes[i + 3] == 0x11 && bytes[i + 6] == 0xB8 {
                    let w = u16::from_be_bytes([bytes[i + 1], bytes[i + 2]]) as u32;
                    let h = u16::from_be_bytes([bytes[i + 4], bytes[i + 5]]) as u32;
                    if let Some(idx) = STANDARD_RESOLUTIONS
                        .iter()
                        .position(|&(sw, sh)| sw == w && sh == h)
                    {
                        scores[idx] = scores[idx].saturating_add(2);
                    }
                }
            }
        }

        let mut best_idx = 0usize;
        let mut best_score = 0u32;
        let mut second_score = 0u32;
        for (idx, &score) in scores.iter().enumerate() {
            if score > best_score {
                second_score = best_score;
                best_score = score;
                best_idx = idx;
            } else if score > second_score {
                second_score = score;
            }
        }

        // Require a clear dominant hardcoded resolution (multi-res games stay at default 240x320)
        if best_score >= 3 && best_score >= second_score.saturating_mul(2) {
            return Some(STANDARD_RESOLUTIONS[best_idx]);
        }

        // Tie-breaker: if bytecode ties at `best_score >= 3`, check if priority PNG assets (bg/splash/title/menu)
        // cap width at <= 128 and match one of the tied standard resolutions (e.g. Zapper 128x53 bg.png).
        if best_score >= 3 {
            let mut max_png_w = 0u32;
            let mut has_128_priority_png = false;
            for (name, data) in &jar.entries {
                if let Some((pw, ph)) = Self::extract_png_ihdr_dimensions(data) {
                    if Self::is_plausible_resolution(pw, ph) || pw == 128 {
                        max_png_w = max_png_w.max(pw);
                        let l_name = name.to_lowercase();
                        if pw == 128
                            && (l_name.contains("bg")
                                || l_name.contains("splash")
                                || l_name.contains("title")
                                || l_name.contains("menu"))
                        {
                            has_128_priority_png = true;
                        }
                    }
                }
            }
            if has_128_priority_png && max_png_w <= 128 && scores[0] == best_score {
                return Some(STANDARD_RESOLUTIONS[0]); // (128, 128)
            }
        }

        // Pattern C: Dominant `if_icmp*` / `sipush` dimension checks (e.g. `if (w == 176)` + `if (h == 208)`)
        let mut cmp_128 = 0u32;
        let mut all_128 = 0u32;
        let mut cmp_160 = 0u32;
        let mut all_160 = 0u32;
        let mut cmp_176 = 0u32;
        let mut all_176 = 0u32;
        let mut cmp_208 = 0u32;
        let mut all_208 = 0u32;
        let mut cmp_240 = 0u32;
        let mut all_240 = 0u32;
        let mut all_320 = 0u32;
        for (name, bytes) in &jar.entries {
            if !name.ends_with(".class") || bytes.len() < 4 {
                continue;
            }
            for i in 0..=bytes.len() - 3 {
                if bytes[i] == 0x11 {
                    let v = u16::from_be_bytes([bytes[i + 1], bytes[i + 2]]) as u32;
                    let is_cmp = i + 3 < bytes.len() && (0x9F..=0xA4).contains(&bytes[i + 3]);
                    match v {
                        128 => {
                            all_128 += 1;
                            if is_cmp {
                                cmp_128 += 1;
                            }
                        }
                        160 => {
                            all_160 += 1;
                            if is_cmp {
                                cmp_160 += 1;
                            }
                        }
                        176 => {
                            all_176 += 1;
                            if is_cmp {
                                cmp_176 += 1;
                            }
                        }
                        208 => {
                            all_208 += 1;
                            if is_cmp {
                                cmp_208 += 1;
                            }
                        }
                        240 => {
                            all_240 += 1;
                            if is_cmp {
                                cmp_240 += 1;
                            }
                        }
                        320 => {
                            all_320 += 1;
                        }
                        _ => {}
                    }
                }
            }
        }
        // Clear 176x208 layout dominance over 240x320
        if ((cmp_176 >= 3 && all_208 >= 2) || (all_176 >= 2 && all_208 >= 1))
            && all_240 == 0
            && all_320 == 0
        {
            return Some((176, 208));
        }
        if cmp_176 >= 10 && cmp_208 >= 2 && cmp_176 >= cmp_240.saturating_mul(4) && all_320 <= 2 {
            return Some((176, 208));
        }
        if all_176 >= 4 && all_208 >= 10 && all_320 == 0 {
            return Some((176, 208));
        }
        if cmp_128 >= 2 && all_128 >= 10 && all_240 == 0 && all_320 == 0 && all_208 == 0 {
            return Some(if cmp_160 >= 1 || all_160 >= 2 {
                (128, 160)
            } else {
                (128, 128)
            });
        }

        None
    }

    /// Parse dimension string like "240x320", "240,320", "240*320", "240×320".
    fn parse_dimension_str(s: &str) -> Option<(u32, u32)> {
        let clean = s.trim();
        let parts: Vec<&str> = if clean.contains('x') || clean.contains('X') {
            clean.split(['x', 'X']).collect()
        } else if clean.contains('×') {
            clean.split('×').collect()
        } else if clean.contains(',') {
            clean.split(',').collect()
        } else if clean.contains('*') {
            clean.split('*').collect()
        } else {
            return None;
        };

        if parts.len() >= 2 {
            let w = parts[0].trim().parse::<u32>().ok()?;
            let h = parts[1].trim().parse::<u32>().ok()?;
            if (32..=1920).contains(&w) && (32..=1920).contains(&h) {
                return Some((w, h));
            }
        }
        None
    }

    /// Extract width and height from Karma Studios `.mbp` bitmap header (LE u16 width, height).
    fn extract_mbp_dimensions(data: &[u8]) -> Option<(u32, u32)> {
        if data.len() < 8 {
            return None;
        }
        let w = u16::from_le_bytes([data[0], data[1]]) as u32;
        let h = u16::from_le_bytes([data[2], data[3]]) as u32;
        if w == 0 || h == 0 {
            return None;
        }
        Some((w, h))
    }

    /// Extract width and height from PNG IHDR chunk without fully decoding image.
    fn extract_png_ihdr_dimensions(data: &[u8]) -> Option<(u32, u32)> {
        let mut idx = 0;
        while idx + 24 <= data.len() {
            if &data[idx..idx + 8] == b"\x89PNG\r\n\x1a\n" && &data[idx + 12..idx + 16] == b"IHDR" {
                let w = u32::from_be_bytes([
                    data[idx + 16],
                    data[idx + 17],
                    data[idx + 18],
                    data[idx + 19],
                ]);
                let h = u32::from_be_bytes([
                    data[idx + 20],
                    data[idx + 21],
                    data[idx + 22],
                    data[idx + 23],
                ]);
                return Some((w, h));
            }
            idx += 1;
        }
        None
    }

    fn is_plausible_resolution(w: u32, h: u32) -> bool {
        // Direct standard check
        if STANDARD_RESOLUTIONS.iter().any(|&(sw, sh)| sw == w && sh == h) {
            return true;
        }

        // Acceptable J2ME mobile screen bounds: min 64px, max 1920px
        if !(64..=1920).contains(&w) || !(64..=1920).contains(&h) {
            return false;
        }

        // Check reasonable aspect ratio between 1:3 and 3:1
        let ratio = w as f64 / h as f64;
        (0.33..=3.0).contains(&ratio)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_manifest_nokia_original_display_size() {
        let m = Manifest::parse("Nokia-MIDlet-Original-Display-Size: 240,320\r\n");
        let res = ResolutionDetector::detect(Some(&m), None, None, None);
        assert_eq!(res.width, 240);
        assert_eq!(res.height, 320);
        assert_eq!(res.source, ResolutionSource::Manifest);
    }

    #[test]
    fn test_manifest_semc_screen_size() {
        let m = Manifest::parse("SEMC-Screen-Size: 640,360\r\n");
        let res = ResolutionDetector::detect(Some(&m), None, None, None);
        assert_eq!(res.width, 640);
        assert_eq!(res.height, 360);
        assert_eq!(res.source, ResolutionSource::Manifest);
    }

    #[test]
    fn test_manifest_resolution_key() {
        let m = Manifest::parse("Resolution: 176x220\r\n");
        let res = ResolutionDetector::detect(Some(&m), None, None, None);
        assert_eq!(res.width, 176);
        assert_eq!(res.height, 220);
        assert_eq!(res.source, ResolutionSource::Manifest);
    }

    #[test]
    fn test_manifest_separate_width_and_height() {
        let m = Manifest::parse("MIDlet-Screen-Width: 128\r\nMIDlet-Screen-Height: 160\r\n");
        let res = ResolutionDetector::detect(Some(&m), None, None, None);
        assert_eq!(res.width, 128);
        assert_eq!(res.height, 160);
        assert_eq!(res.source, ResolutionSource::Manifest);
    }

    #[test]
    fn test_jad_overrides_manifest() {
        let m = Manifest::parse("Resolution: 128x128\r\n");
        let j = Jad::parse("Nokia-MIDlet-Original-Display-Size: 240,320\r\n");
        let res = ResolutionDetector::detect(Some(&m), Some(&j), None, None);
        assert_eq!(res.width, 240);
        assert_eq!(res.height, 320);
        assert_eq!(res.source, ResolutionSource::Manifest);
    }

    #[test]
    fn test_filename_exact_2d_formats() {
        let test_cases = [
            ("RoboBombo128x128.jar", 128, 128),
            ("SaveTheSheriff_176x208.jar", 176, 208),
            ("WALL-E-176x220.jar", 176, 220),
            ("Sonic-240x320-mod.jar", 240, 320),
            ("DoomIIRPG-320x240.jar", 320, 240),
            ("CrazyPenguinParty-5-320x240.jar", 320, 240),
            ("ActionGame_352x416.jar", 352, 416),
            ("TouchRPG-360x640.jar", 360, 640),
            ("Game_480x800.jar", 480, 800),
            ("Game_208x208.jar", 208, 208),
            ("Special_176-220_SE.jar", 176, 220),
        ];

        for (filename, exp_w, exp_h) in test_cases {
            let res = ResolutionDetector::detect(None, None, Some(filename), None);
            assert_eq!(
                (res.width, res.height),
                (exp_w, exp_h),
                "Failed on filename: {}",
                filename
            );
            assert_eq!(res.source, ResolutionSource::FileName);
        }
    }

    #[test]
    fn test_filename_shorthand_suffixes() {
        let test_cases = [
            ("BoulderDash-128.jar", 128, 128),
            ("MotoGP-208.jar", 176, 208),
            ("Castlevania_160.jar", 128, 160),
            ("PrinceOfPersia_220.jar", 176, 220),
            ("Racing_320.jar", 240, 320),
            ("MiniOWars-E6-00-640.jar", 640, 480),
            ("TempleRush-SGH-i900-400.jar", 240, 400),
            ("MonsterLand-IT-128x96.jar", 128, 96),
            ("snakesio2-352.jar", 352, 416),
            ("QBlox_s40v2.jar", 128, 160),
        ];

        for (filename, exp_w, exp_h) in test_cases {
            let res = ResolutionDetector::detect(None, None, Some(filename), None);
            assert_eq!(
                (res.width, res.height),
                (exp_w, exp_h),
                "Failed on shorthand: {}",
                filename
            );
            assert_eq!(res.source, ResolutionSource::FileName);
        }
    }

    #[test]
    fn test_fallback_default_qvga() {
        let res = ResolutionDetector::detect(None, None, Some("UnknownGame.jar"), None);
        assert_eq!(res.width, 240);
        assert_eq!(res.height, 320);
        assert_eq!(res.source, ResolutionSource::FallbackDefault);
    }

    #[test]
    fn test_bytecode_inspection_detects_hardcoded_s60_resolution() {
        let mut entries = std::collections::HashMap::new();
        // fillRect(0, 0, 176, 208) => 03 03 11 00 B0 11 00 D0 B6
        entries.insert(
            "a.class".to_string(),
            vec![0x00, 0x03, 0x03, 0x11, 0x00, 0xB0, 0x11, 0x00, 0xD0, 0xB6, 0x00],
        );
        let jar = JarArchive {
            entries,
            manifest: None,
        };
        let res = ResolutionDetector::detect(None, None, Some("PangCapcom.jar"), Some(&jar));
        assert_eq!((res.width, res.height), (176, 208));
        assert_eq!(res.source, ResolutionSource::BytecodeInspection);
    }

    #[test]
    fn test_bytecode_inspection_ignores_ambiguous_multires() {
        let mut entries = std::collections::HashMap::new();
        // Both 176x208 and 240x320 appear once each -> ambiguous multi-res -> fallback 240x320
        entries.insert(
            "Multi.class".to_string(),
            vec![
                0x03, 0x03, 0x11, 0x00, 0xB0, 0x11, 0x00, 0xD0, 0xB6,
                0x03, 0x03, 0x11, 0x00, 0xF0, 0x11, 0x01, 0x40, 0xB6,
            ],
        );
        let jar = JarArchive {
            entries,
            manifest: None,
        };
        let res = ResolutionDetector::detect(None, None, Some("MultiRes.jar"), Some(&jar));
        assert_eq!((res.width, res.height), (240, 320));
        assert_eq!(res.source, ResolutionSource::FallbackDefault);
    }

    #[test]
    fn test_filename_year_prefix_rollback_detects_resolution() {
        let res = ResolutionDetector::detect(None, None, Some("FIFA_2005_240x320.jar"), None);
        assert_eq!((res.width, res.height), (240, 320));
        assert_eq!(res.source, ResolutionSource::FileName);

        let res2 = ResolutionDetector::detect(None, None, Some("NFS_2006_176_208.jar"), None);
        assert_eq!((res2.width, res2.height), (176, 208));
        assert_eq!(res2.source, ResolutionSource::FileName);
    }

    #[test]
    fn test_asset_detection_prefers_largest_standard_resolution() {
        fn fake_png_ihdr(w: u32, h: u32) -> Vec<u8> {
            let mut bytes = Vec::with_capacity(24);
            bytes.extend_from_slice(b"\x89PNG\r\n\x1a\n");
            bytes.extend_from_slice(&13u32.to_be_bytes());
            bytes.extend_from_slice(b"IHDR");
            bytes.extend_from_slice(&w.to_be_bytes());
            bytes.extend_from_slice(&h.to_be_bytes());
            bytes
        }

        let mut entries = std::collections::HashMap::new();
        entries.insert("sprite_small.png".to_string(), fake_png_ihdr(128, 160));
        entries.insert("level_canvas.png".to_string(), fake_png_ihdr(240, 320));
        let jar = JarArchive {
            entries,
            manifest: None,
        };
        let res = ResolutionDetector::detect(None, None, Some("Game.jar"), Some(&jar));
        assert_eq!((res.width, res.height), (240, 320));
        assert_eq!(res.source, ResolutionSource::AssetInspection);
    }

    #[test]
    fn test_all_jad_keys_take_precedence_over_manifest_keys() {
        let m = Manifest::parse("Nokia-MIDlet-Original-Display-Size: 176,208\r\n");
        let j = Jad::parse("Resolution: 240x320\r\n");
        let res = ResolutionDetector::detect(Some(&m), Some(&j), None, None);
        assert_eq!((res.width, res.height), (240, 320));
        assert_eq!(res.source, ResolutionSource::Manifest);
    }
}
