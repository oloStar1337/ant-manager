//! Боковая панель: эмблема, навигация, переключатель темы.

use super::*;

impl AntManagerApp {
    pub(super) fn render_sidebar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &ThemePalette) {
        let full_h = ui.available_height();
        let full_w = ui.available_width();
        let pointer = ctx.input(|i| i.pointer.hover_pos());

        let glass_idx = ui.painter().add(Shape::Noop);
        let frame_resp = egui::Frame::new()
            .shadow(pal.sidebar_shadow)
            .corner_radius(CornerRadius::same(22))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_size(Vec2::new((full_w - 28.0).max(160.0), (full_h - 28.0).max(260.0)));
                ui.vertical(|ui| {
                    // Название и автор — в заголовке окна, здесь сразу меню.
                    ui.add_space(2.0);

                    let pill_idx = ui.painter().add(Shape::Noop);
                    let mut selected_rect: Option<Rect> = None;
                    let patch_needs_attention = self.patch_scan.as_ref().is_some_and(|s| {
                        s.targets
                            .iter()
                            .any(|t| t.status == PatchStatus::Unpatched)
                    });
                    let lang = self.lang();
                    for (tab, label) in [
                        (NavTab::Accounts, tr(lang, "Аккаунты", "Accounts")),
                        (NavTab::Patcher, tr(lang, "Патчер", "Patcher")),
                        (NavTab::Settings, tr(lang, "Настройки", "Settings")),
                    ] {
                        let selected = self.tab == tab;
                        let (clicked, item_rect) =
                            render_nav_item(ui, tab, label, selected, pal);
                        if tab == NavTab::Patcher && patch_needs_attention {
                            let dot_c = Pos2::new(item_rect.right() - 14.0, item_rect.center().y);
                            ui.painter().circle_filled(
                                dot_c,
                                6.5,
                                scale_alpha(pal.warn_fg, 0.28),
                            );
                            ui.painter().circle_filled(dot_c, 3.8, pal.warn_fg);
                        }
                        if selected {
                            selected_rect = Some(item_rect);
                        }
                        if clicked {
                            // Скан патчера запускается при показе вкладки
                            // (см. render_patcher_tab).
                            self.tab = tab;
                        }
                        ui.add_space(4.0);
                    }

                    if let Some(target) = selected_rect {
                        // Капля плавно перетекает к выбранному пункту
                        let y = ctx.animate_value_with_time(
                            egui::Id::new("nav_pill_y"),
                            target.top(),
                            0.24,
                        );
                        let pill = Rect::from_min_size(Pos2::new(target.left(), y), target.size());
                        ui.painter()
                            .set(pill_idx, Shape::Vec(nav_pill_shapes(pill, pal)));
                    }

                    let sidebar_width = ui.available_width();
                    ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                        ui.add_space(2.0);

                        // Frosted capsule theme switcher (36px fixed height)
                        ui.allocate_ui_with_layout(
                            Vec2::new(sidebar_width, 36.0),
                            egui::Layout::top_down(egui::Align::LEFT),
                            |ui| {
                                show_glass_pod(ui, pal, 18, Margin::same(3), |ui| {
                                    let w = (sidebar_width - 8.0).max(120.0);
                                    if let Some(dark) =
                                        theme_slider(ui, w, self.config.dark_mode, lang, pal)
                                    {
                                        self.set_dark_mode(ctx, dark);
                                    }
                                });
                            },
                        );

                        ui.add_space(10.0);

                        // Процессы: только запущенные, у каждого крестик «завершить».
                        let running: Vec<(ClientTarget, &str, Option<String>)> = [
                            (
                                ClientTarget::Classic,
                                "Antigravity App",
                                self.running_apps.classic_running,
                                self.running_apps.classic_proxy.clone(),
                            ),
                            (
                                ClientTarget::Ide,
                                "Antigravity IDE",
                                self.running_apps.ide_running,
                                self.running_apps.ide_proxy.clone(),
                            ),
                        ]
                        .into_iter()
                        .filter(|r| r.2)
                        .map(|(t, n, _, p)| (t, n, p))
                        .collect();
                        let rows_h: f32 = running
                            .iter()
                            .map(|r| if r.2.is_some() { 38.0 } else { 24.0 })
                            .sum::<f32>()
                            .max(20.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(sidebar_width, 48.0 + rows_h),
                            egui::Layout::top_down(egui::Align::LEFT),
                            |ui| {
                                show_glass_pod(ui, pal, 14, Margin::same(12), |ui| {
                                    ui.set_width((sidebar_width - 26.0).max(120.0));
                                    ui.label(semibold_text(
                                        tr(lang, "ПРОЦЕССЫ", "PROCESSES"),
                                        10.5,
                                        pal.muted,
                                    ));
                                    ui.add_space(6.0);
                                    if running.is_empty() {
                                        ui.label(
                                            RichText::new(tr(
                                                lang,
                                                "Ничего не запущено",
                                                "Nothing running",
                                            ))
                                            .size(11.5)
                                            .color(pal.muted),
                                        );
                                    }
                                    for (i, (target, name, proxy)) in running.iter().enumerate() {
                                        if i > 0 {
                                            ui.add_space(4.0);
                                        }
                                        if render_process_row(ui, name, proxy.as_deref(), lang, pal) {
                                            self.spawn_stop_client(ctx, *target, name);
                                        }
                                    }
                                });
                            },
                        );
                    });
                });
            });

        let sidebar_shapes = build_liquid_glass_shapes(
            frame_resp.response.rect,
            pal.sidebar_glass,
            GlassVariant {
                radius: 22,
                active: false,
                recessed: false,
            },
            pointer,
            pal,
        );
        ui.painter().set(glass_idx, Shape::Vec(sidebar_shapes));
    }
}
