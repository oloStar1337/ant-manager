use crate::config::{
    agent_data_dir, is_autostart_enabled, load_config, save_config, set_autostart_enabled,
    AppConfig,
};
mod avatar;
mod glass;
mod sidebar;
mod tab_accounts;
mod tab_patcher;
mod tab_settings;
mod titlebar;
mod widgets;

use avatar::*;
use glass::*;
use titlebar::*;
use widgets::*;

use crate::db::{
    delete_account, export_accounts_to_file, import_accounts_from_file, list_accounts,
    update_account_proxy, upsert_google_account, AccountQuota, AccountRecord,
};
use crate::i18n::{tr, Lang};
use crate::oauth::start_google_oauth_login;
use crate::patcher::{
    patch_target, restore_target, scan_targets, PatchActionResult, PatchScanResult, PatchStatus,
    PatchTargetId, PATCHER_SIGNATURES_VERSION,
};
use crate::quota::{
    account_overall_quota, build_usage_groups, candidate_score, classify_subscription,
    exhausted_families, family_remaining, fetch_account_quota, min_candidate_pct, ModelFamily,
    UsageGroupView, WindowLimitView,
};
use crate::runtime::{
    canonical_proxy_url, detect_active_accounts, detect_running_apps,
    import_current_system_account, mask_proxy_url, normalize_proxy_urls, parse_proxy_list,
    refresh_single_account, switch_account, test_proxy_connectivity, ActiveAccountMap,
    ClientTarget, ProxyCheckResult, RunningAppsStatus,
};
use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Margin, Pos2, Rect, RichText, Shadow, Shape,
    Stroke, StrokeKind, TextureId, Vec2,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_CONTENT_WIDTH: f32 = 1000.0;

/// Как часто обновлять квоты, пока включена автосмена аккаунта.
const AUTO_QUOTA_REFRESH: Duration = Duration::from_secs(180);
/// Пауза после автосмены, прежде чем тот же клиент можно переключить снова.
const AUTO_SWITCH_COOLDOWN: Duration = Duration::from_secs(180);
/// Квоты старше этого возраста (сек) для автосмены не используются.
const AUTO_QUOTA_MAX_AGE_SECS: i64 = 15 * 60;

/// Пауза между фоновыми проверками сторожа патчей (30 минут).
const PATCH_WATCH_INTERVAL: Duration = Duration::from_secs(30 * 60);
const MAX_AUTO_SWITCH_HISTORY: usize = 30;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct AutoSwitchLogEntry {
    pub time: String,
    pub client: String,
    pub from_email: String,
    pub to_email: String,
    pub families: String,
}

fn wake_ui(ctx: &egui::Context) {
    ctx.request_repaint();
    crate::tray::wake_if_hidden();
}

fn auto_switch_history_path() -> PathBuf {
    agent_data_dir().join("auto_switch_history.json")
}

