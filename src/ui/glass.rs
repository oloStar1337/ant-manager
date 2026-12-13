//! Отрисовка «жидкого стекла»: фон, блики, стеклянные карточки.

use super::*;

// ============================================================================
// Liquid Glass Optical Rendering Engine (GPU Mesh + Specular Rims + Caustics)
// ============================================================================

pub(super) fn paint_liquid_aurora_backdrop(
    ctx: &egui::Context,
    pal: &ThemePalette,
    glass_backdrop: bool,
    anim_mode: &str,
    palette_name: &str,
) {
    let screen = ctx.screen_rect();
    let painter = ctx.layer_painter(egui::LayerId::background());

    // Base translucent veil (non-zero alpha ensures Win32 DWM never clicks through)
    let base = if glass_backdrop {
        pal.canvas_veil
    } else {
        pal.canvas_opaque
    };
    painter.rect_filled(screen, CornerRadius::ZERO, base);

    let w = screen.width().max(800.0);
    let h = screen.height().max(600.0);
    let r_main = w.max(h) * 0.58;
    let speed_mul = if std::env::var_os("ANT_UI_NO_ANIM").is_some() {
        0.0
    } else {
        match anim_mode {
            "off" => 0.0,
            "lively" => 2.1,
            _ => 1.0,
        }
    };
    let time = ctx.input(|i| i.time) as f32 * speed_mul;

    // С шейдерным стеклом — «обои» в духе macOS Tahoe: сочные пятна света и
    // крупные цветные волны. Именно их края стекло видно изгибает у кромки.
    if crate::lens::available() {
        paint_wallpaper(&painter, screen, pal, time, palette_name);
        return;
    }

    // Аврора: несколько цветных «капель» света, которые просвечивают сквозь
    // стеклянные панели и дают им глубину. (x, y, радиус, цвет)
    let (blobs_dark, blobs_light) = fallback_blobs_for(palette_name);
    let blobs = blobs_dark.iter().zip(blobs_light.iter()).map(|(d, l)| pal.mix(*d, *l));
    for (idx, (x, y, r, [cr, cg, cb, ca])) in blobs.enumerate() {
        let idx_f = idx as f32;
        let dx = 0.025 * (time * 0.14 + idx_f).sin();
        let dy = 0.02 * (time * 0.11 + idx_f * 1.7).cos();
        paint_radial_bloom(
            &painter,
            Pos2::new(screen.left() + w * (x + dx), screen.top() + h * (y + dy)),
            r_main * r,
            Color32::from_rgba_unmultiplied(cr, cg, cb, ca),
        );
    }

    // Тонкий диагональный световой блик по всему окну
    let mut sheen = egui::Mesh::with_texture(TextureId::default());
    let a = Color32::from_rgba_unmultiplied(255, 255, 255, pal.mix(10, 22));
    let band = [
        (Pos2::new(screen.left() + w * 0.30, screen.top()), Color32::TRANSPARENT),
        (Pos2::new(screen.left() + w * 0.42, screen.top()), a),
        (Pos2::new(screen.left() + w * 0.56, screen.top()), Color32::TRANSPARENT),
        (Pos2::new(screen.left() + w * 0.02, screen.bottom()), Color32::TRANSPARENT),
        (Pos2::new(screen.left() + w * 0.14, screen.bottom()), a),
        (Pos2::new(screen.left() + w * 0.28, screen.bottom()), Color32::TRANSPARENT),
    ];
    for (pos, color) in band {
        sheen.vertices.push(egui::epaint::Vertex {
            pos,
            uv: egui::epaint::WHITE_UV,
            color,
        });
    }
    sheen
        .indices
        .extend_from_slice(&[0, 3, 1, 1, 3, 4, 1, 4, 2, 2, 4, 5]);
    painter.add(Shape::mesh(sheen));
}

type BlobSpec = (f32, f32, f32, [u8; 4]);
type WaveSpec = (f32, f32, f32, f32, f32, [u8; 4]);

fn fallback_blobs_for(palette: &str) -> ([BlobSpec; 6], [BlobSpec; 6]) {
    match palette {
        "aurora" => (
            [
                (0.18, 0.10, 1.00, [22, 198, 148, 68]),
                (0.88, 0.22, 0.85, [48, 148, 255, 58]),
                (0.50, 0.95, 0.90, [120, 88, 255, 48]),
                (0.95, 0.88, 0.55, [20, 224, 180, 36]),
                (0.05, 0.75, 0.50, [68, 220, 120, 32]),
                (0.55, 0.40, 0.38, [80, 180, 240, 22]),
            ],
            [
                (0.16, 0.08, 1.00, [90, 220, 180, 62]),
                (0.90, 0.20, 0.85, [120, 180, 255, 54]),
                (0.48, 0.96, 0.90, [160, 150, 255, 46]),
                (0.96, 0.90, 0.55, [110, 232, 200, 38]),
                (0.04, 0.78, 0.50, [150, 235, 175, 28]),
                (0.58, 0.42, 0.40, [140, 200, 255, 22]),
            ],
        ),
        "sunset" => (
            [
                (0.18, 0.10, 1.00, [245, 92, 118, 68]),
                (0.88, 0.22, 0.85, [248, 152, 64, 58]),
                (0.50, 0.95, 0.90, [166, 72, 230, 50]),
                (0.95, 0.88, 0.55, [255, 110, 168, 38]),
                (0.05, 0.75, 0.50, [240, 128, 72, 30]),
                (0.55, 0.40, 0.38, [215, 92, 188, 22]),
            ],
            [
                (0.16, 0.08, 1.00, [255, 158, 172, 62]),
                (0.90, 0.20, 0.85, [255, 198, 134, 56]),
                (0.48, 0.96, 0.90, [206, 152, 250, 48]),
                (0.96, 0.90, 0.55, [255, 172, 202, 40]),
                (0.04, 0.78, 0.50, [255, 200, 146, 28]),
                (0.58, 0.42, 0.40, [238, 162, 224, 22]),
            ],
        ),
        "ocean" => (
            [
                (0.18, 0.10, 1.00, [24, 112, 248, 70]),
                (0.88, 0.22, 0.85, [14, 186, 232, 60]),
                (0.50, 0.95, 0.90, [32, 212, 200, 50]),
                (0.95, 0.88, 0.55, [68, 152, 255, 38]),
                (0.05, 0.75, 0.50, [18, 162, 216, 32]),
                (0.55, 0.40, 0.38, [88, 196, 255, 24]),
            ],
            [
                (0.16, 0.08, 1.00, [110, 172, 255, 64]),
                (0.90, 0.20, 0.85, [104, 214, 248, 56]),
                (0.48, 0.96, 0.90, [110, 226, 214, 48]),
                (0.96, 0.90, 0.55, [142, 196, 255, 38]),
                (0.04, 0.78, 0.50, [120, 210, 240, 28]),
                (0.58, 0.42, 0.40, [156, 218, 255, 24]),
            ],
        ),
        _ => (
            [
                (0.18, 0.10, 1.00, [46, 122, 255, 70]),
                (0.88, 0.22, 0.85, [138, 84, 255, 60]),
                (0.50, 0.95, 0.90, [18, 194, 232, 48]),
                (0.95, 0.88, 0.55, [236, 72, 168, 36]),
                (0.05, 0.75, 0.50, [40, 220, 190, 30]),
                (0.55, 0.40, 0.38, [90, 150, 255, 22]),
            ],
            [
                (0.16, 0.08, 1.00, [120, 166, 255, 64]),
                (0.90, 0.20, 0.85, [186, 150, 255, 54]),
                (0.48, 0.96, 0.90, [110, 214, 206, 46]),
                (0.96, 0.90, 0.55, [255, 170, 200, 38]),
                (0.04, 0.78, 0.50, [255, 206, 150, 26]),
                (0.58, 0.42, 0.40, [170, 160, 255, 22]),
            ],
        ),
    }
}

