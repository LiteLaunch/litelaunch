use super::*;
const ENGINES: [(&str, &str); 4] = [
    ("Поиск браузера", ""),
    ("Яндекс", "https://ya.ru/search/?text={q}"),
    ("Google", "https://www.google.com/search?q={q}"),
    ("DuckDuckGo", "https://duckduckgo.com/?q={q}"),
];
const SYSTEM: &str = "Браузер по умолчанию";
unsafe fn add(h: HWND, id: i32, value: &str) {
    let s = HSTRING::from(value);
    unsafe {
        SendDlgItemMessageW(h, id, CB_ADDSTRING, WPARAM(0), LPARAM(s.as_ptr() as isize));
    }
}
fn read(h: HWND, id: i32) -> String {
    let mut buf = [0u16; 4096];
    let n = unsafe { GetDlgItemTextW(h, id, &mut buf) };
    String::from_utf16_lossy(&buf[..n as usize])
        .trim()
        .to_owned()
}

use super::center_gdi::{MFonts, fill, text};
const CUSTOM: &str = "Свой URL…";
const PICK: &str = "Свой путь…";

pub(super) struct Fields {
    choices: Vec<(String, String)>,
    layout: Option<(RECT, u32, u32, usize, bool, bool, bool)>,
}
fn selection(h: HWND, id: i32) -> usize {
    unsafe { SendDlgItemMessageW(h, id, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0 as usize }
}
impl Fields {
    pub(super) fn create(h: HWND, cfg: &Config) -> Result<Self> {
        unsafe {
            for id in 301..=304 {
                let combo = id < 303;
                let style = if combo {
                    CBS_DROPDOWNLIST | CBS_OWNERDRAWFIXED | CBS_HASSTRINGS | WS_VSCROLL.0 as i32
                } else {
                    ES_AUTOHSCROLL
                };
                let win = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    if combo { w!("COMBOBOX") } else { w!("EDIT") },
                    w!(""),
                    WS_CHILD | WS_TABSTOP | WINDOW_STYLE(style as u32),
                    0,
                    0,
                    1,
                    1,
                    Some(h),
                    Some(HMENU(id as _)),
                    None,
                    None,
                )?;
                if !combo {
                    let cue = if id == 303 {
                        w!("https://example.org/search?q={q}")
                    } else {
                        w!("Полный путь к браузеру.exe")
                    };
                    SendMessageW(
                        win,
                        EM_SETCUEBANNER,
                        Some(WPARAM(1)),
                        Some(LPARAM(cue.as_ptr() as isize)),
                    );
                    SendMessageW(win, EM_SETLIMITTEXT, Some(WPARAM(4095)), None);
                }
            }
            for (label, _) in ENGINES {
                add(h, 301, label);
            }
            add(h, 301, CUSTOM);
            let engine = ENGINES
                .iter()
                .position(|p| p.1 == cfg.web_template)
                .unwrap_or(ENGINES.len());
            SendDlgItemMessageW(h, 301, CB_SETCURSEL, WPARAM(engine), LPARAM(0));
            if engine == ENGINES.len() {
                let _ = SetDlgItemTextW(h, 303, &HSTRING::from(&cfg.web_template));
            }
            let mut choices = vec![(SYSTEM.into(), String::new())];
            for (name, exe) in [
                ("Microsoft Edge", r"Microsoft\Edge\Application\msedge.exe"),
                ("Google Chrome", r"Google\Chrome\Application\chrome.exe"),
                ("Firefox", r"Mozilla Firefox\firefox.exe"),
                (
                    "Brave",
                    r"BraveSoftware\Brave-Browser\Application\brave.exe",
                ),
                (
                    "Яндекс Браузер",
                    r"Yandex\YandexBrowser\Application\browser.exe",
                ),
                ("Vivaldi", r"Vivaldi\Application\vivaldi.exe"),
                ("Opera", r"Programs\Opera\opera.exe"),
            ] {
                for key in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
                    if let Some(base) = std::env::var_os(key) {
                        let path = std::path::Path::new(&base).join(exe);
                        if path.is_file() {
                            choices.push((name.to_owned(), path.to_string_lossy().into_owned()));
                            break;
                        }
                    }
                }
            }
            for (name, _) in &choices {
                add(h, 302, name);
            }
            add(h, 302, PICK);
            let index = choices
                .iter()
                .position(|p| p.1.eq_ignore_ascii_case(&cfg.web_browser))
                .unwrap_or(choices.len());
            SendDlgItemMessageW(h, 302, CB_SETCURSEL, WPARAM(index), LPARAM(0));
            if index == choices.len() {
                let _ = SetDlgItemTextW(h, 304, &HSTRING::from(&cfg.web_browser));
            }
            Ok(Self {
                choices,
                layout: None,
            })
        }
    }
    pub(super) fn values(&self, h: HWND) -> std::result::Result<(String, String), String> {
        let template = if let Some((_, v)) = ENGINES.get(selection(h, 301)) {
            v.to_string()
        } else {
            let url = read(h, 303);
            if crate::browser_search::template_url(&url, "test").is_none() {
                return Err(
                    "Укажите URL с {q} после имени сайта, например https://example.org/?q={q}"
                        .into(),
                );
            }
            url
        };
        let browser = if let Some((_, v)) = self.choices.get(selection(h, 302)) {
            v.clone()
        } else {
            let input = read(h, 304);
            let path = input.trim_matches('"');
            if !std::path::Path::new(path).is_absolute()
                || !path.to_lowercase().ends_with(".exe")
                || !std::path::Path::new(path).is_file()
            {
                return Err("Укажите полный путь к существующему файлу браузера .exe".into());
            }
            path.into()
        };
        Ok((template, browser))
    }
    pub(super) fn hide(&mut self, h: HWND) {
        if self.layout.take().is_some() {
            unsafe {
                for id in 301..=304 {
                    if let Ok(c) = GetDlgItem(Some(h), id) {
                        let _ = ShowWindow(c, SW_HIDE);
                    }
                }
            }
        }
    }
    pub(super) fn paint(
        &mut self,
        h: HWND,
        dc: HDC,
        r: RECT,
        scale: f32,
        t: Theme,
        f: &MFonts,
        busy: bool,
    ) -> i32 {
        let p = |v: i32| (v as f32 * scale).round() as i32;
        let custom = [
            selection(h, 301) == ENGINES.len(),
            selection(h, 302) == self.choices.len(),
        ];
        let state = (
            r,
            t.bg,
            t.text,
            f.body.0 as usize,
            custom[0],
            custom[1],
            busy,
        );
        let update = self.layout != Some(state);
        self.layout = Some(state);
        let mut y = r.top;
        let wide = r.right - r.left >= p(425);
        let compact = r.bottom - y < p(258);
        let height = if wide {
            if compact { 44 } else { 56 }
        } else {
            62
        };
        unsafe {
            for (i, label) in ["Поисковая система", "Браузер"].iter().enumerate()
            {
                let id = 301 + i as i32;
                let combo = GetDlgItem(Some(h), id).unwrap();
                let edit = GetDlgItem(Some(h), id + 2).unwrap();
                let extra = if custom[i] { 39 } else { 0 };
                let row = RECT {
                    top: y,
                    bottom: y + p(height + extra),
                    ..r
                };
                fill(dc, row, mix(t.text, t.bg, 0.035), p(14));
                let right = r.right - p(10);
                let left = if wide {
                    right - (r.right - r.left - p(185)).min(p(330))
                } else {
                    r.left + p(10)
                };
                let top = y + if wide { p((height - 32) / 2) } else { p(24) };
                text(
                    dc,
                    f.body,
                    t.text,
                    label,
                    RECT {
                        left: r.left + p(13),
                        top: y,
                        right: if wide { left - p(4) } else { right },
                        bottom: y + p(if wide { height } else { 24 }),
                    },
                    DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
                );
                let field = RECT {
                    left: r.left + p(10),
                    right,
                    top: y + p(height),
                    bottom: y + p(height + 31),
                };
                if custom[i] {
                    fill(
                        dc,
                        field,
                        if GetFocus() == edit { t.accent } else { t.line },
                        p(12),
                    );
                    fill(
                        dc,
                        RECT {
                            left: field.left + 1,
                            right: right - 1,
                            top: field.top + 1,
                            bottom: field.bottom - 1,
                        },
                        t.bg,
                        p(12),
                    );
                }
                if update {
                    if let Ok(owner) = GetParent(h) {
                        super::settings::style_plugin_combo(combo, owner, t);
                    }
                    for c in [combo, edit] {
                        SendMessageW(
                            c,
                            WM_SETFONT,
                            Some(WPARAM(f.body.0 as usize)),
                            Some(LPARAM(0)),
                        );
                        let _ = EnableWindow(c, !busy);
                    }
                    for (idx, sz) in [(0, 30), (usize::MAX, 26)] {
                        SendMessageW(
                            combo,
                            CB_SETITEMHEIGHT,
                            Some(WPARAM(idx)),
                            Some(LPARAM(p(sz) as isize)),
                        );
                    }
                    let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW;
                    let _ = SetWindowPos(combo, None, left, top, right - left, p(245), flags);
                    if custom[i] {
                        let _ = SetWindowPos(
                            edit,
                            None,
                            field.left + p(7),
                            field.top + p(6),
                            right - field.left - p(14),
                            p(20),
                            flags,
                        );
                    } else {
                        let _ = ShowWindow(edit, SW_HIDE);
                    }
                    let _ = InvalidateRect(Some(combo), None, false);
                }
                y = row.bottom + p(8);
            }
        }
        y + p(4)
    }
}