fn load_auto_switch_history() -> Vec<AutoSwitchLogEntry> {
    let Ok(raw) = std::fs::read_to_string(auto_switch_history_path()) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub(super) fn save_auto_switch_history(entries: &[AutoSwitchLogEntry]) {
    let dir = agent_data_dir();
    if std::fs::create_dir_all(&dir).is_ok() {
        if let Ok(json) = serde_json::to_string_pretty(entries) {
            let _ = std::fs::write(auto_switch_history_path(), json);
        }
    }
}

fn semibold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

fn semibold_text(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text).font(semibold_font(size)).color(color)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NavTab {
    Accounts,
    Patcher,
    Settings,
}

#[derive(Debug, Clone)]
struct ToastMessage {
    text: String,
    is_error: bool,
    created_at: Instant,
}

#[derive(Debug, Clone)]
enum ProxyCheckState {
    Checking,
    Ok(ProxyCheckResult),
    Err(String),
}

enum BgEvent {
    AccountsLoaded {
        accounts: Result<Vec<AccountRecord>, String>,
        active: ActiveAccountMap,
        running: RunningAppsStatus,
    },
    StatusSnapshot {
        active: ActiveAccountMap,
        running: RunningAppsStatus,
    },
    OperationToast {
        text: String,
        is_error: bool,
        reload_accounts: bool,
    },
    OAuthFinished {
        result: Result<AccountRecord, String>,
    },
    ProxyChecked {
        account_id: String,
        result: Result<ProxyCheckResult, String>,
    },
    QuotaUpdated {
        account_id: String,
        result: Result<AccountQuota, String>,
    },
    PatchScanFinished(PatchScanResult),
    PatchActionFinished {
        results: Vec<PatchActionResult>,
        scan: PatchScanResult,
    },
    AvatarLoaded {
        url: String,
        result: Result<egui::ColorImage, String>,
    },
}

enum AvatarSlot {
    Loading,
    Ready(egui::TextureHandle),
    Failed,
}

#[derive(Clone, Copy)]
struct GlassVariant {
    radius: u8,
    active: bool,
    recessed: bool,
}

struct ThemePalette {
    dark: bool,
    /// 0 — тёмная тема, 1 — светлая; между ними — плавный переход.
    light: f32,
    canvas_veil: Color32,
    canvas_opaque: Color32,
    sidebar_glass: Color32,
    card_glass: Color32,
    card_glass_active: Color32,
    pod_glass: Color32,
    btn_glass: Color32,
    btn_glass_hover: Color32,
    btn_rim: Color32,
    btn_rim_hover: Color32,
    input_bg: Color32,
    divider: Color32,
    rim_outer: Color32,
    rim_active: Color32,
    specular_top: Color32,
    specular_sheen: Color32,
    caustic_bottom: Color32,
    caustic_hover: Color32,
    card_shadow: Shadow,
    sidebar_shadow: Shadow,
    text: Color32,
    text_secondary: Color32,
    muted: Color32,
    accent: Color32,
    accent_hover: Color32,
    accent_soft: Color32,
    accent_border: Color32,
    accent_text: Color32,
    success_bg: Color32,
    success_fg: Color32,
    success_border: Color32,
    warn_bg: Color32,
    warn_fg: Color32,
    warn_border: Color32,
    danger_bg: Color32,
    danger_fg: Color32,
    danger_border: Color32,
    proxy_bg: Color32,
    proxy_fg: Color32,
    proxy_border: Color32,
    switch_off: Color32,
    track_bg: Color32,
}

impl ThemePalette {
    /// Палитра между тёмной (0) и светлой (1) — для плавной смены темы.
    fn blend(light: f32) -> Self {
        let t = light.clamp(0.0, 1.0);
        if t <= 0.001 {
            return Self::from_dark(true);
        }
        if t >= 0.999 {
            return Self::from_dark(false);
        }
        let (d, l) = (Self::from_dark(true), Self::from_dark(false));
        Self {
            dark: t < 0.5,
            light: t,
            canvas_veil: Mix::mix(d.canvas_veil, l.canvas_veil, t),
            canvas_opaque: Mix::mix(d.canvas_opaque, l.canvas_opaque, t),
            sidebar_glass: Mix::mix(d.sidebar_glass, l.sidebar_glass, t),
            card_glass: Mix::mix(d.card_glass, l.card_glass, t),
            card_glass_active: Mix::mix(d.card_glass_active, l.card_glass_active, t),
            pod_glass: Mix::mix(d.pod_glass, l.pod_glass, t),
            btn_glass: Mix::mix(d.btn_glass, l.btn_glass, t),
            btn_glass_hover: Mix::mix(d.btn_glass_hover, l.btn_glass_hover, t),
            btn_rim: Mix::mix(d.btn_rim, l.btn_rim, t),
            btn_rim_hover: Mix::mix(d.btn_rim_hover, l.btn_rim_hover, t),
            input_bg: Mix::mix(d.input_bg, l.input_bg, t),
            divider: Mix::mix(d.divider, l.divider, t),
            rim_outer: Mix::mix(d.rim_outer, l.rim_outer, t),
            rim_active: Mix::mix(d.rim_active, l.rim_active, t),
            specular_top: Mix::mix(d.specular_top, l.specular_top, t),
            specular_sheen: Mix::mix(d.specular_sheen, l.specular_sheen, t),
            caustic_bottom: Mix::mix(d.caustic_bottom, l.caustic_bottom, t),
            caustic_hover: Mix::mix(d.caustic_hover, l.caustic_hover, t),
            card_shadow: Mix::mix(d.card_shadow, l.card_shadow, t),
            sidebar_shadow: Mix::mix(d.sidebar_shadow, l.sidebar_shadow, t),
            text: Mix::mix(d.text, l.text, t),
            text_secondary: Mix::mix(d.text_secondary, l.text_secondary, t),
            muted: Mix::mix(d.muted, l.muted, t),
            accent: Mix::mix(d.accent, l.accent, t),
            accent_hover: Mix::mix(d.accent_hover, l.accent_hover, t),
            accent_soft: Mix::mix(d.accent_soft, l.accent_soft, t),
            accent_border: Mix::mix(d.accent_border, l.accent_border, t),
            accent_text: Mix::mix(d.accent_text, l.accent_text, t),
            success_bg: Mix::mix(d.success_bg, l.success_bg, t),
            success_fg: Mix::mix(d.success_fg, l.success_fg, t),
            success_border: Mix::mix(d.success_border, l.success_border, t),
            warn_bg: Mix::mix(d.warn_bg, l.warn_bg, t),
            warn_fg: Mix::mix(d.warn_fg, l.warn_fg, t),
            warn_border: Mix::mix(d.warn_border, l.warn_border, t),
            danger_bg: Mix::mix(d.danger_bg, l.danger_bg, t),
            danger_fg: Mix::mix(d.danger_fg, l.danger_fg, t),
            danger_border: Mix::mix(d.danger_border, l.danger_border, t),
            proxy_bg: Mix::mix(d.proxy_bg, l.proxy_bg, t),
            proxy_fg: Mix::mix(d.proxy_fg, l.proxy_fg, t),
            proxy_border: Mix::mix(d.proxy_border, l.proxy_border, t),
            switch_off: Mix::mix(d.switch_off, l.switch_off, t),
            track_bg: Mix::mix(d.track_bg, l.track_bg, t),
        }
    }

    /// Палитра текущего кадра (с учётом идущего перехода темы).
    fn current(ctx: &egui::Context) -> Self {
        let dark = ctx.style().visuals.dark_mode;
        Self::blend(theme_mix(ctx).unwrap_or(if dark { 0.0 } else { 1.0 }))
    }

    /// Значение для тёмной или светлой темы, смешанное по ходу перехода.
    fn mix<T: Mix>(&self, dark: T, light: T) -> T {
        if self.light <= 0.0 {
            dark
        } else if self.light >= 1.0 {
            light
        } else {
            T::mix(dark, light, self.light)
        }
    }

    fn from_dark(dark: bool) -> Self {
        if dark {
            // Obsidian Sapphire Liquid Glass (iOS 26 / macOS Tahoe Dark)
            Self {
                dark: true,
                light: 0.0,
                canvas_veil: Color32::from_rgba_unmultiplied(8, 12, 22, 196),
                canvas_opaque: Color32::from_rgb(8, 12, 22),
                sidebar_glass: Color32::from_rgba_unmultiplied(16, 22, 38, 152),
                card_glass: Color32::from_rgba_unmultiplied(22, 30, 50, 136),
                card_glass_active: Color32::from_rgba_unmultiplied(24, 36, 64, 154),
                pod_glass: Color32::from_rgba_unmultiplied(11, 16, 28, 132),
                btn_glass: Color32::from_rgba_unmultiplied(255, 255, 255, 19),
                btn_glass_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 34),
                btn_rim: Color32::from_rgba_unmultiplied(255, 255, 255, 38),
                btn_rim_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 72),
                input_bg: Color32::from_rgba_unmultiplied(9, 13, 24, 185),
                divider: Color32::from_rgba_unmultiplied(255, 255, 255, 18),
                rim_outer: Color32::from_rgba_unmultiplied(255, 255, 255, 32),
                rim_active: Color32::from_rgba_unmultiplied(112, 178, 255, 158),
                specular_top: Color32::from_rgba_unmultiplied(255, 255, 255, 96),
                specular_sheen: Color32::from_rgba_unmultiplied(210, 232, 255, 24),
                caustic_bottom: Color32::from_rgba_unmultiplied(96, 185, 255, 38),
                caustic_hover: Color32::from_rgba_unmultiplied(140, 200, 255, 26),
                card_shadow: Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(0, 4, 14, 88),
                },
                sidebar_shadow: Shadow {
                    offset: [0, 10],
                    blur: 28,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(0, 4, 14, 96),
                },
                text: Color32::from_rgb(245, 248, 255),
                text_secondary: Color32::from_rgb(192, 202, 222),
                muted: Color32::from_rgb(132, 144, 168),
                accent: Color32::from_rgba_unmultiplied(58, 126, 255, 228),
                accent_hover: Color32::from_rgba_unmultiplied(82, 146, 255, 244),
                accent_soft: Color32::from_rgba_unmultiplied(68, 138, 255, 44),
                accent_border: Color32::from_rgba_unmultiplied(132, 188, 255, 120),
                accent_text: Color32::WHITE,
                success_bg: Color32::from_rgba_unmultiplied(16, 195, 136, 36),
                success_fg: Color32::from_rgb(68, 228, 168),
                success_border: Color32::from_rgba_unmultiplied(82, 236, 178, 92),
                warn_bg: Color32::from_rgba_unmultiplied(250, 168, 24, 38),
                warn_fg: Color32::from_rgb(255, 204, 68),
                warn_border: Color32::from_rgba_unmultiplied(255, 208, 84, 96),
                danger_bg: Color32::from_rgba_unmultiplied(244, 68, 82, 38),
                danger_fg: Color32::from_rgb(255, 122, 132),
                danger_border: Color32::from_rgba_unmultiplied(255, 128, 138, 96),
                proxy_bg: Color32::from_rgba_unmultiplied(168, 92, 255, 40),
                proxy_fg: Color32::from_rgb(208, 164, 255),
                proxy_border: Color32::from_rgba_unmultiplied(208, 164, 255, 96),
                switch_off: Color32::from_rgba_unmultiplied(255, 255, 255, 32),
                track_bg: Color32::from_rgba_unmultiplied(255, 255, 255, 24),
            }
        } else {
            // Crystal Quartz Liquid Glass (macOS Tahoe / iOS 26 Light)
            Self {
                dark: false,
                light: 1.0,
                canvas_veil: Color32::from_rgba_unmultiplied(232, 238, 250, 214),
                canvas_opaque: Color32::from_rgb(236, 240, 248),
                sidebar_glass: Color32::from_rgba_unmultiplied(255, 255, 255, 118),
                card_glass: Color32::from_rgba_unmultiplied(255, 255, 255, 128),
                card_glass_active: Color32::from_rgba_unmultiplied(252, 254, 255, 160),
                pod_glass: Color32::from_rgba_unmultiplied(226, 234, 250, 120),
                btn_glass: Color32::from_rgba_unmultiplied(255, 255, 255, 160),
                btn_glass_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 238),
                btn_rim: Color32::from_rgba_unmultiplied(40, 66, 116, 62),
                btn_rim_hover: Color32::from_rgba_unmultiplied(44, 96, 212, 96),
                input_bg: Color32::from_rgba_unmultiplied(255, 255, 255, 190),
                divider: Color32::from_rgba_unmultiplied(40, 66, 116, 44),
                rim_outer: Color32::from_rgba_unmultiplied(40, 66, 116, 64),
                rim_active: Color32::from_rgba_unmultiplied(46, 112, 246, 148),
                specular_top: Color32::from_rgba_unmultiplied(255, 255, 255, 190),
                specular_sheen: Color32::from_rgba_unmultiplied(255, 255, 255, 120),
                caustic_bottom: Color32::from_rgba_unmultiplied(92, 152, 255, 26),
                caustic_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 95),
                card_shadow: Shadow {
                    offset: [0, 6],
                    blur: 20,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(18, 36, 76, 12),
                },
                sidebar_shadow: Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(18, 36, 76, 14),
                },
                text: Color32::from_rgb(36, 44, 62),
                text_secondary: Color32::from_rgb(84, 96, 118),
                muted: Color32::from_rgb(122, 134, 156),
                accent: Color32::from_rgba_unmultiplied(42, 106, 244, 232),
                accent_hover: Color32::from_rgba_unmultiplied(28, 92, 232, 246),
                accent_soft: Color32::from_rgba_unmultiplied(42, 106, 244, 28),
                accent_border: Color32::from_rgba_unmultiplied(42, 106, 244, 96),
                accent_text: Color32::WHITE,
                success_bg: Color32::from_rgba_unmultiplied(16, 172, 112, 28),
                success_fg: Color32::from_rgb(12, 128, 78),
                success_border: Color32::from_rgba_unmultiplied(16, 158, 98, 78),
                warn_bg: Color32::from_rgba_unmultiplied(238, 148, 12, 30),
                warn_fg: Color32::from_rgb(168, 92, 6),
                warn_border: Color32::from_rgba_unmultiplied(218, 132, 12, 86),
                danger_bg: Color32::from_rgba_unmultiplied(232, 54, 68, 26),
                danger_fg: Color32::from_rgb(188, 28, 42),
                danger_border: Color32::from_rgba_unmultiplied(220, 52, 66, 82),
                proxy_bg: Color32::from_rgba_unmultiplied(134, 66, 236, 26),
                proxy_fg: Color32::from_rgb(108, 44, 208),
                proxy_border: Color32::from_rgba_unmultiplied(134, 66, 236, 78),
                switch_off: Color32::from_rgba_unmultiplied(36, 58, 102, 78),
                track_bg: Color32::from_rgba_unmultiplied(40, 66, 116, 40),
            }
        }
    }
}

