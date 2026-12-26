//! Fast, deterministic White-Box Menu & Gameplay Driver for large-scale J2ME sweeps.
//!
//! Uses `UiSnapshot` + `WhiteBoxState::last_frame_texts` without savestate branching
//! overhead so 7,000+ ROM sweeps run at ~15-30 ROMs/s while reliably breaking through:
//!   1. Language selectors (`English` / `Русский` / `Deutsch` ...)
//!   2. Sound prompts (`Enable sound? Yes / No` -> chooses YES to exercise audio)
//!   3. MIDP `Alert` / `List` / `Form` / `TextBox` screens (with strict `EXIT` guard)
//!   4. Custom `Canvas` title/menu screens -> active gameplay D-pad + action inputs

use crate::fuzzer::anomaly_sentinel::AnomalySentinel;
use crate::fuzzer::replay_recorder::ReplayRecorder;
use j2me_stdlib::{CommandInfo, J2meEmulator, UiSnapshot};

// Standard MIDP / Nokia key codes
const KEY_UP: i32 = -1;
const KEY_DOWN: i32 = -2;
const KEY_LEFT: i32 = -3;
const KEY_RIGHT: i32 = -4;
const KEY_FIRE: i32 = -5;
const KEY_SOFT1: i32 = -6;
const KEY_SOFT2: i32 = -7;
const KEY_NUM5: i32 = 53; // '5'

// MIDP Command types
const CMD_BACK: i32 = 2;
const CMD_CANCEL: i32 = 3;
const CMD_OK: i32 = 4;
const CMD_STOP: i32 = 6;
const CMD_EXIT: i32 = 7;
const CMD_SCREEN: i32 = 1;
const CMD_ITEM: i32 = 8;

#[derive(Debug, Clone)]
pub struct WhiteBoxMenuDriver {
    seed: u64,
    active_key: Option<i32>,
    hold_remaining: usize,
    cooldown: usize,
    last_fb_hash: u64,
    stagnant_ticks: usize,
    pattern_idx: usize,
    menu_breakthroughs: usize,
}

