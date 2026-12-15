//! Иконка в системном трее, меню по правому клику, всплывающие уведомления,
//! сворачивание окна в трей и защита от второго экземпляра. Всё сделано на
//! прямом Win32-FFI (импорт-библиотеки shell32/user32/kernel32 есть в
//! тулчейне), без новых крейтов.
//!
//! Данные для меню (аккаунты, активные аккаунты, автозапуск) UI-поток
//! публикует через [`update`] в общий снимок; поток трея строит меню из этого
//! снимка в момент клика и отправляет выбранное действие обратно в UI-поток
//! через канал [`TrayCommand`].

use crate::runtime::ClientTarget;
use eframe::egui;
use std::sync::mpsc::Receiver;

#[cfg(windows)]
#[path = "tray_popup.rs"]
mod tray_popup;

/// Команда из трея в UI-поток. Показ окна трей делает сам через Win32.
#[derive(Clone, Debug)]
pub enum TrayCommand {
    /// Полностью выйти из приложения.
    Quit,
    /// Переключить клиент на аккаунт (как кнопка на карточке аккаунта).
    Switch {
        account_id: String,
        target: ClientTarget,
    },
    /// Обновить квоты всех аккаунтов.
    RefreshQuotas,
    /// Включить/выключить автосмену аккаунта (тот же тумблер, что в «Настройках»).
    ToggleAutoSwitch,
    /// Включить/выключить автозапуск с Windows.
    ToggleAutostart,
}

/// Аккаунт в меню трея.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrayAccount {
    pub id: String,
    pub name: String,
    pub email: String,
    pub gemini_pct: Option<u8>,
    pub claude_pct: Option<u8>,
}

/// Снимок состояния для меню и подсказки трея.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TraySnapshot {
    pub accounts: Vec<TrayAccount>,
    /// Активные аккаунты: [Antigravity, IDE, CLI].
    pub active: [Option<String>; 3],
    pub autostart: bool,
    pub auto_switch: bool,
    /// Идёт операция с аккаунтом: пункты переключения недоступны.
    pub busy: bool,
    pub dark_mode: bool,
    pub lang: crate::i18n::Lang,
}

/// Клиенты в порядке пунктов меню (и индексов `TraySnapshot::active`).
const TARGETS: [(ClientTarget, &str); 3] = [
    (ClientTarget::Classic, "Antigravity"),
    (ClientTarget::Ide, "IDE"),
    (ClientTarget::Agy, "CLI"),
];

#[cfg(test)]
const SWITCH_BASE: usize = 1000;
#[cfg(test)]
const MAX_MENU_ACCOUNTS: usize = 100;

#[cfg(test)]
fn encode_switch_id(target_idx: usize, account_idx: usize) -> usize {
    SWITCH_BASE + target_idx * MAX_MENU_ACCOUNTS + account_idx
}

#[cfg(test)]
fn decode_switch_id(id: usize) -> Option<(usize, usize)> {
    let rel = id.checked_sub(SWITCH_BASE)?;
    let t = rel / MAX_MENU_ACCOUNTS;
    (t < TARGETS.len()).then_some((t, rel % MAX_MENU_ACCOUNTS))
}

impl TraySnapshot {
    fn email_of(&self, id: Option<&str>) -> Option<&str> {
        let id = id?;
        self.accounts
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.email.as_str())
    }

    /// Текст подсказки при наведении на иконку.
    fn tooltip(&self) -> String {
        let mut s = String::from("Ant Manager");
        for (i, (_, label)) in TARGETS.iter().enumerate() {
            if let Some(email) = self.email_of(self.active[i].as_deref()) {
                s.push_str(&format!("\n{label}: {email}"));
            }
        }
        s
    }
}

