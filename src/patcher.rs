use crate::config::user_home_dir;
use regex::bytes::Regex as BytesRegex;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Версия встроенных сигнатур патчей (показывается на вкладке «Патчер»).
pub const PATCHER_SIGNATURES_VERSION: &str = "1.3.9";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PatchTargetId {
    Ide,
    Manager,
    Agy,
    Vscode,
}

impl PatchTargetId {
    pub const ALL: [PatchTargetId; 4] = [
        PatchTargetId::Ide,
        PatchTargetId::Manager,
        PatchTargetId::Agy,
        PatchTargetId::Vscode,
    ];

    pub fn key(self) -> &'static str {
        match self {
            PatchTargetId::Ide => "ide",
            PatchTargetId::Manager => "manager",
            PatchTargetId::Agy => "agy",
            PatchTargetId::Vscode => "vscode",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            PatchTargetId::Ide => "Antigravity IDE",
            PatchTargetId::Manager => "Antigravity 2.0",
            PatchTargetId::Agy => "Antigravity CLI (agy)",
            PatchTargetId::Vscode => "Расширение VS Code",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            PatchTargetId::Ide => "Патчит main.js (isGoogleInternal -> true) и очищает кэш компиляции",
            PatchTargetId::Manager => "Патчит бинарник language_server (hasValidAuth=true)",
            PatchTargetId::Agy => "Патчит бинарник agy (отключает проверку региона/доступа)",
            PatchTargetId::Vscode => {
                "Патчит extension.js (google.google-antigravity) и бинарник ~/.gemini/bin"
            }
        }
    }

    pub fn backup_ext(self) -> &'static str {
        match self {
            PatchTargetId::Ide => ".bak",
            PatchTargetId::Manager | PatchTargetId::Agy => ".agybak",
            PatchTargetId::Vscode => ".vscodebak",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchStatus {
    Patched,
    Unpatched,
    NotFound,
    Unknown,
}

impl PatchStatus {
    pub fn label(self) -> &'static str {
        match self {
            PatchStatus::Patched => "Пропатчен",
            PatchStatus::Unpatched => "Не пропатчен",
            PatchStatus::NotFound => "Не найден",
            PatchStatus::Unknown => "Неизвестно",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PatchTargetInfo {
    pub id: PatchTargetId,
    pub path: String,
    pub status: PatchStatus,
    pub has_backup: bool,
    pub file_size_bytes: u64,
    pub extra_binary_path: Option<String>,
    pub extra_binary_status: Option<PatchStatus>,
}

#[derive(Debug, Clone)]
pub struct PatchScanResult {
    pub targets: Vec<PatchTargetInfo>,
}

#[derive(Debug, Clone)]
pub struct PatchActionResult {
    pub success: bool,
    pub target_id: PatchTargetId,
    pub message: String,
    pub details: Vec<String>,
}

struct BinaryGate {
    desc: &'static str,
    sig: &'static str,
    patched: &'static str,
    fix: &'static [u8],
    offset: usize,
}

const MANAGER_GATES: &[BinaryGate] = &[
    BinaryGate {
        desc: "hasValidAuth=true (x64)",
        sig: r"(?s-u)\x80\x78\x08\x00\x74.\x48\x8b.\x24.\x48\x89.\x60",
        patched: r"(?s-u)\xc6\x40\x08\x01\x90\x90\x48\x8b.\x24.\x48\x89.\x60",
        fix: &[0xc6, 0x40, 0x08, 0x01, 0x90, 0x90],
        offset: 0,
    },
    BinaryGate {
        desc: "hasValidAuth=true (x64, disp32)",
        sig: r"(?s-u)\x80\x78\x08\x00\x74.[\x48\x4c]\x8b[\x84\x8c\x94\x9c\xa4\xac\xb4\xbc]\x24....[\x48\x4c]\x89.\x60",
        patched: r"(?s-u)\xc6\x40\x08\x01\x90\x90[\x48\x4c]\x8b[\x84\x8c\x94\x9c\xa4\xac\xb4\xbc]\x24....[\x48\x4c]\x89.\x60",
        fix: &[0xc6, 0x40, 0x08, 0x01, 0x90, 0x90],
        offset: 0,
    },
    BinaryGate {
        desc: "hasValidAuth=true (arm64)",
        sig: r"(?s-u)\x03\x20\x40\x39[\x03\x23\x43\x63\x83\xa3\xc3\xe3]..\x36(?:....){1,2}\x03\x10\x06\xa9",
        patched: r"(?s-u)\x23\x00\x80\x52\x03\x20\x00\x39(?:....){1,2}\x03\x10\x06\xa9",
        fix: &[0x23, 0x00, 0x80, 0x52, 0x03, 0x20, 0x00, 0x39],
        offset: 0,
    },
];

const CLI_GATES: &[BinaryGate] = &[
    BinaryGate {
        desc: "eligibility screen off (x64)",
        sig: r"(?s-u)\x48\x85\xc0\x0f\x84....\x80\x78\x08\x00\x0f\x85....",
        patched: r"(?s-u)\x48\x85\xc0\x0f\x84....\x48\x85\xc0\x90\x0f\x85....",
        fix: &[0x48, 0x85, 0xc0, 0x90],
        offset: 9,
    },
    BinaryGate {
        desc: "eligibility screen off (arm64)",
        sig: r"(?s-u)...\xb5...\xb4\x01\x20\x40\x39[\x01\x21\x41\x61\x81\xa1\xc1\xe1].[\x00-\x07]\x37...[\x94-\x97](?:\xe0\x4b\x00\xf9\xe1\x33\x00\xf9\xe2\x43\x00\xf9|\xe0\x4f\x00\xf9\xe1\x33\x00\xf9\xe2\x47\x00\xf9\xe3\x2f\x00\xf9)",
        patched: r"(?s-u)...\xb5...\xb4\x21\x00\x80\x52[\x01\x21\x41\x61\x81\xa1\xc1\xe1].[\x00-\x07]\x37...[\x94-\x97](?:\xe0\x4b\x00\xf9\xe1\x33\x00\xf9\xe2\x43\x00\xf9|\xe0\x4f\x00\xf9\xe1\x33\x00\xf9\xe2\x47\x00\xf9\xe3\x2f\x00\xf9)",
        fix: &[0x21, 0x00, 0x80, 0x52],
        offset: 8,
    },
    BinaryGate {
        desc: "eligibility screen off (arm64, w4)",
        sig: r"(?s-u)[\x00\x20\x40\x60\x80\xa0\xc0\xe0]..\xb4\x04\x20\x40\x39[\x04\x24\x44\x64\x84\xa4\xc4\xe4].[\x00-\x07]\x37\x04\x94\x44\xa9",
        patched: r"(?s-u)[\x00\x20\x40\x60\x80\xa0\xc0\xe0]..\xb4\x24\x00\x80\x52[\x04\x24\x44\x64\x84\xa4\xc4\xe4].[\x00-\x07]\x37\x04\x94\x44\xa9",
        fix: &[0x24, 0x00, 0x80, 0x52],
        offset: 4,
    },
    BinaryGate {
        desc: "eligibility screen off (arm64, w2)",
        sig: r"(?s-u)[\x01\x21\x41\x61\x81\xa1\xc1\xe1]..\xb5[\x00\x20\x40\x60\x80\xa0\xc0\xe0]..\xb4\x02\x20\x40\x39[\x02\x22\x42\x62\x82\xa2\xc2\xe2].[\x00-\x07]\x37...[\x94-\x97]",
        patched: r"(?s-u)[\x01\x21\x41\x61\x81\xa1\xc1\xe1]..\xb5[\x00\x20\x40\x60\x80\xa0\xc0\xe0]..\xb4\x22\x00\x80\x52[\x02\x22\x42\x62\x82\xa2\xc2\xe2].[\x00-\x07]\x37...[\x94-\x97]",
        fix: &[0x22, 0x00, 0x80, 0x52],
        offset: 8,
    },
];

const IDE_RE_PATTERN: &str = r"(resetIsTierGCPTos\(\),)this\.[A-Za-z_$0-9]+\.isGoogleInternal";
const IDE_DONE: &str = "resetIsTierGCPTos(),true";

const PART1_ANCHOR: &str = "outputChannel.appendLine('[INSTALL] Checking Antigravity releases...');";
const PART1_ANCHOR_RE: &str =
    r#"(outputChannel\s*\.\s*appendLine\s*\(\s*(?:'\[INSTALL\]\s*Checking Antigravity releases[^']*'|"\[INSTALL\]\s*Checking Antigravity releases[^"]*")\s*\)\s*;?)"#;
const PART1_INJECT: &str = "{const __primary=options.targetPathOverride||getInstalledTargetPath();const __candidates=[__primary,(0,path_1.join)((0,path_1.dirname)(__primary),'antigravity'+((0,path_1.extname)(__primary)||''))];for(const __p of __candidates){if(__p&&await pathExists(__p)){outputChannel.appendLine('[INSTALL] Existing binary found at '+__p+'. Skipping version check and re-download.');return __p;}}}";
const PART2_RE_PATTERN: &str =
    r"const\s+isChannelChanged\s*=\s*manifestFetched\s*&&\s*lastInstalledUrl\s*!==\s*releaseBaseUrl\s*;";
const PART2_REPLACEMENT: &str = "const isChannelChanged = false;";

fn existing_file(p: &Path) -> Option<PathBuf> {
    if p.is_file() {
        Some(p.to_path_buf())
    } else {
        None
    }
}

fn dedup_newest(paths: Vec<PathBuf>) -> Option<PathBuf> {
    let mut seen = HashSet::new();
    let mut valid: Vec<(PathBuf, std::time::SystemTime)> = Vec::new();
    for p in paths {
        if !p.is_file() {
            continue;
        }
        let key = fs::canonicalize(&p)
            .unwrap_or_else(|_| p.clone())
            .to_string_lossy()
            .to_ascii_lowercase();
        if !seen.insert(key) {
            continue;
        }
        let mtime = fs::metadata(&p)
            .and_then(|m| m.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        valid.push((p, mtime));
    }
    valid.sort_by(|a, b| b.1.cmp(&a.1));
    valid.into_iter().map(|v| v.0).next()
}

fn get_windows_candidate_roots() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for env_name in [
        "LOCALAPPDATA",
        "PROGRAMFILES",
        "PROGRAMFILES(X86)",
        "ProgramData",
        "APPDATA",
    ] {
        if let Ok(val) = std::env::var(env_name) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                let base = PathBuf::from(trimmed);
                let programs = base.join("Programs");
                if programs.is_dir() {
                    out.push(programs);
                }
                if base.is_dir() {
                    out.push(base);
                }
            }
        }
    }
    let scoop_apps = user_home_dir().join("scoop").join("apps");
    if scoop_apps.is_dir() {
        out.push(scoop_apps);
    }
    if let Ok(scoop) = std::env::var("SCOOP") {
        let p = PathBuf::from(scoop.trim()).join("apps");
        if p.is_dir() {
            out.push(p);
        }
    }
    out
}

fn find_matching_dirs(parent: &Path, needle_lower: Option<&str>, prefix_lower: Option<&str>) -> Vec<PathBuf> {
    let Ok(rd) = fs::read_dir(parent) else {
        return Vec::new();
    };
    rd.flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            let ok_needle = needle_lower.map(|n| name.contains(n)).unwrap_or(true);
            let ok_prefix = prefix_lower.map(|p| name.starts_with(p)).unwrap_or(true);
            ok_needle && ok_prefix
        })
        .map(|e| e.path())
        .collect()
}