fn wallpaper_palette(palette: &str) -> ([BlobSpec; 5], [BlobSpec; 5], [WaveSpec; 4], [WaveSpec; 4]) {
    match palette {
        "aurora" => (
            [
                (0.10, 0.05, 0.75, [24, 196, 148, 220]),
                (0.92, 0.12, 0.70, [52, 142, 255, 210]),
                (0.55, 1.00, 0.80, [115, 86, 255, 195]),
                (1.00, 0.95, 0.55, [28, 224, 175, 195]),
                (0.00, 0.80, 0.45, [76, 225, 130, 165]),
            ],
            [
                (0.10, 0.05, 0.75, [90, 220, 180, 150]),
                (0.92, 0.12, 0.70, [125, 185, 255, 140]),
                (0.55, 1.00, 0.80, [165, 145, 255, 130]),
                (1.00, 0.95, 0.55, [105, 232, 200, 130]),
                (0.00, 0.80, 0.45, [155, 235, 175, 110]),
            ],
            [
                (0.30, 0.10, 1.3, 0.4, 0.16, [58, 230, 176, 215]),
                (0.62, 0.12, 1.0, 2.2, 0.20, [78, 172, 255, 210]),
                (0.88, 0.08, 1.6, 4.0, 0.12, [145, 118, 255, 195]),
                (0.03, 0.04, 2.0, 1.0, 0.07, [90, 240, 215, 120]),
            ],
            [
                (0.30, 0.10, 1.3, 0.4, 0.16, [95, 225, 185, 150]),
                (0.62, 0.12, 1.0, 2.2, 0.20, [120, 185, 255, 140]),
                (0.88, 0.08, 1.6, 4.0, 0.12, [170, 150, 255, 130]),
                (0.03, 0.04, 2.0, 1.0, 0.07, [120, 235, 215, 75]),
            ],
        ),
        "sunset" => (
            [
                (0.10, 0.05, 0.75, [245, 86, 112, 220]),
                (0.92, 0.12, 0.70, [252, 154, 58, 210]),
                (0.55, 1.00, 0.80, [168, 68, 224, 198]),
                (1.00, 0.95, 0.55, [255, 108, 172, 198]),
                (0.00, 0.80, 0.45, [245, 126, 74, 165]),
            ],
            [
                (0.10, 0.05, 0.75, [255, 154, 170, 150]),
                (0.92, 0.12, 0.70, [255, 198, 132, 145]),
                (0.55, 1.00, 0.80, [205, 148, 248, 135]),
                (1.00, 0.95, 0.55, [255, 168, 205, 135]),
                (0.00, 0.80, 0.45, [255, 200, 145, 115]),
            ],
            [
                (0.30, 0.10, 1.3, 0.4, 0.16, [255, 126, 148, 215]),
                (0.62, 0.12, 1.0, 2.2, 0.20, [255, 176, 92, 210]),
                (0.88, 0.08, 1.6, 4.0, 0.12, [196, 108, 245, 200]),
                (0.03, 0.04, 2.0, 1.0, 0.07, [255, 162, 198, 120]),
            ],
            [
                (0.30, 0.10, 1.3, 0.4, 0.16, [255, 155, 172, 150]),
                (0.62, 0.12, 1.0, 2.2, 0.20, [255, 198, 138, 145]),
                (0.88, 0.08, 1.6, 4.0, 0.12, [215, 155, 248, 135]),
                (0.03, 0.04, 2.0, 1.0, 0.07, [255, 185, 212, 75]),
            ],
        ),
        "ocean" => (
            [
                (0.10, 0.05, 0.75, [24, 112, 250, 225]),
                (0.92, 0.12, 0.70, [16, 184, 236, 215]),
                (0.55, 1.00, 0.80, [22, 214, 198, 200]),
                (1.00, 0.95, 0.55, [68, 148, 255, 198]),
                (0.00, 0.80, 0.45, [18, 164, 220, 165]),
            ],
            [
                (0.10, 0.05, 0.75, [108, 172, 255, 150]),
                (0.92, 0.12, 0.70, [104, 212, 248, 145]),
                (0.55, 1.00, 0.80, [110, 226, 216, 135]),
                (1.00, 0.95, 0.55, [142, 195, 255, 130]),
                (0.00, 0.80, 0.45, [120, 212, 242, 115]),
            ],
            [
                (0.30, 0.10, 1.3, 0.4, 0.16, [72, 178, 255, 215]),
                (0.62, 0.12, 1.0, 2.2, 0.20, [48, 214, 240, 210]),
                (0.88, 0.08, 1.6, 4.0, 0.12, [68, 232, 196, 198]),
                (0.03, 0.04, 2.0, 1.0, 0.07, [128, 215, 255, 125]),
            ],
            [
                (0.30, 0.10, 1.3, 0.4, 0.16, [112, 185, 255, 150]),
                (0.62, 0.12, 1.0, 2.2, 0.20, [96, 218, 242, 145]),
                (0.88, 0.08, 1.6, 4.0, 0.12, [110, 228, 206, 130]),
                (0.03, 0.04, 2.0, 1.0, 0.07, [140, 222, 250, 75]),
            ],
        ),
        _ => (
            [
                (0.10, 0.05, 0.75, [40, 110, 255, 225]),
                (0.92, 0.12, 0.70, [150, 70, 255, 215]),
                (0.55, 1.00, 0.80, [0, 190, 230, 200]),
                (1.00, 0.95, 0.55, [255, 60, 160, 200]),
                (0.00, 0.80, 0.45, [30, 220, 180, 160]),
            ],
            [
                (0.10, 0.05, 0.75, [110, 160, 255, 150]),
                (0.92, 0.12, 0.70, [200, 150, 255, 140]),
                (0.55, 1.00, 0.80, [100, 220, 230, 130]),
                (1.00, 0.95, 0.55, [255, 150, 200, 130]),
                (0.00, 0.80, 0.45, [255, 205, 140, 110]),
            ],
            [
                (0.30, 0.10, 1.3, 0.4, 0.16, [90, 165, 255, 215]),
                (0.62, 0.12, 1.0, 2.2, 0.20, [180, 105, 255, 210]),
                (0.88, 0.08, 1.6, 4.0, 0.12, [255, 100, 200, 200]),
                (0.03, 0.04, 2.0, 1.0, 0.07, [80, 230, 255, 120]),
            ],
            [
                (0.30, 0.10, 1.3, 0.4, 0.16, [120, 170, 255, 150]),
                (0.62, 0.12, 1.0, 2.2, 0.20, [190, 150, 255, 140]),
                (0.88, 0.08, 1.6, 4.0, 0.12, [255, 160, 205, 130]),
                (0.03, 0.04, 2.0, 1.0, 0.07, [120, 220, 240, 70]),
            ],
        ),
    }
}

