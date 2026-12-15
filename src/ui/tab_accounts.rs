//! Вкладка «Аккаунты»: список, квоты, действия с аккаунтом.

use super::*;

impl AntManagerApp {
    pub(super) fn render_accounts_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &ThemePalette) {
        let lang = self.lang();
        ui.horizontal(|ui| {
            ui.label(semibold_text(tr(lang, "Аккаунты", "Accounts"), 24.0, pal.text));
            ui.add_space(4.0);
            render_pill(
                ui,
                &format!("{}", self.accounts.len()),
                pal.btn_glass,
                pal.text_secondary,
                pal.btn_rim,
            );
        });
        ui.add_space(2.0);
        ui.label(
            RichText::new(tr(
                lang,
                "Быстрое переключение профилей, контроль лимитов и изолированный прокси на каждый аккаунт.",
                "Fast profile switching, quota tracking, and isolated per-account proxies.",
            ))
            .size(12.5)
            .color(pal.text_secondary),
        );
        ui.add_space(14.0);

        // Liquid Glass capsule action bar
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);

            if self.oauth_in_progress {
                if danger_button(ui, tr(lang, "Отменить вход", "Cancel Sign-In"), pal).clicked() {
                    self.cancel_google_login();
                }
            } else if primary_button(ui, tr(lang, "+ Добавить аккаунт", "+ Add Account"), true, pal).clicked() {
                self.spawn_google_login(ctx);
            }

            if glass_button(ui, tr(lang, "Импорт из системы", "Import System"), true, pal).clicked() {
                self.spawn_import_system(ctx);
            }

            if glass_button(ui, tr(lang, "Импорт JSON", "Import JSON"), true, pal).clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("JSON", &["json"])
                    .pick_file()
                {
                    match import_accounts_from_file(&path) {
                        Ok(cnt) => {
                            self.show_toast(
                                match lang {
                                    Lang::Ru => format!("Импортировано аккаунтов: {cnt}"),
                                    Lang::En => format!("Imported accounts: {cnt}"),
                                },
                                false,
                            );
                            self.spawn_load_accounts(ctx);
                        }
                        Err(err) => self.show_toast(err, true),
                    }
                }
            }

            if glass_button(ui, tr(lang, "Экспорт JSON", "Export JSON"), true, pal).clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name("ant-accounts-backup.json")
                    .add_filter("JSON", &["json"])
                    .save_file()
                {
                    match export_accounts_to_file(&path) {
                        Ok(cnt) => {
                            self.show_toast(
                                match lang {
                                    Lang::Ru => format!("Экспортировано аккаунтов: {cnt}"),
                                    Lang::En => format!("Exported accounts: {cnt}"),
                                },
                                false,
                            )
                        }
                        Err(err) => self.show_toast(err, true),
                    }
                }
            }

            if glass_button(ui, tr(lang, "Прокси списком", "Bulk Proxy"), !self.accounts.is_empty(), pal)
                .on_hover_text(tr(
                    lang,
                    "Вставить или загрузить список прокси и раздать по одному на аккаунт",
                    "Paste or load a proxy list and assign one per account",
                ))
                .clicked()
            {
                self.bulk_proxy_open = !self.bulk_proxy_open;
            }

            if glass_button(ui, tr(lang, "Обновить", "Refresh"), !self.accounts_loading, pal).clicked() {
                self.spawn_load_accounts(ctx);
            }

            let any_quota_loading = !self.quota_loading_ids.is_empty();
            let quota_btn_label = if any_quota_loading {
                tr(lang, "Лимиты...", "Quotas...")
            } else {
                tr(lang, "Обновить лимиты", "Refresh Quotas")
            };
            if glass_button(
                ui,
                quota_btn_label,
                !any_quota_loading && !self.accounts.is_empty(),
                pal,
            )
            .clicked()
            {
                self.spawn_fetch_all_quotas(ctx);
            }

            let any_proxy = self.accounts.iter().any(|a| a.active_proxy_url().is_some());
            if glass_button(ui, tr(lang, "Проверить прокси", "Check Proxies"), any_proxy, pal)
                .on_hover_text(tr(
                    lang,
                    "Проверить доступность Google и страну через прокси всех аккаунтов",
                    "Test Google reachability and exit country through all configured proxies",
                ))
                .clicked()
            {
                self.spawn_check_all_proxies(ctx);
            }
        });

        ui.add_space(16.0);

        if self.bulk_proxy_open && !self.accounts.is_empty() {
            self.render_bulk_proxy_panel(ui, ctx, pal);
            ui.add_space(14.0);
        }

        if self.accounts_loading && self.accounts.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.spinner();
            });
            return;
        }

        if self.accounts.is_empty() {
            show_glass_card(ui, ctx, pal, false, |ui| {
                ui.set_width(ui.available_width().min(MAX_CONTENT_WIDTH - 36.0));
                ui.add_space(12.0);
                ui.vertical_centered(|ui| {
                    ui.label(semibold_text(
                        tr(lang, "Нет сохранённых аккаунтов", "No saved accounts"),
                        16.0,
                        pal.text,
                    ));
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Нажмите «+ Добавить аккаунт» для входа через Google или «Импорт из системы».",
                            "Click \"+ Add Account\" to sign in with Google or \"Import System\".",
                        ))
                        .size(13.0)
                        .color(pal.muted),
                    );
                });
                ui.add_space(12.0);
            });
            return;
        }

        let accounts_snapshot = self.accounts.clone();
        let watch_mode = self.config.auto_switch_watch.as_str();
        let now_utc = chrono::Utc::now();
        let recommended_acc: Option<(AccountRecord, u8)> = if accounts_snapshot.len() > 1 {
            let mut best: Option<(AccountRecord, u8)> = None;
            for acc in &accounts_snapshot {
                if let Some(q) = &acc.quota {
                    let score = match watch_mode {
                        "gemini" => family_remaining(q, now_utc)
                            .get(&ModelFamily::Gemini)
                            .copied(),
                        "claude" => family_remaining(q, now_utc)
                            .get(&ModelFamily::ClaudeGpt)
                            .copied(),
                        _ => account_overall_quota(q),
                    };
                    if let Some(score) = score {
                        if score > 0 && best.as_ref().map(|b| score > b.1).unwrap_or(true) {
                            best = Some((acc.clone(), score));
                        }
                    }
                }
            }
            best
        } else {
            None
        };
        // Предупреждение в шапке, если у активного App или IDE аккаунта осталось < 15% квоты
        if let Some((best_acc, best_score)) = &recommended_acc {
            if *best_score >= 25 {
                let mut low_target: Option<(ClientTarget, String, String, String, u8)> = None;
                for (target, maybe_id) in [
                    (ClientTarget::Classic, self.active_map.app_account_id.as_deref()),
                    (ClientTarget::Ide, self.active_map.ide_account_id.as_deref()),
                ] {
                    let Some(active_id) = maybe_id else { continue };
                    if active_id == best_acc.id {
                        continue;
                    }
                    let Some(acc) = accounts_snapshot.iter().find(|a| a.id == active_id) else {
                        continue;
                    };
                    let Some(q) = &acc.quota else { continue };
                    let low_win = build_usage_groups(q)
                        .into_iter()
                        .filter(|g| match watch_mode {
                            "gemini" => g.title.contains("Gemini"),
                            "claude" => g.title.contains("Claude"),
                            _ => true,
                        })
                        .filter_map(|g| {
                            let pct = [g.weekly, g.five_hour]
                                .into_iter()
                                .flatten()
                                .map(|w| w.percentage)
                                .min()?;
                            Some((g.title, pct))
                        })
                        .min_by_key(|(_, pct)| *pct);

                    if let Some((low_family, pct)) = low_win {
                        if pct < 15 {
                            low_target = Some((
                                target,
                                acc.id.clone(),
                                acc.email.clone(),
                                low_family,
                                pct,
                            ));
                            break;
                        }
                    }
                }

                if let Some((target, active_id, active_email, low_family, min_pct)) = low_target {
                    let dismiss_key = format!("{active_id}:{low_family}:{min_pct}");
                    if self.low_quota_dismissed.as_deref() != Some(&dismiss_key) {
                        let best_name = best_acc
                            .name
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .unwrap_or(&best_acc.email);
                        let banner_w = ui.available_width().min(MAX_CONTENT_WIDTH);
                        let inner_w = (banner_w - 32.0).max(240.0);
                        let bg = pal.mix(
                            Color32::from_rgba_unmultiplied(38, 28, 14, 238),
                            Color32::from_rgba_unmultiplied(255, 248, 232, 246),
                        );
                        let bd = pal.mix(
                            Color32::from_rgba_unmultiplied(255, 200, 74, 155),
                            Color32::from_rgba_unmultiplied(212, 134, 18, 155),
                        );
                        let text_main = pal.mix(
                            Color32::from_rgb(255, 244, 214),
                            Color32::from_rgb(92, 50, 4),
                        );
                        let text_accent = pal.mix(
                            pal.warn_fg,
                            Color32::from_rgb(168, 86, 0),
                        );

                        egui::Frame::new()
                            .fill(bg)
                            .shadow(pal.card_shadow)
                            .stroke(Stroke::new(1.0_f32, bd))
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(Margin::symmetric(16, 10))
                            .show(ui, |ui| {
                                ui.set_width(inner_w);
                                let mut job = egui::text::LayoutJob::default();
                                let low_family_disp = match (lang, low_family.as_str()) {
                                    (Lang::En, "Gemini модели") => "Gemini Models",
                                    (Lang::En, "Claude и GPT") => "Claude & GPT",
                                    _ => low_family.as_str(),
                                };
                                job.append(
                                    &match lang {
                                        Lang::Ru => format!(
                                            "У активного аккаунта {active_email} мало квоты "
                                        ),
                                        Lang::En => format!(
                                            "Active account {active_email} is low on "
                                        ),
                                    },
                                    0.0,
                                    egui::TextFormat {
                                        font_id: semibold_font(13.0),
                                        color: text_main,
                                        ..Default::default()
                                    },
                                );
                                job.append(
                                    &format!("{low_family_disp} ({min_pct}%)"),
                                    0.0,
                                    egui::TextFormat {
                                        font_id: semibold_font(13.2),
                                        color: text_accent,
                                        ..Default::default()
                                    },
                                );

                                let btn_label = match lang {
                                    Lang::Ru => format!("Переключить на {best_name}"),
                                    Lang::En => format!("Switch to {best_name}"),
                                };
                                let btn_galley = ui.painter().layout_no_wrap(
                                    btn_label.clone(),
                                    semibold_font(12.4),
                                    pal.accent_text,
                                );
                                let right_w = (btn_galley.size().x + 28.0).max(96.0) + 34.0;
                                let busy = self.busy_account_id.is_some();

                                if inner_w >= right_w + 220.0 {
                                    let text_w = (inner_w - right_w - 14.0).max(160.0);
                                    ui.horizontal(|ui| {
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(text_w, 0.0),
                                            egui::Layout::top_down(egui::Align::LEFT),
                                            |ui| {
                                                ui.set_width(text_w);
                                                ui.add(egui::Label::new(job).wrap());
                                            },
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ghost_button(ui, "×", true, pal).clicked() {
                                                    self.low_quota_dismissed = Some(dismiss_key);
                                                }
                                                if primary_button(ui, &btn_label, !busy, pal)
                                                    .clicked()
                                                {
                                                    self.spawn_switch_account(
                                                        ctx,
                                                        best_acc.clone(),
                                                        target,
                                                    );
                                                }
                                            },
                                        );
                                    });
                                } else {
                                    ui.add(egui::Label::new(job).wrap());
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        if primary_button(ui, &btn_label, !busy, pal).clicked() {
                                            self.spawn_switch_account(
                                                ctx,
                                                best_acc.clone(),
                                                target,
                                            );
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ghost_button(ui, "×", true, pal).clicked() {
                                                    self.low_quota_dismissed = Some(dismiss_key);
                                                }
                                            },
                                        );
                                    });
                                }
                            });
                        ui.add_space(12.0);
                    }
                }
            }
        }

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let avail_w = ui.available_width();
                if avail_w >= 1460.0 && accounts_snapshot.len() >= 2 {
                    let grid_w = avail_w.min(1760.0);
                    let gap = 16.0_f32;
                    let col_w = (grid_w - gap) * 0.5;
                    ui.set_max_width(grid_w);

                    for pair in accounts_snapshot.chunks(2) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for acc in pair {
                                ui.allocate_ui_with_layout(
                                    Vec2::new(col_w, 0.0),
                                    egui::Layout::top_down(egui::Align::LEFT),
                                    |ui| {
                                        self.render_account_card(ui, ctx, acc, col_w, pal);
                                    },
                                );
                            }
                        });
                        ui.add_space(14.0);
                    }
                } else {
                    let col_max = avail_w.min(MAX_CONTENT_WIDTH);
                    ui.set_max_width(col_max);

                    for acc in &accounts_snapshot {
                        self.render_account_card(ui, ctx, acc, col_max, pal);
                        ui.add_space(14.0);
                    }
                }
            });
    }

    fn render_account_card(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        acc: &AccountRecord,
        card_width: f32,
        pal: &ThemePalette,
    ) {
        let is_busy = self.busy_account_id.as_deref() == Some(&acc.id);
        let active_app = self.active_map.app_account_id.as_deref() == Some(&acc.id);
        let active_ide = self.active_map.ide_account_id.as_deref() == Some(&acc.id);
        let is_highlighted =
            is_account_card_highlighted(&acc.id, &self.active_map, &self.running_apps);

        let _card_rect = show_glass_card(ui, ctx, pal, is_highlighted, |ui| {
            let inner_w = (card_width - 36.0).max(320.0);
            ui.set_width(inner_w);

            // 1. Identity & Capsule Actions Header
            let stack_actions = inner_w < 760.0;
            ui.horizontal(|ui| {
                let avatar_tex = acc
                    .avatar_url
                    .as_deref()
                    .map(str::trim)
                    .and_then(|u| match self.avatars.get(u) {
                        Some(AvatarSlot::Ready(t)) => Some(t),
                        _ => None,
                    });
                render_avatar(
                    ui,
                    acc.name.as_deref().unwrap_or(&acc.email),
                    avatar_color_for(&acc.email),
                    avatar_tex,
                    pal,
                );
                ui.add_space(8.0);

                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.horizontal_wrapped(|ui| {
                        let display_name = acc
                            .name
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or(&acc.email);
                        ui.label(semibold_text(display_name, 15.8, pal.text));

                        if let Some(sub) =
                            acc.quota.as_ref().and_then(classify_subscription)
                        {
                            let short_label = if sub.tier_badge.starts_with("Ultra") {
                                "Ultra"
                            } else if sub.tier_badge.starts_with("Pro")
                                || sub.tier_badge.starts_with("Студ")
                            {
                                "Pro"
                            } else if sub.tier_badge.starts_with("Free") {
                                "Free"
                            } else {
                                "Pro"
                            };
                            let (t_bg, t_fg, t_bd) = if sub.is_restricted {
                                (pal.warn_bg, pal.warn_fg, pal.warn_border)
                            } else if sub.is_paid_full {
                                (
                                    pal.accent_soft,
                                    pal.mix(Color32::from_rgb(138, 192, 255), pal.accent),
                                    pal.accent_border,
                                )
                            } else {
                                (pal.btn_glass, pal.text_secondary, pal.btn_rim)
                            };
                            let lang = self.lang();
                            let tooltip = match (lang, sub.is_restricted) {
                                (Lang::Ru, true) => format!(
                                    "Ограниченная подписка (студенческая / базовый доступ) • {}",
                                    sub.models_badge
                                ),
                                (Lang::Ru, false) => format!(
                                    "Полная платная подписка • {}",
                                    sub.models_badge
                                ),
                                (Lang::En, true) => {
                                    "Restricted subscription (student / limited model access)".to_string()
                                }
                                (Lang::En, false) => {
                                    "Full paid subscription (all models available)".to_string()
                                }
                            };
                            render_pill_with_tooltip(
                                ui,
                                short_label,
                                t_bg,
                                t_fg,
                                t_bd,
                                &tooltip,
                            );
                        }
                    });

                    ui.label(
                        RichText::new(&acc.email)
                            .size(12.5)
                            .color(pal.text_secondary),
                    );
                });

                if !stack_actions {
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| self.render_account_actions(ui, ctx, acc, is_busy, pal),
                    );
                }
            });

            // В узком окне или в 2-колоночной сетке кнопки уходят на отдельную строку
            if stack_actions {
                ui.add_space(8.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), 32.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| self.render_account_actions(ui, ctx, acc, is_busy, pal),
                );
            }

            // 2. Symmetrical Compact Frosted Usage Pods
            ui.add_space(12.0);
            self.render_account_usage_grid(ui, acc, pal);

            // 3. Integrated Footer Bar (Proxy + Quota refresh)
            ui.add_space(10.0);
            draw_glass_divider(ui, pal);
            ui.add_space(8.0);

            let live_proxy = if active_app {
                self.running_apps.classic_proxy.clone()
            } else if active_ide {
                self.running_apps.ide_proxy.clone()
            } else {
                None
            };
            self.render_account_footer_bar(
                ui,
                ctx,
                acc,
                live_proxy.as_deref(),
                pal,
            );
        });
    }

    /// Панель «Прокси списком»: список прокси (вставить или из .txt) раздаётся
    /// по аккаунтам сверху вниз, по одному прокси на аккаунт.
    fn render_bulk_proxy_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &ThemePalette) {
        let lang = self.lang();
        let (parsed, errors) = parse_proxy_list(&self.bulk_proxy_text);
        let targets: Vec<AccountRecord> = self
            .accounts
            .iter()
            .filter(|a| !self.bulk_proxy_only_empty || a.proxy_url.is_none())
            .cloned()
            .collect();

        show_glass_card(ui, ctx, pal, false, |ui| {
            ui.set_width((ui.available_width().min(MAX_CONTENT_WIDTH) - 36.0).max(320.0));
            ui.label(semibold_text(
                tr(lang, "Прокси списком", "Bulk Proxy"),
                15.0,
                pal.text,
            ));
            ui.add_space(2.0);
            ui.label(
                RichText::new(tr(
                    lang,
                    "По одному на строку: host:port, host:port:логин:пароль, логин:пароль@host:port, socks5://host:port. \
                     Строки с # пропускаются. Прокси раздаются по аккаунтам сверху вниз, по одному на аккаунт.",
                    "One per line: host:port, host:port:user:pass, user:pass@host:port, socks5://host:port. \
                     Lines starting with # are skipped. Assigned top-to-bottom, one proxy per account.",
                ))
                .size(11.5)
                .color(pal.muted),
            );
            ui.add_space(8.0);

            ui.add(
                egui::TextEdit::multiline(&mut self.bulk_proxy_text)
                    .font(FontId::monospace(12.5))
                    .desired_rows(6)
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(10, 8))
                    .hint_text("1.2.3.4:8000:user:pass\nsocks5://5.6.7.8:1080\n127.0.0.1:2080"),
            );
            ui.add_space(6.0);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                render_pill(
                    ui,
                    &match lang {
                        Lang::Ru => format!("Распознано: {}", parsed.len()),
                        Lang::En => format!("Parsed: {}", parsed.len()),
                    },
                    pal.btn_glass,
                    pal.text_secondary,
                    pal.btn_rim,
                );
                if !errors.is_empty() {
                    let tip = errors
                        .iter()
                        .take(8)
                        .map(|(line, e)| format!("{} {line}: {e}", tr(lang, "Строка", "Line")))
                        .collect::<Vec<_>>()
                        .join("\n");
                    render_pill_with_tooltip(
                        ui,
                        &match lang {
                            Lang::Ru => format!("С ошибкой: {}", errors.len()),
                            Lang::En => format!("Invalid: {}", errors.len()),
                        },
                        pal.danger_bg,
                        pal.danger_fg,
                        pal.danger_border,
                        &tip,
                    );
                }
                render_pill(
                    ui,
                    &match lang {
                        Lang::Ru => format!("Аккаунтов получат: {}", parsed.len().min(targets.len())),
                        Lang::En => format!("Accounts to assign: {}", parsed.len().min(targets.len())),
                    },
                    pal.proxy_bg,
                    pal.proxy_fg,
                    pal.proxy_border,
                );
            });
            ui.add_space(8.0);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                let mut only_empty = self.bulk_proxy_only_empty;
                if render_toggle_switch(ui, &mut only_empty, pal) {
                    self.bulk_proxy_only_empty = only_empty;
                }
                ui.label(
                    RichText::new(tr(
                        lang,
                        "Только аккаунтам без прокси",
                        "Only accounts without a proxy",
                    ))
                    .size(12.0)
                    .color(pal.text_secondary),
                );
                ui.add_space(8.0);

                let can_apply = !parsed.is_empty() && !targets.is_empty();
                if primary_button(
                    ui,
                    tr(lang, "Раздать по аккаунтам", "Assign to Accounts"),
                    can_apply,
                    pal,
                )
                .clicked()
                {
                    self.apply_bulk_proxies(ctx, &parsed, &targets);
                }
                if glass_button(ui, tr(lang, "Из файла…", "From File…"), true, pal).clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter(tr(lang, "Текст", "Text"), &["txt", "csv", "list"])
                        .pick_file()
                    {
                        match std::fs::read(&path) {
                            Ok(bytes) => {
                                self.bulk_proxy_text = String::from_utf8_lossy(&bytes)
                                    .trim_start_matches('\u{feff}')
                                    .to_string();
                            }
                            Err(e) => self.show_toast(
                                format!("{}: {e}", tr(lang, "Не удалось прочитать файл", "Failed to read file")),
                                true,
                            ),
                        }
                    }
                }
                let saved_proxies: Vec<String> = self
                    .accounts
                    .iter()
                    .filter_map(|a| a.proxy_url.as_deref())
                    .filter(|s| !s.trim().is_empty())
                    .map(ToString::to_string)
                    .collect();
                if glass_button(
                    ui,
                    tr(lang, "Экспорт .txt", "Export .txt"),
                    !saved_proxies.is_empty(),
                    pal,
                )
                .on_hover_text(tr(
                    lang,
                    "Сохранить прокси всех аккаунтов в текстовый файл",
                    "Save all configured proxies to a text file",
                ))
                .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("ant-proxies.txt")
                        .add_filter("TXT", &["txt"])
                        .save_file()
                    {
                        match std::fs::write(&path, saved_proxies.join("\n")) {
                            Ok(_) => self.show_toast(
                                match lang {
                                    Lang::Ru => format!("Экспортировано прокси: {}", saved_proxies.len()),
                                    Lang::En => format!("Exported proxies: {}", saved_proxies.len()),
                                },
                                false,
                            ),
                            Err(e) => self.show_toast(
                                format!("{}: {e}", tr(lang, "Ошибка сохранения", "Save failed")),
                                true,
                            ),
                        }
                    }
                }
                if ghost_button(ui, tr(lang, "Закрыть", "Close"), true, pal).clicked() {
                    self.bulk_proxy_open = false;
                }
            });
        });
    }

    fn apply_bulk_proxies(&mut self, ctx: &egui::Context, proxies: &[String], targets: &[AccountRecord]) {
        let lang = self.lang();
        let n = proxies.len().min(targets.len());
        let mut done = 0;
        let mut last_err = None;
        for (acc, proxy) in targets.iter().zip(proxies.iter()) {
            match update_account_proxy(&acc.id, Some(proxy), true) {
                Ok(_) => {
                    done += 1;
                    self.spawn_check_proxy(ctx, acc.id.clone(), proxy.clone());
                }
                Err(e) => last_err = Some(e),
            }
        }
        let mut msg = match lang {
            Lang::Ru => format!("Прокси назначены: {done} из {n}, идёт проверка"),
            Lang::En => format!("Assigned {done} of {n} proxies, testing..."),
        };
        if targets.len() > n {
            msg.push_str(&match lang {
                Lang::Ru => format!(" • без прокси осталось: {}", targets.len() - n),
                Lang::En => format!(" • remaining without proxy: {}", targets.len() - n),
            });
        }
        if proxies.len() > n {
            msg.push_str(&match lang {
                Lang::Ru => format!(" • лишних прокси: {}", proxies.len() - n),
                Lang::En => format!(" • unused proxies: {}", proxies.len() - n),
            });
        }
        match last_err {
            Some(e) => self.show_toast(format!("{msg}. {}: {e}", tr(lang, "Ошибка", "Error")), true),
            None => {
                self.show_toast(msg, false);
                self.bulk_proxy_open = false;
                self.bulk_proxy_text.clear();
            }
        }
        self.spawn_load_accounts(ctx);
    }

    /// Кнопки действий в шапке карточки аккаунта (справа налево).
    pub(super) fn render_account_actions(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        acc: &AccountRecord,
        is_busy: bool,
        pal: &ThemePalette,
    ) {
        let lang = self.lang();
        ui.spacing_mut().item_spacing.x = 6.0;
        let confirming_del =
            self.confirm_delete_id.as_deref() == Some(&acc.id);
        if confirming_del {
            if danger_button(ui, tr(lang, "Да, удалить", "Yes, delete"), pal).clicked() {
                self.confirm_delete_id = None;
                match delete_account(&acc.id) {
                    Ok(_) => {
                        self.show_toast(
                            match lang {
                                Lang::Ru => format!("Удалён аккаунт {}", acc.email),
                                Lang::En => format!("Deleted account {}", acc.email),
                            },
                            false,
                        );
                        self.spawn_load_accounts(ctx);
                    }
                    Err(err) => self.show_toast(err, true),
                }
            }
            if glass_button(ui, tr(lang, "Отмена", "Cancel"), true, pal).clicked() {
                self.confirm_delete_id = None;
            }
        } else if trash_icon_button(ui, !is_busy, pal)
            .on_hover_text(tr(lang, "Удалить аккаунт", "Delete account"))
            .clicked()
        {
            self.confirm_delete_id = Some(acc.id.clone());
        }

        if glass_button(ui, tr(lang, "Токен", "Token"), !is_busy, pal)
            .on_hover_text(tr(lang, "Обновить OAuth-токен аккаунта", "Refresh OAuth token"))
            .clicked()
        {
            self.spawn_refresh_account(ctx, acc.clone());
        }

        if glass_button(ui, "CLI", !is_busy, pal)
            .on_hover_text(tr(
                lang,
                "Применить для Antigravity CLI (agy)",
                "Apply to Antigravity CLI (agy)",
            ))
            .clicked()
        {
            self.spawn_switch_account(
                ctx,
                acc.clone(),
                ClientTarget::Agy,
            );
        }

        if glass_button(ui, "IDE", !is_busy, pal)
            .on_hover_text(tr(
                lang,
                "Переключить и запустить Antigravity IDE",
                "Switch and launch Antigravity IDE",
            ))
            .clicked()
        {
            self.spawn_switch_account(
                ctx,
                acc.clone(),
                ClientTarget::Ide,
            );
        }

        let primary_label = if is_busy {
            tr(lang, "Переключение...", "Switching...")
        } else if acc.active_proxy_url().is_some() {
            tr(lang, "Запустить App (прокси)", "Launch App (proxy)")
        } else {
            tr(lang, "Запустить App", "Launch App")
        };
        if primary_button(ui, primary_label, !is_busy, pal).clicked() {
            self.spawn_switch_account(
                ctx,
                acc.clone(),
                ClientTarget::Classic,
            );
        }
    }

    pub(super) fn render_account_usage_grid(
        &self,
        ui: &mut egui::Ui,
        acc: &AccountRecord,
        pal: &ThemePalette,
    ) {
        let lang = self.lang();
        let is_loading = self.quota_loading_ids.contains_key(&acc.id);
        let quota_err = self.quota_errors.get(&acc.id);
        let avail_w = ui.available_width();

        if let Some(quota) = &acc.quota {
            if quota.is_forbidden {
                render_pill(
                    ui,
                    tr(
                        lang,
                        "Доступ к моделям ограничен (403)",
                        "Model access restricted (403)",
                    ),
                    pal.danger_bg,
                    pal.danger_fg,
                    pal.danger_border,
                );
            } else {
                let groups = build_usage_groups(quota);
                if groups.is_empty() {
                    ui.label(
                        RichText::new(tr(lang, "Нет данных по лимитам", "No quota data"))
                            .size(12.0)
                            .color(pal.muted),
                    );
                } else {
                    let cols = groups.len().min(2);
                    let gap = 10.0_f32;
                    let tile_width = if cols >= 2 {
                        ((avail_w - gap) * 0.5 - 26.0).max(240.0)
                    } else {
                        ((avail_w * 0.52) - 26.0).clamp(280.0, 430.0)
                    };

                    ui.spacing_mut().item_spacing.x = gap;
                    ui.horizontal_wrapped(|ui| {
                        for g in &groups {
                            render_usage_group_card(ui, g, tile_width, lang, pal);
                        }
                    });
                }
            }
        } else if is_loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(tr(lang, "Загрузка лимитов...", "Loading quotas..."))
                        .size(12.0)
                        .color(pal.muted),
                );
            });
        } else {
            ui.label(
                RichText::new(tr(lang, "Лимиты ещё не загружены", "Quotas not loaded yet"))
                    .size(12.0)
                    .color(pal.muted),
            );
        }

        if let Some(err) = quota_err {
            ui.add_space(4.0);
            ui.label(RichText::new(err).size(11.5).color(pal.danger_fg));
        }
    }

    pub(super) fn render_account_footer_bar(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        acc: &AccountRecord,
        live_running_proxy: Option<&str>,
        pal: &ThemePalette,
    ) {
        let lang = self.lang();
        let is_editing = self.editing_proxy_account_id.as_deref() == Some(&acc.id);
        let check_state = self.proxy_check_states.get(&acc.id).cloned();
        let is_quota_loading = self.quota_loading_ids.contains_key(&acc.id);

        let avail_w = ui.available_width();
        let left_max_w = (avail_w - 142.0).max(160.0);
        let left_layout = if avail_w >= 680.0 {
            egui::Layout::left_to_right(egui::Align::Center)
        } else {
            egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true)
        };
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(left_max_w, 24.0),
                left_layout,
                |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    let mut proxy_on = acc.proxy_enabled;
                    if render_toggle_switch(ui, &mut proxy_on, pal) {
                        if proxy_on {
                            if let Some(existing_url) =
                                acc.proxy_url.as_deref().filter(|s| !s.is_empty())
                            {
                                match update_account_proxy(&acc.id, Some(existing_url), true) {
                                    Ok(_) => {
                                        self.show_toast(
                                            match lang {
                                                Lang::Ru => format!(
                                                    "Прокси включён для {}: {}",
                                                    acc.email,
                                                    mask_proxy_url(existing_url)
                                                ),
                                                Lang::En => format!(
                                                    "Proxy enabled for {}: {}",
                                                    acc.email,
                                                    mask_proxy_url(existing_url)
                                                ),
                                            },
                                            false,
                                        );
                                        self.spawn_load_accounts(ctx);
                                    }
                                    Err(err) => self.show_toast(err, true),
                                }
                            } else {
                                self.editing_proxy_account_id = Some(acc.id.clone());
                                self.editing_proxy_draft = "127.0.0.1:2080".to_string();
                            }
                        } else {
                            match update_account_proxy(&acc.id, acc.proxy_url.as_deref(), false) {
                                Ok(_) => {
                                    self.show_toast(
                                        match lang {
                                            Lang::Ru => format!(
                                                "Прокси отключён для {} (прямое подключение)",
                                                acc.email
                                            ),
                                            Lang::En => format!(
                                                "Proxy disabled for {} (direct connection)",
                                                acc.email
                                            ),
                                        },
                                        false,
                                    );
                                    self.spawn_load_accounts(ctx);
                                }
                                Err(err) => self.show_toast(err, true),
                            }
                        }
                    }

                    ui.label(semibold_text(
                        tr(lang, "Прокси", "Proxy"),
                        12.5,
                        if acc.proxy_enabled { pal.text } else { pal.muted },
                    ));

                    if let Some(active_url) = acc.active_proxy_url() {
                        render_sized_pill(
                            ui,
                            &mask_proxy_url(active_url),
                            pal.proxy_bg,
                            pal.proxy_fg,
                            pal.proxy_border,
                            24.0,
                            11.5,
                        );

                        match &check_state {
                            Some(ProxyCheckState::Checking) => {
                                ui.spinner();
                            }
                            Some(ProxyCheckState::Ok(res)) => {
                                let ms_unit = tr(lang, "мс", "ms");
                                let label = if let Some(cc) = &res.country {
                                    format!("{cc} • {} {ms_unit}", res.latency_ms)
                                } else {
                                    format!("{} {ms_unit}", res.latency_ms)
                                };
                                render_sized_pill(
                                    ui,
                                    &label,
                                    pal.success_bg,
                                    pal.success_fg,
                                    pal.success_border,
                                    24.0,
                                    11.5,
                                )
                                .on_hover_text(tr(
                                    lang,
                                    "Google отвечает через этот прокси",
                                    "Google responds through this proxy",
                                ));
                            }
                            Some(ProxyCheckState::Err(msg)) => {
                                render_sized_pill(
                                    ui,
                                    tr(lang, "Недоступен", "Unreachable"),
                                    pal.danger_bg,
                                    pal.danger_fg,
                                    pal.danger_border,
                                    24.0,
                                    11.5,
                                )
                                .on_hover_text(msg);
                            }
                            None => {}
                        }

                        if small_glass_button(ui, tr(lang, "Проверить", "Check"), true, pal).clicked() {
                            self.spawn_check_proxy(ctx, acc.id.clone(), active_url.to_string());
                        }
                        if small_glass_button(ui, tr(lang, "Изменить", "Edit"), true, pal).clicked() {
                            self.editing_proxy_account_id = Some(acc.id.clone());
                            self.editing_proxy_draft = active_url.to_string();
                        }
                    } else if let Some(live_p) = live_running_proxy {
                        render_sized_pill(
                            ui,
                            &format!("{}: {live_p}", tr(lang, "Активен в процессе", "Active in process")),
                            pal.proxy_bg,
                            pal.proxy_fg,
                            pal.proxy_border,
                            24.0,
                            11.5,
                        );
                        if small_glass_button(ui, tr(lang, "Привязать", "Bind"), true, pal).clicked() {
                            match update_account_proxy(&acc.id, Some(live_p), true) {
                                Ok(_) => {
                                    self.show_toast(
                                        match lang {
                                            Lang::Ru => format!("Прокси {live_p} сохранён для {}", acc.email),
                                            Lang::En => format!("Proxy {live_p} saved for {}", acc.email),
                                        },
                                        false,
                                    );
                                    self.spawn_load_accounts(ctx);
                                }
                                Err(err) => self.show_toast(err, true),
                            }
                        }
                        if !is_editing && small_glass_button(ui, tr(lang, "Настроить", "Configure"), true, pal).clicked() {
                            self.editing_proxy_account_id = Some(acc.id.clone());
                            self.editing_proxy_draft = live_p.to_string();
                        }
                    } else {
                        let saved_hint = acc
                            .proxy_url
                            .as_deref()
                            .map(|u| match lang {
                                Lang::Ru => format!("Напрямую (сохранён {})", mask_proxy_url(u)),
                                Lang::En => format!("Direct (saved {})", mask_proxy_url(u)),
                            })
                            .unwrap_or_else(|| tr(lang, "Прямое подключение", "Direct connection").to_string());
                        ui.label(RichText::new(saved_hint).size(12.0).color(pal.muted));
                        if !is_editing && small_glass_button(ui, tr(lang, "Настроить", "Configure"), true, pal).clicked() {
                            self.editing_proxy_account_id = Some(acc.id.clone());
                            self.editing_proxy_draft = acc
                                .proxy_url
                                .clone()
                                .unwrap_or_else(|| "127.0.0.1:2080".to_string());
                        }
                    }
                },
            );

            // Right: Crisp frosted micro-capsule for per-account quota refresh
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if is_quota_loading {
                    ui.spinner();
                } else if small_glass_button(ui, tr(lang, "Обновить лимиты", "Refresh Quotas"), true, pal).clicked() {
                    self.spawn_fetch_quota_for_account(ctx, acc.clone());
                }
            });
        });

        if is_editing {
            ui.add_space(8.0);
            show_glass_pod(ui, pal, 13, Margin::same(11), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add_sized(
                        [260.0, 28.0],
                        egui::TextEdit::singleline(&mut self.editing_proxy_draft)
                            .font(FontId::monospace(12.5))
                            .margin(Margin::symmetric(10, 6))
                            .vertical_align(egui::Align::Center)
                            .hint_text(tr(
                                lang,
                                "host:port, host:port:логин:пароль, socks5://…",
                                "host:port, host:port:user:pass, socks5://…",
                            )),
                    );

                    if primary_button(ui, tr(lang, "Сохранить и включить", "Save & Enable"), true, pal).clicked() {
                        let raw = self.editing_proxy_draft.trim().to_string();
                        if raw.is_empty() {
                            match update_account_proxy(&acc.id, None, false) {
                                Ok(_) => {
                                    self.editing_proxy_account_id = None;
                                    self.show_toast(tr(lang, "Прокси очищен", "Proxy cleared"), false);
                                    self.spawn_load_accounts(ctx);
                                }
                                Err(err) => self.show_toast(err, true),
                            }
                        } else {
                            match canonical_proxy_url(&raw).and_then(|canon| {
                                update_account_proxy(&acc.id, Some(&canon), true).map(|_| canon)
                            }) {
                                Ok(canon) => {
                                    self.editing_proxy_account_id = None;
                                    self.show_toast(
                                        match lang {
                                            Lang::Ru => format!(
                                                "Прокси сохранён для {}: {}",
                                                acc.email,
                                                mask_proxy_url(&canon)
                                            ),
                                            Lang::En => format!(
                                                "Proxy saved for {}: {}",
                                                acc.email,
                                                mask_proxy_url(&canon)
                                            ),
                                        },
                                        false,
                                    );
                                    // Сразу проверить, что через него доходит Google
                                    self.spawn_check_proxy(ctx, acc.id.clone(), canon);
                                    self.spawn_load_accounts(ctx);
                                }
                                Err(err) => self.show_toast(err, true),
                            }
                        }
                    }

                    if small_glass_button(ui, tr(lang, "Проверить", "Check"), true, pal).clicked() {
                        let raw = self.editing_proxy_draft.trim().to_string();
                        if !raw.is_empty() {
                            self.spawn_check_proxy(ctx, acc.id.clone(), raw);
                        }
                    }

                    if small_glass_button(ui, "Throne 127.0.0.1:2080", true, pal).clicked() {
                        self.editing_proxy_draft = "127.0.0.1:2080".to_string();
                    }

                    if ghost_button(ui, tr(lang, "Отмена", "Cancel"), true, pal).clicked() {
                        self.editing_proxy_account_id = None;
                    }
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new(tr(
                        lang,
                        "Прокси действует только на Antigravity, запущенный отсюда: окну передаётся --proxy-server, \
                         а language_server.exe (ИИ-запросы) — HTTP_PROXY/HTTPS_PROXY/ALL_PROXY. Реестр и система не меняются.",
                        "Applies only to Antigravity launched from here: --proxy-server is passed to Chromium and HTTP_PROXY/HTTPS_PROXY/ALL_PROXY to language_server.exe. System registry is untouched.",
                    ))
                    .size(11.0)
                    .color(pal.muted),
                );
                let draft_has_auth = normalize_proxy_urls(&self.editing_proxy_draft)
                    .map(|n| n.has_auth)
                    .unwrap_or(false);
                if draft_has_auth {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Прокси с логином: встроенный локальный релей автоматически подставит логин/пароль для окна Antigravity; \
                             при желании можно по-прежнему использовать Throne (127.0.0.1:2080).",
                            "Authenticated proxy: the built-in local relay automatically injects credentials for the Antigravity window; you can also keep using Throne (127.0.0.1:2080).",
                        ))
                        .size(11.0)
                        .color(pal.text_secondary),
                    );
                }
            });
        }
    }
}

