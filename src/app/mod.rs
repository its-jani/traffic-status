pub mod session;

use crossbeam_channel::Receiver;
use eframe::egui::{self, Color32, Pos2, Rect, Rounding, Stroke, Vec2};
use std::time::{Duration, Instant};

use crate::app::session::{AppEffect, SessionStore, SESSION_TTL};
use crate::config::{self, AppConfig, WindowPlacement};
use crate::process::is_process_alive;
use crate::types::{IpcCommand, LightState};

/// Capsule width in design points at `scale == 1.0`.
const CAPSULE_WIDTH: f32 = 104.0;
/// Capsule height in design points at `scale == 1.0`.
const CAPSULE_HEIGHT: f32 = 276.0;
/// Extra width reserved for the multi-session tab rail.
const TAB_RAIL_WIDTH: f32 = 32.0;
/// Outer window height (capsule plus shadow breathing room).
const WINDOW_HEIGHT: f32 = 280.0;

/// 1.6 s attention pulse for the red lamp.
const PULSE_PERIOD_SECS: f32 = 1.6;
const PULSE_SPEED: f32 = std::f32::consts::TAU / PULSE_PERIOD_SECS;
/// Pulse oscillates between 82% and 100% brightness.
const PULSE_MID: f32 = 0.91;
const PULSE_AMPLITUDE: f32 = 0.09;

pub struct TrafficStatusApp {
    rx: Receiver<IpcCommand>,
    store: SessionStore,
    config: AppConfig,
    pulse_phase: f32,
    last_frame_time: Instant,
    last_size: Vec2,
    last_prune: Instant,
    last_position_save: Instant,
    /// True while the OS is forwarding clicks straight through the capsule.
    passthrough: bool,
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

        // Wake the UI loop every 2s so dead parent PIDs are detected promptly
        // even while the bulb is steady green and idle.
        let repaint_ctx = cc.egui_ctx.clone();
        let _ = std::thread::Builder::new()
            .name("parent-monitor".to_string())
            .spawn(move || loop {
                std::thread::sleep(Duration::from_secs(2));
                repaint_ctx.request_repaint();
            });

