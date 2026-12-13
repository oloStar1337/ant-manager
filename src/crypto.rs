//! Шифрование секретов (OAuth-токенов) через Windows DPAPI.
//!
//! Данные шифруются ключом текущего пользователя Windows: расшифровать их
//! может только тот же пользователь на этом же компьютере. Копия
//! `cloud_accounts.db`, унесённая на другую машину, бесполезна.
//!
//! Формат хранения: `dpapi:v1:<base64>`. Строки без префикса считаются
//! старым открытым JSON и читаются как есть (обратная совместимость).
//! Сделано прямым FFI к crypt32/kernel32, без новых крейтов.

use base64::{engine::general_purpose::STANDARD, Engine as _};

const PREFIX: &str = "dpapi:v1:";


/// Зашифровать строку. Возвращает `dpapi:v1:<base64>`.
pub fn protect(plain: &str) -> Result<String, String> {
    let blob = imp::protect(plain.as_bytes())?;
    Ok(format!("{PREFIX}{}", STANDARD.encode(blob)))
}

/// Расшифровать строку из БД. Строку без префикса возвращает как есть.
pub fn unprotect(stored: &str) -> Result<String, String> {
    let Some(b64) = stored.strip_prefix(PREFIX) else {
        return Ok(stored.to_string());
    };
    let blob = STANDARD
        .decode(b64.trim())
        .map_err(|e| format!("Повреждённые зашифрованные данные: {e}"))?;
    let plain = imp::unprotect(&blob)?;
    String::from_utf8(plain).map_err(|e| format!("Расшифрованные данные не UTF-8: {e}"))
}

#[cfg(windows)]
mod imp {
    use core::ffi::c_void;

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            data_in: *const DataBlob,
            descr: *const u16,
            entropy: *const DataBlob,
            reserved: *const c_void,
            prompt: *const c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
        fn CryptUnprotectData(
            data_in: *const DataBlob,
            descr: *mut *mut u16,
            entropy: *const DataBlob,
            reserved: *const c_void,
            prompt: *const c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(mem: *mut c_void) -> *mut c_void;
        fn GetLastError() -> u32;
    }

    /// Доп. энтропия: привязывает шифротекст к Ant Manager, чтобы другие
    /// программы того же пользователя не расшифровали его «просто так».
    const ENTROPY: &[u8] = b"AntManager/token/v1";

    fn blob(data: &[u8]) -> DataBlob {
        DataBlob {
            cb_data: data.len() as u32,
            pb_data: data.as_ptr() as *mut u8,
        }
    }

    unsafe fn take(out: DataBlob) -> Vec<u8> {
        let v = std::slice::from_raw_parts(out.pb_data, out.cb_data as usize).to_vec();
        LocalFree(out.pb_data as *mut c_void);
        v
    }

    pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
        let input = blob(data);
        let entropy = blob(ENTROPY);
        let mut out = DataBlob { cb_data: 0, pb_data: std::ptr::null_mut() };
        unsafe {
            let ok = CryptProtectData(
                &input,
                std::ptr::null(),
                &entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            );
            if ok == 0 {
                return Err(format!("DPAPI: не удалось зашифровать (код {})", GetLastError()));
            }
            Ok(take(out))
        }
    }

    pub fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
        let input = blob(data);
        let entropy = blob(ENTROPY);
        let mut out = DataBlob { cb_data: 0, pb_data: std::ptr::null_mut() };
        unsafe {
            let ok = CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                &entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            );
            if ok == 0 {
                return Err(format!(
                    "DPAPI: не удалось расшифровать (код {}). Возможно, база перенесена с другого компьютера или пользователя",
                    GetLastError()
                ));
            }
            Ok(take(out))
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn protect(_: &[u8]) -> Result<Vec<u8>, String> {
        Err("Шифрование поддерживается только в Windows".into())
    }
    pub fn unprotect(_: &[u8]) -> Result<Vec<u8>, String> {
        Err("Шифрование поддерживается только в Windows".into())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_token_json() {
        let json = r#"{"access_token":"ya29.x","refresh_token":"1//секрет"}"#;
        let enc = protect(json).unwrap();
        assert!(enc.starts_with(PREFIX));
        assert!(!enc.contains("refresh_token"));
        assert_eq!(unprotect(&enc).unwrap(), json);
    }

    #[test]
    fn legacy_plaintext_passes_through() {
        let json = r#"{"refresh_token":"old"}"#;
        assert_eq!(unprotect(json).unwrap(), json);
    }

    #[test]
    fn tampered_ciphertext_is_rejected() {
        let enc = protect("data").unwrap();
        let mut blob = STANDARD.decode(&enc[PREFIX.len()..]).unwrap();
        let last = blob.len() - 1;
        blob[last] ^= 1;
        let bad = format!("{PREFIX}{}", STANDARD.encode(blob));
        assert!(unprotect(&bad).is_err());
    }
}
