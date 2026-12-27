//! MIDP LCDUI screen rendering (Softkey bar, List, TextBox, Form, Alert) and UI event dispatch.

use super::J2meEmulator;
use crate::ui::{UiEvent, UI_DISPATCHER_THREAD};
use j2me_core::heap::object::{ObjectData, ObjectId};
use j2me_core::heap::value::JavaValue;
use j2me_core::threads::green_thread::ThreadState;
use j2me_core::vm::frame::Frame;
use std::sync::Arc;

const LIST_TITLE_H: i32 = 24;
const LIST_ITEM_H: i32 = 24;
const LIST_START_Y: i32 = LIST_TITLE_H + 4;

#[inline]
fn list_scroll_top(selected_index: i32, screen_height: i32, softkey_bar_height: i32) -> i32 {
    let visible_items =
        ((screen_height - LIST_TITLE_H - softkey_bar_height) / LIST_ITEM_H).max(1);
    if selected_index >= visible_items {
        selected_index - visible_items + 1
    } else {
        0
    }
}

impl J2meEmulator {
    /// Returns `true` when `render_softkey_bar` actively draws a native MIDP softkey bar
    /// for `disp_id` (and therefore intercepts taps along the bottom bar).
    fn is_native_softkey_bar_visible(&self, disp_id: ObjectId, cls: &str) -> bool {
        if self.context.screen_height <= self.context.softkey_bar_height() {
            return false;
        }
        if self.context.command_menu_open {
            return true;
        }
        let is_nokia_full = self
            .class_loader
            .is_instance_of(cls, "com/nokia/mid/ui/FullCanvas");
        let (is_full_screen, has_listener_commands) = self
            .context
            .displayable_commands
            .get(&disp_id)
            .map(|e| (e.is_full_screen, !e.commands.is_empty() && e.listener.is_some()))
            .unwrap_or((false, false));
        if is_nokia_full || (is_full_screen && !has_listener_commands) {
            return false;
        }
        let (soft1_cmd, soft2_cmd) = self.context.get_soft_commands(disp_id, &self.heap);
        soft1_cmd.is_some() || soft2_cmd.is_some()
    }

    /// Returns `true` when the active LCDUI screen or `Canvas` handles pointer/touch events:
    /// - native LCDUI is active (`command_menu_open`, `List`/`Form`/`Alert`/`TextBox`, or visible native softkey bar), OR
    /// - active `Canvas` (including `GameCanvas` / Nokia `FullCanvas` inheritance via `class_loader.find_method`)
    ///   overrides at least one of `pointerPressed(II)V`, `pointerReleased(II)V`, `pointerDragged(II)V`
    ///   with a non-empty body (`instructions.len() > 1`).
    ///
    /// Returns `false` for keypad-only games where the frontend can safely map screen taps to softkeys/FIRE.
    pub fn canvas_handles_pointer(&self) -> bool {
        if self.context.command_menu_open {
            return true;
        }
        let Some(disp_id) = self.context.current_displayable else {
            return false;
        };
        if self.context.lists.contains_key(&disp_id)
            || self.context.forms.contains_key(&disp_id)
            || self.context.text_boxes.contains_key(&disp_id)
        {
            return true;
        }
        let Some(ObjectData::Instance(inst)) = self.heap.get(disp_id) else {
            return false;
        };
        let cls = inst.class_name.as_str();
        if matches!(
            cls,
            "javax/microedition/lcdui/List"
                | "javax/microedition/lcdui/Form"
                | "javax/microedition/lcdui/Alert"
                | "javax/microedition/lcdui/TextBox"
        ) || self
            .class_loader
            .is_instance_of(cls, "javax/microedition/lcdui/List")
            || self
                .class_loader
                .is_instance_of(cls, "javax/microedition/lcdui/Form")
            || self
                .class_loader
                .is_instance_of(cls, "javax/microedition/lcdui/Alert")
            || self
                .class_loader
                .is_instance_of(cls, "javax/microedition/lcdui/TextBox")
        {
            return true;
        }
        if self.is_native_softkey_bar_visible(disp_id, cls) {
            return true;
        }
        for method_name in ["pointerPressed", "pointerReleased", "pointerDragged"] {
            if let Some(m) = self.class_loader.find_method(cls, method_name, "(II)V") {
                if m.instructions.len() > 1 {
                    return true;
                }
            }
        }
        false
    }

    /// Resolves current live left/right softkey labels:
    /// 1. Native MIDP `Command`s (or active system Command Menu `Select`/`Cancel`),
    /// 2. Fallback to lightweight bottom-strip `drawString`/`drawSubstring`/`drawChars` capture,
    /// 3. Empty string (frontend renders default `LS`/`RS`).
    pub fn get_live_softkeys(&self) -> (String, String) {
        if self.context.command_menu_open {
            return ("Select".to_string(), "Cancel".to_string());
        }

        let mut native_left: Option<String> = None;
        let mut native_right: Option<String> = None;

        if let Some(disp_id) = self.context.current_displayable {
            let command_label = |cmd: ObjectId| -> Option<String> {
                let label = self.heap.get_field(cmd, "label");
                if let Ok(Some(str_id)) = label.as_object() {
                    self.heap
                        .get_string_utf8(str_id)
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                } else {
                    None
                }
            };

            if self.context.has_command_menu(disp_id) {
                native_left = Some("Menu".to_string());
                native_right = self
                    .context
                    .get_menu_soft2_command(disp_id, &self.heap)
                    .and_then(command_label);
            } else {
                let (soft1_cmd, soft2_cmd) = self.context.get_soft_commands(disp_id, &self.heap);
                native_left = soft1_cmd.and_then(command_label);
                native_right = soft2_cmd.and_then(command_label);
            }
        }

        let (captured_left, captured_right) = self.context.live_captured_softkeys();
        let left = native_left
            .or_else(|| captured_left.map(str::to_string))
            .unwrap_or_default();
        let right = native_right
            .or_else(|| captured_right.map(str::to_string))
            .unwrap_or_default();
        (left, right)
    }

    /// Renders standard LCDUI softkey bar for non-FullCanvas displayables.
    pub fn render_softkey_bar(&mut self) {
        self.context.commit_bottom_softkeys_on_frame_end();

        let disp_id = match self.context.current_displayable {
            Some(id) => id,
            None => return,
        };

        let cls = if let Some(ObjectData::Instance(inst)) = self.heap.get(disp_id) {
            inst.class_name.clone()
        } else {
            return;
        };

        if !self.is_native_softkey_bar_visible(disp_id, &cls) {
            return;
        }

        let has_menu = self.context.has_command_menu(disp_id);
        let (soft1_cmd, soft2_cmd) = self.context.get_soft_commands(disp_id, &self.heap);

        let w = self.context.screen_width as usize;
        let h = self.context.screen_height as usize;
        let bar_h = self.context.softkey_bar_height() as usize;
        if h <= bar_h {
            return;
        }

        let bar_start = h - bar_h;
        // Dark bar background (0xFF1A2634)
        for y in bar_start..h {
            for x in 0..w {
                self.context.framebuffer[y * w + x] = 0xFF1A2634;
            }
        }
        // Top border line (0xFF3A4E66)
        for x in 0..w {
            self.context.framebuffer[bar_start * w + x] = 0xFF3A4E66;
        }

        let prev_color = self.context.graphics.current_color;
        self.context.graphics.current_color = 0xFFFFFFFF;

        let command_label = |heap: &j2me_core::heap::Heap, cmd: ObjectId| -> Option<String> {
            let label = heap.get_field(cmd, "label");
            if let Ok(Some(str_id)) = label.as_object() {
                heap.get_string_utf8(str_id)
            } else {
                None
            }
        };

        let left_label: Option<String> = if self.context.command_menu_open {
            Some("Select".to_string())
        } else if has_menu {
            Some("Menu".to_string())
        } else {
            soft1_cmd.and_then(|c| command_label(&self.heap, c))
        };

        let right_label: Option<String> = if self.context.command_menu_open {
            Some("Cancel".to_string())
        } else if has_menu {
            self.context
                .get_menu_soft2_command(disp_id, &self.heap)
                .and_then(|c| command_label(&self.heap, c))
        } else {
            soft2_cmd.and_then(|c| command_label(&self.heap, c))
        };

        // Render soft1 label on the left
        if let Some(s) = left_label {
            self.context.graphics.draw_string(
                &mut self.context.framebuffer,
                &s,
                4,
                (bar_start + 4) as i32,
                0,
            );
        }

        // Render soft2 label on the right
        if let Some(s) = right_label {
            let text_w = self.context.graphics.font.string_width(&s);
            let x = (w as i32) - text_w - 4;
            self.context.graphics.draw_string(
                &mut self.context.framebuffer,
                &s,
                x.max(4),
                (bar_start + 4) as i32,
                0,
            );
        }

        if self.context.command_menu_open {
            self.render_command_menu_overlay(disp_id, bar_start);
        }

        self.context.graphics.current_color = prev_color;
    }

