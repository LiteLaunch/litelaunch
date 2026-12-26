//! The launcher window: a native EDIT for the query, results painted with GDI below it.
//! Win32 calls that can re-enter the window procedure are made outside the state borrow.

use crate::config::{self, Config};
use crate::icons::Icons;
use crate::pyplugin::{self, RpcAction};
use crate::search::{Action, Engine, Item, Slow};
use crate::{CMD_EXIT, CMD_NOTIFY, CMD_SHOW, apps};
use serde_json::Value;
use std::cell::RefCell;
use std::process::Child;
use std::sync::atomic::{AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCWSTR, Result, w};

fn foreground_fullscreen(hwnd: HWND) -> bool {
    unsafe {
        let active = GetForegroundWindow();
        if active.0.is_null() || active == hwnd || active == GetDesktopWindow() || active == GetShellWindow() {
            return false;
        }
        let mut class = [0u16; 64];
        let len = GetClassNameW(active, &mut class) as usize;
        if matches!(String::from_utf16_lossy(&class[..len]).as_str(),
            "WorkerW" | "Progman" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return false;
        }
        let mut bounds = RECT::default();
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let monitor = MonitorFromWindow(active, MONITOR_DEFAULTTONEAREST);
        if GetWindowRect(active, &mut bounds).is_err() || !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return false;
        }
        let screen = info.rcMonitor;
        bounds.left == screen.left && bounds.top == screen.top
            && bounds.right == screen.right && bounds.bottom == screen.bottom
    }
}

mod about;
mod hotkeys;
mod input;
mod center_gdi;
mod web_options;
mod manager;
mod settings;
pub use settings::run_settings;
mod preview;
mod dialog_jump;
mod paint;
mod theme;
mod tray;
mod worker;

use input::*;
use paint::*;
use theme::*;
use tray::*;
// Ours (WM_USER + 5) over the windows crate's constant of the same name.
use tray::NIN_BALLOONUSERCLICK;
use worker::*;


pub const CLASS: PCWSTR = w!("LiteLaunchWindow");

/// Set while show() runs: activation can bounce on the way to the foreground, and a
/// WA_INACTIVE from that must not hide the window we are bringing up.
static SHOWING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The window that was active before the launcher showed: clipboard entries are pasted there.
static PREV_FG: AtomicIsize = AtomicIsize::new(0);

const WM_APP_PY: u32 = WM_APP + 1;
const WM_APP_TRAY: u32 = WM_APP + 2;
const WM_APP_APPS: u32 = WM_APP + 3;
const WM_RESTART: u32 = WM_APP + 4;
const WM_HAS_HOTKEY: u32 = WM_APP + 5;
const HOTKEY_ID: i32 = 1;
const ID_EDIT: i32 = 100;
struct State {
    preview: Option<preview::Panel>,
    shortcuts: Vec<hotkeys::Active>,
    hwnd: HWND,
    edit: HWND,
    engine: Engine,
    items: Vec<Item>,
    /// The query the items are for (pins are keyed by it).
    query: String,
    /// While the actions menu is open: the results to go back to, with their selection.
    menu: Option<(Vec<Item>, usize, usize)>,
    sel: usize,
    top: usize,
    hover: Option<usize>,
    tracking_leave: bool,
    /// Cursor position when the window was shown; hover starts once it moves.
    mouse_anchor: Option<POINT>,
    scale: f32,
    theme: Theme,
    bg_brush: HBRUSH,
    fonts: Fonts,
    icons: Icons,
    seq: Arc<AtomicU64>,
    jobs: Sender<Job>,
    py_child: Arc<Mutex<Option<Child>>>,
    py_reply: Arc<Mutex<Option<PyReply>>>,
    /// The native plugin whose slow query may be running (cancelled by a newer query).
    slow_native: Option<usize>,
    apps_at: Instant,
    scanning: bool,
    taskbar_created: u32,
}

/// The EDIT's original window procedure. Not in State: it is needed while State is borrowed
/// (GetWindowText on the EDIT goes through the subclass).
static EDIT_PROC: AtomicIsize = AtomicIsize::new(0);
/// EDIT text color, background color and background brush, for WM_CTLCOLOREDIT —
/// which also arrives while State is borrowed (the EDIT repaints inside Win32 calls).
static EDIT_TEXT: AtomicU32 = AtomicU32::new(0);
static EDIT_BG: AtomicU32 = AtomicU32::new(0);
static EDIT_BRUSH: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Runs `f` on the state unless it is already borrowed (re-entrant message).
fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Things to do after the state borrow is released.
enum After {
    Browser(String, String, bool),
    Open(String),
    System(crate::system_actions::Operation),
    None,
    Hide,
    SetQuery(String),
    Requery,
    /// Requery and select the row with this pin key (see Item::pin_key).
    RequeryKeeping(String),
}