/// Фон-«обои» под шейдерное стекло.
fn paint_wallpaper(
    painter: &egui::Painter,
    screen: Rect,
    pal: &ThemePalette,
    time: f32,
    palette_name: &str,
) {
    let (w, h) = (screen.width().max(800.0), screen.height().max(600.0));
    let at = |x: f32, y: f32| Pos2::new(screen.left() + w * x, screen.top() + h * y);
    // Премультипликация в гамма-пространстве — там же, где egui смешивает.
    // `from_rgba_unmultiplied` делает её в линейном пространстве, и
    // полупрозрачные светлые цвета при смешивании «складываются» в белый.
    let rgba = |c: [u8; 4]| gamma_premul(c);
    let big = w.max(h);

    let (blobs_dark, blobs_light, waves_dark, waves_light) = wallpaper_palette(palette_name);

    // 1. Пятна света — общий тон с лёгким медленным дрейфом.
    let blobs = blobs_dark.iter().zip(blobs_light.iter()).map(|(d, l)| pal.mix(*d, *l));
    for (idx, (x, y, r, c)) in blobs.enumerate() {
        let idx_f = idx as f32;
        let sx = 0.08 + 0.012 * idx_f;
        let sy = 0.10 + 0.008 * idx_f;
        let dx = 0.025 * (time * sx + idx_f * 1.3).sin();
        let dy = 0.02 * (time * sy + idx_f * 2.1).cos();
        paint_bloom_premul(painter, at(x + dx, y + dy), big * r, c);
    }

    // 2. Волны: мягкие по краям ленты с яркой серединой.
    //    (центр по y, амплитуда, частота, фаза, толщина, цвет)
    const WAVE_SPEEDS: [f32; 4] = [0.22, -0.17, 0.25, -0.14];
    let waves = waves_dark.iter().zip(waves_light.iter()).map(|(d, l)| pal.mix(*d, *l));
    for (idx, (cy, amp, freq, phase, thick, c)) in waves.enumerate() {
        let speed = WAVE_SPEEDS[idx % WAVE_SPEEDS.len()];
        let anim_phase = phase + time * speed;
        let anim_cy = cy + amp * 0.16 * (time * (speed.abs() * 0.85) + phase).sin();
        paint_wave(
            painter,
            screen,
            anim_cy,
            amp,
            freq,
            anim_phase,
            thick,
            time * speed * 0.45,
            rgba(c),
        );
    }

    // 3. Лёгкая виньетка по краям — глубина.
    let edge = pal.mix(gamma_premul([0, 0, 0, 70]), gamma_premul([255, 255, 255, 50]));
    let mut v = egui::Mesh::with_texture(TextureId::default());
    let inner = screen.shrink2(egui::vec2(w * 0.18, h * 0.18));
    for (o, i) in [
        (screen.left_top(), inner.left_top()),
        (screen.right_top(), inner.right_top()),
        (screen.right_bottom(), inner.right_bottom()),
        (screen.left_bottom(), inner.left_bottom()),
    ] {
        v.colored_vertex(o, edge);
        v.colored_vertex(i, Color32::TRANSPARENT);
    }
    for k in 0..4u32 {
        let (o0, i0, o1, i1) = (2 * k, 2 * k + 1, 2 * ((k + 1) % 4), 2 * ((k + 1) % 4) + 1);
        v.indices.extend_from_slice(&[o0, i0, o1, o1, i0, i1]);
    }
    painter.add(Shape::mesh(v));
}

/// Цвет с альфой, премультиплицированный в гамма-пространстве.
fn gamma_premul([r, g, b, a]: [u8; 4]) -> Color32 {
    let k = |c: u8| ((c as u32 * a as u32 + 127) / 255) as u8;
    Color32::from_rgba_premultiplied(k(r), k(g), k(b), a)
}