    fn command_menu_items(&self, disp_id: ObjectId) -> Vec<ObjectId> {
        let soft2_neg = self.context.get_menu_soft2_command(disp_id, &self.heap);
        let Some(entry) = self.context.displayable_commands.get(&disp_id) else {
            return Vec::new();
        };
        let mut items: Vec<ObjectId> = entry
            .commands
            .iter()
            .copied()
            .filter(|&c| Some(c) != soft2_neg)
            .collect();
        if items.is_empty() {
            items = entry.commands.clone();
        }
        items
    }

    fn render_command_menu_overlay(&mut self, disp_id: ObjectId, bar_start: usize) {
        let items = self.command_menu_items(disp_id);
        if items.is_empty() {
            self.context.command_menu_open = false;
            return;
        }
        let w = self.context.screen_width as usize;
        let row_h = (self.context.graphics.font.get_height() as usize).max(12) + 4;
        let max_rows = (bar_start.saturating_sub(8) / row_h).max(1);
        let visible_count = items.len().min(max_rows);
        let selected = self.context.command_menu_index.min(items.len() - 1);
        let scroll = if selected >= visible_count {
            selected - visible_count + 1
        } else {
            0
        };

        let mut max_text_w = 48i32;
        let mut labels = Vec::with_capacity(visible_count);
        for &cmd in items.iter().skip(scroll).take(visible_count) {
            let s = self
                .heap
                .get_field(cmd, "label")
                .as_object()
                .ok()
                .flatten()
                .and_then(|sid| self.heap.get_string_utf8(sid))
                .unwrap_or_else(|| "Command".to_string());
            max_text_w = max_text_w.max(self.context.graphics.font.string_width(&s));
            labels.push(s);
        }

        let box_w = ((max_text_w + 14) as usize).min(w.saturating_sub(8)).max(40);
        let box_h = visible_count * row_h + 4;
        let box_x = 2usize;
        let box_y = bar_start.saturating_sub(box_h);

        // Background + border
        for y in box_y..(box_y + box_h).min(bar_start) {
            for x in box_x..(box_x + box_w).min(w) {
                let is_border =
                    y == box_y || y + 1 == box_y + box_h || x == box_x || x + 1 == box_x + box_w;
                self.context.framebuffer[y * w + x] =
                    if is_border { 0xFF6B8BAE } else { 0xFF141E2B };
            }
        }

        for (i, label) in labels.iter().enumerate() {
            let item_idx = scroll + i;
            let ry = box_y + 2 + i * row_h;
            if item_idx == selected {
                for y in ry..(ry + row_h).min(bar_start) {
                    for x in (box_x + 1)..(box_x + box_w - 1).min(w) {
                        self.context.framebuffer[y * w + x] = 0xFF2E5A88;
                    }
                }
            }
            self.context.graphics.current_color = 0xFFFFFFFF;
            self.context.graphics.draw_string(
                &mut self.context.framebuffer,
                label,
                (box_x + 6) as i32,
                (ry + 2) as i32,
                0,
            );
        }
    }

    pub fn dispatch_command(&mut self, displayable: ObjectId, cmd_id: ObjectId) -> bool {
        if let Some(listener_id) = self
            .context
            .displayable_commands
            .get(&displayable)
            .and_then(|e| e.listener)
        {
            if let Some(ObjectData::Instance(l_inst)) = self.heap.get(listener_id) {
                let l_cls = l_inst.class_name.clone();
                if let Some(ca_m) = self.class_loader.find_method(
                    &l_cls,
                    "commandAction",
                    "(Ljavax/microedition/lcdui/Command;Ljavax/microedition/lcdui/Displayable;)V",
                ) {
                    let mut ca_frame = Frame::new(
                        l_cls,
                        "commandAction".to_string(),
                        "(Ljavax/microedition/lcdui/Command;Ljavax/microedition/lcdui/Displayable;)V"
                            .to_string(),
                        Arc::clone(&ca_m.instructions),
                        ca_m.max_locals,
                        ca_m.max_stack,
                        ca_m.exception_table.clone(),
                        Arc::clone(&ca_m.pc_map),
                    )
                    .with_method_id(ca_m.method_id);
                    if ca_m.is_synchronized() {
                        ca_frame.sync_monitor = Some(listener_id);
                    }
                    ca_frame.set_local(0, JavaValue::Object(Some(listener_id)));
                    ca_frame.set_local(1, JavaValue::Object(Some(cmd_id)));
                    ca_frame.set_local(2, JavaValue::Object(Some(displayable)));
                    self.scheduler
                        .spawn(UI_DISPATCHER_THREAD, ca_frame, None);
                    self.context.input_affected_game_state = true;
                    return true;
                }
            }
        }
        false
    }

    pub fn render_list(&mut self, disp_id: ObjectId) {
        let list = match self.context.lists.get(&disp_id) {
            Some(l) => l.clone(),
            None => return,
        };
        let w = self.context.screen_width as i32;
        let h = self.context.screen_height as i32;
        if w <= 0 || h <= 0 {
            return;
        }

        // Dark background 0xFF1E293B
        for px in self.context.framebuffer.iter_mut() {
            *px = 0xFF1E293B;
        }

        let title_h = LIST_TITLE_H;
        let orig_color = self.context.graphics.current_color;
        self.context.graphics.current_color = 0xFF0F172A;
        self.context
            .graphics
            .fill_rect(&mut self.context.framebuffer, 0, 0, w, title_h);

        self.context.graphics.current_color = 0xFFFFFFFF;
        let title_str = if list.title.is_empty() {
            "Select"
        } else {
            &list.title
        };
        self.context
            .graphics
            .draw_string(&mut self.context.framebuffer, title_str, 8, 4, 0);

        self.context.graphics.current_color = 0xFF334155;
        self.context.graphics.draw_line(
            &mut self.context.framebuffer,
            0,
            title_h - 1,
            w,
            title_h - 1,
        );

        let item_h = LIST_ITEM_H;
        let start_y = LIST_START_Y;
        let sb_h = self.context.softkey_bar_height() as i32;
        let visible_items = ((h - title_h - sb_h) / item_h).max(1);
        let scroll_top = list_scroll_top(list.selected_index, h, sb_h);

        for i in 0..visible_items {
            let item_idx = (scroll_top + i) as usize;
            if item_idx >= list.elements.len() {
                break;
            }
            let item = &list.elements[item_idx];
            let item_y = start_y + i * item_h;
            let is_sel = item_idx as i32 == list.selected_index;

            if is_sel {
                self.context.graphics.current_color = 0xFF2563EB;
                self.context.graphics.fill_round_rect(
                    &mut self.context.framebuffer,
                    4,
                    item_y,
                    w - 8,
                    item_h - 2,
                    4,
                    4,
                );
                self.context.graphics.current_color = 0xFFFFFFFF;
            } else {
                self.context.graphics.current_color = 0xFFE2E8F0;
            }

            let prefix = match list.list_type {
                1 => {
                    if item.selected {
                        "(*) "
                    } else {
                        "( ) "
                    }
                }
                2 => {
                    if item.selected {
                        "[X] "
                    } else {
                        "[ ] "
                    }
                }
                _ => {
                    if is_sel {
                        "> "
                    } else {
                        "  "
                    }
                }
            };
            let label = format!("{}{}", prefix, item.string_part);
            self.context.graphics.draw_string(
                &mut self.context.framebuffer,
                &label,
                10,
                item_y + 4,
                0,
            );
        }

        self.context.graphics.current_color = orig_color;
        self.context.screen_dirty = true;
    }

