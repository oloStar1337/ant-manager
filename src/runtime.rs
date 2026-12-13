use crate::config::{parse_args_string, user_home_dir, AppConfig};
use crate::db::{
    list_accounts, update_account_token, upsert_google_account, AccountRecord, StoredToken,
};
use crate::oauth::{
    fetch_user_info, fetch_user_info_with_proxy, refresh_access_token,
    refresh_access_token_with_proxy,
};
use crate::protobuf::{
    create_minimal_user_status_payload, create_oauth_info, create_string_value_payload,
    create_unified_state_entry, extract_oauth_token_info_from_unified_state,
    replace_unified_topic_entry,
};
use crate::win_cred::{
    build_antigravity_credential_payload, build_windows_ide_credential_payload,
    parse_credential_payload, read_windows_credential, write_windows_credential,
    CredentialInput, WINDOWS_CREDENTIAL_TARGET,
};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use chrono::Utc;
use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use sysinfo::{ProcessesToUpdate, System};
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedProxy {
    /// Полный адрес с логином/паролем: для HTTP_PROXY/HTTPS_PROXY/ALL_PROXY
    /// (Go в language_server.exe и reqwest умеют авторизацию в URL).
    pub http_url: String,
    /// Тот же адрес без логина/пароля: для `--proxy-server` Chromium,
    /// который учётные данные в этом флаге не понимает.
    pub chromium_url: String,
    pub tcp_addr: String,
    pub has_auth: bool,
}

/// Приводит то, что ввёл пользователь, к одному виду `схема://[логин:пароль@]хост:порт`.
///
/// Понимает: `host:port`, `host:port:логин:пароль` (так прокси обычно продают),
/// `логин:пароль@host:port`, `http://…`, `https://…`, `socks5://…`, `socks5h://…`.
/// Без схемы считается `http://`.
pub fn canonical_proxy_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Адрес прокси пуст".to_string());
    }
    if trimmed.chars().any(char::is_whitespace) {
        return Err(format!("В адресе прокси '{trimmed}' есть пробелы"));
    }

    let (scheme, rest) = match trimmed.split_once("://") {
        Some((s, r)) => (s.to_ascii_lowercase(), r),
        None => ("http".to_string(), trimmed),
    };
    if !matches!(scheme.as_str(), "http" | "https" | "socks5" | "socks5h") {
        return Err(format!(
            "Неподдерживаемый протокол прокси '{scheme}' (нужен http://, https:// или socks5://)"
        ));
    }

    // host:port:логин:пароль → логин:пароль@host:port
    let mut creds: Option<(String, String)> = None;
    let mut hostport = rest.trim_end_matches('/').to_string();
    // Пароль может содержать «:» и «@», поэтому делим максимум на 4 части
    // и узнаём формат по тому, что вторая часть — номер порта.
    let parts: Vec<&str> = rest.trim_end_matches('/').splitn(4, ':').collect();
    if parts.len() == 4
        && parts[1].parse::<u16>().is_ok()
        && !parts[0].is_empty()
        && !parts[0].contains('@')
        && !parts[2].is_empty()
    {
        creds = Some((parts[2].to_string(), parts[3].to_string()));
        hostport = format!("{}:{}", parts[0], parts[1]);
    }

    let mut parsed = Url::parse(&format!("{scheme}://{hostport}"))
        .map_err(|e| format!("Некорректный адрес прокси '{trimmed}': {e}"))?;
    if parsed.host_str().map_or(true, str::is_empty) {
        return Err(format!("В адресе прокси '{trimmed}' не указан хост"));
    }
    if parsed.port_or_known_default().is_none() {
        return Err(format!("В адресе прокси '{trimmed}' не указан порт"));
    }
    if let Some((user, pass)) = creds {
        parsed
            .set_username(&user)
            .and_then(|_| parsed.set_password(Some(&pass)))
            .map_err(|_| format!("Некорректный логин/пароль в '{trimmed}'"))?;
    }
    if parsed.path() != "/" && !parsed.path().is_empty() {
        return Err(format!("Лишний путь в адресе прокси '{trimmed}'"));
    }
    Ok(parsed.as_str().trim_end_matches('/').to_string())
}

/// Адрес для показа на экране: без `http://` и с паролем, скрытым за точками.
pub fn mask_proxy_url(raw: &str) -> String {
    let Ok(canon) = canonical_proxy_url(raw) else {
        return raw.trim().to_string();
    };
    let Ok(url) = Url::parse(&canon) else {
        return canon;
    };
    let host = url.host_str().unwrap_or_default();
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    let auth = if url.username().is_empty() {
        String::new()
    } else {
        format!("{}:•••@", url.username())
    };
    let scheme = if url.scheme() == "http" {
        String::new()
    } else {
        format!("{}://", url.scheme())
    };
    format!("{scheme}{auth}{host}{port}")
}

/// Разбирает список прокси (по одному на строку). Пустые строки и `#комментарии`
/// пропускаются. Возвращает распознанные адреса и ошибки `(номер строки, текст)`.
pub fn parse_proxy_list(text: &str) -> (Vec<String>, Vec<(usize, String)>) {
    let mut ok = Vec::new();
    let mut seen = HashSet::new();
    let mut errors = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match canonical_proxy_url(line) {
            Ok(url) => {
                if seen.insert(url.clone()) {
                    ok.push(url);
                }
            }
            Err(e) => errors.push((i + 1, e)),
        }
    }
    (ok, errors)
}