/// Определяет, нужно ли подсвечивать карточку аккаунта синей рамкой.
/// Если хотя бы один клиент запущен, подсвечиваем только аккаунты реально запущенных
/// клиентов — иначе старый токен неактивного IDE/CLI на диске подсвечивал бы вторую карточку.
/// Если ничего не запущено, подсвечиваем основной клиент (`App`, затем `IDE`, затем `CLI`).
fn is_account_card_highlighted(
    acc_id: &str,
    active: &ActiveAccountMap,
    running: &RunningAppsStatus,
) -> bool {
    let active_app = active.app_account_id.as_deref() == Some(acc_id);
    let active_ide = active.ide_account_id.as_deref() == Some(acc_id);
    let active_agy = active.agy_account_id.as_deref() == Some(acc_id);

    let any_running = running.classic_running || running.ide_running || running.agy_running;
    if any_running {
        (running.classic_running && active_app)
            || (running.ide_running && active_ide)
            || (running.agy_running && active_agy)
    } else {
        active_app
            || (active.app_account_id.is_none() && active_ide)
            || (active.app_account_id.is_none()
                && active.ide_account_id.is_none()
                && active_agy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_classic_ignores_stale_idle_ide_and_cli_tokens() {
        let active = ActiveAccountMap {
            app_account_id: Some("A".to_string()),
            ide_account_id: Some("B".to_string()),
            agy_account_id: Some("B".to_string()),
        };
        let running = RunningAppsStatus {
            classic_running: true,
            ..Default::default()
        };
        assert!(is_account_card_highlighted("A", &active, &running));
        assert!(!is_account_card_highlighted("B", &active, &running));
    }

    #[test]
    fn idle_clients_highlight_only_primary_account() {
        let active = ActiveAccountMap {
            app_account_id: Some("A".to_string()),
            ide_account_id: Some("B".to_string()),
            agy_account_id: Some("B".to_string()),
        };
        let running = RunningAppsStatus::default();
        assert!(is_account_card_highlighted("A", &active, &running));
        assert!(!is_account_card_highlighted("B", &active, &running));
    }

    #[test]
    fn multiple_running_clients_highlight_their_respective_accounts() {
        let active = ActiveAccountMap {
            app_account_id: Some("A".to_string()),
            ide_account_id: Some("B".to_string()),
            agy_account_id: None,
        };
        let running = RunningAppsStatus {
            classic_running: true,
            ide_running: true,
            ..Default::default()
        };
        assert!(is_account_card_highlighted("A", &active, &running));
        assert!(is_account_card_highlighted("B", &active, &running));
    }
}
