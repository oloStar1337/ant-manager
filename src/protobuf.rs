use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;

pub fn encode_varint(mut value: u64) -> Vec<u8> {
    let mut buf = Vec::new();
    while value >= 128 {
        buf.push(((value & 127) | 128) as u8);
        value >>= 7;
    }
    buf.push(value as u8);
    buf
}

pub fn read_varint(data: &[u8], offset: usize) -> Result<(u64, usize), String> {
    let mut result = 0u64;
    let mut shift = 0u32;
    let mut pos = offset;

    while pos < data.len() {
        let byte = data[pos] as u64;
        if shift < 64 {
            result |= (byte & 127) << shift;
        }
        pos += 1;
        if (byte & 128) == 0 {
            return Ok((result, pos));
        }
        shift += 7;
        if shift > 63 {
            return Err("Varint overflow".to_string());
        }
    }

    Err("Incomplete varint data".to_string())
}

pub fn skip_field(data: &[u8], offset: usize, wire_type: u64) -> Result<usize, String> {
    match wire_type {
        0 => Ok(read_varint(data, offset)?.1),
        1 => offset
            .checked_add(8)
            .filter(|&n| n <= data.len())
            .ok_or_else(|| "Truncated 64-bit field".to_string()),
        2 => {
            let (len, next_offset) = read_varint(data, offset)?;
            next_offset
                .checked_add(len as usize)
                .filter(|&n| n <= data.len())
                .ok_or_else(|| "Truncated length-delimited field".to_string())
        }
        5 => offset
            .checked_add(4)
            .filter(|&n| n <= data.len())
            .ok_or_else(|| "Truncated 32-bit field".to_string()),
        _ => Err(format!("Unknown wire type: {wire_type}")),
    }
}

pub fn encode_len_delim_field(field_num: u64, data: &[u8]) -> Vec<u8> {
    let tag = (field_num << 3) | 2;
    let mut out = encode_varint(tag);
    out.extend_from_slice(&encode_varint(data.len() as u64));
    out.extend_from_slice(data);
    out
}

pub fn encode_string_field(field_num: u64, value: &str) -> Vec<u8> {
    encode_len_delim_field(field_num, value.as_bytes())
}

pub fn encode_varint_field(field_num: u64, value: u64) -> Vec<u8> {
    let tag = (field_num << 3) | 0;
    let mut out = encode_varint(tag);
    out.extend_from_slice(&encode_varint(value));
    out
}

pub fn get_field<'a>(data: &'a [u8], target_field: u64) -> Option<&'a [u8]> {
    let mut offset = 0usize;
    while offset < data.len() {
        let (tag, next_offset) = read_varint(data, offset).ok()?;
        let wire_type = tag & 7;
        let current_field = tag >> 3;

        if current_field == target_field {
            if wire_type == 2 {
                let (len, data_start) = read_varint(data, next_offset).ok()?;
                let end = data_start.checked_add(len as usize)?;
                return data.get(data_start..end);
            }
            return None;
        }

        offset = skip_field(data, next_offset, wire_type).ok()?;
    }
    None
}

fn is_personal_account_email(email: &str) -> bool {
    let lower = email.to_ascii_lowercase();
    lower.ends_with("@gmail.com")
        || lower.ends_with("@outlook.com")
        || lower.ends_with("@hotmail.com")
        || lower.ends_with("@qq.com")
        || lower.ends_with("@163.com")
}

pub fn create_oauth_info(
    access_token: &str,
    refresh_token: &str,
    expiry_seconds: i64,
    is_gcp_tos: bool,
    id_token: Option<&str>,
    email: Option<&str>,
) -> Vec<u8> {
    let mut should_include_gcp_tos = is_gcp_tos;
    if let Some(em) = email {
        if is_personal_account_email(em) && should_include_gcp_tos {
            should_include_gcp_tos = false;
        }
    }

    let mut out = Vec::new();
    out.extend_from_slice(&encode_string_field(1, access_token));
    out.extend_from_slice(&encode_string_field(2, "Bearer"));
    out.extend_from_slice(&encode_string_field(3, refresh_token));

    let mut ts_msg = Vec::new();
    ts_msg.extend_from_slice(&encode_varint_field(1, expiry_seconds.max(0) as u64));
    ts_msg.extend_from_slice(&encode_varint_field(2, 0));
    out.extend_from_slice(&encode_len_delim_field(4, &ts_msg));

    if let Some(id) = id_token {
        if !id.is_empty() {
            out.extend_from_slice(&encode_string_field(5, id));
        }
    }
    if should_include_gcp_tos {
        out.extend_from_slice(&encode_varint_field(6, 1));
    }
    out
}