pub fn find_ide_main_js_in_root(root: &Path) -> Option<PathBuf> {
    let candidates = [
        root.join("resources").join("app").join("out").join("main.js"),
        root.join("resources").join("app").join("dist").join("main.js"),
        root.join("out").join("main.js"),
        root.join("dist").join("main.js"),
        root.join("main.js"),
    ];
    for c in candidates {
        if c.is_file() {
            return Some(c);
        }
    }
    None
}

pub fn find_ide_main_js() -> String {
    let mut cands = Vec::new();
    for root in get_windows_candidate_roots() {
        if let Some(f) = find_ide_main_js_in_root(&root) {
            cands.push(f);
        }
        for sub in find_matching_dirs(&root, Some("antigravity"), None) {
            if let Some(f) = find_ide_main_js_in_root(&sub) {
                cands.push(f);
            }
            for nested in find_matching_dirs(&sub, None, None) {
                if let Some(f) = find_ide_main_js_in_root(&nested) {
                    cands.push(f);
                }
            }
        }
    }
    dedup_newest(cands)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default()
}

pub fn find_manager_binary() -> String {
    let rels = [
        PathBuf::from("resources").join("bin").join("language_server.exe"),
        PathBuf::from("bin").join("language_server.exe"),
        PathBuf::from("language_server.exe"),
    ];
    let mut cands = Vec::new();
    for root in get_windows_candidate_roots() {
        for rel in &rels {
            if let Some(f) = existing_file(&root.join(rel)) {
                cands.push(f);
            }
        }
        for sub in find_matching_dirs(&root, Some("antigravity"), None) {
            for rel in &rels {
                if let Some(f) = existing_file(&sub.join(rel)) {
                    cands.push(f);
                }
            }
            for nested in find_matching_dirs(&sub, None, None) {
                for rel in &rels {
                    if let Some(f) = existing_file(&nested.join(rel)) {
                        cands.push(f);
                    }
                }
            }
        }
    }
    dedup_newest(cands)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default()
}

