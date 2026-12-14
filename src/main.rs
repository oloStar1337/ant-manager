#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod crash;
mod crypto;
mod db;
mod i18n;
mod lens;
mod oauth;
mod patcher;
mod protobuf;
mod proxy_relay;
mod quota;
mod runtime;
mod tray;
mod ui;
mod win_cred;

use eframe::egui;
use std::sync::Arc;

const ICON_PNG: &[u8] = include_bytes!("../images/icon.png");

#[cfg(windows)]
pub mod win_dwm {
    use core::ffi::c_void;

    // Через windows-sys: у него свои import-библиотеки, поэтому сборка
    // не зависит от наличия libdwmapi.a в MinGW.
    use windows_sys::Win32::Graphics::Dwm::{
        DwmExtendFrameIntoClientArea as dwm_extend_frame, DwmSetWindowAttribute as dwm_set_attr,
    };
    use windows_sys::Win32::UI::Controls::MARGINS;

    #[allow(non_snake_case)]
    unsafe fn DwmSetWindowAttribute(
        hwnd: isize,
        attr: u32,
        value: *const c_void,
        size: u32,
    ) -> i32 {
        dwm_set_attr(hwnd as _, attr as _, value, size)
    }

    struct Margins {
        cx_left_width: i32,
        cx_right_width: i32,
        cy_top_height: i32,
        cy_bottom_height: i32,
    }

    #[allow(non_snake_case)]
    unsafe fn DwmExtendFrameIntoClientArea(hwnd: isize, m: *const Margins) -> i32 {
        let m = &*m;
        let native = MARGINS {
            cxLeftWidth: m.cx_left_width,
            cxRightWidth: m.cx_right_width,
            cyTopHeight: m.cy_top_height,
            cyBottomHeight: m.cy_bottom_height,
        };
        dwm_extend_frame(hwnd as _, &native)
    }

    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;

    const DWMWCP_ROUND: i32 = 2;
    const DWMSBT_NONE: i32 = 1;
    const DWMSBT_TRANSIENTWINDOW: i32 = 3; // Windows 11 Acrylic frosted blur

    pub fn apply_window_glass(hwnd: isize, dark_mode: bool, acrylic_enabled: bool) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            let dark_val: i32 = if dark_mode { 1 } else { 0 };
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_val as *const i32 as *const c_void,
                4,
            );

            let corner_val: i32 = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner_val as *const i32 as *const c_void,
                4,
            );

            if acrylic_enabled {
                let margins = Margins {
                    cx_left_width: -1,
                    cx_right_width: -1,
                    cy_top_height: -1,
                    cy_bottom_height: -1,
                };
                let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

                let backdrop_val: i32 = DWMSBT_TRANSIENTWINDOW;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    &backdrop_val as *const i32 as *const c_void,
                    4,
                );
            } else {
                let margins = Margins {
                    cx_left_width: 0,
                    cx_right_width: 0,
                    cy_top_height: 0,
                    cy_bottom_height: 0,
                };
                let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

                let backdrop_val: i32 = DWMSBT_NONE;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    &backdrop_val as *const i32 as *const c_void,
                    4,
                );
            }
        }
    }
}

fn extract_hwnd(cc: &eframe::CreationContext<'_>) -> isize {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = cc.window_handle() {
            if let RawWindowHandle::Win32(win32) = handle.as_raw() {
                return win32.hwnd.get();
            }
        }
    }
    let _ = cc;
    0
}

fn load_app_icon() -> Option<Arc<egui::IconData>> {
    let img = image::load_from_memory(ICON_PNG).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(Arc::new(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    }))
}

