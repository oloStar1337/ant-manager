use crate::db::{
    update_account_quota, update_account_token, AccountQuota, AccountRecord, ModelQuota,
    QuotaBucket, QuotaGroup,
};
use crate::oauth::{http_client_with_proxy, refresh_access_token_with_proxy};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;

const CLIENT_UA: &str = "antigravity/cli/2.37.0 windows/amd64";
const HUB_UA: &str = "antigravity/hub/2.37.0 (aidev_client; os_type=windows; arch=amd64)";

const LOAD_PROJECT_ENDPOINTS: &[&str] = &[
    "https://daily-cloudcode-pa.googleapis.com/v1internal:loadCodeAssist",
    "https://daily-cloudcode-pa.sandbox.googleapis.com/v1internal:loadCodeAssist",
    "https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist",
];

const QUOTA_API_ENDPOINTS: &[&str] = &[
    "https://daily-cloudcode-pa.googleapis.com/v1internal:fetchAvailableModels",
    "https://daily-cloudcode-pa.sandbox.googleapis.com/v1internal:fetchAvailableModels",
    "https://cloudcode-pa.googleapis.com/v1internal:fetchAvailableModels",
];

const QUOTA_SUMMARY_ENDPOINTS: &[&str] = &[
    "https://daily-cloudcode-pa.googleapis.com/v1internal:retrieveUserQuotaSummary",
    "https://daily-cloudcode-pa.sandbox.googleapis.com/v1internal:retrieveUserQuotaSummary",
    "https://cloudcode-pa.googleapis.com/v1internal:retrieveUserQuotaSummary",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowLimitView {
    pub percentage: u8,
    pub reset_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageGroupView {
    pub title: String,
    pub weekly: Option<WindowLimitView>,
    pub five_hour: Option<WindowLimitView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionSummary {
    pub tier_badge: String,
    pub models_badge: String,
    pub is_restricted: bool,
    pub is_paid_full: bool,
    pub model_count: usize,
}

fn is_tracked_model(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("gemini")
        || lower.starts_with("claude")
        || lower.starts_with("gpt")
        || lower.starts_with("image")
        || lower.starts_with("imagen")
}

pub fn normalize_tier_label(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.contains("ultra") {
        "Ultra".to_string()
    } else if lower.contains("student") || lower.contains("edu") {
        "Student".to_string()
    } else if lower.contains("pro") || lower.contains("standard") || lower.contains("paid") {
        "Pro".to_string()
    } else if lower.contains("enterprise") {
        "Enterprise".to_string()
    } else if lower.contains("free") || lower.contains("legacy") {
        "Free".to_string()
    } else {
        raw.trim().to_string()
    }
}

pub fn classify_subscription(quota: &AccountQuota) -> Option<SubscriptionSummary> {
    let tier_raw = quota.subscription_tier.as_deref().unwrap_or("").trim();
    if tier_raw.is_empty() && quota.models.is_empty() {
        return None;
    }

    let model_count = quota.models.len();
    let has_claude_or_gpt = quota.models.keys().any(|m| {
        let l = m.to_ascii_lowercase();
        l.starts_with("claude") || l.starts_with("gpt")
    }) || quota.quota_groups.iter().any(|g| {
        let l = g.display_name.to_ascii_lowercase();
        (l.contains("claude") || l.contains("gpt")) && !g.buckets.is_empty()
    });

    let norm = normalize_tier_label(tier_raw);
    match norm.as_str() {
        "Ultra" => Some(SubscriptionSummary {
            tier_badge: "Ultra (Полная)".to_string(),
            models_badge: format!("Все модели ({model_count})"),
            is_restricted: false,
            is_paid_full: true,
            model_count,
        }),
        "Student" => Some(SubscriptionSummary {
            tier_badge: "Студенческая".to_string(),
            models_badge: if has_claude_or_gpt {
                format!("Все модели ({model_count})")
            } else {
                format!("Только Gemini ({model_count})")
            },
            is_restricted: !has_claude_or_gpt,
            is_paid_full: false,
            model_count,
        }),
        "Pro" => {
            if model_count > 0 && !has_claude_or_gpt {
                Some(SubscriptionSummary {
                    tier_badge: "Pro (Студ. / огр.)".to_string(),
                    models_badge: format!("Только Gemini ({model_count})"),
                    is_restricted: true,
                    is_paid_full: false,
                    model_count,
                })
            } else {
                Some(SubscriptionSummary {
                    tier_badge: "Pro (Платная)".to_string(),
                    models_badge: if model_count > 0 {
                        format!("Все модели ({model_count})")
                    } else {
                        "Все модели".to_string()
                    },
                    is_restricted: false,
                    is_paid_full: true,
                    model_count,
                })
            }
        }
        "Enterprise" => Some(SubscriptionSummary {
            tier_badge: "Enterprise".to_string(),
            models_badge: format!("Модели ({model_count})"),
            is_restricted: !has_claude_or_gpt && model_count > 0,
            is_paid_full: true,
            model_count,
        }),
        "Free" => Some(SubscriptionSummary {
            tier_badge: "Free".to_string(),
            models_badge: if model_count > 0 {
                format!("Ограниченные ({model_count})")
            } else {
                "Базовый доступ".to_string()
            },
            is_restricted: true,
            is_paid_full: false,
            model_count,
        }),
        other => {
            let label = if other.is_empty() {
                if has_claude_or_gpt {
                    "Pro (Платная)"
                } else {
                    "Ограниченная"
                }
            } else {
                other
            };
            Some(SubscriptionSummary {
                tier_badge: label.to_string(),
                models_badge: if has_claude_or_gpt {
                    format!("Все модели ({model_count})")
                } else {
                    format!("Только Gemini ({model_count})")
                },
                is_restricted: !has_claude_or_gpt,
                is_paid_full: has_claude_or_gpt,
                model_count,
            })
        }
    }
}

fn extract_tier_from_load_response(data: &Value) -> Option<String> {
    let candidates = [
        data.pointer("/paidTier/id").and_then(|v| v.as_str()),
        data.pointer("/paidTier/name").and_then(|v| v.as_str()),
        data.pointer("/currentTier/id").and_then(|v| v.as_str()),
        data.pointer("/currentTier/name").and_then(|v| v.as_str()),
    ];
    for c in candidates.into_iter().flatten() {
        let trimmed = c.trim();
        if !trimmed.is_empty() {
            return Some(normalize_tier_label(trimmed));
        }
    }
    None
}

fn fetch_project_context(
    access_token: &str,
    proxy_url: Option<&str>,
) -> (Option<String>, Option<String>) {
    let Ok(client) = http_client_with_proxy(proxy_url) else {
        return (None, None);
    };
    let body = json!({ "metadata": { "ideType": "ANTIGRAVITY" } });

    for endpoint in LOAD_PROJECT_ENDPOINTS {
        let resp = client
            .post(*endpoint)
            .header("Authorization", format!("Bearer {access_token}"))
            .header("User-Agent", CLIENT_UA)
            .header("Content-Type", "application/json")
            .json(&body)
            .send();

        if let Ok(r) = resp {
            if r.status().is_success() {
                if let Ok(val) = r.json::<Value>() {
                    let project_id = val
                        .get("cloudaicompanionProject")
                        .and_then(|v| v.as_str())
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());
                    let tier = extract_tier_from_load_response(&val);
                    return (project_id, tier);
                }
            }
        }
    }

    (None, None)
}

pub fn parse_quota_summary_json(data: &Value) -> Vec<QuotaGroup> {
    let Some(groups) = data.get("groups").and_then(|v| v.as_array()) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for g in groups {
        let display_name = g
            .get("displayName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let description = g
            .get("description")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        let mut buckets = Vec::new();
        if let Some(arr) = g.get("buckets").and_then(|v| v.as_array()) {
            for b in arr {
                let Some(frac) = b.get("remainingFraction").and_then(|v| v.as_f64()) else {
                    continue;
                };
                buckets.push(QuotaBucket {
                    bucket_id: b
                        .get("bucketId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    window: b
                        .get("window")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    remaining_fraction: frac.clamp(0.0, 1.0),
                    reset_time: b
                        .get("resetTime")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    display_name: b
                        .get("displayName")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                    description: b
                        .get("description")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                });
            }
        }

        if !display_name.is_empty() || !buckets.is_empty() {
            out.push(QuotaGroup {
                display_name,
                description,
                buckets,
            });
        }
    }

    out
}

fn fetch_quota_summary(
    access_token: &str,
    project_id: Option<&str>,
    proxy_url: Option<&str>,
) -> Vec<QuotaGroup> {
    let Ok(client) = http_client_with_proxy(proxy_url) else {
        return Vec::new();
    };
    let mut current_project = project_id.map(str::to_string);

    for endpoint in QUOTA_SUMMARY_ENDPOINTS {
        let mut retried = false;
        loop {
            let payload = match &current_project {
                Some(p) if !p.trim().is_empty() => json!({ "project": p.trim() }),
                _ => json!({}),
            };

            let resp = client
                .post(*endpoint)
                .header("Authorization", format!("Bearer {access_token}"))
                .header("User-Agent", HUB_UA)
                .header("Content-Type", "application/json")
                .json(&payload)
                .send();

            match resp {
                Ok(r) if r.status().is_success() => {
                    if let Ok(val) = r.json::<Value>() {
                        let groups = parse_quota_summary_json(&val);
                        if !groups.is_empty() {
                            return groups;
                        }
                    }
                    break;
                }
                Ok(r) if r.status().as_u16() == 403 && current_project.is_some() && !retried => {
                    current_project = None;
                    retried = true;
                    continue;
                }
                _ => break,
            }
        }
    }

    Vec::new()
}

pub fn parse_models_quota_json(
    data: &Value,
    subscription_tier: Option<String>,
) -> Option<AccountQuota> {
    let models_obj = data.get("models")?.as_object()?;
    let mut models = HashMap::new();

    for (model_name, info) in models_obj {
        if !is_tracked_model(model_name) {
            continue;
        }
        let Some(qinfo) = info.get("quotaInfo").and_then(|v| v.as_object()) else {
            continue;
        };
        let fraction = qinfo
            .get("remainingFraction")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        let percentage = (fraction * 100.0).floor() as u8;
        let reset_time = qinfo
            .get("resetTime")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let display_name = info
            .get("displayName")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        models.insert(
            model_name.clone(),
            ModelQuota {
                percentage,
                reset_time,
                display_name,
            },
        );
    }

    Some(AccountQuota {
        models,
        quota_groups: Vec::new(),
        subscription_tier,
        is_forbidden: false,
        updated_at: Some(Utc::now().timestamp()),
    })
}

pub fn fetch_account_quota(
    account: &mut AccountRecord,
    fallback_proxy: Option<&str>,
) -> Result<AccountQuota, String> {
    let effective_proxy = account
        .active_proxy_url()
        .map(str::to_string)
        .or_else(|| fallback_proxy.map(str::to_string));

    let now = Utc::now().timestamp();
    let exp = if account.token.expiry_timestamp > 10_000_000_000 {
        account.token.expiry_timestamp / 1000
    } else {
        account.token.expiry_timestamp
    };

    if account.token.access_token.trim().is_empty() || exp <= now + 300 {
        let refreshed = refresh_access_token_with_proxy(
            &account.token.refresh_token,
            effective_proxy.as_deref(),
        )?;
        let expires_in = refreshed.expires_in.unwrap_or(3600);
        account.token.access_token = refreshed.access_token;
        if let Some(id_tok) = refreshed.id_token {
            account.token.id_token = Some(id_tok);
        }
        account.token.expires_in = Some(expires_in);
        account.token.expiry_timestamp = now + expires_in;
        let _ = update_account_token(&account.id, &account.token, false);
    }

    let (fetched_project, tier) =
        fetch_project_context(&account.token.access_token, effective_proxy.as_deref());
    let project_id = fetched_project.or_else(|| account.token.project_id.clone());

    let client = http_client_with_proxy(effective_proxy.as_deref())?;
    let mut current_project = project_id;
    let mut last_err = "Не удалось получить лимиты аккаунта".to_string();

    for endpoint in QUOTA_API_ENDPOINTS {
        let mut retried_without_project = false;
        loop {
            let payload = match &current_project {
                Some(p) if !p.trim().is_empty() => json!({ "project": p.trim() }),
                _ => json!({}),
            };

            let resp = client
                .post(*endpoint)
                .header(
                    "Authorization",
                    format!("Bearer {}", account.token.access_token),
                )
                .header("User-Agent", CLIENT_UA)
                .header("Content-Type", "application/json")
                .json(&payload)
                .send();

            match resp {
                Ok(r) if r.status().is_success() => {
                    if let Ok(val) = r.json::<Value>() {
                        if let Some(mut quota) = parse_models_quota_json(&val, tier.clone()) {
                            quota.quota_groups = fetch_quota_summary(
                                &account.token.access_token,
                                current_project.as_deref(),
                                effective_proxy.as_deref(),
                            );
                            let _ = update_account_quota(&account.id, &quota);
                            return Ok(quota);
                        }
                        last_err = "Пустой или некорректный ответ API квот".to_string();
                        break;
                    } else {
                        last_err = "Ошибка разбора JSON ответа API квот".to_string();
                        break;
                    }
                }
                Ok(r) => {
                    let status = r.status().as_u16();
                    let body = r.text().unwrap_or_default();
                    if status == 403 && current_project.is_some() && !retried_without_project {
                        current_project = None;
                        retried_without_project = true;
                        continue;
                    }
                    if status == 403 {
                        let forbidden = AccountQuota {
                            models: HashMap::new(),
                            quota_groups: Vec::new(),
                            subscription_tier: tier.clone(),
                            is_forbidden: true,
                            updated_at: Some(Utc::now().timestamp()),
                        };
                        let _ = update_account_quota(&account.id, &forbidden);
                        return Ok(forbidden);
                    }
                    if status == 401 {
                        return Err("Токен истёк (401) — обновите токен аккаунта".to_string());
                    }
                    last_err = format!(
                        "HTTP {status}: {}",
                        body.chars().take(120).collect::<String>()
                    );
                    break;
                }
                Err(e) => {
                    last_err = format!("Ошибка сети: {e}");
                    break;
                }
            }
        }
    }

    Err(last_err)
}

pub fn format_reset_countdown(reset_time: &str, now: DateTime<Utc>) -> Option<String> {
    let trimmed = reset_time.trim();
    if trimmed.is_empty() {
        return None;
    }
    let dt = DateTime::parse_from_rfc3339(trimmed)
        .ok()?
        .with_timezone(&Utc);
    let secs = (dt - now).num_seconds();
    if secs <= 0 {
        return Some("скоро".to_string());
    }
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3600;
    let mins = (secs % 3600) / 60;

    if days > 0 {
        Some(format!("{days}д {hours}ч"))
    } else if hours > 0 {
        Some(format!("{hours}ч {mins}м"))
    } else {
        Some(format!("{}м", mins.max(1)))
    }
}

fn is_weekly_bucket(bucket: &QuotaBucket) -> bool {
    let combined = format!(
        "{} {} {}",
        bucket.window,
        bucket.bucket_id,
        bucket.display_name.as_deref().unwrap_or("")
    )
    .to_ascii_lowercase();
    combined.contains("week") || combined.contains("7d")
}

fn translate_group_title(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.contains("claude") && lower.contains("gpt") {
        "Claude и GPT".to_string()
    } else if lower.contains("gemini") && lower.contains("flash") {
        "Gemini Flash".to_string()
    } else if lower.contains("gemini") {
        "Gemini модели".to_string()
    } else if lower.is_empty() {
        "Модели".to_string()
    } else {
        raw.trim().to_string()
    }
}

pub fn build_usage_groups(quota: &AccountQuota) -> Vec<UsageGroupView> {
    let now = Utc::now();

    if !quota.quota_groups.is_empty() {
        let mut views = Vec::new();
        for g in &quota.quota_groups {
            if g.buckets.is_empty() {
                continue;
            }
            let mut weekly: Option<WindowLimitView> = None;
            let mut five_hour: Option<WindowLimitView> = None;

            for b in &g.buckets {
                let pct = (b.remaining_fraction.clamp(0.0, 1.0) * 100.0).round() as u8;
                let reset = format_reset_countdown(&b.reset_time, now);
                let view = WindowLimitView {
                    percentage: pct,
                    reset_label: reset,
                };
                if is_weekly_bucket(b) {
                    weekly = Some(view);
                } else {
                    five_hour = Some(view);
                }
            }

            if weekly.is_some() || five_hour.is_some() {
                views.push(UsageGroupView {
                    title: translate_group_title(&g.display_name),
                    weekly,
                    five_hour,
                });
            }
        }
        if !views.is_empty() {
            return views;
        }
    }

    // Fallback from per-model 5h data if retrieveUserQuotaSummary returned empty
    let mut gemini_min: Option<(u8, Option<String>)> = None;
    let mut claude_gpt_min: Option<(u8, Option<String>)> = None;

    for (name, info) in &quota.models {
        let lower = name.to_ascii_lowercase();
        let reset = format_reset_countdown(&info.reset_time, now);
        let slot = if lower.starts_with("claude") || lower.starts_with("gpt") {
            &mut claude_gpt_min
        } else if lower.starts_with("gemini") {
            &mut gemini_min
        } else {
            continue;
        };

        match slot {
            Some((min_pct, cur_reset)) => {
                if info.percentage < *min_pct {
                    *min_pct = info.percentage;
                    if reset.is_some() {
                        *cur_reset = reset;
                    }
                } else if cur_reset.is_none() && reset.is_some() {
                    *cur_reset = reset;
                }
            }
            None => *slot = Some((info.percentage, reset)),
        }
    }

    let mut fallback = Vec::new();
    if let Some((pct, reset)) = gemini_min {
        fallback.push(UsageGroupView {
            title: "Gemini модели".to_string(),
            weekly: None,
            five_hour: Some(WindowLimitView {
                percentage: pct,
                reset_label: reset,
            }),
        });
    }
    if let Some((pct, reset)) = claude_gpt_min {
        fallback.push(UsageGroupView {
            title: "Claude и GPT".to_string(),
            weekly: None,
            five_hour: Some(WindowLimitView {
                percentage: pct,
                reset_label: reset,
            }),
        });
    }
    fallback
}

// ----------------------------------------------------------------------------
// Автосмена аккаунта: остаток квоты по семействам моделей
// ----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModelFamily {
    Gemini,
    ClaudeGpt,
}

impl ModelFamily {
    pub fn label_for(self, lang: crate::i18n::Lang) -> &'static str {
        match self {
            ModelFamily::Gemini => "Gemini",
            ModelFamily::ClaudeGpt => crate::i18n::tr(lang, "Claude и GPT", "Claude & GPT"),
        }
    }
}

/// Порог исчерпания по умолчанию в старых юнит-тестах.
#[cfg(test)]
pub const EXHAUSTED_PCT: u8 = 1;
/// Минимальный остаток, при котором аккаунт годится как замена.
pub const MIN_CANDIDATE_PCT: u8 = 10;

fn classify_family(name: &str) -> Option<ModelFamily> {
    let lower = name.to_ascii_lowercase();
    if lower.contains("claude") || lower.contains("gpt") {
        Some(ModelFamily::ClaudeGpt)
    } else if lower.contains("gemini") {
        Some(ModelFamily::Gemini)
    } else {
        None
    }
}

/// Время сброса уже прошло: лимит восстановился, даже если данные старые.
fn reset_passed(reset_time: &str, now: DateTime<Utc>) -> bool {
    DateTime::parse_from_rfc3339(reset_time.trim())
        .map(|dt| dt.with_timezone(&Utc) <= now)
        .unwrap_or(false)
}

/// Минимальный остаток (в %) по каждому семейству моделей с учётом
/// и недельного, и 5-часового окна.
pub fn family_remaining(quota: &AccountQuota, now: DateTime<Utc>) -> HashMap<ModelFamily, u8> {
    let mut out: HashMap<ModelFamily, u8> = HashMap::new();
    let mut put = |fam: ModelFamily, pct: u8| {
        let e = out.entry(fam).or_insert(pct);
        if pct < *e {
            *e = pct;
        }
    };

    let mut from_groups = false;
    for g in &quota.quota_groups {
        let Some(fam) = classify_family(&g.display_name) else {
            continue;
        };
        for b in &g.buckets {
            from_groups = true;
            let pct = if reset_passed(&b.reset_time, now) {
                100
            } else {
                (b.remaining_fraction.clamp(0.0, 1.0) * 100.0).round() as u8
            };
            put(fam, pct);
        }
    }

    if !from_groups {
        for (name, info) in &quota.models {
            let Some(fam) = classify_family(name) else {
                continue;
            };
            let pct = if reset_passed(&info.reset_time, now) {
                100
            } else {
                info.percentage
            };
            put(fam, pct);
        }
    }

    if quota.is_forbidden {
        for v in out.values_mut() {
            *v = 0;
        }
    }
    out
}

/// Минимальный запас квоты у кандидата: порог + 10% (но не ниже `MIN_CANDIDATE_PCT`),
/// чтобы не переключаться на аккаунт, который сразу снова пробьёт порог.
pub fn min_candidate_pct(threshold_pct: u8) -> u8 {
    threshold_pct.saturating_add(10).min(100).max(MIN_CANDIDATE_PCT)
}

/// Исчерпанные семейства среди отслеживаемых (`watch` пустой = все),
/// остаток которых не превышает `threshold_pct`.
pub fn exhausted_families(
    quota: &AccountQuota,
    watch: &[ModelFamily],
    threshold_pct: u8,
    now: DateTime<Utc>,
) -> Vec<ModelFamily> {
    let mut v: Vec<ModelFamily> = family_remaining(quota, now)
        .into_iter()
        .filter(|(f, pct)| (watch.is_empty() || watch.contains(f)) && *pct <= threshold_pct)
        .map(|(f, _)| f)
        .collect();
    v.sort_by_key(|f| *f as u8);
    v
}

/// Оценка кандидата: сумма остатков по нужным семействам, если по каждому
/// осталось не меньше `min_candidate_pct(threshold_pct)` и среди отслеживаемых
/// семейств `watch` нет уже достигших `threshold_pct` (чтобы не было пинг-понга).
pub fn candidate_score(
    quota: &AccountQuota,
    needed: &[ModelFamily],
    watch: &[ModelFamily],
    threshold_pct: u8,
    now: DateTime<Utc>,
) -> Option<u32> {
    if quota.is_forbidden || needed.is_empty() {
        return None;
    }
    if !exhausted_families(quota, watch, threshold_pct, now).is_empty() {
        return None;
    }
    let min_cand = min_candidate_pct(threshold_pct);
    let rem = family_remaining(quota, now);
    let mut score = 0u32;
    for f in needed {
        let pct = *rem.get(f)?;
        if pct < min_cand {
            return None;
        }
        score += pct as u32;
    }
    Some(score)
}

pub fn account_overall_quota(quota: &AccountQuota) -> Option<u8> {
    if quota.is_forbidden {
        return Some(0);
    }
    let groups = build_usage_groups(quota);
    if groups.is_empty() {
        return None;
    }
    let mut sum = 0u32;
    let mut count = 0u32;
    for g in &groups {
        let min_pct = match (&g.weekly, &g.five_hour) {
            (Some(w), Some(h)) => w.percentage.min(h.percentage),
            (Some(w), None) => w.percentage,
            (None, Some(h)) => h.percentage,
            (None, None) => continue,
        };
        sum += min_pct as u32;
        count += 1;
    }
    if count == 0 {
        None
    } else {
        Some((sum / count) as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_weekly_and_5h_quota_summary() {
        let raw = json!({
            "groups": [
                {
                    "displayName": "Gemini Models",
                    "buckets": [
                        { "bucketId": "gemini_weekly", "window": "WEEKLY", "remainingFraction": 0.88, "resetTime": "2099-01-08T00:00:00Z" },
                        { "bucketId": "gemini_5h", "window": "FIVE_HOURS", "remainingFraction": 0.56, "resetTime": "2099-01-01T04:00:00Z" }
                    ]
                },
                {
                    "displayName": "Claude and GPT models",
                    "buckets": [
                        { "bucketId": "3p_weekly", "window": "WEEKLY", "remainingFraction": 1.0, "resetTime": "" },
                        { "bucketId": "3p_5h", "window": "FIVE_HOURS", "remainingFraction": 1.0, "resetTime": "" }
                    ]
                }
            ]
        });

        let groups = parse_quota_summary_json(&raw);
        assert_eq!(groups.len(), 2);

        let quota = AccountQuota {
            models: HashMap::new(),
            quota_groups: groups,
            subscription_tier: Some("Pro".into()),
            is_forbidden: false,
            updated_at: None,
        };
        let views = build_usage_groups(&quota);
        assert_eq!(views.len(), 2);
        assert_eq!(views[0].title, "Gemini модели");
        assert_eq!(views[0].weekly.as_ref().unwrap().percentage, 88);
        assert_eq!(views[0].five_hour.as_ref().unwrap().percentage, 56);
        assert_eq!(views[1].title, "Claude и GPT");
        assert_eq!(views[1].weekly.as_ref().unwrap().percentage, 100);
        assert_eq!(views[1].five_hour.as_ref().unwrap().percentage, 100);
    }

    #[test]
    fn distinguishes_student_pro_from_paid_pro() {
        let mut student_models = HashMap::new();
        student_models.insert("gemini-4-hydrogen-medium".into(), ModelQuota::default());
        student_models.insert("gemini-2.5-flash".into(), ModelQuota::default());
        let student_q = AccountQuota {
            models: student_models,
            quota_groups: Vec::new(),
            subscription_tier: Some("Pro".into()),
            is_forbidden: false,
            updated_at: None,
        };
        let s = classify_subscription(&student_q).unwrap();
        assert!(s.is_restricted);
        assert!(!s.is_paid_full);
        assert!(s.tier_badge.contains("Студ"));

        let mut paid_models = HashMap::new();
        paid_models.insert("gemini-4-neon-high".into(), ModelQuota::default());
        paid_models.insert("claude-opus-5-5-high".into(), ModelQuota::default());
        let paid_q = AccountQuota {
            models: paid_models,
            quota_groups: Vec::new(),
            subscription_tier: Some("Pro".into()),
            is_forbidden: false,
            updated_at: None,
        };
        let p = classify_subscription(&paid_q).unwrap();
        assert!(!p.is_restricted);
        assert!(p.is_paid_full);
        assert!(p.tier_badge.contains("Платная"));
    }

    #[test]
    fn formats_reset_countdown() {
        let now = DateTime::parse_from_rfc3339("2026-12-04T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            format_reset_countdown("2026-12-04T04:15:00Z", now).as_deref(),
            Some("4ч 15м")
        );
        assert_eq!(
            format_reset_countdown("2026-12-06T03:00:00Z", now).as_deref(),
            Some("2д 3ч")
        );
    }

    fn bucket(window: &str, frac: f64, reset: &str) -> QuotaBucket {
        QuotaBucket {
            bucket_id: window.to_ascii_lowercase(),
            window: window.to_string(),
            remaining_fraction: frac,
            reset_time: reset.to_string(),
            display_name: None,
            description: None,
        }
    }

    fn quota_with(gemini: (f64, f64), claude: (f64, f64)) -> AccountQuota {
        let far = "2099-01-01T00:00:00Z";
        AccountQuota {
            quota_groups: vec![
                QuotaGroup {
                    display_name: "Gemini Models".into(),
                    description: None,
                    buckets: vec![bucket("WEEKLY", gemini.0, far), bucket("FIVE_HOURS", gemini.1, far)],
                },
                QuotaGroup {
                    display_name: "Claude and GPT models".into(),
                    description: None,
                    buckets: vec![bucket("WEEKLY", claude.0, far), bucket("FIVE_HOURS", claude.1, far)],
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn detects_exhausted_family_by_min_window() {
        let now = Utc::now();
        let q = quota_with((0.9, 0.0), (1.0, 1.0));
        assert_eq!(
            exhausted_families(&q, &[], EXHAUSTED_PCT, now),
            vec![ModelFamily::Gemini]
        );
        assert!(exhausted_families(&q, &[ModelFamily::ClaudeGpt], EXHAUSTED_PCT, now).is_empty());
    }

    #[test]
    fn passed_reset_counts_as_restored() {
        let now = Utc::now();
        let mut q = quota_with((1.0, 0.0), (1.0, 1.0));
        q.quota_groups[0].buckets[1].reset_time = "2000-01-01T00:00:00Z".into();
        assert!(exhausted_families(&q, &[], EXHAUSTED_PCT, now).is_empty());
    }

    #[test]
    fn candidate_needs_min_remaining() {
        let now = Utc::now();
        let good = quota_with((0.5, 0.8), (0.05, 0.05));
        let bad = quota_with((0.05, 0.8), (1.0, 1.0));
        assert_eq!(
            candidate_score(&good, &[ModelFamily::Gemini], &[], EXHAUSTED_PCT, now),
            Some(50)
        );
        assert_eq!(
            candidate_score(&bad, &[ModelFamily::Gemini], &[], EXHAUSTED_PCT, now),
            None
        );
        assert_eq!(
            candidate_score(&good, &[ModelFamily::ClaudeGpt], &[], EXHAUSTED_PCT, now),
            None
        );
    }

    #[test]
    fn candidate_rejects_ping_pong_when_other_watched_family_exhausted() {
        let now = Utc::now();
        // Кандидат с Gemini 95%, но Claude 0%
        let split = quota_with((0.95, 0.95), (0.0, 1.0));
        assert_eq!(
            candidate_score(&split, &[ModelFamily::Gemini], &[], EXHAUSTED_PCT, now),
            None
        );
        assert_eq!(
            candidate_score(
                &split,
                &[ModelFamily::Gemini],
                &[ModelFamily::Gemini],
                EXHAUSTED_PCT,
                now
            ),
            Some(95)
        );

        // Ограниченная подписка только с Gemini 90% (без Claude) не блокируется при watch = all
        let mut gem_only = quota_with((0.90, 0.95), (1.0, 1.0));
        gem_only.quota_groups.truncate(1);
        gem_only
            .models
            .retain(|k, _| k.to_ascii_lowercase().contains("gemini"));
        assert_eq!(
            candidate_score(&gem_only, &[ModelFamily::Gemini], &[], EXHAUSTED_PCT, now),
            Some(90)
        );
    }

    #[test]
    fn custom_threshold_triggers_and_enforces_candidate_buffer() {
        let now = Utc::now();
        let at_5 = quota_with((0.05, 0.9), (1.0, 1.0));
        let at_6 = quota_with((0.06, 0.9), (1.0, 1.0));
        assert_eq!(
            exhausted_families(&at_5, &[ModelFamily::Gemini], 5, now),
            vec![ModelFamily::Gemini]
        );
        assert!(exhausted_families(&at_6, &[ModelFamily::Gemini], 5, now).is_empty());

        // При пороге 5% кандидат должен иметь >= 15% (threshold + 10%)
        let borderline = quota_with((0.14, 0.9), (1.0, 1.0));
        let strong = quota_with((0.15, 0.9), (1.0, 1.0));
        assert_eq!(
            candidate_score(&borderline, &[ModelFamily::Gemini], &[ModelFamily::Gemini], 5, now),
            None
        );
        assert_eq!(
            candidate_score(&strong, &[ModelFamily::Gemini], &[ModelFamily::Gemini], 5, now),
            Some(15)
        );

        // При пороге 15% кандидат должен иметь >= 25%
        let at_24 = quota_with((0.24, 0.9), (1.0, 1.0));
        let at_25 = quota_with((0.25, 0.9), (1.0, 1.0));
        assert_eq!(
            candidate_score(&at_24, &[ModelFamily::Gemini], &[ModelFamily::Gemini], 15, now),
            None
        );
        assert_eq!(
            candidate_score(&at_25, &[ModelFamily::Gemini], &[ModelFamily::Gemini], 15, now),
            Some(25)
        );
    }
}
