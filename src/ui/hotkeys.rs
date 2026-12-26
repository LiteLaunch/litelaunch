//! Global shortcuts use WM_HOTKEY, without hooks or a keyboard polling thread.
use super::*;
use std::collections::BTreeMap;
use std::result::Result;

pub(super) type Queries = BTreeMap<String, String>;
type Chord = (HOT_KEY_MODIFIERS, u32);
const LIMIT: usize = 128;

fn parse(name: &str, main: bool) -> Result<Chord, String> {
    let chord = parse_hotkey(name)
        .ok_or_else(|| format!("Не удалось разобрать «{name}». Пример: Ctrl+Alt+K."))?;
    if !main && chord.0 == MOD_NOREPEAT && !(VK_F1.0 as u32..=VK_F24.0 as u32).contains(&chord.1) {
        return Err(format!(
            "Добавьте к «{name}» клавишу Ctrl, Alt, Shift или Win."
        ));
    }
    Ok(chord)
}

pub(super) fn lines(queries: &Queries) -> String {
    queries
        .iter()
        .map(|(k, q)| format!("{k} = {q}"))
        .collect::<Vec<_>>()
        .join("\r\n")
}

pub(super) fn decode(main: &str, lines: &str) -> Result<Queries, String> {
    let mut keys = vec![(main, parse(main, true)?)];
    let mut result = Queries::new();
    for (i, line) in lines.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let error = || {
            format!(
                "Строка {}. Укажите сочетание и запрос, например Ctrl+Alt+H = ?",
                i + 1
            )
        };
        let (key, q) = line.split_once('=').ok_or_else(error)?;
        let key = key.trim();
        // Keep the terminating space that activates a keyword such as "cb ".
        let query = q.trim_start();
        if key.is_empty() || query.is_empty() || query.chars().any(char::is_control) {
            return Err(error());
        }
        let chord = parse(key, false)?;
        if let Some((other, _)) = keys.iter().find(|(_, c)| *c == chord) {
            return Err(format!(
                "«{key}» совпадает с «{other}». Выберите другое сочетание."
            ));
        }
        if result.len() >= LIMIT {
            return Err(format!("Допустимо не более {LIMIT} привязок."));
        }
        keys.push((key, chord));
        result.insert(key.to_string(), query.to_string());
    }
    Ok(result)
}

fn conflict(key: &str, error: windows::core::Error) -> String {
    let why =
        if error.code() == windows::core::HRESULT::from_win32(ERROR_HOTKEY_ALREADY_REGISTERED.0) {
            "сочетание уже занято Windows или другой программой".to_string()
        } else {
            error.to_string()
        };
    format!("Не удалось назначить «{key}»: {why}.")
}

// Probe new chords before touching config.json. Existing launcher registrations
// stay in place, even when the main shortcut and a query exchange keys.
pub(super) fn check(h: HWND, old: &Config, new: &Config) -> Result<(), String> {
    if old.hotkey == new.hotkey && old.query_hotkeys == new.query_hotkeys {
        return Ok(());
    }
    decode(&new.hotkey, &lines(&new.query_hotkeys))?;
    if old.hotkey != new.hotkey {
        parse(&new.hotkey, false)?;
    }
    let launcher = unsafe { FindWindowW(CLASS, None) }.ok();
    for (i, name) in std::iter::once(&new.hotkey)
        .chain(new.query_hotkeys.keys())
        .enumerate()
    {
        let (mods, vk) = parse(name, i == 0)?;
        if let Some(win) = launcher {
            let mut answer = 0;
            unsafe {
                if SendMessageTimeoutW(
                    win,
                    WM_HAS_HOTKEY,
                    WPARAM(mods.0 as usize),
                    LPARAM(vk as isize),
                    SMTO_ABORTIFHUNG,
                    500,
                    Some(&mut answer),
                )
                .0 == 0
                {
                    return Err("LiteLaunch не отвечает. Повторите сохранение.".into());
                }
            }
            // Older launchers do not implement this message and return zero.
            if answer == 1 || (answer == 0 && parse_hotkey(&old.hotkey) == Some((mods, vk))) {
                continue;
            }
        }
        probe(h, name, (mods, vk))?;
    }
    Ok(())
}

pub(super) fn probe(h: HWND, name: &str, (mods, vk): Chord) -> Result<(), String> {
    unsafe {
        RegisterHotKey(Some(h), 1, mods, vk).map_err(|e| conflict(name, e))?;
        UnregisterHotKey(Some(h), 1).map_err(|e| e.to_string())
    }
}

pub(super) struct Active {
    pub chord: Chord,
    pub query: Option<String>,
}

pub(super) fn register(h: HWND, cfg: &Config) -> (Vec<Active>, Vec<String>) {
    let mut active = Vec::new();
    let mut errors = Vec::new();
    let entries = std::iter::once((&cfg.hotkey, None)).chain(
        cfg.query_hotkeys
            .iter()
            .take(LIMIT)
            .map(|(k, q)| (k, Some(q))),
    );
    for (name, query) in entries {
        let chord = match parse(name, query.is_none()) {
            Ok(c) => c,
            Err(e) => {
                errors.push(e);
                continue;
            }
        };
        if query.is_some_and(|q| q.trim().is_empty() || q.chars().any(char::is_control)) {
            errors.push(format!("Проверьте запрос для «{name}»."));
            continue;
        }
        let id = HOTKEY_ID + active.len() as i32;
        let mut result = unsafe { RegisterHotKey(Some(h), id, chord.0, chord.1) };
        if query.is_none() {
            for _ in 0..19 {
                if result.is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
                result = unsafe { RegisterHotKey(Some(h), id, chord.0, chord.1) };
            }
        }
        match result {
            Ok(()) => active.push(Active {
                chord,
                query: query.cloned(),
            }),
            Err(e) => errors.push(conflict(name, e)),
        }
    }
    if cfg.query_hotkeys.len() > LIMIT {
        errors.push(format!("Применены только первые {LIMIT} привязок."));
    }
    (active, errors)
}

#[test]
fn shortcuts_preserve_queries_and_reject_duplicates() {
    let q = decode(
        "Alt+Space",
        "Ctrl+Alt+C = cb \r\nWin+F3 = ? почта\r\nCtrl+K = x=y",
    )
    .unwrap();
    assert_eq!(q["Ctrl+Alt+C"], "cb ");
    assert_eq!(q["Ctrl+K"], "x=y");
    assert_eq!(decode("Alt+Space", &lines(&q)).unwrap(), q);
    for invalid in [
        "Space+Alt = ?",
        "Ctrl+A = a\nA+Control = b",
        "Ctrl+A+B = ?",
        "Ctrl+Ctrl+K = a",
        "A = ?",
        "Ctrl+F25 = ?",
        "Win+C = ",
    ] {
        assert!(decode("Alt+Space", invalid).is_err(), "{invalid}");
    }
}
