//! Кнопки, переключатели, пилюли, индикаторы, эмблема.

use super::*;

pub(super) fn primary_button(
    ui: &mut egui::Ui,
    label: &str,
    enabled: bool,
    pal: &ThemePalette,
) -> egui::Response {
    let font = semibold_font(12.4);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), pal.accent_text);
    let desired_w = (galley.size().x + 28.0).max(96.0);
    let height = 30.0_f32;
    let radius = 15_u8;

    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(desired_w, height),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );

    let hover_t = ui
        .ctx()
        .animate_bool_with_time(resp.id, enabled && resp.hovered(), 0.16);
    let press = enabled && resp.is_pointer_button_down_on();
    let rect = if press { rect.shrink(0.8) } else { rect };

    let [ar, ag, ab, _] = pal.accent.to_srgba_unmultiplied();
    let base = if !enabled {
        Color32::from_rgba_unmultiplied(ar, ag, ab, 108)
    } else {
        lerp_color(pal.accent, pal.accent_hover, hover_t)
    };
    let top = blend_over(base, Color32::WHITE, 0.24 + 0.08 * hover_t);
    let bottom = blend_over(base, Color32::from_rgb(20, 40, 120), 0.18);

    let painter = ui.painter();
    if enabled {
        // Цветное свечение под каплей
        let glow_a = 26.0 + 46.0 * hover_t;
        for (grow, k) in [(6.0_f32, 0.35_f32), (3.0, 0.6), (1.5, 1.0)] {
            painter.rect_filled(
                rect.expand(grow).translate(Vec2::new(0.0, 2.0)),
                CornerRadius::same(radius + grow as u8),
                Color32::from_rgba_unmultiplied(ar, ag, ab, (glow_a * k * 0.5) as u8),
            );
        }
    }
    paint_liquid_capsule(
        painter,
        rect,
        radius as f32,
        top,
        bottom,
        Color32::from_rgba_unmultiplied(210, 232, 255, if enabled { 120 } else { 50 }),
        if enabled { 1.0 + 0.3 * hover_t } else { 0.4 },
        &ThemePalette {
            specular_top: Color32::from_rgba_unmultiplied(255, 255, 255, 200),
            caustic_bottom: Color32::from_rgba_unmultiplied(170, 215, 255, 120),
            ..ThemePalette::from_dark(true)
        },
    );

    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        font,
        if enabled {
            pal.accent_text
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 165)
        },
    );
    resp
}

pub(super) fn glass_button(
    ui: &mut egui::Ui,
    label: &str,
    enabled: bool,
    pal: &ThemePalette,
) -> egui::Response {
    frosted_capsule_button(ui, label, enabled, 30.0, 15, 12.4, 24.0, pal)
}

pub(super) fn small_glass_button(
    ui: &mut egui::Ui,
    label: &str,
    enabled: bool,
    pal: &ThemePalette,
) -> egui::Response {
    frosted_capsule_button(ui, label, enabled, 24.0, 12, 11.5, 18.0, pal)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn frosted_capsule_button(
    ui: &mut egui::Ui,
    label: &str,
    enabled: bool,
    height: f32,
    radius: u8,
    font_size: f32,
    pad_x: f32,
    pal: &ThemePalette,
) -> egui::Response {
    let font = semibold_font(font_size);
    let fg = if !enabled {
        let [tr, tg, tb, _] = pal.text_secondary.to_srgba_unmultiplied();
        Color32::from_rgba_unmultiplied(tr, tg, tb, 155)
    } else {
        pal.text
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), fg);
    let desired_w = (galley.size().x + pad_x).max(height * 1.6);

    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(desired_w, height),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );

    let hover_t = ui
        .ctx()
        .animate_bool_with_time(resp.id, enabled && resp.hovered(), 0.16);
    let press = enabled && resp.is_pointer_button_down_on();
    let rect = if press { rect.shrink(0.8) } else { rect };

    let [br, bg_ch, bb, ba] = pal.btn_glass.to_srgba_unmultiplied();
    let fill = if !enabled {
        Color32::from_rgba_unmultiplied(br, bg_ch, bb, (ba as f32 * 0.55) as u8)
    } else {
        lerp_color(pal.btn_glass, pal.btn_glass_hover, hover_t)
    };
    let (top, bottom) = pal.mix((
            blend_over(fill, Color32::from_rgba_unmultiplied(255, 255, 255, 40), 1.0),
            scale_alpha(fill, 0.7),
        ), (
            blend_over(fill, Color32::WHITE, 0.5),
            blend_over(fill, Color32::from_rgba_unmultiplied(214, 226, 246, 255), 0.35),
        ));
    let rim = lerp_color(pal.btn_rim, pal.btn_rim_hover, hover_t);

    let painter = ui.painter();
    if enabled {
        // Мягкая тень: капля «парит» над стеклом карточки
        let (a, dy) = pal.mix((50.0, 2.0), (12.0, 1.0));
        painter.rect_filled(
            rect.translate(Vec2::new(0.0, dy)).expand(0.5),
            CornerRadius::same(radius + 1),
            Color32::from_rgba_unmultiplied(10, 24, 60, (a * (1.0 + 0.6 * hover_t)) as u8),
        );
    }
    paint_liquid_capsule(
        painter,
        rect,
        radius as f32,
        top,
        bottom,
        rim,
        if enabled { 0.85 + 0.35 * hover_t } else { 0.35 },
        pal,
    );

    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        font,
        fg,
    );
    resp
}

