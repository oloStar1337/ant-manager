//! Вкладка «Настройки».

use super::*;

impl AntManagerApp {
    pub(super) fn render_settings_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &ThemePalette) {
        let lang = self.lang();
        ui.label(semibold_text(tr(lang, "Настройки", "Settings"), 24.0, pal.text));
        ui.add_space(2.0);
        ui.label(
            RichText::new(tr(
                lang,
                "Оформление фона, автозапуск, сторож патчей и автосмена аккаунта.",
                "Background appearance, autostart, patch watchdog, and account auto-switch.",
            ))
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
                    ui.label(semibold_text(tr(lang, "Оформление", "Appearance"), 15.0, pal.text));
                    ui.add_space(12.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(tr(lang, "Язык интерфейса:", "Interface language:"))
                                .size(13.0)
                                .color(pal.text_secondary),
                        );
                        ui.add_space(4.0);
                        let cur_lang = self.config.language.trim().to_ascii_lowercase();
                        for (key, label) in [
                            ("auto", tr(lang, "Авто", "Auto")),
                            ("ru", "Русский"),
                            ("en", "English"),
                        ] {
                            let selected = match key {
                                "auto" => cur_lang != "ru" && cur_lang != "en",
                                other => cur_lang == other,
                            };
                            if render_choice_chip(ui, label, selected, pal).clicked() && !selected {
                                self.config.language = key.to_string();
                                let _ = save_config(&self.config);
                                ctx.request_repaint();
                            }
                        }
                    });

                    ui.add_space(10.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(tr(lang, "Анимация волн:", "Wave animation:"))
                                .size(13.0)
                                .color(pal.text_secondary),
                        );
                        ui.add_space(4.0);
                        for (key, label) in [
                            ("off", tr(lang, "Выкл", "Off")),
                            ("calm", tr(lang, "Спокойная", "Calm")),
                            ("lively", tr(lang, "Живая", "Lively")),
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
                            RichText::new(tr(lang, "Палитра фона:", "Background palette:"))
                                .size(13.0)
                                .color(pal.text_secondary),
                        );
                        ui.add_space(4.0);
                        for (key, label) in [
                            ("tahoe", "Tahoe"),
                            ("aurora", tr(lang, "Аврора", "Aurora")),
                            ("sunset", tr(lang, "Закат", "Sunset")),
                            ("ocean", tr(lang, "Океан", "Ocean")),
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
                    ui.label(semibold_text(tr(lang, "Система", "System"), 15.0, pal.text));
                    ui.add_space(12.0);

                    let mut auto = self.autostart_enabled;
                    ui.horizontal(|ui| {
                        if render_toggle_switch(ui, &mut auto, pal) {
                            match set_autostart_enabled(auto) {
                                Ok(_) => {
                                    self.autostart_enabled = auto;
                                    self.show_toast(
                                        if auto {
                                            tr(lang, "Автозапуск включён", "Autostart enabled")
                                        } else {
                                            tr(lang, "Автозапуск отключён", "Autostart disabled")
                                        },
                                        false,
                                    );
                                }
                                Err(err) => self.show_toast(err, true),
                            }
                        }
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Запускать вместе с Windows",
                                "Run with Windows",
                            ))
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
                            RichText::new(tr(
                                lang,
                                "Автопроверка патчей (сторож)",
                                "Patch auto-check (watchdog)",
                            ))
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
                                    RichText::new(tr(
                                        lang,
                                        "Проверяет компоненты при старте и раз в 30 минут, \
                                         чтобы заметить слетевший после обновления Antigravity патч.",
                                        "Checks components on startup and every 30 minutes to detect patches reset by an Antigravity update.",
                                    ))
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
                                RichText::new(tr(
                                    lang,
                                    "Перепатчивать автоматически, когда Antigravity закрыт",
                                    "Auto-repatch when Antigravity is closed",
                                ))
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
                            RichText::new(tr(
                                lang,
                                "Автосмена аккаунта при упоре в лимит",
                                "Auto-switch account when quota runs low",
                            ))
                                .size(13.5)
                                .color(pal.text),
                        );
                    });
                    let threshold = self.config.auto_switch_threshold_pct.min(50);
                    let min_cand = min_candidate_pct(threshold);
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
                                    RichText::new(match lang {
                                        Lang::Ru => format!(
                                            "Когда квота активного аккаунта падает до {threshold}% \
                                             или ниже, запущенный клиент переключается на аккаунт с \
                                             запасом от {min_cand}% и без просадки по отслеживаемым \
                                             моделям. Квоты проверяются каждые 3 минуты."
                                        ),
                                        Lang::En => format!(
                                            "When active quota drops to {threshold}% or below, the \
                                             running client switches to an eligible account with ≥ \
                                             {min_cand}% remaining and no depleted watched models. \
                                             Quotas refresh every 3 minutes."
                                        ),
                                    })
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
                                RichText::new(tr(lang, "Следить за:", "Watch models:"))
                                    .size(12.5)
                                    .color(pal.text_secondary),
                            );
                            ui.add_space(4.0);
                            for (key, label) in [
                                ("gemini", "Gemini"),
                                ("claude", tr(lang, "Claude и GPT", "Claude & GPT")),
                                ("all", tr(lang, "Все модели", "All models")),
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

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.add_space(48.0);
                            ui.label(
                                RichText::new(tr(lang, "Порог смены:", "Switch threshold:"))
                                    .size(12.5)
                                    .color(pal.text_secondary),
                            );
                            ui.add_space(4.0);
                            let current_pct = self.config.auto_switch_threshold_pct.min(50);
                            for pct in [1u8, 5, 10, 15, 20] {
                                let label = format!("{pct}%");
                                let selected = current_pct == pct;
                                if render_choice_chip(ui, &label, selected, pal).clicked()
                                    && !selected
                                {
                                    self.config.auto_switch_threshold_pct = pct;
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
                                    RichText::new(match lang {
                                        Lang::Ru => format!(
                                            "Аккаунты для автосмены ({included} из {}):",
                                            accounts.len()
                                        ),
                                        Lang::En => format!(
                                            "Accounts included in auto-switch ({included} of {}):",
                                            accounts.len()
                                        ),
                                    })
                                    .size(12.5)
                                    .color(pal.text_secondary),
                                );
                                if accounts.is_empty() {
                                    ui.label(
                                        RichText::new(tr(
                                            lang,
                                            "Сначала добавьте аккаунты.",
                                            "Add accounts first.",
                                        ))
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
                                        RichText::new(tr(
                                            lang,
                                            "Для автосмены нужно отметить хотя бы два аккаунта.",
                                            "Select at least two accounts for auto-switch.",
                                        ))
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
                                        tr(lang, "Журнал автосмен", "Auto-switch history"),
                                        12.5,
                                        pal.text,
                                    ));
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ghost_button(
                                                ui,
                                                tr(lang, "Очистить", "Clear"),
                                                true,
                                                pal,
                                            )
                                            .clicked()
                                            {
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