pub fn find_agy_binary() -> String {
    let mut cands = Vec::new();

    #[cfg(windows)]
    {
        let mut cmd = Command::new("where");
        cmd.arg("agy");
        cmd.creation_flags(CREATE_NO_WINDOW);
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                for line in String::from_utf8_lossy(&out.stdout).lines() {
                    let p = PathBuf::from(line.trim());
                    if p.is_file() {
                        cands.push(p);
                        break;
                    }
                }
            }
        }
    }

    for root in get_windows_candidate_roots() {
        for cand in [
            root.join("agy").join("bin").join("agy.exe"),
            root.join("agy").join("current").join("bin").join("agy.exe"),
            root.join("agy").join("agy.exe"),
        ] {
            if let Some(f) = existing_file(&cand) {
                cands.push(f);
            }
        }
        for dir in find_matching_dirs(&root, None, Some("agy")) {
            for cand in [dir.join("agy.exe"), dir.join("bin").join("agy.exe")] {
                if let Some(f) = existing_file(&cand) {
                    cands.push(f);
                }
            }
        }
    }

    dedup_newest(cands)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default()
}

pub fn find_vscode_extension_js() -> String {
    let home = user_home_dir();
    let mut roots = vec![
        home.join(".vscode").join("extensions"),
        home.join(".vscode-insiders").join("extensions"),
        home.join(".vscode-oss").join("extensions"),
    ];
    if let Ok(ext) = std::env::var("VSCODE_EXTENSIONS") {
        if !ext.trim().is_empty() {
            roots.insert(0, PathBuf::from(ext));
        }
    }

    let mut cands = Vec::new();
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        for dir in find_matching_dirs(&root, None, Some("google.google-antigravity-")) {
            if let Some(f) = existing_file(&dir.join("extension.js")) {
                cands.push(f);
            }
        }
    }

    dedup_newest(cands)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default()
}

