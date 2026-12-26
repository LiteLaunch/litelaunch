//! Opt-in Dialog Jump. Never submit the file-name field or send global keystrokes.
use super::*;
use std::path::Path;
use windows::Win32::System::Variant::VARIANT;
use windows::core::{Interface, PWSTR};
const ADDRESS: i32 = 41477;

fn class(h: HWND) -> String {
    let mut name = [0u16; 80];
    let n = unsafe { GetClassNameW(h, &mut name) };
    String::from_utf16_lossy(&name[..n as usize])
}

unsafe extern "system" fn find_address(h: HWND, data: LPARAM) -> BOOL {
    unsafe {
        if GetDlgCtrlID(h) == ADDRESS && class(h) == "Edit" {
            let mut ancestor = h;
            for expected in ["ComboBox", "ComboBoxEx32", "msctls_progress32"] {
                let Ok(parent) = GetParent(ancestor) else {
                    return BOOL(1);
                };
                if class(parent) != expected {
                    return BOOL(1);
                }
                ancestor = parent;
            }
            *(data.0 as *mut HWND) = h;
            return BOOL(0);
        }
        BOOL(1)
    }
}

fn address(win: HWND) -> Option<HWND> {
    unsafe {
        if class(win) != "#32770"
            || GetDlgItem(Some(win), 1).is_err()
            || GetDlgItem(Some(win), 2).is_err()
        {
            return None;
        }
        let mut edit = HWND::default();
        let _ = EnumChildWindows(
            Some(win),
            Some(find_address),
            LPARAM(&mut edit as *mut _ as isize),
        );
        (!edit.0.is_null()).then_some(edit)
    }
}

fn navigate(win: HWND, path: &str) -> bool {
    unsafe {
        let Some(edit) = address(win) else {
            return false;
        };
        if !Path::new(path).is_absolute()
            || path.contains(['\0', '\r', '\n'])
            || GetForegroundWindow() != win
        {
            return false;
        }
        let tid = GetWindowThreadProcessId(win, None);
        if !Path::new(path).is_dir() {
            return false;
        }
        for _ in 0..80 {
            if [VK_MENU, VK_CONTROL, VK_SHIFT, VK_LWIN, VK_RWIN]
                .iter()
                .all(|k| GetAsyncKeyState(k.0 as i32) >= 0)
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        if GetForegroundWindow() != win || GetAsyncKeyState(VK_MENU.0 as i32) < 0 {
            return false;
        }
        if !IsWindowVisible(edit).as_bool()
            && PostMessageW(Some(win), WM_KEYDOWN, WPARAM(VK_F4.0 as usize), LPARAM(1)).is_err()
        {
            return false;
        }
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(20));
            if GetForegroundWindow() != win || GetWindowThreadProcessId(win, None) != tid {
                return false;
            }
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            if GetGUIThreadInfo(tid, &mut info).is_err()
                || info.hwndFocus != edit
                || !IsWindowVisible(edit).as_bool()
            {
                continue;
            }
            if address(win) != Some(edit) {
                return false;
            }
            let value = HSTRING::from(path);
            let mut ok = 0;
            SendMessageTimeoutW(
                edit,
                WM_SETTEXT,
                WPARAM(0),
                LPARAM(value.as_ptr() as isize),
                SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
                300,
                Some(&mut ok),
            );
            if ok == 0
                || GetForegroundWindow() != win
                || GetGUIThreadInfo(tid, &mut info).is_err()
                || info.hwndFocus != edit
            {
                return false;
            }
            return PostMessageW(
                Some(edit),
                WM_KEYDOWN,
                WPARAM(VK_RETURN.0 as usize),
                LPARAM(1),
            )
            .is_ok();
        }
        false
    }
}

// Arke exposes only the leaf name in the window title. Never guess between
// distinct locations, or use a saved active pane that disagrees with the title.
#[derive(serde::Deserialize)]
struct Session {
    session_windows: Vec<Window>,
}
#[derive(serde::Deserialize)]
struct Window {
    active: usize,
    tabs: Vec<Tab>,
}
#[derive(serde::Deserialize)]
struct Tab {
    active_pane: usize,
    panes: Vec<String>,
}