/// Радиальное пятно света (цвета премультиплицируются в гамма-пространстве).
fn paint_bloom_premul(painter: &egui::Painter, center: Pos2, radius: f32, c: [u8; 4]) {
    const SEGMENTS: usize = 64;
    // Профиль: центр → 55 % на половине радиуса → 18 % на 0.8 → 0 на краю.
    let rings = [(0.5_f32, 0.55_f32), (0.8, 0.18), (1.0, 0.0)];
    let mut mesh = egui::Mesh::with_texture(TextureId::default());
    mesh.colored_vertex(center, gamma_premul(c));
    for &(rf, k) in &rings {
        let col = gamma_premul([c[0], c[1], c[2], (c[3] as f32 * k) as u8]);
        for i in 0..SEGMENTS {
            let a = std::f32::consts::TAU * (i as f32 / SEGMENTS as f32);
            mesh.colored_vertex(
                Pos2::new(center.x + radius * rf * a.cos(), center.y + radius * rf * a.sin()),
                col,
            );
        }
    }
    let n = SEGMENTS as u32;
    for i in 0..n {
        let j = (i + 1) % n;
        mesh.indices.extend_from_slice(&[0, 1 + i, 1 + j]);
        for ring in 0..(rings.len() as u32 - 1) {
            let (a0, a1) = (1 + ring * n + i, 1 + ring * n + j);
            let (b0, b1) = (1 + (ring + 1) * n + i, 1 + (ring + 1) * n + j);
            mesh.indices.extend_from_slice(&[a0, b0, a1, a1, b0, b1]);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Мягкая цветная волна поперёк окна.
#[allow(clippy::too_many_arguments)]
fn paint_wave(
    painter: &egui::Painter,
    screen: Rect,
    cy: f32,
    amp: f32,
    freq: f32,
    phase: f32,
    thick: f32,
    breath: f32,
    color: Color32,
) {
    const N: usize = 96;
    let (w, h) = (screen.width(), screen.height());
    let half = thick * h * 0.5;
    let mut mesh = egui::Mesh::with_texture(TextureId::default());
    for i in 0..=N {
        let t = i as f32 / N as f32;
        let x = screen.left() - w * 0.05 + t * w * 1.1;
        let y = screen.top() + h * (cy + amp * (std::f32::consts::TAU * freq * t + phase).sin());
        // Толщина «дышит» вдоль волны — выглядит живее.
        let k = 0.65 + 0.35 * (std::f32::consts::TAU * (freq * 0.5 * t) + phase * 1.7 + breath).sin();
        let hw = half * k;
        mesh.colored_vertex(Pos2::new(x, y - hw), Color32::TRANSPARENT);
        mesh.colored_vertex(Pos2::new(x, y), color);
        mesh.colored_vertex(Pos2::new(x, y + hw), Color32::TRANSPARENT);
    }
    for i in 0..N as u32 {
        let a = 3 * i;
        let b = 3 * (i + 1);
        mesh.indices
            .extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1, a + 1, b + 1, a + 2, a + 2, b + 1, b + 2]);
    }
    painter.add(Shape::mesh(mesh));
}

pub(super) fn paint_radial_bloom(painter: &egui::Painter, center: Pos2, radius: f32, inner: Color32) {
    const SEGMENTS: usize = 56;
    let mut mesh = egui::Mesh::with_texture(TextureId::default());
    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: egui::epaint::WHITE_UV,
        color: inner,
    });

    let [ir, ig, ib, ia] = inner.to_srgba_unmultiplied();
    let mid_color = Color32::from_rgba_unmultiplied(ir, ig, ib, (ia as f32 * 0.42) as u8);

    let mid_r = radius * 0.52;
    for i in 0..SEGMENTS {
        let a = std::f32::consts::TAU * (i as f32 / SEGMENTS as f32);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: Pos2::new(center.x + mid_r * a.cos(), center.y + mid_r * a.sin()),
            uv: egui::epaint::WHITE_UV,
            color: mid_color,
        });
    }
    for i in 0..SEGMENTS {
        let a = std::f32::consts::TAU * (i as f32 / SEGMENTS as f32);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin()),
            uv: egui::epaint::WHITE_UV,
            color: Color32::TRANSPARENT,
        });
    }

    for i in 0..SEGMENTS {
        let next = (i + 1) % SEGMENTS;
        let m0 = (1 + i) as u32;
        let m1 = (1 + next) as u32;
        let o0 = (1 + SEGMENTS + i) as u32;
        let o1 = (1 + SEGMENTS + next) as u32;

        mesh.indices.extend_from_slice(&[0, m0, m1]);
        mesh.indices.extend_from_slice(&[m0, o0, m1]);
        mesh.indices.extend_from_slice(&[m1, o0, o1]);
    }

    painter.add(Shape::mesh(mesh));
}

/// Сколько отрезков брать на один скруглённый угол. Раньше было всегда 8 —
/// на крупных радиусах (20+ px, да ещё при масштабе 125–150 %) видны грани.
/// Один отрезок на пункт радиуса даёт ошибку меньше 0,1 px.
pub(super) fn corner_steps_for(radius: f32) -> usize {
    (radius.max(0.0).ceil() as usize).clamp(8, 48)
}

pub(super) fn rounded_rect_perimeter(rect: Rect, radius: f32, corner_steps: usize) -> Vec<Pos2> {
    let r = radius
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5)
        .max(0.0);
    let steps = corner_steps.max(2);
    let mut pts = Vec::with_capacity(steps * 4 + 4);

    // Clockwise starting from top-left corner arc (-PI .. -FRAC_PI_2)
    let corners = [
        (
            Pos2::new(rect.left() + r, rect.top() + r),
            -std::f32::consts::PI,
            -std::f32::consts::FRAC_PI_2,
        ),
        (
            Pos2::new(rect.right() - r, rect.top() + r),
            -std::f32::consts::FRAC_PI_2,
            0.0,
        ),
        (
            Pos2::new(rect.right() - r, rect.bottom() - r),
            0.0,
            std::f32::consts::FRAC_PI_2,
        ),
        (
            Pos2::new(rect.left() + r, rect.bottom() - r),
            std::f32::consts::FRAC_PI_2,
            std::f32::consts::PI,
        ),
    ];

    for (c, a0, a1) in corners {
        for s in 0..=steps {
            let t = s as f32 / steps as f32;
            let a = a0 + (a1 - a0) * t;
            pts.push(Pos2::new(c.x + r * a.cos(), c.y + r * a.sin()));
        }
    }
    pts
}

