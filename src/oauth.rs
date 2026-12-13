use crate::db::StoredToken;
use chrono::Utc;
use reqwest::blocking::Client;
use serde::Deserialize;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use url::Url;
use uuid::Uuid;

pub const CLIENT_ID: &str =
    "1071006060591-tmhssin2h21lcre235vtolojh4g403ep.apps.googleusercontent.com";
pub const CLIENT_SECRET: &str = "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";
pub const GOOGLE_OAUTH_SCOPE: &str = "openid https://www.googleapis.com/auth/cloud-platform https://www.googleapis.com/auth/userinfo.email https://www.googleapis.com/auth/userinfo.profile https://www.googleapis.com/auth/cclog https://www.googleapis.com/auth/experimentsandconfigs https://www.googleapis.com/auth/aicode";

const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const USERINFO_URL: &str = "https://www.googleapis.com/oauth2/v2/userinfo";

#[derive(Debug, Clone, Deserialize)]
pub struct GoogleTokenResponse {
    pub access_token: String,
    pub expires_in: Option<i64>,
    pub refresh_token: Option<String>,
    pub id_token: Option<String>,
    pub token_type: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GoogleUserInfo {
    pub email: String,
    pub name: Option<String>,
    pub picture: Option<String>,
}

#[derive(Debug, Clone)]
pub struct OAuthLoginResult {
    pub user: GoogleUserInfo,
    pub token: StoredToken,
}

pub fn http_client() -> Result<Client, String> {
    http_client_with_proxy(None)
}

pub fn http_client_with_proxy(proxy_url: Option<&str>) -> Result<Client, String> {
    let mut builder = Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent(concat!("AntManager/", env!("CARGO_PKG_VERSION")));
    if let Some(raw) = proxy_url.map(str::trim).filter(|s| !s.is_empty()) {
        // Тот же разбор, что и при запуске клиента: host:port:логин:пароль, socks5:// и т.д.
        let normalized = crate::runtime::canonical_proxy_url(raw)?;
        let proxy = reqwest::Proxy::all(&normalized).map_err(|e| {
            format!(
                "Некорректный адрес прокси '{}': {e}",
                crate::runtime::mask_proxy_url(raw)
            )
        })?;
        builder = builder.proxy(proxy);
    }
    builder
        .build()
        .map_err(|e| format!("Ошибка инициализации HTTP-клиента: {e}"))
}

pub fn refresh_access_token(refresh_token: &str) -> Result<GoogleTokenResponse, String> {
    refresh_access_token_with_proxy(refresh_token, None)
}

pub fn refresh_access_token_with_proxy(
    refresh_token: &str,
    proxy_url: Option<&str>,
) -> Result<GoogleTokenResponse, String> {
    let client = http_client_with_proxy(proxy_url)?;
    let resp = client
        .post(TOKEN_URL)
        .form(&[
            ("client_id", CLIENT_ID),
            ("client_secret", CLIENT_SECRET),
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
        ])
        .send()
        .map_err(|e| format!("Не удалось обновить токен: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().unwrap_or_default();
        return Err(format!("Google OAuth вернул {status}: {body}"));
    }

    resp.json::<GoogleTokenResponse>()
        .map_err(|e| format!("Ошибка разбора ответа токена: {e}"))
}

pub fn fetch_user_info(access_token: &str) -> Result<GoogleUserInfo, String> {
    fetch_user_info_with_proxy(access_token, None)
}

pub fn fetch_user_info_with_proxy(
    access_token: &str,
    proxy_url: Option<&str>,
) -> Result<GoogleUserInfo, String> {
    let client = http_client_with_proxy(proxy_url)?;
    let resp = client
        .get(USERINFO_URL)
        .bearer_auth(access_token)
        .send()
        .map_err(|e| format!("Не удалось получить профиль Google: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().unwrap_or_default();
        return Err(format!("Google UserInfo вернул {status}: {body}"));
    }

    resp.json::<GoogleUserInfo>()
        .map_err(|e| format!("Ошибка разбора профиля Google: {e}"))
}

fn exchange_code_for_token(code: &str, redirect_uri: &str) -> Result<GoogleTokenResponse, String> {
    let client = http_client()?;
    let resp = client
        .post(TOKEN_URL)
        .form(&[
            ("code", code),
            ("client_id", CLIENT_ID),
            ("client_secret", CLIENT_SECRET),
            ("redirect_uri", redirect_uri),
            ("grant_type", "authorization_code"),
        ])
        .send()
        .map_err(|e| format!("Не удалось обменять код авторизации: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().unwrap_or_default();
        return Err(format!("Ошибка обмена токена ({status}): {body}"));
    }

    resp.json::<GoogleTokenResponse>()
        .map_err(|e| format!("Ошибка разбора токена: {e}"))
}

fn send_html_response(stream: &mut std::net::TcpStream, status: &str, title: &str, body_msg: &str) {
    let html = format!(
        "<!doctype html><html lang=\"ru\"><head><meta charset=\"utf-8\"><title>{title}</title>\
        <style>body{{font-family:Segoe UI,sans-serif;background:#0f172a;color:#f8fafc;display:flex;align-items:center;justify-content:center;height:100vh;margin:0}}\
        .card{{background:#1e293b;border:1px solid #334155;border-radius:12px;padding:28px 36px;max-width:440px;text-align:center}}\
        h1{{margin:0 0 12px;font-size:20px}}p{{margin:0;color:#cbd5e1;font-size:14px}}</style></head>\
        <body><div class=\"card\"><h1>{title}</h1><p>{body_msg}</p></div></body></html>"
    );
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        html.len(),
        html
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

pub fn start_google_oauth_login(cancel_flag: Arc<AtomicBool>) -> Result<OAuthLoginResult, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Не удалось открыть локальный порт OAuth: {e}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("Ошибка настройки сокета: {e}"))?;

    let port = listener
        .local_addr()
        .map_err(|e| format!("Ошибка адреса сокета: {e}"))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}/oauth-callback");
    let state = Uuid::new_v4().to_string().replace('-', "");

    let mut auth_url = Url::parse(AUTH_URL).map_err(|e| e.to_string())?;
    auth_url
        .query_pairs_mut()
        .append_pair("client_id", CLIENT_ID)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", GOOGLE_OAUTH_SCOPE)
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent")
        .append_pair("state", &state);

    open::that(auth_url.as_str())
        .map_err(|e| format!("Не удалось открыть браузер для входа в Google: {e}"))?;

    let deadline = Instant::now() + Duration::from_secs(300);
    let mut auth_code: Option<String> = None;

    while Instant::now() < deadline {
        if cancel_flag.load(Ordering::Relaxed) {
            return Err("Авторизация отменена пользователем".to_string());
        }

        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                let mut buf = [0u8; 8192];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let path = first_line.split_whitespace().nth(1).unwrap_or("/");

                if !path.starts_with("/oauth-callback") {
                    send_html_response(&mut stream, "404 Not Found", "404", "Страница не найдена");
                    continue;
                }

                let full = format!("http://127.0.0.1:{port}{path}");
                if let Ok(parsed) = Url::parse(&full) {
                    let mut code_param = None;
                    let mut state_param = None;
                    let mut error_param = None;

                    for (k, v) in parsed.query_pairs() {
                        match k.as_ref() {
                            "code" => code_param = Some(v.to_string()),
                            "state" => state_param = Some(v.to_string()),
                            "error" => error_param = Some(v.to_string()),
                            _ => {}
                        }
                    }

                    if let Some(err) = error_param {
                        send_html_response(
                            &mut stream,
                            "400 Bad Request",
                            "Авторизация не выполнена",
                            "Вход через Google был отклонён. Закройте вкладку и попробуйте снова.",
                        );
                        return Err(format!("Google OAuth вернул ошибку: {err}"));
                    }

                    if state_param.as_deref() != Some(&state) {
                        send_html_response(
                            &mut stream,
                            "400 Bad Request",
                            "Неверный параметр state",
                            "Попробуйте повторить вход из Ant Manager.",
                        );
                        continue;
                    }

                    if let Some(code) = code_param {
                        send_html_response(
                            &mut stream,
                            "200 OK",
                            "Вход выполнен!",
                            "Аккаунт добавляется в Ant Manager. Можете закрыть эту вкладку.",
                        );
                        auth_code = Some(code);
                        break;
                    }
                }
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(120));
            }
            Err(e) => return Err(format!("Ошибка ожидания ответа OAuth: {e}")),
        }
    }

    let code = auth_code.ok_or_else(|| "Истекло время ожидания авторизации Google".to_string())?;
    let tok_resp = exchange_code_for_token(&code, &redirect_uri)?;
    let refresh_token = tok_resp
        .refresh_token
        .clone()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            "Google не вернул refresh_token. Попробуйте войти ещё раз или отозвать доступ приложения в настройках Google.".to_string()
        })?;

    let user = fetch_user_info(&tok_resp.access_token)?;
    let expires_in = tok_resp.expires_in.unwrap_or(3600);
    let now = Utc::now().timestamp();

    let token = StoredToken {
        access_token: tok_resp.access_token,
        refresh_token,
        expires_in: Some(expires_in),
        expiry_timestamp: now + expires_in,
        token_type: tok_resp.token_type.or_else(|| Some("Bearer".to_string())),
        email: Some(user.email.clone()),
        project_id: None,
        id_token: tok_resp.id_token,
        oauth_client_key: Some("antigravity_enterprise".to_string()),
        is_gcp_tos: Some(false),
    };

    Ok(OAuthLoginResult { user, token })
}
