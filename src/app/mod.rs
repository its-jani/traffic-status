pub mod session;

use crossbeam_channel::Receiver;
use eframe::egui::{self, Color32, Pos2, Rect, Rounding, Stroke, Vec2};
use std::time::{Duration, Instant};

use crate::app::session::{AppEffect, SessionStore, SESSION_TTL};
use crate::config::{self, AppConfig, WindowPlacement};
use crate::process::is_process_alive;
use crate::types::{IpcCommand, LightState};
use crate::ui;

/// Capsule width in design points at `scale == 1.0`.
const CAPSULE_WIDTH: f32 = 104.0;
/// Capsule height in full 3-lamp mode at `scale == 1.0`.
const CAPSULE_HEIGHT: f32 = 276.0;
/// Capsule height in compact single-lamp mode at `scale == 1.0`.
const COMPACT_CAPSULE_HEIGHT: f32 = 112.0;
/// Extra width reserved for the multi-session tab rail.
const TAB_RAIL_WIDTH: f32 = 32.0;
/// Outer window height in full 3-lamp mode (capsule plus shadow breathing room).
const WINDOW_HEIGHT: f32 = 280.0;
/// Outer window height in compact single-lamp mode.
const COMPACT_WINDOW_HEIGHT: f32 = 116.0;
/// Duration of the hover-control fade-in/out animation in seconds.
const CONTROLS_FADE_SECS: f32 = 0.15;

/// 1.8 s attention pulse for the red lamp.
const PULSE_PERIOD_SECS: f32 = 1.8;
const PULSE_SPEED: f32 = std::f32::consts::TAU / PULSE_PERIOD_SECS;
/// Pulse oscillates between 82% and 100% brightness.
const PULSE_MID: f32 = 0.91;
const PULSE_AMPLITUDE: f32 = 0.09;
/// Exponential transition speed: ~95% settled after 250 ms.
const TRANSITION_SPEED: f32 = 12.0;
/// Subtle yellow shimmer: ±5% brightness at 4 Hz.
const YELLOW_SHIMMER_AMPLITUDE: f32 = 0.05;
const YELLOW_SHIMMER_HZ: f32 = 4.0;
/// Calm green glow: ±3% brightness at 0.5 Hz.
const GREEN_GLOW_AMPLITUDE: f32 = 0.03;
const GREEN_GLOW_HZ: f32 = 0.5;

pub struct TrafficStatusApp {
    rx: Receiver<IpcCommand>,
    egui_ctx: egui::Context,
    store: SessionStore,
    config: AppConfig,
    pulse_phase: f32,
    last_frame_time: Instant,
    last_size: Vec2,
    last_prune: Instant,
    last_position_save: Instant,
    /// True while the OS is forwarding clicks straight through the capsule.
    passthrough: bool,
    /// Hover-only reveal opacity `[0.0, 1.0]` for the top industrial controls.
    controls_alpha: f32,
    // Smooth transition weights for the three lamps [red, yellow, green] in range [0.0, 1.0]
    red_weight: f32,
    yellow_weight: f32,
    green_weight: f32,
}

