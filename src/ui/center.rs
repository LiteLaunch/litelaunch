//! Single settings host. Navigation changes child visibility, never the form values.
use super::super::center_gdi::{MFonts, fill, text};
use super::*;
use std::cell::Cell;

const SWITCH: u32 = WM_APP + 37;
const ABOUT: usize = 5;
const PAGES: [(&str, &str, &str); 6] = [
    ("general", "Основные", "\u{E713}"),
    ("appearance", "Внешний вид", "\u{E790}"),
    ("search", "Поиск", "\u{E721}"),
    ("plugins", "Плагины", "\u{E74C}"),
    ("hotkeys", "Горячие клавиши", "\u{E765}"),
    ("about", "О программе", "\u{E946}"),
];
const ROWS: [&[(i32, &str, &str)]; 3] = [
    &[
        (
            122,
            "Автозапуск",
            "Открывать LiteLaunch при входе в Windows",
        ),
        (
            123,
            "Полноэкранный режим",
            "Не вызывать окно горячей клавишей поверх игры",
        ),
        (
            120,
            "Запоминать запрос",
            "При открытии выделять текст прошлого запроса",
        ),
        (
            121,
            "Английская раскладка",
            "Включать при открытии строки поиска",
        ),
    ],
    &[
        (101, "Тема", "Цвета окна поиска и настроек"),
        (102, "Монитор", "Где показывать окно поиска"),
        (103, "Положение", "Расположение в рабочей области"),
        (110, "Ширина окна", "От 320 до 2000 DIP"),
    ],
    &[
        (104, "При пустом вводе", "Содержимое главной страницы"),
        (105, "Поиск программ", "Как сопоставлять запрос с названием"),
        (111, "Количество результатов", "От 1 до 30 видимых строк"),
    ],
];
fn page_index(s: &str) -> usize {
    PAGES.iter().position(|p| p.0 == s).unwrap_or(0)
}

struct Center {
    form: Snapshot,
    about: RefCell<about::About>,
    page: Cell<usize>,
    compact: Cell<bool>,
    plugins: Cell<HWND>,
    scale: Cell<f32>,
    colors: Cell<Theme>,
    fonts: RefCell<MFonts>,
}

fn control(h: HWND, id: i32) -> HWND {
    unsafe { GetDlgItem(Some(h), id).unwrap_or_default() }
}
fn bounds(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(h, &mut r);
    }
    r
}
fn invalidate(h: HWND) {
    unsafe {
        let _ = InvalidateRect(Some(h), None, false);
    }
}
fn rect(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}
const LINE: DRAW_TEXT_FORMAT = DRAW_TEXT_FORMAT(DT_SINGLELINE.0 | DT_VCENTER.0 | DT_END_ELLIPSIS.0);

