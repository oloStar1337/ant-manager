//! Журнал падений.
//!
//! В release-сборке нет консоли (`windows_subsystem = "windows"`), а в
//! `Cargo.toml` стоит `panic = "abort"`, поэтому без этого модуля любая паника
//! просто молча закрывает окно. Здесь паника и фатальные ошибки запуска
//! дописываются в `%USERPROFILE%\.antigravity-agent\ant_manager_crash.log`,
//! а пользователь видит окно с текстом ошибки.

use std::io::Write;
use std::path::PathBuf;

/// Не даём логу расти бесконечно: при превышении начинаем файл заново.
const MAX_LOG_BYTES: u64 = 512 * 1024;

pub fn log_path() -> PathBuf {
    crate::config::agent_data_dir().join("ant_manager_crash.log")
}

/// Дописать запись в журнал. Ошибки записи игнорируются: журнал не должен
/// сам становиться причиной падения.
pub fn write_entry(kind: &str, text: &str) {
    let path = log_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let truncate = std::fs::metadata(&path)
        .map(|m| m.len() > MAX_LOG_BYTES)
        .unwrap_or(false);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(!truncate)
        .truncate(truncate)
        .open(&path);
    if let Ok(mut f) = file {
        let _ = writeln!(
            f,
            "==== {} | {} | v{} ====\n{}\n",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            kind,
            env!("CARGO_PKG_VERSION"),
            text
        );
    }
}

/// Установить обработчик паник. Вызывать первым делом в `main()`.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "неизвестная паника".to_string()
        };
        let location = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "?".into());
        let thread = std::thread::current()
            .name()
            .unwrap_or("<без имени>")
            .to_string();
        let backtrace = std::backtrace::Backtrace::force_capture();

        write_entry(
            "PANIC",
            &format!("поток: {thread}\nместо: {location}\nсообщение: {msg}\n\n{backtrace}"),
        );
        show_error(&format!(
            "Ant Manager аварийно завершился.\n\n{msg}\n({location})\n\nПодробности записаны в:\n{}",
            log_path().display()
        ));
    }));
}

/// Показать модальное окно с ошибкой (блокирует до нажатия OK).
pub fn show_error(text: &str) {
    imp::message_box("Ant Manager — ошибка", text);
}

#[cfg(windows)]
mod imp {
    use core::ffi::c_void;

    const MB_OK: u32 = 0x0000;
    const MB_ICONERROR: u32 = 0x0010;
    const MB_TOPMOST: u32 = 0x0004_0000;

    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(h: *mut c_void, text: *const u16, caption: *const u16, ty: u32) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn message_box(caption: &str, text: &str) {
        let t = wide(text);
        let c = wide(caption);
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                t.as_ptr(),
                c.as_ptr(),
                MB_OK | MB_ICONERROR | MB_TOPMOST,
            );
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn message_box(caption: &str, text: &str) {
        eprintln!("{caption}: {text}");
    }
}