impl TrafficStatusApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        rx: Receiver<IpcCommand>,
        config: AppConfig,
    ) -> Self {
        let config = config.sanitized();
        let passthrough = config.ghost;
        let egui_ctx = cc.egui_ctx.clone();

        // Wake the UI loop every 2s so dead parent PIDs are detected promptly
        // even while the bulb is steady green and idle.
        let repaint_ctx = egui_ctx.clone();
        let _ = std::thread::Builder::new()
            .name("parent-monitor".to_string())
            .spawn(move || loop {
                std::thread::sleep(Duration::from_secs(2));
                repaint_ctx.request_repaint();
            });

        Self {
            rx,
            egui_ctx,
            store: SessionStore::with_default_session(),
            config,
            pulse_phase: 0.0,
            last_frame_time: Instant::now(),
            last_size: Vec2::ZERO,
            last_prune: Instant::now(),
            last_position_save: Instant::now(),
            passthrough,
            controls_alpha: 0.0,
            red_weight: 0.0,
            yellow_weight: 0.0,
            green_weight: 1.0, // Default active session starts in Green
        }
    }

    fn apply_effects(&self, effects: Vec<AppEffect>) {
        for effect in effects {
            match effect {
                AppEffect::Repaint => self.egui_ctx.request_repaint(),
                AppEffect::Unminimize => self
                    .egui_ctx
                    .send_viewport_cmd(egui::ViewportCommand::Minimized(false)),
                AppEffect::FocusWindow => self
                    .egui_ctx
                    .send_viewport_cmd(egui::ViewportCommand::Focus),
                AppEffect::CloseWindow => self
                    .egui_ctx
                    .send_viewport_cmd(egui::ViewportCommand::Close),
                AppEffect::ExitProcess => std::process::exit(0),
            }
        }
    }

    fn process_ipc_events(&mut self) {
        while let Ok(cmd) = self.rx.try_recv() {
            // Always repaint immediately for every IPC update, even `/config`
            // which does not go through the session store effects.
            self.egui_ctx.request_repaint();
            if let IpcCommand::UpdateConfig { scale, ghost } = cmd {
                self.apply_config(scale, ghost);
                continue;
            }
            let effects = self.store.apply(cmd);
            self.apply_effects(effects);
        }
    }

    /// Apply and persist `/config` changes coming from the CLI or an agent hook.
    fn apply_config(&mut self, scale: Option<f32>, ghost: Option<bool>) {
        if let Some(scale) = scale {
            self.config.scale = config::clamp_scale(scale);
            // Force the window to re-measure on the next frame.
            self.last_size = Vec2::ZERO;
        }
        if let Some(ghost) = ghost {
            self.config.ghost = ghost;
        }
        self.persist_config();
    }

    fn persist_config(&mut self) {
        if let Err(e) = self.config.save() {
            eprintln!("[Traffic Status] config: {e}");
        }
    }

    /// Monitor owning parent processes (every 2s) and expire silent sessions.
    fn maintain_sessions(&mut self) {
        if self.last_prune.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.last_prune = Instant::now();
        let dead_effects = self.store.prune_dead_parents(is_process_alive);
        self.apply_effects(dead_effects);
        let stale_effects = self.store.prune_stale(SESSION_TTL);
        self.apply_effects(stale_effects);
    }

    fn widget_size(&self) -> Vec2 {
        let width = if self.store.order().len() > 1 {
            CAPSULE_WIDTH + TAB_RAIL_WIDTH
        } else {
            CAPSULE_WIDTH
        };
        let height = if self.config.compact {
            COMPACT_WINDOW_HEIGHT
        } else {
            WINDOW_HEIGHT
        };
        Vec2::new(width, height) * self.config.scale
    }

    /// Persist `(x, y)` whenever the OS reports a new, settled window position.
    fn persist_position_if_moved(&mut self, ctx: &egui::Context) {
        let Some(rect) = ctx.input(|i| i.viewport().outer_rect) else {
            return;
        };
        let pointer_down = ctx.input(|i| i.pointer.any_down());
        if pointer_down || self.last_position_save.elapsed() < Duration::from_millis(300) {
            return;
        }

        let pos = (rect.min.x, rect.min.y);
        let moved = self
            .config
            .window
            .as_pos()
            .is_none_or(|(x, y)| (x - pos.0).abs() > 0.5 || (y - pos.1).abs() > 0.5);
        if moved {
            self.config.window = WindowPlacement::from_pos(pos.0, pos.1);
            self.last_position_save = Instant::now();
            self.persist_config();
        }
    }

    /// Toggle click-through mode, suspending it while `Alt` is held or while
    /// hovering the top industrial control strip so `−` and `×` stay clickable.
    fn update_passthrough(&mut self, ctx: &egui::Context) {
        let scale = self.config.scale;
        let has_tabs = self.store.order().len() > 1;
        let hovering_controls =
            self.config.ghost && cursor_over_control_strip(ctx, has_tabs, scale);
        let want_passthrough = self.config.ghost && !alt_held(ctx) && !hovering_controls;
        if want_passthrough != self.passthrough {
            self.passthrough = want_passthrough;
            ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(want_passthrough));
        }
        if self.config.ghost {
            // Keep polling `Alt` and cursor position even while click-through is on.
            ctx.request_repaint_after(Duration::from_millis(80));
        }
    }
}