pub struct AntManagerApp {
    hwnd: isize,
    tab: NavTab,
    config: AppConfig,
    autostart_enabled: bool,

    // Accounts state
    accounts: Vec<AccountRecord>,
    active_map: ActiveAccountMap,
    running_apps: RunningAppsStatus,
    accounts_loading: bool,
    busy_account_id: Option<String>,
    confirm_delete_id: Option<String>,
    oauth_in_progress: bool,
    oauth_cancel_flag: Option<Arc<AtomicBool>>,

    // Per-account proxy inline editor
    editing_proxy_account_id: Option<String>,
    editing_proxy_draft: String,
    proxy_check_states: HashMap<String, ProxyCheckState>,

    // Панель «Прокси списком»: вставить/загрузить список и раздать по аккаунтам
    bulk_proxy_open: bool,
    bulk_proxy_text: String,
    bulk_proxy_only_empty: bool,

    // Per-account quota state
    quota_loading_ids: HashMap<String, bool>,
    quota_errors: HashMap<String, String>,
    quota_auto_fetched: bool,
    low_quota_dismissed: Option<String>,

    // Patcher state & watchdog
    patch_scan: Option<PatchScanResult>,
    patch_scanning: bool,
    patch_busy: bool,
    patch_logs: Vec<String>,
    last_patch_watch: Instant,
    patch_watch_notified: bool,

    // Background messaging & status
    tx: Sender<BgEvent>,
    rx: Receiver<BgEvent>,
    toast: Option<ToastMessage>,
    last_status_poll: Instant,

    // Автосмена аккаунта при исчерпании лимита и отслеживание восстановления
    last_auto_quota_refresh: Instant,
    auto_switch_cooldown: HashMap<&'static str, Instant>,
    auto_switch_notified: HashSet<String>,
    auto_switch_history: Vec<AutoSwitchLogEntry>,
    exhausted_tracker: HashSet<(String, String)>,

    // Аватарки аккаунтов: URL -> текстура
    avatars: HashMap<String, AvatarSlot>,

    // Иконка приложения для эмблемы в боковой панели
    brand_icon: Option<egui::TextureHandle>,

    // Трей: команды из иконки/второго экземпляра и флаг реального выхода
    tray_rx: Option<Receiver<crate::tray::TrayCommand>>,
    really_quit: bool,
    /// Сколько первых кадров ещё прятать окно (запуск с `--tray`).
    start_hidden_frames: u8,
    /// Окно было свёрнуто в прошлом кадре (для «Свернуть → в трей»).
    was_minimized: bool,
}

impl AntManagerApp {
    pub fn new(ctx: &egui::Context, hwnd: isize) -> Self {
        let mut config = load_config();
        match std::env::var("ANT_UI_THEME").as_deref() {
            Ok("light") => config.dark_mode = false,
            Ok("dark") => config.dark_mode = true,
            _ => {}
        }
        if std::env::var("ANT_UI_AUTOSWITCH").as_deref() == Ok("1") {
            config.auto_switch_enabled = true;
        }
        let autostart_enabled = is_autostart_enabled();
        let (tx, rx) = mpsc::channel();


        let mut app = Self {
            hwnd,
            tab: match std::env::var("ANT_UI_TAB").as_deref() {
                Ok("patcher") => NavTab::Patcher,
                Ok("settings") => NavTab::Settings,
                _ => NavTab::Accounts,
            },
            config,
            autostart_enabled,
            accounts: Vec::new(),
            active_map: ActiveAccountMap::default(),
            running_apps: RunningAppsStatus::default(),
            accounts_loading: true,
            busy_account_id: None,
            confirm_delete_id: None,
            oauth_in_progress: false,
            oauth_cancel_flag: None,
            editing_proxy_account_id: None,
            editing_proxy_draft: String::new(),
            proxy_check_states: HashMap::new(),
            bulk_proxy_open: false,
            bulk_proxy_text: String::new(),
            bulk_proxy_only_empty: true,
            quota_loading_ids: HashMap::new(),
            quota_errors: HashMap::new(),
            quota_auto_fetched: false,
            low_quota_dismissed: None,
            patch_scan: None,
            patch_scanning: false,
            patch_busy: false,
            patch_logs: Vec::new(),
            last_patch_watch: Instant::now(),
            patch_watch_notified: false,
            tx,
            rx,
            toast: None,
            last_status_poll: Instant::now(),
            last_auto_quota_refresh: Instant::now(),
            auto_switch_cooldown: HashMap::new(),
            auto_switch_notified: HashSet::new(),
            auto_switch_history: load_auto_switch_history(),
            exhausted_tracker: HashSet::new(),
            avatars: HashMap::new(),
            brand_icon: load_brand_icon(ctx),
            tray_rx: None,
            really_quit: false,
            start_hidden_frames: if std::env::args().any(|a| a == "--tray") {
                3
            } else {
                0
            },
            was_minimized: false,
        };
        // Обновляем запись автозапуска: путь к exe мог смениться, а старые
        // записи были без `--tray`.
        if app.autostart_enabled {
            let _ = set_autostart_enabled(true);
        }

        app.apply_egui_visuals(ctx, &ThemePalette::from_dark(app.config.dark_mode));
        app.sync_system_theme(ctx);
        if let Ok(text) = std::env::var("ANT_UI_TOAST") {
            app.show_toast(text, false);
        }
        app.spawn_load_accounts(ctx);
        if app.config.patch_watch_enabled {
            app.spawn_scan_patcher(ctx);
        }
        app
    }

    pub(super) fn lang(&self) -> Lang {
        Lang::from_config(&self.config.language)
    }

    /// Подключить приёмник команд от трея (вызывается из main после создания окна).
    pub fn attach_tray(&mut self, rx: Receiver<crate::tray::TrayCommand>) {
        self.tray_rx = Some(rx);
    }