impl State {
    fn select(&mut self, i: usize) {
        if self.items.is_empty() {
            return;
        }
        self.sel = i.min(self.items.len() - 1);
        let rows = self.visible_rows();
        if self.sel < self.top {
            self.top = self.sel;
        } else if self.sel >= self.top + rows {
            self.top = self.sel + 1 - rows;
        }
    }

    fn query_text(&self) -> String {
        unsafe {
            let len = GetWindowTextLengthW(self.edit);
            let mut buf = vec![0u16; len as usize + 1];
            let n = GetWindowTextW(self.edit, &mut buf);
            String::from_utf16_lossy(&buf[..n as usize])
        }
    }

    /// Recomputes results for the current text; plugin queries go to the worker.
    fn run_query(&mut self) {
        let text = self.query_text();
        self.query = text.clone();
        self.menu = None;
        let seq = self.seq.fetch_add(1, Ordering::SeqCst) + 1;
        // A newer query makes the running plugin call pointless.
        if let Some(mut c) = self.py_child.lock().unwrap().take() {
            let _ = c.kill();
        }
        if let Some(n) = self.slow_native.take().and_then(|i| self.engine.natives.get(i)) {
            n.cancel();
        }
        let out = self.engine.search(&text);
        self.items = out.items;
        match out.slow {
            Some(Slow::Bookmarks(text)) => {
                self.items.push(Item::new("Поиск закладок…", "В браузерах", None, 0, Action::Nothing));
                let _ = self.jobs.send(Job { seq, kind: JobKind::Bookmarks(text) });
            }
            Some(Slow::Everything(text)) => {
                self.items.push(Item::new("Поиск файлов…","Everything",None,0,Action::Nothing));
                let _=self.jobs.send(Job{seq,kind:JobKind::Everything(text)});
            }
            Some(Slow::Py(plugin, q)) => {
                if let Some((config, settings)) = self.plugin(plugin) {
                    let icon = std::path::Path::new(&config.dir).join(&config.icon);
                    let icon = icon.exists().then(|| icon.to_string_lossy().into());
                    self.items.push(Item::new(format!("{} …", config.name), "Запрос к плагину", icon, 0, Action::Nothing));
                    let _ = self.jobs.send(Job { seq, kind: JobKind::Py { plugin, config, settings, text: q } });
                }
            }
            Some(Slow::Native(plugin, data, note)) => {
                if let Some(n) = self.engine.natives.get(plugin).cloned() {
                    let note = note.unwrap_or_else(|| "Запрос к плагину".into());
                    self.items.push(Item::new(format!("{} …", n.info.name), note, n.info.icon.clone(), 0, Action::Nothing));
                    let settings = self.engine.native_settings(plugin);
                    self.slow_native = Some(plugin);
                    let _ = self.jobs.send(Job { seq, kind: JobKind::Native { index: plugin, plugin: n, settings, data } });
                }
            }
            None => {}
        }
        self.sel = 0;
        self.top = 0;
        self.hover = None;
    }

    fn take_py_reply(&mut self, seq: u64) {
        // A queued notification for an older search must not consume a newer reply.
        if seq != self.seq.load(Ordering::SeqCst) {return;}
        let Some((_, name, reply)) = self.py_reply.lock().unwrap().take_if(|r|r.0==seq) else {return};
        self.slow_native = None;
        self.items = match reply {
            Ok(items) => items,
            Err(e) => vec![Item::new(format!("{name}: ошибка"), e, None, 0, Action::Nothing)],
        };
        // The slow answer replaces the list, pins included: put them back.
        let query = self.query.clone();
        self.engine.pin_results(&query, &mut self.items);
        self.sel = 0;
        self.top = 0;
    }

    /// A Flow plugin's config and the settings sent with its requests.
    fn plugin(&self, plugin: usize) -> Option<(crate::config::PluginConfig, Value)> {
        self.engine.cfg.plugins.get(plugin).map(|p| (p.clone(), pyplugin::file_settings(p)))
    }