/// Чип выбора: выбранный — стеклянная капсула с акцентом, остальные — обычные.
pub(super) fn render_choice_chip(
    ui: &mut egui::Ui,
    label: &str,
    selected: bool,
    pal: &ThemePalette,
) -> egui::Response {
    if !selected {
        return small_glass_button(ui, label, true, pal);
    }
    let font = semibold_font(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), pal.text);
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new((galley.size().x + 18.0).max(38.0), 24.0),
        egui::Sense::click(),
    );
    let (top, bottom) = pal.mix((
            Color32::from_rgba_unmultiplied(92, 150, 255, 90),
            Color32::from_rgba_unmultiplied(58, 110, 255, 50),
        ), (
            Color32::from_rgba_unmultiplied(232, 240, 255, 250),
            Color32::from_rgba_unmultiplied(210, 226, 255, 235),
        ));
    let painter = ui.painter();
    paint_liquid_capsule(painter, rect, 12.0, top, bottom, pal.accent_border, 1.0, pal);
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        font,
        pal.mix(Color32::WHITE, pal.accent),
    );
    resp
}

pub(super) fn ghost_button(
    ui: &mut egui::Ui,
    label: &str,
    enabled: bool,
    pal: &ThemePalette,
) -> egui::Response {
    let btn = egui::Button::new(RichText::new(label).size(12.0).color(if enabled {
        pal.muted
    } else {
        pal.divider
    }))
    .fill(Color32::TRANSPARENT)
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(12));
    ui.add_enabled(enabled, btn)
}

pub(super) fn trash_icon_button(
    ui: &mut egui::Ui,
    enabled: bool,
    pal: &ThemePalette,
) -> egui::Response {
    let size = Vec2::splat(30.0);
    let (rect, resp) = ui.allocate_exact_size(
        size,
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    let hover_t = ui
        .ctx()
        .animate_bool_with_time(resp.id, enabled && resp.hovered(), 0.16);
    let press = enabled && resp.is_pointer_button_down_on();
    let rect = if press { rect.shrink(0.8) } else { rect };

    let [br, bg_ch, bb, ba] = pal.btn_glass.to_srgba_unmultiplied();
    let base_fill = if !enabled {
        Color32::from_rgba_unmultiplied(br, bg_ch, bb, (ba as f32 * 0.55) as u8)
    } else {
        lerp_color(pal.btn_glass, pal.danger_bg, hover_t)
    };
    let (top, bottom) = pal.mix((
            blend_over(base_fill, Color32::from_rgba_unmultiplied(255, 255, 255, 40), 1.0),
            scale_alpha(base_fill, 0.7),
        ), (
            blend_over(base_fill, Color32::WHITE, 0.5),
            blend_over(base_fill, Color32::from_rgba_unmultiplied(214, 226, 246, 255), 0.35),
        ));
    let rim = lerp_color(pal.btn_rim, pal.danger_border, hover_t);
    let icon_col = if !enabled {
        pal.muted
    } else {
        lerp_color(pal.text, pal.danger_fg, hover_t)
    };

    let painter = ui.painter();
    if enabled {
        let (a, dy) = pal.mix((50.0, 2.0), (12.0, 1.0));
        painter.rect_filled(
            rect.translate(Vec2::new(0.0, dy)).expand(0.5),
            CornerRadius::same(16),
            Color32::from_rgba_unmultiplied(10, 24, 60, (a * (1.0 + 0.6 * hover_t)) as u8),
        );
    }
    paint_liquid_capsule(
        painter,
        rect,
        15.0,
        top,
        bottom,
        rim,
        if enabled { 0.85 + 0.35 * hover_t } else { 0.35 },
        pal,
    );

    let c = rect.center();
    let s = Stroke::new(1.65_f32, icon_col);
    // Крышка корзины + ручка
    painter.line_segment(
        [Pos2::new(c.x - 5.6, c.y - 3.6), Pos2::new(c.x + 5.6, c.y - 3.6)],
        s,
    );
    painter.line_segment(
        [Pos2::new(c.x - 2.2, c.y - 5.6), Pos2::new(c.x + 2.2, c.y - 5.6)],
        s,
    );
    // Контур ведра
    let body = vec![
        Pos2::new(c.x - 4.4, c.y - 3.4),
        Pos2::new(c.x - 3.6, c.y + 5.4),
        Pos2::new(c.x + 3.6, c.y + 5.4),
        Pos2::new(c.x + 4.4, c.y - 3.4),
    ];
    painter.add(Shape::line(body, s));
    painter.line_segment(
        [Pos2::new(c.x - 1.5, c.y - 1.2), Pos2::new(c.x - 1.2, c.y + 3.2)],
        s,
    );
    painter.line_segment(
        [Pos2::new(c.x + 1.5, c.y - 1.2), Pos2::new(c.x + 1.2, c.y + 3.2)],
        s,
    );

    resp
}

pub(super) fn danger_button(ui: &mut egui::Ui, label: &str, pal: &ThemePalette) -> egui::Response {
    let font = semibold_font(12.4);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), pal.danger_fg);
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new((galley.size().x + 24.0).max(48.0), 30.0),
        egui::Sense::click(),
    );
    let hover_t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.16);
    let [dr, dg, db, da] = pal.danger_bg.to_srgba_unmultiplied();
    let fill = Color32::from_rgba_unmultiplied(
        dr,
        dg,
        db,
        (da as f32 * (1.0 + 0.8 * hover_t)).min(255.0) as u8,
    );
    let painter = ui.painter();
    paint_liquid_capsule(
        painter,
        rect,
        15.0,
        blend_over(fill, Color32::from_rgba_unmultiplied(255, 255, 255, 40), 1.0),
        fill,
        pal.danger_border,
        0.8 + 0.3 * hover_t,
        pal,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        font,
        pal.danger_fg,
    );
    resp
}

