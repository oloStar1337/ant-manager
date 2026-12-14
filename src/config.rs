use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub dark_mode: bool,
    pub glass_backdrop: bool,
    pub antigravity_executable: Option<String>,
    pub antigravity_ide_executable: Option<String>,
    pub antigravity_args: String,
    pub antigravity_ide_args: String,
    pub patcher_overrides: HashMap<String, String>,
    /// Автосмена аккаунта при исчерпании лимита
    pub auto_switch_enabled: bool,
    /// За какими моделями следить: "all" | "gemini" | "claude"
    pub auto_switch_watch: String,
    /// Порог остатка квоты (в %), при достижении которого срабатывает автосмена
    pub auto_switch_threshold_pct: u8,
    /// ID аккаунтов, исключённых из автосмены (новые аккаунты участвуют)
    pub auto_switch_excluded: Vec<String>,
    /// Фоновая проверка, не слетел ли патч после обновления Antigravity
    pub patch_watch_enabled: bool,
    /// Перепатчивать автоматически, если Antigravity и IDE закрыты
    pub patch_auto_repatch: bool,
    /// Скорость анимации волн: "off" | "calm" | "lively"
    pub wave_animation: String,
    /// Язык интерфейса: "auto" | "ru" | "en"
    pub language: String,
    /// Палитра фоновых волн: "tahoe" | "aurora" | "sunset" | "ocean"
    pub wave_palette: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            dark_mode: true,
            glass_backdrop: true,
            antigravity_executable: None,
            antigravity_ide_executable: None,
            antigravity_args: String::new(),
            antigravity_ide_args: String::new(),
            patcher_overrides: HashMap::new(),
            auto_switch_enabled: false,
            auto_switch_watch: "gemini".to_string(),
            auto_switch_threshold_pct: 5,
            auto_switch_excluded: Vec::new(),
            patch_watch_enabled: true,
            patch_auto_repatch: false,
            wave_animation: "calm".to_string(),
            wave_palette: "tahoe".to_string(),
            language: "auto".to_string(),
        }
    }
}

pub fn user_home_dir() -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        if !profile.trim().is_empty() {
            return PathBuf::from(profile);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.trim().is_empty() {
            return PathBuf::from(home);
        }
    }
    PathBuf::from(".")
}

pub fn agent_data_dir() -> PathBuf {
    user_home_dir().join(".antigravity-agent")
}

pub fn config_file_path() -> PathBuf {
    agent_data_dir().join("ant_manager_rs_config.json")
}

pub fn load_config() -> AppConfig {
    let path = config_file_path();
    let Ok(raw) = fs::read_to_string(&path) else {
        return AppConfig::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let dir = agent_data_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Не удалось создать папку настроек: {e}"))?;
    let json =
        serde_json::to_string_pretty(cfg).map_err(|e| format!("Ошибка сериализации: {e}"))?;
    fs::write(config_file_path(), json).map_err(|e| format!("Не удалось сохранить настройки: {e}"))
}

pub fn parse_args_string(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;

    for ch in input.trim().chars() {
        if (ch == '"' || ch == '\'') && quote.is_none() {
            quote = Some(ch);
            continue;
        }
        if quote == Some(ch) {
            quote = None;
            continue;
        }
        if ch.is_whitespace() && quote.is_none() {
            if !current.is_empty() {
                args.push(std::mem::take(&mut current));
            }
            continue;
        }
        current.push(ch);
    }

    if !current.is_empty() {
        args.push(current);
    }

    args
}

#[cfg(windows)]
const AUTOSTART_REG_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const AUTOSTART_VALUE_NAME: &str = "AntManager";

pub fn is_autostart_enabled() -> bool {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("reg");
        cmd.args(["query", AUTOSTART_REG_KEY, "/v", AUTOSTART_VALUE_NAME]);
        cmd.creation_flags(CREATE_NO_WINDOW);
        if let Ok(out) = cmd.output() {
            return out.status.success();
        }
        false
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn set_autostart_enabled(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| format!("Не удалось определить путь к exe: {e}"))?;
            // `--tray`: при входе в Windows стартуем сразу в трее, без окна.
            let quoted = format!("\"{}\" --tray", exe.to_string_lossy());
            let mut cmd = Command::new("reg");
            cmd.args([
                "add",
                AUTOSTART_REG_KEY,
                "/v",
                AUTOSTART_VALUE_NAME,
                "/t",
                "REG_SZ",
                "/d",
                &quoted,
                "/f",
            ]);
            cmd.creation_flags(CREATE_NO_WINDOW);
            let out = cmd
                .output()
                .map_err(|e| format!("Не удалось запустить reg add: {e}"))?;
            if !out.status.success() {
                return Err(format!(
                    "Ошибка записи автозапуска: {}",
                    String::from_utf8_lossy(&out.stderr)
                ));
            }
        } else {
            let mut cmd = Command::new("reg");
            cmd.args(["delete", AUTOSTART_REG_KEY, "/v", AUTOSTART_VALUE_NAME, "/f"]);
            cmd.creation_flags(CREATE_NO_WINDOW);
            let _ = cmd.output();
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Ok(())
    }
}