    fn activate(&mut self, i: usize, admin: bool) -> After {
        let Some(item) = self.items.get(i) else { return After::None };
        match &item.action {
            Action::Launch(target) => {
                let target = target.clone();
                if !try_shell_open(&target, if admin { w!("runas") } else { w!("open") }) {
                    return After::None;
                }
                self.engine.usage.bump(&target);
                if self.engine.cfg.home_mode == "recent" && target.starts_with("shell:AppsFolder") {
                    self.engine.recent.record(&target);
                }
                After::Hide
            }
            Action::Copy(text) => {
                copy_to_clipboard(self.hwnd, text);
                After::Hide
            }
            Action::Kill(pids) => {
                crate::procs::kill(pids);
                // Give the processes a moment to exit, then refresh the list.
                std::thread::sleep(Duration::from_millis(150));
                After::Requery
            }
            Action::SetQuery(q) | Action::Complete(q) => After::SetQuery(q.clone()),
            Action::Browser(text, native) => After::Browser(self.engine.cfg.web_browser.clone(), text.clone(), *native),
            Action::Open(target) => After::Open(target.clone()),
            Action::System(op) => After::System(*op),
            Action::Shell(cmd) => {
                let cmd = cmd.clone();
                let terminal = self.engine.cfg.shell_terminal.clone();
                crate::shell::run(&mut self.engine.shell_history, &cmd, admin, &terminal);
                After::Hide
            }
            Action::Clip(text) => {
                let text = text.clone();
                copy_to_clipboard(self.hwnd, &text);
                let copy_only = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                if !copy_only {
                    crate::clip::paste_into(PREV_FG.load(Ordering::Relaxed));
                }
                After::Hide
            }
            Action::ClipForget(text) => {
                let text = text.clone();
                self.engine.clip.forget(&text);
                After::Requery
            }
            Action::ClipClear => {
                self.engine.clip.clear();
                After::Requery
            }
            Action::ShellForget(cmd) => {
                let cmd = cmd.clone();
                self.engine.shell_history.forget(&cmd);
                After::Requery
            }
            Action::Py { plugin, action } => {
                let (plugin, action) = (*plugin, action.clone());
                self.py_action(plugin, &action)
            }
            Action::Native { plugin, op, hide_first } => {
                let (plugin, op) = (*plugin, op.clone());
                if *hide_first {
                    // A dialog the plugin opens would come up under the launcher window.
                    self.preview=None;
                    hide(self.hwnd);
                }
                match self.engine.run_native(plugin, op) {
                    Ok(litelaunch_plugin::After::Nothing) => After::None,
                    Ok(litelaunch_plugin::After::Hide) => After::Hide,
                    Ok(litelaunch_plugin::After::Requery) => After::Requery,
                    Ok(litelaunch_plugin::After::SetQuery(q)) => After::SetQuery(q),
                    Err(e) => {
                        notify(self.hwnd, "LiteLaunch", &e);
                        After::Hide
                    }
                }
            }
            Action::RunAsAdmin(file) => {
                shell_open(&file.clone(), w!("runas"));
                After::Hide
            }
            Action::Reveal(file) => {
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{file}\"")).spawn();
                After::Hide
            }
            Action::OpenSettings => {
                open_settings(self.hwnd);
                After::Hide
            }
            Action::OpenManager => {
                open_manager();
                After::Hide
            }
            Action::InstallPython => {
                crate::python::install();
                After::Hide
            }
            Action::UpdateLauncher => {
                update_launcher(self.hwnd);
                After::Hide
            }
            Action::CheckUpdates => {
                check_updates(self.hwnd);
                After::Hide
            }
            Action::RemovePlugin(kw) => {
                let kw = kw.clone();
                self.engine.remove_plugin(&kw);
                After::SetQuery(String::new())
            }
            Action::Hide(target) => {
                let target = target.clone();
                self.engine.hidden.add(&target);
                After::Requery
            }
            Action::TogglePluginPin { scope, row } => {
                let (scope, row) = (scope.clone(), row.clone());
                let key = row.key.clone();
                self.engine.plugin_pins.toggle(&scope, row);
                After::RequeryKeeping(key)
            }
            Action::Nothing => After::None,
        }
    }

    /// Right arrow: replaces the results with the selected one's actions. False if it has none.
    fn open_menu(&mut self) -> bool {
        let Some(actions) = self.items.get(self.sel).map(|it| self.engine.actions(&self.query, it)).filter(|a| !a.is_empty()) else { return false };
        let results = std::mem::replace(&mut self.items, actions);
        self.menu = Some((results, self.sel, self.top));
        self.sel = 0;
        self.top = 0;
        self.hover = None;
        true
    }

    /// Left arrow / Esc in the menu: back to the results. False if no menu was open.
    fn close_menu(&mut self) -> bool {
        let Some((items, sel, top)) = self.menu.take() else { return false };
        self.items = items;
        self.sel = sel;
        self.top = top;
        self.hover = None;
        true
    }

    /// Plugin action: Flow API calls are handled here, anything else goes back to the plugin.
    fn py_action(&mut self, plugin: usize, a: &RpcAction) -> After {
        let arg = |i: usize| a.params.get(i).and_then(Value::as_str).unwrap_or_default().to_string();
        match a.method.as_str() {
            "Flow.Launcher.ChangeQuery" => return After::SetQuery(arg(0)),
            "Flow.Launcher.OpenUrl" | "Flow.Launcher.OpenDirectory" => shell_open(&arg(0), w!("open")),
            "Flow.Launcher.ShellRun" => shell_open(&format!("cmd.exe /c {}", arg(0)), w!("open")),
            "Flow.Launcher.CopyToClipboard" => copy_to_clipboard(self.hwnd, &arg(0)),
            "Flow.Launcher.ShowMsg" => notify(self.hwnd, &arg(0), &arg(1)),
            m if m.starts_with("Flow.Launcher.") => {}
            _ => {
                if let Some((config, settings)) = self.plugin(plugin) {
                    pyplugin::call(&crate::python::current().0, &config, &settings, a);
                }
            }
        }
        if a.hide { After::Hide } else { After::None }
    }
}