fn configure_typography(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    for path in [
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arial.ttf",
        r"C:\Windows\Fonts\tahoma.ttf",
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "ui_regular".to_owned(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "ui_regular".to_owned());
            break;
        }
    }

    let semibold_family = egui::FontFamily::Name("semibold".into());
    let mut loaded_semibold = false;
    for path in [
        r"C:\Windows\Fonts\seguisb.ttf",
        r"C:\Windows\Fonts\segoeuib.ttf",
        r"C:\Windows\Fonts\arialbd.ttf",
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "ui_semibold".to_owned(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            let list = fonts.families.entry(semibold_family.clone()).or_default();
            list.push("ui_semibold".to_owned());
            if fonts.font_data.contains_key("ui_regular") {
                list.push("ui_regular".to_owned());
            }
            loaded_semibold = true;
            break;
        }
    }
    if !loaded_semibold {
        let fallback = fonts
            .families
            .get(&egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        fonts.families.insert(semibold_family, fallback);
    }

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts.font_data.insert(
            "ui_mono".to_owned(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .insert(0, "ui_mono".to_owned());
    }
    if fonts.font_data.contains_key("ui_regular") {
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .push("ui_regular".to_owned());
    }

    ctx.set_fonts(fonts);
}

fn main() -> eframe::Result<()> {
    // Первым делом: без консоли паника иначе молча закрывает окно.
    crash::install_panic_hook();

    // Один экземпляр: если менеджер уже запущен, будим его окно и выходим.
    let instance: tray::Instance = tray::acquire_single_instance();
    // ANT_UI_MULTI_INSTANCE — только для разработки (снимки экрана рядом с
    // рабочей копией). Запускать вместе с отдельным USERPROFILE, иначе две
    // копии будут писать в одну базу.
    if !instance.primary && std::env::var_os("ANT_UI_MULTI_INSTANCE").is_none() {
        return Ok(());
    }

    let initial_cfg = config::load_config();
    let sys_theme = if initial_cfg.dark_mode {
        egui::SystemTheme::Dark
    } else {
        egui::SystemTheme::Light
    };

    let instance = std::rc::Rc::new(instance);
    // Создано ли уже приложение: после этого повторять запуск нельзя (трей
    // и фоновые потоки уже запущены).
    let created = std::rc::Rc::new(std::cell::Cell::new(false));

    let run = |msaa: u16| {
        let mut viewport = egui::ViewportBuilder::default()
            .with_title("Ant Manager")
            .with_transparent(true)
            // Свой заголовок в стиле приложения (кнопки окна — в боковой панели).
            .with_decorations(false)
            .with_inner_size([1120.0, 750.0])
            .with_min_inner_size([880.0, 580.0]);
        if let Some(icon) = load_app_icon() {
            viewport = viewport.with_icon(icon);
        }

        let options = eframe::NativeOptions {
            viewport,
            // Сглаживание видеокартой: стеклянные панели, обводки и блики
            // рисуются своими треугольниками, а egui сглаживает края только у
            // стандартных фигур — без MSAA у них «лесенка».
            multisampling: msaa,
            ..Default::default()
        };

        let instance = instance.clone();
        let created = created.clone();
        let cfg = initial_cfg.clone();
        eframe::run_native(
            "Ant Manager",
            options,
            Box::new(move |cc| {
                created.set(true);
                // Шейдерное «жидкое стекло». Не вышло — рисуем прежним способом.
                if let Err(e) = lens::init(cc.gl.as_ref()) {
                    crash::write_entry("LENS", &format!("шейдерное стекло выключено: {e}"));
                }
                configure_typography(&cc.egui_ctx);
                cc.egui_ctx
                    .send_viewport_cmd(egui::ViewportCommand::SetTheme(sys_theme));
                let hwnd = extract_hwnd(cc);
                #[cfg(windows)]
                win_dwm::apply_window_glass(
                    hwnd,
                    cfg.dark_mode,
                    cfg.glass_backdrop && !lens::available(),
                );
                let mut app = ui::AntManagerApp::new(&cc.egui_ctx, hwnd);
                app.attach_tray(tray::init(&cc.egui_ctx, hwnd, &instance));
                Ok(Box::new(app))
            }),
        )
    };

    let mut result = run(4);
    // Видеокарта/драйвер не дали контекст с MSAA (бывает с прозрачными
    // окнами и старыми драйверами) — запускаемся без него, чем не открыться.
    if let Err(e) = &result {
        if !created.get() {
            crash::write_entry("STARTUP", &format!("MSAA x4 недоступно, запуск без него: {e}"));
            result = run(0);
        }
    }

    // Ошибка запуска окна (например, нет поддержки OpenGL/драйвера): без
    // консоли её никто не увидит, поэтому пишем в журнал и показываем.
    if let Err(e) = &result {
        crash::write_entry("STARTUP", &format!("{e}"));
        crash::show_error(&format!(
            "Не удалось открыть окно Ant Manager:\n\n{e}\n\nПодробности записаны в:\n{}",
            crash::log_path().display()
        ));
    }
    result
}