pub fn create_unified_topic_entry(sentinel_key: &str, payload: &[u8]) -> Vec<u8> {
    let row = encode_string_field(1, &BASE64.encode(payload));
    let mut data_entry = Vec::new();
    data_entry.extend_from_slice(&encode_string_field(1, sentinel_key));
    data_entry.extend_from_slice(&encode_len_delim_field(2, &row));
    encode_len_delim_field(1, &data_entry)
}

pub fn create_unified_state_entry(sentinel_key: &str, payload: &[u8]) -> String {
    let topic = create_unified_topic_entry(sentinel_key, payload);
    BASE64.encode(topic)
}

fn decode_topic_data_entry(data_entry: &[u8]) -> Result<(String, Vec<u8>), String> {
    let key_bytes = get_field(data_entry, 1).ok_or_else(|| "Topic data entry key not found")?;
    let row_blob = get_field(data_entry, 2).ok_or_else(|| "Topic row not found")?;
    let encoded_payload_bytes =
        get_field(row_blob, 1).ok_or_else(|| "Topic row value not found")?;

    let key = String::from_utf8(key_bytes.to_vec()).map_err(|e| e.to_string())?;
    let encoded_payload =
        std::str::from_utf8(encoded_payload_bytes).map_err(|e| e.to_string())?;
    let payload = BASE64
        .decode(encoded_payload.trim())
        .map_err(|e| e.to_string())?;
    Ok((key, payload))
}

pub fn decode_unified_state_topic_entries(
    topic_blob: &[u8],
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut entries = Vec::new();
    let mut offset = 0usize;

    while offset < topic_blob.len() {
        let field_start = offset;
        let (tag, next_offset) = read_varint(topic_blob, offset)?;
        let wire_type = tag & 7;
        let current_field = tag >> 3;
        let field_end = skip_field(topic_blob, next_offset, wire_type)?;

        if current_field == 1 && wire_type == 2 {
            let (len, data_start) = read_varint(topic_blob, next_offset)?;
            let data_end = data_start + len as usize;
            let data_entry = &topic_blob[data_start..data_end];
            entries.push(decode_topic_data_entry(data_entry)?);
        }

        if field_end <= field_start {
            return Err("Failed to advance while decoding unified topic entries".to_string());
        }
        offset = field_end;
    }

    Ok(entries)
}

pub fn remove_unified_topic_entry(topic_blob: &[u8], target_sentinel_key: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut offset = 0usize;

    while offset < topic_blob.len() {
        let field_start = offset;
        let (tag, next_offset) = read_varint(topic_blob, offset)?;
        let wire_type = tag & 7;
        let current_field = tag >> 3;
        let field_end = skip_field(topic_blob, next_offset, wire_type)?;
        let mut should_remove = false;

        if current_field == 1 && wire_type == 2 {
            let (len, data_start) = read_varint(topic_blob, next_offset)?;
            let data_entry = &topic_blob[data_start..data_start + len as usize];
            if let Some(key_bytes) = get_field(data_entry, 1) {
                if let Ok(key) = std::str::from_utf8(key_bytes) {
                    should_remove = key == target_sentinel_key;
                }
            }
        }

        if !should_remove {
            out.extend_from_slice(&topic_blob[field_start..field_end]);
        }

        offset = field_end;
    }

    Ok(out)
}

pub fn replace_unified_topic_entry(
    topic_blob: &[u8],
    sentinel_key: &str,
    payload: &[u8],
) -> Result<Vec<u8>, String> {
    let mut kept = remove_unified_topic_entry(topic_blob, sentinel_key)?;
    kept.extend_from_slice(&create_unified_topic_entry(sentinel_key, payload));
    Ok(kept)
}

pub fn create_string_value_payload(value: &str) -> Vec<u8> {
    encode_string_field(3, value)
}