fn shell_open(target: &str, verb: PCWSTR) {
    try_shell_open(target, verb);
}

fn try_shell_open(target: &str, verb: PCWSTR) -> bool {
    // "cmd.exe /c ..." style targets carry their own arguments.
    let (file, params) = match target.split_once(".exe ") {
        Some((f, p)) if !target.starts_with("shell:") => (format!("{f}.exe"), p.to_string()),
        _ => (target.to_string(), String::new()),
    };
    unsafe {
        ShellExecuteW(None, verb, &HSTRING::from(file), &HSTRING::from(params), PCWSTR::null(), SW_SHOWNORMAL).0 as isize > 32
    }
}

/// Downloads and runs the newer installer (it closes and restarts the launcher).
fn update_launcher(hwnd: HWND) {
    let Some(r) = crate::update::AVAILABLE.lock().unwrap().clone() else { return };
    notify(hwnd, &format!("Скачиваю LiteLaunch {}", r.version), "Установщик запустится сам, LiteLaunch перезапустится.");
    let h = hwnd.0 as isize;
    std::thread::spawn(move || {
        if let Err(e) = crate::update::install(&r) {
            notify(HWND(h as _), "Обновление не удалось", &e);
        }
    });
}

/// "Проверить обновления": asks GitHub now and says what it found.
fn check_updates(hwnd: HWND) {
    let h = hwnd.0 as isize;
    std::thread::spawn(move || {
        let hwnd = HWND(h as _);
        match crate::update::check_now() {
            Ok(Some(r)) => announce_update(hwnd, &r),
            Ok(None) => notify(hwnd, "Обновлений нет", &format!("У вас последняя версия LiteLaunch, {}.", crate::update::CURRENT)),
            Err(e) => notify(hwnd, "Не удалось проверить обновления", &e),
        }
    });
}

fn announce_update(hwnd: HWND, r: &crate::update::Release) {
    notify(hwnd, &format!("Вышла LiteLaunch {}", r.version), "Наберите в LiteLaunch «обновить» или выберите «Обновить» в меню значка в трее.");
}

fn open_settings(hwnd: HWND) {
    if settings::activate(0) { return; }
    if std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg("--settings").spawn()).is_err() {
        unsafe { MessageBoxW(Some(hwnd), w!("Не удалось открыть настройки."), w!("LiteLaunch"), MB_ICONERROR); }
    }
}

/// The plugin manager, in a process of its own.
fn open_manager() {
    if settings::activate(3) { return; }
    // The manager may take the foreground from us.
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    let _ = std::process::Command::new(std::env::current_exe().unwrap_or_default()).arg("--plugins").spawn();
}