pub(super) fn draw_glass_divider(ui: &mut egui::Ui, pal: &ThemePalette) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, pal.divider);
}


pub(super) fn paint_nav_icon(painter: &egui::Painter, tab: NavTab, center: Pos2, color: Color32) {
    let s = Stroke::new(1.5_f32, color);
    match tab {
        NavTab::Accounts => {
            painter.circle_stroke(Pos2::new(center.x, center.y - 3.0), 3.0, s);
            let mut arc = Vec::new();
            for i in 0..=10 {
                let t = std::f32::consts::PI + std::f32::consts::PI * (i as f32 / 10.0);
                arc.push(Pos2::new(
                    center.x + 5.8 * t.cos(),
                    center.y + 6.2 + 4.2 * t.sin(),
                ));
            }
            painter.add(Shape::line(arc, s));
        }
        NavTab::Patcher => {
            let top = Pos2::new(center.x, center.y - 6.5);
            let tl = Pos2::new(center.x - 5.5, center.y - 4.2);
            let tr = Pos2::new(center.x + 5.5, center.y - 4.2);
            let bl = Pos2::new(center.x - 4.5, center.y + 2.0);
            let br = Pos2::new(center.x + 4.5, center.y + 2.0);
            let bot = Pos2::new(center.x, center.y + 6.8);
            painter.add(Shape::closed_line(vec![top, tr, br, bot, bl, tl], s));
        }
        NavTab::Settings => {
            for (dy, knob_dx) in [(-4.2_f32, -2.2_f32), (0.0, 2.5), (4.2, -1.0)] {
                let y = center.y + dy;
                painter.line_segment([Pos2::new(center.x - 6.0, y), Pos2::new(center.x + 6.0, y)], s);
                painter.circle_filled(Pos2::new(center.x + knob_dx, y), 2.1, color);
            }
        }
    }
}