    /// Команды из трея и сворачивание окна в трей вместо выхода.
    ///
    /// Показ окна делает сам трей-модуль через Win32 (мгновенно). Через канал
    /// сюда приходит только «Выход».
    fn handle_tray(&mut self, ctx: &egui::Context) {
        use crate::tray::TrayCommand;

        let commands: Vec<TrayCommand> = match &self.tray_rx {
            Some(rx) => rx.try_iter().collect(),
            None => Vec::new(),
        };
        for cmd in commands {
            match cmd {
                TrayCommand::Quit => {
                    self.really_quit = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                TrayCommand::Switch { account_id, target } => {
                    let lang = self.lang();
                    if self.busy_account_id.is_some() {
                        self.show_toast(
                            tr(
                                lang,
                                "Подождите: предыдущая операция ещё идёт",
                                "Please wait: previous operation still in progress",
                            ),
                            true,
                        );
                    } else if let Some(acc) =
                        self.accounts.iter().find(|a| a.id == account_id).cloned()
                    {
                        let msg = match lang {
                            Lang::Ru => format!("Переключаю {} на {}…", target.label(), acc.email),
                            Lang::En => format!("Switching {} to {}…", target.label(), acc.email),
                        };
                        self.show_toast(msg, false);
                        self.spawn_switch_account(ctx, acc, target);
                    }
                }
                TrayCommand::RefreshQuotas => {
                    let lang = self.lang();
                    self.show_toast(tr(lang, "Обновляю квоты…", "Refreshing quotas…"), false);
                    self.spawn_fetch_all_quotas(ctx);
                }
                TrayCommand::ToggleAutoSwitch => {
                    let on = !self.config.auto_switch_enabled;
                    self.set_auto_switch(ctx, on);
                }
                TrayCommand::ToggleAutostart => {
                    let want = !self.autostart_enabled;
                    let lang = self.lang();
                    match set_autostart_enabled(want) {
                        Ok(_) => {
                            self.autostart_enabled = want;
                            self.show_toast(
                                if want {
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
            }
        }

        // Первые кадры при запуске с `--tray` (автозапуск): eframe показывает
        // окно после первой отрисовки, поэтому прячем его несколько кадров.
        if self.start_hidden_frames > 0 {
            self.start_hidden_frames -= 1;
            crate::tray::hide_window(self.hwnd);
        }

        // Состояние для меню и подсказки трея (поток трея не трогается, если
        // ничего не изменилось).
        let now = chrono::Utc::now();
        crate::tray::update(crate::tray::TraySnapshot {
            accounts: self
                .accounts
                .iter()
                .map(|a| {
                    let fam = a.quota.as_ref().map(|q| family_remaining(q, now));
                    crate::tray::TrayAccount {
                        id: a.id.clone(),
                        name: a.name.clone().unwrap_or_default(),
                        email: a.email.clone(),
                        gemini_pct: fam.as_ref().and_then(|m| m.get(&ModelFamily::Gemini).copied()),
                        claude_pct: fam
                            .as_ref()
                            .and_then(|m| m.get(&ModelFamily::ClaudeGpt).copied()),
                    }
                })
                .collect(),
            active: [
                self.active_map.app_account_id.clone(),
                self.active_map.ide_account_id.clone(),
                self.active_map.agy_account_id.clone(),
            ],
            autostart: self.autostart_enabled,
            auto_switch: self.config.auto_switch_enabled,
            busy: self.busy_account_id.is_some(),
            dark_mode: self.config.dark_mode,
            lang: self.lang(),
        });

        // Крестик окна прячет его в трей, а не закрывает приложение (пока не
        // выбран «Выход» из меню трея). Прячем напрямую через Win32, чтобы winit
        // продолжал будить update() — тогда автосмена работает и в трее.
        if self.tray_rx.is_some()
            && !self.really_quit
            && ctx.input(|i| i.viewport().close_requested())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            crate::tray::hide_window(self.hwnd);
        }

        // Кнопка «Свернуть» тоже убирает окно в трей. Реагируем только на сам
        // момент сворачивания: иначе при восстановлении из трея устаревший
        // флаг «свёрнуто» мог бы спрятать окно снова.
        let minimized = ctx.input(|i| i.viewport().minimized).unwrap_or(false);
        if self.tray_rx.is_some() && minimized && !self.was_minimized {
            crate::tray::hide_window(self.hwnd);
        }
        self.was_minimized = minimized;
    }

    /// Прозрачное окно с размытием рабочего стола Windows (Acrylic). С
    /// шейдерным стеклом не используется: под стеклом всегда свой цветной фон,
    /// иначе преломлять было бы нечего (в светлой теме Acrylic почти белый).
    fn acrylic_backdrop(&self) -> bool {
        self.config.glass_backdrop && !crate::lens::available()
    }

    /// Кнопки окна из своего заголовка. Закрыть и свернуть — как у системных
    /// кнопок: окно уходит в трей (см. обработку close/minimize в update).
    fn window_action(&mut self, ctx: &egui::Context, action: WindowAction) {
        match action {
            WindowAction::Close => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            WindowAction::Minimize => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
            WindowAction::Maximize => {
                let max = ctx.input(|i| i.viewport().maximized).unwrap_or(false);
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
            }
        }
    }

    /// Окно без системной рамки: тянуть за пустой верх, двойной клик —
    /// развернуть, края и углы — менять размер.
    fn handle_window_chrome(&self, ctx: &egui::Context) {
        use egui::{CursorIcon, ResizeDirection as R};
        let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
            return;
        };
        let screen = ctx.screen_rect();
        let maximized = ctx.input(|i| i.viewport().maximized).unwrap_or(false);
        let pressed = ctx.input(|i| i.pointer.primary_pressed());

        if !maximized {
            const EDGE: f32 = 6.0;
            const CORNER: f32 = 14.0;
            let l = pos.x - screen.left() < EDGE;
            let r = screen.right() - pos.x < EDGE;
            let t = pos.y - screen.top() < EDGE;
            let b = screen.bottom() - pos.y < EDGE;
            let lc = pos.x - screen.left() < CORNER;
            let rc = screen.right() - pos.x < CORNER;
            let tc = pos.y - screen.top() < CORNER;
            let bc = screen.bottom() - pos.y < CORNER;
            let dir = if (t && lc) || (l && tc) {
                Some((R::NorthWest, CursorIcon::ResizeNorthWest))
            } else if (t && rc) || (r && tc) {
                Some((R::NorthEast, CursorIcon::ResizeNorthEast))
            } else if (b && lc) || (l && bc) {
                Some((R::SouthWest, CursorIcon::ResizeSouthWest))
            } else if (b && rc) || (r && bc) {
                Some((R::SouthEast, CursorIcon::ResizeSouthEast))
            } else if t {
                Some((R::North, CursorIcon::ResizeNorth))
            } else if b {
                Some((R::South, CursorIcon::ResizeSouth))
            } else if l {
                Some((R::West, CursorIcon::ResizeWest))
            } else if r {
                Some((R::East, CursorIcon::ResizeEast))
            } else {
                None
            };
            if let Some((dir, icon)) = dir {
                ctx.set_cursor_icon(icon);
                if pressed {
                    ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
                }
                return;
            }
        }

        // Полоса заголовка: верх окна, где нет кнопок и других элементов.
        // Кто под курсором, egui решает в начале кадра — поэтому
        // is_using_pointer() здесь уже знает, попал ли клик в элемент.
        let in_bar = pos.y < screen.top() + TITLEBAR_HEIGHT;
        if in_bar && !ctx.is_using_pointer() {
            if ctx.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary)) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
            } else if pressed {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
        }
    }

    fn sync_native_window_glass(&self) {
        #[cfg(windows)]
        crate::win_dwm::apply_window_glass(
            self.hwnd,
            self.config.dark_mode,
            self.acrylic_backdrop(),
        );
    }

    fn apply_egui_visuals(&self, ctx: &egui::Context, pal: &ThemePalette) {
        let mut style = (*ctx.style()).clone();
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(13.0, 6.5);
        style.spacing.window_margin = Margin::same(16);

        let mut visuals = if pal.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };

        visuals.panel_fill = Color32::TRANSPARENT;
        visuals.window_fill = pal.mix(Color32::from_rgba_unmultiplied(18, 25, 42, 236), Color32::from_rgba_unmultiplied(250, 252, 255, 242));
        visuals.window_stroke = Stroke::new(1.0_f32, pal.rim_outer);
        visuals.window_corner_radius = CornerRadius::same(14);
        visuals.window_shadow = pal.card_shadow;
        visuals.popup_shadow = pal.card_shadow;
        visuals.extreme_bg_color = pal.input_bg;
        visuals.faint_bg_color = pal.pod_glass;

        visuals.widgets.noninteractive.bg_fill = pal.card_glass;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal.rim_outer);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, pal.text_secondary);
        visuals.widgets.noninteractive.corner_radius = CornerRadius::same(12);