impl eframe::App for TrafficStatusApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.persist_config();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.process_ipc_events();
        self.maintain_sessions();
        self.update_passthrough(ctx);
        self.persist_position_if_moved(ctx);

        let needed = self.widget_size();
        if (needed - self.last_size).length() > 0.5 {
            self.last_size = needed;
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(needed));
        }

        let now = Instant::now();
        let dt = now
            .duration_since(self.last_frame_time)
            .as_secs_f32()
            .min(0.1);
        self.last_frame_time = now;

        self.store.ensure_active();
        // Multi-agent multiplexing: the bulb always shows the most severe
        // session state (Red > Yellow > Green), not just the last tab.
        let current_state = self.store.resolved_state();

        // Target weights based on the resolved state
        let target_red = if current_state == LightState::Red {
            1.0
        } else {
            0.0
        };
        let target_yellow = if current_state == LightState::Yellow {
            1.0
        } else {
            0.0
        };
        let target_green = if current_state == LightState::Green {
            1.0
        } else {
            0.0
        };

        // 250ms smooth exponential blend.
        let blend = 1.0 - (-TRANSITION_SPEED * dt).exp();
        self.red_weight += (target_red - self.red_weight) * blend;
        self.yellow_weight += (target_yellow - self.yellow_weight) * blend;
        self.green_weight += (target_green - self.green_weight) * blend;

        let is_animating_transition = (target_red - self.red_weight).abs() > 0.01
            || (target_yellow - self.yellow_weight).abs() > 0.01
            || (target_green - self.green_weight).abs() > 0.01;

        if self.store.has_active_animation()
            || is_animating_transition
            || current_state == LightState::Green
        {
            self.pulse_phase = (self.pulse_phase + dt * PULSE_SPEED) % std::f32::consts::TAU;
            ctx.request_repaint_after(Duration::from_millis(16));
        } else {
            ctx.request_repaint_after(Duration::from_millis(500));
        }

        // Slow sinusoidal breathing so a blocked permission prompt catches
        // peripheral attention without jarring flashes; yellow gets a subtle
        // faster shimmer while it is working and green breathes calmly.
        let red_pulse = red_pulse(self.pulse_phase);
        let yellow_shimmer = yellow_shimmer(self.pulse_phase);
        let green_glow = green_glow(self.pulse_phase);

        let fade_step = (dt / CONTROLS_FADE_SECS).min(1.0);
        let scale = self.config.scale;
        let has_multiple_sessions = self.store.order().len() > 1;
        let capsule_height = if self.config.compact {
            COMPACT_CAPSULE_HEIGHT
        } else {
            CAPSULE_HEIGHT
        };

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(Color32::TRANSPARENT))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;

                let (capsule_rect, is_capsule_hovered) = ui
                    .horizontal(|ui| {
                        // Multi-session side tabs column
                        if has_multiple_sessions {
                            let order_snapshot = self.store.order().to_vec();
                            ui.vertical(|ui| {
                                ui.set_width(TAB_RAIL_WIDTH * scale);
                                ui.add_space(if self.config.compact {
                                    12.0 * scale
                                } else {
                                    24.0 * scale
                                });
                                for (idx, session_id) in order_snapshot.iter().enumerate() {
                                    if let Some(sess) = self.store.sessions().get(session_id) {
                                        let is_selected =
                                            self.store.active_id() == Some(session_id.as_str());
                                        let tab_dot_color = ui::lamp_color(sess.state);

                                        let tab_btn = egui::Button::new(
                                            egui::RichText::new(format!("{}", idx + 1))
                                                .size(10.0 * scale)
                                                .color(if is_selected {
                                                    Color32::WHITE
                                                } else {
                                                    Color32::from_rgb(140, 145, 165)
                                                })
                                                .strong(),
                                        )
                                        .fill(if is_selected {
                                            Color32::from_rgba_unmultiplied(35, 40, 55, 240)
                                        } else {
                                            Color32::from_rgba_unmultiplied(16, 18, 24, 180)
                                        })
                                        .stroke(Stroke::new(
                                            1.0_f32,
                                            if is_selected {
                                                tab_dot_color
                                            } else {
                                                Color32::from_rgba_unmultiplied(255, 255, 255, 20)
                                            },
                                        ))
                                        .rounding(Rounding::same(8.0 * scale));

                                        let hover_text = format!(
                                            "{} ({})\nStatus: {}\n{}",
                                            sess.label,
                                            sess.source.as_deref().unwrap_or("agent"),
                                            sess.state.display_name(),
                                            sess.message.as_deref().unwrap_or("No message")
                                        );

                                        if ui.add(tab_btn).on_hover_text(hover_text).clicked() {
                                            self.store.select(session_id);
                                        }

                                        ui.add_space(3.0 * scale);
                                    }
                                }
                            });
                        }

                        // Sculpted Hardware Capsule (Full 3-lamp or Compact single-lamp)
                        let (capsule_rect, _) = ui.allocate_exact_size(
                            Vec2::new(CAPSULE_WIDTH * scale, capsule_height * scale),
                            egui::Sense::hover(),
                        );

                        let painter = ui.painter_at(capsule_rect);
                        if self.config.compact {
                            ui::render_compact_light(
                                &painter,
                                capsule_rect,
                                self.red_weight,
                                self.yellow_weight,
                                self.green_weight * green_glow,
                                red_pulse,
                                yellow_shimmer,
                            );
                        } else {
                            ui::render_traffic_light(
                                &painter,
                                capsule_rect,
                                self.red_weight,
                                self.yellow_weight,
                                self.green_weight * green_glow,
                                red_pulse,
                                yellow_shimmer,
                            );
                        }

                        // Animate hover reveal smoothly across 150ms when pointer enters/leaves capsule.
                        let hovered = ui.rect_contains_pointer(capsule_rect);
                        (capsule_rect, hovered)
                    })
                    .inner;

                let target_alpha = if is_capsule_hovered { 1.0 } else { 0.0 };
                if target_alpha > self.controls_alpha {
                    self.controls_alpha = (self.controls_alpha + fade_step).min(1.0);
                } else {
                    self.controls_alpha = (self.controls_alpha - fade_step).max(0.0);
                }
                if (target_alpha - self.controls_alpha).abs() > 0.01 {
                    ctx.request_repaint_after(Duration::from_millis(16));
                }

                // Top bezel hit-rects for `−` / `+` (compact toggle) and `×` (close/kill)
                let btn_y = capsule_rect.min.y + 12.5 * scale;
                let btn_size = Vec2::new(20.0 * scale, 16.0 * scale);
                let compact_rect = Rect::from_center_size(
                    Pos2::new(capsule_rect.center().x - 19.0 * scale, btn_y),
                    btn_size,
                );
                let close_rect = Rect::from_center_size(
                    Pos2::new(capsule_rect.center().x + 19.0 * scale, btn_y),
                    btn_size,
                );

                let pointer_in_controls = ui
                    .rect_contains_pointer(compact_rect.expand(2.0 * scale))
                    || ui.rect_contains_pointer(close_rect.expand(2.0 * scale));

                // Drag handler excludes control button rects so clicks are never swallowed.
                let drag_response = ui.interact(
                    capsule_rect,
                    ui.id().with("window_drag"),
                    egui::Sense::drag(),
                );
                if !pointer_in_controls && drag_response.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }

                // Register click interactions after drag_response so egui grants them top hit priority.
                if is_capsule_hovered || self.controls_alpha > 0.01 {
                    let compact_resp = ui.interact(
                        compact_rect,
                        ui.id().with("compact_btn"),
                        egui::Sense::click(),
                    );
                    let close_resp =
                        ui.interact(close_rect, ui.id().with("close_btn"), egui::Sense::click());

                    let eased_alpha = smoothstep(0.0, 1.0, self.controls_alpha);
                    if eased_alpha > 0.01 {
                        let painter = ui.painter_at(capsule_rect);
                        draw_hover_controls(
                            &painter,
                            compact_rect,
                            close_rect,
                            compact_resp.hovered(),
                            close_resp.hovered(),
                            self.config.compact,
                            eased_alpha,
                            scale,
                        );
                    }

                    if close_resp.clicked() {
                        self.persist_config();
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        std::process::exit(0);
                    }
                    if compact_resp.clicked() {
                        self.config.compact = !self.config.compact;
                        self.last_size = Vec2::ZERO;
                        self.persist_config();
                        ctx.request_repaint();
                    }
                }
            });
    }
}