impl Center {
    fn new(form: Snapshot, page: usize) -> Self {
        Self {
            form,
            about: RefCell::default(),
            page: Cell::new(page),
            compact: Cell::new(false),
            plugins: Cell::new(HWND::default()),
            scale: Cell::new(1.0),
            colors: Cell::new(LIGHT),
            fonts: RefCell::new(MFonts::new(1.0)),
        }
    }
    fn px(&self, n: i32) -> i32 {
        (n as f32 * self.scale.get()).round() as i32
    }
    fn rail(&self) -> i32 {
        if self.compact.get() { 64 } else { 196 }
    }
    fn update_theme(&self, h: HWND) {
        let index = unsafe { SendDlgItemMessageW(h, 101, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0 };
        let name = THEMES
            .get(index as usize)
            .map_or(self.form.cfg.theme.as_str(), |v| v.0);
        let dark = match name {
            "dark" | "amoled" => true,
            "light" => false,
            _ => !apps_use_light_theme(),
        };
        let theme = match name {
            "windows" => windows_theme(dark),
            "amoled" => AMOLED,
            _ if dark => DARK,
            _ => LIGHT,
        };
        self.colors.set(theme);
        let on: BOOL = dark.into();
        unsafe {
            let _ = DwmSetWindowAttribute(
                h,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &on as *const _ as _,
                size_of::<BOOL>() as u32,
            );
            for id in 101..=105 {
                if let Some(list) = popup(control(h, id)) {
                    let border = mix(theme.text, theme.bg, 0.22);
                    let _ = SetWindowSubclass(
                        list,
                        Some(popup_proc),
                        control(h, id).0 as usize,
                        border as usize,
                    );
                    let _ = DwmSetWindowAttribute(
                        list,
                        DWMWA_BORDER_COLOR,
                        &border as *const _ as _,
                        size_of::<u32>() as u32,
                    );
                }
            }
            for id in [101, 102, 103, 104, 105, 110, 111, 130, 131] {
                let _ = SetWindowTheme(
                    control(h, id),
                    if dark {
                        w!("DarkMode_Explorer")
                    } else {
                        w!("Explorer")
                    },
                    PCWSTR::null(),
                );
            }
        }
        manager::refresh_view(theme);
        invalidate(h);
        for id in [
            1, 2, 120, 121, 122, 123, 200, 201, 202, 203, 204, 205, 140, 141, 142, 143, 144, 145,
            146, 210, 130, 131, 101, 102, 103, 104, 105, 110, 111,
        ] {
            invalidate(control(h, id));
        }
    }

    fn refresh_about(&self, h: HWND) {
        let (busy, clean) = {
            let info = self.about.borrow();
            (info.busy(), info.can_clean)
        };
        for (id, enabled) in [
            (140, !busy),
            (142, !busy && clean[0]),
            (143, !busy && clean[1]),
            (146, !busy),
        ] {
            let win = control(h, id);
            unsafe {
                if !enabled && GetFocus() == win {
                    let _ = SetFocus(Some(control(h, 205)));
                }
                let _ = EnableWindow(win, enabled);
            }
            invalidate(win);
        }
        if self.page.get() == ABOUT {
            invalidate(h);
        }
    }

    fn about_action(&self, h: HWND, id: i32) {
        unsafe {
            if matches!(id, 141 | 144 | 145) {
                let target = match id {
                    141 => config::dir().display().to_string(),
                    144 => "https://github.com/LiteLaunch/litelaunch".into(),
                    _ => "https://github.com/LiteLaunch/litelaunch/releases".into(),
                };
                if ShellExecuteW(
                    Some(h),
                    w!("open"),
                    &HSTRING::from(target),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                )
                .0 as isize
                    <= 32
                {
                    MessageBoxW(
                        Some(h),
                        w!("Не удалось открыть папку или ссылку."),
                        CAPTION,
                        MB_ICONERROR,
                    );
                }
                return;
            }
            if self.about.borrow().busy() {
                return;
            }
            match id {
                140 => self.about.borrow_mut().check(h),
                146 => self.about.borrow_mut().storage(h, None),
                142 | 143 => {
                    if !self.about.borrow().can_clean[(id - 142) as usize] {
                        return;
                    }
                    let (kind, prompt) = if id == 142 {
                        (
                            about::Kind::Icons,
                            w!(
                                "Удалить кэшированные иконки каталога? При следующей загрузке каталога LiteLaunch скачает их снова."
                            ),
                        )
                    } else {
                        (
                            about::Kind::Logs,
                            w!(
                                "Удалить файлы .log из папки журналов LiteLaunch? Восстановить их будет нельзя."
                            ),
                        )
                    };
                    if MessageBoxW(
                        Some(h),
                        prompt,
                        CAPTION,
                        MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
                    ) != IDYES
                    {
                        return;
                    }
                    self.about.borrow_mut().storage(h, Some(kind));
                }
                _ => return,
            }
            self.refresh_about(h);
        }
    }

    fn select(&self, h: HWND, page: usize) {
        if page >= PAGES.len() {
            return;
        }
        if page == 3 && self.plugins.get().0.is_null() {
            match manager::create(h, self.form.cfg.clone()) {
                Ok(child) => {
                    self.plugins.set(child);
                    manager::refresh_view(self.colors.get());
                }
                Err(_) => {
                    unsafe {
                        MessageBoxW(
                            Some(h),
                            w!("Не удалось открыть раздел плагинов."),
                            CAPTION,
                            MB_ICONERROR,
                        );
                    }
                    return;
                }
            }
        }
        if page == ABOUT && !cfg!(test) {
            self.about.borrow_mut().storage(h, None);
        }
        self.page.set(page);
        self.layout(h);
        if page == ABOUT {
            self.refresh_about(h);
        }
        unsafe {
            let _ = SetFocus(Some(if page == 3 {
                self.plugins.get()
            } else {
                control(h, 200 + page as i32)
            }));
        }
    }

    fn layout(&self, h: HWND) {
        let scale = unsafe { GetDpiForWindow(h) } as f32 / 96.;
        if self.scale.replace(scale) != scale {
            self.fonts.replace(MFonts::new(scale));
            manager::refresh_view(self.colors.get());
        }
        let p = |n| self.px(n);
        let rc = bounds(h);
        let page = self.page.get();
        let place = |win: HWND, x, y, w, height, visible: bool| unsafe {
            let _ = SetWindowPos(
                win,
                None,
                x,
                y,
                w,
                height,
                SWP_NOZORDER
                    | SWP_NOACTIVATE
                    | SWP_NOREDRAW
                    | SWP_NOCOPYBITS
                    | if visible {
                        SWP_SHOWWINDOW
                    } else {
                        SWP_HIDEWINDOW
                    },
            );
        };
        place(
            control(h, 210),
            p(if self.compact.get() { 12 } else { 148 }),
            p(20),
            p(40),
            p(40),
            true,
        );
        for i in 0..PAGES.len() as i32 {
            place(
                control(h, 200 + i),
                p(10),
                p(84 + 46 * i),
                p(self.rail() - 20),
                p(40),
                true,
            );
        }
        for (tab, rows) in ROWS.iter().enumerate() {
            for (i, &(id, _, _)) in rows.iter().enumerate() {
                let y = p(88 + 78 * i as i32);
                if id >= 120 {
                    place(
                        control(h, id),
                        p(self.rail() + 24),
                        y,
                        rc.right - p(self.rail() + 48),
                        p(68),
                        tab == page,
                    );
                } else {
                    let width = if id < 110 { p(194) } else { p(74) };
                    if id < 110 {
                        unsafe {
                            SendDlgItemMessageW(
                                h,
                                id,
                                CB_SETITEMHEIGHT,
                                WPARAM(0),
                                LPARAM(p(30) as isize),
                            );
                            SendDlgItemMessageW(
                                h,
                                id,
                                CB_SETITEMHEIGHT,
                                WPARAM(usize::MAX),
                                LPARAM(p(26) as isize),
                            );
                        }
                    }
                    place(
                        control(h, id),
                        rc.right - p(if id < 110 { 42 } else { 52 }) - width,
                        y + p(if id < 110 { 18 } else { 24 }),
                        width,
                        if id < 110 { p(220) } else { p(21) },
                        tab == page,
                    );
                }
            }
        }
        place(
            control(h, 130),
            rc.right - p(232),
            p(112),
            p(180),
            p(21),
            page == 4,
        );
        place(
            control(h, 131),
            p(self.rail() + 52),
            p(235),
            rc.right - p(self.rail() + 104),
            p(78),
            page == 4,
        );
        for i in 0..4 {
            place(
                control(h, 140 + i),
                rc.right - p(232),
                p(104 + 78 * i),
                p(190),
                p(36),
                page == ABOUT,
            );
        }
        let left = p(self.rail() + 24);
        place(
            control(h, 144),
            left,
            rc.bottom - p(56),
            p(110),
            p(36),
            page == ABOUT,
        );
        place(
            control(h, 145),
            left + p(120),
            rc.bottom - p(56),
            p(110),
            p(36),
            page == ABOUT,
        );
        place(
            control(h, 146),
            rc.right - p(214),
            rc.bottom - p(56),
            p(190),
            p(36),
            page == ABOUT,
        );
        place(
            control(h, 1),
            rc.right - p(148),
            rc.bottom - p(56),
            p(124),
            p(36),
            page != 3 && page != ABOUT,
        );
        place(
            control(h, 2),
            rc.right - p(266),
            rc.bottom - p(56),
            p(106),
            p(36),
            page != 3 && page != ABOUT,
        );
        if !self.plugins.get().0.is_null() {
            place(
                self.plugins.get(),
                p(self.rail() + 1),
                p(76),
                rc.right - p(self.rail() + 1),
                rc.bottom - p(76),
                page == 3,
            );
        }
        // Publish the new geometry as a single frame, without clearing child backgrounds.
        unsafe {
            let _ = RedrawWindow(
                Some(h),
                None,
                None,
                RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_NOERASE,
            );
        }
    }

    unsafe fn field(&self, dc: HDC, r: RECT, focused: bool) {
        let t = self.colors.get();
        unsafe {
            fill(
                dc,
                r,
                if focused {
                    t.accent
                } else {
                    mix(t.text, t.bg, 0.22)
                },
                self.px(12),
            );
            fill(
                dc,
                rect(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1),
                t.bg,
                self.px(12) - 2,
            );
        }
    }

    unsafe fn combo(&self, h: HWND, dc: HDC, r: RECT, list_index: Option<u32>, selected: bool) {
        let t = self.colors.get();
        let f = self.fonts.borrow();
        let p = |v| self.px(v);
        unsafe {
            let save = SaveDC(dc);
            SetBkMode(dc, TRANSPARENT);
            let mut label = [0u16; 256];
            let right = if let Some(index) = list_index {
                fill(dc, r, t.bg, 0);
                if selected {
                    fill(
                        dc,
                        rect(r.left + p(3), r.top + p(2), r.right - p(3), r.bottom - p(2)),
                        t.sel,
                        p(10),
                    );
                    fill(
                        dc,
                        rect(r.left + p(4), r.top + p(8), r.left + p(7), r.bottom - p(8)),
                        t.accent,
                        p(3),
                    );
                }
                let len = SendMessageW(h, CB_GETLBTEXTLEN, Some(WPARAM(index as usize)), None).0;
                if (0..label.len() as isize).contains(&len) {
                    SendMessageW(
                        h,
                        CB_GETLBTEXT,
                        Some(WPARAM(index as usize)),
                        Some(LPARAM(label.as_mut_ptr() as isize)),
                    );
                }
                r.right - p(6)
            } else {
                fill(dc, r, mix(t.text, t.bg, 0.035), 0);
                self.field(dc, r, GetFocus() == h);
                let open = SendMessageW(h, CB_GETDROPPEDSTATE, None, None).0 != 0;
                GetWindowTextW(h, &mut label);
                text(
                    dc,
                    f.glyph,
                    t.muted,
                    if open { "\u{E70E}" } else { "\u{E70D}" },
                    rect(r.right - p(34), 0, r.right - p(4), r.bottom),
                    LINE | DT_CENTER,
                );
                r.right - p(34)
            };
            let n = label.iter().position(|v| *v == 0).unwrap_or(label.len());
            text(
                dc,
                f.name,
                t.text,
                &String::from_utf16_lossy(&label[..n]),
                rect(r.left + p(11), r.top, right, r.bottom),
                LINE,
            );
            let _ = RestoreDC(dc, save);
        }
    }

    unsafe fn draw(&self, d: &DRAWITEMSTRUCT) {
        unsafe {
            let p = |n| self.px(n);
            let f = self.fonts.borrow();
            let t = self.colors.get();
            let r = d.rcItem;
            let dc = d.hDC;
            let id = d.CtlID as i32;
            let save = SaveDC(dc);
            SetBkMode(dc, TRANSPARENT);
            let pressed = d.itemState.0 & ODS_SELECTED.0 != 0;
            let focus = d.itemState.0 & ODS_FOCUS.0 != 0 && d.itemState.0 & ODS_NOFOCUSRECT.0 == 0;
            if id == 210 {
                fill(dc, r, sidebar(t), 0);
                if focus || pressed {
                    fill(dc, r, t.sel, p(14));
                }
                text(
                    dc,
                    f.glyph,
                    if focus { t.accent } else { t.text },
                    if self.compact.get() {
                        "\u{E700}"
                    } else {
                        "\u{E76B}"
                    },
                    r,
                    LINE | DT_CENTER,
                );
            } else if (200..206).contains(&id) {
                let i = (id - 200) as usize;
                let active = i == self.page.get();
                fill(dc, r, sidebar(t), 0);
                if active || pressed || focus {
                    fill(
                        dc,
                        r,
                        if focus && !active {
                            mix(t.accent, t.bg, 0.12)
                        } else {
                            t.sel
                        },
                        p(14),
                    );
                }
                if active {
                    fill(dc, rect(0, p(10), p(3), p(30)), t.accent, p(3));
                }
                text(
                    dc,
                    f.glyph,
                    if active || focus { t.accent } else { t.muted },
                    PAGES[i].2,
                    if self.compact.get() {
                        r
                    } else {
                        rect(p(14), 0, p(40), r.bottom)
                    },
                    if self.compact.get() {
                        LINE | DT_CENTER
                    } else {
                        LINE
                    },
                );
                if !self.compact.get() {
                    text(
                        dc,
                        f.name,
                        t.text,
                        PAGES[i].1,
                        rect(p(46), 0, r.right - p(4), r.bottom),
                        LINE,
                    );
                }
            } else if (120..124).contains(&id) {
                let (_, title, sub) = ROWS[0].iter().find(|row| row.0 == id).unwrap();
                fill(dc, r, t.bg, 0);
                self.card(dc, r, title, sub, p(80));
                let on = GetWindowLongPtrW(d.hwndItem, GWLP_USERDATA) != 0;
                let x = r.right - p(62);
                let y = (r.bottom - p(22)) / 2;
                fill(
                    dc,
                    rect(x, y, x + p(42), y + p(22)),
                    if on { t.accent } else { t.muted },
                    p(22),
                );
                // Use the rounded track height to keep the thumb circular at fractional DPI.
                let inset = p(3);
                let diameter = p(22) - 2 * inset;
                let x = x + if on { p(42) - diameter - inset } else { inset };
                fill(
                    dc,
                    rect(x, y + inset, x + diameter, y + inset + diameter),
                    t.bg,
                    diameter,
                );
            } else if (140..=146).contains(&id) {
                let info = self.about.borrow();
                let disabled = match id {
                    140 | 146 => info.busy(),
                    142 | 143 => info.busy() || !info.can_clean[(id - 142) as usize],
                    _ => false,
                };
                fill(
                    dc,
                    r,
                    if id <= 143 {
                        mix(t.text, t.bg, 0.035)
                    } else {
                        t.bg
                    },
                    0,
                );
                let primary = id == 140 && !disabled;
                let bg = if primary { t.accent } else { t.sel };
                fill(
                    dc,
                    r,
                    if pressed && !disabled {
                        mix(t.text, bg, 0.12)
                    } else {
                        bg
                    },
                    p(12),
                );
                let mut label = [0u16; 64];
                let len = GetWindowTextW(d.hwndItem, &mut label) as usize;
                text(
                    dc,
                    f.name,
                    if disabled {
                        t.muted
                    } else if primary {
                        t.bg
                    } else {
                        t.text
                    },
                    &String::from_utf16_lossy(&label[..len]),
                    r,
                    LINE | DT_CENTER,
                );
            } else {
                fill(dc, r, t.bg, 0);
                let bg = if id == 1 { t.accent } else { t.sel };
                fill(
                    dc,
                    r,
                    if pressed { mix(t.text, bg, 0.12) } else { bg },
                    p(12),
                );
                text(
                    dc,
                    f.name,
                    if id == 1 { t.bg } else { t.text },
                    if id == 1 {
                        "Сохранить"
                    } else {
                        "Отмена"
                    },
                    r,
                    LINE | DT_CENTER,
                );
            }
            if focus && id < 200 {
                fill(
                    dc,
                    rect(p(10), r.bottom - p(4), r.right - p(10), r.bottom - p(2)),
                    if id == 1 { t.bg } else { t.accent },
                    p(2),
                );
            }
            let _ = RestoreDC(dc, save);
        }
    }

    unsafe fn card(&self, dc: HDC, r: RECT, title: &str, sub: &str, gap: i32) {
        unsafe {
            let f = self.fonts.borrow();
            let t = self.colors.get();
            let p = |n| self.px(n);
            fill(dc, r, t.line, p(16));
            fill(
                dc,
                rect(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1),
                mix(t.text, t.bg, 0.035),
                p(16) - 2,
            );
            text(
                dc,
                f.name,
                t.text,
                title,
                rect(r.left + p(18), r.top + p(9), r.right - gap, r.top + p(34)),
                LINE,
            );
            text(
                dc,
                f.body,
                t.muted,
                sub,
                rect(
                    r.left + p(18),
                    r.top + p(33),
                    r.right - gap,
                    r.bottom - p(8),
                ),
                LINE,
            );
        }
    }
    unsafe fn paint(&self, h: HWND, dc: HDC) {
        unsafe {
            let p = |n| self.px(n);
            let t = self.colors.get();
            let f = self.fonts.borrow();
            let rc = bounds(h);
            let page = self.page.get();
            let save = SaveDC(dc);
            SetBkMode(dc, TRANSPARENT);
            fill(dc, rc, t.bg, 0);
            fill(dc, rect(0, 0, p(self.rail()), rc.bottom), sidebar(t), 0);
            fill(
                dc,
                rect(p(self.rail()), 0, p(self.rail() + 1), rc.bottom),
                t.line,
                0,
            );
            if !self.compact.get() {
                text(
                    dc,
                    f.big,
                    t.text,
                    "LiteLaunch",
                    rect(p(18), p(17), p(148), p(50)),
                    LINE,
                );
                text(
                    dc,
                    f.small,
                    t.muted,
                    concat!("Версия ", env!("CARGO_PKG_VERSION")),
                    rect(p(19), p(47), p(148), p(66)),
                    LINE,
                );
            }
            text(
                dc,
                f.big,
                t.text,
                PAGES[page].1,
                rect(p(self.rail() + 26), p(15), rc.right, p(48)),
                LINE,
            );
            let hint = [
                "Запуск и поведение окна",
                "Оформление и расположение окна поиска",
                "Главная страница и выдача программ",
                "Установленные расширения и каталог",
                "Вводите названия клавиш латиницей. Запрос откроется без выполнения.",
                "Версия, обновления и локальные данные LiteLaunch",
            ][page];
            text(
                dc,
                f.body,
                t.muted,
                hint,
                rect(p(self.rail() + 27), p(45), rc.right, p(68)),
                LINE,
            );
            if !self.compact.get() {
                text(
                    dc,
                    f.small,
                    t.muted,
                    "Ctrl+Tab   Сменить раздел",
                    rect(p(18), rc.bottom - p(54), p(194), rc.bottom - p(22)),
                    LINE,
                );
            }
            if page == ABOUT {
                let info = self.about.borrow();
                let version = format!(
                    "LiteLaunch  {}  ·  {}",
                    crate::update::CURRENT,
                    std::env::consts::ARCH
                );
                let path = config::dir().display().to_string();
                let rows = [
                    (
                        version.as_str(),
                        if info.version.is_empty() {
                            "Проверка по запросу через GitHub"
                        } else {
                            &info.version
                        },
                    ),
                    ("Папка данных", path.as_str()),
                    ("Кэш иконок каталога", info.icons.as_str()),
                    ("Журналы LiteLaunch", info.logs.as_str()),
                ];
                for (i, (title, sub)) in rows.into_iter().enumerate() {
                    let top = p(88 + 78 * i as i32);
                    self.card(
                        dc,
                        rect(p(self.rail() + 24), top, rc.right - p(24), top + p(68)),
                        title,
                        sub,
                        p(228),
                    );
                }
                fill(
                    dc,
                    rect(
                        p(self.rail() + 24),
                        rc.bottom - p(76),
                        rc.right - p(24),
                        rc.bottom - p(76) + 1,
                    ),
                    t.line,
                    0,
                );
            }
            if page != 3 && page != ABOUT {
                if page == 4 {
                    let l = p(self.rail() + 24);
                    let right = rc.right - p(24);
                    self.card(
                        dc,
                        rect(l, p(88), right, p(156)),
                        "Открыть или скрыть окно",
                        "Например, Alt+Space или Ctrl+Shift+K",
                        p(236),
                    );
                    self.field(
                        dc,
                        rect(rc.right - p(242), p(106), rc.right - p(42), p(138)),
                        GetFocus() == control(h, 130),
                    );
                    let area = rect(l, p(166), right, p(340));
                    fill(dc, area, t.line, p(16));
                    fill(
                        dc,
                        rect(l + 1, p(166) + 1, right - 1, p(340) - 1),
                        mix(t.text, t.bg, 0.035),
                        p(16) - 2,
                    );
                    text(
                        dc,
                        f.name,
                        t.text,
                        "Сочетания для запросов",
                        rect(l + p(18), p(174), right - p(16), p(197)),
                        LINE,
                    );
                    text(
                        dc,
                        f.body,
                        t.muted,
                        "Примеры: Ctrl+Alt+H = ?   или   Alt+G = @dialog-jump   (папка Проводника)",
                        rect(l + p(18), p(197), right - p(14), p(220)),
                        LINE,
                    );
                    self.field(
                        dc,
                        rect(l + p(18), p(226), right - p(18), p(322)),
                        GetFocus() == control(h, 131),
                    );
                    let hints = [
                        "Клавиши    Ctrl, Alt, Shift, Win   +   A–Z, 0–9, F1–F24, Space, Tab, Enter, `",
                        "Enter   Открыть         Tab   Дополнить         →   Действия         Esc   Закрыть",
                        "Ctrl+P   Закрепить         Ctrl+Shift+P   На главную         Alt+1…9   Выбрать результат",
                    ];
                    for (i, line) in hints.iter().enumerate() {
                        let top = p(349 + i as i32 * 21);
                        text(
                            dc,
                            f.body,
                            if i == 0 { t.text } else { t.muted },
                            line,
                            rect(l, top, right, top + p(21)),
                            LINE,
                        );
                    }
                }
                for (i, &(id, title, sub)) in
                    ROWS.get(page).copied().unwrap_or(&[]).iter().enumerate()
                {
                    if id >= 120 {
                        continue;
                    }
                    let y = p(88 + 78 * i as i32);
                    self.card(
                        dc,
                        rect(p(self.rail() + 24), y, rc.right - p(24), y + p(68)),
                        title,
                        sub,
                        p(248),
                    );
                    if id >= 110 {
                        self.field(
                            dc,
                            rect(rc.right - p(136), y + p(18), rc.right - p(42), y + p(50)),
                            GetFocus() == control(h, id),
                        );
                    }
                }
                if page == 1 && rc.bottom >= p(574) {
                    let width = GetDlgItemInt(h, 110, None, false).clamp(320, 2000);
                    let center = (p(self.rail()) + rc.right) / 2;
                    let half = ((rc.right - p(self.rail() + 68)) as f32
                        * (0.25 + 0.25 * width as f32 / 2000.0))
                        as i32;
                    let l = center - half;
                    let r = center + half;
                    text(
                        dc,
                        f.small,
                        t.muted,
                        "Предпросмотр",
                        rect(l, p(396), r, p(419)),
                        LINE,
                    );
                    fill(dc, rect(l, p(420), r, p(491)), t.line, p(18));
                    fill(
                        dc,
                        rect(l + 1, p(420) + 1, r - 1, p(491) - 1),
                        t.bg,
                        p(18) - 2,
                    );
                    text(
                        dc,
                        f.glyph,
                        t.accent,
                        "\u{E721}",
                        rect(l + p(14), p(420), l + p(38), p(455)),
                        LINE,
                    );
                    text(
                        dc,
                        f.name,
                        t.text,
                        "блок",
                        rect(l + p(44), p(420), r - p(8), p(455)),
                        LINE,
                    );
                    fill(dc, rect(l + p(6), p(455), r - p(6), p(485)), t.sel, p(10));
                    fill(dc, rect(l + p(6), p(462), l + p(9), p(478)), t.accent, p(3));
                    text(
                        dc,
                        f.body,
                        t.text,
                        "Блокнот",
                        rect(l + p(44), p(455), r - p(44), p(485)),
                        LINE,
                    );
                    text(
                        dc,
                        f.small,
                        t.muted,
                        "Alt+1",
                        rect(r - p(56), p(455), r - p(10), p(485)),
                        LINE,
                    );
                }
                fill(
                    dc,
                    rect(
                        p(self.rail() + 24),
                        rc.bottom - p(76),
                        rc.right - p(24),
                        rc.bottom - p(76) + 1,
                    ),
                    t.line,
                    0,
                );
                text(
                    dc,
                    f.small,
                    t.muted,
                    "Сохранение перезапустит лаунчер",
                    rect(
                        p(self.rail() + 26),
                        rc.bottom - p(56),
                        rc.right - p(276),
                        rc.bottom - p(20),
                    ),
                    LINE,
                );
            }
            let _ = RestoreDC(dc, save);
        }
    }
}
fn sidebar(t: Theme) -> u32 {
    mix(t.text, t.bg, 0.03)
}

// Keep native dropdown interaction, keyboard handling and accessibility.
fn popup(combo: HWND) -> Option<HWND> {
    let mut info = COMBOBOXINFO {
        cbSize: size_of::<COMBOBOXINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        GetComboBoxInfo(combo, &mut info).ok()?;
    }
    (!info.hwndList.0.is_null()).then_some(info.hwndList)
}

// The native ComboLBox has its own non-client frame outside the owner-drawn rows.
unsafe extern "system" fn popup_proc(
    h: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    border: usize,
) -> LRESULT {
    unsafe {
        match msg {
            WM_NCDESTROY => {
                let _ = RemoveWindowSubclass(h, Some(popup_proc), id);
            }
            WM_WINDOWPOSCHANGING if lp.0 != 0 => {
                let pos = &mut *(lp.0 as *mut WINDOWPOS);
                if !pos.flags.contains(SWP_NOMOVE) && !pos.flags.contains(SWP_NOSIZE) {
                    let mut combo = RECT::default();
                    let mut monitor = MONITORINFO {
                        cbSize: size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    let owner = HWND(id as _);
                    if GetWindowRect(owner, &mut combo).is_ok()
                        && GetMonitorInfoW(
                            MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
                            &mut monitor,
                        )
                        .as_bool()
                    {
                        let gap = GetDpiForWindow(owner) as i32 * 4 / 96;
                        if pos.y == combo.bottom && pos.y + pos.cy + gap <= monitor.rcWork.bottom {
                            pos.y += gap;
                        } else if pos.y + pos.cy == combo.top && pos.y - gap >= monitor.rcWork.top {
                            pos.y -= gap;
                        }
                    }
                }
            }
            WM_SIZE | WM_NCPAINT | WM_PAINT => {
                // Rows touch the rounded corners, so finish the outline after painting.
                let painted = (msg == WM_PAINT).then(|| DefSubclassProc(h, msg, wp, lp));
                let mut r = RECT::default();
                if GetWindowRect(h, &mut r).is_ok() && r.right > r.left && r.bottom > r.top {
                    let diameter = (GetDpiForWindow(h) as i32 * 12 / 96).max(4);
                    let shape = CreateRoundRectRgn(
                        0,
                        0,
                        r.right - r.left + 1,
                        r.bottom - r.top + 1,
                        diameter,
                        diameter,
                    );
                    if !shape.0.is_null() {
                        if msg == WM_SIZE {
                            let old = CreateRectRgn(0, 0, 0, 0);
                            let _ = GetWindowRgn(h, old);
                            // SetWindowRgn can send another size notification.
                            let same = EqualRgn(old, shape).as_bool();
                            let _ = DeleteObject(old.into());
                            if same || SetWindowRgn(h, Some(shape), false) == 0 {
                                let _ = DeleteObject(shape.into());
                            }
                        } else {
                            let dc = GetWindowDC(Some(h));
                            let brush = CreateSolidBrush(COLORREF(border as u32));
                            let _ = FrameRgn(dc, shape, brush, 1, 1);
                            let _ = DeleteObject(brush.into());
                            let _ = DeleteObject(shape.into());
                            ReleaseDC(Some(h), dc);
                            return painted.unwrap_or(LRESULT(0));
                        }
                    }
                }
                if let Some(result) = painted {
                    return result;
                }
            }
            _ => {}
        }
        DefSubclassProc(h, msg, wp, lp)
    }
}

pub(in crate::ui) fn style_plugin_combo(combo: HWND, center: HWND, theme: Theme) {
    unsafe {
        let _ = SetWindowSubclass(combo, Some(combo_proc), 1, center.0 as usize);
        if let Some(list) = popup(combo) {
            let border = mix(theme.text, theme.bg, 0.22);
            let _ = SetWindowSubclass(list, Some(popup_proc), combo.0 as usize, border as usize);
            let _ = DwmSetWindowAttribute(list, DWMWA_BORDER_COLOR, &border as *const _ as _, size_of::<u32>() as u32);
        }
    }
}

unsafe extern "system" fn combo_proc(
    h: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _data: usize,
) -> LRESULT {
    unsafe {
        if msg == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(h, Some(combo_proc), id);
        }
        if matches!(msg, WM_PAINT | WM_PRINTCLIENT)
            && let Ok(parent) = GetParent(h)
        {
            let owner = if _data == 0 { parent } else { HWND(_data as _) };
            let ptr = GetWindowLongPtrW(owner, GWLP_USERDATA) as *const Center;
            if !ptr.is_null() {
                let mut ps = PAINTSTRUCT::default();
                let dc = if msg == WM_PAINT {
                    BeginPaint(h, &mut ps)
                } else {
                    HDC(wp.0 as _)
                };
                (*ptr).combo(h, dc, bounds(h), None, false);
                if msg == WM_PAINT {
                    let _ = EndPaint(h, &ps);
                }
                return LRESULT(0);
            }
        }
        let result = DefSubclassProc(h, msg, wp, lp);
        if matches!(
            msg,
            WM_SETFOCUS | WM_KILLFOCUS | CB_SETCURSEL | WM_KEYDOWN | WM_LBUTTONUP | CB_SHOWDROPDOWN
        ) {
            invalidate(h);
        }
        result
    }
}

unsafe extern "system" fn dialog(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(h, GWLP_USERDATA, lp.0);
        }
        let state = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Center;
        if state.is_null() {
            return 0;
        }
        let s = &*state;
        match msg {
            WM_INITDIALOG => {
                for id in 101..=105 {
                    let combo = control(h, id);
                    let _ = SetWindowSubclass(combo, Some(combo_proc), 1, 0);
                }
                s.form.populate(h);
                for id in [301, 302, 303, 304, 305, 310, 311] {
                    let _ = ShowWindow(control(h, id), SW_HIDE);
                }
                s.update_theme(h);
                s.select(h, s.page.get());
                0
            }
            WM_SIZE if wp.0 != SIZE_MINIMIZED as usize => {
                s.layout(h);
                0
            }
            WM_GETMINMAXINFO => {
                let info = &mut *(lp.0 as *mut MINMAXINFO);
                info.ptMinTrackSize = POINT {
                    x: s.px(850),
                    y: s.px(535),
                };
                1
            }
            WM_DPICHANGED => {
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(
                    h,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                s.layout(h);
                1
            }
            WM_SETTINGCHANGE => {
                s.update_theme(h);
                0
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                s.paint(h, dc);
                let _ = EndPaint(h, &ps);
                1
            }
            WM_ERASEBKGND => {
                SetWindowLongPtrW(h, WINDOW_LONG_PTR_INDEX(0), 1);
                1
            }
            WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN | WM_CTLCOLORDLG
            | WM_CTLCOLORSTATIC => {
                let dc = HDC(wp.0 as _);
                let theme = s.colors.get();
                SetTextColor(dc, COLORREF(theme.text));
                SetBkColor(dc, COLORREF(theme.bg));
                SetDCBrushColor(dc, COLORREF(theme.bg));
                GetStockObject(DC_BRUSH).0 as isize
            }
            WM_DRAWITEM if lp.0 != 0 => {
                let draw = &*(lp.0 as *const DRAWITEMSTRUCT);
                if draw.CtlType == ODT_COMBOBOX {
                    if draw.itemState.0 & ODS_COMBOBOXEDIT.0 == 0 {
                        s.combo(
                            draw.hwndItem,
                            draw.hDC,
                            draw.rcItem,
                            Some(draw.itemID),
                            draw.itemState.0 & ODS_SELECTED.0 != 0,
                        );
                    }
                    return 1;
                }
                if draw.CtlType != ODT_BUTTON {
                    return 0;
                }
                s.draw(draw);
                1
            }
            about::DONE => {
                s.about.borrow_mut().finish();
                s.refresh_about(h);
                1
            }
            SWITCH => {
                s.select(h, wp.0);
                1
            }
            WM_CLOSE | WM_COMMAND => {
                let id = if msg == WM_CLOSE {
                    2
                } else {
                    (wp.0 & 0xffff) as i32
                };
                let code = wp.0 >> 16;
                match id {
                    101 if code == CBN_SELCHANGE as usize => s.update_theme(h),
                    101..=105 => invalidate(control(h, id)),
                    110..=111 | 130..=131
                        if [EN_CHANGE, EN_SETFOCUS, EN_KILLFOCUS].contains(&(code as u32)) =>
                    {
                        invalidate(h)
                    }
                    140..=146 if code == 0 && s.page.get() == ABOUT => s.about_action(h, id),
                    210 if code == 0 => {
                        s.compact.set(!s.compact.get());
                        let _ = SetWindowTextW(
                            control(h, 210),
                            if s.compact.get() {
                                w!("Развернуть меню")
                            } else {
                                w!("Свернуть меню")
                            },
                        );
                        s.layout(h);
                        let _ = RedrawWindow(
                            Some(h),
                            None,
                            None,
                            RDW_UPDATENOW | RDW_ALLCHILDREN | RDW_NOERASE,
                        );
                    }
                    200..=205 if code == 0 => s.select(h, (id - 200) as usize),
                    120..=123 if code == 0 => {
                        let win = control(h, id);
                        SetWindowLongPtrW(
                            win,
                            GWLP_USERDATA,
                            (GetWindowLongPtrW(win, GWLP_USERDATA) == 0) as isize,
                        );
                        invalidate(win);
                    }
                    1 | 2 => {
                        if s.about.borrow().cleaning {
                            MessageBoxW(
                                Some(h),
                                w!("Дождитесь завершения очистки."),
                                CAPTION,
                                MB_ICONINFORMATION,
                            );
                        } else if manager::busy() {
                            MessageBoxW(
                                Some(h),
                                w!("Дождитесь завершения операции с плагином."),
                                CAPTION,
                                MB_ICONINFORMATION,
                            );
                        } else if id == 2 {
                            if !s.form.dirty(h)
                                || MessageBoxW(
                                    Some(h),
                                    w!(
                                        "Закрыть окно без сохранения настроек? Изменения плагинов уже применены."
                                    ),
                                    CAPTION,
                                    MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
                                ) == IDYES
                            {
                                let _ = DestroyWindow(h);
                            }
                        } else if s.page.get() != 3 && s.page.get() != ABOUT {
                            match s.form.apply(h) {
                                Ok(()) => {
                                    if let Ok(launcher) = FindWindowW(CLASS, None) {
                                        if PostMessageW(
                                            Some(launcher),
                                            WM_RESTART,
                                            WPARAM(0),
                                            LPARAM(0),
                                        )
                                        .is_err()
                                        {
                                            MessageBoxW(
                                                Some(h),
                                                w!(
                                                    "Настройки сохранены. Перезапустите LiteLaunch из трея."
                                                ),
                                                CAPTION,
                                                MB_ICONWARNING,
                                            );
                                        }
                                    }
                                    let _ = DestroyWindow(h);
                                }
                                Err(e) => {
                                    MessageBoxW(
                                        Some(h),
                                        &HSTRING::from(e),
                                        CAPTION,
                                        MB_ICONWARNING,
                                    );
                                }
                            }
                        }
                    }
                    _ => return 0,
                }
                1
            }
            WM_NCDESTROY => {
                SetWindowLongPtrW(h, GWLP_USERDATA, 0);
                0
            }
            _ => 0,
        }
    }
}