        Self {
            rx,
            store: SessionStore::with_default_session(),
            config,
            pulse_phase: 0.0,
            last_frame_time: Instant::now(),
            last_size: Vec2::ZERO,
            last_prune: Instant::now(),
            last_position_save: Instant::now(),
            passthrough,
            red_weight: 0.0,
            yellow_weight: 0.0,
            green_weight: 1.0, // Default active session starts in Green
        }
    }

    fn apply_effects(&self, ctx: &egui::Context, effects: Vec<AppEffect>) {
        for effect in effects {
            match effect {
                AppEffect::Repaint => ctx.request_repaint(),
                AppEffect::Unminimize => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false))
                }
                AppEffect::FocusWindow => ctx.send_viewport_cmd(egui::ViewportCommand::Focus),
                AppEffect::CloseWindow => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                AppEffect::ExitProcess => std::process::exit(0),
            }
        }
    }

    fn process_ipc_events(&mut self, ctx: &egui::Context) {
        while let Ok(cmd) = self.rx.try_recv() {
            if let IpcCommand::UpdateConfig { scale, ghost } = cmd {
                self.apply_config(scale, ghost);
                continue;
            }
            let effects = self.store.apply(cmd);
            self.apply_effects(ctx, effects);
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
    fn maintain_sessions(&mut self, ctx: &egui::Context) {
        if self.last_prune.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.last_prune = Instant::now();
        let dead_effects = self.store.prune_dead_parents(is_process_alive);
        self.apply_effects(ctx, dead_effects);
        let stale_effects = self.store.prune_stale(SESSION_TTL);
        self.apply_effects(ctx, stale_effects);
    }

    fn widget_size(&self) -> Vec2 {
        let width = if self.store.order().len() > 1 {
            CAPSULE_WIDTH + TAB_RAIL_WIDTH
        } else {
            CAPSULE_WIDTH
        };
        Vec2::new(width, WINDOW_HEIGHT) * self.config.scale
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

    /// Toggle click-through mode, suspending it while `Alt` is held so the
    /// capsule can still be grabbed.
    fn update_passthrough(&mut self, ctx: &egui::Context) {
        let want_passthrough = self.config.ghost && !alt_held(ctx);
        if want_passthrough != self.passthrough {
            self.passthrough = want_passthrough;
            ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(want_passthrough));
        }
        if self.config.ghost {
            // Keep polling `Alt` even though clicks are forwarded elsewhere.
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
        self.process_ipc_events(ctx);
        self.maintain_sessions(ctx);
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

        // 250ms smooth exponential blend (speed ~ 12.0)
        let blend_speed = 12.0 * dt;
        self.red_weight += (target_red - self.red_weight) * blend_speed.min(1.0);
        self.yellow_weight += (target_yellow - self.yellow_weight) * blend_speed.min(1.0);
        self.green_weight += (target_green - self.green_weight) * blend_speed.min(1.0);

        let is_animating_transition = (target_red - self.red_weight).abs() > 0.01
            || (target_yellow - self.yellow_weight).abs() > 0.01
            || (target_green - self.green_weight).abs() > 0.01;

        if self.store.has_active_animation() || is_animating_transition {
            self.pulse_phase = (self.pulse_phase + dt * PULSE_SPEED) % std::f32::consts::TAU;
            ctx.request_repaint_after(Duration::from_millis(16));
        } else {
            ctx.request_repaint_after(Duration::from_millis(500));
        }

        // Slow sinusoidal breathing so a blocked permission prompt catches
        // peripheral attention without jarring flashes.
        let red_pulse = PULSE_MID + PULSE_AMPLITUDE * self.pulse_phase.sin();

        let scale = self.config.scale;
        let has_multiple_sessions = self.store.order().len() > 1;

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(Color32::TRANSPARENT))
            .show(ctx, |ui| {
                // Drag the entire widget by clicking & dragging anywhere
                let full_rect = ui.max_rect();
                let drag_response =
                    ui.interact(full_rect, ui.id().with("window_drag"), egui::Sense::drag());
                if drag_response.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }

                let is_hovered = drag_response.hovered();

                ui.horizontal(|ui| {
                    // Multi-session side tabs column
                    if has_multiple_sessions {
                        let order_snapshot = self.store.order().to_vec();
                        ui.vertical(|ui| {
                            ui.add_space(24.0 * scale);
                            for (idx, session_id) in order_snapshot.iter().enumerate() {
                                if let Some(sess) = self.store.sessions().get(session_id) {
                                    let is_selected =
                                        self.store.active_id() == Some(session_id.as_str());
                                    let tab_dot_color = lamp_color(sess.state);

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

                    // High-Fidelity Hardware Traffic Light Housing
                    let (capsule_rect, _) = ui.allocate_exact_size(
                        Vec2::new(CAPSULE_WIDTH * scale, CAPSULE_HEIGHT * scale),
                        egui::Sense::hover(),
                    );

                    let painter = ui.painter_at(capsule_rect);

                    render_frosted_traffic_light(
                        &painter,
                        capsule_rect,
                        self.red_weight,
                        self.yellow_weight,
                        self.green_weight,
                        red_pulse,
                    );

                    // Discreet hover controls (Close '✕' and Minimize '—')
                    if is_hovered {
                        let close_rect = Rect::from_center_size(
                            Pos2::new(
                                capsule_rect.max.x - 14.0 * scale,
                                capsule_rect.min.y + 14.0 * scale,
                            ),
                            Vec2::splat(14.0 * scale),
                        );
                        let min_rect = Rect::from_center_size(
                            Pos2::new(
                                capsule_rect.min.x + 14.0 * scale,
                                capsule_rect.min.y + 14.0 * scale,
                            ),
                            Vec2::splat(14.0 * scale),
                        );

                        let close_resp = ui.interact(
                            close_rect,
                            ui.id().with("close_btn"),
                            egui::Sense::click(),
                        );
                        let min_resp =
                            ui.interact(min_rect, ui.id().with("min_btn"), egui::Sense::click());

                        let close_color = if close_resp.hovered() {
                            Color32::from_rgb(255, 90, 90)
                        } else {
                            Color32::from_rgba_unmultiplied(160, 165, 180, 160)
                        };
                        let min_color = if min_resp.hovered() {
                            Color32::WHITE
                        } else {
                            Color32::from_rgba_unmultiplied(160, 165, 180, 160)
                        };

                        painter.text(
                            close_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "✕",
                            egui::FontId::proportional(9.0 * scale),
                            close_color,
                        );
                        painter.text(
                            min_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "—",
                            egui::FontId::proportional(9.0 * scale),
                            min_color,
                        );

                        if close_resp.clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if min_resp.clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }
                    }
                });
            });
    }
}

/// Lamp color for one session, reused by the tab rail.
fn lamp_color(state: LightState) -> Color32 {
    match state {
        LightState::Red => Color32::from_rgb(248, 113, 113), // #F87171
        LightState::Yellow => Color32::from_rgb(251, 191, 36), // #FBBF24
        LightState::Green => Color32::from_rgb(74, 222, 128), // #4ADE80
        LightState::Off => Color32::from_rgb(80, 85, 100),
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

/// Frosted silicone/glass optical palette for a single lamp.
#[derive(Clone, Copy)]
struct LampPalette {
    inactive_lit: Color32,
    inactive_shadow: Color32,
    active_edge: Color32,
    active_mid: Color32,
    active_core: Color32,
    rim_tint: Color32,
}

const RED_PALETTE: LampPalette = LampPalette {
    inactive_lit: Color32::from_rgb(158, 90, 99), // #9E5A63
    inactive_shadow: Color32::from_rgb(110, 63, 70), // #6E3F46
    active_edge: Color32::from_rgb(218, 56, 66),
    active_mid: Color32::from_rgb(248, 113, 113), // #F87171
    active_core: Color32::from_rgb(252, 152, 152),
    rim_tint: Color32::from_rgb(254, 180, 180),
};

const YELLOW_PALETTE: LampPalette = LampPalette {
    inactive_lit: Color32::from_rgb(166, 142, 116), // #A68E74
    inactive_shadow: Color32::from_rgb(117, 99, 80), // #756350
    active_edge: Color32::from_rgb(217, 138, 18),
    active_mid: Color32::from_rgb(251, 191, 36), // #FBBF24
    active_core: Color32::from_rgb(253, 218, 110),
    rim_tint: Color32::from_rgb(254, 232, 160),
};

const GREEN_PALETTE: LampPalette = LampPalette {
    inactive_lit: Color32::from_rgb(58, 79, 72),    // #3A4F48
    inactive_shadow: Color32::from_rgb(40, 56, 51), // #283833
    active_edge: Color32::from_rgb(52, 211, 153),   // #34D399
    active_mid: Color32::from_rgb(74, 222, 128),    // #4ADE80
    active_core: Color32::from_rgb(110, 235, 165),
    rim_tint: Color32::from_rgb(155, 245, 195),
};

#[inline]
fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

#[inline]
fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        lerp_f32(a.r() as f32, b.r() as f32, t).round() as u8,
        lerp_f32(a.g() as f32, b.g() as f32, t).round() as u8,
        lerp_f32(a.b() as f32, b.b() as f32, t).round() as u8,
        lerp_f32(a.a() as f32, b.a() as f32, t).round() as u8,
    )
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Renders the frosted industrial hardware capsule, sculpted 3D visor cowls,
/// and smooth subsurface diffuser lenses at exact `104x280` design proportions.
fn render_frosted_traffic_light(
    painter: &egui::Painter,
    rect: Rect,
    red_weight: f32,
    yellow_weight: f32,
    green_weight: f32,
    red_pulse: f32,
) {
    let s = rect.width() / CAPSULE_WIDTH;
    draw_frosted_capsule_body(painter, rect, s);

    let center_x = rect.center().x;
    let lamp_radius = 36.0 * s;
    let start_y = rect.min.y + 24.5 * s + lamp_radius; // 60.5
    let step_y = 80.0 * s;

    let centers = [
        Pos2::new(center_x, start_y),
        Pos2::new(center_x, start_y + step_y),
        Pos2::new(center_x, start_y + step_y * 2.0),
    ];

    draw_frosted_lamp(
        painter,
        centers[0],
        lamp_radius,
        red_weight * red_pulse,
        &RED_PALETTE,
        s,
    );
    draw_frosted_lamp(
        painter,
        centers[1],
        lamp_radius,
        yellow_weight,
        &YELLOW_PALETTE,
        s,
    );
    draw_frosted_lamp(
        painter,
        centers[2],
        lamp_radius,
        green_weight,
        &GREEN_PALETTE,
        s,
    );
}

/// Sculpted matte slate-charcoal capsule (`#252A32` / `#1E232A`) with subtle
/// top-lit ambient bevel shading and soft elevation shadow.
fn draw_frosted_capsule_body(painter: &egui::Painter, rect: Rect, s: f32) {
    let corner_rounding = Rounding::same(rect.width() * 0.5);

    // 1. Soft outer elevation shadow (cleanly tapered so nothing clips sharply)
    painter.rect_filled(
        rect.translate(Vec2::new(0.0, 3.0 * s)).expand(1.5 * s),
        Rounding::same(rect.width() * 0.5 + 1.5 * s),
        Color32::from_rgba_unmultiplied(0, 0, 0, 58),
    );
    painter.rect_filled(
        rect.translate(Vec2::new(0.0, 1.5 * s)).expand(0.5 * s),
        Rounding::same(rect.width() * 0.5 + 0.5 * s),
        Color32::from_rgba_unmultiplied(0, 0, 0, 82),
    );

    // 2. Matte slate-charcoal shell base (#1E232A) with subtle sculpted top fill (#252A32)
    painter.rect_filled(rect, corner_rounding, Color32::from_rgb(30, 35, 42));

    // Upper bevel ambient sheen (smoothly faded lower boundary, confined to capsule width)
    let upper_sheen = Rect::from_min_max(
        rect.min,
        Pos2::new(rect.max.x, rect.min.y + rect.height() * 0.52),
    );
    painter.rect_filled(
        upper_sheen,
        Rounding {
            nw: rect.width() * 0.5,
            ne: rect.width() * 0.5,
            sw: rect.width() * 0.25,
            se: rect.width() * 0.25,
        },
        Color32::from_rgba_unmultiplied(37, 42, 50, 175),
    );

    // Subtle single-pixel top-lit ambient edge highlight & soft lower grounding edge
    painter.rect_stroke(
        rect,
        corner_rounding,
        Stroke::new(
            1.0_f32 * s,
            Color32::from_rgba_unmultiplied(255, 255, 255, 22),
        ),
    );
    painter.rect_stroke(
        rect.shrink(0.8 * s),
        Rounding::same(rect.width() * 0.5 - 0.8 * s),
        Stroke::new(0.8_f32 * s, Color32::from_rgba_unmultiplied(0, 0, 0, 95)),
    );
}

/// Recessed aperture + frosted matte diffuser lens + sculpted 3D visor cowl.
fn draw_frosted_lamp(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    weight: f32,
    palette: &LampPalette,
    s: f32,
) {
    let w = weight.clamp(0.0, 1.0);

    // 1. Dark recessed seating well behind the frosted lens
    let recess_r = radius + 2.0 * s;
    painter.circle_filled(center, recess_r, Color32::from_rgb(17, 20, 25));
    painter.circle_stroke(
        center,
        recess_r,
        Stroke::new(0.8_f32 * s, Color32::from_rgba_unmultiplied(0, 0, 0, 150)),
    );

    // 2. Smooth vertex-colored radial subsurface diffuser lens (strictly within `radius`)
    draw_frosted_lens_mesh(painter, center, radius, w, palette);

    // 3. Soft inner rim diffusion glow when lit (contained strictly inside `radius`)
    if w > 0.02 {
        painter.circle_stroke(
            center,
            radius - 1.2 * s,
            Stroke::new(
                2.0_f32 * s,
                Color32::from_rgba_unmultiplied(
                    palette.rim_tint.r(),
                    palette.rim_tint.g(),
                    palette.rim_tint.b(),
                    (52.0 * w) as u8,
                ),
            ),
        );
    }

    // Gentle frosted glass perimeter definition
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(
            0.9_f32 * s,
            Color32::from_rgba_unmultiplied(12, 14, 18, 175),
        ),
    );

    // 4. Sculpted 3D cylindrical visor hood wrapping upper aperture
    draw_sculpted_visor_cowl(painter, center, radius, s);
}

/// Renders a GPU-interpolated frosted lens disc with:
/// - Smooth radial subsurface diffusion (no harsh white center hotspots)
/// - Realistic curved dark cast shadow from the overhead visor on the upper third
fn draw_frosted_lens_mesh(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    weight: f32,
    palette: &LampPalette,
) {
    const SEGMENTS: usize = 48;
    const RINGS: usize = 7;

    let sample_color = |offset_x: f32, offset_y: f32| -> Color32 {
        let r_norm = ((offset_x * offset_x + offset_y * offset_y).sqrt() / radius).clamp(0.0, 1.0);
        let x_norm = (offset_x / radius).clamp(-1.0, 1.0);
        let y_norm = (offset_y / radius).clamp(-1.0, 1.0);

        // Curved visor cast shadow across the upper third of the lens.
        let shadow_boundary = -0.18 - 0.16 * (1.0 - x_norm * x_norm);
        let shadow_factor =
            1.0 - smoothstep(shadow_boundary - 0.18, shadow_boundary + 0.18, y_norm);

        // Unlit frosted silicone diffuser blends between lit lower tint and shadowed upper tint.
        let inactive = lerp_color(palette.inactive_lit, palette.inactive_shadow, shadow_factor);
        // Subtle frosted curvature dimming near outer rim even when unlit.
        let inactive = lerp_color(inactive, palette.inactive_shadow, r_norm * r_norm * 0.25);

        // Active subsurface diffusion: deeper rich edge -> saturated mid -> soft luminous core.
        let active_body = if r_norm < 0.55 {
            lerp_color(palette.active_core, palette.active_mid, r_norm / 0.55)
        } else {
            lerp_color(
                palette.active_mid,
                palette.active_edge,
                (r_norm - 0.55) / 0.45,
            )
        };
        // Even lit glass shows a gentle curved shadow directly under the visor lip.
        let active_shaded = lerp_color(
            active_body,
            Color32::from_rgb(
                (active_body.r() as f32 * 0.72) as u8,
                (active_body.g() as f32 * 0.72) as u8,
                (active_body.b() as f32 * 0.72) as u8,
            ),
            shadow_factor * 0.62,
        );

        lerp_color(inactive, active_shaded, weight)
    };

    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, sample_color(0.0, 0.0));

    for ring in 1..=RINGS {
        let ring_r = radius * (ring as f32 / RINGS as f32);
        for seg in 0..SEGMENTS {
            let angle = (seg as f32 / SEGMENTS as f32) * std::f32::consts::TAU;
            let ox = ring_r * angle.cos();
            let oy = ring_r * angle.sin();
            mesh.colored_vertex(
                Pos2::new(center.x + ox, center.y + oy),
                sample_color(ox, oy),
            );
        }
    }

    // Center fan -> ring 1
    for seg in 0..SEGMENTS {
        let next = (seg + 1) % SEGMENTS;
        mesh.add_triangle(0, 1 + seg as u32, 1 + next as u32);
    }

    // Concentric quads -> ring 2..RINGS
    for ring in 1..RINGS {
        let inner_start = 1 + (ring - 1) * SEGMENTS;
        let outer_start = 1 + ring * SEGMENTS;
        for seg in 0..SEGMENTS {
            let next = (seg + 1) % SEGMENTS;
            let i0 = (inner_start + seg) as u32;
            let i1 = (inner_start + next) as u32;
            let o0 = (outer_start + seg) as u32;
            let o1 = (outer_start + next) as u32;
            mesh.add_triangle(i0, o0, o1);
            mesh.add_triangle(i0, o1, i1);
        }
    }

    painter.add(egui::Shape::mesh(mesh));
}

/// Renders a thick, smooth 3D cylindrical visor hood above the aperture with
/// a soft top specular highlight and deep recessed underside lip.
fn draw_sculpted_visor_cowl(painter: &egui::Painter, center: Pos2, radius: f32, s: f32) {
    const SEGMENTS: usize = 36;
    let start_angle: f32 = -std::f32::consts::PI * 0.96;
    let end_angle: f32 = -std::f32::consts::PI * 0.04;

    let inner_r = radius - 0.4 * s;
    let hood_thickness = 5.4 * s;

    let color_lip = Color32::from_rgb(13, 16, 21);
    let color_body = Color32::from_rgb(33, 38, 46);
    let color_crest = Color32::from_rgb(58, 66, 78);

    let mut mesh = egui::Mesh::default();
    let mut crest_points = Vec::with_capacity(SEGMENTS + 1);
    let mut lip_points = Vec::with_capacity(SEGMENTS + 1);

    for i in 0..=SEGMENTS {
        let t = i as f32 / SEGMENTS as f32;
        let angle = lerp_f32(start_angle, end_angle, t);
        // Thickest at the top center (-PI/2), tapering gracefully into the housing cheeks.
        let arch = (t * std::f32::consts::PI).sin().powf(0.72);
        let local_thick = 1.6 * s + hood_thickness * arch;

        let cos_a = angle.cos();
        let sin_a = angle.sin();

        let p_inner = Pos2::new(center.x + inner_r * cos_a, center.y + inner_r * sin_a);
        let p_mid = Pos2::new(
            center.x + (inner_r + local_thick * 0.55) * cos_a,
            center.y + (inner_r + local_thick * 0.55) * sin_a - 0.6 * s * arch,
        );
        let p_outer = Pos2::new(
            center.x + (inner_r + local_thick) * cos_a,
            center.y + (inner_r + local_thick) * sin_a - 1.2 * s * arch,
        );

        mesh.colored_vertex(p_inner, color_lip);
        mesh.colored_vertex(p_mid, lerp_color(color_lip, color_body, arch));
        mesh.colored_vertex(p_outer, lerp_color(color_body, color_crest, arch));

        crest_points.push(p_outer);
        lip_points.push(p_inner);
    }

    for i in 0..SEGMENTS {
        let base = (i * 3) as u32;
        let next = ((i + 1) * 3) as u32;
        // Inner-to-mid band
        mesh.add_triangle(base, base + 1, next + 1);
        mesh.add_triangle(base, next + 1, next);
        // Mid-to-outer band
        mesh.add_triangle(base + 1, base + 2, next + 2);
        mesh.add_triangle(base + 1, next + 2, next + 1);
    }

    painter.add(egui::Shape::mesh(mesh));

    // Soft top specular highlight catching overhead light
    painter.add(egui::Shape::line(
        crest_points,
        Stroke::new(
            0.9_f32 * s,
            Color32::from_rgba_unmultiplied(210, 222, 238, 42),
        ),
    ));
    // Crisp dark underside visor lip
    painter.add(egui::Shape::line(
        lip_points,
        Stroke::new(1.4_f32 * s, Color32::from_rgba_unmultiplied(8, 10, 14, 220)),
    ));
}