/// Is `Alt` currently held? On Windows this is polled from the OS so it keeps
/// working while the window is click-through and therefore unfocused.
#[cfg(target_os = "windows")]
fn alt_held(_ctx: &egui::Context) -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn GetAsyncKeyState(v_key: i32) -> i16;
    }
    const VK_MENU: i32 = 0x12;
    unsafe { (GetAsyncKeyState(VK_MENU) as u16 & 0x8000) != 0 }
}

#[cfg(not(target_os = "windows"))]
fn alt_held(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.modifiers.alt)
}

/// Checks whether the OS pointer is hovering the top control strip of the capsule
/// while Ghost (click-through) mode is active so `−` and `×` stay reachable.
#[cfg(target_os = "windows")]
fn cursor_over_control_strip(ctx: &egui::Context, has_tabs: bool, scale: f32) -> bool {
    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetCursorPos(lp_point: *mut Point) -> i32;
    }

    let Some(outer) = ctx.input(|i| i.viewport().outer_rect) else {
        return false;
    };
    let mut pt = Point { x: 0, y: 0 };
    // SAFETY: `pt` is a valid stack-allocated Win32 `POINT`.
    if unsafe { GetCursorPos(&mut pt) } == 0 {
        return false;
    }

    let ppp = ctx.pixels_per_point().max(0.1);
    let lx = pt.x as f32 / ppp - outer.min.x;
    let ly = pt.y as f32 / ppp - outer.min.y;
    let capsule_x = if has_tabs {
        TAB_RAIL_WIDTH * scale
    } else {
        0.0
    };
    let strip = Rect::from_min_max(
        Pos2::new(capsule_x + 12.0 * scale, 0.0),
        Pos2::new(capsule_x + (CAPSULE_WIDTH - 12.0) * scale, 26.0 * scale),
    );
    strip.contains(Pos2::new(lx, ly))
}