pub(super) fn blend_over(dst: Color32, src: Color32, weight: f32) -> Color32 {
    let w = weight.clamp(0.0, 1.0);
    let [sr, sg, sb, sa_u8] = src.to_srgba_unmultiplied();
    let sa = (sa_u8 as f32 / 255.0) * w;
    if sa <= 0.001 {
        return dst;
    }
    let [dr, dg, db, da_u8] = dst.to_srgba_unmultiplied();
    let da = da_u8 as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 0.001 {
        return Color32::TRANSPARENT;
    }
    let mix_ch = |dc: u8, sc: u8| -> u8 {
        let d = dc as f32 / 255.0;
        let s = sc as f32 / 255.0;
        let out = (s * sa + d * da * (1.0 - sa)) / out_a;
        (out.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    Color32::from_rgba_unmultiplied(
        mix_ch(dr, sr),
        mix_ch(dg, sg),
        mix_ch(db, sb),
        (out_a.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

pub(super) fn build_liquid_glass_shapes(
    rect: Rect,
    base_fill: Color32,
    variant: GlassVariant,
    pointer: Option<Pos2>,
    pal: &ThemePalette,
) -> Vec<Shape> {
    if rect.width() <= 2.0 || rect.height() <= 2.0 {
        return Vec::new();
    }

    if crate::lens::available() {
        return vec![crate::lens::shape(rect, lens_panel_style(variant, base_fill, pal))];
    }

    let mut shapes = Vec::with_capacity(5);
    let r = variant.radius as f32;
    let cr = CornerRadius::same(variant.radius);

    // Inset mesh by 0.5px so outer rect_stroke provides crisp anti-aliased edge
    let inner_rect = rect.shrink(0.5);
    let perim = rounded_rect_perimeter(inner_rect, (r - 0.5).max(1.0), corner_steps_for(r));
    let n = perim.len();
    let center = inner_rect.center();

    let eval_optical_color = |p: Pos2| -> Color32 {
        let tx = ((p.x - inner_rect.left()) / inner_rect.width().max(1.0)).clamp(0.0, 1.0);
        let ty = ((p.y - inner_rect.top()) / inner_rect.height().max(1.0)).clamp(0.0, 1.0);

        let mut col = base_fill;

        if !variant.recessed {
            // Top-left diagonal optical specular reflection across glass surface
            let sheen_factor = ((1.0 - ty).powi(2)) * (1.0 - tx * 0.42);
            col = blend_over(col, pal.specular_sheen, sheen_factor);

            // Subtle internal caustic bounce near bottom-right bevel
            let bounce = (ty.powi(3)) * (0.35 + 0.65 * tx) * 0.55;
            col = blend_over(col, pal.caustic_bottom, bounce);

            // Real-time cursor-reactive refractive sheen
            if let Some(mp) = pointer {
                let expanded = rect.expand(40.0);
                if expanded.contains(mp) {
                    let dist = p.distance(mp);
                    let radius_glint = 250.0_f32;
                    if dist < radius_glint {
                        let k = (1.0 - dist / radius_glint).powi(2);
                        col = blend_over(col, pal.caustic_hover, k);
                    }
                }
            }
        } else {
            // Recessed pod: gentle inner top shadow / subtle bottom lift
            let lift = ty.powi(2) * 0.35;
            col = blend_over(col, pal.specular_sheen, lift);
        }

        col
    };

    // Multi-ring rounded mesh (center + 3 concentric rings) for silky 2D optical gradients
    let rings = [0.34_f32, 0.70_f32, 1.0_f32];
    let mut mesh = egui::Mesh::with_texture(TextureId::default());
    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: egui::epaint::WHITE_UV,
        color: eval_optical_color(center),
    });

    for &rf in &rings {
        for &bp in &perim {
            let p = Pos2::new(
                center.x + (bp.x - center.x) * rf,
                center.y + (bp.y - center.y) * rf,
            );
            mesh.vertices.push(egui::epaint::Vertex {
                pos: p,
                uv: egui::epaint::WHITE_UV,
                color: eval_optical_color(p),
            });
        }
    }

    for i in 0..n {
        let next = (i + 1) % n;
        // Center fan to ring 0
        mesh.indices
            .extend_from_slice(&[0, (1 + i) as u32, (1 + next) as u32]);

        // Ring-to-ring quads
        for r_idx in 0..(rings.len() - 1) {
            let base_a = 1 + r_idx * n;
            let base_b = 1 + (r_idx + 1) * n;
            let a0 = (base_a + i) as u32;
            let a1 = (base_a + next) as u32;
            let b0 = (base_b + i) as u32;
            let b1 = (base_b + next) as u32;
            mesh.indices.extend_from_slice(&[a0, b0, a1, a1, b0, b1]);
        }
    }
    shapes.push(Shape::mesh(mesh));

    let _ = cr;
    let outline = if variant.active {
        pal.rim_active
    } else {
        pal.rim_outer
    };
    let strength = if variant.active { 1.15 } else { 1.0 };
    shapes.extend(liquid_edge_shapes(
        rect,
        r,
        outline,
        strength,
        variant.recessed,
        pal,
    ));

    shapes
}

// ----------------------------------------------------------------------------
// Liquid Glass edge optics: gradient specular rim + inner bevel glow
// ----------------------------------------------------------------------------

/// Направленная подсветка края: свет падает сверху-слева.
/// Возвращает (блик сверху, отражённый свет снизу) в диапазоне 0..1.
pub(super) fn edge_light(p: Pos2, rect: Rect) -> (f32, f32) {
    let c = rect.center();
    let nx = (p.x - c.x) / (rect.width() * 0.5).max(1.0);
    let ny = (p.y - c.y) / (rect.height() * 0.5).max(1.0);
    let len = (nx * nx + ny * ny).sqrt().max(1e-3);
    let d = (nx / len) * -0.42 + (ny / len) * -0.91;
    (d.max(0.0).powf(1.5), (-d).max(0.0).powf(2.0))
}

pub(super) fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let [ar, ag, ab, aa] = a.to_srgba_unmultiplied();
    let [br, bg, bb, ba] = b.to_srgba_unmultiplied();
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(ar, br), l(ag, bg), l(ab, bb), l(aa, ba))
}

pub(super) fn scale_alpha(c: Color32, k: f32) -> Color32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, (a as f32 * k.clamp(0.0, 1.0)).round() as u8)
}

