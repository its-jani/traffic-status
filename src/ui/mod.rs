//! Layered procedural hardware rendering for the floating traffic widget.
//!
//! Everything here is painted with egui primitives: anodized graphite capsule
//! gradients, recessed bezel rings, smoked Fresnel lenses, sculpted upper
//! visors, cast crescent shadows, specular highlights and colored bounce light.

use eframe::egui::{self, Color32, Pos2, Rect, Rounding, Stroke, Vec2};

use crate::types::LightState;

/// Reference design width used to derive the uniform scale factor.
const DESIGN_WIDTH: f32 = 104.0;

// Capsule shell colors.
const SHELL_TOP: Color32 = Color32::from_rgb(0x1B, 0x1E, 0x23);
const SHELL_BOTTOM: Color32 = Color32::from_rgb(0x25, 0x2A, 0x32);
const BEVEL_TOP: Color32 = Color32::from_rgb(0x3A, 0x41, 0x4C);
const BEVEL_BOTTOM: Color32 = Color32::from_rgb(0x10, 0x12, 0x16);

// Recessed hardware colors.
const BEZEL_WALL: Color32 = Color32::from_rgb(0x11, 0x13, 0x17);
const BEZEL_UPPER_HIGHLIGHT: Color32 = Color32::from_rgb(0x32, 0x38, 0x42);
const SHADOW_TINT: Color32 = Color32::from_rgb(4, 6, 9);

/// Optical palette for one lamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LampPalette {
    inactive_top: Color32,
    inactive_bottom: Color32,
    active_core: Color32,
    active_outer: Color32,
}

const RED_PALETTE: LampPalette = LampPalette {
    inactive_top: Color32::from_rgb(0x2A, 0x17, 0x19),
    inactive_bottom: Color32::from_rgb(0x18, 0x0D, 0x0E),
    active_core: Color32::from_rgb(0xFF, 0x4D, 0x5A),
    active_outer: Color32::from_rgb(0xC8, 0x1E, 0x2B),
};

const YELLOW_PALETTE: LampPalette = LampPalette {
    inactive_top: Color32::from_rgb(0x2B, 0x23, 0x14),
    inactive_bottom: Color32::from_rgb(0x19, 0x14, 0x0B),
    active_core: Color32::from_rgb(0xFF, 0xC8, 0x3D),
    active_outer: Color32::from_rgb(0xD9, 0x82, 0x0B),
};

const GREEN_PALETTE: LampPalette = LampPalette {
    inactive_top: Color32::from_rgb(0x14, 0x24, 0x1C),
    inactive_bottom: Color32::from_rgb(0x0C, 0x15, 0x10),
    active_core: Color32::from_rgb(0x2E, 0xE8, 0x85),
    active_outer: Color32::from_rgb(0x0F, 0xA9, 0x58),
};

/// Lamp color for one session, reused by the multi-session tab rail.
pub fn lamp_color(state: LightState) -> Color32 {
    match state {
        LightState::Red => RED_PALETTE.active_core,
        LightState::Yellow => YELLOW_PALETTE.active_core,
        LightState::Green => GREEN_PALETTE.active_core,
        LightState::Off => Color32::from_rgb(80, 85, 100),
    }
}

/// Renders the full three-lamp hardware capsule at exact `104x276` design
/// proportions (`104x280` window footprint including shadow room).
pub fn render_traffic_light(
    painter: &egui::Painter,
    rect: Rect,
    red_weight: f32,
    yellow_weight: f32,
    green_weight: f32,
    red_pulse: f32,
    yellow_shimmer: f32,
) {
    let s = rect.width() / DESIGN_WIDTH;
    draw_capsule_body(painter, rect, s);

    let lamp_radius = 36.0 * s;
    let center_x = rect.center().x;
    let start_y = rect.min.y + 60.5 * s;
    let step_y = 80.0 * s;
    let centers = [
        Pos2::new(center_x, start_y),
        Pos2::new(center_x, start_y + step_y),
        Pos2::new(center_x, start_y + step_y * 2.0),
    ];

    draw_lamp(
        painter,
        centers[0],
        lamp_radius,
        red_weight * red_pulse,
        &RED_PALETTE,
        s,
        1.0,
    );
    draw_lamp(
        painter,
        centers[1],
        lamp_radius,
        yellow_weight * yellow_shimmer,
        &YELLOW_PALETTE,
        s,
        yellow_shimmer,
    );
    draw_lamp(
        painter,
        centers[2],
        lamp_radius,
        green_weight,
        &GREEN_PALETTE,
        s,
        1.0,
    );
}