impl WhiteBoxMenuDriver {
    pub fn new(seed: u64) -> Self {
        Self {
            seed: if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed },
            active_key: None,
            hold_remaining: 0,
            cooldown: 0,
            last_fb_hash: 0,
            stagnant_ticks: 0,
            pattern_idx: 0,
            menu_breakthroughs: 0,
        }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.seed = x;
        x
    }

    /// Executes one deterministic input step on `emu`, optionally recording events for replay.
    pub fn step_with_recorder(
        &mut self,
        tick: usize,
        emu: &mut J2meEmulator,
        sentinel: &mut AnomalySentinel,
        recorder: Option<&mut ReplayRecorder>,
    ) {
        let fb_hash = emu.context.last_framebuffer_hash;
        if fb_hash != 0 && fb_hash == self.last_fb_hash {
            self.stagnant_ticks += 1;
        } else {
            if self.last_fb_hash != 0 && fb_hash != 0 {
                self.menu_breakthroughs += 1;
            }
            self.last_fb_hash = fb_hash;
            self.stagnant_ticks = 0;
        }

        // Release currently held key when hold expires
        if let Some(key) = self.active_key {
            if self.hold_remaining > 0 {
                self.hold_remaining -= 1;
                return;
            }
            emu.key_event(key, false);
            if let Some(rec) = recorder {
                rec.record_key(tick, key, false);
            }
            self.active_key = None;
            self.cooldown = 4;
            return;
        }

        if self.cooldown > 0 {
            self.cooldown -= 1;
            return;
        }

        // Let initial splash/boot settle for the first 25 ticks
        if tick < 25 {
            return;
        }

        let ui = emu.inspect_ui_snapshot();
        let texts: Vec<String> = emu
            .context
            .whitebox
            .as_ref()
            .map(|wb| wb.last_frame_texts.iter().map(|t| t.text.clone()).collect())
            .unwrap_or_default();

        let (key, hold_ticks) = self.choose_action(tick, &ui, &texts);
        sentinel.note_input_probe(tick, &emu.context.framebuffer);
        emu.key_event(key, true);
        if let Some(rec) = recorder {
            rec.record_key(tick, key, true);
        }
        self.active_key = Some(key);
        self.hold_remaining = hold_ticks;
    }

    fn choose_action(&mut self, tick: usize, ui: &UiSnapshot, texts: &[String]) -> (i32, usize) {
        // 0. Active MIDP system Command Menu overlay -> navigate safely to best non-exit command
        if ui.command_menu_open {
            let menu_items: Vec<&CommandInfo> = ui
                .commands
                .iter()
                .filter(|c| !matches!(c.command_type, 2 | 3 | 6 | 7))
                .collect();
            let items = if menu_items.is_empty() {
                ui.commands.iter().collect::<Vec<_>>()
            } else {
                menu_items
            };
            if let Some((target_idx, _)) = items
                .iter()
                .enumerate()
                .filter(|(_, c)| !is_exit_label(&c.label) && !matches!(c.command_type, 2 | 3 | 6 | 7))
                .max_by_key(|(_, c)| {
                    if is_positive_label(&c.label) {
                        2i32
                    } else if !c.label.to_ascii_lowercase().contains("help")
                        && !c.label.to_ascii_lowercase().contains("spravka")
                        && !c.label.to_ascii_lowercase().contains("high")
                    {
                        1i32
                    } else {
                        0i32
                    }
                })
            {
                if ui.command_menu_index < target_idx {
                    return (KEY_DOWN, 2);
                } else if ui.command_menu_index > target_idx {
                    return (KEY_UP, 2);
                }
                return (KEY_FIRE, 3);
            }
            return (KEY_SOFT2, 2);
        }

        // 0b. Displayable with > 2 commands (system "Menu" on Soft1) and a positive command -> open Menu
        if ui.commands.len() > 2
            && ui.has_command_listener
            && ui.commands.iter().any(|c| is_positive_label(&c.label))
            && (tick < 90 || self.stagnant_ticks >= 12)
        {
            return (KEY_SOFT1, 3);
        }

        let soft1_safe = is_softkey_safe(ui.soft1.as_ref(), texts, true);
        let soft2_safe = is_softkey_safe(ui.soft2.as_ref(), texts, false);

        // 1. Sound prompt ("Enable sound? Yes/No") -> explicitly choose YES to test audio
        if is_sound_prompt(ui, texts) {
            if soft1_safe && softkey_looks_positive(ui.soft1.as_ref(), texts, true) {
                return (KEY_SOFT1, 3);
            }
            if soft2_safe && softkey_looks_positive(ui.soft2.as_ref(), texts, false) {
                return (KEY_SOFT2, 3);
            }
            return (if soft1_safe { KEY_SOFT1 } else { KEY_FIRE }, 3);
        }

        // 2. Alert screen -> dismiss safely
        if ui.displayable_kind == "Alert" {
            if soft1_safe {
                return (KEY_SOFT1, 3);
            }
            return (KEY_FIRE, 3);
        }

        // 3. MIDP List (language selector or main menu)
        if ui.displayable_kind == "List" && !ui.list_items.is_empty() {
            let selected = ui.selected_index.unwrap_or(0).max(0) as usize;
            let best_idx = best_list_item_index(&ui.list_items);
            if let Some(target) = best_idx {
                if selected < target {
                    return (KEY_DOWN, 2);
                } else if selected > target {
                    return (KEY_UP, 2);
                }
            }
            let current_item = ui.list_items.get(selected).map(|s| s.as_str()).unwrap_or("");
            if !is_exit_label(current_item) {
                return (if soft1_safe && self.stagnant_ticks > 15 { KEY_SOFT1 } else { KEY_FIRE }, 3);
            }
            return (KEY_UP, 2);
        }

        // 4. Form / TextBox -> pick safe positive softkey
        if ui.displayable_kind == "Form" || ui.displayable_kind == "TextBox" {
            if soft1_safe && softkey_looks_positive(ui.soft1.as_ref(), texts, true) {
                return (KEY_SOFT1, 3);
            }
            if soft2_safe && softkey_looks_positive(ui.soft2.as_ref(), texts, false) {
                return (KEY_SOFT2, 3);
            }
            if soft1_safe {
                return (KEY_SOFT1, 3);
            }
            return (KEY_FIRE, 3);
        }

        // 5. Custom Canvas / GameCanvas / FullCanvas:
        // Early phase or stagnant screen -> cycle menu-breakthrough probes
        if tick < 120 || self.stagnant_ticks >= 14 || self.menu_breakthroughs < 2 {
            let pat = self.pattern_idx % 7;
            self.pattern_idx += 1;
            return match pat {
                0 => (KEY_FIRE, 3),
                1 => (if soft1_safe { KEY_SOFT1 } else { KEY_FIRE }, 3),
                2 => (KEY_NUM5, 3),
                3 => (KEY_DOWN, 2),
                4 => (KEY_FIRE, 3),
                5 => (
                    if soft2_safe && softkey_looks_positive(ui.soft2.as_ref(), texts, false) {
                        KEY_SOFT2
                    } else {
                        KEY_FIRE
                    },
                    3,
                ),
                _ => (KEY_RIGHT, 4),
            };
        }

        // 6. Active gameplay phase -> sustained directional holds & action presses
        let r = (self.next_u64() % 10) as usize;
        match r {
            0..=2 => (KEY_RIGHT, 6),
            3..=4 => (KEY_LEFT, 5),
            5 => (KEY_UP, 4),
            6 => (KEY_DOWN, 4),
            7..=8 => (KEY_FIRE, 3),
            _ => (KEY_NUM5, 3),
        }
    }
}

