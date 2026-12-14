//! Вкладка «Патчер».

use super::*;

fn patch_status_label(status: PatchStatus, lang: Lang) -> &'static str {
    match (lang, status) {
        (Lang::Ru, _) => status.label(),
        (Lang::En, PatchStatus::Patched) => "Patched",
        (Lang::En, PatchStatus::Unpatched) => "Not patched",
        (Lang::En, PatchStatus::NotFound) => "Not found",
        (Lang::En, PatchStatus::Unknown) => "Unknown",
    }
}

fn patch_target_title(id: PatchTargetId, lang: Lang) -> &'static str {
    match (lang, id) {
        (Lang::En, PatchTargetId::Vscode) => "VS Code Extension",
        _ => id.title(),
    }
}

fn patch_target_desc(id: PatchTargetId, lang: Lang) -> &'static str {
    match (lang, id) {
        (Lang::Ru, _) => id.description(),
        (Lang::En, PatchTargetId::Ide) => "Patches main.js (isGoogleInternal -> true) and clears compile cache",
        (Lang::En, PatchTargetId::Manager) => "Patches language_server binary (hasValidAuth=true)",
        (Lang::En, PatchTargetId::Agy) => "Patches agy binary (disables region/access lock)",
        (Lang::En, PatchTargetId::Vscode) => {
            "Patches extension.js (google.google-antigravity) and ~/.gemini/bin"
        }
    }
}