pub(in crate::ui) fn activate(page: usize) -> bool {
    unsafe {
        let Ok(h) = FindWindowW(w!("#32770"), CAPTION) else {
            return false;
        };
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
        PostMessageW(Some(h), SWITCH, WPARAM(page), LPARAM(0)).is_ok()
    }
}

// The caller must destroy the dialog before dropping the borrowed state.
unsafe fn create(s: &Center) -> Result<HWND, String> {
    unsafe {
        let instance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let h = CreateDialogParamW(
            Some(instance.into()),
            PCWSTR(101 as _),
            None,
            Some(dialog),
            LPARAM(s as *const _ as isize),
        )
        .map_err(|e| e.to_string())?;
        if let Ok(icon) = LoadIconW(Some(instance.into()), PCWSTR(1 as _)) {
            SendMessageW(
                h,
                WM_SETICON,
                Some(WPARAM(1)),
                Some(LPARAM(icon.0 as isize)),
            );
        }
        Ok(h)
    }
}

pub fn run_settings(page: &str) -> Result<(), String> {
    let page = page_index(page);
    if activate(page) {
        return Ok(());
    }
    let s = Center::new(Snapshot::load(&config::path(), autostart_enabled())?, page);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let h = create(&s)?;
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut mi);
        let wa = mi.rcWork;
        let _ = SetWindowPos(
            h,
            None,
            wa.left,
            wa.top,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let width = (wa.right - wa.left).min(s.px(1070));
        let height = (wa.bottom - wa.top).min(s.px(650));
        let _ = SetWindowPos(
            h,
            None,
            wa.left + (wa.right - wa.left - width) / 2,
            wa.top + (wa.bottom - wa.top - height) / 2,
            width,
            height,
            SWP_NOZORDER | SWP_SHOWWINDOW,
        );
        let _ = SetForegroundWindow(h);
        let mut msg = MSG::default();
        while IsWindow(Some(h)).as_bool() && GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.message == WM_KEYDOWN
                && msg.wParam.0 == VK_TAB.0 as usize
                && GetKeyState(VK_CONTROL.0 as i32) < 0
            {
                let step = if GetKeyState(VK_SHIFT.0 as i32) < 0 {
                    PAGES.len() - 1
                } else {
                    1
                };
                s.select(h, (s.page.get() + step) % PAGES.len());
                continue;
            }
            if msg.hwnd == s.plugins.get()
                && msg.message == WM_KEYDOWN
                && msg.wParam.0 == VK_TAB.0 as usize
            {
                let _ = SetFocus(Some(control(h, 203)));
                continue;
            }
            if !IsDialogMessageW(h, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if IsWindow(Some(h)).as_bool() {
            let _ = DestroyWindow(h);
        }
    }
    Ok(())
}