pub(super) fn render_nav_item(
    ui: &mut egui::Ui,
    tab: NavTab,
    label: &str,
    selected: bool,
    pal: &ThemePalette,
) -> (bool, Rect) {
    let desired = Vec2::new(ui.available_width(), 40.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    let hovered = resp.hovered();
    let painter = ui.painter();

    // Подложка выбранного пункта рисуется отдельно (paint_nav_pill) и плавно
    // переезжает между пунктами; здесь — только мягкий hover.
    let hover_t = ui
        .ctx()
        .animate_bool_with_time(resp.id, hovered && !selected, 0.14);
    if hover_t > 0.01 {
        painter.rect_filled(rect, CornerRadius::same(13), scale_alpha(pal.btn_glass, hover_t));
        painter.rect_stroke(
            rect,
            CornerRadius::same(13),
            Stroke::new(1.0_f32, scale_alpha(pal.btn_rim, hover_t)),
            StrokeKind::Inside,
        );
    }

    let icon_color = if selected {
        pal.mix(Color32::from_rgb(132, 192, 255), pal.accent)
    } else if hovered {
        pal.text
    } else {
        pal.muted
    };
    paint_nav_icon(
        painter,
        tab,
        Pos2::new(rect.left() + 20.0, rect.center().y),
        icon_color,
    );

    let text_color = if selected || hovered {
        pal.text
    } else {
        pal.text_secondary
    };
    let font = if selected {
        semibold_font(13.8)
    } else {
        FontId::proportional(13.8)
    };
    painter.text(
        Pos2::new(rect.left() + 37.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        font,
        text_color,
    );

    (resp.clicked(), rect)
}

/// Стеклянная «капля» выбранного пункта меню.
pub(super) fn nav_pill_shapes(rect: Rect, pal: &ThemePalette) -> Vec<Shape> {
    let (top, bottom) = pal.mix((
            Color32::from_rgba_unmultiplied(92, 150, 255, 78),
            Color32::from_rgba_unmultiplied(58, 110, 255, 40),
        ), (
            Color32::from_rgba_unmultiplied(255, 255, 255, 235),
            Color32::from_rgba_unmultiplied(226, 236, 255, 200),
        ));
    let mut shapes = vec![Shape::rect_filled(
        rect.expand(2.0).translate(Vec2::new(0.0, 2.0)),
        CornerRadius::same(15),
        scale_alpha(pal.accent, pal.mix(0.14, 0.10)),
    )];
    shapes.extend(liquid_capsule_shapes(
        rect,
        13.0,
        top,
        bottom,
        pal.accent_border,
        1.15,
        pal,
    ));
    let bar = Rect::from_min_size(
        Pos2::new(rect.left() + 3.0, rect.top() + 11.0),
        Vec2::new(3.0, rect.height() - 22.0),
    );
    shapes.push(Shape::rect_filled(bar, CornerRadius::same(2), pal.accent));
    shapes
}

/// Переключатель темы в духе macOS: одна стеклянная «капля» пружинисто
/// переезжает между «Тёмная» и «Светлая» и растягивается на ходу. Её можно
/// тащить мышью. Возвращает `Some(dark)`, когда пользователь выбрал тему.
pub(super) fn theme_slider(
    ui: &mut egui::Ui,
    width: f32,
    is_dark: bool,
    lang: Lang,
    pal: &ThemePalette,
) -> Option<bool> {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(width, 28.0), egui::Sense::click_and_drag());
    let id = resp.id;
    let half = rect.width() * 0.5;
    let frac_at = |x: f32| ((x - rect.left() - half * 0.5) / half).clamp(0.0, 1.0);

    // 0 — «Тёмная» (слева), 1 — «Светлая» (справа).
    let mut target = if is_dark { 0.0 } else { 1.0 };
    let mut choice = None;
    let pointer_x = resp.interact_pointer_pos().map(|p| p.x);
    if resp.dragged() {
        if let Some(x) = pointer_x {
            target = frac_at(x);
        }
    }
    if resp.drag_stopped() || resp.clicked() {
        if let Some(x) = pointer_x.or_else(|| resp.hover_pos().map(|p| p.x)) {
            let dark = x < rect.center().x;
            target = if dark { 0.0 } else { 1.0 };
            if dark != is_dark {
                choice = Some(dark);
            }
        }
    }

    // Пружина с лёгким перелётом — движение «живое», как у macOS.
    let key = id.with("spring");
    let (mut pos, mut vel) = ui.data(|d| d.get_temp::<(f32, f32)>(key)).unwrap_or((target, 0.0));
    let dt = ui.input(|i| i.stable_dt).clamp(0.001, 1.0 / 30.0);
    const K: f32 = 230.0;
    let damping = 2.0 * K.sqrt() * 0.68;
    for _ in 0..4 {
        let h = dt / 4.0;
        vel += (K * (target - pos) - damping * vel) * h;
        pos += vel * h;
    }
    if (target - pos).abs() < 0.0005 && vel.abs() < 0.005 {
        pos = target;
        vel = 0.0;
    } else {
        ui.ctx().request_repaint();
    }
    ui.data_mut(|d| d.insert_temp(key, (pos, vel)));
    // Палитра всего окна следует за каплей: тема перетекает по ходу движения.
    set_theme_mix(ui.ctx(), pos);

    let painter = ui.painter();

    // Подсветка той половины, над которой курсор (кроме выбранной).
    if let Some(h) = resp.hover_pos() {
        let right = h.x >= rect.center().x;
        if right != (pos > 0.5) && !resp.dragged() {
            let seg = if right {
                Rect::from_min_max(Pos2::new(rect.center().x, rect.top()), rect.max)
            } else {
                Rect::from_min_max(rect.min, Pos2::new(rect.center().x, rect.bottom()))
            };
            painter.rect_filled(seg.shrink(1.0), CornerRadius::same(14), pal.btn_glass);
        }
    }

    // Капля: растягивается по скорости и чуть сплющивается, пока едет.
    let stretch = (vel.abs() * 0.045).min(0.28);
    let press = if resp.is_pointer_button_down_on() { 0.04 } else { 0.0 };
    let w = half * (1.0 + stretch + press);
    let h = rect.height() * (1.0 - stretch * 0.22 + press * 0.5);
    let cx = (rect.left() + half * 0.5 + pos * half).clamp(rect.left() + w * 0.5, rect.right() - w * 0.5);
    let thumb = Rect::from_center_size(Pos2::new(cx, rect.center().y), Vec2::new(w, h));
    let (top, bottom) = pal.mix((
            Color32::from_rgba_unmultiplied(255, 255, 255, 46),
            Color32::from_rgba_unmultiplied(255, 255, 255, 18),
        ), (
            Color32::from_rgba_unmultiplied(255, 255, 255, 250),
            Color32::from_rgba_unmultiplied(236, 242, 252, 230),
        ));
    painter.add(Shape::rect_filled(
        thumb.translate(Vec2::new(0.0, 1.5)),
        CornerRadius::same(14),
        Color32::from_rgba_unmultiplied(0, 8, 30, pal.mix(60, 18)),
    ));
    painter.extend(liquid_capsule_shapes(
        thumb,
        thumb.height() * 0.5,
        top,
        bottom,
        pal.btn_rim_hover,
        1.0,
        pal,
    ));

    // Иконки и подписи; насколько половина «выбрана» — по положению капли.
    let t = pos.clamp(0.0, 1.0);
    for (i, label) in [tr(lang, "Тёмная", "Dark"), tr(lang, "Светлая", "Light")]
        .into_iter()
        .enumerate()
    {
        let k = if i == 0 { 1.0 - t } else { t }; // 1 — капля здесь
        let seg_c = Pos2::new(rect.left() + half * (i as f32 + 0.5), rect.center().y);
        let font = FontId::proportional(12.0);
        let text_w = painter
            .layout_no_wrap(label.to_owned(), semibold_font(12.0), pal.text)
            .size()
            .x;
        let icon_w = 14.0;
        let gap = 6.0;
        let left = seg_c.x - (icon_w + gap + text_w) * 0.5;
        let icon_c = Pos2::new(left + icon_w * 0.5, seg_c.y);
        let fg = lerp_color(pal.muted, pal.text, k);
        let icon_col = if i == 0 {
            lerp_color(pal.muted, pal.mix(Color32::from_rgb(196, 214, 255), Color32::from_rgb(92, 112, 190)), k)
        } else {
            lerp_color(pal.muted, Color32::from_rgb(255, 178, 36), k)
        };
        if i == 0 {
            paint_moon(painter, icon_c, 5.6, -0.35 * (1.0 - k), icon_col);
        } else {
            paint_sun(painter, icon_c, k, icon_col);
        }
        painter.text(
            Pos2::new(left + icon_w + gap, seg_c.y),
            egui::Align2::LEFT_CENTER,
            label,
            if k > 0.5 { semibold_font(12.0) } else { font },
            fg,
        );
    }

    resp.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::RadioButton,
            true,
            is_dark,
            if is_dark {
                tr(lang, "Тема: тёмная", "Theme: dark")
            } else {
                tr(lang, "Тема: светлая", "Theme: light")
            },
        )
    });
    choice
}