pub fn find_gemini_antigravity_binary() -> Option<String> {
    let bin_dir = user_home_dir().join(".gemini").join("bin");
    for name in ["antigravity.exe", "agy.exe"] {
        let p = bin_dir.join(name);
        if p.is_file() {
            return Some(p.to_string_lossy().to_string());
        }
    }
    None
}

pub fn resolve_custom_target_path(target_id: PatchTargetId, input_path: &str) -> Option<String> {
    let p = Path::new(input_path);
    if p.is_file() {
        return Some(input_path.to_string());
    }
    if !p.is_dir() {
        return None;
    }
    match target_id {
        PatchTargetId::Ide => find_ide_main_js_in_root(p).map(|x| x.to_string_lossy().to_string()),
        PatchTargetId::Manager => {
            for rel in [
                PathBuf::from("resources").join("bin").join("language_server.exe"),
                PathBuf::from("bin").join("language_server.exe"),
                PathBuf::from("language_server.exe"),
            ] {
                let c = p.join(rel);
                if c.is_file() {
                    return Some(c.to_string_lossy().to_string());
                }
            }
            None
        }
        PatchTargetId::Agy => {
            for rel in [
                PathBuf::from("bin").join("agy.exe"),
                PathBuf::from("agy.exe"),
            ] {
                let c = p.join(rel);
                if c.is_file() {
                    return Some(c.to_string_lossy().to_string());
                }
            }
            None
        }
        PatchTargetId::Vscode => {
            let c = p.join("extension.js");
            if c.is_file() {
                Some(c.to_string_lossy().to_string())
            } else {
                None
            }
        }
    }
}

fn inspect_binary_gates(
    file_path: &Path,
    gates: &[BinaryGate],
) -> Result<(PatchStatus, Vec<(usize, &'static [u8], &'static str)>), String> {
    let data = fs::read(file_path).map_err(|e| format!("Ошибка чтения файла: {e}"))?;
    let mut patches = Vec::new();
    let mut matched_any = false;
    let mut all_patched = true;

    for gate in gates {
        let patched_re = BytesRegex::new(gate.patched).map_err(|e| e.to_string())?;
        let sig_re = BytesRegex::new(gate.sig).map_err(|e| e.to_string())?;

        let has_patched = patched_re.find(&data).is_some();
        let unpatched: Vec<usize> = sig_re.find_iter(&data).map(|m| m.start()).collect();

        if !has_patched && unpatched.is_empty() {
            continue;
        }
        matched_any = true;
        if !unpatched.is_empty() {
            all_patched = false;
            for idx in unpatched {
                patches.push((idx + gate.offset, gate.fix, gate.desc));
            }
        }
    }

    if !matched_any {
        return Ok((PatchStatus::Unknown, Vec::new()));
    }
    Ok((
        if all_patched {
            PatchStatus::Patched
        } else {
            PatchStatus::Unpatched
        },
        patches,
    ))
}

pub fn get_target_status(target_id: PatchTargetId, file_path: &str) -> PatchStatus {
    let p = Path::new(file_path);
    if file_path.is_empty() || !p.is_file() {
        return PatchStatus::NotFound;
    }

    match target_id {
        PatchTargetId::Ide => {
            let Ok(content) = fs::read_to_string(p) else {
                return PatchStatus::Unknown;
            };
            let has_done = content.contains(IDE_DONE);
            let has_unpatched = Regex::new(IDE_RE_PATTERN)
                .map(|re| re.is_match(&content))
                .unwrap_or(false);
            if has_done && !has_unpatched {
                PatchStatus::Patched
            } else if has_unpatched {
                PatchStatus::Unpatched
            } else {
                PatchStatus::Unknown
            }
        }
        PatchTargetId::Manager => inspect_binary_gates(p, MANAGER_GATES)
            .map(|r| r.0)
            .unwrap_or(PatchStatus::Unknown),
        PatchTargetId::Agy => inspect_binary_gates(p, CLI_GATES)
            .map(|r| r.0)
            .unwrap_or(PatchStatus::Unknown),
        PatchTargetId::Vscode => {
            let Ok(content) = fs::read_to_string(p) else {
                return PatchStatus::Unknown;
            };
            let has_p1 = content.contains(PART1_INJECT);
            let has_p2 = content.contains(PART2_REPLACEMENT);
            if has_p1 && has_p2 {
                return PatchStatus::Patched;
            }
            let p1_anchor = Regex::new(PART1_ANCHOR_RE)
                .map(|re| re.is_match(&content))
                .unwrap_or(false);
            let p2_re = Regex::new(PART2_RE_PATTERN)
                .map(|re| re.is_match(&content))
                .unwrap_or(false);
            if p1_anchor || content.contains(PART1_ANCHOR) || p2_re {
                PatchStatus::Unpatched
            } else {
                PatchStatus::Unknown
            }
        }
    }
}