pub fn create_minimal_user_status_payload(email: &str) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&encode_string_field(3, email));
    out.extend_from_slice(&encode_string_field(7, email));
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedOAuthInfo {
    pub access_token: String,
    pub refresh_token: String,
    pub id_token: Option<String>,
}

fn extract_oauth_from_oauth_info(data: &[u8]) -> Option<ExtractedOAuthInfo> {
    let access = get_field(data, 1)?;
    let refresh = get_field(data, 3)?;
    let id = get_field(data, 5);
    let access_str = std::str::from_utf8(access).ok()?.to_string();
    let refresh_str = std::str::from_utf8(refresh).ok()?.to_string();
    let id_str = id
        .and_then(|b| std::str::from_utf8(b).ok())
        .map(|s| s.to_string());
    if access_str.is_empty() && refresh_str.is_empty() {
        return None;
    }
    Some(ExtractedOAuthInfo {
        access_token: access_str,
        refresh_token: refresh_str,
        id_token: id_str,
    })
}

fn extract_oauth_from_unified_payload(payload: &[u8]) -> Option<ExtractedOAuthInfo> {
    if let Some(direct) = extract_oauth_from_oauth_info(payload) {
        return Some(direct);
    }
    let nested_b64_bytes = get_field(payload, 1)?;
    let nested_b64 = std::str::from_utf8(nested_b64_bytes).ok()?;
    let nested_bytes = BASE64.decode(nested_b64.trim()).ok()?;
    extract_oauth_from_oauth_info(&nested_bytes)
}

pub fn extract_oauth_token_info_from_unified_state(data: &[u8]) -> Option<ExtractedOAuthInfo> {
    if let Ok(entries) = decode_unified_state_topic_entries(data) {
        for (key, payload) in entries {
            if key == "oauthTokenInfoSentinelKey" {
                if let Some(info) = extract_oauth_from_unified_payload(&payload) {
                    return Some(info);
                }
            }
        }
    }

    // Fallback for legacy unified format
    let inner = get_field(data, 1)?;
    let key_bytes = get_field(inner, 1)?;
    let key = std::str::from_utf8(key_bytes).ok()?;
    if key != "oauthTokenInfoSentinelKey" {
        return None;
    }
    let payload = get_field(inner, 2)?;
    if let Some(info) = extract_oauth_from_unified_payload(payload) {
        return Some(info);
    }
    if let Ok(b64_str) = std::str::from_utf8(payload) {
        if let Ok(decoded) = BASE64.decode(b64_str.trim()) {
            return extract_oauth_from_oauth_info(&decoded);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_unified_oauth_state() {
        let info = create_oauth_info(
            "ya29.access",
            "1//refresh",
            1_800_000_000,
            true,
            Some("eyJ.id.token"),
            Some("user@gmail.com"),
        );
        let b64 = create_unified_state_entry("oauthTokenInfoSentinelKey", &info);
        let raw = BASE64.decode(b64).unwrap();
        let extracted = extract_oauth_token_info_from_unified_state(&raw).unwrap();
        assert_eq!(extracted.access_token, "ya29.access");
        assert_eq!(extracted.refresh_token, "1//refresh");
        assert_eq!(extracted.id_token.as_deref(), Some("eyJ.id.token"));
    }

    #[test]
    fn replace_preserves_other_topic_entries() {
        let other = create_unified_topic_entry("otherSentinelKey", b"hello-world");
        let old_oauth = create_oauth_info("old_acc", "old_ref", 1000, false, None, None);
        let mut combined = other.clone();
        combined.extend_from_slice(&create_unified_topic_entry(
            "oauthTokenInfoSentinelKey",
            &old_oauth,
        ));

        let new_oauth = create_oauth_info("new_acc", "new_ref", 2000, false, None, None);
        let updated =
            replace_unified_topic_entry(&combined, "oauthTokenInfoSentinelKey", &new_oauth)
                .unwrap();

        let entries = decode_unified_state_topic_entries(&updated).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0, "otherSentinelKey");
        assert_eq!(entries[0].1, b"hello-world");

        let extracted = extract_oauth_token_info_from_unified_state(&updated).unwrap();
        assert_eq!(extracted.access_token, "new_acc");
        assert_eq!(extracted.refresh_token, "new_ref");
    }
}