/// Кольцо между двумя скруглёнными контурами с цветом на каждой вершине.
pub(super) fn gradient_ring(
    outer_rect: Rect,
    outer_r: f32,
    inner_rect: Rect,
    inner_r: f32,
    light_rect: Rect,
    outer_col: impl Fn(f32, f32) -> Color32,
    inner_col: impl Fn(f32, f32) -> Color32,
) -> Shape {
    let steps = corner_steps_for(outer_r);
    let outer = rounded_rect_perimeter(outer_rect, outer_r, steps);
    let inner = rounded_rect_perimeter(inner_rect, inner_r.max(0.5), steps);
    let n = outer.len().min(inner.len());
    let mut mesh = egui::Mesh::with_texture(TextureId::default());
    for i in 0..n {
        let (top, bottom) = edge_light(outer[i], light_rect);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: outer[i],
            uv: egui::epaint::WHITE_UV,
            color: outer_col(top, bottom),
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: inner[i],
            uv: egui::epaint::WHITE_UV,
            color: inner_col(top, bottom),
        });
    }
    for i in 0..n {
        let j = (i + 1) % n;
        let (o0, i0, o1, i1) = (2 * i as u32, 2 * i as u32 + 1, 2 * j as u32, 2 * j as u32 + 1);
        mesh.indices.extend_from_slice(&[o0, i0, o1, o1, i0, i1]);
    }
    Shape::mesh(mesh)
}

/// Края «жидкого стекла»: тонкий контур, градиентный блик по ободу
/// (яркий сверху-слева, мягкий отражённый снизу-справа) и внутреннее
/// свечение фаски. Для утопленных элементов — внутренняя тень сверху.
pub(super) fn liquid_edge_shapes(
    rect: Rect,
    radius: f32,
    outline: Color32,
    strength: f32,
    recessed: bool,
    pal: &ThemePalette,
) -> Vec<Shape> {
    let mut shapes = Vec::with_capacity(3);
    if rect.width() < 4.0 || rect.height() < 4.0 {
        return shapes;
    }
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5);
    let s = strength.max(0.0);

    shapes.push(Shape::rect_stroke(
        rect,
        CornerRadius::same(r.round() as u8),
        Stroke::new(1.0_f32, outline),
        StrokeKind::Inside,
    ));

    let spec = pal.specular_top;
    let bounce = pal.caustic_bottom;
    let rim_w = 1.4_f32;
    let rim_inner = rect.shrink(rim_w);

    if recessed {
        // Утопленная «капсула»: тень сверху, светлый кант снизу
        let shade = pal.mix(Color32::from_rgba_unmultiplied(0, 4, 14, 110), Color32::from_rgba_unmultiplied(24, 44, 90, 20));
        let lip = scale_alpha(spec, pal.mix(0.55, 0.9));
        shapes.push(gradient_ring(
            rect,
            r,
            rim_inner,
            r - rim_w,
            rect,
            |t, b| {
                if t >= b {
                    scale_alpha(shade, t * s)
                } else {
                    scale_alpha(lip, b * s)
                }
            },
            |_, _| Color32::TRANSPARENT,
        ));
        let glow_w = (rect.height() * 0.22).clamp(2.0, 7.0);
        let inner = rect.shrink(1.0 + glow_w);
        if inner.width() > 2.0 && inner.height() > 2.0 {
            shapes.push(gradient_ring(
                rect.shrink(1.0),
                r - 1.0,
                inner,
                (r - 1.0 - glow_w).max(0.5),
                rect,
                |t, _| scale_alpha(shade, t * 0.8 * s),
                |_, _| Color32::TRANSPARENT,
            ));
        }
        if !pal.dark {
            shapes.push(Shape::rect_stroke(
                rect,
                CornerRadius::same(r.round() as u8),
                Stroke::new(1.0_f32, outline),
                StrokeKind::Inside,
            ));
        }
        return shapes;
    }

    // Градиентный specular-обод. В светлой теме он идёт на пиксель внутри
    // контура, иначе белый блик перекрывает обводку и края теряются.
    let (spec_outer, spec_outer_r, spec_inner, spec_inner_r) = pal.mix((rect, r, rim_inner, r - rim_w), (
            rect.shrink(1.0),
            r - 1.0,
            rect.shrink(1.0 + rim_w),
            r - 1.0 - rim_w,
        ));
    shapes.push(gradient_ring(
        spec_outer,
        spec_outer_r,
        spec_inner,
        spec_inner_r,
        rect,
        |t, b| {
            let top = scale_alpha(spec, (t * 1.05 * s).min(1.0));
            let bot = scale_alpha(bounce, (b * 1.6 * s).min(1.0));
            if t >= b { top } else { bot }
        },
        |t, b| {
            let top = scale_alpha(spec, (t * 0.35 * s).min(1.0));
            let bot = scale_alpha(bounce, (b * 0.5 * s).min(1.0));
            if t >= b { top } else { bot }
        },
    ));

    // Внутреннее свечение толстой стеклянной фаски
    let glow_w = (rect.height().min(rect.width()) * 0.16).clamp(2.5, 11.0);
    let inner = rect.shrink(1.0 + glow_w);
    if inner.width() > 2.0 && inner.height() > 2.0 {
        let glow = pal.mix(Color32::from_rgba_unmultiplied(200, 225, 255, 34), Color32::from_rgba_unmultiplied(255, 255, 255, 55));
        shapes.push(gradient_ring(
            rect.shrink(1.0),
            r - 1.0,
            inner,
            (r - 1.0 - glow_w).max(0.5),
            rect,
            |t, b| {
                if t >= b {
                    scale_alpha(glow, t * s)
                } else {
                    scale_alpha(bounce, b * 0.45 * s)
                }
            },
            |_, _| Color32::TRANSPARENT,
        ));
    }
    if !pal.dark {
        // Контур поверх бликов, чтобы край читался на белом
        shapes.push(Shape::rect_stroke(
            rect,
            CornerRadius::same(r.round() as u8),
            Stroke::new(1.0_f32, outline),
            StrokeKind::Inside,
        ));
    }
    shapes
}