/// Залитый полумесяц: внешний круг минус сдвинутый внутренний.
/// `tilt` — поворот в радианах (луна чуть «качается», когда её выбирают).
fn paint_moon(painter: &egui::Painter, c: Pos2, r: f32, tilt: f32, color: Color32) {
    use std::f32::consts::{PI, TAU};
    let dir = Vec2::angled(-0.75 + tilt); // вырез — вверх-вправо
    let r1 = r * 0.82;
    let c1 = c + dir * (r * 0.62);
    let d = r * 0.62;
    // Точки пересечения окружностей.
    let a = (r * r - r1 * r1 + d * d) / (2.0 * d);
    let alpha = (a / r).clamp(-1.0, 1.0).acos();
    let phi = dir.angle();
    const N: usize = 28;
    let mut outer = Vec::with_capacity(N + 1);
    let mut inner = Vec::with_capacity(N + 1);
    let p_start = c + Vec2::angled(phi + alpha) * r;
    let p_end = c + Vec2::angled(phi - alpha) * r;
    let s1 = (p_start - c1).angle();
    let mut e1 = (p_end - c1).angle();
    // Дуга внутреннего круга, проходящая со стороны центра луны.
    let toward = (c - c1).angle();
    let wrap = |x: f32| (x + PI).rem_euclid(TAU) - PI;
    let mut delta = wrap(e1 - s1);
    if wrap(s1 + delta * 0.5 - toward).abs() > PI * 0.5 {
        delta -= delta.signum() * TAU;
    }
    e1 = s1 + delta;
    for i in 0..=N {
        let f = i as f32 / N as f32;
        let ao = phi + alpha + f * (TAU - 2.0 * alpha);
        outer.push(c + Vec2::angled(ao) * r);
        inner.push(c1 + Vec2::angled(s1 + f * (e1 - s1)) * r1);
    }
    let mut mesh = egui::Mesh::with_texture(egui::TextureId::default());
    for i in 0..=N {
        mesh.colored_vertex(outer[i], color);
        mesh.colored_vertex(inner[i], color);
    }
    for i in 0..N as u32 {
        let (o0, i0, o1, i1) = (2 * i, 2 * i + 1, 2 * i + 2, 2 * i + 3);
        mesh.indices.extend_from_slice(&[o0, i0, o1, o1, i0, i1]);
    }
    painter.add(Shape::mesh(mesh));
}

/// Солнце: диск и восемь лучей; при выборе лучи вытягиваются и поворачиваются.
fn paint_sun(painter: &egui::Painter, c: Pos2, k: f32, color: Color32) {
    painter.circle_filled(c, 3.1, color);
    let spin = (1.0 - k) * std::f32::consts::FRAC_PI_4;
    let len = 1.4 + 0.9 * k;
    for i in 0..8 {
        let dir = Vec2::angled(std::f32::consts::TAU * i as f32 / 8.0 + spin);
        painter.line_segment(
            [c + dir * 4.7, c + dir * (4.7 + len)],
            Stroke::new(1.5_f32, color),
        );
    }
}