pub fn is_exit_label(raw: &str) -> bool {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() {
        return false;
    }
    if s == "end" || s == "fine" {
        return true;
    }
    const DANGEROUS: &[&str] = &[
        "exit",
        "quit",
        "konec",
        "sair",
        "salir",
        "beenden",
        "quitter",
        "esci",
        "выход",
        "выйти",
        "close",
        "закрыть",
        "more games",
        "buy",
        "wap",
        "web",
        "internet",
        "uninstall",
    ];
    DANGEROUS.iter().any(|kw| s.contains(kw))
}

fn is_positive_label(raw: &str) -> bool {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() || is_exit_label(&s) {
        return false;
    }
    const POSITIVE: &[&str] = &[
        "yes",
        "да",
        "ok",
        "select",
        "выбрать",
        "start",
        "play",
        "new game",
        "continue",
        "начать",
        "играть",
        "продолжить",
        "english",
        "русский",
        "russian",
        "accept",
        "next",
        "далее",
        "1 player",
        "arcade",
        "quick",
    ];
    POSITIVE.iter().any(|kw| s.contains(kw))
}

fn is_sound_prompt(ui: &UiSnapshot, texts: &[String]) -> bool {
    let mut hay = String::new();
    if let Some(ref t) = ui.title {
        hay.push_str(t);
        hay.push(' ');
    }
    if let Some(ref a) = ui.alert_text {
        hay.push_str(a);
        hay.push(' ');
    }
    for t in texts {
        hay.push_str(t);
        hay.push(' ');
    }
    let low = hay.to_ascii_lowercase();
    low.contains("sound") || low.contains("audio") || low.contains("music") || low.contains("звук")
}

fn is_softkey_safe(cmd: Option<&CommandInfo>, texts: &[String], is_left: bool) -> bool {
    if let Some(c) = cmd {
        if matches!(c.command_type, CMD_EXIT | CMD_STOP | CMD_BACK | CMD_CANCEL) {
            return false;
        }
        if is_exit_label(&c.label) {
            return false;
        }
    }
    // Check frame text hints for custom softkey bars when no Command is bound
    if cmd.is_none() && !is_left {
        // Right softkey is conventionally Exit/Back/No in J2ME
        for t in texts {
            if is_exit_label(t) {
                return false;
            }
        }
    }
    true
}

fn softkey_looks_positive(cmd: Option<&CommandInfo>, texts: &[String], is_left: bool) -> bool {
    if let Some(c) = cmd {
        if matches!(c.command_type, CMD_OK | CMD_SCREEN | CMD_ITEM) || is_positive_label(&c.label) {
            return true;
        }
    }
    if is_left {
        for t in texts {
            if is_positive_label(t) {
                return true;
            }
        }
    }
    false
}

fn best_list_item_index(items: &[String]) -> Option<usize> {
    let mut best: Option<(usize, i32)> = None;
    for (idx, item) in items.iter().enumerate() {
        let low = item.trim().to_ascii_lowercase();
        if is_exit_label(&low) {
            continue;
        }
        let score = if low.contains("new game") || low.contains("новая игра") {
            100
        } else if low.contains("play") || low.contains("start") || low.contains("играть") || low.contains("начать") {
            90
        } else if low.contains("english") || low.contains("русский") || low.contains("russian") {
            85
        } else if low.contains("continue") || low.contains("продолжить") || low.contains("yes") || low.contains("да") {
            80
        } else if low.contains("1 player") || low.contains("quick") || low.contains("arcade") {
            70
        } else {
            10 - (idx as i32).min(9)
        };
        if best.map(|(_, s)| score > s).unwrap_or(true) {
            best = Some((idx, score));
        }
    }
    best.map(|(idx, _)| idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_language_and_start_item_ranking() {
        let lang_list = vec![
            "Deutsch".to_string(),
            "English".to_string(),
            "Français".to_string(),
        ];
        assert_eq!(best_list_item_index(&lang_list), Some(1));

        let menu_list = vec![
            "Options".to_string(),
            "New Game".to_string(),
            "Exit".to_string(),
        ];
        assert_eq!(best_list_item_index(&menu_list), Some(1));
    }

    #[test]
    fn test_sound_prompt_prefers_yes_over_exit() {
        let mut driver = WhiteBoxMenuDriver::new(42);
        let ui = UiSnapshot {
            displayable_kind: "Canvas".to_string(),
            soft1: Some(CommandInfo {
                object_id: 1,
                label: "Yes".to_string(),
                long_label: None,
                command_type: CMD_OK,
                command_type_name: "OK".to_string(),
                priority: 1,
                bound_softkey: Some("SOFT1".to_string()),
            }),
            soft2: Some(CommandInfo {
                object_id: 2,
                label: "Exit".to_string(),
                long_label: None,
                command_type: CMD_EXIT,
                command_type_name: "EXIT".to_string(),
                priority: 2,
                bound_softkey: Some("SOFT2".to_string()),
            }),
            ..Default::default()
        };
        let texts = vec!["Enable Sound?".to_string()];
        let (key, _) = driver.choose_action(20, &ui, &texts);
        assert_eq!(key, KEY_SOFT1);
    }
}
