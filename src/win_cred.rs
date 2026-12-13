use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const WINDOWS_CREDENTIAL_TARGET: &str = "gemini:antigravity";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCredToken {
    pub refresh_token: String,
    pub access_token: Option<String>,
    pub id_token: Option<String>,
    pub email: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CredentialInput {
    pub access_token: String,
    pub refresh_token: String,
    pub id_token: Option<String>,
    pub project_id: Option<String>,
    pub expiry_timestamp: i64,
}

fn format_expiry_iso(expiry_timestamp: i64) -> String {
    let secs = if expiry_timestamp > 10_000_000_000 {
        expiry_timestamp / 1000
    } else {
        expiry_timestamp
    };
    let dt = DateTime::<Utc>::from_timestamp(secs, 0).unwrap_or_else(Utc::now);
    dt.format("%Y-%m-%dT%H:%M:%S.000000Z").to_string()
}

pub fn build_antigravity_credential_payload(token: &CredentialInput) -> String {
    let mut inner = serde_json::Map::new();
    inner.insert("access_token".into(), json!(token.access_token));
    inner.insert("token_type".into(), json!("Bearer"));
    inner.insert("refresh_token".into(), json!(token.refresh_token));
    inner.insert(
        "expiry".into(),
        json!(format_expiry_iso(token.expiry_timestamp)),
    );
    if let Some(id) = &token.id_token {
        if !id.is_empty() {
            inner.insert("id_token".into(), json!(id));
        }
    }
    if let Some(proj) = &token.project_id {
        if !proj.trim().is_empty() {
            inner.insert("project_id".into(), json!(proj.trim()));
        }
    }

    json!({
        "token": Value::Object(inner),
        "auth_method": "consumer"
    })
    .to_string()
}

pub fn build_windows_ide_credential_payload(email: &str, token: &CredentialInput) -> String {
    let mut inner = serde_json::Map::new();
    inner.insert("access_token".into(), json!(token.access_token));
    inner.insert("token_type".into(), json!("Bearer"));
    inner.insert("refresh_token".into(), json!(token.refresh_token));
    inner.insert(
        "expiry".into(),
        json!(format_expiry_iso(token.expiry_timestamp)),
    );
    inner.insert("expires_in".into(), json!(3599));
    if let Some(proj) = &token.project_id {
        if !proj.trim().is_empty() {
            inner.insert("project_id".into(), json!(proj.trim()));
        }
    }

    let mut root = serde_json::Map::new();
    root.insert("token".into(), Value::Object(inner));
    root.insert("auth_method".into(), json!("consumer"));
    root.insert("id_token_email".into(), json!(email));
    if let Some(id) = &token.id_token {
        if !id.is_empty() {
            root.insert("id_token".into(), json!(id));
        }
    }
    Value::Object(root).to_string()
}

pub fn decode_credential_store_text(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("go-keyring-base64:") {
        let bytes = BASE64.decode(rest.trim()).ok()?;
        String::from_utf8(bytes).ok().map(|s| s.trim().to_string())
    } else {
        Some(trimmed.to_string())
    }
}

pub fn parse_credential_payload(payload: &str) -> Option<ParsedCredToken> {
    let decoded = decode_credential_store_text(payload)?;
    let root: Value = serde_json::from_str(&decoded).ok()?;
    let obj = root.as_object()?;
    let token_obj = obj.get("token").and_then(|v| v.as_object()).unwrap_or(obj);

    let refresh_token = token_obj
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let access_token = token_obj
        .get("access_token")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    if refresh_token.is_empty() && access_token.is_none() {
        return None;
    }

    let id_token = token_obj
        .get("id_token")
        .and_then(|v| v.as_str())
        .or_else(|| obj.get("id_token").and_then(|v| v.as_str()))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let email = obj
        .get("id_token_email")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    Some(ParsedCredToken {
        refresh_token,
        access_token,
        id_token,
        email,
    })
}

#[cfg(windows)]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
pub fn read_windows_credential(target: &str) -> Result<Option<String>, String> {
    use std::ptr;
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND};
    use windows_sys::Win32::Security::Credentials::{
        CredFree, CredReadW, CREDENTIALW, CRED_TYPE_GENERIC,
    };

    let target_w = to_wide_null(target);
    let mut cred_ptr: *mut CREDENTIALW = ptr::null_mut();

    let ok = unsafe { CredReadW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred_ptr) };
    if ok == 0 {
        let code = unsafe { GetLastError() };
        if code == ERROR_NOT_FOUND {
            return Ok(None);
        }
        return Err(format!("Ошибка чтения Windows Credential ({code})"));
    }

    if cred_ptr.is_null() {
        return Err("Windows Credential вернул пустой указатель".to_string());
    }

    let result = unsafe {
        let cred = &*cred_ptr;
        if cred.CredentialBlobSize == 0 {
            Ok(Some(String::new()))
        } else if cred.CredentialBlob.is_null() {
            Err("Windows Credential не содержит данных".to_string())
        } else {
            let slice =
                std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize);
            match String::from_utf8(slice.to_vec()) {
                Ok(text) => Ok(Some(text)),
                Err(e) => Err(format!("Ошибка декодирования UTF-8 credential: {e}")),
            }
        }
    };

    unsafe {
        CredFree(cred_ptr as *const _);
    }

    result
}

#[cfg(not(windows))]
pub fn read_windows_credential(_target: &str) -> Result<Option<String>, String> {
    Ok(None)
}

#[cfg(windows)]
pub fn write_windows_credential(target: &str, username: &str, payload: &str) -> Result<(), String> {
    use std::ptr;
    use windows_sys::Win32::Foundation::{GetLastError, FILETIME};
    use windows_sys::Win32::Security::Credentials::{
        CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };

    let mut target_w = to_wide_null(target);
    let mut user_w = to_wide_null(username);
    let mut blob = payload.as_bytes().to_vec();

    let mut cred = CREDENTIALW {
        Flags: 0,
        Type: CRED_TYPE_GENERIC,
        TargetName: target_w.as_mut_ptr(),
        Comment: ptr::null_mut(),
        LastWritten: FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        },
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        AttributeCount: 0,
        Attributes: ptr::null_mut(),
        TargetAlias: ptr::null_mut(),
        UserName: user_w.as_mut_ptr(),
    };

    let ok = unsafe { CredWriteW(&mut cred, 0) };
    blob.fill(0);

    if ok == 0 {
        let code = unsafe { GetLastError() };
        return Err(format!("Ошибка записи Windows Credential ({code})"));
    }

    Ok(())
}

#[cfg(not(windows))]
pub fn write_windows_credential(
    _target: &str,
    _username: &str,
    _payload: &str,
) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_roundtrip() {
        let token = CredentialInput {
            access_token: "acc".into(),
            refresh_token: "ref".into(),
            id_token: Some("id_tok".into()),
            project_id: None,
            expiry_timestamp: 1_800_000_000,
        };
        let payload = build_windows_ide_credential_payload("user@gmail.com", &token);
        let parsed = parse_credential_payload(&payload).unwrap();
        assert_eq!(parsed.refresh_token, "ref");
        assert_eq!(parsed.access_token.as_deref(), Some("acc"));
        assert_eq!(parsed.id_token.as_deref(), Some("id_tok"));
        assert_eq!(parsed.email.as_deref(), Some("user@gmail.com"));
    }
}
