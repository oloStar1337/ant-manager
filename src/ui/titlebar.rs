//! Свой заголовок окна (системная рамка выключена): стеклянная полоса во всю
//! ширину — название, автор и версия слева, кнопки окна (как в Windows) справа.
//! Тянуть окно можно за любое пустое место полосы (см. `handle_window_chrome`).

use super::*;

/// Высота полосы заголовка вместе с отступами.
pub(super) const TITLEBAR_HEIGHT: f32 = 54.0;

impl AntManagerApp {
    pub(super) fn render_titlebar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &ThemePalette) {
        let width = ui.available_width();
        show_glass_pod(ui, pal, 16, Margin::symmetric(14, 0), |ui| {
            let (bar, _) = ui.allocate_exact_size(Vec2::new(width - 28.0, 40.0), egui::Sense::hover());
            let mut inner = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(bar)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );

            // Слева — иконка, название, автор и версия, как в Windows (рисуем,
            // а не label'ом: так за надпись тоже можно тянуть окно).
            let painter = ui.painter();
            let title = painter.layout_no_wrap("Ant Manager".into(), semibold_font(13.0), pal.text);
            let sub = painter.layout_no_wrap(concat!("   by oloStar1337 • v", env!("CARGO_PKG_VERSION")).to_owned(), FontId::proportional(11.5), pal.muted);
            let icon = 18.0;
            let cy = bar.center().y;
            let mut x = bar.left() + 2.0;
            if let Some(tex) = self.brand_icon.as_ref() {
                let r = Rect::from_center_size(Pos2::new(x + icon * 0.5, cy), Vec2::splat(icon));
                painter.image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            x += icon + 10.0;
            let th = title.size();
            painter.galley(Pos2::new(x, cy - th.y * 0.5), title, pal.text);
            x += th.x;
            let sh = sub.size();
            painter.galley(Pos2::new(x, cy - sh.y * 0.5), sub, pal.muted);

            // Справа — кнопки окна.
            let lang = self.lang();
            inner.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if let Some(action) = caption_buttons(ui, lang, pal) {
                    self.window_action(ctx, action);
                }
            });
        });
    }
}