/// Normalizes a user-entered proxy string into the env-var URL, the Chromium flag URL
/// and host:port for connectivity checks.
pub fn normalize_proxy_urls(raw: &str) -> Result<NormalizedProxy, String> {
    let canon = canonical_proxy_url(raw)?;
    let mut parsed = Url::parse(&canon).map_err(|e| e.to_string())?;
    let host = parsed.host_str().unwrap_or_default().to_string();
    let port = parsed.port_or_known_default().unwrap_or_default();

    let tcp_addr = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };

    let has_auth = !parsed.username().is_empty();
    let _ = parsed.set_username("");
    let _ = parsed.set_password(None);
    let chromium_url = parsed.as_str().trim_end_matches('/').to_string();

    Ok(NormalizedProxy {
        http_url: canon,
        chromium_url,
        tcp_addr,
        has_auth,
    })
}

pub fn merge_no_proxy(existing: Option<&str>) -> String {
    let mut seen = HashSet::new();
    let mut parts = Vec::new();
    for item in ["localhost", "127.0.0.1", "::1"] {
        seen.insert(item.to_ascii_lowercase());
        parts.push(item.to_string());
    }
    if let Some(raw) = existing {
        for entry in raw.split(',') {
            let t = entry.trim();
            if !t.is_empty() && seen.insert(t.to_ascii_lowercase()) {
                parts.push(t.to_string());
            }
        }
    }
    parts.join(",")
}

/// Адрес Google, который отвечает пустым 204: проверяет, что через прокси
/// реально доходит HTTPS до Google (а не только открывается порт).
const PROXY_PROBE_URL: &str = "https://www.google.com/generate_204";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyCheckResult {
    pub latency_ms: u128,
    pub country: Option<String>,
}

/// Проверка прокси в два шага: порт открыт (быстрая понятная ошибка), затем
/// HTTPS-запрос к Google через прокси с его логином/паролем. Дополнительно
/// определяет страну выходного IP через Cloudflare trace (best-effort).
pub fn test_proxy_connectivity(raw_proxy: &str) -> Result<ProxyCheckResult, String> {
    let norm = normalize_proxy_urls(raw_proxy)?;
    let addrs: Vec<_> = norm
        .tcp_addr
        .to_socket_addrs()
        .map_err(|e| format!("Не удалось разрешить адрес {}: {e}", norm.tcp_addr))?
        .collect();
    if addrs.is_empty() {
        return Err(format!("Адрес {} не найден", norm.tcp_addr));
    }

    let mut connected = false;
    let mut last_err = String::new();
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, Duration::from_secs(4)) {
            Ok(_) => {
                connected = true;
                break;
            }
            Err(e) => last_err = e.to_string(),
        }
    }
    if !connected {
        return Err(format!("Порт {} закрыт или недоступен ({last_err})", norm.tcp_addr));
    }

    let client = crate::oauth::http_client_with_proxy(Some(&norm.http_url))?;
    let start = Instant::now();
    let resp = client
        .get(PROXY_PROBE_URL)
        .timeout(Duration::from_secs(12))
        .send()
        .map_err(|e| describe_proxy_error(&e, &norm))?;
    let latency_ms = start.elapsed().as_millis();
    match resp.status().as_u16() {
        204 | 200 => {
            let country = fetch_proxy_country(&client);
            Ok(ProxyCheckResult {
                latency_ms,
                country,
            })
        }
        407 => Err("Прокси требует логин и пароль (407) или они неверные".to_string()),
        code => Err(format!("Google ответил через прокси кодом {code}")),
    }
}

