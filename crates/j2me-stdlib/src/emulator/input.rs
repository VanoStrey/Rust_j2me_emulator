use super::J2meEmulator;

impl J2meEmulator {
    pub fn key_event(&mut self, key_code: i32, pressed: bool) {
        self.quiescent_wait_ms = 0.0;
        self.context.input_delivered_count += 1;
        self.context.last_input_event = Some(format!(
            "key={} ({}) at t={:.1}ms",
            key_code,
            if pressed { "press" } else { "release" },
            self.scheduler.current_time_ms
        ));
        self.context.set_key(key_code, pressed);
        let now = self.scheduler.current_time_ms;
        if pressed {
            self.input.press(key_code, now);
        } else {
            self.input.release(key_code, now);
        }
        self.dispatch_ui();
    }

    pub fn pointer_event(&mut self, action_code: i32, x: i32, y: i32) {
        self.quiescent_wait_ms = 0.0;
        let action = crate::ui::PointerAction::from_code(action_code);
        let clamped_x = x.clamp(0, (self.context.screen_width as i32).saturating_sub(1));
        let clamped_y = y.clamp(0, (self.context.screen_height as i32).saturating_sub(1));
        self.context.input_delivered_count += 1;
        self.context.last_input_event = Some(format!(
            "pointer=({},{}) ({:?}) at t={:.1}ms",
            clamped_x, clamped_y, action, self.scheduler.current_time_ms
        ));
        if let Some(disp_id) = self.context.current_displayable {
            self.context
                .ui_queue
                .post_pointer(action, clamped_x, clamped_y, disp_id);
        }
        self.dispatch_ui();
    }

    pub fn key_to_game_action(key: i32) -> i32 {
        match key {
            -1 | 50 | 1 => 1,           // UP (or KEY_NUM2 or Canvas.UP)
            -3 | 52 | 2 => 2,           // LEFT (or KEY_NUM4 or Canvas.LEFT)
            -4 | 54 | 5 => 5,           // RIGHT (or KEY_NUM6 or Canvas.RIGHT)
            -2 | 56 | 6 => 6,           // DOWN (or KEY_NUM8 or Canvas.DOWN)
            -5 | 53 | 13 | 32 | 8 => 8, // FIRE (or KEY_NUM5, Enter, Space or Canvas.FIRE)
            49 | -6 | -21 | 9 => 9,     // GAME_A / SOFT1 / Motorola -21
            51 | -7 | -22 | 10 => 10,   // GAME_B / SOFT2 / Motorola -22
            55 | 11 => 11,              // GAME_C (KEY_NUM7)
            57 | 12 => 12,              // GAME_D (KEY_NUM9)
            _ => 0,
        }
    }
}
