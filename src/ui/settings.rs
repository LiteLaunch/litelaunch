//! Settings persistence and the shared Win32 center.
#[path = "center.rs"]
mod center;
use super::*;
pub(super) use center::style_plugin_combo;
pub(super) use center::activate;
pub use center::run_settings;
use std::fs;
use std::path::Path;
use std::result::Result;

const CAPTION: PCWSTR = w!("Настройки LiteLaunch");
const THEMES: &[(&str, &str)] = &[
    ("auto", "Системная"),
    ("windows", "Акцент Windows"),
    ("light", "Светлая"),
    ("dark", "Тёмная"),
    ("amoled", "Чёрная"),
];
const MONITORS: &[(&str, &str)] = &[
    ("cursor", "Под указателем"),
    ("primary", "Основной"),
    ("active", "Активного окна"),
];
const POSITIONS: &[(&str, &str)] = &[
    ("quarter", "В верхней четверти"),
    ("center", "По центру"),
    ("top", "У верхнего края"),
];
const HOMES: &[(&str, &str)] = &[
    ("off", "Пустая строка"),
    ("commands", "Команды"),
    ("pinned", "Закреплённые"),
    ("frequent", "Частые"),
    ("recent", "Недавние"),
];
const PRECISION: &[(&str, &str)] = &[
    ("fuzzy", "Нечёткий"),
    ("contains", "По подстроке"),
    ("prefix", "С начала названия"),
];

struct Snapshot {
    original: Option<Vec<u8>>,
    json: Value,
    cfg: Config,
    auto: bool,
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(data) => Ok(Some(data)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Не удалось прочитать настройки: {e}")),
    }
}

impl Snapshot {
    fn load(path: &Path, auto: bool) -> Result<Self, String> {
        let original = read(path)?;
        let bytes = original.as_deref().unwrap_or(b"{}");
        let json: Value =
            serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
                .map_err(|e| format!("Ошибка в config.json: {e}"))?;
        if !json.is_object() {
            return Err("В config.json ожидается объект.".into());
        }
        let cfg = serde_json::from_value(json.clone())
            .map_err(|e| format!("Проверьте типы настроек: {e}"))?;
        Ok(Self {
            original,
            json,
            cfg,
            auto,
        })
    }

    fn commit(&self, path: &Path, data: &Value) -> Result<(), String> {
        if read(path)? != self.original {
            return Err(
                "Файл изменился. Откройте настройки заново, чтобы сохранить чужие изменения."
                    .into(),
            );
        }
        let bytes = serde_json::to_vec_pretty(data).map_err(|e| e.to_string())?;
        let _: Config = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if let Some(old) = &self.original {
            config::atomic_write(&path.with_extension("before-settings.json"), old)
                .map_err(|e| format!("Не удалось создать резервную копию: {e}"))?;
        }
        config::atomic_write(path, &bytes)
            .map_err(|e| format!("Не удалось записать настройки: {e}"))
    }

    fn choices(&self) -> [(&'static str, &'static [(&'static str, &'static str)], &str); 5] {
        let c = &self.cfg;
        let home = match c.home_mode.as_str() {
            "" if c.home_commands => "commands",
            "" => "off",
            mode => mode,
        };
        [
            ("theme", THEMES, &c.theme),
            ("monitor", MONITORS, &c.monitor),
            ("position", POSITIONS, &c.position),
            ("home_mode", HOMES, home),
            ("search_precision", PRECISION, &c.search_precision),
        ]
    }