impl AntManagerApp {
    pub(super) fn render_patcher_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &ThemePalette) {
        let lang = self.lang();
        // Автосканирование при первом показе вкладки
        if self.patch_scan.is_none() && !self.patch_scanning {
            self.spawn_scan_patcher(ctx);
        }

        ui.label(semibold_text(tr(lang, "Патчер", "Patcher"), 24.0, pal.text));
        ui.add_space(2.0);
        ui.label(
            RichText::new(tr(
                lang,
                "Снятие региональных ограничений Antigravity: IDE, Antigravity 2.0, CLI (agy) и расширение VS Code.",
                "Remove Antigravity region locks: IDE, Antigravity 2.0, CLI (agy), and VS Code extension.",
            ))
            .size(12.5)
            .color(pal.text_secondary),
        );
        ui.add_space(14.0);

        let busy = self.patch_scanning || self.patch_busy;
        ui.horizontal_wrapped(|ui| {
            if primary_button(ui, tr(lang, "Пропатчить всё", "Patch All"), !busy, pal).clicked() {
                self.spawn_patch_all(ctx);
            }
            if glass_button(ui, tr(lang, "Сканировать", "Scan"), !busy, pal).clicked() {
                self.spawn_scan_patcher(ctx);
            }
        });
        ui.add_space(14.0);

        // Сводка по результатам сканирования для шапки
        let (patched_n, unpatched_n, found_n) = self
            .patch_scan
            .as_ref()
            .map(|s| {
                let patched = s
                    .targets
                    .iter()
                    .filter(|t| t.status == PatchStatus::Patched)
                    .count();
                let unpatched = s
                    .targets
                    .iter()
                    .filter(|t| t.status == PatchStatus::Unpatched)
                    .count();
                let found = s
                    .targets
                    .iter()
                    .filter(|t| t.status != PatchStatus::NotFound)
                    .count();
                (patched, unpatched, found)
            })
            .unwrap_or((0, 0, 0));

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let col_max = ui.available_width().min(MAX_CONTENT_WIDTH);
                ui.set_max_width(col_max);

                show_glass_card(ui, ctx, pal, false, |ui| {
                    ui.set_width((col_max - 36.0).max(320.0));
                    ui.vertical(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(semibold_text(
                                tr(lang, "Встроенный патчер", "Built-in Patcher"),
                                15.0,
                                pal.text,
                            ));
                            render_pill(
                                ui,
                                &match lang {
                                    Lang::Ru => format!("Сигнатуры v{PATCHER_SIGNATURES_VERSION}"),
                                    Lang::En => format!("Signatures v{PATCHER_SIGNATURES_VERSION}"),
                                },
                                pal.btn_glass,
                                pal.text_secondary,
                                pal.btn_rim,
                            );
                            if self.patch_scan.is_some() {
                                if found_n > 0 && patched_n == found_n {
                                    render_pill(
                                        ui,
                                        tr(lang, "Всё пропатчено", "All patched"),
                                        pal.success_bg,
                                        pal.success_fg,
                                        pal.success_border,
                                    );
                                } else if unpatched_n > 0 {
                                    render_pill(
                                        ui,
                                        &match lang {
                                            Lang::Ru => format!("Не пропатчено: {unpatched_n}"),
                                            Lang::En => format!("Not patched: {unpatched_n}"),
                                        },
                                        pal.warn_bg,
                                        pal.warn_fg,
                                        pal.warn_border,
                                    );
                                }
                            }
                        });
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Снятие региональных ограничений выполняется прямо из менеджера, \
                                 без внешних программ. Перед изменением создаётся резервная копия.",
                                "Region restrictions are patched natively inside Ant Manager with \
                                 no external tools. Backups are created before modifying any file.",
                            ))
                            .size(12.0)
                            .color(pal.text_secondary),
                        );
                        if self.patch_scan.is_some() && found_n > 0 {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(match lang {
                                    Lang::Ru => format!(
                                        "Найдено компонентов: {found_n} • пропатчено: {patched_n}"
                                    ),
                                    Lang::En => format!(
                                        "Found components: {found_n} • patched: {patched_n}"
                                    ),
                                })
                                .size(11.5)
                                .color(pal.muted),
                            );
                        }
                    });
                });

                ui.add_space(12.0);

                if self.patch_scanning && self.patch_scan.is_none() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr(
                            lang,
                            "Поиск установленных компонентов Antigravity...",
                            "Scanning installed Antigravity components...",
                        ));
                    });
                    return;
                }

                let all_targets = self
                    .patch_scan
                    .as_ref()
                    .map(|s| s.targets.clone())
                    .unwrap_or_default();
                // Ненайденные компоненты не показываем.
                let targets: Vec<_> = all_targets
                    .into_iter()
                    .filter(|t| t.status != PatchStatus::NotFound)
                    .collect();

                for t in targets {
                    let (badge_bg, badge_fg, badge_bd) = match t.status {
                        PatchStatus::Patched => {
                            (pal.success_bg, pal.success_fg, pal.success_border)
                        }
                        PatchStatus::Unpatched => (pal.warn_bg, pal.warn_fg, pal.warn_border),
                        PatchStatus::NotFound | PatchStatus::Unknown => {
                            (pal.btn_glass, pal.muted, pal.btn_rim)
                        }
                    };

                    show_glass_card(ui, ctx, pal, false, |ui| {
                        ui.set_width((col_max - 36.0).max(320.0));
                        // Место под кнопки справа, чтобы длинный путь их не перекрывал.
                        let buttons_w = 100.0
                            + if t.has_backup { 120.0 } else { 0.0 }
                            + if !t.path.is_empty() && t.status != PatchStatus::Patched {
                                115.0
                            } else {
                                0.0
                            };
                        let left_w = (ui.available_width() - buttons_w - 12.0).max(160.0);
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(left_w, 0.0),
                                egui::Layout::top_down(egui::Align::LEFT),
                                |ui| {
                                ui.set_max_width(left_w);
                                ui.spacing_mut().item_spacing.y = 3.0;
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(semibold_text(
                                        patch_target_title(t.id, lang),
                                        14.5,
                                        pal.text,
                                    ));
                                    render_pill(
                                        ui,
                                        patch_status_label(t.status, lang),
                                        badge_bg,
                                        badge_fg,
                                        badge_bd,
                                    );
                                });
                                ui.label(
                                    RichText::new(patch_target_desc(t.id, lang))
                                        .size(12.0)
                                        .color(pal.text_secondary),
                                );
                                let path_text = if t.path.is_empty() {
                                    tr(
                                        lang,
                                        "Путь не найден автоматически",
                                        "Path not found automatically",
                                    )
                                    .to_string()
                                } else {
                                    let size_mb = t.file_size_bytes as f64 / (1024.0 * 1024.0);
                                    format!("{} ({size_mb:.2} {})", t.path, tr(lang, "МБ", "MB"))
                                };
                                // Длинный путь обрезается «…», целиком — во всплывающей подсказке.
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&path_text)
                                            .size(11.5)
                                            .monospace()
                                            .color(pal.muted),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&path_text);
                                if let Some(extra) = &t.extra_binary_path {
                                    let st = t
                                        .extra_binary_status
                                        .map(|s| patch_status_label(s, lang))
                                        .unwrap_or("?");
                                    let extra_text = format!(
                                        "{}: {extra} [{st}]",
                                        tr(lang, "Доп. бинарник", "Extra binary")
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&extra_text)
                                                .size(11.0)
                                                .monospace()
                                                .color(pal.muted),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(&extra_text);
                                }
                            });

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let busy = self.patch_busy;
                                    if glass_button(
                                        ui,
                                        tr(lang, "Выбрать...", "Browse..."),
                                        !busy,
                                        pal,
                                    )
                                    .clicked()
                                    {
                                        if let Some(picked) = rfd::FileDialog::new().pick_file() {
                                            self.config.patcher_overrides.insert(
                                                t.id.key().to_string(),
                                                picked.to_string_lossy().to_string(),
                                            );
                                            let _ = save_config(&self.config);
                                            self.spawn_scan_patcher(ctx);
                                        }
                                    }

                                    if t.has_backup
                                        && glass_button(
                                            ui,
                                            tr(lang, "Восстановить", "Restore"),
                                            !busy,
                                            pal,
                                        )
                                        .clicked()
                                    {
                                        self.spawn_restore_one(
                                            ctx,
                                            t.id,
                                            t.path.clone(),
                                            t.extra_binary_path.clone(),
                                        );
                                    }

                                    if !t.path.is_empty()
                                        && t.status != PatchStatus::Patched
                                        && primary_button(
                                            ui,
                                            tr(lang, "Пропатчить", "Patch"),
                                            !busy,
                                            pal,
                                        )
                                        .clicked()
                                    {
                                        self.spawn_patch_one(
                                            ctx,
                                            t.id,
                                            t.path.clone(),
                                            t.extra_binary_path.clone(),
                                        );
                                    }
                                },
                            );
                        });
                    });
                    ui.add_space(10.0);
                }

                if !self.patch_logs.is_empty() {
                    ui.add_space(4.0);
                    show_glass_pod(ui, pal, 14, Margin::same(13), |ui| {
                        ui.set_width((col_max - 28.0).max(320.0));
                        ui.horizontal(|ui| {
                            ui.label(semibold_text(
                                tr(lang, "Журнал операций", "Operation log"),
                                12.5,
                                pal.text,
                            ));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ghost_button(ui, tr(lang, "Очистить", "Clear"), true, pal)
                                        .clicked()
                                    {
                                        self.patch_logs.clear();
                                    }
                                },
                            );
                        });
                        ui.add_space(6.0);
                        for line in self.patch_logs.iter().rev().take(30).rev() {
                            ui.label(
                                RichText::new(line)
                                    .size(11.5)
                                    .monospace()
                                    .color(pal.text_secondary),
                            );
                        }
                    });
                }
            });
    }
}