/// Заливка скруглённого прямоугольника вертикальным градиентом.
pub(super) fn vertical_gradient_fill(rect: Rect, radius: f32, top: Color32, bottom: Color32) -> Shape {
    let perim = rounded_rect_perimeter(rect, radius, corner_steps_for(radius));
    let mut mesh = egui::Mesh::with_texture(TextureId::default());
    let col_at = |y: f32| lerp_color(top, bottom, (y - rect.top()) / rect.height().max(1.0));
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.center(),
        uv: egui::epaint::WHITE_UV,
        color: col_at(rect.center().y),
    });
    for p in &perim {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: *p,
            uv: egui::epaint::WHITE_UV,
            color: col_at(p.y),
        });
    }
    let n = perim.len() as u32;
    for i in 0..n {
        mesh.indices.extend_from_slice(&[0, 1 + i, 1 + (i + 1) % n]);
    }
    Shape::mesh(mesh)
}

/// Полная стеклянная капсула: градиентная заливка + жидкие края.
pub(super) fn liquid_capsule_shapes(
    rect: Rect,
    radius: f32,
    fill_top: Color32,
    fill_bottom: Color32,
    outline: Color32,
    strength: f32,
    pal: &ThemePalette,
) -> Vec<Shape> {
    if crate::lens::available() {
        return vec![crate::lens::shape(
            rect,
            lens_capsule_style(rect, radius, fill_top, fill_bottom, strength, pal),
        )];
    }
    let mut shapes = vec![vertical_gradient_fill(rect, radius, fill_top, fill_bottom)];
    shapes.extend(liquid_edge_shapes(rect, radius, outline, strength, false, pal));
    shapes
}

// ----------------------------------------------------------------------------
// Параметры шейдерного стекла (см. crate::lens)
// ----------------------------------------------------------------------------

/// Крупные панели: карточки, боковая панель, утопленные блоки.
pub(super) fn lens_panel_style(
    variant: GlassVariant,
    base_fill: Color32,
    pal: &ThemePalette,
) -> crate::lens::LensStyle {
    let r = variant.radius as f32;
    let [_, _, _, a] = base_fill.to_srgba_unmultiplied();
    // Альфа цвета из палитры — это «плотность» стекла.
    let density = a as f32 / 255.0;
    let base = crate::lens::LensStyle {
        radius: r,
        blur: 26.0,
        refraction: 16.0,
        bezel: (r * 1.1).clamp(10.0, 26.0),
        tint: [0.0; 3],
        tint_amount: 0.0,
        saturation: 1.6,
        rim: pal.mix(0.55, 0.85),
        lift: 0.0,
        dispersion: 0.30,
        outline: pal.mix(0.0, 1.0),
    };
    if variant.recessed {
        crate::lens::LensStyle {
            blur: 14.0,
            refraction: 5.0,
            bezel: (r * 0.8).clamp(5.0, 12.0),
            rim: base.rim * 0.45,
            dispersion: 0.0,
            ..base
        }
        .tinted(base_fill, (density * 0.85).min(0.75))
    } else if variant.active {
        crate::lens::LensStyle {
            rim: base.rim * 1.35,
            ..base
        }
        .tinted(pal.accent, pal.mix(0.30, 0.16))
    } else {
        base.tinted(base_fill, (density * 0.55).min(0.6))
    }
}

/// Маленькие плашки и бейджи: плотнее капсул, чтобы текст читался на любом фоне.
pub(super) fn lens_badge_style(rect: Rect, pal: &ThemePalette) -> crate::lens::LensStyle {
    let h = rect.height().min(rect.width());
    let base = pal.mix(Color32::from_rgb(14, 20, 36), Color32::from_rgb(250, 252, 255));
    crate::lens::LensStyle {
        radius: h * 0.5,
        blur: 8.0,
        refraction: (h * 0.25).clamp(2.0, 6.0),
        bezel: (h * 0.4).clamp(3.0, 8.0),
        tint: [0.0; 3],
        tint_amount: 0.0,
        saturation: 1.3,
        rim: pal.mix(0.5, 0.8),
        lift: 0.0,
        dispersion: 0.0,
        outline: pal.mix(0.0, 0.7),
    }
    .tinted(base, 0.55)
}