    fn populate(&self, h: HWND) {
        unsafe {
            let _ = SetDlgItemTextW(h, 130, &HSTRING::from(&self.cfg.hotkey));
            let _ = SetDlgItemTextW(
                h,
                131,
                &HSTRING::from(hotkeys::lines(&self.cfg.query_hotkeys)),
            );
            for (i, (_, options, selected)) in self.choices().into_iter().enumerate() {
                let id = 101 + i as i32;
                for (_, label) in options {
                    let text = HSTRING::from(*label);
                    SendDlgItemMessageW(
                        h,
                        id,
                        CB_ADDSTRING,
                        WPARAM(0),
                        LPARAM(text.as_ptr() as isize),
                    );
                }
                let index = options
                    .iter()
                    .position(|(key, _)| *key == selected)
                    .unwrap_or_else(|| {
                        let text = HSTRING::from(format!("Другое ({selected})"));
                        SendDlgItemMessageW(
                            h,
                            id,
                            CB_ADDSTRING,
                            WPARAM(0),
                            LPARAM(text.as_ptr() as isize),
                        );
                        options.len()
                    });
                SendDlgItemMessageW(h, id, CB_SETCURSEL, WPARAM(index), LPARAM(0));
            }
            let _ = SetDlgItemInt(h, 110, self.cfg.width, false);
            let _ = SetDlgItemInt(h, 111, self.cfg.max_results as u32, false);
            for (i, on) in [
                self.cfg.keep_last_query,
                self.cfg.force_english,
                self.auto,
                self.cfg.ignore_hotkeys_fullscreen,
            ]
            .into_iter()
            .enumerate()
            {
                if let Ok(button) = GetDlgItem(Some(h), 120 + i as i32) {
                    SetWindowLongPtrW(button, GWLP_USERDATA, on as isize);
                }
            }
        }
    }

    // The plugin page can update unrelated fields while the form stays open.
    fn merge(&self, current: &Self, form: &Value) -> Result<Value, String> {
        let mut result = current.json.clone();
        let initial = serde_json::to_value(&self.cfg).map_err(|e| e.to_string())?;
        let latest = serde_json::to_value(&current.cfg).map_err(|e| e.to_string())?;
        for key in [
            "theme",
            "monitor",
            "position",
            "home_mode",
            "search_precision",
            "width",
            "max_results",
            "keep_last_query",
            "force_english",
            "ignore_hotkeys_fullscreen",
            "hotkey",
            "query_hotkeys",
        ] {
            if let Some(value) = form.get(key)
                && value != &initial[key]
            {
                if initial[key] != latest[key] && value != &latest[key] {
                    return Err(format!(
                        "Поле «{key}» уже изменено. Откройте настройки заново."
                    ));
                }
                result[key] = value.clone();
            }
        }
        Ok(result)
    }