/// Выбрать из .ico запись нужного размера: наименьшую не меньше `want`,
/// иначе самую большую. Возвращает срез с данными картинки (PNG или DIB).
fn pick_ico_entry(ico: &[u8], want: u32) -> Option<&[u8]> {
    let u16_at = |o: usize| ico.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let u32_at = |o: usize| {
        ico.get(o..o + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    if u16_at(2)? != 1 {
        return None;
    }
    let count = u16_at(4)? as usize;
    let mut best: Option<(u32, usize, usize)> = None; // (размер, смещение, длина)
    let mut largest: Option<(u32, usize, usize)> = None;
    for i in 0..count {
        let e = 6 + 16 * i;
        let w = match *ico.get(e)? {
            0 => 256,
            w => w as u32,
        };
        let len = u32_at(e + 8)? as usize;
        let off = u32_at(e + 12)? as usize;
        if off.checked_add(len)? > ico.len() {
            continue;
        }
        let cand = (w, off, len);
        if w >= want && best.map_or(true, |b| w < b.0) {
            best = Some(cand);
        }
        if largest.map_or(true, |b| w > b.0) {
            largest = Some(cand);
        }
    }
    let (_, off, len) = best.or(largest)?;
    ico.get(off..off + len)
}

// ───────────────────────── Windows ─────────────────────────
#[cfg(windows)]
mod imp {
    use super::*;
    use core::ffi::c_void;
    use std::mem::{size_of, zeroed};
    use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
    use std::sync::mpsc::{self, Sender};
    use std::sync::{Mutex, OnceLock};
    use std::time::Duration;

    type Hwnd = isize;
    type Handle = isize;
    type Hicon = isize;
    type Hinstance = isize;
    type Wparam = usize;
    type Lparam = isize;
    type Lresult = isize;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(attr: *const c_void, owner: i32, name: *const u16) -> Handle;
        fn CreateEventW(attr: *const c_void, manual: i32, initial: i32, name: *const u16) -> Handle;
        fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> Handle;
        fn SetEvent(h: Handle) -> i32;
        fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
        fn GetLastError() -> u32;
        fn GetModuleHandleW(name: *const u16) -> Hinstance;
        fn CloseHandle(h: Handle) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassW(c: *const WndClassW) -> u16;
        fn RegisterWindowMessageW(name: *const u16) -> u32;
        #[allow(clippy::too_many_arguments)]
        fn CreateWindowExW(
            ex: u32,
            class: *const u16,
            name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            parent: Hwnd,
            menu: isize,
            inst: Hinstance,
            param: *const c_void,
        ) -> Hwnd;
        fn DefWindowProcW(h: Hwnd, msg: u32, w: Wparam, l: Lparam) -> Lresult;
        fn GetMessageW(msg: *mut Msg, h: Hwnd, min: u32, max: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> Lresult;
        fn PostMessageW(h: Hwnd, msg: u32, w: Wparam, l: Lparam) -> i32;
        fn PostQuitMessage(code: i32);
        fn SetForegroundWindow(h: Hwnd) -> i32;
        fn ShowWindow(h: Hwnd, cmd: i32) -> i32;
        fn IsWindowVisible(h: Hwnd) -> i32;
        fn IsIconic(h: Hwnd) -> i32;
        fn GetSystemMetrics(idx: i32) -> i32;
        fn LoadIconW(inst: Hinstance, name: *const u16) -> Hicon;
        fn CreateIconFromResourceEx(
            bits: *const u8,
            size: u32,
            icon: i32,
            ver: u32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> Hicon;
    }

    #[link(name = "shell32")]
    extern "system" {
        fn Shell_NotifyIconW(msg: u32, data: *mut NotifyIconDataW) -> i32;
    }

    #[repr(C)]
    struct WndClassW {
        style: u32,
        wnd_proc: Option<unsafe extern "system" fn(Hwnd, u32, Wparam, Lparam) -> Lresult>,
        cls_extra: i32,
        wnd_extra: i32,
        instance: Hinstance,
        icon: Hicon,
        cursor: isize,
        background: isize,
        menu_name: *const u16,
        class_name: *const u16,
    }

    #[repr(C)]
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        wparam: Wparam,
        lparam: Lparam,
        time: u32,
        pt: Point,
    }

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct NotifyIconDataW {
        cb_size: u32,
        hwnd: Hwnd,
        uid: u32,
        flags: u32,
        callback_msg: u32,
        icon: Hicon,
        tip: [u16; 128],
        state: u32,
        state_mask: u32,
        info: [u16; 256],
        timeout_version: u32,
        info_title: [u16; 64],
        info_flags: u32,
        guid: [u8; 16],
        balloon_icon: Hicon,
    }

    const ERROR_ALREADY_EXISTS: u32 = 183;
    const EVENT_MODIFY_STATE: u32 = 0x0002;
    const WAIT_OBJECT_0: u32 = 0;
    const INFINITE: u32 = 0xFFFF_FFFF;

    const WM_PAINT: u32 = 0x000F;
    const WM_APP_TRAY: u32 = 0x8000 + 1;
    const WM_APP_REFRESH: u32 = 0x8000 + 2;
    const WM_APP_NOTIFY: u32 = 0x8000 + 3;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_LBUTTONDBLCLK: u32 = 0x0203;
    const WM_RBUTTONUP: u32 = 0x0205;

    const NIM_ADD: u32 = 0;
    const NIM_MODIFY: u32 = 1;
    const NIM_DELETE: u32 = 2;
    const NIF_MESSAGE: u32 = 0x01;
    const NIF_ICON: u32 = 0x02;
    const NIF_TIP: u32 = 0x04;
    const NIF_INFO: u32 = 0x10;
    const NIIF_INFO: u32 = 0x1;
    const NIIF_ERROR: u32 = 0x3;
    const NIIF_LARGE_ICON: u32 = 0x20;

    const IDI_APPLICATION: u16 = 32512;
    const SM_CXSMICON: i32 = 49;
    const SM_CXICON: i32 = 11;

    const SW_HIDE: i32 = 0;
    const SW_SHOW: i32 = 5;
    const SW_RESTORE: i32 = 9;

    /// Иконка вшита в программу, чтобы трей не зависел от ресурсов exe
    /// (их нет в отладочной сборке и в сборке без `build.bat`).
    const ICO: &[u8] = include_bytes!("../images/icon.ico");

    static SENDER: OnceLock<Sender<TrayCommand>> = OnceLock::new();
    static CTX: OnceLock<egui::Context> = OnceLock::new();
    // Хэндл главного окна приложения — чтобы показывать/прятать его напрямую.
    static APP_HWND: OnceLock<Hwnd> = OnceLock::new();
    // Скрытое окно сообщений трея и текущая иконка.
    static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
    static TRAY_ICON: AtomicIsize = AtomicIsize::new(0);
    // Сообщение «Проводник перезапущен»: иконку надо добавить заново.
    static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

    static SNAPSHOT: Mutex<Option<TraySnapshot>> = Mutex::new(None);
    static PENDING_NOTE: Mutex<Option<(String, bool)>> = Mutex::new(None);

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn snapshot() -> TraySnapshot {
        SNAPSHOT
            .lock()
            .map(|g| g.clone().unwrap_or_default())
            .unwrap_or_default()
    }

    fn emit(cmd: TrayCommand) {
        if let Some(tx) = SENDER.get() {
            let _ = tx.send(cmd);
        }
        if app_window_hidden() {
            wake_if_hidden();
        } else if let Some(ctx) = CTX.get() {
            ctx.request_repaint();
        }
    }

    /// Принудительно будит цикл `eframe::App::update()`, когда окно спрятано
    /// в трей (`SW_HIDE`) или свёрнуто. Обычный `ctx.request_repaint()` вызывает
    /// `RedrawWindow(..., RDW_INTERNALPAINT)`, для которого Windows не генерирует
    /// `WM_PAINT` невидимым окнам; прямой `PostMessageW(hwnd, WM_PAINT, 0, 0)`
    /// доставляет сообщение в WndProc winit и запускает `RedrawRequested` → `update()`.
    pub fn wake_if_hidden() {
        if let Some(&h) = APP_HWND.get() {
            if h != 0 && app_window_hidden() {
                unsafe {
                    PostMessageW(h, WM_PAINT, 0, 0);
                }
            }
        }
    }

    /// Показать и поднять окно напрямую через Win32. Работает мгновенно и не
    /// зависит от того, крутится ли в этот момент цикл egui.
    fn show_app_window() {
        if let Some(&h) = APP_HWND.get() {
            if h != 0 {
                unsafe {
                    ShowWindow(h, SW_SHOW);
                    ShowWindow(h, SW_RESTORE);
                    SetForegroundWindow(h);
                }
            }
        }
        if let Some(ctx) = CTX.get() {
            ctx.request_repaint();
        }
    }

    /// Спрятать окно «за спиной» winit. Пока окно скрыто (`SW_HIDE`), Windows не
    /// шлёт `WM_PAINT` по `RedrawWindow`, поэтому цикл `update()` будится через
    /// `wake_if_hidden()` (`PostMessageW(..., WM_PAINT, 0, 0)`).
    pub fn hide_window(hwnd: Hwnd) {
        if hwnd != 0 {
            unsafe {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    /// Окно сейчас не видно пользователю (в трее или свёрнуто).
    fn app_window_hidden() -> bool {
        match APP_HWND.get() {
            Some(&h) if h != 0 => unsafe { IsWindowVisible(h) == 0 || IsIconic(h) != 0 },
            _ => false,
        }
    }

    /// Опубликовать состояние для меню/подсказки. Дёшево: если ничего не
    /// изменилось, поток трея не трогаем.
    pub fn update(snap: TraySnapshot) {
        let changed = match SNAPSHOT.lock() {
            Ok(mut g) => {
                if g.as_ref() == Some(&snap) {
                    false
                } else {
                    *g = Some(snap);
                    true
                }
            }
            Err(_) => false,
        };
        let h = TRAY_HWND.load(Ordering::Relaxed);
        if changed && h != 0 {
            unsafe {
                PostMessageW(h, WM_APP_REFRESH, 0, 0);
            }
        }
    }

    /// Всплывающее уведомление Windows, но только когда окно спрятано: при
    /// открытом окне хватает обычного уведомления внутри приложения.
    pub fn notify(text: &str, is_error: bool) {
        if !app_window_hidden() {
            return;
        }
        let h = TRAY_HWND.load(Ordering::Relaxed);
        if h == 0 {
            return;
        }
        if let Ok(mut g) = PENDING_NOTE.lock() {
            *g = Some((text.to_string(), is_error));
        }
        unsafe {
            PostMessageW(h, WM_APP_NOTIFY, 0, 0);
        }
    }

    fn copy_wstr(dst: &mut [u16], text: &str) {
        let src: Vec<u16> = text.encode_utf16().collect();
        let mut n = src.len().min(dst.len() - 1);
        // Не разрываем суррогатную пару при обрезке.
        if n > 0 && n < src.len() && (0xD800..0xDC00).contains(&src[n - 1]) {
            n -= 1;
        }
        dst[..n].copy_from_slice(&src[..n]);
        dst[n] = 0;
    }

    fn base_nid(hwnd: Hwnd) -> NotifyIconDataW {
        let mut nid: NotifyIconDataW = unsafe { zeroed() };
        nid.cb_size = size_of::<NotifyIconDataW>() as u32;
        nid.hwnd = hwnd;
        nid.uid = 1;
        nid
    }

    unsafe fn load_tray_icon(hinst: Hinstance) -> Hicon {
        let px = GetSystemMetrics(SM_CXSMICON).max(16);
        if let Some(bits) = pick_ico_entry(ICO, px as u32) {
            let icon =
                CreateIconFromResourceEx(bits.as_ptr(), bits.len() as u32, 1, 0x0003_0000, px, px, 0);
            if icon != 0 {
                return icon;
            }
        }
        // Запасной вариант: иконка из ресурсов exe, затем стандартная.
        let icon = LoadIconW(hinst, 1 as *const u16);
        if icon != 0 {
            return icon;
        }
        LoadIconW(0, IDI_APPLICATION as usize as *const u16)
    }

    /// Крупная иконка для уведомлений.
    unsafe fn load_large_icon() -> Hicon {
        let px = GetSystemMetrics(SM_CXICON).max(32);
        match pick_ico_entry(ICO, px as u32) {
            Some(bits) => {
                CreateIconFromResourceEx(bits.as_ptr(), bits.len() as u32, 1, 0x0003_0000, px, px, 0)
            }
            None => 0,
        }
    }

    unsafe fn add_icon(hwnd: Hwnd) {
        let mut nid = base_nid(hwnd);
        nid.flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.callback_msg = WM_APP_TRAY;
        nid.icon = TRAY_ICON.load(Ordering::Relaxed);
        copy_wstr(&mut nid.tip, &snapshot().tooltip());
        Shell_NotifyIconW(NIM_ADD, &mut nid);
    }

    unsafe fn refresh_tooltip(hwnd: Hwnd) {
        let mut nid = base_nid(hwnd);
        nid.flags = NIF_TIP;
        copy_wstr(&mut nid.tip, &snapshot().tooltip());
        Shell_NotifyIconW(NIM_MODIFY, &mut nid);
    }

    unsafe fn show_balloon(hwnd: Hwnd) {
        let Some((text, is_error)) = PENDING_NOTE.lock().ok().and_then(|mut g| g.take()) else {
            return;
        };
        let mut nid = base_nid(hwnd);
        nid.flags = NIF_INFO;
        copy_wstr(&mut nid.info_title, "Ant Manager");
        copy_wstr(&mut nid.info, &text);
        nid.info_flags = if is_error { NIIF_ERROR } else { NIIF_INFO };
        if !is_error {
            let big = load_large_icon();
            if big != 0 {
                nid.info_flags = 0x4 /* NIIF_USER */ | NIIF_LARGE_ICON;
                nid.balloon_icon = big;
            }
        }
        Shell_NotifyIconW(NIM_MODIFY, &mut nid);
    }

    fn handle_popup_cmd(cmd: TrayCommand) {
        let is_quit = matches!(cmd, TrayCommand::Quit);
        emit(cmd);
        if is_quit {
            unsafe {
                PostQuitMessage(0);
            }
        }
    }

    unsafe fn show_menu(_hwnd: Hwnd) {
        let snap = snapshot();
        tray_popup::show_popup(snap, show_app_window, handle_popup_cmd);
    }

    unsafe extern "system" fn wnd_proc(hwnd: Hwnd, msg: u32, w: Wparam, l: Lparam) -> Lresult {
        match msg {
            WM_APP_TRAY => {
                match (l & 0xFFFF) as u32 {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => show_app_window(),
                    WM_RBUTTONUP => show_menu(hwnd),
                    _ => {}
                }
                0
            }
            WM_APP_REFRESH => {
                refresh_tooltip(hwnd);
                0
            }
            WM_APP_NOTIFY => {
                show_balloon(hwnd);
                0
            }
            m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => {
                // Проводник перезапустился — иконка пропала, добавляем снова.
                add_icon(hwnd);
                0
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }

    unsafe fn run_tray() {
        let hinst = GetModuleHandleW(std::ptr::null());
        let class_name = wide("AntManagerTrayWindow");

        let wc = WndClassW {
            style: 0,
            wnd_proc: Some(wnd_proc),
            cls_extra: 0,
            wnd_extra: 0,
            instance: hinst,
            icon: 0,
            cursor: 0,
            background: 0,
            menu_name: std::ptr::null(),
            class_name: class_name.as_ptr(),
        };
        RegisterClassW(&wc);

        let taskbar_created = wide("TaskbarCreated");
        TASKBAR_CREATED.store(RegisterWindowMessageW(taskbar_created.as_ptr()), Ordering::Relaxed);

        // Обычное скрытое окно (не HWND_MESSAGE): только верхнеуровневые окна
        // получают широковещательное «TaskbarCreated».
        let win = CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            hinst,
            std::ptr::null(),
        );
        if win == 0 {
            return;
        }
        TRAY_HWND.store(win, Ordering::Relaxed);
        TRAY_ICON.store(load_tray_icon(hinst), Ordering::Relaxed);
        add_icon(win);

        let mut msg: Msg = zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        // Снимаем иконку из трея перед выходом, чтобы не оставалась «призраком».
        TRAY_HWND.store(0, Ordering::Relaxed);
        let mut nid = base_nid(win);
        Shell_NotifyIconW(NIM_DELETE, &mut nid);
    }

    /// Хэндлы единственного экземпляра. Drop не реализуем намеренно: хэндлы живут
    /// до конца процесса (ОС закроет их сама), поэтому именованный mutex держится
    /// всё время работы приложения.
    pub struct Instance {
        pub primary: bool,
        event: Handle,
    }

    const MUTEX_NAME: &str = "AntManager_SingleInstance_oloStar1337";
    const EVENT_NAME: &str = "AntManager_Show_Event_oloStar1337";

    pub fn acquire_single_instance() -> Instance {
        unsafe {
            let mutex_name = wide(MUTEX_NAME);
            let _mutex = CreateMutexW(std::ptr::null(), 0, mutex_name.as_ptr());
            let already = GetLastError() == ERROR_ALREADY_EXISTS;
            let event_name = wide(EVENT_NAME);

            if already {
                // Второй экземпляр: будим первый и выходим.
                let ev = OpenEventW(EVENT_MODIFY_STATE, 0, event_name.as_ptr());
                if ev != 0 {
                    SetEvent(ev);
                    CloseHandle(ev);
                }
                return Instance {
                    primary: false,
                    event: 0,
                };
            }

            // Первый экземпляр: событие с авто-сбросом для сигналов от будущих копий.
            let event = CreateEventW(std::ptr::null(), 0, 0, event_name.as_ptr());
            Instance {
                primary: true,
                event,
            }
        }
    }

    pub fn is_window_visible(hwnd: Hwnd) -> bool {
        if hwnd == 0 {
            return true;
        }
        unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 }
    }

    pub fn init(ctx: &egui::Context, hwnd: Hwnd, instance: &Instance) -> Receiver<TrayCommand> {
        let (tx, rx) = mpsc::channel();
        let _ = SENDER.set(tx);
        let _ = CTX.set(ctx.clone());
        let _ = APP_HWND.set(hwnd);

        std::thread::Builder::new()
            .name("tray".into())
            .spawn(|| unsafe { run_tray() })
            .ok();

        // Поток-слушатель: второй экземпляр дёргает событие — показываем окно.
        let event = instance.event;
        if event != 0 {
            std::thread::spawn(move || unsafe {
                loop {
                    let r = WaitForSingleObject(event, INFINITE);
                    if r == WAIT_OBJECT_0 {
                        show_app_window();
                    } else {
                        break;
                    }
                }
            });
        }

        // «Пульс»: гарантирует, что update() тикает, даже когда окно свёрнуто
        // в трей и winit сам не будит цикл.
        let ctx_beat = ctx.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(3));
            if app_window_hidden() {
                wake_if_hidden();
            } else {
                ctx_beat.request_repaint();
            }
        });

        rx
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn windows_accepts_embedded_icon_at_all_tray_sizes() {
            for px in [16, 20, 24, 32, 48, 64] {
                let bits = pick_ico_entry(ICO, px).unwrap();
                let icon = unsafe {
                    CreateIconFromResourceEx(
                        bits.as_ptr(),
                        bits.len() as u32,
                        1,
                        0x0003_0000,
                        px as i32,
                        px as i32,
                        0,
                    )
                };
                assert_ne!(icon, 0, "размер {px}");
            }
        }
    }
}

#[cfg(windows)]
pub use imp::{
    acquire_single_instance, hide_window, init, is_window_visible, notify, update,
    wake_if_hidden, Instance,
};

// ─────────────────────── не-Windows (заглушки) ───────────────────────
#[cfg(not(windows))]
pub struct Instance {
    pub primary: bool,
}

#[cfg(not(windows))]
pub fn acquire_single_instance() -> Instance {
    Instance { primary: true }
}

#[cfg(not(windows))]
pub fn init(_ctx: &egui::Context, _hwnd: isize, _instance: &Instance) -> Receiver<TrayCommand> {
    let (_tx, rx) = std::sync::mpsc::channel();
    rx
}

#[cfg(not(windows))]
pub fn hide_window(_hwnd: isize) {}

#[cfg(not(windows))]
pub fn wake_if_hidden() {}

#[cfg(not(windows))]
pub fn is_window_visible(_hwnd: isize) -> bool {
    true
}

#[cfg(not(windows))]
pub fn update(_snap: TraySnapshot) {}

#[cfg(not(windows))]
pub fn notify(_text: &str, _is_error: bool) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_ids_roundtrip() {
        for t in 0..TARGETS.len() {
            for a in [0, 1, 42, MAX_MENU_ACCOUNTS - 1] {
                assert_eq!(decode_switch_id(encode_switch_id(t, a)), Some((t, a)));
            }
        }
        assert_eq!(decode_switch_id(1), None);
        assert_eq!(decode_switch_id(SWITCH_BASE + TARGETS.len() * MAX_MENU_ACCOUNTS), None);
    }

    #[test]
    fn picks_best_icon_size() {
        let ico: &[u8] = include_bytes!("../images/icon.ico");
        let small = pick_ico_entry(ico, 16).expect("16");
        let big = pick_ico_entry(ico, 256).expect("256");
        assert!(small.len() < big.len());
        // Записи — PNG или DIB (BITMAPINFOHEADER начинается с 40).
        for e in [small, big] {
            assert!(e.starts_with(b"\x89PNG") || e[0] == 40);
        }
        assert!(pick_ico_entry(b"junk", 16).is_none());
    }

    #[test]
    fn tooltip_lists_active_accounts() {
        let snap = TraySnapshot {
            accounts: vec![
                TrayAccount {
                    id: "1".into(),
                    email: "a@x.com".into(),
                    ..Default::default()
                },
                TrayAccount {
                    id: "2".into(),
                    email: "b@x.com".into(),
                    ..Default::default()
                },
            ],
            active: [Some("2".into()), None, Some("1".into())],
            ..Default::default()
        };
        assert_eq!(snap.tooltip(), "Ant Manager\nAntigravity: b@x.com\nCLI: a@x.com");
    }
}