    pub fn render_text_box(&mut self, disp_id: ObjectId) {
        let tb = match self.context.text_boxes.get(&disp_id) {
            Some(t) => t.clone(),
            None => return,
        };
        let w = self.context.screen_width as i32;
        let h = self.context.screen_height as i32;
        if w <= 0 || h <= 0 {
            return;
        }

        for px in self.context.framebuffer.iter_mut() {
            *px = 0xFF1E293B;
        }

        let title_h = 24i32;
        let orig_color = self.context.graphics.current_color;
        self.context.graphics.current_color = 0xFF0F172A;
        self.context
            .graphics
            .fill_rect(&mut self.context.framebuffer, 0, 0, w, title_h);

        self.context.graphics.current_color = 0xFFFFFFFF;
        let title_str = if tb.title.is_empty() {
            "Edit"
        } else {
            &tb.title
        };
        self.context
            .graphics
            .draw_string(&mut self.context.framebuffer, title_str, 8, 4, 0);

        self.context.graphics.current_color = 0xFF334155;
        self.context.graphics.draw_line(
            &mut self.context.framebuffer,
            0,
            title_h - 1,
            w,
            title_h - 1,
        );

        let box_y = title_h + 8;
        let box_h = (h - box_y - 28).max(40);
        self.context.graphics.current_color = 0xFF0F172A;
        self.context.graphics.fill_round_rect(
            &mut self.context.framebuffer,
            8,
            box_y,
            w - 16,
            box_h,
            6,
            6,
        );
        self.context.graphics.current_color = 0xFF475569;
        self.context.graphics.draw_round_rect(
            &mut self.context.framebuffer,
            8,
            box_y,
            w - 16,
            box_h,
            6,
            6,
        );

        self.context.graphics.current_color = 0xFFFFFFFF;
        let display_text = if tb.text.is_empty() {
            "|"
        } else {
            &tb.text
        };
        self.context.graphics.draw_string(
            &mut self.context.framebuffer,
            display_text,
            14,
            box_y + 8,
            0,
        );

        self.context.graphics.current_color = orig_color;
        self.context.screen_dirty = true;
    }

    pub fn render_form(&mut self, disp_id: ObjectId) {
        let form = match self.context.forms.get(&disp_id) {
            Some(f) => f.clone(),
            None => return,
        };
        let w = self.context.screen_width as i32;
        let h = self.context.screen_height as i32;
        if w <= 0 || h <= 0 {
            return;
        }

        // Dark background 0xFF1E293B
        for px in self.context.framebuffer.iter_mut() {
            *px = 0xFF1E293B;
        }

        let title_h = 24i32;
        let orig_color = self.context.graphics.current_color;
        self.context.graphics.current_color = 0xFF0F172A;
        self.context
            .graphics
            .fill_rect(&mut self.context.framebuffer, 0, 0, w, title_h);

        self.context.graphics.current_color = 0xFFFFFFFF;
        let title_str = if form.title.is_empty() {
            "Form"
        } else {
            &form.title
        };
        self.context
            .graphics
            .draw_string(&mut self.context.framebuffer, title_str, 8, 4, 0);

        self.context.graphics.current_color = 0xFF334155;
        self.context.graphics.draw_line(
            &mut self.context.framebuffer,
            0,
            title_h - 1,
            w,
            title_h - 1,
        );

        let mut cur_y = title_h + 8;
        for &item_id in &form.items {
            if cur_y >= h - 28 {
                break;
            }
            if let Some(si) = self.context.string_items.get(&item_id).cloned() {
                if let Some(ref label) = si.label {
                    self.context.graphics.current_color = 0xFF38BDF8; // cyan accent
                    self.context
                        .graphics
                        .draw_string(&mut self.context.framebuffer, label, 8, cur_y, 0);
                    cur_y += 16;
                }
                if let Some(ref text) = si.text {
                    self.context.graphics.current_color = 0xFFE2E8F0; // light gray
                    self.context
                        .graphics
                        .draw_string(&mut self.context.framebuffer, text, 8, cur_y, 0);
                    cur_y += 18;
                }
                cur_y += 4;
            } else if let Some(tf) = self.context.text_boxes.get(&item_id).cloned() {
                if !tf.title.is_empty() {
                    self.context.graphics.current_color = 0xFF38BDF8;
                    self.context.graphics.draw_string(
                        &mut self.context.framebuffer,
                        &tf.title,
                        8,
                        cur_y,
                        0,
                    );
                    cur_y += 14;
                }
                self.context.graphics.current_color = 0xFF0F172A;
                self.context.graphics.fill_round_rect(
                    &mut self.context.framebuffer,
                    8,
                    cur_y,
                    w - 16,
                    20,
                    4,
                    4,
                );
                self.context.graphics.current_color = 0xFF475569;
                self.context.graphics.draw_round_rect(
                    &mut self.context.framebuffer,
                    8,
                    cur_y,
                    w - 16,
                    20,
                    4,
                    4,
                );
                self.context.graphics.current_color = 0xFFFFFFFF;
                self.context.graphics.draw_string(
                    &mut self.context.framebuffer,
                    &tf.text,
                    12,
                    cur_y + 4,
                    0,
                );
                cur_y += 26;
            } else if let Some(cg) = self.context.lists.get(&item_id).cloned() {
                if !cg.title.is_empty() {
                    self.context.graphics.current_color = 0xFF38BDF8;
                    self.context.graphics.draw_string(
                        &mut self.context.framebuffer,
                        &cg.title,
                        8,
                        cur_y,
                        0,
                    );
                    cur_y += 14;
                }
                for (idx, elem) in cg.elements.iter().enumerate() {
                    if cur_y >= h - 28 {
                        break;
                    }
                    let is_sel = idx as i32 == cg.selected_index || elem.selected;
                    let prefix = if cg.list_type == 2 {
                        if elem.selected { "[X] " } else { "[ ] " }
                    } else if is_sel {
                        "(*) "
                    } else {
                        "( ) "
                    };
                    let line = format!("{}{}", prefix, elem.string_part);
                    self.context.graphics.current_color = if is_sel {
                        0xFFFFFFFF
                    } else {
                        0xFFCBD5E1
                    };
                    self.context.graphics.draw_string(
                        &mut self.context.framebuffer,
                        &line,
                        12,
                        cur_y,
                        0,
                    );
                    cur_y += 16;
                }
                cur_y += 4;
            } else if let Some(ObjectData::Instance(inst)) = self.heap.get(item_id).cloned() {
                if inst.class_name == "javax/microedition/lcdui/Gauge"
                    || self
                        .class_loader
                        .is_instance_of(&inst.class_name, "javax/microedition/lcdui/Gauge")
                {
                    let label_str = inst
                        .fields
                        .get("label")
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|sid| self.heap.get_string_utf8(sid))
                        .unwrap_or_default();
                    let val = inst
                        .fields
                        .get("value")
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(0)
                        .max(0);
                    let max_val = inst
                        .fields
                        .get("maxValue")
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(100)
                        .max(1);
                    if !label_str.is_empty() {
                        self.context.graphics.current_color = 0xFF38BDF8;
                        self.context.graphics.draw_string(
                            &mut self.context.framebuffer,
                            &label_str,
                            8,
                            cur_y,
                            0,
                        );
                        cur_y += 14;
                    }
                    let bar_w = (w - 16).max(20);
                    let fill_w = ((bar_w as i64 * val.min(max_val) as i64) / max_val as i64) as i32;
                    self.context.graphics.current_color = 0xFF0F172A;
                    self.context
                        .graphics
                        .fill_rect(&mut self.context.framebuffer, 8, cur_y, bar_w, 12);
                    if fill_w > 0 {
                        self.context.graphics.current_color = 0xFF38BDF8;
                        self.context.graphics.fill_rect(
                            &mut self.context.framebuffer,
                            8,
                            cur_y,
                            fill_w,
                            12,
                        );
                    }
                    self.context.graphics.current_color = 0xFF475569;
                    self.context
                        .graphics
                        .draw_rect(&mut self.context.framebuffer, 8, cur_y, bar_w, 12);
                    cur_y += 18;
                } else if inst.class_name == "javax/microedition/lcdui/ImageItem"
                    || self
                        .class_loader
                        .is_instance_of(&inst.class_name, "javax/microedition/lcdui/ImageItem")
                {
                    if let Some(img_id) = inst
                        .fields
                        .get("image")
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                    {
                        if let Some(img) = self.context.images.get(&img_id).cloned() {
                            self.context.graphics.draw_image(
                                &mut self.context.framebuffer,
                                &img,
                                8,
                                cur_y,
                                0,
                            );
                            cur_y += img.height + 6;
                        }
                    }
                }
            }
        }