pub(super) fn render_toggle_switch(ui: &mut egui::Ui, on: &mut bool, pal: &ThemePalette) -> bool {
    let desired = Vec2::new(40.0, 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    if resp.clicked() {
        *on = !*on;
    }

    let radius = rect.height() * 0.5;
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.18);
    let bg = lerp_color(pal.switch_off, pal.accent, t);
    let rim = lerp_color(pal.btn_rim, pal.accent_border, t);

    let painter = ui.painter();
    painter.add(vertical_gradient_fill(
        rect.shrink(0.5),
        radius,
        bg,
        blend_over(bg, Color32::WHITE, 0.12 * t),
    ));
    painter.extend(liquid_edge_shapes(rect, radius, rim, 0.9, true, pal));

    // Стеклянная капля-ползунок, при нажатии слегка растягивается
    let pressed = resp.is_pointer_button_down_on();
    let knob_r = radius - 2.6;
    let stretch = if pressed { 4.0 } else { 0.0 };
    let x0 = rect.left() + radius;
    let x1 = rect.right() - radius;
    let cx = x0 + (x1 - x0) * t;
    let knob = Rect::from_center_size(
        Pos2::new(cx, rect.center().y),
        Vec2::new(knob_r * 2.0 + stretch, knob_r * 2.0),
    );
    painter.rect_filled(
        knob.translate(Vec2::new(0.0, 1.2)).expand(0.6),
        CornerRadius::same(knob_r as u8 + 1),
        Color32::from_rgba_unmultiplied(0, 8, 24, 60),
    );
    painter.extend(liquid_capsule_shapes(
        knob,
        knob_r,
        Color32::WHITE,
        Color32::from_rgb(232, 238, 248),
        Color32::from_rgba_unmultiplied(255, 255, 255, 200),
        0.8,
        &ThemePalette {
            specular_top: Color32::WHITE,
            caustic_bottom: Color32::from_rgba_unmultiplied(120, 160, 230, 70),
            ..ThemePalette::from_dark(false)
        },
    ));

    resp.clicked()
}

pub(super) fn render_pill(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32, border: Color32) {
    let _ = render_capsule_badge(ui, text, bg, fg, border);
}

pub(super) fn render_pill_with_tooltip(
    ui: &mut egui::Ui,
    text: &str,
    bg: Color32,
    fg: Color32,
    border: Color32,
    tooltip: &str,
) {
    render_capsule_badge(ui, text, bg, fg, border).on_hover_text(tooltip);
}

pub(super) fn render_sized_pill(
    ui: &mut egui::Ui,
    text: &str,
    bg: Color32,
    fg: Color32,
    border: Color32,
    height: f32,
    font_size: f32,
) -> egui::Response {
    let font = semibold_font(font_size);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font.clone(), fg);
    let r = (height * 0.5).round() as u8;
    let pad_x = if height >= 24.0 { 18.0 } else { 15.0 };
    let w = (galley.size().x + pad_x).max(height + 2.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, height), egui::Sense::hover());
    let painter = ui.painter();
    if crate::lens::available() {
        // Стеклянная подложка: текст читается даже поверх яркого фона.
        let pal = ThemePalette::current(ui.ctx());
        painter.add(crate::lens::shape(rect, lens_badge_style(rect, &pal)));
    }
    painter.rect_filled(rect, CornerRadius::same(r), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(r),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, text, font, fg);
    resp
}

pub(super) fn render_capsule_badge(
    ui: &mut egui::Ui,
    text: &str,
    bg: Color32,
    fg: Color32,
    border: Color32,
) -> egui::Response {
    render_sized_pill(ui, text, bg, fg, border, 20.0, 11.0)
}

fn localize_group_title(title: &str, lang: Lang) -> &str {
    match lang {
        Lang::Ru => title,
        Lang::En => match title {
            "Gemini модели" => "Gemini Models",
            "Claude и GPT" => "Claude & GPT",
            "Модели" => "Models",
            other => other,
        },
    }
}

fn localize_reset_label(reset: &str, lang: Lang) -> String {
    match lang {
        Lang::Ru => format!("• сброс {reset}"),
        Lang::En => {
            let en = if reset == "скоро" {
                "soon".to_string()
            } else {
                reset
                    .replace('д', "d")
                    .replace('ч', "h")
                    .replace('м', "m")
            };
            format!("• resets {en}")
        }
    }
}

pub(super) fn render_usage_group_card(
    ui: &mut egui::Ui,
    group: &UsageGroupView,
    card_width: f32,
    lang: Lang,
    pal: &ThemePalette,
) {
    show_glass_pod(ui, pal, 13, Margin::symmetric(13, 9), |ui| {
        ui.set_width(card_width);
        ui.set_max_width(card_width);
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.vertical(|ui| {
            ui.label(semibold_text(
                localize_group_title(&group.title, lang),
                12.3,
                pal.text,
            ));

            if let Some(weekly) = &group.weekly {
                render_limit_window_row(
                    ui,
                    card_width,
                    tr(lang, "Неделя", "Weekly"),
                    weekly,
                    lang,
                    pal,
                );
            }
            if let Some(five_h) = &group.five_hour {
                render_limit_window_row(
                    ui,
                    card_width,
                    tr(lang, "5 часов", "5-hour"),
                    five_h,
                    lang,
                    pal,
                );
            }
        });
    });
}

