//! Smart 4-frame screenshot capture worker (`j2me-cli --capture-worker`).
//!
//! Drives a single J2ME JAR with `WhiteBoxMenuDriver` + numeric menu assist (`1`/`5`/`Fire`),
//! auto-crops active J2ME viewport (eliminating giant black margins on 128x128/176x208 games
//! launched in 240x320), accumulates whitebox `drawString` texts across ticks, rejects
//! sound/language prompts, loading bars, white transition flashes & near-duplicates, and
//! exports up to 4 maximally distinct PNG frames (`shot_1.png` .. `shot_4.png`) + `meta.json`.

use crate::fuzzer::anomaly_sentinel::AnomalySentinel;
use crate::fuzzer::menu_driver::WhiteBoxMenuDriver;
use j2me_stdlib::midp::lcdui::image::Image;
use j2me_stdlib::J2meEmulator;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FrameKind {
    SystemPrompt,
    TitleMenu,
    Gameplay,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShotMeta {
    pub file: String,
    pub role: String,
    pub kind: FrameKind,
    pub tick: usize,
    pub score: f32,
    pub fill_ratio: f32,
    pub dominant_ratio: f32,
    pub edge_energy: f32,
    pub unique_colors: usize,
    pub texts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureReport {
    pub status: String,
    pub width: usize,
    pub height: usize,
    pub ticks_executed: usize,
    pub candidates_evaluated: usize,
    pub fb_changes: usize,
    pub wall_ms: u64,
    pub shots: Vec<ShotMeta>,
    pub error: Option<String>,
}

struct CandidateFrame {
    tick: usize,
    kind: FrameKind,
    score: f32,
    fill_ratio: f32,
    dominant_ratio: f32,
    edge_energy: f32,
    unique_colors: usize,
    texts: Vec<String>,
    thumb: [u8; 192], // 8x8 RGB
    w: usize,
    h: usize,
    fb: Vec<u32>,
}

fn classify_texts(texts: &[String], tick: usize, fb_changes: usize) -> FrameKind {
    let joined = texts
        .iter()
        .map(|s| s.to_lowercase())
        .collect::<Vec<_>>()
        .join(" | ");

    let prompt_words = [
        "sound",
        "audio",
        "music",
        "sfx",
        "sonido",
        "suono",
        "som",
        "ton?",
        "vibrate",
        "vibration",
        "звук",
        "музык",
        "вибр",
        "language",
        "select lang",
        "язык",
        "english",
        "deutsch",
        "français",
        "francais",
        "español",
        "espanol",
        "italiano",
        "portugu",
        "loading",
        "cargando",
        "chargement",
        "laden",
        "загрузк",
        "please wait",
        "подождит",
        "enable ",
        "do you want",
        "activate sound",
        "with sound",
        "без звука",
        "со звуком",
        "toca la pantalla",
        "tap to ",
        "press ok",
    ];
    let title_words = [
        "new game",
        "start",
        "play",
        "continue",
        "options",
        "settings",
        "high score",
        "highscore",
        "credits",
        "instructions",
        "controls",
        "press any",
        "press fire",
        "press 5",
        "новая игра",
        "играть",
        "начать",
        "продолжить",
        "настройки",
        "рекорд",
        "управление",
        "об игре",
        "выход",
        "нажмите",
    ];

    let has_prompt = prompt_words.iter().any(|w| joined.contains(w));
    let has_title = title_words.iter().any(|w| joined.contains(w));

    if has_prompt {
        return FrameKind::SystemPrompt;
    }
    if has_title {
        return FrameKind::TitleMenu;
    }
    if tick >= 120 && fb_changes >= 6 {
        return FrameKind::Gameplay;
    }
    FrameKind::Other
}

/// Detects if a small game (e.g. 128x128 or 176x208) is drawing into the top-left corner
/// of a larger canvas (e.g. 240x320) and returns a snapped standard J2ME crop `(cw, ch)`.
fn detect_active_viewport(fb: &[u32], w: usize, h: usize) -> (usize, usize) {
    if w <= 128 && h <= 128 {
        return (w, h);
    }
    if fb.len() < w * h {
        return (w, h);
    }

    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut any_non_black = false;

    for y in (0..h).step_by(2) {
        let row = y * w;
        for x in (0..w).step_by(2) {
            let px = fb[row + x];
            let r = (px >> 16) & 0xFF;
            let g = (px >> 8) & 0xFF;
            let b = px & 0xFF;
            if r + g + b > 15 {
                any_non_black = true;
                if x > max_x {
                    max_x = x;
                }
                if y > max_y {
                    max_y = y;
                }
            }
        }
    }

    if !any_non_black {
        return (w, h);
    }

    let used_w = (max_x + 2).min(w);
    let used_h = (max_y + 2).min(h);

    // Only crop if the drawn content clearly occupies a smaller top-left sub-viewport
    if used_w * used_h * 100 >= w * h * 78 {
        return (w, h);
    }

    const STANDARD_SIZES: &[(usize, usize)] = &[
        (96, 65),
        (101, 80),
        (128, 128),
        (128, 160),
        (132, 176),
        (176, 144),
        (176, 208),
        (176, 220),
        (208, 208),
        (240, 320),
        (320, 240),
    ];

    for &(sw, sh) in STANDARD_SIZES {
        if sw <= w && sh <= h && used_w <= sw + 4 && used_h <= sh + 4 {
            // Confirm remaining right/bottom area outside (sw, sh) is truly black
            let mut outside_lit = 0usize;
            let mut outside_total = 0usize;
            for y in (0..h).step_by(4) {
                let row = y * w;
                for x in (0..w).step_by(4) {
                    if x >= sw || y >= sh {
                        outside_total += 1;
                        let px = fb[row + x];
                        if ((px >> 16) & 0xFF) + ((px >> 8) & 0xFF) + (px & 0xFF) > 18 {
                            outside_lit += 1;
                        }
                    }
                }
            }
            if outside_total == 0 || outside_lit * 100 <= outside_total {
                return (sw, sh);
            }
        }
    }

    (w, h)
}

fn crop_framebuffer(fb: &[u32], w: usize, h: usize, cw: usize, ch: usize) -> Vec<u32> {
    if cw == w && ch == h {
        return fb[..(w * h)].to_vec();
    }
    let mut out = Vec::with_capacity(cw * ch);
    for y in 0..ch {
        let row = y * w;
        out.extend_from_slice(&fb[row..(row + cw)]);
    }
    out
}

struct PixelMetrics {
    fill_ratio: f32,
    dominant_ratio: f32,
    white_border_ratio: f32,
    white_interior_ratio: f32,
    edge_energy: f32,
    unique_colors: usize,
    thumb: [u8; 192],
}

fn compute_pixel_metrics(fb: &[u32], w: usize, h: usize) -> PixelMetrics {
    let total = (w * h).max(1);
    let mut non_black = 0usize;
    let mut near_white = 0usize;
    let mut color_counts: HashMap<u16, usize> = HashMap::with_capacity(256);

    for &px in fb.iter().take(total) {
        let r = ((px >> 16) & 0xFF) as usize;
        let g = ((px >> 8) & 0xFF) as usize;
        let b = (px & 0xFF) as usize;
        if r + g + b > 24 {
            non_black += 1;
        }
        if r >= 238 && g >= 238 && b >= 238 {
            near_white += 1;
        }
        let q = (((r >> 3) << 10) | ((g >> 3) << 5) | (b >> 3)) as u16;
        *color_counts.entry(q).or_insert(0) += 1;
    }

    let max_bucket = color_counts.values().copied().max().unwrap_or(0);
    let dominant_ratio = max_bucket as f32 / total as f32;
    let fill_ratio = non_black as f32 / total as f32;
    let white_interior_ratio = near_white as f32 / total as f32;
    let unique_colors = color_counts.len();

    let mut wt = 0usize;
    let mut wb = 0usize;
    let mut wl = 0usize;
    let mut wr = 0usize;
    let is_near_white = |px: u32| -> bool {
        let r = (px >> 16) & 0xFF;
        let g = (px >> 8) & 0xFF;
        let b = px & 0xFF;
        r >= 240 && g >= 240 && b >= 240
    };
    if w > 0 && h > 0 && fb.len() >= w * h {
        for x in 0..w {
            if is_near_white(fb[x]) {
                wt += 1;
            }
            if is_near_white(fb[(h - 1) * w + x]) {
                wb += 1;
            }
        }
        for y in 0..h {
            if is_near_white(fb[y * w]) {
                wl += 1;
            }
            if is_near_white(fb[y * w + (w - 1)]) {
                wr += 1;
            }
        }
    }
    let white_border_ratio = (wt as f32 / w.max(1) as f32)
        .max(wb as f32 / w.max(1) as f32)
        .max(wl as f32 / h.max(1) as f32)
        .max(wr as f32 / h.max(1) as f32);

    let mut edge_sum = 0u64;
    let mut edge_cnt = 0u64;
    if w >= 4 && h >= 4 && fb.len() >= w * h {
        for y in (0..(h - 1)).step_by(2) {
            let row = y * w;
            let next_row = (y + 1) * w;
            for x in (0..(w - 1)).step_by(2) {
                let c = fb[row + x];
                let r_px = fb[row + x + 1];
                let d_px = fb[next_row + x];
                let dr = (((c >> 16) & 0xFF) as i32 - ((r_px >> 16) & 0xFF) as i32).abs()
                    + (((c >> 8) & 0xFF) as i32 - ((r_px >> 8) & 0xFF) as i32).abs()
                    + ((c & 0xFF) as i32 - (r_px & 0xFF) as i32).abs();
                let dd = (((c >> 16) & 0xFF) as i32 - ((d_px >> 16) & 0xFF) as i32).abs()
                    + (((c >> 8) & 0xFF) as i32 - ((d_px >> 8) & 0xFF) as i32).abs()
                    + ((c & 0xFF) as i32 - (d_px & 0xFF) as i32).abs();
                edge_sum += (dr + dd) as u64;
                edge_cnt += 2;
            }
        }
    }
    let edge_energy = if edge_cnt > 0 {
        edge_sum as f32 / (edge_cnt as f32 * 3.0)
    } else {
        0.0
    };

    let mut thumb = [0u8; 192];
    if w >= 8 && h >= 8 && fb.len() >= w * h {
        for by in 0..8 {
            let y0 = by * h / 8;
            let y1 = ((by + 1) * h / 8).max(y0 + 1);
            for bx in 0..8 {
                let x0 = bx * w / 8;
                let x1 = ((bx + 1) * w / 8).max(x0 + 1);
                let mut sr = 0u64;
                let mut sg = 0u64;
                let mut sb = 0u64;
                let mut cnt = 0u64;
                for y in (y0..y1).step_by(2) {
                    let row = y * w;
                    for x in (x0..x1).step_by(2) {
                        let px = fb[row + x];
                        sr += ((px >> 16) & 0xFF) as u64;
                        sg += ((px >> 8) & 0xFF) as u64;
                        sb += (px & 0xFF) as u64;
                        cnt += 1;
                    }
                }
                let c = cnt.max(1);
                let idx = (by * 8 + bx) * 3;
                thumb[idx] = (sr / c) as u8;
                thumb[idx + 1] = (sg / c) as u8;
                thumb[idx + 2] = (sb / c) as u8;
            }
        }
    }

    PixelMetrics {
        fill_ratio,
        dominant_ratio,
        white_border_ratio,
        white_interior_ratio,
        edge_energy,
        unique_colors,
        thumb,
    }
}

fn score_frame(m: &PixelMetrics, kind: FrameKind) -> f32 {
    if m.dominant_ratio > 0.92 || m.unique_colors <= 3 {
        return 2.0;
    }
    let color_score = ((m.unique_colors as f32).ln().max(0.0) / (256.0_f32).ln()).min(1.0) * 35.0;
    let edge_score = (m.edge_energy / 28.0).min(1.0) * 40.0;
    let fill_score = m.fill_ratio.min(1.0) * 20.0;
    let diversity_bonus = (1.0 - m.dominant_ratio).clamp(0.0, 1.0) * 15.0;

    let mut score = color_score + edge_score + fill_score + diversity_bonus;

    if m.white_border_ratio > 0.25 {
        score -= 40.0;
    }
    if m.white_interior_ratio > 0.45 {
        score -= 35.0;
    }
    if m.fill_ratio < 0.22 {
        score -= 22.0;
    }
    if m.dominant_ratio > 0.80 {
        score -= 22.0;
    } else if m.dominant_ratio > 0.64 && m.edge_energy < 10.0 {
        // Likely a bitmap-font sound prompt or plain menu card on a solid background
        score -= 28.0;
    }
    match kind {
        FrameKind::SystemPrompt => score -= 60.0,
        FrameKind::TitleMenu => score += 10.0,
        FrameKind::Gameplay => score += 10.0,
        FrameKind::Other => {}
    }
    score.clamp(0.0, 100.0)
}

fn thumb_distance(a: &[u8; 192], b: &[u8; 192]) -> f32 {
    let mut sum = 0u64;
    for i in 0..192 {
        sum += (a[i] as i32 - b[i] as i32).unsigned_abs() as u64;
    }
    sum as f32 / 192.0
}

fn select_best_4(candidates: &[CandidateFrame]) -> Vec<(usize, &'static str)> {
    if candidates.is_empty() {
        return Vec::new();
    }
    let mut picked: Vec<usize> = Vec::with_capacity(4);
    let mut used = vec![false; candidates.len()];

    // 1. Pick strongest anchor frame (prefer TitleMenu >= 38, else highest-scoring non-SystemPrompt)
    let anchor = candidates
        .iter()
        .enumerate()
        .filter(|(_, c)| c.kind == FrameKind::TitleMenu && c.score >= 38.0)
        .max_by(|(_, a), (_, b)| a.score.total_cmp(&b.score))
        .or_else(|| {
            candidates
                .iter()
                .enumerate()
                .filter(|(_, c)| c.kind != FrameKind::SystemPrompt && c.score >= 28.0)
                .max_by(|(_, a), (_, b)| a.score.total_cmp(&b.score))
        })
        .or_else(|| {
            candidates
                .iter()
                .enumerate()
                .filter(|(_, c)| c.score >= 22.0)
                .max_by(|(_, a), (_, b)| a.score.total_cmp(&b.score))
        })
        .map(|(i, _)| i);

    if let Some(idx) = anchor {
        used[idx] = true;
        picked.push(idx);
    } else {
        return Vec::new();
    }

    // 2. Iteratively add up to 3 more visually distinct frames (min perceptual distance >= 12.0, score >= 32.0)
    while picked.len() < 4 {
        let next = candidates
            .iter()
            .enumerate()
            .filter(|(i, c)| !used[*i] && c.kind != FrameKind::SystemPrompt && c.score >= 32.0)
            .filter_map(|(i, c)| {
                let min_d = picked
                    .iter()
                    .map(|&pi| thumb_distance(&c.thumb, &candidates[pi].thumb))
                    .fold(f32::INFINITY, f32::min);
                if min_d < 12.0 {
                    return None;
                }
                let gp_bonus = if c.kind == FrameKind::Gameplay { 8.0 } else { 0.0 };
                let val = c.score + gp_bonus + min_d.min(70.0) * 0.9;
                Some((i, val))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i);

        match next {
            Some(idx) => {
                used[idx] = true;
                picked.push(idx);
            }
            None => break,
        }
    }

    // 3. Order chronologically so Cover/Title (earliest rich shot) is Slot #1,
    //    and later diverse gameplay scenes are Slots #2, #3, #4!
    picked.sort_by_key(|&idx| candidates[idx].tick);
    if let Some(title_pos) = picked
        .iter()
        .position(|&idx| candidates[idx].kind == FrameKind::TitleMenu && candidates[idx].score >= 42.0)
    {
        if title_pos != 0 {
            let t_idx = picked.remove(title_pos);
            picked.insert(0, t_idx);
        }
    } else if picked.len() >= 2 {
        // If a later frame is dramatically richer (+6 pts, e.g. real title screen after brief pause), promote it to #1
        let first_score = candidates[picked[0]].score;
        if let Some((best_pos, _)) = picked
            .iter()
            .enumerate()
            .max_by(|(_, &a), (_, &b)| candidates[a].score.total_cmp(&candidates[b].score))
        {
            if best_pos != 0 && candidates[picked[best_pos]].score >= first_score + 6.0 {
                let b_idx = picked.remove(best_pos);
                picked.insert(0, b_idx);
            }
        }
    }

    picked
        .into_iter()
        .enumerate()
        .map(|(pos, idx)| {
            let role = if pos == 0 {
                if candidates[idx].kind == FrameKind::TitleMenu {
                    "title"
                } else {
                    "cover"
                }
            } else if candidates[idx].kind == FrameKind::Gameplay {
                "gameplay"
            } else {
                "extra"
            };
            (idx, role)
        })
        .collect()
}

pub fn run_capture_worker(
    jar_path: &Path,
    out_dir: &Path,
    width: usize,
    height: usize,
    ticks: usize,
    seed: u64,
) {
    let start = Instant::now();
    let _ = fs::create_dir_all(out_dir);

    let write_report = |rep: &CaptureReport| {
        if let Ok(json) = serde_json::to_string_pretty(rep) {
            let _ = fs::write(out_dir.join("meta.json"), &json);
        }
        if let Ok(line) = serde_json::to_string(rep) {
            println!("{}", line);
        }
    };

    let jar_bytes = match fs::read(jar_path) {
        Ok(b) => b,
        Err(e) => {
            write_report(&CaptureReport {
                status: "LOAD_ERROR".to_string(),
                width,
                height,
                ticks_executed: 0,
                candidates_evaluated: 0,
                fb_changes: 0,
                wall_ms: start.elapsed().as_millis() as u64,
                shots: Vec::new(),
                error: Some(format!("read failed: {}", e)),
            });
            return;
        }
    };

    let mut emu = J2meEmulator::new(width as u32, height as u32, 44100);
    emu.context.strict_mode = false;
    emu.set_whitebox_enabled(true);

    let filename = jar_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("game.jar");

    if let Err(e) = emu.load_jar_with_filename(&jar_bytes, Some(filename)) {
        write_report(&CaptureReport {
            status: "LOAD_ERROR".to_string(),
            width,
            height,
            ticks_executed: 0,
            candidates_evaluated: 0,
            fb_changes: 0,
            wall_ms: start.elapsed().as_millis() as u64,
            shots: Vec::new(),
            error: Some(e),
        });
        return;
    }

    let mut menu_driver = WhiteBoxMenuDriver::new(seed);
    let mut sentinel = AnomalySentinel::new();
    let mut candidates: Vec<CandidateFrame> = Vec::with_capacity(64);
    let mut last_fb_hash = 0u64;
    let mut fb_changes = 0usize;
    let mut stagnant_ticks = 0usize;
    let mut assist_step = 0usize;
    let mut assist_key_held: Option<i32> = None;
    let mut last_sampled_tick = 0usize;
    let mut ticks_executed = 0usize;
    let mut recent_texts: HashSet<String> = HashSet::new();

    // Numeric / softkey assist sequence for games stuck on "1 PLAY", "PRESS 5", or sound prompts
    const ASSIST_KEYS: &[i32] = &[49, 53, -5, -6, 48, 50, -7]; // '1', '5', FIRE, SOFT1, '0', '2', SOFT2
    const MOVE_KEYS: &[i32] = &[-4, -4, -3, -5, -1, -2]; // RIGHT, RIGHT, LEFT, FIRE, UP, DOWN
    let mut last_input_tick = 0usize;
    let mut move_phase_changes = 0usize;
    let mut touch_release_pending: Option<(i32, i32)> = None;

    for tick in 1..=ticks {
        if let Some(held) = assist_key_held.take() {
            emu.key_event(held, false);
        }
        if let Some((tx, ty)) = touch_release_pending.take() {
            emu.pointer_event(tx, ty, 1); // released
        }

        // Periodically tap touch screen (center / lower third) for "Tap to continue" & touch PLAY buttons
        let in_move_phase = tick > (ticks / 2) && fb_changes >= 4;
        if tick > 30 && (tick == 120 || tick == 200 || (stagnant_ticks >= 30 && stagnant_ticks % 28 == 0)) {
            let sw = emu.context.screen_width as i32;
            let sh = emu.context.screen_height as i32;
            let tx = sw / 2;
            let ty = if (assist_step % 2) == 0 { sh / 2 } else { (sh * 3) / 4 };
            emu.pointer_event(tx, ty, 0); // pressed
            touch_release_pending = Some((tx, ty));
            last_input_tick = tick;
            assist_step += 1;
        } else if in_move_phase && tick % 18 == 0 {
            let k = MOVE_KEYS[(tick / 18) % MOVE_KEYS.len()];
            emu.key_event(k, true);
            assist_key_held = Some(k);
            last_input_tick = tick;
        } else if stagnant_ticks >= 32 && stagnant_ticks % 20 == 0 {
            let k = ASSIST_KEYS[assist_step % ASSIST_KEYS.len()];
            assist_step += 1;
            emu.key_event(k, true);
            assist_key_held = Some(k);
            last_input_tick = tick;
        } else {
            menu_driver.step_with_recorder(tick, &mut emu, &mut sentinel, None);
        }

        let _ = emu.tick(16.666_666);
        ticks_executed = tick;

        if let Some(ref wb) = emu.context.whitebox {
            for t in &wb.last_frame_texts {
                let s = t.text.trim();
                if !s.is_empty() && recent_texts.len() < 24 {
                    recent_texts.insert(s.to_string());
                }
            }
        }

        let h = emu.context.last_framebuffer_hash;
        if h != 0 && h != last_fb_hash {
            fb_changes += 1;
            if in_move_phase && tick.saturating_sub(last_input_tick) <= 8 {
                move_phase_changes += 1;
            }
            last_fb_hash = h;
            stagnant_ticks = 0;
        } else {
            stagnant_ticks += 1;
        }

        // Sample only when the frame has settled for >= 2 ticks (avoids mid-wipe / blinds transition frames)
        let settled = h != 0 && (stagnant_ticks == 2 || (stagnant_ticks == 0 && tick - last_sampled_tick >= 24));
        let min_gap = if tick <= 180 { 4 } else { 14 };
        if settled && tick - last_sampled_tick >= min_gap && candidates.len() < 80 {
            let w = emu.context.screen_width as usize;
            let sh = emu.context.screen_height as usize;
            let fb = &emu.context.framebuffer;
            if fb.len() >= w * sh && w > 0 && sh > 0 {
                let (cw, ch) = detect_active_viewport(fb, w, sh);
                let cropped = crop_framebuffer(fb, w, sh, cw, ch);
                let texts: Vec<String> = recent_texts.iter().take(12).cloned().collect();
                let mut kind = classify_texts(&texts, tick, fb_changes);
                let m = compute_pixel_metrics(&cropped, cw, ch);
                if kind == FrameKind::Gameplay && m.dominant_ratio > 0.64 && m.edge_energy < 10.0 {
                    kind = FrameKind::Other;
                }
                let too_close_to_prev = candidates
                    .last()
                    .map(|prev| thumb_distance(&prev.thumb, &m.thumb) < 6.0)
                    .unwrap_or(false);
                let mut score = score_frame(&m, kind);
                if stagnant_ticks >= 2 {
                    score = (score + 4.0).min(100.0);
                }
                // Reward frames captured after input actively moved/changed the scene (real gameplay feedback)
                if in_move_phase && move_phase_changes >= 2 && kind == FrameKind::Gameplay {
                    score = (score + 10.0).min(100.0);
                }
                if tick < 70 && (m.dominant_ratio > 0.72 || m.fill_ratio < 0.35 || m.unique_colors < 24) {
                    score = (score - 25.0).max(0.0);
                }
                if !too_close_to_prev && score >= 18.0 {
                    candidates.push(CandidateFrame {
                        tick,
                        kind,
                        score,
                        fill_ratio: m.fill_ratio,
                        dominant_ratio: m.dominant_ratio,
                        edge_energy: m.edge_energy,
                        unique_colors: m.unique_colors,
                        texts,
                        thumb: m.thumb,
                        w: cw,
                        h: ch,
                        fb: cropped,
                    });
                    last_sampled_tick = tick;
                }
                recent_texts.clear();
            }
        }
    }

    let picked = select_best_4(&candidates);
    let mut shots = Vec::with_capacity(picked.len());
    let mut has_title = false;
    let mut has_gameplay = false;
    let mut out_w = emu.context.screen_width as usize;
    let mut out_h = emu.context.screen_height as usize;

    for (slot_idx, (cand_idx, role)) in picked.iter().enumerate() {
        let c = &candidates[*cand_idx];
        if slot_idx == 0 {
            out_w = c.w;
            out_h = c.h;
        }
        if c.kind == FrameKind::TitleMenu {
            has_title = true;
        }
        if c.kind == FrameKind::Gameplay {
            has_gameplay = true;
        }
        let fname = format!("shot_{}.png", slot_idx + 1);
        let png = Image::encode_png(&c.fb, c.w as u32, c.h as u32);
        let _ = fs::write(out_dir.join(&fname), &png);
        shots.push(ShotMeta {
            file: fname,
            role: (*role).to_string(),
            kind: c.kind,
            tick: c.tick,
            score: (c.score * 10.0).round() / 10.0,
            fill_ratio: (c.fill_ratio * 100.0).round() / 100.0,
            dominant_ratio: (c.dominant_ratio * 100.0).round() / 100.0,
            edge_energy: (c.edge_energy * 10.0).round() / 10.0,
            unique_colors: c.unique_colors,
            texts: c.texts.iter().take(5).cloned().collect(),
        });
    }

    let max_score = shots.iter().map(|s| s.score).fold(0.0_f32, f32::max);
    let status = if shots.is_empty() || max_score < 26.0 {
        "LOW_QUALITY"
    } else if has_title && has_gameplay {
        "TITLE_AND_GAMEPLAY"
    } else if has_gameplay {
        "GAMEPLAY_ONLY"
    } else if has_title {
        "TITLE_ONLY"
    } else {
        "CAPTURED"
    };

    write_report(&CaptureReport {
        status: status.to_string(),
        width: out_w,
        height: out_h,
        ticks_executed,
        candidates_evaluated: candidates.len(),
        fb_changes,
        wall_ms: start.elapsed().as_millis() as u64,
        shots,
        error: None,
    });
}