fn clear_ide_compile_cache() -> usize {
    let mut bases = Vec::new();
    bases.push(
        user_home_dir()
            .join("scoop")
            .join("persist")
            .join("antigravity-ide")
            .join("data")
            .join("user-data"),
    );
    if let Ok(appdata) = std::env::var("APPDATA") {
        bases.push(PathBuf::from(appdata).join("Antigravity IDE"));
    }

    let mut cleared = 0usize;
    for base in bases {
        for sub in [base.join("CachedData"), base.join("Code Cache").join("js")] {
            if sub.exists() && fs::remove_dir_all(&sub).is_ok() {
                cleared += 1;
            }
        }
    }
    cleared
}

fn format_file_busy_error(action: &str, err: &std::io::Error) -> String {
    if err.raw_os_error() == Some(32) || err.kind() == std::io::ErrorKind::PermissionDenied {
        format!(
            "Файл занят запущенным процессом Antigravity — закройте его (крестик в «Процессах» слева) и повторите. ({err})"
        )
    } else {
        format!("{action}: {err}")
    }
}

fn ensure_backup(file_path: &Path, ext: &str) -> Result<Option<PathBuf>, String> {
    let backup_path = PathBuf::from(format!("{}{}", file_path.display(), ext));
    let same_size = backup_path.exists()
        && fs::metadata(&backup_path).ok().map(|m| m.len())
            == fs::metadata(file_path).ok().map(|m| m.len());
    if !same_size {
        fs::copy(file_path, &backup_path)
            .map_err(|e| format!("Не удалось создать бэкап: {e}"))?;
        return Ok(Some(backup_path));
    }
    Ok(None)
}

