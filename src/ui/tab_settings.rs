//! Вкладка «Настройки».

use super::*;

impl AntManagerApp {
    pub(super) fn render_settings_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &ThemePalette) {
        ui.label(semibold_text("Настройки", 24.0, pal.text));
        ui.add_space(2.0);
        ui.label(
            RichText::new(
                "Оформление фона, автозапуск, сторож патчей и автосмена аккаунта.",
            )
            .size(12.5)
            .color(pal.text_secondary),
        );
        ui.add_space(16.0);

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let col_max = ui.available_width().min(MAX_CONTENT_WIDTH);
                ui.set_max_width(col_max);

                show_glass_card(ui, ctx, pal, false, |ui| {
                    ui.set_width((col_max - 36.0).max(320.0));
                    ui.label(semibold_text("Оформление", 15.0, pal.text));
                    ui.add_space(12.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("Анимация волн:")
                                .size(13.0)
                                .color(pal.text_secondary),
                        );
                        ui.add_space(4.0);
                        for (key, label) in [
                            ("off", "Выкл"),
                            ("calm", "Спокойная"),
                            ("lively", "Живая"),
                        ] {
                            let selected = self.config.wave_animation == key;
                            if render_choice_chip(ui, label, selected, pal).clicked() && !selected {
                                self.config.wave_animation = key.to_string();
                                let _ = save_config(&self.config);
                                ctx.request_repaint();
                            }
                        }
                    });

                    ui.add_space(10.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("Палитра фона:")
                                .size(13.0)
                                .color(pal.text_secondary),
                        );
                        ui.add_space(4.0);
                        for (key, label) in [
                            ("tahoe", "Tahoe"),
                            ("aurora", "Аврора"),
                            ("sunset", "Закат"),
                            ("ocean", "Океан"),
                        ] {
                            let selected = self.config.wave_palette == key;
                            if render_choice_chip(ui, label, selected, pal).clicked() && !selected {
                                self.config.wave_palette = key.to_string();
                                let _ = save_config(&self.config);
                                ctx.request_repaint();
                            }
                        }
                    });
                });

                ui.add_space(12.0);

                show_glass_card(ui, ctx, pal, false, |ui| {
                    ui.set_width((col_max - 36.0).max(320.0));
                    ui.label(semibold_text("Система", 15.0, pal.text));
                    ui.add_space(12.0);

                    let mut auto = self.autostart_enabled;
                    ui.horizontal(|ui| {
                        if render_toggle_switch(ui, &mut auto, pal) {
                            match set_autostart_enabled(auto) {
                                Ok(_) => {
                                    self.autostart_enabled = auto;
                                    self.show_toast(
                                        if auto {
                                            "Автозапуск включён"
                                        } else {
                                            "Автозапуск отключён"
                                        },
                                        false,
                                    );
                                }
                                Err(err) => self.show_toast(err, true),
                            }
                        }
                        ui.label(
                            RichText::new("Запускать вместе с Windows")
                                .size(13.5)
                                .color(pal.text),
                        );
                    });

                    ui.add_space(10.0);
                    draw_glass_divider(ui, pal);
                    ui.add_space(10.0);

                    let mut watch = self.config.patch_watch_enabled;
                    ui.horizontal(|ui| {
                        if render_toggle_switch(ui, &mut watch, pal) {
                            self.config.patch_watch_enabled = watch;
                            let _ = save_config(&self.config);
                            if watch {
                                self.spawn_scan_patcher(ctx);
                            }
                        }
                        ui.label(
                            RichText::new("Автопроверка патчей (сторож)")
                                .size(13.5)
                                .color(pal.text),
                        );
                    });
                    ui.add_space(4.0);
                    egui::Frame::NONE
                        .inner_margin(Margin {
                            left: 48,
                            right: 0,
                            top: 0,
                            bottom: 0,
                        })
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(
                                        "Проверяет компоненты при старте и раз в 30 минут, \
                                         чтобы заметить слетевший после обновления Antigravity патч.",
                                    )
                                    .size(11.5)
                                    .color(pal.muted),
                                )
                                .wrap(),
                            );
                        });

                    if self.config.patch_watch_enabled {
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.add_space(48.0);
                            let mut auto_repatch = self.config.patch_auto_repatch;
                            if render_toggle_switch(ui, &mut auto_repatch, pal) {
                                self.config.patch_auto_repatch = auto_repatch;
                                let _ = save_config(&self.config);
                            }
                            ui.label(
                                RichText::new("Перепатчивать автоматически, когда Antigravity закрыт")
                                    .size(12.5)
                                    .color(pal.text_secondary),
                            );
                        });
                    }

                    ui.add_space(10.0);
                    draw_glass_divider(ui, pal);
                    ui.add_space(10.0);

                    let mut auto_switch = self.config.auto_switch_enabled;
                    ui.horizontal(|ui| {
                        if render_toggle_switch(ui, &mut auto_switch, pal) {
                            self.set_auto_switch(ctx, auto_switch);
                        }
                        ui.label(
                            RichText::new("Автосмена аккаунта при упоре в лимит")
                                .size(13.5)
                                .color(pal.text),
                        );
                    });
                    ui.add_space(4.0);
                    egui::Frame::NONE
                        .inner_margin(Margin {
                            left: 48,
                            right: 0,
                            top: 0,
                            bottom: 0,
                        })
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "Когда лимит активного аккаунта заканчивается, клиент \
                                         переключается на аккаунт с наибольшим запасом (от \
                                         {MIN_CANDIDATE_PCT}%). Квоты проверяются каждые 3 минуты, \
                                         App и IDE перезапускаются, только если открыты."
                                    ))
                                    .size(11.5)
                                    .color(pal.muted),
                                )
                                .wrap(),
                            );
                        });

                    if self.config.auto_switch_enabled {
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.add_space(48.0);
                            ui.label(
                                RichText::new("Следить за:")
                                    .size(12.5)
                                    .color(pal.text_secondary),
                            );
                            ui.add_space(4.0);
                            for (key, label) in [
                                ("all", "Все модели"),
                                ("gemini", "Gemini"),
                                ("claude", "Claude и GPT"),
                            ] {
                                let selected = self.config.auto_switch_watch == key;
                                if render_choice_chip(ui, label, selected, pal).clicked()
                                    && !selected
                                {
                                    self.config.auto_switch_watch = key.to_string();
                                    let _ = save_config(&self.config);
                                    self.auto_switch_notified.clear();
                                }
                            }
                        });

                        // Какие аккаунты участвуют в автосмене
                        ui.add_space(12.0);
                        let accounts: Vec<(String, String, String)> = self
                            .accounts
                            .iter()
                            .map(|a| {
                                let name = a
                                    .name
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or(&a.email)
                                    .to_string();
                                (a.id.clone(), name, a.email.clone())
                            })
                            .collect();
                        let included = accounts
                            .iter()
                            .filter(|(id, _, _)| !self.config.auto_switch_excluded.contains(id))
                            .count();
                        egui::Frame::NONE
                            .inner_margin(Margin {
                                left: 48,
                                right: 0,
                                top: 0,
                                bottom: 0,
                            })
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Аккаунты для автосмены ({included} из {}):",
                                        accounts.len()
                                    ))
                                    .size(12.5)
                                    .color(pal.text_secondary),
                                );
                                if accounts.is_empty() {
                                    ui.label(
                                        RichText::new("Сначала добавьте аккаунты.")
                                            .size(11.5)
                                            .color(pal.muted),
                                    );
                                }
                                ui.add_space(4.0);
                                for (id, name, email) in &accounts {
                                    let mut on = !self.config.auto_switch_excluded.contains(id);
                                    ui.horizontal(|ui| {
                                        if render_toggle_switch(ui, &mut on, pal) {
                                            if on {
                                                self.config.auto_switch_excluded.retain(|x| x != id);
                                            } else {
                                                self.config.auto_switch_excluded.push(id.clone());
                                            }
                                            let _ = save_config(&self.config);
                                            self.auto_switch_notified.clear();
                                        }
                                        ui.label(semibold_text(
                                            name,
                                            13.0,
                                            if on { pal.text } else { pal.muted },
                                        ));
                                        if email != name {
                                            ui.label(
                                                RichText::new(email).size(11.5).color(pal.muted),
                                            );
                                        }
                                    });
                                    ui.add_space(2.0);
                                }
                                if included < 2 && accounts.len() >= 2 {
                                    ui.add_space(2.0);
                                    ui.label(
                                        RichText::new(
                                            "Для автосмены нужно отметить хотя бы два аккаунта.",
                                        )
                                        .size(11.5)
                                        .color(pal.warn_fg),
                                    );
                                }
                            });

                        if !self.auto_switch_history.is_empty() {
                            ui.add_space(12.0);
                            show_glass_pod(ui, pal, 13, Margin::same(12), |ui| {
                                ui.set_width((col_max - 64.0).max(240.0));
                                ui.horizontal(|ui| {
                                    ui.label(semibold_text(
                                        "Журнал автосмен",
                                        12.5,
                                        pal.text,
                                    ));
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ghost_button(ui, "Очистить", true, pal).clicked() {
                                                self.auto_switch_history.clear();
                                                save_auto_switch_history(&self.auto_switch_history);
                                            }
                                        },
                                    );
                                });
                                ui.add_space(6.0);
                                for entry in self.auto_switch_history.iter().take(10) {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} • {} • {} → {} ({})",
                                            entry.time,
                                            entry.client,
                                            entry.from_email,
                                            entry.to_email,
                                            entry.families
                                        ))
                                        .size(11.5)
                                        .color(pal.text_secondary),
                                    );
                                }
                            });
                        }
                    }
                });

            });
    }
}