fn session_path(data: &[u8], title: &str) -> Option<String> {
    let session: Session = serde_json::from_slice(data).ok()?;
    let leaf = title.strip_suffix(" - Arke")?;
    let mut candidate = None;
    for w in &session.session_windows {
        let tab = w.tabs.get(w.active)?;
        let path = tab.panes.get(tab.active_pane)?;
        if Path::new(path).file_name()?.to_str()? == leaf {
            let b = path.as_bytes();
            if b.len() < 3
                || !b[0].is_ascii_alphabetic()
                || b[1] != b':'
                || !Path::new(path).is_absolute()
                || path[2..].contains(':')
            {
                return None;
            }
            candidate = Some(path);
        }
    }
    let path = candidate?;
    for other in session
        .session_windows
        .iter()
        .flat_map(|w| &w.tabs)
        .flat_map(|t| &t.panes)
    {
        if Path::new(other).file_name() == Path::new(path).file_name() && other != path {
            return None;
        }
    }
    Some(path.to_owned())
}

fn arke_folder(h: HWND) -> Option<String> {
    use std::io::Read;
    let mut title = [0u16; 512];
    let n = unsafe { GetWindowTextW(h, &mut title) };
    let label = String::from_utf16(&title[..n as usize]).ok()?;
    let path = std::path::PathBuf::from(std::env::var_os("APPDATA")?).join(r"Arke\session.json");
    let mut data = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(262145)
        .read_to_end(&mut data)
        .ok()?;
    if data.len() > 262144 {
        return None;
    }
    session_path(&data, &label)
}

#[test]
fn arke_paths() {
    let session=br#"{"session_windows":[{"active":0,"tabs":[{"active_pane":0,"panes":["C:/src","D:/tmp"]}]}]}"#;
    assert_eq!(
        session_path(session, "src - Arke").as_deref(),
        Some("C:/src")
    );
    assert!(session_path(session, "tmp - Arke").is_none());
    let ambiguous=br#"{"session_windows":[{"active":0,"tabs":[{"active_pane":0,"panes":["C:/src","D:/src"]}]}]}"#;
    assert!(session_path(ambiguous, "src - Arke").is_none());
}

fn explorer_folder() -> Option<String> {
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        let mut folders = Vec::new();
        for i in 0..windows.Count().ok()?.min(128) {
            let Ok(disp) = windows.Item(&VARIANT::from(i)) else {
                continue;
            };
            let Ok(app) = disp.cast::<IWebBrowserApp>() else {
                continue;
            };
            let Ok(id) = app.HWND() else { continue };
            let hwnd = HWND(id.0 as _);
            if class(hwnd) != "CabinetWClass"
                || !IsWindowVisible(hwnd).as_bool()
                || IsIconic(hwnd).as_bool()
            {
                continue;
            }
            let Ok(view) = disp
                .cast::<IServiceProvider>()
                .and_then(|sp| sp.QueryService::<IShellBrowser>(&SID_STopLevelBrowser))
                .and_then(|b| b.QueryActiveShellView())
                .and_then(|v| v.GetWindow())
            else {
                continue;
            };
            if !IsWindowVisible(view).as_bool() {
                continue;
            }
            let Ok(url) = app.LocationURL() else { continue };
            let mut buf = [0u16; 32768];
            let mut len = buf.len() as u32;
            if PathCreateFromUrlW(&url, PWSTR(buf.as_mut_ptr()), &mut len, 0).is_ok() {
                let path = String::from_utf16_lossy(&buf[..len as usize]);
                if Path::new(&path).is_absolute() {
                    folders.push((hwnd, path));
                }
            }
        }
        let mut h = GetTopWindow(None).ok()?;
        for _ in 0..4096 {
            if IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && class(h) == "ArkeWindow" {
                return arke_folder(h);
            }
            if let Some((_, path)) = folders.iter().find(|(win, _)| *win == h) {
                return Some(path.clone());
            }
            h = GetWindow(h, GW_HWNDNEXT).ok()?;
        }
        None
    }
}