/// Ширина места под «100%» (12 px, полужирный) с небольшим запасом.
const PERCENT_SLOT_W: f32 = 34.0;

pub(super) fn render_limit_window_row(
    ui: &mut egui::Ui,
    row_width: f32,
    title: &str,
    win: &WindowLimitView,
    lang: Lang,
    pal: &ThemePalette,
) {
    let ring_color = if win.percentage >= 60 {
        pal.success_fg
    } else if win.percentage >= 20 {
        pal.warn_fg
    } else {
        pal.danger_fg
    };

    ui.allocate_ui_with_layout(
        Vec2::new(row_width, 19.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.label(RichText::new(title).size(11.5).color(pal.text_secondary));
            if win.percentage < 100 {
                if let Some(reset) = &win.reset_label {
                    ui.label(
                        RichText::new(localize_reset_label(reset, lang))
                            .size(11.0)
                            .color(pal.muted),
                    );
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                render_circular_ring(ui, win.percentage, ring_color, pal.track_bg);
                ui.add_space(6.0);
                // Фиксированный слот под процент («5%» и «100%» разной ширины),
                // иначе полоски в соседних строках стоят не на одном уровне.
                ui.allocate_ui_with_layout(
                    Vec2::new(PERCENT_SLOT_W, 19.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(PERCENT_SLOT_W);
                        ui.label(semibold_text(
                            format!("{}%", win.percentage),
                            12.0,
                            ring_color,
                        ));
                    },
                );
                ui.add_space(8.0);
                let (bar_rect, _) =
                    ui.allocate_exact_size(Vec2::new(56.0, 5.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(bar_rect, CornerRadius::same(3), pal.track_bg);
                let fill_w = (bar_rect.width() * (win.percentage as f32 / 100.0))
                    .max(if win.percentage > 0 { 4.0 } else { 0.0 });
                if fill_w > 0.0 {
                    let fill_r =
                        Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_rect.height()));
                    ui.painter().rect_filled(
                        fill_r.expand(1.0),
                        CornerRadius::same(4),
                        Color32::from_rgba_unmultiplied(
                            ring_color.r(),
                            ring_color.g(),
                            ring_color.b(),
                            42,
                        ),
                    );
                    ui.painter()
                        .rect_filled(fill_r, CornerRadius::same(3), ring_color);
                }
            });
        },
    );
}

pub(super) fn render_circular_ring(ui: &mut egui::Ui, percentage: u8, fg: Color32, track: Color32) {
    let size = 15.0_f32;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let center = rect.center();
    let radius = size * 0.5 - 1.8;
    let stroke_w = 2.1_f32;

    ui.painter()
        .circle_stroke(center, radius, Stroke::new(stroke_w, track));

    if percentage > 0 {
        let frac = (percentage as f32 / 100.0).clamp(0.0, 1.0);
        let steps = ((32.0 * frac).ceil() as usize).max(2);
        let start_angle = -std::f32::consts::FRAC_PI_2;
        let sweep = std::f32::consts::TAU * frac;
        let mut pts = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let a = start_angle + sweep * (i as f32 / steps as f32);
            pts.push(Pos2::new(
                center.x + radius * a.cos(),
                center.y + radius * a.sin(),
            ));
        }
        ui.painter()
            .add(Shape::line(pts, Stroke::new(stroke_w, fg)));
    }
}

pub(super) const BRAND_ICON_PNG: &[u8] = include_bytes!("../../images/icon.png");

pub(super) fn load_brand_icon(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(BRAND_ICON_PNG)
        .ok()?
        .resize_exact(128, 128, image::imageops::FilterType::Lanczos3)
        .into_rgba8();
    let color = egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    );
    Some(ctx.load_texture("brand-icon", color, smooth_texture_options()))
}

/// Что нажали в кнопках окна.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum WindowAction {
    Close,
    Minimize,
    Maximize,
}

