//! Аватарки аккаунтов: загрузка, кэш на диске, отрисовка.

use super::*;

pub(super) fn avatar_color_for(seed: &str) -> Color32 {
    const PALETTE: &[Color32] = &[
        Color32::from_rgb(58, 126, 255),
        Color32::from_rgb(142, 88, 252),
        Color32::from_rgb(16, 178, 134),
        Color32::from_rgb(232, 98, 48),
        Color32::from_rgb(218, 58, 128),
        Color32::from_rgb(18, 162, 224),
    ];
    let hash = seed
        .bytes()
        .fold(0usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize));
    PALETTE[hash % PALETTE.len()]
}

pub(super) const AVATAR_PX: u32 = 96;

/// Google отдаёт аватар нужного размера по суффиксу `=s<размер>-c`.
pub(super) fn sized_avatar_url(url: &str) -> String {
    match url.rfind('=') {
        Some(i) if url[i + 1..].starts_with('s') && !url[i + 1..].contains('/') => {
            format!("{}=s{}-c", &url[..i], AVATAR_PX)
        }
        _ if url.contains("googleusercontent.com") && !url.contains('=') => {
            format!("{url}=s{AVATAR_PX}-c")
        }
        _ => url.to_string(),
    }
}

pub(super) fn avatar_cache_path(url: &str) -> std::path::PathBuf {
    // FNV-1a: стабильное короткое имя файла для URL
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in url.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    crate::config::agent_data_dir()
        .join("avatars")
        .join(format!("{h:016x}.img"))
}

pub(super) fn decode_avatar(bytes: &[u8]) -> Result<egui::ColorImage, String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let img = img
        .resize_to_fill(AVATAR_PX, AVATAR_PX, image::imageops::FilterType::Lanczos3)
        .into_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    ))
}

/// Загружает аватар: сначала из кэша на диске, затем из сети
/// (напрямую, потом через прокси аккаунта/клиента).
pub(super) fn load_avatar_image(url: &str, proxies: &[Option<String>]) -> Result<egui::ColorImage, String> {
    let cache = avatar_cache_path(url);
    if let Ok(bytes) = std::fs::read(&cache) {
        if let Ok(img) = decode_avatar(&bytes) {
            return Ok(img);
        }
    }

    let fetch_url = sized_avatar_url(url);
    let mut last_err = String::from("нет доступа к сети");
    for proxy in proxies {
        let client = match crate::oauth::http_client_with_proxy(proxy.as_deref()) {
            Ok(c) => c,
            Err(e) => {
                last_err = e;
                continue;
            }
        };
        let resp = client
            .get(&fetch_url)
            .timeout(Duration::from_secs(12))
            .send();
        match resp {
            Ok(r) if r.status().is_success() => match r.bytes() {
                Ok(bytes) => {
                    let img = decode_avatar(&bytes)?;
                    if let Some(dir) = cache.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    let _ = std::fs::write(&cache, &bytes);
                    return Ok(img);
                }
                Err(e) => last_err = e.to_string(),
            },
            Ok(r) => last_err = format!("HTTP {}", r.status()),
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(last_err)
}

pub(super) fn render_avatar(
    ui: &mut egui::Ui,
    label: &str,
    color: Color32,
    texture: Option<&egui::TextureHandle>,
    pal: &ThemePalette,
) {
    let size = 42.0_f32;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let c = rect.center();
    let r = size * 0.5;

    if let Some(tex) = texture {
        egui::Image::new(egui::load::SizedTexture::new(tex.id(), Vec2::splat(size)))
            .corner_radius(CornerRadius::same(r as u8))
            .paint_at(ui, rect);
    } else {
        let initial = label
            .trim()
            .chars()
            .next()
            .unwrap_or('A')
            .to_uppercase()
            .to_string();
        let painter = ui.painter();
        painter.circle_filled(c, r, color);
        painter.text(
            c,
            egui::Align2::CENTER_CENTER,
            initial,
            semibold_font(16.0),
            Color32::WHITE,
        );
    }

    // Тонкая аккуратная обводка без бликов
    let ring = pal.mix(Color32::from_rgba_unmultiplied(255, 255, 255, 40), Color32::from_rgba_unmultiplied(20, 40, 80, 28));
    ui.painter().circle_stroke(c, r - 0.5, Stroke::new(1.0_f32, ring));
}