        visuals.widgets.inactive.bg_fill = pal.btn_glass;
        visuals.widgets.inactive.weak_bg_fill = pal.btn_glass;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal.btn_rim);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal.text);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(14);

        visuals.widgets.hovered.bg_fill = pal.btn_glass_hover;
        visuals.widgets.hovered.weak_bg_fill = pal.btn_glass_hover;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal.btn_rim_hover);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, pal.text);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(14);
        visuals.widgets.hovered.expansion = 0.0;

        visuals.widgets.active.bg_fill = pal.accent;
        visuals.widgets.active.weak_bg_fill = pal.accent;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, pal.accent_border);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, pal.accent_text);
        visuals.widgets.active.corner_radius = CornerRadius::same(14);
        visuals.widgets.active.expansion = 0.0;

        visuals.selection.bg_fill = pal.accent_soft;
        visuals.selection.stroke = Stroke::new(1.0_f32, pal.accent_border);

        style.visuals = visuals;
        ctx.set_style(style);
    }

    /// Тема заголовка окна Windows.
    fn sync_system_theme(&self, ctx: &egui::Context) {
        let sys_theme = if self.config.dark_mode {
            egui::SystemTheme::Dark
        } else {
            egui::SystemTheme::Light
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(sys_theme));
    }

    fn set_dark_mode(&mut self, ctx: &egui::Context, dark: bool) {
        if self.config.dark_mode != dark {
            self.config.dark_mode = dark;
            let _ = save_config(&self.config);
            // Палитру и стиль egui плавно переводит update() вслед за слайдером.
            self.sync_system_theme(ctx);
            self.sync_native_window_glass();
            ctx.request_repaint();
        }
    }

    /// Включить/выключить автосмену (тумблер в «Настройках» и пункт трея).
    fn set_auto_switch(&mut self, ctx: &egui::Context, on: bool) {
        self.config.auto_switch_enabled = on;
        let _ = save_config(&self.config);
        let lang = self.lang();
        if on {
            // Сразу обновить квоты, чтобы решение было по свежим данным
            self.last_auto_quota_refresh = Instant::now();
            self.spawn_fetch_all_quotas(ctx);
            self.show_toast(
                tr(lang, "Автосмена аккаунта включена", "Auto-switch enabled"),
                false,
            );
        } else {
            self.show_toast(
                tr(lang, "Автосмена аккаунта отключена", "Auto-switch disabled"),
                false,
            );
        }
    }

    fn show_toast(&mut self, text: impl Into<String>, is_error: bool) {
        let text = text.into();
        // Если окно спрятано в трей, дублируем уведомлением Windows.
        crate::tray::notify(&text, is_error);
        self.toast = Some(ToastMessage {
            text,
            is_error,
            created_at: Instant::now(),
        });
    }

    fn spawn_load_accounts(&mut self, ctx: &egui::Context) {
        self.accounts_loading = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let accounts = list_accounts();
            let active = match &accounts {
                Ok(list) => detect_active_accounts(list),
                Err(_) => ActiveAccountMap::default(),
            };
            let running = detect_running_apps();
            let _ = tx.send(BgEvent::AccountsLoaded {
                accounts,
                active,
                running,
            });
            wake_ui(&ctx);
        });
    }

    /// Запускает загрузку аватарок, которых ещё нет в памяти.
    fn ensure_avatars(&mut self, ctx: &egui::Context) {
        let fallback_proxy = self
            .running_apps
            .classic_proxy
            .clone()
            .or_else(|| self.running_apps.ide_proxy.clone());
        for acc in &self.accounts {
            let Some(url) = acc
                .avatar_url
                .as_deref()
                .map(str::trim)
                .filter(|u| u.starts_with("http"))
            else {
                continue;
            };
            if self.avatars.contains_key(url) {
                continue;
            }
            self.avatars.insert(url.to_string(), AvatarSlot::Loading);

            let url = url.to_string();
            let mut proxies: Vec<Option<String>> = vec![None];
            if let Some(p) = acc.active_proxy_url() {
                proxies.push(Some(p.to_string()));
            }
            if let Some(p) = &fallback_proxy {
                proxies.push(Some(p.clone()));
            }
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let result = load_avatar_image(&url, &proxies);
                let _ = tx.send(BgEvent::AvatarLoaded { url, result });
                ctx.request_repaint();
            });
        }
    }

    /// Завершить клиент (крестик в «Процессах»), затем обновить статус.
    fn spawn_stop_client(&mut self, ctx: &egui::Context, target: ClientTarget, name: &str) {
        let accounts = self.accounts.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let lang = self.lang();
        let name = name.to_owned();
        std::thread::spawn(move || {
            let result = crate::runtime::stop_client(target);
            let (text, is_error) = match result {
                Ok(()) => (
                    match lang {
                        Lang::Ru => format!("{name} завершён"),
                        Lang::En => format!("{name} stopped"),
                    },
                    false,
                ),
                Err(e) => (e, true),
            };
            let _ = tx.send(BgEvent::OperationToast {
                text,
                is_error,
                reload_accounts: false,
            });
            let active = detect_active_accounts(&accounts);
            let running = detect_running_apps();
            let _ = tx.send(BgEvent::StatusSnapshot { active, running });
            ctx.request_repaint();
        });
    }

    fn spawn_poll_status(&mut self, ctx: &egui::Context) {
        let accounts = self.accounts.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let active = detect_active_accounts(&accounts);
            let running = detect_running_apps();
            let _ = tx.send(BgEvent::StatusSnapshot { active, running });
            wake_ui(&ctx);
        });
    }

    fn spawn_google_login(&mut self, ctx: &egui::Context) {
        if self.oauth_in_progress {
            return;
        }
        let flag = Arc::new(AtomicBool::new(false));
        self.oauth_in_progress = true;
        self.oauth_cancel_flag = Some(flag.clone());
        let lang = self.lang();
        self.show_toast(
            tr(
                lang,
                "Открыт браузер для входа в Google...",
                "Opened browser for Google sign-in...",
            ),
            false,
        );

        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = start_google_oauth_login(flag).and_then(|res| {
                upsert_google_account(
                    &res.user.email,
                    res.user.name.as_deref(),
                    res.user.picture.as_deref(),
                    &res.token,
                )
            });
            let _ = tx.send(BgEvent::OAuthFinished { result });
            ctx.request_repaint();
        });
    }

    fn cancel_google_login(&mut self) {
        if let Some(flag) = &self.oauth_cancel_flag {
            flag.store(true, Ordering::Relaxed);
        }
        self.oauth_in_progress = false;
        self.oauth_cancel_flag = None;
        let lang = self.lang();
        self.show_toast(
            tr(lang, "Ожидание входа отменено.", "Sign-in cancelled."),
            false,
        );
    }

    fn spawn_import_system(&mut self, ctx: &egui::Context) {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let lang = self.lang();
        std::thread::spawn(move || {
            let ev = match import_current_system_account() {
                Ok(acc) => BgEvent::OperationToast {
                    text: match lang {
                        Lang::Ru => format!("Импортирован текущий аккаунт: {}", acc.email),
                        Lang::En => format!("Imported system account: {}", acc.email),
                    },
                    is_error: false,
                    reload_accounts: true,
                },
                Err(err) => BgEvent::OperationToast {
                    text: err,
                    is_error: true,
                    reload_accounts: false,
                },
            };
            let _ = tx.send(ev);
            ctx.request_repaint();
        });
    }

    fn spawn_switch_account(
        &mut self,
        ctx: &egui::Context,
        account: AccountRecord,
        target: ClientTarget,
    ) {
        let relaunch = target != ClientTarget::Agy;
        self.spawn_switch_account_ex(ctx, account, target, relaunch);
    }

    fn spawn_switch_account_ex(
        &mut self,
        ctx: &egui::Context,
        account: AccountRecord,
        target: ClientTarget,
        relaunch: bool,
    ) {
        self.busy_account_id = Some(account.id.clone());
        let config = self.config.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let ev = match switch_account(account, target, &config, relaunch) {
                Ok(msg) => BgEvent::OperationToast {
                    text: msg,
                    is_error: false,
                    reload_accounts: true,
                },
                Err(err) => BgEvent::OperationToast {
                    text: err,
                    is_error: true,
                    reload_accounts: true,
                },
            };
            let _ = tx.send(ev);
            wake_ui(&ctx);
        });
    }

    fn spawn_refresh_account(&mut self, ctx: &egui::Context, account: AccountRecord) {
        self.busy_account_id = Some(account.id.clone());
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let ev = match refresh_single_account(account) {
                Ok(acc) => BgEvent::OperationToast {
                    text: format!("Токен обновлён: {}", acc.email),
                    is_error: false,
                    reload_accounts: true,
                },
                Err(err) => BgEvent::OperationToast {
                    text: err,
                    is_error: true,
                    reload_accounts: false,
                },
            };
            let _ = tx.send(ev);
            wake_ui(&ctx);
        });
    }

    fn spawn_check_proxy(&mut self, ctx: &egui::Context, account_id: String, raw_proxy: String) {
        self.proxy_check_states
            .insert(account_id.clone(), ProxyCheckState::Checking);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = test_proxy_connectivity(&raw_proxy);
            let _ = tx.send(BgEvent::ProxyChecked { account_id, result });
            wake_ui(&ctx);
        });
    }

    pub(super) fn spawn_check_all_proxies(&mut self, ctx: &egui::Context) {
        let work: Vec<(String, String)> = self
            .accounts
            .iter()
            .filter_map(|a| {
                a.active_proxy_url()
                    .map(|url| (a.id.clone(), url.to_string()))
            })
            .collect();
        for (id, url) in work {
            self.spawn_check_proxy(ctx, id, url);
        }
    }

    fn spawn_fetch_quota_for_account(&mut self, ctx: &egui::Context, mut account: AccountRecord) {
        let id = account.id.clone();
        self.quota_loading_ids.insert(id.clone(), true);
        self.quota_errors.remove(&id);
        let fallback_proxy = self
            .running_apps
            .classic_proxy
            .clone()
            .or_else(|| self.running_apps.ide_proxy.clone());
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = fetch_account_quota(&mut account, fallback_proxy.as_deref());
            let _ = tx.send(BgEvent::QuotaUpdated {
                account_id: id,
                result,
            });
            wake_ui(&ctx);
        });
    }

    fn auto_switch_watch(&self) -> Vec<ModelFamily> {
        match self.config.auto_switch_watch.as_str() {
            "gemini" => vec![ModelFamily::Gemini],
            "claude" => vec![ModelFamily::ClaudeGpt],
            _ => Vec::new(),
        }
    }

    /// Пока автосмена включена, раз в 3 минуты обновляет квоты всех аккаунтов.
    fn tick_auto_quota_refresh(&mut self, ctx: &egui::Context) {
        if !self.config.auto_switch_enabled || self.accounts.is_empty() {
            return;
        }
        if self.last_auto_quota_refresh.elapsed() < AUTO_QUOTA_REFRESH {
            return;
        }
        self.last_auto_quota_refresh = Instant::now();
        let list: Vec<AccountRecord> = self
            .accounts
            .iter()
            .filter(|a| !self.quota_loading_ids.contains_key(&a.id))
            .cloned()
            .collect();
        for acc in list {
            self.spawn_fetch_quota_for_account(ctx, acc);
        }
    }

    /// Если у активного аккаунта клиента кончился лимит отслеживаемых
    /// моделей — переключает этот клиент на аккаунт с наибольшим запасом.
    fn check_auto_switch(&mut self, ctx: &egui::Context) {
        if !self.config.auto_switch_enabled
            || self.busy_account_id.is_some()
            || self.accounts_loading
            || std::env::var_os("ANT_UI_NO_AUTOSWITCH").is_some()
        {
            return;
        }
        let now = chrono::Utc::now();
        let watch = self.auto_switch_watch();
        let targets = [
            (
                ClientTarget::Classic,
                self.active_map.app_account_id.clone(),
                self.running_apps.classic_running,
            ),
            (
                ClientTarget::Ide,
                self.active_map.ide_account_id.clone(),
                self.running_apps.ide_running,
            ),
            (
                ClientTarget::Agy,
                self.active_map.agy_account_id.clone(),
                self.running_apps.agy_running,
            ),
        ];

        for (target, active_id, running) in targets {
            // Переключаем только реально запущенные сейчас клиенты, чтобы не
            // перезаписывать общий Windows Credential Manager вхолостую.
            if !running {
                continue;
            }
            let Some(active_id) = active_id else {
                continue;
            };
            let cooldown_key = match target {
                ClientTarget::Classic | ClientTarget::Ide => "desktop",
                ClientTarget::Agy => "agy",
            };
            if self
                .auto_switch_cooldown
                .get(cooldown_key)
                .is_some_and(|t| t.elapsed() < AUTO_SWITCH_COOLDOWN)
            {
                continue;
            }
            // Неотмеченный аккаунт выбран вручную — не трогаем его
            if self.config.auto_switch_excluded.contains(&active_id) {
                continue;
            }
            let Some(active) = self.accounts.iter().find(|a| a.id == active_id) else {
                continue;
            };
            let Some(quota) = &active.quota else {
                continue;
            };
            // Не принимаем решений по устаревшим данным
            let fresh = quota
                .updated_at
                .is_some_and(|t| now.timestamp() - t <= AUTO_QUOTA_MAX_AGE_SECS);
            if !fresh {
                continue;
            }

            let threshold = self.config.auto_switch_threshold_pct.min(50);
            let min_cand = min_candidate_pct(threshold);
            let key = format!("{}:{}", target.label(), active.id);
            let exhausted = exhausted_families(quota, &watch, threshold, now);
            if exhausted.is_empty() {
                self.auto_switch_notified.remove(&key);
                continue;
            }

            let from_email = active.email.clone();
            let families = exhausted
                .iter()
                .map(|f| f.label_for(self.lang()))
                .collect::<Vec<_>>()
                .join(", ");
            let best = self
                .accounts
                .iter()
                .filter(|a| a.id != active_id)
                .filter(|a| !self.config.auto_switch_excluded.contains(&a.id))
                .filter_map(|a| {
                    let cq = a.quota.as_ref()?;
                    let cq_fresh = cq
                        .updated_at
                        .is_some_and(|t| now.timestamp() - t <= AUTO_QUOTA_MAX_AGE_SECS);
                    if !cq_fresh {
                        return None;
                    }
                    let score = candidate_score(cq, &exhausted, &watch, threshold, now)?;
                    Some((score, a))
                })
                .max_by_key(|(score, _)| *score)
                .map(|(_, a)| a.clone());

            match best {
                Some(candidate) => {
                    self.auto_switch_cooldown
                        .insert(cooldown_key, Instant::now());
                    self.auto_switch_notified.remove(&key);
                    self.auto_switch_history.insert(
                        0,
                        AutoSwitchLogEntry {
                            time: chrono::Local::now().format("%d.%m %H:%M").to_string(),
                            client: target.label().to_string(),
                            from_email: from_email.clone(),
                            to_email: candidate.email.clone(),
                            families: families.clone(),
                        },
                    );
                    self.auto_switch_history.truncate(MAX_AUTO_SWITCH_HISTORY);
                    save_auto_switch_history(&self.auto_switch_history);
                    let lang = self.lang();
                    self.show_toast(
                        match lang {
                            Lang::Ru => format!(
                                "Лимит {families} у {from_email} ≤ {threshold}% — переключаю {} на {}",
                                target.label(),
                                candidate.email
                            ),
                            Lang::En => format!(
                                "{families} quota on {from_email} ≤ {threshold}% — switching {} to {}",
                                target.label(),
                                candidate.email
                            ),
                        },
                        false,
                    );
                    let relaunch = target != ClientTarget::Agy;
                    self.spawn_switch_account_ex(ctx, candidate, target, relaunch);
                    return; // по одному переключению за раз
                }
                None => {
                    if self.auto_switch_notified.insert(key) {
                        let lang = self.lang();
                        let msg = if watch.is_empty() {
                            match lang {
                                Lang::Ru => format!(
                                    "Лимит {families} у {from_email} ≤ {threshold}%, но у других \
                                     аккаунтов тоже есть просевшие модели (от {min_cand}% \
                                     на всех нет) — если нужно следить только за одной моделью, \
                                     выберите Gemini или Claude в Настройках"
                                ),
                                Lang::En => format!(
                                    "{families} quota on {from_email} ≤ {threshold}%, but other \
                                     accounts also have depleted models (none has ≥ {min_cand}% \
                                     across all models) — select Gemini or Claude in Settings to \
                                     watch a single family"
                                ),
                            }
                        } else {
                            match lang {
                                Lang::Ru => format!(
                                    "Лимит {families} у {from_email} ≤ {threshold}%, но среди отмеченных \
                                     для автосмены нет аккаунта с запасом от {min_cand}% — \
                                     {} не переключён",
                                    target.label()
                                ),
                                Lang::En => format!(
                                    "{families} quota on {from_email} ≤ {threshold}%, but no \
                                     eligible account has ≥ {min_cand}% remaining — {} unchanged",
                                    target.label()
                                ),
                            }
                        };
                        self.show_toast(msg, true);
                    }
                }
            }
        }
    }

    fn tick_patch_watch(&mut self, ctx: &egui::Context) {
        if !self.config.patch_watch_enabled || self.patch_scanning || self.patch_busy {
            return;
        }
        if self.last_patch_watch.elapsed() >= PATCH_WATCH_INTERVAL {
            self.last_patch_watch = Instant::now();
            self.spawn_scan_patcher(ctx);
        }
    }

    fn spawn_fetch_all_quotas(&mut self, ctx: &egui::Context) {
        self.low_quota_dismissed = None;
        let list = self.accounts.clone();
        for acc in list {
            self.spawn_fetch_quota_for_account(ctx, acc);
        }
    }

    fn spawn_scan_patcher(&mut self, ctx: &egui::Context) {
        self.patch_scanning = true;
        let overrides = self.config.patcher_overrides.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let scan = scan_targets(&overrides);
            let _ = tx.send(BgEvent::PatchScanFinished(scan));
            wake_ui(&ctx);
        });
    }

    fn spawn_patch_one(
        &mut self,
        ctx: &egui::Context,
        target_id: PatchTargetId,
        path: String,
        extra: Option<String>,
    ) {
        self.patch_busy = true;
        let overrides = self.config.patcher_overrides.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = patch_target(target_id, &path, extra.as_deref());
            let scan = scan_targets(&overrides);
            let _ = tx.send(BgEvent::PatchActionFinished {
                results: vec![res],
                scan,
            });
            ctx.request_repaint();
        });
    }

    fn spawn_patch_all(&mut self, ctx: &egui::Context) {
        let Some(scan) = &self.patch_scan else {
            return;
        };
        let work: Vec<(PatchTargetId, String, Option<String>)> = scan
            .targets
            .iter()
            .filter(|t| t.status == PatchStatus::Unpatched && !t.path.is_empty())
            .map(|t| (t.id, t.path.clone(), t.extra_binary_path.clone()))
            .collect();
        if work.is_empty() {
            let lang = self.lang();
            self.show_toast(
                tr(
                    lang,
                    "Нет непатченных целей для обработки.",
                    "No unpatched targets to process.",
                ),
                false,
            );
            return;
        }
        self.patch_busy = true;
        let overrides = self.config.patcher_overrides.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let results = work
                .into_iter()
                .map(|(id, p, extra)| patch_target(id, &p, extra.as_deref()))
                .collect();
            let scan = scan_targets(&overrides);
            let _ = tx.send(BgEvent::PatchActionFinished { results, scan });
            ctx.request_repaint();
        });
    }

    fn spawn_restore_one(
        &mut self,
        ctx: &egui::Context,
        target_id: PatchTargetId,
        path: String,
        extra: Option<String>,
    ) {
        self.patch_busy = true;
        let overrides = self.config.patcher_overrides.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = restore_target(target_id, &path, extra.as_deref());
            let scan = scan_targets(&overrides);
            let _ = tx.send(BgEvent::PatchActionFinished {
                results: vec![res],
                scan,
            });
            ctx.request_repaint();
        });
    }

    fn process_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                BgEvent::AccountsLoaded {
                    accounts,
                    active,
                    running,
                } => {
                    self.accounts_loading = false;
                    self.busy_account_id = None;
                    self.active_map = active;
                    self.running_apps = running;
                    match accounts {
                        Ok(list) => {
                            self.accounts = list;
                            if !self.quota_auto_fetched && !self.accounts.is_empty() {
                                self.quota_auto_fetched = true;
                                self.spawn_fetch_all_quotas(ctx);
                            }
                        }
                        Err(err) => self.show_toast(err, true),
                    }
                }
                BgEvent::StatusSnapshot { active, running } => {
                    self.active_map = active;
                    self.running_apps = running;
                }
                BgEvent::OperationToast {
                    text,
                    is_error,
                    reload_accounts,
                } => {
                    self.busy_account_id = None;
                    self.show_toast(text, is_error);
                    if reload_accounts {
                        self.spawn_load_accounts(ctx);
                    }
                }
                BgEvent::OAuthFinished { result } => {
                    self.oauth_in_progress = false;
                    self.oauth_cancel_flag = None;
                    match result {
                        Ok(acc) => {
                            let lang = self.lang();
                            self.show_toast(
                                match lang {
                                    Lang::Ru => format!("Аккаунт {} добавлен", acc.email),
                                    Lang::En => format!("Account {} added", acc.email),
                                },
                                false,
                            );
                            self.spawn_load_accounts(ctx);
                        }
                        Err(err) => self.show_toast(err, true),
                    }
                }
                BgEvent::ProxyChecked { account_id, result } => match result {
                    Ok(res) => {
                        self.proxy_check_states
                            .insert(account_id, ProxyCheckState::Ok(res));
                    }
                    Err(err) => {
                        self.proxy_check_states
                            .insert(account_id, ProxyCheckState::Err(err));
                    }
                },
                BgEvent::QuotaUpdated { account_id, result } => {
                    self.quota_loading_ids.remove(&account_id);
                    match result {
                        Ok(quota) => {
                            self.quota_errors.remove(&account_id);
                            let mut recovered_notices = Vec::new();
                            let email = self
                                .accounts
                                .iter()
                                .find(|a| a.id == account_id)
                                .map(|a| a.email.clone())
                                .unwrap_or_else(|| account_id.clone());
                            for grp in build_usage_groups(&quota) {
                                let min_pct = [grp.weekly.as_ref(), grp.five_hour.as_ref()]
                                    .into_iter()
                                    .flatten()
                                    .map(|w| w.percentage)
                                    .min();
                                if let Some(pct) = min_pct {
                                    let key = (account_id.clone(), grp.title.clone());
                                    if pct <= 1 {
                                        self.exhausted_tracker.insert(key);
                                    } else if pct >= 95 && self.exhausted_tracker.remove(&key) {
                                        let lang = self.lang();
                                        let g_title = match (lang, grp.title.as_str()) {
                                            (Lang::En, "Gemini модели") => "Gemini Models",
                                            (Lang::En, "Claude и GPT") => "Claude & GPT",
                                            _ => grp.title.as_str(),
                                        };
                                        recovered_notices.push(match lang {
                                            Lang::Ru => format!(
                                                "Квота «{g_title}» у {email} восстановилась ({pct}%)"
                                            ),
                                            Lang::En => format!(
                                                "Quota «{g_title}» on {email} recovered ({pct}%)"
                                            ),
                                        });
                                    }
                                }
                            }
                            if let Some(acc) =
                                self.accounts.iter_mut().find(|a| a.id == account_id)
                            {
                                acc.quota = Some(quota);
                            }
                            if let Some(msg) = recovered_notices.into_iter().next() {
                                self.show_toast(msg, false);
                            }
                        }
                        Err(err) => {
                            self.quota_errors.insert(account_id, err);
                        }
                    }
                }
                BgEvent::PatchScanFinished(scan) => {
                    self.patch_scanning = false;
                    self.last_patch_watch = Instant::now();
                    let unpatched = scan
                        .targets
                        .iter()
                        .filter(|t| t.status == PatchStatus::Unpatched)
                        .count();
                    self.patch_scan = Some(scan);
                    if unpatched > 0 {
                        if self.config.patch_auto_repatch
                            && !self.running_apps.classic_running
                            && !self.running_apps.ide_running
                            && !self.patch_busy
                        {
                            self.spawn_patch_all(ctx);
                        } else if !self.patch_watch_notified {
                            self.patch_watch_notified = true;
                            let lang = self.lang();
                            self.show_toast(
                                tr(
                                    lang,
                                    "Найден непатченный компонент Antigravity — откройте вкладку «Патчер»",
                                    "Unpatched Antigravity component detected — open Patcher tab",
                                ),
                                true,
                            );
                        }
                    } else {
                        self.patch_watch_notified = false;
                    }
                }
                BgEvent::PatchActionFinished { results, scan } => {
                    self.patch_busy = false;
                    self.patch_scan = Some(scan);
                    let mut ok_count = 0usize;
                    let mut err_count = 0usize;
                    for r in results {
                        if r.success {
                            ok_count += 1;
                        } else {
                            err_count += 1;
                        }
                        self.patch_logs
                            .push(format!("[{}] {}", r.target_id.title(), r.message));
                        for d in r.details {
                            self.patch_logs.push(format!("   • {d}"));
                        }
                    }
                    let lang = self.lang();
                    if err_count == 0 {
                        self.show_toast(
                            match lang {
                                Lang::Ru => format!("Операция выполнена ({ok_count})"),
                                Lang::En => format!("Operation completed ({ok_count})"),
                            },
                            false,
                        );
                    } else {
                        self.show_toast(
                            match lang {
                                Lang::Ru => format!(
                                    "Завершено с ошибками: {err_count}, успешно: {ok_count}"
                                ),
                                Lang::En => format!(
                                    "Finished with errors: {err_count}, succeeded: {ok_count}"
                                ),
                            },
                            true,
                        );
                    }
                }
                BgEvent::AvatarLoaded { url, result } => {
                    let slot = match result {
                        Ok(img) => AvatarSlot::Ready(ctx.load_texture(
                            format!("avatar:{url}"),
                            img,
                            smooth_texture_options(),
                        )),
                        Err(_) => AvatarSlot::Failed,
                    };
                    self.avatars.insert(url, slot);
                }
            }
        }
        self.ensure_avatars(ctx);
    }
}