/// Кнопки окна в стиле Windows 11: свернуть, развернуть/восстановить, закрыть.
/// Рисуются справа налево (вызывать в layout right_to_left).
pub(super) fn caption_buttons(
    ui: &mut egui::Ui,
    lang: Lang,
    pal: &ThemePalette,
) -> Option<WindowAction> {
    let maximized = ui.input(|i| i.viewport().maximized).unwrap_or(false);
    let focused = ui.input(|i| i.viewport().focused).unwrap_or(true);
    let mut action = None;
    let buttons = [
        (WindowAction::Close, tr(lang, "Закрыть (в трей)", "Close (to tray)")),
        (
            WindowAction::Maximize,
            if maximized {
                tr(lang, "Восстановить", "Restore")
            } else {
                tr(lang, "Развернуть", "Maximize")
            },
        ),
        (WindowAction::Minimize, tr(lang, "Свернуть (в трей)", "Minimize (to tray)")),
    ];
    for (kind, tip) in buttons {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(42.0, 30.0), egui::Sense::click());
        let resp = resp.on_hover_text(tip);
        let painter = ui.painter();
        let hover_t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
        let pressed = resp.is_pointer_button_down_on();
        let close = kind == WindowAction::Close;
        if hover_t > 0.0 {
            let fill = if close {
                let red = Color32::from_rgb(196, 43, 28);
                if pressed { lerp_color(red, Color32::BLACK, 0.15) } else { red }
            } else if pressed {
                pal.btn_glass
            } else {
                pal.btn_glass_hover
            };
            painter.rect_filled(rect, CornerRadius::same(8), scale_alpha(fill, hover_t));
        }
        let base = if focused { pal.text } else { pal.muted };
        let ink = if close { lerp_color(base, Color32::WHITE, hover_t) } else { base };
        let s = Stroke::new(1.0_f32, ink);
        let c = rect.center();
        let k = 5.0;
        match kind {
            WindowAction::Minimize => {
                painter.line_segment([c + Vec2::new(-k, 0.5), c + Vec2::new(k, 0.5)], s);
            }
            WindowAction::Maximize => {
                if maximized {
                    // «Восстановить»: два наложенных квадрата.
                    let back = Rect::from_min_size(c + Vec2::new(-k + 2.0, -k), Vec2::splat(k * 2.0 - 2.0));
                    let front = Rect::from_min_size(c + Vec2::new(-k, -k + 2.0), Vec2::splat(k * 2.0 - 2.0));
                    painter.line_segment([back.left_top(), back.right_top()], s);
                    painter.line_segment([back.right_top(), back.right_bottom()], s);
                    painter.rect_stroke(front, CornerRadius::same(1), s, egui::StrokeKind::Inside);
                } else {
                    let r = Rect::from_center_size(c, Vec2::splat(k * 2.0));
                    painter.rect_stroke(r, CornerRadius::same(1), s, egui::StrokeKind::Inside);
                }
            }
            WindowAction::Close => {
                painter.line_segment([c + Vec2::new(-k, -k), c + Vec2::new(k, k)], s);
                painter.line_segment([c + Vec2::new(-k, k), c + Vec2::new(k, -k)], s);
            }
        }
        if resp.clicked() {
            action = Some(kind);
        }
    }
    action
}

/// Строка запущенного процесса в боковой панели: точка, имя, прокси и
/// маленький крестик справа. Первый щелчок по крестику просит подтверждения
/// (крестик краснеет), второй — возвращает `true`: процесс надо завершить.
pub(super) fn render_process_row(
    ui: &mut egui::Ui,
    name: &str,
    proxy: Option<&str>,
    lang: Lang,
    pal: &ThemePalette,
) -> bool {
    let confirm_id = ui.id().with(("kill_confirm", name));
    let armed_at: Option<f64> = ui.data(|d| d.get_temp(confirm_id));
    let now = ui.input(|i| i.time);
    let armed = armed_at.is_some_and(|t| now - t < 3.0);
    let mut kill = false;

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
            let dot = pal.success_fg;
            ui.painter().circle_filled(rect.center(), 5.2, scale_alpha(dot, 0.25));
            ui.painter().circle_filled(rect.center(), 3.2, dot);
            ui.label(RichText::new(name).size(12.0).color(pal.text));

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::click());
                let resp = resp.on_hover_text(if armed {
                    tr(lang, "Нажмите ещё раз, чтобы завершить", "Click again to stop")
                } else {
                    tr(lang, "Завершить процесс", "Stop process")
                });
                let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() || armed, 0.12);
                let painter = ui.painter();
                let c = r.center();
                if hover > 0.0 {
                    let fill = if armed { pal.danger_fg } else { pal.danger_bg };
                    painter.circle_filled(c, 8.5, scale_alpha(fill, hover.max(if armed { 1.0 } else { 0.0 })));
                }
                let ink = if armed {
                    Color32::WHITE
                } else {
                    lerp_color(pal.muted, pal.danger_fg, hover)
                };
                let k = 3.2;
                let s = Stroke::new(1.3_f32, ink);
                painter.line_segment([c + Vec2::new(-k, -k), c + Vec2::new(k, k)], s);
                painter.line_segment([c + Vec2::new(-k, k), c + Vec2::new(k, -k)], s);
                if resp.clicked() {
                    if armed {
                        kill = true;
                        ui.data_mut(|d| d.remove::<f64>(confirm_id));
                    } else {
                        ui.data_mut(|d| d.insert_temp(confirm_id, now));
                    }
                }
            });
        });
        if let Some(p) = proxy {
            let short = p
                .trim_start_matches("http://")
                .trim_start_matches("https://")
                .trim_start_matches("socks5://");
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.label(
                    RichText::new(format!("{}: {short}", tr(lang, "прокси", "proxy")))
                        .size(10.5)
                        .color(pal.proxy_fg),
                );
            });
        }
    });
    if armed {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
    kill
}
