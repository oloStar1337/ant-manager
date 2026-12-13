use crate::config::agent_data_dir;
use chrono::Utc;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModelQuota {
    pub percentage: u8,
    #[serde(alias = "resetTime")]
    pub reset_time: String,
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct QuotaBucket {
    #[serde(alias = "bucketId")]
    pub bucket_id: String,
    pub window: String,
    #[serde(alias = "remainingFraction")]
    pub remaining_fraction: f64,
    #[serde(alias = "resetTime")]
    pub reset_time: String,
    #[serde(alias = "displayName")]
    pub display_name: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct QuotaGroup {
    #[serde(alias = "displayName")]
    pub display_name: String,
    pub description: Option<String>,
    pub buckets: Vec<QuotaBucket>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AccountQuota {
    pub models: HashMap<String, ModelQuota>,
    pub quota_groups: Vec<QuotaGroup>,
    pub subscription_tier: Option<String>,
    pub is_forbidden: bool,
    pub updated_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StoredToken {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: Option<i64>,
    pub expiry_timestamp: i64,
    pub token_type: Option<String>,
    pub email: Option<String>,
    pub project_id: Option<String>,
    pub id_token: Option<String>,
    pub oauth_client_key: Option<String>,
    pub is_gcp_tos: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountRecord {
    pub id: String,
    pub provider: String,
    pub email: String,
    pub name: Option<String>,
    pub avatar_url: Option<String>,
    pub token: StoredToken,
    pub created_at: i64,
    pub last_used: i64,
    pub status: String,
    pub is_active: bool,
    pub proxy_url: Option<String>,
    pub proxy_enabled: bool,
    pub quota: Option<AccountQuota>,
}

impl AccountRecord {
    pub fn active_proxy_url(&self) -> Option<&str> {
        if !self.proxy_enabled {
            return None;
        }
        self.proxy_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
}

pub fn cloud_accounts_db_path() -> PathBuf {
    agent_data_dir().join("cloud_accounts.db")
}

pub fn open_accounts_db() -> Result<Connection, String> {
    let db_path = cloud_accounts_db_path();
    if let Some(parent) = db_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Не удалось создать папку БД: {e}"))?;
    }
    let conn =
        Connection::open(&db_path).map_err(|e| format!("Не удалось открыть БД аккаунтов: {e}"))?;
    conn.busy_timeout(std::time::Duration::from_millis(3000))
        .map_err(|e| format!("Ошибка busy_timeout: {e}"))?;
    ensure_schema(&conn)?;
    Ok(conn)
}

fn ensure_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        r#"
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        CREATE TABLE IF NOT EXISTS accounts (
            id TEXT PRIMARY KEY,
            provider TEXT NOT NULL,
            email TEXT NOT NULL,
            name TEXT,
            avatar_url TEXT,
            token_json TEXT NOT NULL,
            quota_json TEXT,
            health_json TEXT,
            device_profile_json TEXT,
            device_history_json TEXT,
            created_at INTEGER NOT NULL,
            last_used INTEGER NOT NULL,
            status TEXT DEFAULT 'active',
            status_reason TEXT,
            is_active INTEGER DEFAULT 0,
            proxy_url TEXT,
            proxy_priority INTEGER NOT NULL DEFAULT 50,
            proxy_enabled INTEGER NOT NULL DEFAULT 1
        );
        CREATE INDEX IF NOT EXISTS idx_accounts_email ON accounts(email);
        CREATE TABLE IF NOT EXISTS settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        "#,
    )
    .map_err(|e| format!("Ошибка инициализации схемы БД: {e}"))?;

    // Best-effort migration for older DBs missing proxy columns
    let _ = conn.execute("ALTER TABLE accounts ADD COLUMN proxy_url TEXT", []);
    let _ = conn.execute(
        "ALTER TABLE accounts ADD COLUMN proxy_enabled INTEGER NOT NULL DEFAULT 0",
        [],
    );
    migrate_plaintext_tokens(conn);
    Ok(())
}

/// Токен → строка для БД (зашифрованный JSON).
fn encode_token(token: &StoredToken) -> Result<String, String> {
    let json =
        serde_json::to_string(token).map_err(|e| format!("Ошибка сериализации токена: {e}"))?;
    crate::crypto::protect(&json)
}

/// Строка из БД → токен. Понимает и зашифрованный, и старый открытый JSON.
/// Если расшифровать не вышло, возвращает пустой токен (аккаунт потребует
/// повторного входа), чтобы одна битая запись не ломала весь список.
fn decode_token(stored: &str) -> StoredToken {
    match crate::crypto::unprotect(stored) {
        Ok(json) => serde_json::from_str(&json).unwrap_or_default(),
        Err(e) => {
            eprintln!("{e}");
            StoredToken::default()
        }
    }
}

/// Разово шифрует токены, сохранённые раньше открытым текстом. Ошибки не
/// фатальны: незашифрованная запись по-прежнему читается.
fn migrate_plaintext_tokens(conn: &Connection) {
    let rows: Vec<(String, String)> = match conn
        .prepare("SELECT id, token_json FROM accounts WHERE token_json NOT LIKE 'dpapi:%'")
    {
        Ok(mut stmt) => stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map(|it| it.filter_map(Result::ok).collect())
            .unwrap_or_default(),
        Err(_) => return,
    };
    for (id, plain) in rows {
        if let Ok(enc) = crate::crypto::protect(&plain) {
            let _ = conn.execute(
                "UPDATE accounts SET token_json = ?1 WHERE id = ?2",
                params![enc, id],
            );
        }
    }
}

pub fn list_accounts() -> Result<Vec<AccountRecord>, String> {
    let conn = open_accounts_db()?;
    let mut stmt = conn
        .prepare(
            "SELECT id, provider, email, name, avatar_url, token_json, created_at, last_used,
                    COALESCE(status, 'active'), COALESCE(is_active, 0),
                    proxy_url, COALESCE(proxy_enabled, 0), quota_json
             FROM accounts
             ORDER BY created_at DESC",
        )
        .map_err(|e| format!("Ошибка SQL-запроса: {e}"))?;

    let rows = stmt
        .query_map([], |row| {
            let id: String = row.get(0)?;
            let provider: String = row.get(1)?;
            let email: String = row.get(2)?;
            let name: Option<String> = row.get(3)?;
            let avatar_url: Option<String> = row.get(4)?;
            let token_json: String = row.get(5)?;
            let created_at: i64 = row.get(6)?;
            let last_used: i64 = row.get(7)?;
            let status: String = row.get(8)?;
            let is_active_int: i64 = row.get(9)?;
            let proxy_url: Option<String> = row.get(10)?;
            let proxy_enabled_int: i64 = row.get(11)?;
            let quota_json: Option<String> = row.get(12)?;
            Ok((
                id,
                provider,
                email,
                name,
                avatar_url,
                token_json,
                created_at,
                last_used,
                status,
                is_active_int != 0,
                proxy_url,
                proxy_enabled_int != 0,
                quota_json,
            ))
        })
        .map_err(|e| format!("Ошибка чтения аккаунтов: {e}"))?;

    let mut result = Vec::new();
    for item in rows {
        let (
            id,
            provider,
            email,
            name,
            avatar_url,
            token_json,
            created_at,
            last_used,
            status,
            is_active,
            proxy_url,
            proxy_enabled_raw,
            quota_json,
        ) = item.map_err(|e| format!("Ошибка строки БД: {e}"))?;

        let cleaned_proxy = proxy_url
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let proxy_enabled = proxy_enabled_raw && cleaned_proxy.is_some();
        let quota = quota_json
            .as_deref()
            .and_then(|raw| serde_json::from_str::<AccountQuota>(raw).ok())
            .filter(|q| !q.models.is_empty() || q.is_forbidden || q.subscription_tier.is_some());

        let token = decode_token(&token_json);
        result.push(AccountRecord {
            id,
            provider,
            email,
            name,
            avatar_url,
            token,
            created_at,
            last_used,
            status,
            is_active,
            proxy_url: cleaned_proxy,
            proxy_enabled,
            quota,
        });
    }

    Ok(result)
}

pub fn upsert_google_account(
    email: &str,
    name: Option<&str>,
    avatar_url: Option<&str>,
    token: &StoredToken,
) -> Result<AccountRecord, String> {
    let conn = open_accounts_db()?;
    let now = Utc::now().timestamp();
    let token_json =
        encode_token(token)?;

    let existing_id: Option<String> = conn
        .query_row(
            "SELECT id FROM accounts WHERE LOWER(email) = LOWER(?1) AND provider = 'google' LIMIT 1",
            params![email],
            |r| r.get(0),
        )
        .ok();

    let id = if let Some(id) = existing_id {
        conn.execute(
            "UPDATE accounts SET email = ?1, name = COALESCE(?2, name), avatar_url = COALESCE(?3, avatar_url), token_json = ?4, last_used = ?5, status = 'active' WHERE id = ?6",
            params![email, name, avatar_url, token_json, now, id],
        )
        .map_err(|e| format!("Ошибка обновления аккаунта: {e}"))?;
        id
    } else {
        let new_id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO accounts (id, provider, email, name, avatar_url, token_json, created_at, last_used, status, is_active, proxy_enabled)
             VALUES (?1, 'google', ?2, ?3, ?4, ?5, ?6, ?7, 'active', 0, 0)",
            params![new_id, email, name, avatar_url, token_json, now, now],
        )
        .map_err(|e| format!("Ошибка добавления аккаунта: {e}"))?;
        new_id
    };

    let (proxy_url, proxy_enabled_raw, quota_json): (Option<String>, i64, Option<String>) = conn
        .query_row(
            "SELECT proxy_url, COALESCE(proxy_enabled, 0), quota_json FROM accounts WHERE id = ?1",
            params![&id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap_or((None, 0, None));
    let cleaned_proxy = proxy_url
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let quota = quota_json
        .as_deref()
        .and_then(|raw| serde_json::from_str::<AccountQuota>(raw).ok());

    Ok(AccountRecord {
        id,
        provider: "google".to_string(),
        email: email.to_string(),
        name: name.map(|s| s.to_string()),
        avatar_url: avatar_url.map(|s| s.to_string()),
        token: token.clone(),
        created_at: now,
        last_used: now,
        status: "active".to_string(),
        is_active: false,
        proxy_enabled: proxy_enabled_raw != 0 && cleaned_proxy.is_some(),
        proxy_url: cleaned_proxy,
        quota,
    })
}

pub fn update_account_quota(id: &str, quota: &AccountQuota) -> Result<(), String> {
    let conn = open_accounts_db()?;
    let json_str =
        serde_json::to_string(quota).map_err(|e| format!("Ошибка сериализации квоты: {e}"))?;
    conn.execute(
        "UPDATE accounts SET quota_json = ?1 WHERE id = ?2",
        params![json_str, id],
    )
    .map_err(|e| format!("Ошибка сохранения квоты: {e}"))?;
    Ok(())
}

pub fn update_account_proxy(
    id: &str,
    proxy_url: Option<&str>,
    proxy_enabled: bool,
) -> Result<(), String> {
    let conn = open_accounts_db()?;
    let cleaned = proxy_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let enabled_int: i64 = if proxy_enabled && cleaned.is_some() {
        1
    } else {
        0
    };
    conn.execute(
        "UPDATE accounts SET proxy_url = ?1, proxy_enabled = ?2 WHERE id = ?3",
        params![cleaned, enabled_int, id],
    )
    .map_err(|e| format!("Ошибка сохранения прокси аккаунта: {e}"))?;
    Ok(())
}

pub fn update_account_token(
    id: &str,
    token: &StoredToken,
    touch_last_used: bool,
) -> Result<(), String> {
    let conn = open_accounts_db()?;
    let token_json =
        encode_token(token)?;
    if touch_last_used {
        let now = Utc::now().timestamp();
        conn.execute(
            "UPDATE accounts SET token_json = ?1, last_used = ?2 WHERE id = ?3",
            params![token_json, now, id],
        )
        .map_err(|e| format!("Ошибка обновления токена: {e}"))?;
    } else {
        conn.execute(
            "UPDATE accounts SET token_json = ?1 WHERE id = ?2",
            params![token_json, id],
        )
        .map_err(|e| format!("Ошибка обновления токена: {e}"))?;
    }
    Ok(())
}

pub fn delete_account(id: &str) -> Result<(), String> {
    let conn = open_accounts_db()?;
    conn.execute("DELETE FROM accounts WHERE id = ?1", params![id])
        .map_err(|e| format!("Ошибка удаления аккаунта: {e}"))?;
    Ok(())
}

pub fn export_accounts_to_file(path: &Path) -> Result<usize, String> {
    let accounts = list_accounts()?;
    let payload: Vec<Value> = accounts
        .iter()
        .map(|acc| {
            json!({
                "email": acc.email,
                "name": acc.name,
                "avatar_url": acc.avatar_url,
                "provider": acc.provider,
                "refresh_token": acc.token.refresh_token,
                "access_token": acc.token.access_token,
                "expiry_timestamp": acc.token.expiry_timestamp,
                "id_token": acc.token.id_token,
                "project_id": acc.token.project_id,
                "oauth_client_key": acc.token.oauth_client_key,
                "proxy_url": acc.proxy_url,
                "proxy_enabled": acc.proxy_enabled,
                "token": acc.token,
            })
        })
        .collect();

    let wrapper = json!({
        "version": 1,
        "exported_at": Utc::now().to_rfc3339(),
        "accounts": payload,
    });

    let text =
        serde_json::to_string_pretty(&wrapper).map_err(|e| format!("Ошибка экспорта JSON: {e}"))?;
    fs::write(path, text).map_err(|e| format!("Не удалось записать файл: {e}"))?;
    Ok(accounts.len())
}

pub fn import_accounts_from_file(path: &Path) -> Result<usize, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("Не удалось прочитать файл: {e}"))?;
    let val: Value =
        serde_json::from_str(&raw).map_err(|e| format!("Некорректный JSON-файл: {e}"))?;

    let items = if let Some(arr) = val.as_array() {
        arr.clone()
    } else if let Some(arr) = val.get("accounts").and_then(|v| v.as_array()) {
        arr.clone()
    } else {
        return Err("Файл не содержит массив аккаунтов".to_string());
    };

    let mut imported = 0usize;
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };

        let token: StoredToken = if let Some(tok_val) = obj.get("token") {
            serde_json::from_value(tok_val.clone()).unwrap_or_default()
        } else {
            StoredToken {
                access_token: obj
                    .get("access_token")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                refresh_token: obj
                    .get("refresh_token")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                expiry_timestamp: obj
                    .get("expiry_timestamp")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0),
                id_token: obj
                    .get("id_token")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                project_id: obj
                    .get("project_id")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                oauth_client_key: obj
                    .get("oauth_client_key")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                ..Default::default()
            }
        };

        if token.refresh_token.trim().is_empty() {
            continue;
        }

        let email = obj
            .get("email")
            .and_then(|v| v.as_str())
            .or(token.email.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let Some(email) = email else {
            continue;
        };

        let name = obj
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let avatar = obj
            .get("avatar_url")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let saved = upsert_google_account(email, name, avatar, &token)?;
        let imported_proxy = obj
            .get("proxy_url")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let imported_proxy_enabled = obj
            .get("proxy_enabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(imported_proxy.is_some());
        if imported_proxy.is_some() {
            let _ = update_account_proxy(&saved.id, imported_proxy, imported_proxy_enabled);
        }
        imported += 1;
    }

    Ok(imported)
}