/// Капсулы: кнопки, пилюли меню, чипы, переключатели.
pub(super) fn lens_capsule_style(
    rect: Rect,
    radius: f32,
    fill_top: Color32,
    fill_bottom: Color32,
    strength: f32,
    pal: &ThemePalette,
) -> crate::lens::LensStyle {
    let fill = lerp_color(fill_top, fill_bottom, 0.5);
    let [_, _, _, a] = fill.to_srgba_unmultiplied();
    let alpha = a as f32 / 255.0;
    let h = rect.height().min(rect.width());
    crate::lens::LensStyle {
        radius,
        blur: 8.0,
        refraction: (h * 0.32).clamp(4.0, 12.0),
        bezel: (h * 0.42).clamp(5.0, 16.0),
        tint: [0.0; 3],
        tint_amount: 0.0,
        saturation: 1.5,
        rim: (pal.mix(0.75, 1.0)) * strength.clamp(0.4, 1.6),
        lift: pal.mix(0.03, 0.0),
        dispersion: 0.25,
        outline: pal.mix(0.0, 0.8),
    }
    // Цветные кнопки (акцент) — плотная заливка; «стеклянные» — почти прозрачные.
    .tinted(fill, if alpha > 0.5 { alpha * 0.9 } else { (alpha * 1.6).min(0.6) })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_liquid_capsule(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    fill_top: Color32,
    fill_bottom: Color32,
    outline: Color32,
    strength: f32,
    pal: &ThemePalette,
) {
    painter.extend(liquid_capsule_shapes(
        rect, radius, fill_top, fill_bottom, outline, strength, pal,
    ));
}

pub(super) fn show_glass_card(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    pal: &ThemePalette,
    active: bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) -> Rect {
    let pointer = ctx.input(|i| i.pointer.hover_pos());
    let mut glass_idx = None;

    let inner = egui::Frame::new()
        .shadow(pal.card_shadow)
        .corner_radius(CornerRadius::same(18))
        .inner_margin(Margin::same(17))
        .show(ui, |ui| {
            glass_idx = Some(ui.painter().add(Shape::Noop));
            add_contents(ui);
        });

    let rect = inner.response.rect;
    if let Some(idx) = glass_idx {
        let base = if active {
            pal.card_glass_active
        } else {
            pal.card_glass
        };
        let mut shapes = build_liquid_glass_shapes(
            rect,
            base,
            GlassVariant {
                radius: 18,
                active,
                recessed: false,
            },
            pointer,
            pal,
        );
        if active {
            // Активный аккаунт: тонкое акцентное кольцо и мягкое свечение
            // вокруг — заметно, но в стиле остального стекла.
            shapes.push(Shape::rect_stroke(
                rect.expand(1.5),
                CornerRadius::same(20),
                Stroke::new(3.0_f32, scale_alpha(pal.accent, pal.mix(0.22, 0.16))),
                egui::StrokeKind::Outside,
            ));
            shapes.push(Shape::rect_stroke(
                rect,
                CornerRadius::same(18),
                Stroke::new(1.5_f32, scale_alpha(pal.accent, pal.mix(0.85, 0.7))),
                egui::StrokeKind::Inside,
            ));
        }
        ui.painter().set(idx, Shape::Vec(shapes));
    }
    rect
}

pub(super) fn show_glass_pod(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    radius: u8,
    margin: Margin,
    add_contents: impl FnOnce(&mut egui::Ui),
) -> Rect {
    let mut glass_idx = None;
    let inner = egui::Frame::new()
        .corner_radius(CornerRadius::same(radius))
        .inner_margin(margin)
        .show(ui, |ui| {
            glass_idx = Some(ui.painter().add(Shape::Noop));
            add_contents(ui);
        });

    let rect = inner.response.rect;
    if let Some(idx) = glass_idx {
        let shapes = build_liquid_glass_shapes(
            rect,
            pal.pod_glass,
            GlassVariant {
                radius,
                active: false,
                recessed: true,
            },
            None,
            pal,
        );
        ui.painter().set(idx, Shape::Vec(shapes));
    }
    rect
}

// ============================================================================
// Плавная смена темы: значения смешиваются по ходу перехода
// ============================================================================

/// Что можно плавно смешать между тёмной и светлой темой.
pub(super) trait Mix: Copy {
    fn mix(dark: Self, light: Self, t: f32) -> Self;
}

impl Mix for f32 {
    fn mix(a: Self, b: Self, t: f32) -> Self {
        a + (b - a) * t
    }
}

impl Mix for u8 {
    fn mix(a: Self, b: Self, t: f32) -> Self {
        (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8
    }
}

impl Mix for i8 {
    fn mix(a: Self, b: Self, t: f32) -> Self {
        (a as f32 + (b as f32 - a as f32) * t).round().clamp(-128.0, 127.0) as i8
    }
}

impl Mix for Color32 {
    /// Смешивание премультиплицированных компонент — без вспышек белого
    /// при переходе от полупрозрачного цвета к плотному.
    fn mix(a: Self, b: Self, t: f32) -> Self {
        Color32::from_rgba_premultiplied(
            u8::mix(a.r(), b.r(), t),
            u8::mix(a.g(), b.g(), t),
            u8::mix(a.b(), b.b(), t),
            u8::mix(a.a(), b.a(), t),
        )
    }
}

impl<T: Mix, const N: usize> Mix for [T; N] {
    fn mix(a: Self, b: Self, t: f32) -> Self {
        std::array::from_fn(|i| T::mix(a[i], b[i], t))
    }
}

impl Mix for Shadow {
    fn mix(a: Self, b: Self, t: f32) -> Self {
        Shadow {
            offset: Mix::mix(a.offset, b.offset, t),
            blur: Mix::mix(a.blur, b.blur, t),
            spread: Mix::mix(a.spread, b.spread, t),
            color: Mix::mix(a.color, b.color, t),
        }
    }
}

macro_rules! impl_mix_tuple {
    ($($n:ident $i:tt),+) => {
        impl<$($n: Mix),+> Mix for ($($n,)+) {
            fn mix(a: Self, b: Self, t: f32) -> Self {
                ($($n::mix(a.$i, b.$i, t),)+)
            }
        }
    };
}
impl_mix_tuple!(A 0, B 1);
impl_mix_tuple!(A 0, B 1, C 2);
impl_mix_tuple!(A 0, B 1, C 2, D 3);
impl_mix_tuple!(A 0, B 1, C 2, D 3, E 4);
impl_mix_tuple!(A 0, B 1, C 2, D 3, E 4, F 5);

fn theme_mix_id() -> egui::Id {
    egui::Id::new("ant_theme_mix")
}

/// Ход перехода темы (0 — тёмная, 1 — светлая); его ведёт слайдер темы.
pub(super) fn theme_mix(ctx: &egui::Context) -> Option<f32> {
    ctx.data(|d| d.get_temp::<f32>(theme_mix_id()))
}

pub(super) fn set_theme_mix(ctx: &egui::Context, t: f32) {
    ctx.data_mut(|d| d.insert_temp(theme_mix_id(), t.clamp(0.0, 1.0)));
}

impl Mix for Rect {
    fn mix(a: Self, b: Self, t: f32) -> Self {
        Rect::from_min_max(a.min.lerp(b.min, t), a.max.lerp(b.max, t))
    }
}