/// Полный осмотр одной цели: поиск пути, размер, бэкап и статус патча.
/// Для каждой цели работа независима, поэтому её можно делать в своём потоке.
fn scan_single_target(id: PatchTargetId, overrides: &HashMap<String, String>) -> PatchTargetInfo {
    let path_str = if let Some(custom) = overrides.get(id.key()).filter(|s| !s.trim().is_empty()) {
        resolve_custom_target_path(id, custom).unwrap_or_else(|| custom.clone())
    } else {
        match id {
            PatchTargetId::Ide => find_ide_main_js(),
            PatchTargetId::Manager => find_manager_binary(),
            PatchTargetId::Agy => find_agy_binary(),
            PatchTargetId::Vscode => find_vscode_extension_js(),
        }
    };

    let p = Path::new(&path_str);
    let exists = !path_str.is_empty() && p.is_file();
    let backup_path = format!("{path_str}{}", id.backup_ext());
    let has_backup = exists && Path::new(&backup_path).is_file();
    let file_size_bytes = if exists {
        fs::metadata(p).map(|m| m.len()).unwrap_or(0)
    } else {
        0
    };
    let status = if exists {
        get_target_status(id, &path_str)
    } else {
        PatchStatus::NotFound
    };

    let (extra_binary_path, extra_binary_status) = if id == PatchTargetId::Vscode {
        if let Some(bin) = find_gemini_antigravity_binary() {
            let st = get_target_status(PatchTargetId::Agy, &bin);
            (Some(bin), Some(st))
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    PatchTargetInfo {
        id,
        path: path_str,
        status,
        has_backup,
        file_size_bytes,
        extra_binary_path,
        extra_binary_status,
    }
}

pub fn scan_targets(overrides: &HashMap<String, String>) -> PatchScanResult {
    // Цели независимы и упираются в диск (обход папок + чтение файлов),
    // поэтому осматриваем их параллельно — время ≈ самой медленной цели,
    // а не суммы всех четырёх.
    let handles: Vec<_> = PatchTargetId::ALL
        .into_iter()
        .map(|id| {
            let overrides = overrides.clone();
            std::thread::spawn(move || scan_single_target(id, &overrides))
        })
        .collect();

    let mut targets = Vec::with_capacity(handles.len());
    for (id, handle) in PatchTargetId::ALL.into_iter().zip(handles) {
        // Если поток-осмотрщик запаниковал, цель помечаем как «неизвестно»,
        // а не роняем весь скан.
        let info = handle.join().unwrap_or_else(|_| PatchTargetInfo {
            id,
            path: String::new(),
            status: PatchStatus::Unknown,
            has_backup: false,
            file_size_bytes: 0,
            extra_binary_path: None,
            extra_binary_status: None,
        });
        targets.push(info);
    }

    PatchScanResult { targets }
}

pub fn patch_target(
    target_id: PatchTargetId,
    file_path: &str,
    extra_binary_path: Option<&str>,
) -> PatchActionResult {
    let p = Path::new(file_path);
    if file_path.is_empty() || !p.is_file() {
        return PatchActionResult {
            success: false,
            target_id,
            message: "Файл цели не найден.".to_string(),
            details: Vec::new(),
        };
    }

    let mut details = Vec::new();
    let res: Result<String, String> = (|| match target_id {
        PatchTargetId::Ide => {
            if get_target_status(PatchTargetId::Ide, file_path) == PatchStatus::Patched {
                let cleared = clear_ide_compile_cache();
                if cleared > 0 {
                    details.push(format!("Очищен кэш IDE ({cleared} папок)"));
                }
                return Ok("Antigravity IDE уже пропатчен.".to_string());
            }
            if let Some(bak) = ensure_backup(p, target_id.backup_ext())? {
                details.push(format!("Создан бэкап: {}", bak.file_name().unwrap_or_default().to_string_lossy()));
            }
            let content = fs::read_to_string(p).map_err(|e| format!("Ошибка чтения main.js: {e}"))?;
            let re = Regex::new(IDE_RE_PATTERN).map_err(|e| e.to_string())?;
            let count = re.find_iter(&content).count();
            if count == 0 {
                return Err("Сигнатура патча не найдена в main.js.".to_string());
            }
            let updated = re.replace_all(&content, "${1}true");
            fs::write(p, updated.as_bytes()).map_err(|e| format!("Ошибка записи main.js: {e}"))?;
            details.push(format!("isGoogleInternal -> true ({count}x)"));
            let cleared = clear_ide_compile_cache();
            if cleared > 0 {
                details.push(format!("Очищен кэш компиляции IDE ({cleared} папок)"));
            }
            Ok("Antigravity IDE успешно пропатчен.".to_string())
        }
        PatchTargetId::Manager | PatchTargetId::Agy => {
            let gates = if target_id == PatchTargetId::Manager {
                MANAGER_GATES
            } else {
                CLI_GATES
            };
            let (status, patches) = inspect_binary_gates(p, gates)?;
            if status == PatchStatus::Patched {
                details.push("Все подходящие инструкции уже пропатчены".to_string());
                return Ok("Бинарник уже пропатчен.".to_string());
            }
            if status == PatchStatus::Unknown || patches.is_empty() {
                return Err("Сигнатура не найдена (неподдерживаемая версия или архитектура).".to_string());
            }
            if let Some(bak) = ensure_backup(p, target_id.backup_ext())? {
                details.push(format!("Создан бэкап: {}", bak.file_name().unwrap_or_default().to_string_lossy()));
            }
            let mut buf = fs::read(p).map_err(|e| format!("Ошибка чтения файла: {e}"))?;
            for (offset, fix, desc) in patches {
                let end = offset + fix.len();
                if end <= buf.len() {
                    buf[offset..end].copy_from_slice(fix);
                    details.push(format!("Патч: {desc} @ 0x{offset:x}"));
                }
            }
            fs::write(p, &buf).map_err(|e| format_file_busy_error("Ошибка записи бинарника", &e))?;
            Ok(format!("{} успешно пропатчен.", target_id.title()))
        }
        PatchTargetId::Vscode => {
            let content = fs::read_to_string(p).map_err(|e| format!("Ошибка чтения extension.js: {e}"))?;
            let mut updated = content.clone();
            let mut changed = false;

            if !updated.contains(PART1_INJECT) {
                let re1 = Regex::new(PART1_ANCHOR_RE).map_err(|e| e.to_string())?;
                if let Some(m) = re1.find(&updated) {
                    let pos = m.end();
                    updated.insert_str(pos, PART1_INJECT);
                    details.push("Часть 1: добавлена защита от повторной загрузки".to_string());
                    changed = true;
                } else if let Some(idx) = updated.find(PART1_ANCHOR) {
                    let pos = idx + PART1_ANCHOR.len();
                    updated.insert_str(pos, PART1_INJECT);
                    details.push("Часть 1: добавлена защита (fallback)".to_string());
                    changed = true;
                } else {
                    details.push("Часть 1: якорь не найден".to_string());
                }
            } else {
                details.push("Часть 1: уже пропатчено".to_string());
            }

            let re2 = Regex::new(PART2_RE_PATTERN).map_err(|e| e.to_string())?;
            if re2.is_match(&updated) {
                updated = re2.replace_all(&updated, PART2_REPLACEMENT).to_string();
                details.push("Часть 2: isChannelChanged -> false".to_string());
                changed = true;
            } else if updated.contains(PART2_REPLACEMENT) {
                details.push("Часть 2: уже пропатчено".to_string());
            } else {
                details.push("Часть 2: шаблон не найден".to_string());
            }

            if changed {
                if let Some(bak) = ensure_backup(p, target_id.backup_ext())? {
                    details.push(format!("Создан бэкап: {}", bak.file_name().unwrap_or_default().to_string_lossy()));
                }
                fs::write(p, updated.as_bytes()).map_err(|e| format!("Ошибка записи extension.js: {e}"))?;
            }

            if let Some(extra) = extra_binary_path {
                if Path::new(extra).is_file() {
                    let extra_res = patch_target(PatchTargetId::Agy, extra, None);
                    details.push(format!("Бинарник ~/.gemini/bin: {}", extra_res.message));
                }
            }

            let st = get_target_status(PatchTargetId::Vscode, file_path);
            if st == PatchStatus::Patched || changed {
                Ok("Расширение VS Code успешно пропатчено.".to_string())
            } else {
                Err("Не удалось полностью пропатчить расширение VS Code.".to_string())
            }
        }
    })();

    match res {
        Ok(message) => PatchActionResult {
            success: true,
            target_id,
            message,
            details,
        },
        Err(message) => PatchActionResult {
            success: false,
            target_id,
            message,
            details,
        },
    }
}

pub fn restore_target(
    target_id: PatchTargetId,
    file_path: &str,
    extra_binary_path: Option<&str>,
) -> PatchActionResult {
    let p = Path::new(file_path);
    if file_path.is_empty() || !p.is_file() {
        return PatchActionResult {
            success: false,
            target_id,
            message: "Файл цели не найден.".to_string(),
            details: Vec::new(),
        };
    }

    let backup_path = PathBuf::from(format!("{file_path}{}", target_id.backup_ext()));
    if !backup_path.is_file() {
        return PatchActionResult {
            success: false,
            target_id,
            message: format!(
                "Файл бэкапа ({}) не найден.",
                backup_path.file_name().unwrap_or_default().to_string_lossy()
            ),
            details: Vec::new(),
        };
    }

    let mut details = Vec::new();
    match fs::copy(&backup_path, p) {
        Ok(_) => {
            details.push(format!(
                "Восстановлено из {}",
                backup_path.file_name().unwrap_or_default().to_string_lossy()
            ));
            if target_id == PatchTargetId::Ide {
                let cleared = clear_ide_compile_cache();
                if cleared > 0 {
                    details.push(format!("Очищен кэш IDE ({cleared} папок)"));
                }
            }
            if target_id == PatchTargetId::Vscode {
                if let Some(extra) = extra_binary_path {
                    let extra_bak = PathBuf::from(format!("{extra}.agybak"));
                    if extra_bak.is_file() && fs::copy(&extra_bak, extra).is_ok() {
                        details.push("Восстановлен бинарник ~/.gemini/bin".to_string());
                    }
                }
            }
            PatchActionResult {
                success: true,
                target_id,
                message: "Оригинальный файл восстановлен из бэкапа.".to_string(),
                details,
            }
        }
        Err(e) => PatchActionResult {
            success: false,
            target_id,
            message: format_file_busy_error("Ошибка восстановления", &e),
            details,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ant_mgr_test_{name}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn patch_and_restore_ide_main_js() {
        let dir = temp_dir("ide");
        let file = dir.join("main.js");
        fs::write(&file, "fn(){resetIsTierGCPTos(),this.authService.isGoogleInternal}").unwrap();

        let file_s = file.to_string_lossy().to_string();
        assert_eq!(get_target_status(PatchTargetId::Ide, &file_s), PatchStatus::Unpatched);

        let res = patch_target(PatchTargetId::Ide, &file_s, None);
        assert!(res.success);
        assert_eq!(get_target_status(PatchTargetId::Ide, &file_s), PatchStatus::Patched);
        assert_eq!(fs::read_to_string(&file).unwrap(), "fn(){resetIsTierGCPTos(),true}");

        let rest = restore_target(PatchTargetId::Ide, &file_s, None);
        assert!(rest.success);
        assert_eq!(get_target_status(PatchTargetId::Ide, &file_s), PatchStatus::Unpatched);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn patch_and_restore_manager_x64() {
        let dir = temp_dir("mgr");
        let file = dir.join("language_server.exe");
        let raw: Vec<u8> = vec![
            0x90, 0x80, 0x78, 0x08, 0x00, 0x74, 0x12, 0x48, 0x8b, 0x44, 0x24, 0x20, 0x48, 0x89,
            0x43, 0x60, 0x90,
        ];
        fs::write(&file, &raw).unwrap();
        let file_s = file.to_string_lossy().to_string();

        assert_eq!(get_target_status(PatchTargetId::Manager, &file_s), PatchStatus::Unpatched);
        let res = patch_target(PatchTargetId::Manager, &file_s, None);
        assert!(res.success);
        assert_eq!(get_target_status(PatchTargetId::Manager, &file_s), PatchStatus::Patched);

        let patched = fs::read(&file).unwrap();
        assert_eq!(&patched[1..7], &[0xc6, 0x40, 0x08, 0x01, 0x90, 0x90]);

        let rest = restore_target(PatchTargetId::Manager, &file_s, None);
        assert!(rest.success);
        assert_eq!(fs::read(&file).unwrap(), raw);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn patch_and_restore_cli_x64() {
        let dir = temp_dir("cli");
        let file = dir.join("agy.exe");
        let raw: Vec<u8> = vec![
            0x48, 0x85, 0xc0, 0x0f, 0x84, 0x11, 0x22, 0x33, 0x44, 0x80, 0x78, 0x08, 0x00, 0x0f,
            0x85, 0xaa, 0xbb, 0xcc, 0xdd,
        ];
        fs::write(&file, &raw).unwrap();
        let file_s = file.to_string_lossy().to_string();

        assert_eq!(get_target_status(PatchTargetId::Agy, &file_s), PatchStatus::Unpatched);
        let res = patch_target(PatchTargetId::Agy, &file_s, None);
        assert!(res.success);
        assert_eq!(get_target_status(PatchTargetId::Agy, &file_s), PatchStatus::Patched);

        let patched = fs::read(&file).unwrap();
        assert_eq!(&patched[9..13], &[0x48, 0x85, 0xc0, 0x90]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn patch_and_restore_vscode() {
        let dir = temp_dir("vscode");
        let file = dir.join("extension.js");
        let raw = "async function dl(){\noutputChannel.appendLine('[INSTALL] Checking Antigravity releases...');\nconst isChannelChanged = manifestFetched && lastInstalledUrl !== releaseBaseUrl;\n}";
        fs::write(&file, raw).unwrap();
        let file_s = file.to_string_lossy().to_string();

        assert_eq!(get_target_status(PatchTargetId::Vscode, &file_s), PatchStatus::Unpatched);
        let res = patch_target(PatchTargetId::Vscode, &file_s, None);
        assert!(res.success);
        assert_eq!(get_target_status(PatchTargetId::Vscode, &file_s), PatchStatus::Patched);

        let rest = restore_target(PatchTargetId::Vscode, &file_s, None);
        assert!(rest.success);
        assert_eq!(get_target_status(PatchTargetId::Vscode, &file_s), PatchStatus::Unpatched);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn patch_and_restore_manager_x64_disp32() {
        let dir = temp_dir("mgr_disp32");
        let file = dir.join("language_server.exe");
        let raw: Vec<u8> = vec![
            0x8b, 0x44, 0x24, 0x40, 0x80, 0x78, 0x08, 0x00, 0x74, 0x47, 0x48, 0x8b, 0x94, 0x24,
            0x90, 0x00, 0x00, 0x00, 0x48, 0x89, 0x50, 0x60,
        ];
        fs::write(&file, &raw).unwrap();
        let file_s = file.to_string_lossy().to_string();

        assert_eq!(get_target_status(PatchTargetId::Manager, &file_s), PatchStatus::Unpatched);
        let res = patch_target(PatchTargetId::Manager, &file_s, None);
        assert!(res.success);
        assert_eq!(get_target_status(PatchTargetId::Manager, &file_s), PatchStatus::Patched);

        let patched = fs::read(&file).unwrap();
        assert_eq!(&patched[4..10], &[0xc6, 0x40, 0x08, 0x01, 0x90, 0x90]);

        let rest = restore_target(PatchTargetId::Manager, &file_s, None);
        assert!(rest.success);
        assert_eq!(fs::read(&file).unwrap(), raw);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ensure_backup_refreshes_stale_size() {
        let dir = temp_dir("mgr_stale_bak");
        let file = dir.join("language_server.exe");
        let bak = dir.join("language_server.exe.agybak");
        fs::write(&bak, &[0x00u8; 4]).unwrap();
        let raw: Vec<u8> = vec![
            0x8b, 0x44, 0x24, 0x40, 0x80, 0x78, 0x08, 0x00, 0x74, 0x47, 0x48, 0x8b, 0x94, 0x24,
            0x90, 0x00, 0x00, 0x00, 0x48, 0x89, 0x50, 0x60,
        ];
        fs::write(&file, &raw).unwrap();
        let file_s = file.to_string_lossy().to_string();

        let res = patch_target(PatchTargetId::Manager, &file_s, None);
        assert!(res.success);
        assert_eq!(fs::read(&bak).unwrap(), raw);

        let _ = fs::remove_dir_all(&dir);
    }
}