        self.context.graphics.current_color = orig_color;
        self.context.screen_dirty = true;
    }

    pub fn render_alert(&mut self, disp_id: ObjectId) {
        let w = self.context.screen_width as i32;
        let h = self.context.screen_height as i32;
        if w <= 0 || h <= 0 {
            return;
        }
        let title = self
            .heap
            .get_field(disp_id, "title")
            .as_object()
            .ok()
            .flatten()
            .and_then(|sid| self.heap.get_string_utf8(sid))
            .unwrap_or_else(|| "Alert".to_string());
        let text = self
            .heap
            .get_field(disp_id, "text")
            .as_object()
            .ok()
            .flatten()
            .and_then(|sid| self.heap.get_string_utf8(sid))
            .unwrap_or_default();

        for px in self.context.framebuffer.iter_mut() {
            *px = 0xFF1E293B;
        }
        let orig_color = self.context.graphics.current_color;
        self.context.graphics.current_color = 0xFF0F172A;
        self.context
            .graphics
            .fill_rect(&mut self.context.framebuffer, 0, 0, w, 24);
        self.context.graphics.current_color = 0xFFFACC15;
        self.context
            .graphics
            .draw_string(&mut self.context.framebuffer, &title, 8, 4, 0);

        let mut cur_y = 36;
        if let Some(img_id) = self
            .heap
            .get_field(disp_id, "image")
            .as_object()
            .ok()
            .flatten()
        {
            if let Some(img) = self.context.images.get(&img_id).cloned() {
                self.context.graphics.draw_image(
                    &mut self.context.framebuffer,
                    &img,
                    (w - img.width).max(8) / 2,
                    cur_y,
                    0,
                );
                cur_y += img.height + 10;
            }
        }
        self.context.graphics.current_color = 0xFFFFFFFF;
        if !text.is_empty() {
            let max_chars = ((w - 16) / 8).max(8) as usize;
            let mut line = String::new();
            for ch in text.chars() {
                if ch == '\n' || line.chars().count() >= max_chars {
                    self.context.graphics.draw_string(
                        &mut self.context.framebuffer,
                        &line,
                        8,
                        cur_y,
                        0,
                    );
                    cur_y += 14;
                    line.clear();
                    if ch != '\n' {
                        line.push(ch);
                    }
                } else {
                    line.push(ch);
                }
            }
            if !line.is_empty() {
                self.context
                    .graphics
                    .draw_string(&mut self.context.framebuffer, &line, 8, cur_y, 0);
            }
        }
        self.context.graphics.current_color = orig_color;
        self.context.screen_dirty = true;
    }

    /// sequentially on this dispatch loop.
    pub fn dispatch_ui(&mut self) {
        // Enqueue newly arrived key events if a Displayable is active
        while let Some(event) = self.input.next_event() {
            self.context
                .set_key(event.key, event.action != crate::input::KeyAction::Released);
            if let Some(disp_id) = self.context.current_displayable {
                self.context
                    .ui_queue
                    .post_key(event.key, event.action, disp_id);
            }
        }

        // If a UI event handler is currently active, wait for it to finish
        if self
            .scheduler
            .threads
            .iter()
            .any(|t| t.name == UI_DISPATCHER_THREAD && !matches!(t.state, ThreadState::Terminated))
        {
            return;
        }

        // Pop next event from FIFO queue
        let mut deferred_keys = 0usize;
        while let Some(event) = self.context.ui_queue.pop_next() {
            match event {
                UiEvent::CallSerially(r_id) => {
                    if self.context.call_serially_executed_this_tick.contains(&r_id) {
                        self.context.deferred_call_serially.push(r_id);
                        continue;
                    }
                    if let Some(ObjectData::Instance(inst)) = self.heap.get(r_id) {
                        let r_cls = inst.class_name.clone();
                        if let Some(run_m) = self.class_loader.find_method(&r_cls, "run", "()V") {
                            self.context.call_serially_executed_this_tick.insert(r_id);
                            let mut run_frame = Frame::new(
                                r_cls,
                                "run".to_string(),
                                "()V".to_string(),
                                Arc::clone(&run_m.instructions),
                                run_m.max_locals,
                                run_m.max_stack,
                                run_m.exception_table.clone(),
                                Arc::clone(&run_m.pc_map),
                            )
                            .with_method_id(run_m.method_id);
                            if run_m.is_synchronized() {
                                run_frame.sync_monitor = Some(r_id);
                            }
                            run_frame.set_local(0, JavaValue::Object(Some(r_id)));
                            self.scheduler
                                .spawn(UI_DISPATCHER_THREAD, run_frame, None);
                            return;
                        }
                    }
                }
                UiEvent::Paint(disp_id) => {
                    // Prevent concurrent re-entrant paint dispatch across threads
                    if self
                        .scheduler
                        .threads
                        .iter()
                        .any(|t| t.call_stack.iter().any(|f| f.method_name == "paint"))
                    {
                        self.context.ui_queue.coalesced += 1;
                        self.context.ui_queue.coalesced_repaints += 1;
                        return;
                    }
                    // Throttle asynchronous repaints to max_repaints_per_tick per display tick
                    if self.context.repaints_this_tick >= self.max_repaints_per_tick {
                        self.context.ui_queue.defer_paint(disp_id);
                        return;
                    }
                    self.context.repaint_requested = false;
                    if let Some(ObjectData::Instance(inst)) = self.heap.get(disp_id) {
                        let cls = inst.class_name.clone();
                        if let Some(paint_m) = self.class_loader.find_method(
                            &cls,
                            "paint",
                            "(Ljavax/microedition/lcdui/Graphics;)V",
                        ) {
                            let g_id = self
                                .heap
                                .alloc_instance("javax/microedition/lcdui/Graphics");
                            self.context.get_or_create_graphics(
                                g_id,
                                crate::bridge::context::GraphicsTarget::Display,
                            );
                            let mut paint_frame = Frame::new(
                                cls,
                                "paint".to_string(),
                                "(Ljavax/microedition/lcdui/Graphics;)V".to_string(),
                                Arc::clone(&paint_m.instructions),
                                paint_m.max_locals,
                                paint_m.max_stack,
                                paint_m.exception_table.clone(),
                                Arc::clone(&paint_m.pc_map),
                            )
                            .with_method_id(paint_m.method_id);
                            if paint_m.is_synchronized() {
                                paint_frame.sync_monitor = Some(disp_id);
                            }
                            paint_frame.set_local(0, JavaValue::Object(Some(disp_id)));
                            paint_frame.set_local(1, JavaValue::Object(Some(g_id)));
                            self.context.reset_bottom_softkeys();
                            self.context.paint_calls_count += 1;
                            self.context.repaints_this_tick += 1;
                            self.scheduler
                                .spawn(UI_DISPATCHER_THREAD, paint_frame, None);
                            return;
                        } else if let Some(src_buf) =
                            self.context.game_canvas_buffers.get(&disp_id)
                        {
                            // JSR-118 GameCanvas.paint(Graphics): default implementation blits
                            // the off-screen buffer to the display when paint() is not overridden.
                            if src_buf.len() == self.context.framebuffer.len() {
                                self.context.framebuffer.copy_from_slice(src_buf);
                                self.context.screen_dirty = true;
                                self.context.paint_calls_count += 1;
                                self.context.repaints_this_tick += 1;
                            }
                            return;
                        }
                    }
                }
                UiEvent::Key {
                    key,
                    action,
                    displayable,
                } => {
                    if self.context.ui_queue.has_pending_show_notify(displayable) {
                        self.context.ui_queue.delivered =
                            self.context.ui_queue.delivered.saturating_sub(1);
                        if self.context.ui_queue.post_key(key, action, displayable) {
                            self.context.ui_queue.posted =
                                self.context.ui_queue.posted.saturating_sub(1);
                        }
                        if deferred_keys < crate::ui::MAX_KEY_QUEUE {
                            deferred_keys += 1;
                            continue;
                        }
                        return;
                    }
                    self.context
                        .set_key(key, action != crate::input::KeyAction::Released);

                    // Handle active MIDP system Command Menu overlay
                    if self.context.command_menu_open {
                        if action == crate::input::KeyAction::Pressed {
                            let items = self.command_menu_items(displayable);
                            if items.is_empty() {
                                self.context.command_menu_open = false;
                                self.context.screen_dirty = true;
                                return;
                            }
                            if key == -1 || key == 50 {
                                // UP / '2'
                                self.context.command_menu_index =
                                    if self.context.command_menu_index == 0 {
                                        items.len() - 1
                                    } else {
                                        self.context.command_menu_index - 1
                                    };
                                self.context.screen_dirty = true;
                                self.context.input_affected_game_state = true;
                            } else if key == -2 || key == 56 {
                                // DOWN / '8'
                                self.context.command_menu_index =
                                    (self.context.command_menu_index + 1) % items.len();
                                self.context.screen_dirty = true;
                                self.context.input_affected_game_state = true;
                            } else if matches!(key, -5 | 53 | -6 | -21 | 10 | 13) {
                                // FIRE / '5' / Soft1 / Enter -> Select
                                let idx = self.context.command_menu_index.min(items.len() - 1);
                                let cmd_id = items[idx];
                                self.context.command_menu_open = false;
                                self.context.screen_dirty = true;
                                self.context.ui_queue.request_repaint(displayable);
                                self.dispatch_command(displayable, cmd_id);
                            } else if matches!(key, -7 | -22 | 8 | 27) {
                                // Soft2 / Back / Escape -> Cancel
                                self.context.command_menu_open = false;
                                self.context.screen_dirty = true;
                                self.context.ui_queue.request_repaint(displayable);
                                self.context.input_affected_game_state = true;
                            }
                        }
                        return;
                    }

                    // MIDP 2.0 Command action dispatch for Soft1 (-6, -21) and Soft2 (-7, -22)
                    if (key == -6 || key == -7 || key == -21 || key == -22)
                        && action == crate::input::KeyAction::Pressed
                    {
                        let is_soft1 = key == -6 || key == -21;
                        if self.context.has_command_menu(displayable) {
                            if is_soft1 {
                                self.context.command_menu_open = true;
                                self.context.command_menu_index = 0;
                                self.context.screen_dirty = true;
                                self.context.input_affected_game_state = true;
                                return;
                            } else if let Some(cmd_id) =
                                self.context.get_menu_soft2_command(displayable, &self.heap)
                            {
                                if self.dispatch_command(displayable, cmd_id) {
                                    return;
                                }
                            }
                        } else {
                            let (soft1, soft2) =
                                self.context.get_soft_commands(displayable, &self.heap);
                            let target_cmd = if is_soft1 { soft1 } else { soft2 };
                            if let Some(cmd_id) = target_cmd {
                                if self.dispatch_command(displayable, cmd_id) {
                                    return;
                                }
                            }
                        }
                    }

                    // Keypad handling for active List / TextBox
                    if action == crate::input::KeyAction::Pressed {
                        if let Some(list) = self.context.lists.get_mut(&displayable) {
                            if key == -1 {
                                // UP
                                list.selected_index = (list.selected_index - 1).max(0);
                                self.context.screen_dirty = true;
                                self.context.input_affected_game_state = true;
                                return;
                            } else if key == -2 {
                                // DOWN
                                list.selected_index = (list.selected_index + 1)
                                    .min((list.elements.len() as i32 - 1).max(0));
                                self.context.screen_dirty = true;
                                self.context.input_affected_game_state = true;
                                return;
                            } else if key == -5 || key == 53 {
                                // FIRE or 5
                                self.context.input_affected_game_state = true;
                                let idx = list.selected_index as usize;
                                if list.list_type == 3 {
                                    // IMPLICIT: dispatch select_command or canonical List.SELECT_COMMAND
                                    let select_cmd = list.select_command.unwrap_or_else(|| {
                                        self.class_loader
                                            .get_static_with_heap(
                                                &mut self.heap,
                                                "javax/microedition/lcdui/List",
                                                "SELECT_COMMAND",
                                                "Ljavax/microedition/lcdui/Command;",
                                            )
                                            .as_object()
                                            .ok()
                                            .flatten()
                                            .unwrap_or(ObjectId(0))
                                    });
                                    if self.dispatch_command(displayable, select_cmd) {
                                        return;
                                    }
                                } else if list.list_type == 2 {
                                    // MULTIPLE
                                    if idx < list.elements.len() {
                                        list.elements[idx].selected = !list.elements[idx].selected;
                                        self.context.screen_dirty = true;
                                        return;
                                    }
                                } else if list.list_type == 1 {
                                    // EXCLUSIVE
                                    for (i, elem) in list.elements.iter_mut().enumerate() {
                                        elem.selected = i == idx;
                                    }
                                    self.context.screen_dirty = true;
                                    return;
                                }
                            }
                        } else if let Some(tb) = self.context.text_boxes.get_mut(&displayable) {
                            let max_len = tb.max_size.max(256) as usize;
                            if key == -8 || key == 8 || key == 127 {
                                // CLEAR / Backspace
                                tb.text.pop();
                                tb.caret_position = tb.text.len() as i32;
                                self.context.screen_dirty = true;
                                self.context.input_affected_game_state = true;
                                return;
                            } else if (32..=126).contains(&key) && tb.text.chars().count() < max_len
                            {
                                tb.text.push((key as u8) as char);
                                tb.caret_position = tb.text.len() as i32;
                                self.context.screen_dirty = true;
                                self.context.input_affected_game_state = true;
                                return;
                            }
                        } else {
                            // Dismiss Alert to next_displayable on FIRE / Softkey press
                            let is_alert = self
                                .heap
                                .get(displayable)
                                .and_then(|o| match o {
                                    ObjectData::Instance(i) => Some(
                                        i.class_name == "javax/microedition/lcdui/Alert"
                                            || self.class_loader.is_instance_of(
                                                &i.class_name,
                                                "javax/microedition/lcdui/Alert",
                                            ),
                                    ),
                                    _ => None,
                                })
                                .unwrap_or(false);
                            if is_alert && matches!(key, -5 | -6 | -7 | -21 | -22 | 53) {
                                if let Some(next_disp) = self
                                    .heap
                                    .get_field(displayable, "__next_displayable")
                                    .as_object()
                                    .ok()
                                    .flatten()
                                {
                                    self.context.current_displayable = Some(next_disp);
                                    self.context.reset_bottom_softkeys();
                                    if let Some(wb) = self.context.whitebox.as_mut() {
                                        wb.clear_frame_texts();
                                    }
                                    self.context
                                        .ui_queue
                                        .canvas_changed(Some(displayable), Some(next_disp));
                                    self.context.request_repaint(next_disp);
                                    self.context.screen_dirty = true;
                                    self.context.input_affected_game_state = true;
                                    return;
                                }
                            }
                        }
                    }

                    let is_suppressed = self
                        .context
                        .game_canvas_suppress_keys
                        .get(&displayable)
                        .copied()
                        .unwrap_or(self.context.suppress_key_events);

                    // MIDP 2.0: suppressKeyEvents only suppresses keys mapped to game actions.
                    // Device softkeys (-6, -7, -21, -22) and unmapped keys still dispatch.
                    let is_softkey = matches!(key, -6 | -7 | -21 | -22);
                    let is_game_key = !is_softkey && Self::key_to_game_action(key) != 0;
                    let should_suppress = is_suppressed && is_game_key;

                    if !should_suppress {
                        if let Some(ObjectData::Instance(inst)) = self.heap.get(displayable) {
                            let cls = inst.class_name.clone();
                            let method_name = action.method_name();
                            if let Some(key_m) =
                                self.class_loader.find_method(&cls, method_name, "(I)V")
                            {
                                let mut key_frame = Frame::new(
                                    cls.clone(),
                                    method_name.to_string(),
                                    "(I)V".to_string(),
                                    Arc::clone(&key_m.instructions),
                                    key_m.max_locals,
                                    key_m.max_stack,
                                    key_m.exception_table.clone(),
                                    Arc::clone(&key_m.pc_map),
                                )
                                .with_method_id(key_m.method_id);
                                if key_m.is_synchronized() {
                                    key_frame.sync_monitor = Some(displayable);
                                }
                                key_frame.set_local(0, JavaValue::Object(Some(displayable)));
                                key_frame.set_local(1, JavaValue::Int(key));
                                self.scheduler.spawn(
                                    UI_DISPATCHER_THREAD,
                                    key_frame,
                                    None,
                                );
                                self.context.input_affected_game_state = true;
                                return;
                            }
                        }
                    }
                }
                UiEvent::Pointer {
                    action,
                    x,
                    y,
                    displayable,
                } => {
                    // 1. Check softkey bar / command menu hit-test on Press
                    if action == crate::ui::PointerAction::Pressed {
                        let sh = self.context.screen_height as i32;
                        let sw = self.context.screen_width as i32;
                        let bar_h = self.context.softkey_bar_height() as i32;
                        let bar_hit_h = bar_h.max(22);

                        if self.context.command_menu_open {
                            let items = self.command_menu_items(displayable);
                            if y >= sh.saturating_sub(bar_hit_h) {
                                if x < sw / 2 && !items.is_empty() {
                                    let idx = self.context.command_menu_index.min(items.len() - 1);
                                    let cmd_id = items[idx];
                                    self.context.command_menu_open = false;
                                    self.context.screen_dirty = true;
                                    self.context.ui_queue.request_repaint(displayable);
                                    self.dispatch_command(displayable, cmd_id);
                                } else {
                                    self.context.command_menu_open = false;
                                    self.context.screen_dirty = true;
                                    self.context.ui_queue.request_repaint(displayable);
                                }
                                return;
                            }
                            let bar_start = (sh - bar_h).max(0);
                            let row_h = (self.context.graphics.font.get_height()).max(12) + 4;
                            let max_rows = ((bar_start - 8).max(0) / row_h).max(1) as usize;
                            let visible_count = items.len().min(max_rows);
                            let box_h = visible_count as i32 * row_h + 4;
                            let box_y = (bar_start - box_h).max(0);
                            if y >= box_y + 2 && y < bar_start && x >= 2 && x < sw - 6 && !items.is_empty() {
                                let selected = self.context.command_menu_index.min(items.len() - 1);
                                let scroll = if selected >= visible_count {
                                    selected - visible_count + 1
                                } else {
                                    0
                                };
                                let row = ((y - (box_y + 2)) / row_h) as usize;
                                let idx = (scroll + row).min(items.len() - 1);
                                let cmd_id = items[idx];
                                self.context.command_menu_open = false;
                                self.context.screen_dirty = true;
                                self.context.ui_queue.request_repaint(displayable);
                                self.dispatch_command(displayable, cmd_id);
                                return;
                            }
                            self.context.command_menu_open = false;
                            self.context.screen_dirty = true;
                            self.context.ui_queue.request_repaint(displayable);
                            return;
                        }

                        if y >= sh.saturating_sub(bar_hit_h) {
                            let is_soft1 = x < sw / 2;
                            if self.context.has_command_menu(displayable) {
                                if is_soft1 {
                                    self.context.command_menu_open = true;
                                    self.context.command_menu_index = 0;
                                    self.context.screen_dirty = true;
                                    self.context.input_affected_game_state = true;
                                    return;
                                } else if let Some(cmd_id) =
                                    self.context.get_menu_soft2_command(displayable, &self.heap)
                                {
                                    if self.dispatch_command(displayable, cmd_id) {
                                        self.context.input_affected_game_state = true;
                                        return;
                                    }
                                }
                            } else {
                                let (soft1, soft2) =
                                    self.context.get_soft_commands(displayable, &self.heap);
                                let target_cmd = if is_soft1 { soft1 } else { soft2 };
                                if let Some(cmd_id) = target_cmd {
                                    if self.dispatch_command(displayable, cmd_id) {
                                        self.context.input_affected_game_state = true;
                                        return;
                                    }
                                }
                            }
                        }
                        // 2. Touch item selection on LCDUI List
                        if let Some(list) = self.context.lists.get_mut(&displayable) {
                            let list_bottom = sh.saturating_sub(bar_h);
                            if y >= LIST_START_Y && y < list_bottom && !list.elements.is_empty() {
                                let scroll_top = list_scroll_top(list.selected_index, sh, bar_h);
                                let row = (scroll_top + (y - LIST_START_Y) / LIST_ITEM_H)
                                    .clamp(0, list.elements.len() as i32 - 1);
                                list.selected_index = row;
                                self.context.screen_dirty = true;
                                self.context.input_affected_game_state = true;
                            }
                        }
                    }

                    // 3. Dispatch pointerPressed/pointerReleased/pointerDragged(int x, int y) to Canvas
                    if let Some(ObjectData::Instance(inst)) = self.heap.get(displayable) {
                        let cls = inst.class_name.clone();
                        let method_name = action.method_name();
                        if let Some(ptr_m) =
                            self.class_loader.find_method(&cls, method_name, "(II)V")
                        {
                            let mut ptr_frame = Frame::new(
                                cls,
                                method_name.to_string(),
                                "(II)V".to_string(),
                                Arc::clone(&ptr_m.instructions),
                                ptr_m.max_locals,
                                ptr_m.max_stack,
                                ptr_m.exception_table.clone(),
                                Arc::clone(&ptr_m.pc_map),
                            )
                            .with_method_id(ptr_m.method_id);
                            if ptr_m.is_synchronized() {
                                ptr_frame.sync_monitor = Some(displayable);
                            }
                            ptr_frame.set_local(0, JavaValue::Object(Some(displayable)));
                            ptr_frame.set_local(1, JavaValue::Int(x));
                            ptr_frame.set_local(2, JavaValue::Int(y));
                            self.scheduler
                                .spawn(UI_DISPATCHER_THREAD, ptr_frame, None);
                            self.context.input_affected_game_state = true;
                            return;
                        }
                    }
                }
                UiEvent::ShowNotify(disp_id) => {
                    if let Some(ObjectData::Instance(inst)) = self.heap.get(disp_id) {
                        let cls = inst.class_name.clone();
                        if let Some(show_m) =
                            self.class_loader.find_method(&cls, "showNotify", "()V")
                        {
                            let mut show_frame = Frame::new(
                                cls,
                                "showNotify".to_string(),
                                "()V".to_string(),
                                Arc::clone(&show_m.instructions),
                                show_m.max_locals,
                                show_m.max_stack,
                                show_m.exception_table.clone(),
                                Arc::clone(&show_m.pc_map),
                            )
                            .with_method_id(show_m.method_id);
                            if show_m.is_synchronized() {
                                show_frame.sync_monitor = Some(disp_id);
                            }
                            show_frame.set_local(0, JavaValue::Object(Some(disp_id)));
                            self.scheduler
                                .spawn(UI_DISPATCHER_THREAD, show_frame, None);
                            return;
                        }
                    }
                }
                UiEvent::HideNotify(disp_id) => {
                    if let Some(ObjectData::Instance(inst)) = self.heap.get(disp_id) {
                        let cls = inst.class_name.clone();
                        if let Some(hide_m) =
                            self.class_loader.find_method(&cls, "hideNotify", "()V")
                        {
                            let mut hide_frame = Frame::new(
                                cls,
                                "hideNotify".to_string(),
                                "()V".to_string(),
                                Arc::clone(&hide_m.instructions),
                                hide_m.max_locals,
                                hide_m.max_stack,
                                hide_m.exception_table.clone(),
                                Arc::clone(&hide_m.pc_map),
                            )
                            .with_method_id(hide_m.method_id);
                            if hide_m.is_synchronized() {
                                hide_frame.sync_monitor = Some(disp_id);
                            }
                            hide_frame.set_local(0, JavaValue::Object(Some(disp_id)));
                            self.scheduler
                                .spawn(UI_DISPATCHER_THREAD, hide_frame, None);
                            return;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::context::{FormState, ListElement, ListState, StringItemState};
    use crate::input::KeyAction;
    use crate::ui::PointerAction;

    #[test]
    fn key_event_is_not_dropped_when_show_notify_is_pending() {
        let mut emu = J2meEmulator::new(240, 320, 44100);
        let canvas = emu.heap.alloc_instance("javax/microedition/lcdui/Canvas");
        emu.context.current_displayable = Some(canvas);

        // Queue a key event BEFORE ShowNotify for the same displayable
        emu.context.ui_queue.post_key(-5, KeyAction::Pressed, canvas);
        emu.context.ui_queue.post_show_notify(canvas);

        // dispatch_ui rotates Key behind ShowNotify and consumes ShowNotify (Canvas has no showNotify override),
        // then delivers Key without dropping it!
        emu.dispatch_ui();
        assert_eq!(emu.context.ui_queue.len(), 0);
        assert_eq!(emu.context.ui_queue.dropped, 0);
        assert_ne!(emu.context.key_states & (1 << 8), 0, "FIRE key must have been processed");
    }

    #[test]
    fn list_touch_hit_test_matches_render_list_geometry_and_scroll() {
        let mut emu = J2meEmulator::new(240, 320, 44100);
        let list_id = emu.heap.alloc_instance("javax/microedition/lcdui/List");
        emu.context.current_displayable = Some(list_id);
        let elements: Vec<ListElement> = (0..20)
            .map(|i| ListElement {
                string_part: format!("Item {}", i),
                image_part: None,
                selected: false,
            })
            .collect();
        emu.context.lists.insert(
            list_id,
            ListState {
                title: "Long".into(),
                list_type: 3,
                elements,
                selected_index: 15, // scrolled!
                fit_policy: 0,
                select_command: None,
            },
        );

        let sb_h = emu.context.softkey_bar_height() as i32;
        let expected_scroll = list_scroll_top(15, 320, sb_h);
        assert!(expected_scroll > 0);

        // Tap row 2 on screen -> y = LIST_START_Y (28) + 2 * LIST_ITEM_H (24) + 5 = 81
        emu.context
            .ui_queue
            .post_pointer(PointerAction::Pressed, 50, LIST_START_Y + 2 * LIST_ITEM_H + 5, list_id);
        emu.dispatch_ui();

        assert_eq!(
            emu.context.lists.get(&list_id).map(|l| l.selected_index),
            Some(expected_scroll + 2)
        );
    }

    #[test]
    fn render_form_restores_graphics_current_color() {
        let mut emu = J2meEmulator::new(240, 320, 44100);
        let form_id = emu.heap.alloc_instance("javax/microedition/lcdui/Form");
        let si_id = emu.heap.alloc_instance("javax/microedition/lcdui/StringItem");
        emu.context.string_items.insert(
            si_id,
            StringItemState {
                label: Some("Title".into()),
                text: Some("Body".into()),
                appearance_mode: 0,
                font: None,
            },
        );
        emu.context.forms.insert(
            form_id,
            FormState {
                title: "MyForm".into(),
                items: vec![si_id],
            },
        );

        emu.context.graphics.current_color = 0xFF12_3456;
        emu.render_form(form_id);
        assert_eq!(emu.context.graphics.current_color, 0xFF12_3456);
    }

    fn define_test_class(
        emu: &mut J2meEmulator,
        this_class: &str,
        super_class: &str,
        methods: Vec<(&str, &str, Vec<u8>)>,
    ) {
        use j2me_core::classfile::attributes::{AttributeInfo, CodeAttribute};
        use j2me_core::classfile::class_file::{ClassFile, MethodInfo, ACC_PUBLIC};
        use j2me_core::classfile::constant_pool::ConstantPool;

        let method_infos = methods
            .into_iter()
            .map(|(name, desc, code)| MethodInfo {
                access_flags: ACC_PUBLIC,
                name: name.to_string(),
                descriptor: desc.to_string(),
                attributes: vec![AttributeInfo::Code(CodeAttribute {
                    max_stack: 4,
                    max_locals: 4,
                    code,
                    exception_table: Vec::new(),
                    attributes: Vec::new(),
                })],
            })
            .collect();

        emu.class_loader.define_class(ClassFile {
            magic: 0xCAFEBABE,
            minor_version: 0,
            major_version: 47,
            constant_pool: ConstantPool::default(),
            access_flags: ACC_PUBLIC,
            this_class: this_class.to_string(),
            super_class: Some(super_class.to_string()),
            interfaces: Vec::new(),
            fields: Vec::new(),
            methods: method_infos,
            attributes: Vec::new(),
        });
    }

    fn alloc_command(emu: &mut J2meEmulator, label: &str, cmd_type: i32, priority: i32) -> ObjectId {
        let cmd = emu.heap.alloc_instance("javax/microedition/lcdui/Command");
        let label_id = emu.heap.alloc_string(label);
        emu.heap
            .set_field(cmd, "label", JavaValue::Object(Some(label_id)));
        emu.heap
            .set_field(cmd, "commandType", JavaValue::Int(cmd_type));
        emu.heap.set_field(cmd, "priority", JavaValue::Int(priority));
        cmd
    }

    #[test]
    fn canvas_handles_pointer_detects_fullcanvas_and_gamecanvas_inheritance() {
        let mut emu = J2meEmulator::new(240, 320, 44100);
        // No displayable active -> false
        assert!(!emu.canvas_handles_pointer());

        // (a1) Base FullCanvas subclass with non-empty pointerPressed (iload_1; pop; return)
        define_test_class(
            &mut emu,
            "game/BaseFull",
            "com/nokia/mid/ui/FullCanvas",
            vec![("pointerPressed", "(II)V", vec![0x1B, 0x57, 0xB1])],
        );
        // Derived class inherits pointerPressed without overriding it
        define_test_class(&mut emu, "game/ChildFull", "game/BaseFull", vec![]);
        let full_id = emu.heap.alloc_instance("game/ChildFull");
        emu.context.current_displayable = Some(full_id);
        assert!(
            emu.canvas_handles_pointer(),
            "inherited non-empty FullCanvas.pointerPressed must return true"
        );

        // (a2) GameCanvas subclass with non-empty pointerReleased
        define_test_class(
            &mut emu,
            "game/TouchGameCanvas",
            "javax/microedition/lcdui/game/GameCanvas",
            vec![("pointerReleased", "(II)V", vec![0x1C, 0x57, 0xB1])],
        );
        let gc_id = emu.heap.alloc_instance("game/TouchGameCanvas");
        emu.context.current_displayable = Some(gc_id);
        assert!(
            emu.canvas_handles_pointer(),
            "non-empty GameCanvas.pointerReleased must return true"
        );

        // (a3) Canvas subclass with non-empty pointerDragged
        define_test_class(
            &mut emu,
            "game/DragCanvas",
            "javax/microedition/lcdui/Canvas",
            vec![("pointerDragged", "(II)V", vec![0x1B, 0x57, 0xB1])],
        );
        let drag_id = emu.heap.alloc_instance("game/DragCanvas");
        emu.context.current_displayable = Some(drag_id);
        assert!(
            emu.canvas_handles_pointer(),
            "non-empty Canvas.pointerDragged must return true"
        );
    }

    #[test]
    fn canvas_handles_pointer_returns_false_for_empty_stub_and_keypad_canvas() {
        let mut emu = J2meEmulator::new(240, 320, 44100);

        // Empty stub `{}` compiles to a single `return` (0xB1) opcode -> instructions.len() == 1
        define_test_class(
            &mut emu,
            "game/StubFullCanvas",
            "com/nokia/mid/ui/FullCanvas",
            vec![
                ("pointerPressed", "(II)V", vec![0xB1]),
                ("pointerReleased", "(II)V", vec![0xB1]),
                ("pointerDragged", "(II)V", vec![0xB1]),
            ],
        );
        let stub_id = emu.heap.alloc_instance("game/StubFullCanvas");
        emu.context.current_displayable = Some(stub_id);
        assert!(
            !emu.canvas_handles_pointer(),
            "empty pointer stubs (instructions.len() == 1) must return false"
        );

        // Keypad-only Canvas with no pointer overrides and no native softkey bar -> false
        define_test_class(
            &mut emu,
            "game/KeypadCanvas",
            "javax/microedition/lcdui/Canvas",
            vec![("keyPressed", "(I)V", vec![0x1B, 0x57, 0xB1])],
        );
        let keypad_id = emu.heap.alloc_instance("game/KeypadCanvas");
        emu.context.current_displayable = Some(keypad_id);
        assert!(!emu.canvas_handles_pointer());
    }

    #[test]
    fn canvas_handles_pointer_returns_true_for_native_lcdui_widgets_menu_and_softkey_bar() {
        let mut emu = J2meEmulator::new(240, 320, 44100);

        // Native List -> true
        let list_id = emu.heap.alloc_instance("javax/microedition/lcdui/List");
        emu.context.lists.insert(list_id, ListState::default());
        emu.context.current_displayable = Some(list_id);
        assert!(emu.canvas_handles_pointer());

        // Native Form -> true
        let form_id = emu.heap.alloc_instance("javax/microedition/lcdui/Form");
        emu.context.current_displayable = Some(form_id);
        assert!(emu.canvas_handles_pointer());

        // Native Alert -> true
        let alert_id = emu.heap.alloc_instance("javax/microedition/lcdui/Alert");
        emu.context.current_displayable = Some(alert_id);
        assert!(emu.canvas_handles_pointer());

        // Native TextBox -> true
        let tb_id = emu.heap.alloc_instance("javax/microedition/lcdui/TextBox");
        emu.context.current_displayable = Some(tb_id);
        assert!(emu.canvas_handles_pointer());

        // Keypad Canvas with command_menu_open -> true
        let canvas_id = emu.heap.alloc_instance("javax/microedition/lcdui/Canvas");
        emu.context.current_displayable = Some(canvas_id);
        assert!(!emu.canvas_handles_pointer());
        emu.context.command_menu_open = true;
        assert!(emu.canvas_handles_pointer());
        emu.context.command_menu_open = false;
        assert!(!emu.canvas_handles_pointer());

        // Keypad non-fullscreen Canvas with native MIDP Command (softkey bar visible) -> true
        let ok_cmd = alloc_command(&mut emu, "OK", 4, 1);
        emu.context.add_command(canvas_id, ok_cmd, &emu.heap);
        assert!(emu.canvas_handles_pointer());
    }

    #[test]
    fn live_softkeys_cascade_midp_command_and_bottom_strip_capture_filtering_numbers() {
        use crate::bridge::context::GraphicsTarget;
        use crate::bridge::native_bridge::NativeBridge;
        use crate::midp::lcdui::graphics::RIGHT;
        use j2me_core::heap::object::ArrayData;

        let mut emu = J2meEmulator::new(240, 320, 44100);
        let full_id = emu.heap.alloc_instance("com/nokia/mid/ui/FullCanvas");
        emu.context.current_displayable = Some(full_id);
        assert_eq!(emu.get_live_softkeys(), ("".to_string(), "".to_string()));

        let g_id = emu.heap.alloc_instance("javax/microedition/lcdui/Graphics");
        emu.context
            .get_or_create_graphics(g_id, GraphicsTarget::Display);

        let draw_str = |emu: &mut J2meEmulator, s: &str, x: i32, y: i32, anchor: i32| {
            let sid = emu.heap.alloc_string(s);
            let res = NativeBridge::dispatch(
                "javax/microedition/lcdui/Graphics",
                "drawString",
                "(Ljava/lang/String;III)V",
                Some(g_id),
                &[
                    JavaValue::Object(Some(sid)),
                    JavaValue::Int(x),
                    JavaValue::Int(y),
                    JavaValue::Int(anchor),
                ],
                &mut emu.heap,
                &mut emu.class_loader,
                &mut emu.scheduler,
                &mut emu.context,
                0,
            );
            assert!(res.is_ok());
        };

        // Mid-screen text is ignored
        draw_str(&mut emu, "Title", 10, 100, 0);
        assert_eq!(emu.get_live_softkeys(), ("".to_string(), "".to_string()));

        // Numeric / timer / score HUD text in bottom strip MUST be ignored
        draw_str(&mut emu, "00:45", 8, 300, 0);
        draw_str(&mut emu, "1200", 232, 300, RIGHT);
        draw_str(&mut emu, "99/100", 6, 305, 0);
        draw_str(&mut emu, "+50%", 230, 305, RIGHT);
        assert_eq!(emu.get_live_softkeys(), ("".to_string(), "".to_string()));

        // Overlong (>12 chars) bottom-strip text is ignored
        draw_str(&mut emu, "Press Fire To Start", 4, 305, 0);
        assert_eq!(emu.get_live_softkeys(), ("".to_string(), "".to_string()));

        // Valid bottom-strip drawString (left & right with RIGHT anchor)
        draw_str(&mut emu, " Play ", 6, 304, 0);
        draw_str(&mut emu, "Exit", 236, 304, RIGHT);
        assert_eq!(
            emu.get_live_softkeys(),
            ("Play".to_string(), "Exit".to_string())
        );

        // drawSubstring and drawChars also update bottom-strip capture
        let full_str = emu.heap.alloc_string("XXMenuYY");
        assert!(NativeBridge::dispatch(
            "javax/microedition/lcdui/Graphics",
            "drawSubstring",
            "(Ljava/lang/String;IIIII)V",
            Some(g_id),
            &[
                JavaValue::Object(Some(full_str)),
                JavaValue::Int(2),
                JavaValue::Int(4),
                JavaValue::Int(8),
                JavaValue::Int(305),
                JavaValue::Int(0),
            ],
            &mut emu.heap,
            &mut emu.class_loader,
            &mut emu.scheduler,
            &mut emu.context,
            0,
        )
        .is_ok());
        let chars: Vec<u16> = "Back".encode_utf16().collect();
        let char_arr = emu.heap.alloc_array(ArrayData::Char(chars));
        assert!(NativeBridge::dispatch(
            "javax/microedition/lcdui/Graphics",
            "drawChars",
            "([CIIIII)V",
            Some(g_id),
            &[
                JavaValue::Object(Some(char_arr)),
                JavaValue::Int(0),
                JavaValue::Int(4),
                JavaValue::Int(200),
                JavaValue::Int(305),
                JavaValue::Int(0),
            ],
            &mut emu.heap,
            &mut emu.class_loader,
            &mut emu.scheduler,
            &mut emu.context,
            0,
        )
        .is_ok());
        assert_eq!(
            emu.get_live_softkeys(),
            ("Menu".to_string(), "Back".to_string())
        );

        // Priority (1): Native MIDP Command overrides bottom-strip capture
        let ok_cmd = alloc_command(&mut emu, "OK", 4, 1); // Command.OK -> Soft1
        let quit_cmd = alloc_command(&mut emu, "Quit", 6, 1); // Command.EXIT -> Soft2
        emu.context.add_command(full_id, ok_cmd, &emu.heap);
        assert_eq!(
            emu.get_live_softkeys(),
            ("OK".to_string(), "Back".to_string())
        );
        emu.context.add_command(full_id, quit_cmd, &emu.heap);
        assert_eq!(
            emu.get_live_softkeys(),
            ("OK".to_string(), "Quit".to_string())
        );

        // Active system Command Menu reports Select / Cancel
        emu.context.command_menu_open = true;
        assert_eq!(
            emu.get_live_softkeys(),
            ("Select".to_string(), "Cancel".to_string())
        );
        emu.context.command_menu_open = false;

        // Frame flush without new softkey text clears stale bottom-strip labels
        emu.context.displayable_commands.remove(&full_id);
        emu.context.paint_calls_count += 1;
        emu.render_softkey_bar(); // commits Frame 1 ("Menu", "Back")
        assert_eq!(
            emu.get_live_softkeys(),
            ("Menu".to_string(), "Back".to_string())
        );
        emu.context.paint_calls_count += 1;
        emu.render_softkey_bar(); // Frame 2 had no bottom-strip text -> cleared
        assert_eq!(emu.get_live_softkeys(), ("".to_string(), "".to_string()));
    }
}