fn copy_to_clipboard(hwnd: HWND, text: &str) {
    let w = wide(text);
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2) {
            let p = GlobalLock(h) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                let _ = GlobalUnlock(h);
                let _ = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(h.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

fn rescan_apps(hwnd: HWND) {
    let Some(list) = with(|s| {
        if s.scanning {
            return None;
        }
        s.scanning = true;
        Some(s.engine.apps.clone())
    })
    .flatten() else {
        return;
    };
    let h = hwnd.0 as isize;
    std::thread::spawn(move || {
        let found = apps::scan();
        if !found.is_empty() {
            *list.write().unwrap() = found;
        }
        unsafe {
            let _ = PostMessageW(Some(HWND(h as _)), WM_APP_APPS, WPARAM(0), LPARAM(0));
        }
    });
}

/// Resizes to fit the results, keeping the top edge in place.
fn relayout(hwnd: HWND) {
    let Some((h, w)) = with(|s| (s.height(), s.px(s.engine.cfg.width as f32))) else { return };
    unsafe {
        let _ = SetWindowPos(hwnd, None, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn place_edit(hwnd: HWND) {
    let Some((edit, font, x, top, band, right)) = with(|s| {
        let right = s.px(s.engine.cfg.width as f32) - s.px(PAD + 12.0);
        // Without an icon the query starts just past the selected row's accent bar.
        let x = if s.engine.cfg.search_icon.is_empty() { PAD + 14.0 } else { TEXT_X };
        let (top, bottom) = s.query_band();
        (s.edit, s.fonts.input, s.px(x), top, bottom - top, right)
    }) else {
        return;
    };
    unsafe {
        // The EDIT is exactly one line tall, so centering it centers the text.
        let hdc = GetDC(Some(hwnd));
        let old = SelectObject(hdc, font.into());
        let mut tm = TEXTMETRICW::default();
        let _ = GetTextMetricsW(hdc, &mut tm);
        SelectObject(hdc, old);
        ReleaseDC(Some(hwnd), hdc);
        // Place the baseline, not the line box: the box has room for accents above the caps
        // and for descenders, so positioning "by box" puts the letters off.
        let baseline = top + (band as f32 * BASELINE_AT).round() as i32;
        let y = baseline - tm.tmAscent;
        let _ = SetWindowPos(edit, None, x, y, right - x, tm.tmHeight, SWP_NOZORDER | SWP_NOACTIVATE);
        SendMessageW(edit, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        // No inner margins: the text starts exactly at the title column.
        SendMessageW(edit, EM_SETMARGINS, Some(WPARAM((EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize)), Some(LPARAM(0)));
    }
}

fn requery(hwnd: HWND) {
    with(|s| s.run_query());
    relayout(hwnd);
}

fn set_query(hwnd: HWND, q: &str) {
    let Some(edit) = with(|s| s.edit) else { return };
    unsafe {
        // EN_CHANGE from this runs the query.
        let _ = SetWindowTextW(edit, &HSTRING::from(q));
        let n = q.encode_utf16().count();
        SendMessageW(edit, EM_SETSEL, Some(WPARAM(n)), Some(LPARAM(n as isize)));
    }
    let _ = hwnd;
}

fn hide(hwnd: HWND) {
    with(|s| {
        if s.preview.take().is_some() {
            s.top=s.top.min(s.items.len().saturating_sub(s.visible_rows()));
        }
    });
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

/// Centers the window on the monitor under the cursor, a quarter of the way down.
fn show(hwnd: HWND, query: Option<&str>) {
    let stale = with(|s| {
        s.apply_theme();
        s.apps_at.elapsed() > Duration::from_secs(600)
    });
    if stale == Some(true) {
        rescan_apps(hwnd);
    }
    let wa = unsafe {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let mon = with(|s| match s.engine.cfg.monitor.as_str() {
            "primary" => MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY),
            "active" => MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY),
            _ => MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST),
        }).unwrap_or_default();
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let wa = mi.rcWork;
        // Move first so WM_DPICHANGED fires for the target monitor before sizing.
        let _ = SetWindowPos(hwnd, None, wa.left + 1, wa.top + 1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        wa
    };
    match query {
        Some(q) => set_query(hwnd, q),
        None => {
            let keep = with(|s| s.engine.cfg.keep_last_query).unwrap_or(true);
            if keep {
                requery(hwnd);
            } else {
                set_query(hwnd, "");
            }
        }
    }
    relayout(hwnd);
    let Some((edit, w)) = with(|s| (s.edit, s.px(s.engine.cfg.width as f32))) else { return };
    unsafe {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let x = wa.left + (wa.right - wa.left - w).max(0) / 2;
        let y = with(|s| {
            let room = (wa.bottom - wa.top - s.height()).max(0);
            wa.top + match s.engine.cfg.position.as_str() {
                "center" => room / 2,
                "top" => s.px(24.0).min(room),
                _ => ((wa.bottom - wa.top) / 4).min(room),
            }
        }).unwrap_or(wa.top);
        with(|s| {
            s.mouse_anchor = Some(pt);
            SESSION_LAYOUT.store(0, Ordering::Relaxed);
            s.hover = None;
        });
        let fg = GetForegroundWindow();
        if fg != hwnd {
            PREV_FG.store(fg.0 as isize, Ordering::Relaxed);
        }
        SHOWING.store(true, Ordering::Relaxed);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        bring_to_front(hwnd);
        SHOWING.store(false, Ordering::Relaxed);
        let _ = SetFocus(Some(edit));
        SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
    }
}

/// Plain SetForegroundWindow first: after WM_HOTKEY (or AllowSetForegroundWindow from a second
/// instance) we hold the foreground right. Attaching to the foreground thread is only a fallback —
/// done up front, it hands our window that thread's activation state and deactivates it mid-show.
fn bring_to_front(hwnd: HWND) {
    unsafe {
        let _ = BringWindowToTop(hwnd);
        if SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd {
            return;
        }
        let fg_thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let me = windows::Win32::System::Threading::GetCurrentThreadId();
        let attached = fg_thread != 0 && fg_thread != me && windows::Win32::System::Threading::AttachThreadInput(me, fg_thread, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if attached {
            let _ = windows::Win32::System::Threading::AttachThreadInput(me, fg_thread, false);
        }
    }
}

fn run_after(hwnd: HWND, after: After) {
    match after {
        After::None => {}
        After::Hide => hide(hwnd),
        After::Browser(browser, text, native) => {
            if std::thread::Builder::new().spawn(move || {
                if let Err(e) = crate::browser_search::launch(browser, text, native) {
                    unsafe { MessageBoxW(None, &HSTRING::from(e), w!("Поиск в интернете"), MB_ICONERROR); }
                }
            }).is_ok() { hide(hwnd); }
        }
        After::Open(target) => {
            // Shell extensions and disconnected shares can block. No command line or elevation.
            let started = std::thread::Builder::new().spawn(move || unsafe {
                let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
                let result = ShellExecuteW(None, w!("open"), &HSTRING::from(target),
                    PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
                if initialized { CoUninitialize(); }
                if result.0 as isize <= 32 {
                    MessageBoxW(None, w!("Не удалось открыть адрес или путь."), w!("LiteLaunch"), MB_ICONERROR);
                }
            });
            if started.is_ok() { hide(hwnd); }
        }
        After::System(op) => {
            let question = HSTRING::from(format!("{}?\nСохраните открытые документы перед продолжением.", op.title()));
            let outcome = op.confirmed(|| unsafe {
                MessageBoxW(Some(hwnd), &question, w!("LiteLaunch"), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) == IDYES
            }, crate::system_actions::execute);
            match outcome {
                Some(true) => hide(hwnd),
                Some(false) => unsafe {
                    MessageBoxW(Some(hwnd), w!("Не удалось выполнить системное действие."), w!("LiteLaunch"), MB_ICONERROR);
                },
                None => {}
            }
        }
        After::SetQuery(q) => set_query(hwnd, &q),
        After::Requery => {
            let sel = with(|s| s.sel).unwrap_or(0);
            requery(hwnd);
            with(|s| s.select(sel));
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
        After::RequeryKeeping(key) => requery_keeping(hwnd, &key),
    }
}

fn activate(hwnd: HWND, index: Option<usize>, admin: bool) {
    let after = with(|s| s.activate(index.unwrap_or(s.sel), admin)).unwrap_or(After::None);
    run_after(hwnd, after);
}

fn move_selection(hwnd: HWND, delta: isize) {
    with(|s| {
        if s.items.is_empty() {
            return;
        }
        let n = s.items.len() as isize;
        let i = (s.sel as isize + delta).rem_euclid(n);
        // Paging stops at the ends instead of wrapping.
        let i = if delta.abs() > 1 { (s.sel as isize + delta).clamp(0, n - 1) } else { i };
        s.select(i as usize);
    });
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// Opens (`open`) or closes the actions menu and resizes the window. Returns whether it did.
fn toggle_menu(hwnd: HWND, open: bool) -> bool {
    let done = with(|s| if open { s.open_menu() } else { s.close_menu() }).unwrap_or(false);
    if done {
        relayout(hwnd);
    }
    done
}

/// Ctrl+P: under a plugin's keyword pins the selected row inside that plugin; elsewhere pins the
/// selected app/game to the current query. Again to unpin.
fn toggle_pin(hwnd: HWND, global: bool) {
    let Some(key) = with(|s| {
        if s.menu.is_some() {
            return None;
        }
        let item = s.items.get(s.sel)?;
        let query = s.query.clone();
        if s.engine.pin_scope(&query).is_some() {
            if global { return None; }
            return s.engine.toggle_plugin_pin(&query, item);
        }
        let target = item.target()?.to_string();
        s.engine.pins.toggle(if global { "" } else { &query }, &target);
        item.pin_key()
    })
    .flatten() else {
        return;
    };
    requery_keeping(hwnd, &key);
}

/// Ctrl+Up/Down: moves the selected pinned result within the query's (or the plugin's) pins.
fn shift_pin(hwnd: HWND, delta: isize) {
    let Some(key) = with(|s| {
        if s.query.trim().is_empty() && s.engine.cfg.home_mode != "pinned" { return None; }
        let item = s.items.get(s.sel).filter(|it| it.pinned)?;
        let key = item.pin_key()?;
        let query = s.query.clone();
        if let Some((scope, _)) = s.engine.pin_scope(&query) {
            s.engine.plugin_pins.shift(&scope, &key, delta);
        } else {
            let target = item.target()?.to_string();
            s.engine.pins.shift(&query, &target, delta);
        }
        Some(key)
    })
    .flatten() else {
        return;
    };
    requery_keeping(hwnd, &key);
}

/// Re-runs the query and keeps the selection on the row with `key` (Item::pin_key) wherever it
/// ended up.
fn requery_keeping(hwnd: HWND, key: &str) {
    requery(hwnd);
    with(|s| {
        if let Some(i) = s.items.iter().position(|it| it.pin_key().as_deref() == Some(key)) {
            s.select(i);
        }
    });
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            with(|s| s.paint(hdc));
            unsafe {
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wp.0 as _);
            unsafe {
                SetTextColor(hdc, COLORREF(EDIT_TEXT.load(Ordering::Relaxed)));
                SetBkColor(hdc, COLORREF(EDIT_BG.load(Ordering::Relaxed)));
            }
            LRESULT(EDIT_BRUSH.load(Ordering::Relaxed))
        }
        WM_COMMAND => {
            if (wp.0 & 0xFFFF) as i32 == ID_EDIT && ((wp.0 >> 16) & 0xFFFF) as u32 == EN_CHANGE {
                requery(hwnd);
            }
            LRESULT(0)
        }
        WM_HAS_HOTKEY => {
            let found=with(|s| s.shortcuts.iter().any(|key| key.chord.0.0 as usize==wp.0 && key.chord.1 as isize==lp.0));
            LRESULT(if found==Some(true) {1} else {2})
        }
        WM_HOTKEY => {
            let Some(index)=wp.0.checked_sub(HOTKEY_ID as usize) else {return LRESULT(0)};
            let Some(query)=with(|s|s.shortcuts.get(index).map(|key|key.query.clone())).flatten() else {return LRESULT(0)};
            if query.as_deref()==Some("@dialog-jump") {
                dialog_jump::jump(hwnd);
                return LRESULT(0);
            }
            let visible = unsafe { IsWindowVisible(hwnd).as_bool() && GetForegroundWindow() == hwnd };
            if visible && query.is_none() {
                hide(hwnd);
            } else if visible || !with(|s| s.engine.cfg.ignore_hotkeys_fullscreen).unwrap_or(false)
                || !foreground_fullscreen(hwnd)
            {
                show(hwnd, query.as_deref());
                if let Some(q)=query && let Some(edit)=with(|s|s.edit) {
                    let end=q.encode_utf16().count();
                    unsafe {SendMessageW(edit,EM_SETSEL,Some(WPARAM(end)),Some(LPARAM(end as isize)));}
                }
            }
            LRESULT(0)
        }
        WM_CLIPBOARDUPDATE => {
            let on = with(|s| !s.engine.cfg.clip_keyword.is_empty()).unwrap_or(false);
            if let Some(text) = on.then(crate::clip::read_new).flatten() {
                with(|s| s.engine.clip.add(text));
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE && !SHOWING.load(Ordering::Relaxed) {
                hide(hwnd);
            }
            LRESULT(0)
        }
        WM_RESTART => {
            restart(hwnd);
            LRESULT(0)
        }
        preview::DONE => {
            unsafe { let _ = InvalidateRect(Some(hwnd),None,false); }
            LRESULT(0)
        }
        WM_APP_PY => {
            with(|s| s.take_py_reply(wp.0 as u64));
            relayout(hwnd);
            LRESULT(0)
        }
        WM_APP_APPS => {
            with(|s| {
                s.scanning = false;
                s.apps_at = Instant::now();
            });
            if unsafe { IsWindowVisible(hwnd).as_bool() } {
                let sel = with(|s| s.sel).unwrap_or(0);
                requery(hwnd);
                with(|s| s.select(sel));
            }
            LRESULT(0)
        }
        WM_APP_TRAY => {
            match (lp.0 & 0xFFFF) as u32 {
                WM_LBUTTONUP => show(hwnd, None),
                WM_RBUTTONUP | WM_CONTEXTMENU => tray_menu(hwnd),
                NIN_BALLOONUSERCLICK => {
                    let folder = std::mem::take(&mut *NOTICE_FOLDER.lock().unwrap());
                    if !folder.is_empty() {
                        let _ = std::process::Command::new("explorer.exe").arg(folder).spawn();
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_COPYDATA => {
            if lp.0==0 {return LRESULT(0);}
            let cds = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
            if let Some(accepted)=unsafe{crate::everything::receive(cds)} {return LRESULT(accepted as isize);}
            if !matches!(cds.dwData,CMD_EXIT|CMD_SHOW|CMD_NOTIFY) {return LRESULT(0);}
            let text = if cds.cbData==0 {&[][..]} else if cds.lpData.is_null() || cds.cbData%2!=0 {return LRESULT(0);}
                else {unsafe { std::slice::from_raw_parts(cds.lpData as *const u16, cds.cbData as usize / 2) }};
            let text = String::from_utf16_lossy(text);
            match cds.dwData {
                CMD_EXIT => unsafe {
                    let _ = DestroyWindow(hwnd);
                },
                CMD_SHOW => show(hwnd, (!text.is_empty()).then_some(text.as_str())),
                CMD_NOTIFY => notify_from_json(hwnd, &text),
                _ => {}
            }
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            let y = ((lp.0 >> 16) & 0xFFFF) as i16 as i32;
            // Windows sends a move when the window appears under a resting cursor; that's not hover.
            let mut pt = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
            }
            let resting = with(|s| s.mouse_anchor.is_some_and(|a| a.x == pt.x && a.y == pt.y)).unwrap_or(false);
            if resting {
                return LRESULT(0);
            }
            with(|s| s.mouse_anchor = None);
            let changed = with(|s| {
                if !s.tracking_leave {
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    unsafe {
                        let _ = TrackMouseEvent(&mut t);
                    }
                    s.tracking_leave = true;
                }
                let h = s.row_at(y);
                std::mem::replace(&mut s.hover, h) != h
            });
            if changed == Some(true) {
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            with(|s| {
                s.tracking_leave = false;
                s.hover = None;
            });
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let y = ((lp.0 >> 16) & 0xFFFF) as i16 as i32;
            if let Some(i) = with(|s| s.row_at(y)).flatten() {
                with(|s| s.select(i));
                activate(hwnd, Some(i), false);
            }
            LRESULT(0)
        }
        // Right click on a result: its actions menu, like Right arrow.
        WM_RBUTTONUP => {
            let y = ((lp.0 >> 16) & 0xFFFF) as i16 as i32;
            let row = with(|s| if s.menu.is_some() { None } else { s.row_at(y) }).flatten();
            if let Some(i) = row {
                with(|s| s.select(i));
                if !toggle_menu(hwnd, true) {
                    unsafe {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16;
            with(|s| {
                let max_top = s.items.len().saturating_sub(s.visible_rows());
                s.top = if delta > 0 { s.top.saturating_sub(1) } else { (s.top + 1).min(max_top) };
                if s.sel < s.top || s.sel >= s.top + s.visible_rows() {
                    s.sel = s.sel.clamp(s.top, s.top + s.visible_rows().saturating_sub(1));
                }
            });
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            with(|s| s.apply_dpi());
            place_edit(hwnd);
            relayout(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &tray_data(hwnd));
                for i in 0..with(|s|s.shortcuts.len()).unwrap_or_default() {
                    let _=UnregisterHotKey(Some(hwnd),HOTKEY_ID+i as i32);
                }
                let _ = RemoveClipboardFormatListener(hwnd);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        m if Some(m) == with(|s| s.taskbar_created) => {
            // Explorer restarted: the tray icon is gone.
            add_tray(hwnd);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

pub fn run(show_now: bool) -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let instance = GetModuleHandleW(None)?;
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let first_run = !config::path().exists();
        let cfg = config::load();
        if cfg.read_only {
            MessageBoxW(None, w!("Не удалось прочитать config.json. Сохранение отключено. Проверьте файл и перезапустите LiteLaunch."),
                w!("LiteLaunch"), MB_ICONWARNING);
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            CLASS,
            w!("LiteLaunch"),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            cfg.width as i32,
            100,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as _, size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32);
        // A 1px glass margin is what makes DWM draw the shadow around a borderless window.
        let margins = MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 0, cyBottomHeight: 1 };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

        let edit = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            None,
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            0,
            0,
            100,
            30,
            Some(hwnd),
            Some(HMENU(ID_EDIT as _)),
            Some(instance.into()),
            None,
        )?;
        SendMessageW(edit, EM_SETCUEBANNER, Some(WPARAM(1)), Some(LPARAM(w!("…").as_ptr() as isize)));
        EDIT_PROC.store(SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_proc as *const () as isize), Ordering::Relaxed);

        let apps_list = Arc::new(RwLock::new(Vec::new()));
        let seq = Arc::new(AtomicU64::new(0));
        let py_child = Arc::new(Mutex::new(None));
        let py_reply = Arc::new(Mutex::new(None));
        let jobs = spawn_py_worker(hwnd, seq.clone(), py_child.clone(), py_reply.clone());
        crate::python::init(&cfg.python);
        let (natives, plugin_errors) = crate::plugins::load_all(&cfg.disabled_plugins);
        let natives: Vec<Arc<crate::plugins::Native>> = natives.into_iter().map(Arc::new).collect();
        let scale = GetDpiForWindow(hwnd) as f32 / 96.0;
        let state = State {
            preview: None,
            shortcuts: Vec::new(),
            hwnd,
            edit,
            engine: Engine::new(cfg.clone(), apps_list, natives),
            items: Vec::new(),
            query: String::new(),
            menu: None,
            sel: 0,
            top: 0,
            hover: None,
            tracking_leave: false,
            mouse_anchor: None,
            scale,
            theme: LIGHT,
            bg_brush: CreateSolidBrush(COLORREF(LIGHT.bg)),
            fonts: Fonts::new(scale, cfg.input_font_size),
            icons: Icons::new((ICON * scale).round() as i32),
            seq,
            jobs,
            py_child,
            py_reply,
            slow_native: None,
            apps_at: Instant::now(),
            scanning: false,
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
        };
        STATE.with(|s| *s.borrow_mut() = Some(state));
        with(|s| s.apply_theme());
        place_edit(hwnd);
        add_tray(hwnd);
        let _ = AddClipboardFormatListener(hwnd);
        rescan_apps(hwnd);
        if !plugin_errors.is_empty() {
            notify(hwnd, "LiteLaunch: плагины не загрузились", &plugin_errors.join("\n"));
        }

        let (shortcuts, errors)=hotkeys::register(hwnd,&cfg);
        with(|s|s.shortcuts=shortcuts);
        let previous=crate::update::previous_run();
        if !errors.is_empty() {
            notify(hwnd,"LiteLaunch · Горячие клавиши",&errors.join("\n"));
        } else if first_run {
            notify(
                hwnd,
                "LiteLaunch работает в фоне",
                &format!("Нажмите {}, чтобы открыть. Плагины, настройки и автозапуск — в меню значка LiteLaunch в трее.", cfg.hotkey),
            );
        } else if let Some(prev) = previous {
            notify(hwnd, &format!("LiteLaunch обновлён до {}", crate::update::CURRENT), &format!("Была версия {prev}. Плагины и настройки на месте."));
        }
        let h = hwnd.0 as isize;
        crate::update::spawn_checker(cfg.check_updates, move |r| announce_update(HWND(h as _), r));
        if show_now {
            show(hwnd, None);
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
