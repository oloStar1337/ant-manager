//! Метаданные exe (версия, автор, описание) и иконка.
//!
//! Для тулчейна `windows-gnu` ресурс собирается вручную: `winres` передаёт
//! `windres` путь к проекту через `-I`, а `windres` пересобирает командную
//! строку для препроцессора без кавычек, и путь с пробелом
//! (`C:\my projects\...`) ломает препроцессинг. Поэтому `.rc` и
//! иконка копируются во временную папку без пробелов и компилируются там.
//! Для MSVC используется `winres` как обычно.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const PRODUCT: &str = "Ant Manager";
const DESCRIPTION: &str = "Ant Manager — Аккаунты и Патчер";
const COMPANY: &str = "oloStar1337";
const COPYRIGHT: &str = "© 2026 oloStar1337";
const ICON: &str = "images/icon.ico";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        if let Err(e) = compile_gnu() {
            println!("cargo:warning=Метаданные exe не добавлены: {e}");
        }
    } else {
        compile_msvc();
    }
}

fn version_parts() -> (String, String, String) {
    (
        env::var("CARGO_PKG_VERSION_MAJOR").unwrap_or_else(|_| "0".into()),
        env::var("CARGO_PKG_VERSION_MINOR").unwrap_or_else(|_| "0".into()),
        env::var("CARGO_PKG_VERSION_PATCH").unwrap_or_else(|_| "0".into()),
    )
}

fn rc_text(icon_file: Option<&str>) -> String {
    let (ma, mi, pa) = version_parts();
    let ver = format!("{ma}.{mi}.{pa}");
    let mut s = format!(
        r#"#pragma code_page(65001)
1 VERSIONINFO
FILEVERSION {ma},{mi},{pa},0
PRODUCTVERSION {ma},{mi},{pa},0
FILEFLAGSMASK 0x3f
FILEFLAGS 0x0
FILEOS 0x40004
FILETYPE 0x1
FILESUBTYPE 0x0
{{
  BLOCK "StringFileInfo"
  {{
    BLOCK "041904b0"
    {{
      VALUE "CompanyName", "{COMPANY}"
      VALUE "FileDescription", "{DESCRIPTION}"
      VALUE "FileVersion", "{ver}"
      VALUE "InternalName", "AntManager"
      VALUE "LegalCopyright", "{COPYRIGHT}"
      VALUE "OriginalFilename", "AntManager.exe"
      VALUE "ProductName", "{PRODUCT}"
      VALUE "ProductVersion", "{ver}"
    }}
  }}
  BLOCK "VarFileInfo"
  {{
    VALUE "Translation", 0x419, 1200
  }}
}}
"#
    );
    if let Some(icon) = icon_file {
        s.push_str(&format!("1 ICON \"{icon}\"\n"));
    }
    s
}

fn compile_gnu() -> Result<(), String> {
    let out_dir = PathBuf::from(env::var("OUT_DIR").map_err(|e| e.to_string())?);
    // Временная папка без пробелов (если в пути к TEMP есть пробел — сообщаем).
    let work = env::temp_dir().join("ant-manager-res");
    if work.to_string_lossy().contains(' ') {
        return Err(format!("в пути к TEMP есть пробел: {}", work.display()));
    }
    fs::create_dir_all(&work).map_err(|e| e.to_string())?;

    let has_icon = Path::new(ICON).exists();
    if has_icon {
        fs::copy(ICON, work.join("icon.ico")).map_err(|e| format!("копирование иконки: {e}"))?;
    }
    fs::write(work.join("resource.rc"), rc_text(has_icon.then_some("icon.ico")))
        .map_err(|e| e.to_string())?;

    let windres = env::var("WINDRES").unwrap_or_else(|_| "windres".into());
    let status = Command::new(&windres)
        .current_dir(&work)
        .args(["resource.rc", "-O", "coff", "-o", "resource.o"])
        .status()
        .map_err(|e| format!("не найден {windres} (нужен MinGW в PATH): {e}"))?;
    if !status.success() {
        return Err(format!("{windres} завершился с ошибкой"));
    }

    let obj = out_dir.join("resource.o");
    fs::copy(work.join("resource.o"), &obj).map_err(|e| e.to_string())?;
    // Объектный файл линкуется напрямую: из статической библиотеки линкер
    // мог бы выбросить ресурсы как «неиспользуемые».
    println!("cargo:rustc-link-arg-bins={}", obj.display());
    Ok(())
}

fn compile_msvc() {
    let mut res = winres::WindowsResource::new();
    if Path::new(ICON).exists() {
        res.set_icon(ICON);
    }
    res.set("ProductName", PRODUCT);
    res.set("FileDescription", DESCRIPTION);
    res.set("OriginalFilename", "AntManager.exe");
    res.set("CompanyName", COMPANY);
    res.set("LegalCopyright", COPYRIGHT);
    if let Err(e) = res.compile() {
        println!("cargo:warning=Метаданные exe не добавлены: {e}");
    }
}