impl eframe::App for AntManagerApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if self.acrylic_backdrop() {
            [0.0, 0.0, 0.0, 0.0]
        } else if self.config.dark_mode {
            [0.031, 0.047, 0.086, 1.0]
        } else {
            [0.910, 0.937, 0.980, 1.0]
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Ok(p) = std::env::var("ANT_DEBUG_TICK") {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
                let _ = writeln!(f, "{}", chrono::Utc::now().timestamp_millis());
            }
        }
        self.handle_tray(ctx);
        self.handle_window_chrome(ctx);
        self.process_events(ctx);
        self.tick_auto_quota_refresh(ctx);
        self.check_auto_switch(ctx);
        self.tick_patch_watch(ctx);

        if self.last_status_poll.elapsed() >= Duration::from_secs(4) {
            self.last_status_poll = Instant::now();
            self.spawn_poll_status(ctx);
        }
        ctx.request_repaint_after(Duration::from_secs(4));

        // Плавная анимация фоновых волн только пока окно открыто на экране
        // и анимация не выключена в настройках (в трее или свёрнутым — 0 % нагрузки на GPU).
        if self.config.wave_animation != "off"
            && std::env::var_os("ANT_UI_NO_ANIM").is_none()
            && crate::tray::is_window_visible(self.hwnd)
        {
            let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
            let interval = if focused {
                Duration::from_millis(16)
            } else {
                Duration::from_millis(45)
            };
            ctx.request_repaint_after(interval);
        }

        if let Some(toast) = &self.toast {
            if toast.created_at.elapsed() >= Duration::from_secs(5) {
                self.toast = None;
            }
        }

        // Пока окно спрятано в трее, фоновая логика (квоты, автосмена, трей, сторож)
        // уже выполнена выше — пропуск рендера UI/шейдеров держит нагрузку на GPU в нуле.
        if !crate::tray::is_window_visible(self.hwnd) {
            return;
        }

        // Плавная смена темы: палитра смешивается по положению капли слайдера.
        let target_mix = if self.config.dark_mode { 0.0 } else { 1.0 };
        let mix = theme_mix(ctx).unwrap_or(target_mix);
        let pal = ThemePalette::blend(mix);
        let applied = egui::Id::new("ant_theme_mix_applied");
        if ctx.data(|d| d.get_temp::<f32>(applied)) != Some(mix) {
            self.apply_egui_visuals(ctx, &pal);
            ctx.data_mut(|d| d.insert_temp(applied, mix));
        }

        // Paint unified ambient Liquid Glass + Aurora backdrop behind all panels
        paint_liquid_aurora_backdrop(
            ctx,
            &pal,
            self.acrylic_backdrop(),
            &self.config.wave_animation,
            &self.config.wave_palette,
        );

        egui::TopBottomPanel::top("titlebar")
            .exact_height(TITLEBAR_HEIGHT)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.inner_margin(Margin {
                left: 14,
                right: 14,
                top: 10,
                bottom: 4,
            }))
            .show(ctx, |ui| {
                self.render_titlebar(ui, ctx, &pal);
            });

        egui::SidePanel::left("sidebar")
            .exact_width(248.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.inner_margin(Margin {
                left: 14,
                right: 6,
                top: 6,
                bottom: 14,
            }))
            .show(ctx, |ui| {
                self.render_sidebar(ui, ctx, &pal);
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(Margin {
                left: 20,
                right: 26,
                top: 12,
                bottom: 20,
            }))
            .show(ctx, |ui| {
                if let Some(toast) = self.toast.clone() {
                    let toast_width = ui.available_width().min(MAX_CONTENT_WIDTH);
                    let (bg, fg, bd) = if toast.is_error {
                        (
                            pal.mix(
                                Color32::from_rgba_unmultiplied(48, 16, 22, 238),
                                Color32::from_rgba_unmultiplied(254, 240, 242, 246),
                            ),
                            pal.mix(
                                Color32::from_rgb(255, 214, 218),
                                Color32::from_rgb(142, 20, 34),
                            ),
                            pal.mix(
                                Color32::from_rgba_unmultiplied(255, 118, 130, 150),
                                Color32::from_rgba_unmultiplied(216, 56, 72, 140),
                            ),
                        )
                    } else {
                        (
                            pal.mix(
                                Color32::from_rgba_unmultiplied(12, 36, 30, 238),
                                Color32::from_rgba_unmultiplied(236, 252, 245, 246),
                            ),
                            pal.mix(
                                Color32::from_rgb(218, 255, 238),
                                Color32::from_rgb(14, 96, 62),
                            ),
                            pal.mix(
                                Color32::from_rgba_unmultiplied(74, 224, 166, 140),
                                Color32::from_rgba_unmultiplied(22, 168, 108, 140),
                            ),
                        )
                    };
                    egui::Frame::new()
                        .fill(bg)
                        .shadow(pal.card_shadow)
                        .stroke(Stroke::new(1.0_f32, bd))
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::symmetric(14, 9))
                        .show(ui, |ui| {
                            // Ширина по доступному месту, а не фиксированная:
                            // иначе в неразвёрнутом окне плашка распирает
                            // всю колонку за край окна.
                            let w = (toast_width - 28.0).max(160.0);
                            ui.set_width(w);
                            ui.horizontal(|ui| {
                                let text_w = (w - 36.0).max(100.0);
                                ui.allocate_ui_with_layout(
                                    Vec2::new(text_w, 0.0),
                                    egui::Layout::top_down(egui::Align::LEFT),
                                    |ui| {
                                        ui.set_width(text_w);
                                        ui.add(
                                            egui::Label::new(semibold_text(
                                                &toast.text,
                                                13.0,
                                                fg,
                                            ))
                                            .wrap(),
                                        );
                                    },
                                );
                                if ghost_button(ui, "×", true, &pal).clicked() {
                                    self.toast = None;
                                }
                            });
                        });
                    ui.add_space(12.0);
                }

                match self.tab {
                    NavTab::Accounts => self.render_accounts_tab(ui, ctx, &pal),
                    NavTab::Patcher => self.render_patcher_tab(ui, ctx, &pal),
                    NavTab::Settings => self.render_settings_tab(ui, ctx, &pal),
                }
            });
    }
}

/// Фильтрация для картинок, которые рисуются сильно меньше исходника
/// (иконка 256 px → ~40 px, аватарки 96 px → ~36 px): с mipmap-уровнями
/// края гладкие, без них при уменьшении получается «лесенка» и мерцание.
fn smooth_texture_options() -> egui::TextureOptions {
    egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear))
}

