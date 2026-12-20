use super::{J2meEmulator, Timer};

impl J2meEmulator {
    pub fn set_sound_enabled(&mut self, enabled: bool) {
        self.context.sound_enabled = enabled;
        if !enabled {
            self.context.audio.clear();
        }
    }

    pub fn set_target_fps(&mut self, fps: u32) {
        let valid_fps = match fps {
            15 => 15,
            20 => 20,
            60 => 60,
            _ => 30,
        };
        self.target_fps = valid_fps;
        self.context.target_fps = valid_fps;
    }

    pub fn get_target_fps(&self) -> u32 {
        self.target_fps
    }

    /// Dynamically adjust screen resolution (e.g., 128x128, 176x208, 240x320, 320x240).
    pub fn set_screen_size(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 || width > 2048 || height > 2048 {
            return;
        }
        let total_pixels = (width as usize) * (height as usize);
        self.context.screen_width = width;
        self.context.screen_height = height;
        self.context.framebuffer = vec![0xFF000000; total_pixels];
        self.context.game_canvas_buffers.clear();
        self.context.graphics.width = width as i32;
        self.context.graphics.height = height as i32;
        self.context.graphics.clip_x = 0;
        self.context.graphics.clip_y = 0;
        self.context.graphics.clip_w = width as i32;
        self.context.graphics.clip_h = height as i32;
        for ctx in self.context.graphics_contexts.values_mut() {
            if matches!(
                ctx.target,
                crate::bridge::context::GraphicsTarget::Display
                    | crate::bridge::context::GraphicsTarget::GameCanvas(_)
            ) {
                ctx.graphics.width = width as i32;
                ctx.graphics.height = height as i32;
                ctx.graphics.clip_x = ctx.graphics.clip_x.clamp(0, width as i32);
                ctx.graphics.clip_y = ctx.graphics.clip_y.clamp(0, height as i32);
                ctx.graphics.clip_w = ctx
                    .graphics
                    .clip_w
                    .clamp(0, (width as i32) - ctx.graphics.clip_x);
                ctx.graphics.clip_h = ctx
                    .graphics
                    .clip_h
                    .clamp(0, (height as i32) - ctx.graphics.clip_y);
            }
        }
        self.context.screen_dirty = true;
    }

    pub fn get_screen_resolution(&self) -> (u32, u32) {
        (self.context.screen_width, self.context.screen_height)
    }

    /// Detects packed-asset games (e.g. Gameloft/EA binary blobs with no filename or PNG
    /// resolution hint) that hardcode a smaller viewport (128x128, 128x160, 176x208, 176x220)
    /// inside a 240x320 fallback canvas, and snaps the display cleanly once confirmed.
    pub(super) fn maybe_autofit_viewport(&mut self) {
        if !self.context.viewport_autofit_pending || self.context.paint_calls_count == 0 {
            return;
        }
        let w = self.context.screen_width as usize;
        let h = self.context.screen_height as usize;
        if w != 240 || h != 320 || self.context.framebuffer.len() != w * h {
            self.context.viewport_autofit_pending = false;
            return;
        }

        let scan_h = h.saturating_sub(32);
        let mut max_x = 0usize;
        let mut max_y = 0usize;
        for y in (0..scan_h).step_by(2) {
            let row = &self.context.framebuffer[y * w..(y + 1) * w];
            // Compare against far-right pixel of the same row (and black) so any
            // untouched background or vertical gradient is ignored cleanly.
            let row_bg = row[w - 1] & 0x00FF_FFFF;
            for x in (0..w).step_by(2) {
                let rgb = row[x] & 0x00FF_FFFF;
                if rgb != row_bg && rgb != 0 {
                    if x + 1 > max_x {
                        max_x = x + 1;
                    }
                    if y + 1 > max_y {
                        max_y = y + 1;
                    }
                }
            }
        }

        if max_x == 0 || max_y == 0 {
            return;
        }
        if (max_x as u32) > self.context.viewport_autofit_max_x {
            self.context.viewport_autofit_max_x = max_x as u32;
        }
        if (max_y as u32) > self.context.viewport_autofit_max_y {
            self.context.viewport_autofit_max_y = max_y as u32;
        }

        // Game genuinely uses QVGA (240x320) -> stop monitoring immediately
        if self.context.viewport_autofit_max_x > 180 || self.context.viewport_autofit_max_y > 224 {
            self.context.viewport_autofit_pending = false;
            return;
        }

        self.context.viewport_autofit_frames += 1;
        if self.context.viewport_autofit_frames < 10 {
            return;
        }

        let bx = self.context.viewport_autofit_max_x;
        let by = self.context.viewport_autofit_max_y;
        let target = if bx <= 130 && by <= 130 {
            Some((128u32, 128u32))
        } else if bx <= 130 && by <= 162 {
            Some((128u32, 160u32))
        } else if bx <= 178 && by <= 210 {
            Some((176u32, 208u32))
        } else if bx <= 178 && by <= 224 {
            Some((176u32, 220u32))
        } else {
            None
        };

        self.context.viewport_autofit_pending = false;
        if let Some((nw, nh)) = target {
            let old_fb = self.context.framebuffer.clone();
            self.set_screen_size(nw, nh);
            let nw_u = nw as usize;
            let nh_u = nh as usize;
            for y in 0..nh_u {
                let src_start = y * w;
                let dst_start = y * nw_u;
                if src_start + nw_u <= old_fb.len()
                    && dst_start + nw_u <= self.context.framebuffer.len()
                {
                    self.context.framebuffer[dst_start..dst_start + nw_u]
                        .copy_from_slice(&old_fb[src_start..src_start + nw_u]);
                }
            }
            self.context.screen_dirty = true;
            println!(
                " [RESOLUTION] Runtime viewport auto-fit snapped 240x320 -> {}x{} (bbox {}x{})",
                nw, nh, bx, by
            );
        }
    }