    fn edited(&self, h: HWND) -> Result<(Value, bool), String> {
        let number = |id| unsafe { GetDlgItemInt(h, id, None, false) };
        let checked = |id| unsafe {
            GetDlgItem(Some(h), id).is_ok_and(|btn| GetWindowLongPtrW(btn, GWLP_USERDATA) != 0)
        };
        let mut data = self.json.clone();
        set_size(&mut data, number(110), number(111))?;
        for (i, (field, options, old)) in self.choices().into_iter().enumerate() {
            let idx = unsafe {
                SendDlgItemMessageW(h, 101 + i as i32, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0
            };
            if idx < 0 {
                return Err("Выберите значение в каждом списке.".into());
            }
            if let Some((key, _)) = options.get(idx as usize) {
                if *key != old {
                    data[field] = Value::from(*key);
                }
            }
        }
        data["keep_last_query"] = checked(120).into();
        data["force_english"] = checked(121).into();
        data["ignore_hotkeys_fullscreen"] = checked(123).into();
        let read_field = |id| -> Result<String, String> {
            unsafe {
                let edit = GetDlgItem(Some(h), id).map_err(|e| e.to_string())?;
                let mut buf = vec![0u16; GetWindowTextLengthW(edit) as usize + 1];
                let n = GetWindowTextW(edit, &mut buf);
                Ok(String::from_utf16_lossy(&buf[..n as usize]))
            }
        };
        let main = read_field(130)?;
        let lines = read_field(131)?;
        if main != self.cfg.hotkey || lines != hotkeys::lines(&self.cfg.query_hotkeys) {
            let queries = hotkeys::decode(main.trim(), &lines)?;
            data["hotkey"] = main.trim().into();
            data["query_hotkeys"] = serde_json::to_value(queries).map_err(|e| e.to_string())?;
        }
        Ok((data, checked(122)))
    }

    fn dirty(&self, h: HWND) -> bool {
        let Ok((data, auto)) = self.edited(h) else {
            return true;
        };
        auto != self.auto || !matches!(self.merge(self,&data),Ok(merged) if merged==self.json)
    }

    fn apply(&self, h: HWND) -> Result<(), String> {
        let (data, auto) = self.edited(h)?;
        if autostart_enabled() != self.auto {
            return Err("Автозапуск изменился. Откройте настройки заново.".into());
        }
        let path = config::path();
        fs::create_dir_all(config::dir()).map_err(|e| e.to_string())?;
        let current = Snapshot::load(&path, self.auto)?;
        let merged = self.merge(&current, &data)?;
        let next: Config = serde_json::from_value(merged.clone()).map_err(|e| e.to_string())?;
        hotkeys::check(h, &current.cfg, &next)?;
        current.commit(&path, &merged)?;
        if auto != self.auto {
            if !set_autostart(auto) {
                let rollback = match &current.original {
                    Some(bytes) => config::atomic_write(&path, bytes),
                    None => fs::remove_file(&path),
                };
                return Err(if rollback.is_ok() {
                    "Не удалось изменить автозапуск. Изменения отменены."
                } else {
                    "Ошибка автозапуска и восстановления. Проверьте config.json и резервную копию."
                }
                .into());
            }
        }
        Ok(())
    }
}

fn set_size(data: &mut Value, width: u32, rows: u32) -> Result<(), String> {
    if !(320..=2000).contains(&width) {
        return Err("Укажите ширину от 320 до 2000 DIP.".into());
    }
    if !(1..=30).contains(&rows) {
        return Err("Укажите от 1 до 30 строк выдачи.".into());
    }
    data["width"] = width.into();
    data["max_results"] = rows.into();
    Ok(())
}

#[test]
fn plugin_edits_survive() {
    let make = |json: Value| Snapshot {
        cfg: serde_json::from_value(json.clone()).unwrap(),
        original: None,
        json,
        auto: false,
    };
    let initial = make(serde_json::json!({"width":680}));
    let plugin =
        make(serde_json::json!({"width":680,"kill_keyword":"","plugin_settings":{"new":true}}));
    let form = serde_json::json!({"width":740});
    let merged = initial.merge(&plugin, &form).unwrap();
    assert_eq!(merged["kill_keyword"], "");
    assert_eq!(merged["plugin_settings"]["new"], true);
    assert_eq!(merged["width"], 740);
    assert!(
        initial
            .merge(&make(serde_json::json!({"width":900})), &form)
            .is_err()
    );
}

#[test]
fn settings_transaction() {
    let dir = std::env::temp_dir().join(format!("litelaunch-settings-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("config.json");
    let original = br#"{"future":42,"plugins":[{"unknown":true}],"home_commands":true}"#;
    fs::write(&path, original).unwrap();
    let state = Snapshot::load(&path, false).unwrap();
    assert_eq!(state.choices()[3].2, "commands");
    let mut json = state.json.clone();
    assert!(set_size(&mut json, 0, 6).is_err());
    assert!(set_size(&mut json, 680, 31).is_err());
    set_size(&mut json, 720, 8).unwrap();
    state.commit(&path, &json).unwrap();
    assert_eq!(
        fs::read(path.with_extension("before-settings.json")).unwrap(),
        original
    );
    assert!(state.commit(&path, &state.json).is_err());
    let saved = Snapshot::load(&path, false).unwrap();
    assert_eq!(saved.json["plugins"][0]["unknown"], true);
    assert_eq!(saved.json["future"], 42);
    assert_eq!(saved.cfg.width, 720);
    assert_eq!(
        serde_json::to_value(&saved.cfg).unwrap()["plugins"][0]["unknown"],
        true
    );
    // Simulate failure before replacement without touching the actual profile.
    let blocked = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&blocked, b"busy").unwrap();
    let before = fs::read(&path).unwrap();
    assert!(saved.commit(&path, &state.json).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    fs::remove_file(blocked).unwrap();
    fs::remove_file(path.with_extension("before-settings.json")).unwrap();
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}