#[test]
fn shared_dialog() {
    let s = Center::new(
        Snapshot {
            original: None,
            json: serde_json::json!({}),
            cfg: Config::default(),
            auto: true,
        },
        0,
    );
    unsafe {
        let h = create(&s).unwrap();
        assert!(!s.form.dirty(h));
        assert_eq!(GetDlgItemInt(h, 110, None, false), 680);
        assert_eq!(GetDlgItemInt(h, 111, None, false), 6);
        for (i, (_, choices, _)) in s.form.choices().iter().enumerate() {
            assert_eq!(
                SendDlgItemMessageW(h, 101 + i as i32, CB_GETCOUNT, WPARAM(0), LPARAM(0)).0
                    as usize,
                choices.len()
            );
        }
        assert_eq!(GetWindowLongPtrW(control(h, 122), GWLP_USERDATA), 1);
        SendDlgItemMessageW(h, 122, BM_CLICK, WPARAM(0), LPARAM(0));
        assert_eq!(GetWindowLongPtrW(control(h, 122), GWLP_USERDATA), 0);
        assert!(s.form.dirty(h));
        SendDlgItemMessageW(h, 122, BM_CLICK, WPARAM(0), LPARAM(0));
        assert!(!s.form.dirty(h));
        s.select(h, 1);
        s.select(h, page_index("about"));
        assert_eq!(s.page.get(), ABOUT);
        assert!(IsWindowEnabled(control(h, 140)).as_bool());
        assert!(!IsWindowEnabled(control(h, 142)).as_bool());
        assert!(!IsWindowEnabled(control(h, 143)).as_bool());
        assert_eq!(
            GetWindowLongW(control(h, 1), GWL_STYLE) as u32 & WS_VISIBLE.0,
            0
        );
        assert!(!s.form.dirty(h));
        assert!(s.plugins.get().0.is_null());
        s.select(h, 1);
        let theme = control(h, 101);
        for index in 0..THEMES.len() {
            SendDlgItemMessageW(h, 101, CB_SETCURSEL, WPARAM(index), LPARAM(0));
            s.update_theme(h);
            let mut value = [0u16; 80];
            let len = GetWindowTextW(theme, &mut value) as usize;
            assert_eq!(String::from_utf16_lossy(&value[..len]), THEMES[index].1);
            let dc = GetDC(Some(h));
            SendMessageW(
                h,
                WM_CTLCOLOREDIT,
                Some(WPARAM(dc.0 as usize)),
                Some(LPARAM(control(h, 110).0 as isize)),
            );
            let colors = s.colors.get();
            assert_eq!(GetTextColor(dc).0, colors.text);
            assert_eq!(GetBkColor(dc).0, colors.bg);
            assert_ne!(colors.text, colors.bg);
            ReleaseDC(Some(h), dc);
        }
        // Exercise the real popup shape without opening a desktop window.
        let list = popup(control(h, 104)).unwrap();
        SetWindowPos(
            list,
            None,
            0,
            0,
            240,
            190,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
        .unwrap();
        let region = CreateRectRgn(0, 0, 0, 0);
        let _ = GetWindowRgn(list, region);
        assert!(!PtInRegion(region, 0, 0).as_bool());
        assert!(PtInRegion(region, 120, 95).as_bool());
        let _ = DeleteObject(region.into());
        assert_ne!(
            GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_COMPOSITED.0,
            0
        );
        s.select(h, page_index("hotkeys"));
        assert_eq!(s.page.get(), 4);
        SetDlgItemTextW(h, 130, w!("Ctrl+Shift+K")).unwrap();
        SetDlgItemTextW(h, 131, w!("Ctrl+Alt+C = cb \r\nCtrl+Alt+H = ?")).unwrap();
        let data = s.form.edited(h).unwrap().0;
        assert_eq!(data["query_hotkeys"]["Ctrl+Alt+C"], "cb ");
        assert_eq!(data["hotkey"], "Ctrl+Shift+K");
        s.select(h, 1);
        s.select(h, 4);
        assert_eq!(s.form.edited(h).unwrap().0, data);
        SetDlgItemTextW(h, 131, w!("Ctrl+Shift+K = ?")).unwrap();
        assert!(s.form.edited(h).is_err());
        // Win32 must reject a second registration without removing the first.
        let key = "Ctrl+Alt+Shift+F23";
        let (mods, vk) = parse_hotkey(key).unwrap();
        if RegisterHotKey(Some(h), 77, mods, vk).is_ok() {
            let error = hotkeys::probe(h, key, (mods, vk)).unwrap_err();
            assert!(error.contains(key));
            UnregisterHotKey(Some(h), 77).unwrap();
            hotkeys::probe(h, key, (mods, vk)).unwrap();
        }
        SetDlgItemTextW(h, 131, w!("")).unwrap();
        SetDlgItemTextW(h, 130, w!("Alt+Space")).unwrap();
        s.select(h, 1);
        SetDlgItemInt(h, 110, 760, false).unwrap();
        s.select(h, 2);
        s.select(h, 0);
        assert_eq!(GetDlgItemInt(h, 110, None, false), 760);
        assert!(s.plugins.get().0.is_null());
        SendMessageW(h, SWITCH, Some(WPARAM(3)), Some(LPARAM(0)));
        let plugin = s.plugins.get();
        assert!(!plugin.0.is_null());
        assert_eq!(GetParent(plugin).unwrap(), h);
        manager::check_inline_web(plugin);
        let full = bounds(plugin).right;
        assert!(full > 0);
        let nav_width = bounds(control(h, 200)).right;
        SendDlgItemMessageW(h, 210, BM_CLICK, WPARAM(0), LPARAM(0));
        assert!(s.compact.get());
        assert_eq!(s.page.get(), 3);
        assert!(bounds(plugin).right > full);
        for id in 200..=205 {
            let item = bounds(control(h, id));
            assert!(item.right < nav_width && item.right >= item.bottom);
        }
        SendDlgItemMessageW(h, 210, BM_CLICK, WPARAM(0), LPARAM(0));
        assert!(!s.compact.get());
        assert_eq!(bounds(plugin).right, full);
        s.select(h, 1);
        assert_eq!(GetDlgItemInt(h, 110, None, false), 760);
        s.select(h, 3);
        assert_eq!(s.plugins.get(), plugin);
        assert_eq!(s.page.get(), 3);
        assert!(s.form.dirty(h));
        DestroyWindow(h).unwrap();
    }
}