    /// Render audio from active MMAPI players (e.g. ~735 samples per 60fps frame @ 44100 Hz).
    pub(super) fn render_audio_frame(&mut self, actual_delta: f64) {
        let t_audio = Timer::start();
        let exact_samples = (self.context.audio.sample_rate as f64) * (actual_delta / 1000.0)
            + self.context.audio_sample_remainder;
        let audio_samples_per_frame = exact_samples.floor().max(0.0) as usize;
        self.context.audio_sample_remainder = exact_samples - (audio_samples_per_frame as f64);

        let has_started_player = audio_samples_per_frame > 0
            && self
                .context
                .players
                .values()
                .any(|p| p.state == crate::media::manager::STATE_STARTED);

        if has_started_player {
            if !self.context.sound_enabled {
                // Sound is muted: advance player timelines & END_OF_MEDIA state in O(1) without
                // running polyphonic MIDI voice synthesis or WAV mixing.
                for player in self.context.players.values_mut() {
                    if player.state == crate::media::manager::STATE_STARTED {
                        player.advance_silent(audio_samples_per_frame);
                    }
                }
            } else {
                // Honest synchronous component-wise mixing using pre-allocated scratch buffers (0 allocs/frame)
                self.audio_mix_buf.clear();
                self.audio_mix_buf.resize(audio_samples_per_frame, 0.0f32);
                let mut any_player_rendered = false;

                for player in self.context.players.values_mut() {
                    if player.state == crate::media::manager::STATE_STARTED {
                        self.audio_player_buf.clear();
                        player.render_audio_samples(
                            audio_samples_per_frame,
                            &mut self.audio_player_buf,
                        );
                        if !self.audio_player_buf.is_empty() {
                            any_player_rendered = true;
                            let count = self.audio_player_buf.len().min(self.audio_mix_buf.len());
                            for i in 0..count {
                                self.audio_mix_buf[i] += self.audio_player_buf[i];
                            }
                        }
                    }
                }

                if any_player_rendered {
                    for &s in &self.audio_mix_buf {
                        self.context.audio.write_sample(s.clamp(-1.0, 1.0));
                    }
                }
            }
        }
        self.context.audio_time_us += t_audio.elapsed_micros();
    }

    pub fn clear_audio(&mut self) {
        self.context.audio.clear();
        self.context.audio_sample_remainder = 0.0;
    }

    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        let sr = if sample_rate == 0 {
            44100
        } else {
            sample_rate.clamp(8000, 192000)
        };
        self.context.audio.set_sample_rate(sr);
        for player in self.context.players.values_mut() {
            player.sample_rate = sr;
            if let Some(ref mut synth) = player.midi_synth {
                synth.sample_rate = sr;
            }
        }
    }

    pub fn framebuffer_ptr(&self) -> *const u8 {
        self.context.framebuffer.as_ptr() as *const u8
    }

    pub fn framebuffer_len(&self) -> usize {
        self.context.framebuffer.len() * 4
    }

    pub fn read_audio_samples(&mut self, dest: &mut [f32]) -> usize {
        self.context.audio.read_samples(dest)
    }
}