/// Compact single-aperture capsule: blends all three optical palettes so the
/// active priority color cross-fades smoothly without snapping.
pub fn render_compact_light(
    painter: &egui::Painter,
    rect: Rect,
    red_weight: f32,
    yellow_weight: f32,
    green_weight: f32,
    red_pulse: f32,
    yellow_shimmer: f32,
) {
    let s = rect.width() / DESIGN_WIDTH;
    draw_capsule_body(painter, rect, s);

    let lamp_radius = 36.0 * s;
    let center = Pos2::new(rect.center().x, rect.min.y + 60.5 * s);
    let effective_red = (red_weight * red_pulse).clamp(0.0, 1.0);
    let effective_yellow = (yellow_weight * yellow_shimmer).clamp(0.0, 1.0);
    let (palette, weight) = blend_active_palette(effective_red, effective_yellow, green_weight);
    let specular_scale = if yellow_weight > 0.5 {
        yellow_shimmer
    } else {
        1.0
    };
    draw_lamp(
        painter,
        center,
        lamp_radius,
        weight,
        &palette,
        s,
        specular_scale,
    );
}

/// Blends the three optical palettes smoothly so compact mode cross-fades
/// between states while inactive colors average too.
fn blend_active_palette(red_w: f32, yellow_w: f32, green_w: f32) -> (LampPalette, f32) {
    let r = red_w.max(0.0);
    let y = yellow_w.max(0.0);
    let g = green_w.max(0.0);
    let total = r + y + g;
    if total <= 0.001 {
        return (GREEN_PALETTE, 0.0);
    }

    let mix = |pick: fn(&LampPalette) -> Color32| -> Color32 {
        let rr = pick(&RED_PALETTE).r() as f32 * r;
        let rg = pick(&RED_PALETTE).g() as f32 * r;
        let rb = pick(&RED_PALETTE).b() as f32 * r;
        let yr = pick(&YELLOW_PALETTE).r() as f32 * y;
        let yg = pick(&YELLOW_PALETTE).g() as f32 * y;
        let yb = pick(&YELLOW_PALETTE).b() as f32 * y;
        let gr = pick(&GREEN_PALETTE).r() as f32 * g;
        let gg = pick(&GREEN_PALETTE).g() as f32 * g;
        let gb = pick(&GREEN_PALETTE).b() as f32 * g;
        Color32::from_rgb(
            ((rr + yr + gr) / total).round() as u8,
            ((rg + yg + gg) / total).round() as u8,
            ((rb + yb + gb) / total).round() as u8,
        )
    };

    let palette = LampPalette {
        inactive_top: mix(|p| p.inactive_top),
        inactive_bottom: mix(|p| p.inactive_bottom),
        active_core: mix(|p| p.active_core),
        active_outer: mix(|p| p.active_outer),
    };
    (palette, total.clamp(0.0, 1.0))
}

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
fn with_alpha(color: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn polar(center: Pos2, radius: f32, angle: f32) -> Pos2 {
    Pos2::new(
        center.x + radius * angle.cos(),
        center.y + radius * angle.sin(),
    )
}

/// Anodized matte graphite capsule with soft outer shadow and 1px vertical
/// gradient bevel (`#3A414C` top / `#101216` bottom).
fn draw_capsule_body(painter: &egui::Painter, rect: Rect, s: f32) {
    // Layered soft drop shadow, kept inside the 4px window breathing room.
    for (offset_y, alpha) in [(3.0, 22.0), (2.3, 34.0), (1.6, 48.0), (0.9, 62.0)] {
        let shadow_rect = Rect::from_min_size(
            Pos2::new(rect.min.x + 0.5 * s, rect.min.y + offset_y * s),
            Vec2::new(rect.width() - s, rect.height()),
        );
        painter.rect_filled(
            shadow_rect,
            Rounding::same(shadow_rect.width() * 0.5),
            Color32::from_rgba_unmultiplied(0, 0, 0, alpha as u8),
        );
    }

    paint_vertical_gradient_pill(painter, rect, SHELL_TOP, SHELL_BOTTOM, 48);

    // Subtle anodized inner sheen gives the matte shell a machined curvature.
    painter.rect_stroke(
        rect.shrink(1.4 * s),
        Rounding::same(rect.width() * 0.5 - 1.4 * s),
        Stroke::new(0.7 * s, Color32::from_rgba_unmultiplied(255, 255, 255, 9)),
    );

    // 1px vertical bevel: top highlight `#3A414C` fading to `#101216` bottom.
    let inset = 0.5 * s;
    let bevel_rect = rect.shrink(inset);
    let outline = capsule_outline(bevel_rect, 28);
    for i in 0..outline.len() {
        let p0 = outline[i];
        let p1 = outline[(i + 1) % outline.len()];
        let mid_y = (p0.y + p1.y) * 0.5;
        let t = ((mid_y - bevel_rect.min.y) / bevel_rect.height().max(1.0)).clamp(0.0, 1.0);
        let color = lerp_color(BEVEL_TOP, BEVEL_BOTTOM, t);
        painter.line_segment([p0, p1], Stroke::new(1.0 * s, color));
    }
}

/// Fills a pill shape with a true vertical gradient using clipped horizontal
/// bands so both the gradient and anti-aliased rounded caps stay clean.
fn paint_vertical_gradient_pill(
    painter: &egui::Painter,
    rect: Rect,
    top: Color32,
    bottom: Color32,
    steps: usize,
) {
    let steps = steps.max(1);
    let rounding = Rounding::same(rect.width() * 0.5);
    let parent_clip = painter.clip_rect();
    for i in 0..steps {
        let t0 = i as f32 / steps as f32;
        let t1 = (i + 1) as f32 / steps as f32;
        let y0 = rect.min.y + rect.height() * t0;
        // Small overlap hides any integer rounding seam between clipped bands.
        let y1 = (rect.min.y + rect.height() * t1 + 0.6).min(rect.max.y);
        let clip = Rect::from_min_max(Pos2::new(rect.min.x, y0), Pos2::new(rect.max.x, y1))
            .intersect(parent_clip);
        let band_painter = painter.with_clip_rect(clip);
        let color = lerp_color(top, bottom, (t0 + t1) * 0.5);
        band_painter.rect_filled(rect, rounding, color);
    }
}

/// Samples a rounded pill/capsule outline clockwise, closed by the caller.
fn capsule_outline(rect: Rect, cap_segments: usize) -> Vec<Pos2> {
    let r = rect.width() * 0.5;
    let cx = rect.center().x;
    let top_cy = rect.min.y + r;
    let bottom_cy = rect.max.y - r;
    let segments = cap_segments.max(2);
    let mut points = Vec::with_capacity(segments * 2 + 2);

    // Top cap: left -> top -> right.
    for i in 0..=segments {
        let t = i as f32 / segments as f32;
        let angle = std::f32::consts::PI + t * std::f32::consts::PI;
        points.push(Pos2::new(cx + r * angle.cos(), top_cy + r * angle.sin()));
    }
    // Right straight edge and bottom cap: right -> bottom -> left.
    points.push(Pos2::new(cx + r, bottom_cy));
    for i in 1..=segments {
        let t = i as f32 / segments as f32;
        let angle = t * std::f32::consts::PI;
        points.push(Pos2::new(cx + r * angle.cos(), bottom_cy + r * angle.sin()));
    }
    points
}

fn draw_lamp(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    weight: f32,
    palette: &LampPalette,
    s: f32,
    specular_scale: f32,
) {
    let w = weight.clamp(0.0, 1.0);
    draw_lamp_bezel(painter, center, radius, s);
    draw_lens_mesh(painter, center, radius, w, palette);
    draw_fresnel_rings(painter, center, radius, w, palette, s);
    draw_lens_edge(painter, center, radius, w, palette, s);
    draw_specular_highlight(painter, center, radius, w, palette, s, specular_scale);
    draw_bounce_on_bezel(painter, center, radius, w, palette, s);
    draw_visor_cowl(painter, center, radius, w, palette, s);
}

/// Recessed dark bezel rings: `#111317` inner wall ring and `#323842` upper
/// rim highlight around the lens aperture.
fn draw_lamp_bezel(painter: &egui::Painter, center: Pos2, radius: f32, s: f32) {
    let outer = radius + 3.8 * s;
    painter.circle_filled(center, outer + 0.55 * s, Color32::from_rgb(7, 9, 12));
    painter.circle_filled(center, outer, BEZEL_WALL);
    painter.circle_stroke(
        center,
        outer,
        Stroke::new(0.75 * s, Color32::from_rgba_unmultiplied(0, 0, 0, 175)),
    );

    // Stepped inner wall groove and the dark recessed lens seat.
    painter.circle_stroke(
        center,
        radius + 2.1 * s,
        Stroke::new(0.7 * s, Color32::from_rgba_unmultiplied(0, 0, 0, 95)),
    );
    painter.circle_filled(center, radius + 1.15 * s, Color32::from_rgb(8, 10, 13));

    // Upper rim catches overhead light; the lower rim falls into deep shadow.
    let upper_rim = arc_points(
        center,
        outer - 0.65 * s,
        std::f32::consts::PI * 1.08,
        std::f32::consts::PI * 1.92,
        24,
    );
    painter.add(egui::Shape::line(
        upper_rim,
        Stroke::new(1.1 * s, BEZEL_UPPER_HIGHLIGHT),
    ));
    let lower_rim = arc_points(
        center,
        outer - 0.55 * s,
        std::f32::consts::PI * 0.08,
        std::f32::consts::PI * 0.92,
        24,
    );
    painter.add(egui::Shape::line(
        lower_rim,
        Stroke::new(1.0 * s, Color32::from_rgba_unmultiplied(4, 6, 8, 210)),
    ));
}

fn arc_points(
    center: Pos2,
    radius: f32,
    start_angle: f32,
    end_angle: f32,
    segments: usize,
) -> Vec<Pos2> {
    let segments = segments.max(2);
    (0..=segments)
        .map(|i| {
            let t = i as f32 / segments as f32;
            polar(center, radius, lerp_f32(start_angle, end_angle, t))
        })
        .collect()
}

/// Smooth crescent shadow cast by the upper visor onto the top third of the
/// lens. Returns `1.0` deep under the hood and fades to `0.0` lower down.
fn visor_shadow_factor(x_norm: f32, y_norm: f32) -> f32 {
    let x = x_norm.clamp(-1.0, 1.0);
    let edge = -0.02 - 0.26 * (1.0 - x * x);
    1.0 - smoothstep(edge - 0.14, edge + 0.14, y_norm)
}

/// GPU-interpolated smoked/active glass lens with a vertical graphite-tinted
/// base, radial core-to-outer active glow and curved visor shadow.
fn draw_lens_mesh(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    weight: f32,
    palette: &LampPalette,
) {
    const SEGMENTS: usize = 64;
    const RINGS: usize = 18;

    let sample_color = |offset_x: f32, offset_y: f32| -> Color32 {
        let r_norm = ((offset_x * offset_x + offset_y * offset_y).sqrt() / radius).clamp(0.0, 1.0);
        let x_norm = (offset_x / radius).clamp(-1.0, 1.0);
        let y_norm = (offset_y / radius).clamp(-1.0, 1.0);

        // Inactive smoked glass gradient top-to-bottom with subtle rim depth.
        let t_y = (y_norm + 1.0) * 0.5;
        let inactive_base = lerp_color(palette.inactive_top, palette.inactive_bottom, t_y);
        let inactive = lerp_color(
            inactive_base,
            SHADOW_TINT,
            smoothstep(0.72, 1.0, r_norm) * 0.34,
        );

        // Active emissive core radiating to the deeper saturated outer edge.
        let active_base = lerp_color(
            palette.active_core,
            palette.active_outer,
            smoothstep(0.04, 0.96, r_norm),
        );
        let active = lerp_color(
            active_base,
            SHADOW_TINT,
            smoothstep(0.90, 1.0, r_norm) * 0.18,
        );

        let mut color = lerp_color(inactive, active, weight);
        let shadow = visor_shadow_factor(x_norm, y_norm);
        if shadow > 0.001 {
            color = lerp_color(color, SHADOW_TINT, shadow * 0.64);
        }
        color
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

    for seg in 0..SEGMENTS {
        let next = (seg + 1) % SEGMENTS;
        mesh.add_triangle(0, 1 + seg as u32, 1 + next as u32);
    }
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

/// Subtle concentric Fresnel rings etched into every lens.
fn draw_fresnel_rings(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    weight: f32,
    palette: &LampPalette,
    s: f32,
) {
    let ring_tint = lerp_color(
        Color32::from_rgb(200, 214, 228),
        lerp_color(palette.active_core, Color32::WHITE, 0.38),
        weight,
    );
    let radii = [0.24, 0.43, 0.61, 0.77, 0.90];
    for (index, frac) in radii.iter().enumerate() {
        let rad = radius * frac;
        let light_alpha =
            ((21.0 - index as f32 * 2.5) * (0.74 + 0.48 * weight) / 255.0).clamp(0.0, 0.14);
        painter.circle_stroke(
            center,
            rad,
            Stroke::new(0.65 * s, with_alpha(ring_tint, light_alpha)),
        );
        if index > 0 {
            let dark_alpha = (0.045 + 0.03 * weight).clamp(0.0, 0.10);
            painter.circle_stroke(
                center,
                rad - 0.85 * s,
                Stroke::new(0.55 * s, with_alpha(SHADOW_TINT, dark_alpha)),
            );
        }
    }
}

/// Glass perimeter definition and contained active rim glow.
fn draw_lens_edge(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    weight: f32,
    palette: &LampPalette,
    s: f32,
) {
    if weight > 0.01 {
        let rim = lerp_color(palette.active_outer, palette.active_core, 0.35);
        painter.circle_stroke(
            center,
            radius - 1.35 * s,
            Stroke::new(2.1 * s, with_alpha(rim, 0.20 * weight)),
        );
    }
    painter.circle_stroke(
        center,
        radius - 0.35 * s,
        Stroke::new(1.2 * s, Color32::from_rgba_unmultiplied(0, 0, 0, 100)),
    );
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(0.9 * s, Color32::from_rgba_unmultiplied(8, 10, 14, 210)),
    );
}

/// Upper-left curved specular reflection on the outer glass surface.
fn draw_specular_highlight(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    weight: f32,
    palette: &LampPalette,
    s: f32,
    specular_scale: f32,
) {
    const STEPS: usize = 24;
    let start = std::f32::consts::PI * 1.12;
    let end = std::f32::consts::PI * 1.46;
    let arc_radius = radius * 0.74;
    let max_half = 2.35 * s;
    let tint = lerp_color(
        Color32::from_rgb(210, 224, 240),
        lerp_color(palette.active_core, Color32::WHITE, 0.55),
        weight,
    );
    let max_alpha = ((0.26 + 0.20 * weight) * specular_scale.clamp(0.88, 1.05)).clamp(0.0, 0.55);

    let mut mesh = egui::Mesh::default();
    for i in 0..=STEPS {
        let t = i as f32 / STEPS as f32;
        let angle = lerp_f32(start, end, t);
        let envelope = (std::f32::consts::PI * t).sin().clamp(0.0, 1.0).powf(0.8);
        let half = max_half * envelope;
        let dir = Vec2::new(angle.cos(), angle.sin());
        let base = center + dir * arc_radius;
        let alpha = max_alpha * envelope;
        mesh.colored_vertex(base + dir * half, with_alpha(tint, 0.0));
        mesh.colored_vertex(base, with_alpha(tint, alpha));
        mesh.colored_vertex(base - dir * half, with_alpha(tint, 0.0));
    }
    for i in 0..STEPS {
        let a = (i * 3) as u32;
        let b = ((i + 1) * 3) as u32;
        mesh.add_triangle(a, b, b + 1);
        mesh.add_triangle(a, b + 1, a + 1);
        mesh.add_triangle(a + 1, b + 1, b + 2);
        mesh.add_triangle(a + 1, b + 2, a + 2);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Colored light bouncing from an active lens onto the inner lower bezel arc.
fn draw_bounce_on_bezel(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    weight: f32,
    palette: &LampPalette,
    s: f32,
) {
    if weight <= 0.01 {
        return;
    }
    let bounce = lerp_color(palette.active_core, palette.active_outer, 0.35);
    let points = arc_points(
        center,
        radius + 2.35 * s,
        std::f32::consts::PI * 0.18,
        std::f32::consts::PI * 0.82,
        22,
    );
    painter.add(egui::Shape::line(
        points.clone(),
        Stroke::new(2.6 * s, with_alpha(bounce, 0.20 * weight)),
    ));
    painter.add(egui::Shape::line(
        points,
        Stroke::new(
            0.95 * s,
            with_alpha(lerp_color(bounce, Color32::WHITE, 0.18), 0.58 * weight),
        ),
    ));
}

/// Thick sculpted upper visor cowl with a dark underside lip, top rim
/// `#323842` highlight, and colored bounce light on the inner bottom curve.
fn draw_visor_cowl(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    weight: f32,
    palette: &LampPalette,
    s: f32,
) {
    const SEGMENTS: usize = 40;
    const FRACS: [f32; 5] = [0.0, 0.24, 0.55, 0.82, 1.0];
    const BOUNCE_MIX: [f32; 5] = [0.78, 0.52, 0.24, 0.08, 0.0];

    let start_angle = -std::f32::consts::PI * 0.98;
    let end_angle = -std::f32::consts::PI * 0.02;
    let inner_r = radius - 0.55 * s;
    let bounce = lerp_color(palette.active_core, palette.active_outer, 0.30);
    let lip_base = Color32::from_rgb(8, 10, 13);
    let inner_base = Color32::from_rgb(17, 20, 25);
    let mid_base = Color32::from_rgb(30, 35, 42);
    let upper_base = Color32::from_rgb(44, 50, 59);

    let mut mesh = egui::Mesh::default();
    let mut lip_points = Vec::with_capacity(SEGMENTS + 1);
    let mut crest_points = Vec::with_capacity(SEGMENTS + 1);

    for i in 0..=SEGMENTS {
        let t = i as f32 / SEGMENTS as f32;
        let angle = lerp_f32(start_angle, end_angle, t);
        let dir = Vec2::new(angle.cos(), angle.sin());
        let arch = (std::f32::consts::PI * t).sin().clamp(0.0, 1.0).powf(0.72);
        let thickness = (1.8 + 4.8 * arch) * s;
        let base_colors = [
            lip_base,
            inner_base,
            mid_base,
            upper_base,
            lerp_color(mid_base, BEZEL_UPPER_HIGHLIGHT, arch),
        ];

        for k in 0..FRACS.len() {
            let r = inner_r + thickness * FRACS[k];
            let pos = center + dir * r + Vec2::new(0.0, -0.45 * s * arch * FRACS[k]);
            let bounce_mix = weight * arch.powf(1.1) * BOUNCE_MIX[k];
            let color = lerp_color(base_colors[k], bounce, bounce_mix);
            mesh.colored_vertex(pos, color);
            if k == 0 {
                lip_points.push(pos);
            }
            if k == FRACS.len() - 1 {
                crest_points.push(pos);
            }
        }
    }

    let stride = FRACS.len();
    for i in 0..SEGMENTS {
        let base = (i * stride) as u32;
        let next = ((i + 1) * stride) as u32;
        for k in 0..stride - 1 {
            let k = k as u32;
            mesh.add_triangle(base + k, base + k + 1, next + k + 1);
            mesh.add_triangle(base + k, next + k + 1, next + k);
        }
    }
    painter.add(egui::Shape::mesh(mesh));

    // Soft overhead highlight along the sculpted crest.
    painter.add(egui::Shape::line(
        crest_points,
        Stroke::new(0.85 * s, Color32::from_rgba_unmultiplied(180, 196, 214, 46)),
    ));
    // Crisp dark underside lip.
    painter.add(egui::Shape::line(
        lip_points,
        Stroke::new(1.5 * s, Color32::from_rgba_unmultiplied(5, 7, 10, 235)),
    ));

    if weight > 0.01 {
        // Colored bounce light from the active lens onto the inner visor curve.
        let bounce_arc = arc_points(
            center,
            inner_r - 0.75 * s,
            start_angle + std::f32::consts::PI * 0.04,
            end_angle - std::f32::consts::PI * 0.04,
            32,
        );
        painter.add(egui::Shape::line(
            bounce_arc.clone(),
            Stroke::new(2.6 * s, with_alpha(bounce, 0.20 * weight)),
        ));
        painter.add(egui::Shape::line(
            bounce_arc,
            Stroke::new(
                1.0 * s,
                with_alpha(lerp_color(bounce, Color32::WHITE, 0.25), 0.82 * weight),
            ),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb(color: Color32) -> (u8, u8, u8) {
        (color.r(), color.g(), color.b())
    }

    #[test]
    fn palette_colors_match_spec() {
        assert_eq!(rgb(RED_PALETTE.inactive_top), (0x2A, 0x17, 0x19));
        assert_eq!(rgb(RED_PALETTE.inactive_bottom), (0x18, 0x0D, 0x0E));
        assert_eq!(rgb(RED_PALETTE.active_core), (0xFF, 0x4D, 0x5A));
        assert_eq!(rgb(RED_PALETTE.active_outer), (0xC8, 0x1E, 0x2B));

        assert_eq!(rgb(YELLOW_PALETTE.inactive_top), (0x2B, 0x23, 0x14));
        assert_eq!(rgb(YELLOW_PALETTE.inactive_bottom), (0x19, 0x14, 0x0B));
        assert_eq!(rgb(YELLOW_PALETTE.active_core), (0xFF, 0xC8, 0x3D));
        assert_eq!(rgb(YELLOW_PALETTE.active_outer), (0xD9, 0x82, 0x0B));

        assert_eq!(rgb(GREEN_PALETTE.inactive_top), (0x14, 0x24, 0x1C));
        assert_eq!(rgb(GREEN_PALETTE.inactive_bottom), (0x0C, 0x15, 0x10));
        assert_eq!(rgb(GREEN_PALETTE.active_core), (0x2E, 0xE8, 0x85));
        assert_eq!(rgb(GREEN_PALETTE.active_outer), (0x0F, 0xA9, 0x58));

        assert_eq!(rgb(BEZEL_WALL), (0x11, 0x13, 0x17));
        assert_eq!(rgb(BEZEL_UPPER_HIGHLIGHT), (0x32, 0x38, 0x42));
    }

    #[test]
    fn blend_active_palette_preserves_pure_and_off_states() {
        let (p_off, w_off) = blend_active_palette(0.0, 0.0, 0.0);
        assert_eq!(w_off, 0.0);
        assert_eq!(p_off.active_core, GREEN_PALETTE.active_core);
        assert_eq!(p_off.inactive_top, GREEN_PALETTE.inactive_top);

        let (p_red, w_red) = blend_active_palette(0.95, 0.0, 0.0);
        assert!((w_red - 0.95).abs() < 1e-4);
        assert_eq!(p_red.active_core, RED_PALETTE.active_core);

        let (p_mix, w_mix) = blend_active_palette(0.0, 0.5, 0.5);
        assert!((w_mix - 1.0).abs() < 1e-4);
        assert_ne!(p_mix.active_core, YELLOW_PALETTE.active_core);
        assert_ne!(p_mix.active_core, GREEN_PALETTE.active_core);
    }

    #[test]
    fn visor_shadow_forms_a_smooth_top_crescent() {
        assert!(visor_shadow_factor(0.0, -0.9) > 0.98);
        assert!(visor_shadow_factor(0.0, 0.1) < 0.02);
        assert!(visor_shadow_factor(0.0, 1.0) < 0.001);
        assert!(visor_shadow_factor(0.0, -0.55) > visor_shadow_factor(0.0, -0.25));
    }

    #[test]
    fn capsule_outline_stays_inside_its_rect() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(104.0, 276.0));
        let points = capsule_outline(rect, 16);
        assert!(points.len() > 30);
        assert!(points.iter().all(|p| rect.contains(*p)));
        let min_y = points.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
        let max_y = points.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
        assert!((min_y - rect.min.y).abs() < 0.5);
        assert!((max_y - rect.max.y).abs() < 0.5);
    }
}