pub(super) fn jump(launcher: HWND) {
    unsafe {
        let target = GetForegroundWindow();
        if address(target).is_none() {
            return;
        }
        static RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if RUNNING.swap(true, Ordering::AcqRel) {
            return;
        }
        struct Guard;
        impl Drop for Guard {
            fn drop(&mut self) {
                RUNNING.store(false, Ordering::Release);
            }
        }
        let guard = Guard;
        let handles = (target.0 as usize, launcher.0 as usize);
        let _ = std::thread::Builder::new().spawn(move || {
            let _guard = guard;
            let (dialog, launcher) = (HWND(handles.0 as _), HWND(handles.1 as _));
            if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
                return;
            }
            let folder = explorer_folder();
            CoUninitialize();
            if GetForegroundWindow() != dialog {
                return;
            }
            match folder {
                Some(path) if navigate(dialog, &path) => {}
                Some(_) => tray::notify(launcher, "Переход к папке", "Адресная строка недоступна."),
                None => tray::notify(
                    launcher,
                    "Переход к папке",
                    "Не удалось определить папку. Проверьте активную вкладку Arke или Проводника.",
                ),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    thread_local! {
    static DIALOG:RefCell<Option<IFileDialog>>=const{RefCell::new(None)};
    static STEP:Cell<u32>=const{Cell::new(0)};
    static NAVIGATED:Cell<bool>=const{Cell::new(false)};
    }
    unsafe extern "system" fn timer(_: HWND, _: u32, _: usize, _: u32) {
        unsafe {
            let step = STEP.get();
            STEP.set(step + 1);
            if step == 0 {
                let win = GetActiveWindow();
                bring_to_front(win);

                let h = win.0 as usize;
                std::thread::spawn(move || {
                    navigate(HWND(h as _), r"C:\Windows\System32");
                });
            } else if step >= 4 {
                DIALOG.with(|cell| {
                    if let Some(dlg) = cell.borrow().as_ref() {
                        if let Ok(name) = dlg.GetFileName() {
                            let file = name.to_string().unwrap_or_default();
                            CoTaskMemFree(Some(name.0 as _));
                            if let Ok(folder) = dlg
                                .GetFolder()
                                .and_then(|f| f.GetDisplayName(SIGDN_FILESYSPATH))
                            {
                                let path = folder.to_string().unwrap_or_default();
                                CoTaskMemFree(Some(folder.0 as _));

                                NAVIGATED.set(
                                    path.eq_ignore_ascii_case(r"C:\Windows\System32")
                                        && file == "ll-test.txt",
                                );
                            }
                        }
                        let _ =
                            PostMessageW(Some(GetActiveWindow()), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                });
            }
        }
    }
    #[test]
    #[ignore = "requires an open Explorer or Arke folder"]
    fn explorer_location() {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            let path = explorer_folder();
            CoUninitialize();
            assert!(path.is_some_and(|p| Path::new(&p).is_dir()));
        }
    }
    #[test]
    #[ignore = "uses interactive common dialogs"]
    fn common_dialog() {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            for kind in [FileOpenDialog, FileSaveDialog] {
                let dlg: IFileDialog = CoCreateInstance(&kind, None, CLSCTX_INPROC_SERVER).unwrap();
                dlg.SetOptions(dlg.GetOptions().unwrap() | FOS_DONTADDTORECENT)
                    .unwrap();
                let start: IShellItem =
                    SHCreateItemFromParsingName(w!("C:\\Windows"), None).unwrap();
                dlg.SetFolder(&start).unwrap();
                dlg.SetFileName(w!("ll-test.txt")).unwrap();
                DIALOG.with(|d| *d.borrow_mut() = Some(dlg.clone()));
                STEP.set(0);
                NAVIGATED.set(false);
                let id = SetTimer(None, 0, 400, Some(timer));
                let result = dlg.Show(None);
                let _ = KillTimer(None, id);
                DIALOG.with(|d| *d.borrow_mut() = None);
                assert!(result.is_err() && NAVIGATED.get());
            }
            CoUninitialize();
        }
    }
}