fn fetch_proxy_country(client: &reqwest::blocking::Client) -> Option<String> {
    let resp = client
        .get("https://www.cloudflare.com/cdn-cgi/trace")
        .timeout(Duration::from_secs(3))
        .send()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = resp.text().ok()?;
    for line in body.lines() {
        if let Some(code) = line.strip_prefix("loc=") {
            let trimmed = code.trim();
            if trimmed.len() == 2 && trimmed.chars().all(|c| c.is_ascii_uppercase()) {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn describe_proxy_error(e: &reqwest::Error, norm: &NormalizedProxy) -> String {
    let mut chain = e.to_string();
    let mut src = std::error::Error::source(e);
    while let Some(s) = src {
        chain.push_str(": ");
        chain.push_str(&s.to_string());
        src = s.source();
    }
    let low = chain.to_ascii_lowercase();
    if e.is_timeout() {
        "Прокси не ответил за 12 с (порт открыт, но Google через него не доступен)".to_string()
    } else if low.contains("407") || low.contains("auth") {
        if norm.has_auth {
            "Прокси отклонил логин/пароль".to_string()
        } else {
            "Прокси требует логин и пароль".to_string()
        }
    } else {
        format!("Google через прокси недоступен: {chain}")
    }
}

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const DETACHED_PROCESS: u32 = 0x0000_0008;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientTarget {
    Classic,
    Ide,
    Agy,
}

impl ClientTarget {
    pub fn label(self) -> &'static str {
        match self {
            ClientTarget::Classic => "Antigravity App",
            ClientTarget::Ide => "Antigravity IDE",
            ClientTarget::Agy => "Antigravity CLI (agy)",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct RunningAppsStatus {
    pub classic_running: bool,
    pub ide_running: bool,
    pub agy_running: bool,
    pub classic_proxy: Option<String>,
    pub ide_proxy: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ActiveAccountMap {
    pub app_account_id: Option<String>,
    pub ide_account_id: Option<String>,
    pub agy_account_id: Option<String>,
}

pub fn app_data_dir(target: ClientTarget) -> PathBuf {
    let base = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| user_home_dir().join("AppData").join("Roaming"));
    match target {
        ClientTarget::Ide => base.join("Antigravity IDE"),
        ClientTarget::Classic | ClientTarget::Agy => base.join("Antigravity"),
    }
}

pub fn state_vscdb_path(target: ClientTarget) -> PathBuf {
    app_data_dir(target)
        .join("User")
        .join("globalStorage")
        .join("state.vscdb")
}

pub fn agy_cli_token_path() -> PathBuf {
    user_home_dir()
        .join(".gemini")
        .join("antigravity-cli")
        .join("antigravity-oauth-token")
}

pub fn find_windows_client_executables(target: ClientTarget) -> Vec<PathBuf> {
    let names: &[&str] = match target {
        ClientTarget::Ide => &["Antigravity IDE", "antigravity-ide", "antigravity_ide"],
        ClientTarget::Classic | ClientTarget::Agy => &["Antigravity"],
    };

    let mut roots = Vec::new();
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        if !local.trim().is_empty() {
            roots.push(PathBuf::from(&local).join("Programs"));
            roots.push(PathBuf::from(&local));
        }
    }
    for env_key in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        if let Ok(val) = std::env::var(env_key) {
            if !val.trim().is_empty() {
                roots.push(PathBuf::from(val));
            }
        }
    }

    let mut candidates = Vec::new();
    for root in &roots {
        for folder in names {
            for name in names {
                candidates.push(root.join(folder).join(format!("{name}.exe")));
            }
        }
    }

    if let Ok(path_var) = std::env::var("PATH") {
        for entry in path_var.split(';') {
            let dir = entry.trim().trim_matches('"');
            let p = Path::new(dir);
            if p.is_absolute() {
                for name in names {
                    candidates.push(p.join(format!("{name}.exe")));
                }
            }
        }
    }

    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for cand in candidates {
        let lower = cand.to_string_lossy().to_ascii_lowercase();
        if !seen.insert(lower.clone()) {
            continue;
        }
        if !cand.is_file() {
            continue;
        }
        if target == ClientTarget::Classic
            && (lower.contains("\\antigravity ide\\")
                || lower.contains("\\antigravity-ide\\")
                || lower.contains("\\antigravity_ide\\"))
        {
            continue;
        }
        found.push(cand);
    }
    found
}

fn is_target_process(name_lower: &str, exe_lower: &str, target: ClientTarget) -> bool {
    let is_ide = name_lower.contains("antigravity ide")
        || name_lower.contains("antigravity-ide")
        || name_lower.contains("antigravity_ide")
        || exe_lower.contains("antigravity ide")
        || exe_lower.contains("antigravity-ide")
        || exe_lower.contains("antigravity_ide");

    match target {
        ClientTarget::Ide => is_ide,
        ClientTarget::Classic => {
            !is_ide
                && (name_lower == "antigravity.exe"
                    || name_lower == "antigravity"
                    || exe_lower.ends_with("\\antigravity.exe"))
        }
        ClientTarget::Agy => name_lower == "agy.exe" || name_lower == "agy",
    }
}

pub fn extract_proxy_from_cmd(args: &[String]) -> Option<String> {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let trimmed = arg.trim();
        if let Some(rest) = trimmed.strip_prefix("--proxy-server=") {
            let clean = rest.trim().trim_matches('"').trim_matches('\'');
            if !clean.is_empty() {
                return Some(clean.to_string());
            }
        } else if trimmed == "--proxy-server" {
            if let Some(next) = iter.next() {
                let clean = next.trim().trim_matches('"').trim_matches('\'');
                if !clean.is_empty() {
                    return Some(clean.to_string());
                }
            }
        }
    }
    None
}

pub fn detect_running_apps() -> RunningAppsStatus {
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);

    let mut status = RunningAppsStatus::default();
    for process in sys.processes().values() {
        let name = process.name().to_string_lossy().to_ascii_lowercase();
        let exe = process
            .exe()
            .map(|p| p.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let cmd_args: Vec<String> = process
            .cmd()
            .iter()
            .map(|s| s.to_string_lossy().to_string())
            .collect();
        let detected_proxy = extract_proxy_from_cmd(&cmd_args);

        if is_target_process(&name, &exe, ClientTarget::Classic) {
            status.classic_running = true;
            if status.classic_proxy.is_none() && detected_proxy.is_some() {
                status.classic_proxy = detected_proxy.clone();
            }
        }
        if is_target_process(&name, &exe, ClientTarget::Ide) {
            status.ide_running = true;
            if status.ide_proxy.is_none() && detected_proxy.is_some() {
                status.ide_proxy = detected_proxy;
            }
        }
        if is_target_process(&name, &exe, ClientTarget::Agy) {
            status.agy_running = true;
        }
    }
    status
}

/// Завершить все процессы клиента (крестик в «Процессах» боковой панели).
pub fn stop_client(target: ClientTarget) -> Result<(), String> {
    stop_target_processes(target)
}

fn stop_target_processes(target: ClientTarget) -> Result<(), String> {
    let mut sys = System::new();
    let deadline = Instant::now() + Duration::from_secs(6);

    loop {
        sys.refresh_processes(ProcessesToUpdate::All, true);
        let mut alive_count = 0usize;

        for process in sys.processes().values() {
            let name = process.name().to_string_lossy().to_ascii_lowercase();
            let exe = process
                .exe()
                .map(|p| p.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();

            if is_target_process(&name, &exe, target) {
                alive_count += 1;
                let _ = process.kill();
            }
        }

        if alive_count == 0 {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "Не удалось закрыть все процессы {}. Закройте приложение вручную и повторите.",
                target.label()
            ));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn read_item_table(db_path: &Path, key: &str) -> Option<String> {
    if !db_path.is_file() {
        return None;
    }
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let _ = conn.busy_timeout(Duration::from_millis(1500));
    conn.query_row(
        "SELECT value FROM ItemTable WHERE key = ?1 LIMIT 1",
        params![key],
        |row| row.get::<_, String>(0),
    )
    .ok()
}

fn write_item_table(conn: &Connection, key: &str, value: &str) -> Result<(), String> {
    conn.execute(
        "INSERT INTO ItemTable (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )
    .map_err(|e| format!("Ошибка записи {key} в state.vscdb: {e}"))?;
    Ok(())
}

fn match_account_id(
    accounts: &[AccountRecord],
    refresh_token: Option<&str>,
    email: Option<&str>,
) -> Option<String> {
    if let Some(rt) = refresh_token.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(acc) = accounts.iter().find(|a| a.token.refresh_token.trim() == rt) {
            return Some(acc.id.clone());
        }
    }
    if let Some(em) = email.map(str::trim).filter(|s| !s.is_empty()) {
        let lower = em.to_ascii_lowercase();
        if let Some(acc) = accounts
            .iter()
            .find(|a| a.email.trim().to_ascii_lowercase() == lower)
        {
            return Some(acc.id.clone());
        }
    }
    None
}

fn read_state_vscdb_identity(db_path: &Path) -> (Option<String>, Option<String>) {
    let mut rt: Option<String> = None;
    let mut email: Option<String> = None;

    if let Some(oauth_b64) = read_item_table(db_path, "antigravityUnifiedStateSync.oauthToken") {
        if let Ok(bytes) = BASE64.decode(oauth_b64.trim()) {
            if let Some(info) = extract_oauth_token_info_from_unified_state(&bytes) {
                if !info.refresh_token.is_empty() {
                    rt = Some(info.refresh_token);
                }
            }
        }
    }

    if let Some(auth_raw) = read_item_table(db_path, "antigravityAuthStatus") {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&auth_raw) {
            if let Some(em) = val.get("email").and_then(|v| v.as_str()) {
                email = Some(em.to_string());
            }
        }
    }

    (rt, email)
}

pub fn detect_active_accounts(accounts: &[AccountRecord]) -> ActiveAccountMap {
    let mut map = ActiveAccountMap::default();

    let win_cred = read_windows_credential(WINDOWS_CREDENTIAL_TARGET)
        .ok()
        .flatten()
        .and_then(|raw| parse_credential_payload(&raw));

    let win_rt = win_cred.as_ref().map(|c| c.refresh_token.as_str());
    let win_email = win_cred.as_ref().and_then(|c| c.email.as_deref());

    let classic_installed = !find_windows_client_executables(ClientTarget::Classic).is_empty();
    let ide_installed = !find_windows_client_executables(ClientTarget::Ide).is_empty();

    // App (Classic)
    let classic_vscdb = state_vscdb_path(ClientTarget::Classic);
    if classic_installed || classic_vscdb.is_file() {
        let (classic_rt, classic_email) = read_state_vscdb_identity(&classic_vscdb);
        map.app_account_id = match_account_id(
            accounts,
            win_rt.or(classic_rt.as_deref()),
            win_email.or(classic_email.as_deref()),
        );
    }

    // IDE — только если реально установлен (не цепляем общий WinCred или старую БД от Classic)
    if ide_installed {
        let (ide_rt, ide_email) = read_state_vscdb_identity(&state_vscdb_path(ClientTarget::Ide));
        map.ide_account_id = match_account_id(
            accounts,
            ide_rt.as_deref().or(win_rt),
            ide_email.as_deref().or(win_email),
        );
    }

    // CLI (agy)
    if let Ok(cli_raw) = fs::read_to_string(agy_cli_token_path()) {
        if let Some(parsed) = parse_credential_payload(&cli_raw) {
            map.agy_account_id =
                match_account_id(accounts, Some(&parsed.refresh_token), parsed.email.as_deref());
        }
    }

    map
}

fn ensure_fresh_token(account: &mut AccountRecord) -> Result<(), String> {
    let now = Utc::now().timestamp();
    let exp = if account.token.expiry_timestamp > 10_000_000_000 {
        account.token.expiry_timestamp / 1000
    } else {
        account.token.expiry_timestamp
    };

    if account.token.access_token.trim().is_empty() || exp <= now + 300 {
        let proxy = account.active_proxy_url().map(str::to_string);
        let refreshed =
            refresh_access_token_with_proxy(&account.token.refresh_token, proxy.as_deref())?;
        let expires_in = refreshed.expires_in.unwrap_or(3600);
        account.token.access_token = refreshed.access_token;
        if let Some(id_tok) = refreshed.id_token {
            account.token.id_token = Some(id_tok);
        }
        account.token.expires_in = Some(expires_in);
        account.token.expiry_timestamp = now + expires_in;
        update_account_token(&account.id, &account.token, false)?;
    }
    Ok(())
}

fn write_state_vscdb_account(db_path: &Path, account: &AccountRecord) -> Result<(), String> {
    if !db_path.is_file() {
        return Ok(());
    }

    let conn = Connection::open(db_path)
        .map_err(|e| format!("Не удалось открыть state.vscdb ({}): {e}", db_path.display()))?;
    conn.busy_timeout(Duration::from_millis(3000))
        .map_err(|e| format!("Ошибка busy_timeout: {e}"))?;

    let expiry = if account.token.expiry_timestamp > 10_000_000_000 {
        account.token.expiry_timestamp / 1000
    } else if account.token.expiry_timestamp > 0 {
        account.token.expiry_timestamp
    } else {
        Utc::now().timestamp() + 3600
    };

    let is_gcp_tos = if account.token.oauth_client_key.as_deref() == Some("antigravity_enterprise") {
        false
    } else {
        account.token.is_gcp_tos.unwrap_or(false)
    };

    let oauth_info = create_oauth_info(
        &account.token.access_token,
        &account.token.refresh_token,
        expiry,
        is_gcp_tos,
        account.token.id_token.as_deref(),
        Some(&account.email),
    );

    let existing_oauth: Option<String> = conn
        .query_row(
            "SELECT value FROM ItemTable WHERE key = 'antigravityUnifiedStateSync.oauthToken' LIMIT 1",
            [],
            |r| r.get(0),
        )
        .ok();

    let new_oauth_b64 = if let Some(existing_b64) = existing_oauth {
        if let Ok(existing_bytes) = BASE64.decode(existing_b64.trim()) {
            match replace_unified_topic_entry(&existing_bytes, "oauthTokenInfoSentinelKey", &oauth_info)
            {
                Ok(updated) => BASE64.encode(updated),
                Err(_) => create_unified_state_entry("oauthTokenInfoSentinelKey", &oauth_info),
            }
        } else {
            create_unified_state_entry("oauthTokenInfoSentinelKey", &oauth_info)
        }
    } else {
        create_unified_state_entry("oauthTokenInfoSentinelKey", &oauth_info)
    };

    write_item_table(&conn, "antigravityUnifiedStateSync.oauthToken", &new_oauth_b64)?;

    let user_status = create_unified_state_entry(
        "userStatusSentinelKey",
        &create_minimal_user_status_payload(&account.email),
    );
    write_item_table(&conn, "antigravityUnifiedStateSync.userStatus", &user_status)?;

    if let Some(proj) = account
        .token
        .project_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let pref = create_unified_state_entry(
            "enterpriseGcpProjectId",
            &create_string_value_payload(proj),
        );
        write_item_table(&conn, "antigravityUnifiedStateSync.enterprisePreferences", &pref)?;
    } else {
        let _ = conn.execute(
            "DELETE FROM ItemTable WHERE key = 'antigravityUnifiedStateSync.enterprisePreferences'",
            [],
        );
    }

    let auth_status = json!({
        "name": account.name.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or(&account.email),
        "email": account.email,
        "apiKey": account.token.access_token,
    })
    .to_string();
    write_item_table(&conn, "antigravityAuthStatus", &auth_status)?;
    write_item_table(&conn, "antigravityOnboarding", "true")?;

    let _ = conn.execute(
        "DELETE FROM ItemTable WHERE key IN ('jetskiStateSync.agentManagerInitState', 'google.antigravity')",
        [],
    );

    Ok(())
}

#[derive(Debug, Serialize, Deserialize, Default)]
struct GoogleAccountsJson {
    active: Option<String>,
    #[serde(default)]
    old: Vec<String>,
}

fn write_agy_cli_files(account: &AccountRecord, cred_input: &CredentialInput) -> Result<(), String> {
    let payload = build_antigravity_credential_payload(cred_input);
    let cli_path = agy_cli_token_path();
    if let Some(parent) = cli_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Ошибка создания папки CLI: {e}"))?;
    }
    fs::write(&cli_path, payload).map_err(|e| format!("Ошибка записи CLI токена: {e}"))?;

    let gemini_dir = user_home_dir().join(".gemini");
    fs::create_dir_all(&gemini_dir).map_err(|e| format!("Ошибка создания ~/.gemini: {e}"))?;

    let expiry_ms = if cred_input.expiry_timestamp > 10_000_000_000 {
        cred_input.expiry_timestamp
    } else {
        cred_input.expiry_timestamp * 1000
    };

    let mut oauth_creds = serde_json::Map::new();
    oauth_creds.insert("access_token".into(), json!(cred_input.access_token));
    oauth_creds.insert("refresh_token".into(), json!(cred_input.refresh_token));
    oauth_creds.insert("token_type".into(), json!("Bearer"));
    oauth_creds.insert("expiry_date".into(), json!(expiry_ms));
    if let Some(id_tok) = &cred_input.id_token {
        oauth_creds.insert("id_token".into(), json!(id_tok));
    }
    oauth_creds.insert("scope".into(), json!(crate::oauth::GOOGLE_OAUTH_SCOPE));

    fs::write(
        gemini_dir.join("oauth_creds.json"),
        serde_json::to_string_pretty(&serde_json::Value::Object(oauth_creds))
            .map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("Ошибка записи oauth_creds.json: {e}"))?;

    let accounts_path = gemini_dir.join("google_accounts.json");
    let current: GoogleAccountsJson = if accounts_path.is_file() {
        fs::read_to_string(&accounts_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    } else {
        GoogleAccountsJson::default()
    };

    let mut old: Vec<String> = current
        .old
        .into_iter()
        .filter(|e| e != &account.email)
        .collect();
    if let Some(prev) = current.active {
        if prev != account.email && !old.contains(&prev) {
            old.push(prev);
        }
    }
    let next = GoogleAccountsJson {
        active: Some(account.email.clone()),
        old,
    };
    fs::write(
        &accounts_path,
        serde_json::to_string_pretty(&next).map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("Ошибка записи google_accounts.json: {e}"))?;

    Ok(())
}

pub fn resolve_launch_executable(target: ClientTarget, config: &AppConfig) -> Option<PathBuf> {
    let configured = match target {
        ClientTarget::Ide => config.antigravity_ide_executable.as_deref(),
        ClientTarget::Classic => config.antigravity_executable.as_deref(),
        ClientTarget::Agy => None,
    };
    if let Some(path_str) = configured.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(path_str);
        if p.is_file() {
            return Some(p);
        }
    }
    find_windows_client_executables(target).into_iter().next()
}

pub fn switch_account(
    mut account: AccountRecord,
    target: ClientTarget,
    config: &AppConfig,
    relaunch: bool,
) -> Result<String, String> {
    ensure_fresh_token(&mut account)?;

    let cred_input = CredentialInput {
        access_token: account.token.access_token.clone(),
        refresh_token: account.token.refresh_token.clone(),
        id_token: account.token.id_token.clone(),
        project_id: account.token.project_id.clone(),
        expiry_timestamp: if account.token.expiry_timestamp > 0 {
            account.token.expiry_timestamp
        } else {
            Utc::now().timestamp() + 3600
        },
    };

    match target {
        ClientTarget::Agy => {
            write_agy_cli_files(&account, &cred_input)?;
            update_account_token(&account.id, &account.token, true)?;
            Ok(format!("Аккаунт {} применён для Antigravity CLI", account.email))
        }
        ClientTarget::Classic | ClientTarget::Ide => {
            stop_target_processes(target)?;

            let payload = match target {
                ClientTarget::Ide => {
                    build_windows_ide_credential_payload(&account.email, &cred_input)
                }
                ClientTarget::Classic => build_antigravity_credential_payload(&cred_input),
                ClientTarget::Agy => unreachable!(),
            };

            write_windows_credential(WINDOWS_CREDENTIAL_TARGET, "antigravity", &payload)?;
            write_state_vscdb_account(&state_vscdb_path(target), &account)?;
            update_account_token(&account.id, &account.token, true)?;

            if relaunch {
                if let Some(exe) = resolve_launch_executable(target, config) {
                    let args_raw = match target {
                        ClientTarget::Ide => &config.antigravity_ide_args,
                        _ => &config.antigravity_args,
                    };
                    let mut args = parse_args_string(args_raw);
                    let mut cmd = Command::new(&exe);

                    // Clear legacy proxy env var per docs/proxy-guide.md
                    cmd.env_remove("AG_LS_PROXY");

                    let proxy_label = if let Some(raw_proxy) = account.active_proxy_url() {
                        let norm = normalize_proxy_urls(raw_proxy)?;
                        let no_proxy = merge_no_proxy(std::env::var("NO_PROXY").ok().as_deref());

                        // Process-only env vars for language_server.exe (Go backend)
                        cmd.env("HTTP_PROXY", &norm.http_url)
                            .env("HTTPS_PROXY", &norm.http_url)
                            .env("http_proxy", &norm.http_url)
                            .env("https_proxy", &norm.http_url)
                            .env("AGY_LLM_GATEWAY_PROXY_URL", &norm.http_url)
                            .env("ALL_PROXY", &norm.http_url)
                            .env("all_proxy", &norm.http_url)
                            .env("NO_PROXY", &no_proxy)
                            .env("no_proxy", &no_proxy);

                        // Chromium flags for Antigravity.exe (Electron frontend).
                        // Если у прокси есть логин/пароль — поднимаем локальный релей без
                        // авторизации; прокси без логина (например Throne) передаём напрямую.
                        let chromium_proxy = if norm.has_auth {
                            crate::proxy_relay::ensure_local_relay(&norm.http_url)
                                .unwrap_or_else(|_| norm.chromium_url.clone())
                        } else {
                            norm.chromium_url.clone()
                        };
                        let has_proxy_flag = args
                            .iter()
                            .any(|a| a.starts_with("--proxy-server"));
                        let has_bypass_flag = args
                            .iter()
                            .any(|a| a.starts_with("--proxy-bypass-list"));
                        if !has_proxy_flag {
                            args.push(format!("--proxy-server={chromium_proxy}"));
                        }
                        if !has_bypass_flag {
                            args.push(
                                "--proxy-bypass-list=<local>;127.0.0.1;localhost;::1".to_string(),
                            );
                        }
                        Some(mask_proxy_url(raw_proxy))
                    } else {
                        // Explicitly launch direct without inheriting stale proxy vars
                        for var in [
                            "HTTP_PROXY",
                            "HTTPS_PROXY",
                            "ALL_PROXY",
                            "http_proxy",
                            "https_proxy",
                            "all_proxy",
                            "AGY_LLM_GATEWAY_PROXY_URL",
                        ] {
                            cmd.env_remove(var);
                        }
                        None
                    };

                    cmd.args(&args);
                    #[cfg(windows)]
                    cmd.creation_flags(DETACHED_PROCESS);
                    cmd.spawn().map_err(|e| {
                        format!(
                            "Аккаунт переключён, но не удалось запустить {}: {e}",
                            exe.display()
                        )
                    })?;

                    return if let Some(p) = proxy_label {
                        Ok(format!(
                            "Аккаунт {} активирован, {} запущен через прокси ({p})",
                            account.email,
                            target.label()
                        ))
                    } else {
                        Ok(format!(
                            "Аккаунт {} активирован, {} запущен напрямую",
                            account.email,
                            target.label()
                        ))
                    };
                }
                return Ok(format!(
                    "Аккаунт {} записан для {}, но .exe для запуска не найден (укажите путь в Настройках)",
                    account.email,
                    target.label()
                ));
            }

            Ok(format!(
                "Аккаунт {} записан для {}",
                account.email,
                target.label()
            ))
        }
    }
}

pub fn refresh_single_account(mut account: AccountRecord) -> Result<AccountRecord, String> {
    let proxy = account.active_proxy_url().map(str::to_string);
    let refreshed =
        refresh_access_token_with_proxy(&account.token.refresh_token, proxy.as_deref())?;
    let now = Utc::now().timestamp();
    let expires_in = refreshed.expires_in.unwrap_or(3600);
    account.token.access_token = refreshed.access_token;
    if let Some(id_tok) = refreshed.id_token {
        account.token.id_token = Some(id_tok);
    }
    account.token.expires_in = Some(expires_in);
    account.token.expiry_timestamp = now + expires_in;

    if let Ok(user) = fetch_user_info_with_proxy(&account.token.access_token, proxy.as_deref()) {
        account.email = user.email;
        if user.name.is_some() {
            account.name = user.name;
        }
        if user.picture.is_some() {
            account.avatar_url = user.picture;
        }
    }

    update_account_token(&account.id, &account.token, false)?;
    Ok(account)
}

pub fn import_current_system_account() -> Result<AccountRecord, String> {
    let mut refresh_token: Option<String> = None;
    let mut access_token: Option<String> = None;
    let mut id_token: Option<String> = None;

    if let Ok(Some(raw)) = read_windows_credential(WINDOWS_CREDENTIAL_TARGET) {
        if let Some(parsed) = parse_credential_payload(&raw) {
            if !parsed.refresh_token.is_empty() {
                refresh_token = Some(parsed.refresh_token);
            }
            access_token = parsed.access_token;
            id_token = parsed.id_token;
        }
    }

    if refresh_token.is_none() {
        for target in [ClientTarget::Classic, ClientTarget::Ide] {
            let db = state_vscdb_path(target);
            if let Some(b64) = read_item_table(&db, "antigravityUnifiedStateSync.oauthToken") {
                if let Ok(bytes) = BASE64.decode(b64.trim()) {
                    if let Some(info) = extract_oauth_token_info_from_unified_state(&bytes) {
                        refresh_token = Some(info.refresh_token);
                        access_token = Some(info.access_token);
                        id_token = info.id_token;
                        break;
                    }
                }
            }
        }
    }

    let rt = refresh_token.ok_or_else(|| {
        "Активная учётная запись Antigravity в системе не найдена".to_string()
    })?;

    let now = Utc::now().timestamp();
    let refreshed = refresh_access_token(&rt)?;
    let expires_in = refreshed.expires_in.unwrap_or(3600);
    let effective_access = if refreshed.access_token.is_empty() {
        access_token.unwrap_or_default()
    } else {
        refreshed.access_token
    };
    let user = fetch_user_info(&effective_access)?;

    let token = StoredToken {
        access_token: effective_access,
        refresh_token: rt,
        expires_in: Some(expires_in),
        expiry_timestamp: now + expires_in,
        token_type: Some("Bearer".to_string()),
        email: Some(user.email.clone()),
        project_id: None,
        id_token: refreshed.id_token.or(id_token),
        oauth_client_key: Some("antigravity_enterprise".to_string()),
        is_gcp_tos: Some(false),
    };

    upsert_google_account(
        &user.email,
        user.name.as_deref(),
        user.picture.as_deref(),
        &token,
    )
}

#[allow(dead_code)]
pub fn load_accounts_and_active() -> Result<(Vec<AccountRecord>, ActiveAccountMap, HashMap<String, usize>), String> {
    let accounts = list_accounts()?;
    let active = detect_active_accounts(&accounts);
    let index_by_id: HashMap<String, usize> = accounts
        .iter()
        .enumerate()
        .map(|(i, a)| (a.id.clone(), i))
        .collect();
    Ok((accounts, active, index_by_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_mixed_proxy_without_scheme() {
        let norm = normalize_proxy_urls("127.0.0.1:2080").unwrap();
        assert_eq!(norm.http_url, "http://127.0.0.1:2080");
        assert_eq!(norm.chromium_url, "http://127.0.0.1:2080");
        assert_eq!(norm.tcp_addr, "127.0.0.1:2080");
        assert!(!norm.has_auth);
    }

    #[test]
    fn normalize_explicit_http_and_socks5() {
        let http = normalize_proxy_urls("http://user:pass@10.0.0.2:8080").unwrap();
        assert_eq!(http.http_url, "http://user:pass@10.0.0.2:8080");
        assert_eq!(http.chromium_url, "http://10.0.0.2:8080");
        assert_eq!(http.tcp_addr, "10.0.0.2:8080");
        assert!(http.has_auth);

        let socks = normalize_proxy_urls("socks5://127.0.0.1:1080").unwrap();
        assert_eq!(socks.http_url, "socks5://127.0.0.1:1080");
        assert_eq!(socks.chromium_url, "socks5://127.0.0.1:1080");
        assert_eq!(socks.tcp_addr, "127.0.0.1:1080");
    }

    #[test]
    fn canonical_proxy_formats() {
        assert_eq!(
            canonical_proxy_url("1.2.3.4:8000:user:p@ss").unwrap(),
            "http://user:p%40ss@1.2.3.4:8000"
        );
        assert_eq!(
            canonical_proxy_url("socks5://1.2.3.4:1080:u:p").unwrap(),
            "socks5://u:p@1.2.3.4:1080"
        );
        assert_eq!(
            canonical_proxy_url("u:p@proxy.example.com:3128").unwrap(),
            "http://u:p@proxy.example.com:3128"
        );
        assert_eq!(canonical_proxy_url("HTTP://1.2.3.4:80/").unwrap(), "http://1.2.3.4");
        assert!(canonical_proxy_url("ftp://1.2.3.4:21").is_err());
        assert!(canonical_proxy_url("1.2.3.4").is_ok()); // http, порт по умолчанию 80
        assert!(canonical_proxy_url("socks5://1.2.3.4").is_err());
        assert!(canonical_proxy_url("1.2.3.4 8080").is_err());
    }

    #[test]
    fn http_client_accepts_socks_and_auth_formats() {
        for p in ["socks5://127.0.0.1:1080", "socks5h://u:p@127.0.0.1:1080", "1.2.3.4:8000:u:p"] {
            assert!(crate::oauth::http_client_with_proxy(Some(p)).is_ok(), "{p}");
        }
    }

    #[test]
    fn mask_hides_password() {
        assert_eq!(mask_proxy_url("1.2.3.4:8000:user:secret"), "user:•••@1.2.3.4:8000");
        assert_eq!(mask_proxy_url("127.0.0.1:2080"), "127.0.0.1:2080");
        assert_eq!(mask_proxy_url("socks5://127.0.0.1:1080"), "socks5://127.0.0.1:1080");
    }

    #[test]
    fn parse_list_skips_comments_and_reports_errors() {
        let (ok, err) = parse_proxy_list(
            "# мои прокси\n1.1.1.1:80:a:b\n\n2.2.2.2:3128\nмусор строка\n2.2.2.2:3128\n",
        );
        assert_eq!(ok, vec!["http://a:b@1.1.1.1", "http://2.2.2.2:3128"]);
        assert_eq!(err.len(), 1);
        assert_eq!(err[0].0, 5);
    }

    #[test]
    fn merge_no_proxy_deduplicates() {
        assert_eq!(
            merge_no_proxy(Some("127.0.0.1,corp.local,LOCALHOST,10.0.0.1")),
            "localhost,127.0.0.1,::1,corp.local,10.0.0.1"
        );
    }

    #[test]
    fn extract_proxy_flag_variants() {
        let a = vec![
            "Antigravity.exe".into(),
            "--proxy-server=\"http://127.0.0.1:2080\"".into(),
        ];
        assert_eq!(
            extract_proxy_from_cmd(&a).as_deref(),
            Some("http://127.0.0.1:2080")
        );

        let b = vec![
            "Antigravity.exe".into(),
            "--proxy-server".into(),
            "socks5://127.0.0.1:1080".into(),
        ];
        assert_eq!(
            extract_proxy_from_cmd(&b).as_deref(),
            Some("socks5://127.0.0.1:1080")
        );
    }
}