#[cfg(not(target_os = "windows"))]
fn cursor_over_control_strip(_ctx: &egui::Context, _has_tabs: bool, _scale: f32) -> bool {
    false
}

/// Draws the hover-only industrial `−`/`+` (compact toggle) and `×` (close) controls.
#[allow(clippy::too_many_arguments)]
fn draw_hover_controls(
    painter: &egui::Painter,
    compact_rect: Rect,
    close_rect: Rect,
    compact_hovered: bool,
    close_hovered: bool,
    is_compact: bool,
    alpha: f32,
    s: f32,
) {
    let draw_pill = |rect: Rect, hovered: bool, accent: Color32| {
        let bg_alpha = if hovered { 185.0 } else { 95.0 } * alpha;
        let border_alpha = if hovered { 68.0 } else { 26.0 } * alpha;
        painter.rect_filled(
            rect,
            Rounding::same(rect.height() * 0.5),
            Color32::from_rgba_unmultiplied(14, 17, 22, bg_alpha.round() as u8),
        );
        painter.rect_stroke(
            rect,
            Rounding::same(rect.height() * 0.5),
            Stroke::new(
                0.8_f32 * s,
                Color32::from_rgba_unmultiplied(
                    accent.r(),
                    accent.g(),
                    accent.b(),
                    border_alpha.round() as u8,
                ),
            ),
        );
    };

    let compact_fg = if compact_hovered {
        Color32::from_rgba_unmultiplied(245, 248, 252, (245.0 * alpha).round() as u8)
    } else {
        Color32::from_rgba_unmultiplied(186, 194, 208, (205.0 * alpha).round() as u8)
    };
    draw_pill(compact_rect, compact_hovered, Color32::WHITE);

    let c = compact_rect.center();
    let half = 3.2 * s;
    let stroke_w = 1.4 * s;
    painter.line_segment(
        [Pos2::new(c.x - half, c.y), Pos2::new(c.x + half, c.y)],
        Stroke::new(stroke_w, compact_fg),
    );
    if is_compact {
        painter.line_segment(
            [Pos2::new(c.x, c.y - half), Pos2::new(c.x, c.y + half)],
            Stroke::new(stroke_w, compact_fg),
        );
    }

    let close_fg = if close_hovered {
        Color32::from_rgba_unmultiplied(248, 113, 113, (255.0 * alpha).round() as u8)
    } else {
        Color32::from_rgba_unmultiplied(186, 194, 208, (205.0 * alpha).round() as u8)
    };
    let close_border = if close_hovered {
        Color32::from_rgb(248, 113, 113)
    } else {
        Color32::WHITE
    };
    draw_pill(close_rect, close_hovered, close_border);

    let xc = close_rect.center();
    let x_half = 2.8 * s;
    painter.line_segment(
        [
            Pos2::new(xc.x - x_half, xc.y - x_half),
            Pos2::new(xc.x + x_half, xc.y + x_half),
        ],
        Stroke::new(stroke_w, close_fg),
    );
    painter.line_segment(
        [
            Pos2::new(xc.x - x_half, xc.y + x_half),
            Pos2::new(xc.x + x_half, xc.y - x_half),
        ],
        Stroke::new(stroke_w, close_fg),
    );
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `pulse_phase` advances at `PULSE_SPEED`, so one 1.8 s red cycle is `TAU`.
fn phase_for_hz(phase: f32, hz: f32) -> f32 {
    phase * PULSE_PERIOD_SECS * hz
}

fn red_pulse(phase: f32) -> f32 {
    PULSE_MID + PULSE_AMPLITUDE * phase.sin()
}

fn yellow_shimmer(phase: f32) -> f32 {
    1.0 + YELLOW_SHIMMER_AMPLITUDE * phase_for_hz(phase, YELLOW_SHIMMER_HZ).sin()
}

fn green_glow(phase: f32) -> f32 {
    1.0 + GREEN_GLOW_AMPLITUDE * phase_for_hz(phase, GREEN_GLOW_HZ).sin()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transition_and_lamps_stay_within_specified_timing_and_range() {
        assert!((PULSE_PERIOD_SECS - 1.8).abs() < 1e-6);
        let settled = 1.0 - (-TRANSITION_SPEED * 0.25).exp();
        assert!(settled > 0.94 && settled < 1.0);

        let red_low = PULSE_MID - PULSE_AMPLITUDE;
        let red_high = PULSE_MID + PULSE_AMPLITUDE;
        assert!((red_low - 0.82).abs() < 1e-6);
        assert!((red_high - 1.0).abs() < 1e-6);

        // Yellow shimmer peaks at +5% after 1/4 of a 4 Hz cycle.
        let quarter_yellow = PULSE_SPEED * (0.25 / YELLOW_SHIMMER_HZ);
        assert!((yellow_shimmer(quarter_yellow) - 1.05).abs() < 1e-4);
        // Green glow peaks at +3% after 1/4 of a 0.5 Hz cycle.
        let quarter_green = PULSE_SPEED * (0.25 / GREEN_GLOW_HZ);
        assert!((green_glow(quarter_green) - 1.03).abs() < 1e-4);

        for step in 0..720 {
            let phase = step as f32 / 720.0 * std::f32::consts::TAU;
            assert!((0.95..=1.05).contains(&yellow_shimmer(phase)));
            assert!((0.97..=1.03).contains(&green_glow(phase)));
        }
    }
}
