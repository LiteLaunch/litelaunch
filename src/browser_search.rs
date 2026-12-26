use crate::search::{Action, Item};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    io::Read,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

pub fn template_url(template: &str, q: &str) -> Option<String> {
    if !template.contains("{q}") {
        return None;
    }
    crate::address::alias(template, q)
}

pub fn web(q: &str, cfg: &crate::config::Config) -> Vec<Item> {
    let browser = if cfg.web_browser.is_empty() {
        "Браузер по умолчанию"
    } else {
        Path::new(&cfg.web_browser)
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or("Браузер")
    };
    let custom = !cfg.web_template.is_empty();
    let subtitle = if custom {
        format!(
            "{browser} · {}",
            cfg.web_template.split('/').nth(2).unwrap_or_default()
        )
    } else {
        format!("{browser} · Поиск браузера")
    };
    let (title, action) = if q.is_empty() {
        ("Введите поисковый запрос".into(), Action::Nothing)
    } else if custom {
        match template_url(&cfg.web_template, q) {
            Some(url) if cfg.web_browser.is_empty() => (format!("Искать «{q}»"), Action::Open(url)),
            Some(url) => (format!("Искать «{q}»"), Action::Browser(url, false)),
            None => (
                "Проверьте шаблон URL в настройках веб-поиска".into(),
                Action::Nothing,
            ),
        }
    } else {
        (format!("Искать «{q}»"), Action::Browser(q.into(), true))
    };
    vec![Item::new(title, subtitle, None, 0, action)]
}

fn default_browser() -> Option<String> {
    use windows::Win32::UI::Shell::*;
    use windows::core::{PWSTR, w};
    let mut buf = [0u16; 32768];
    let mut len = buf.len() as u32;
    let hr = unsafe {
        AssocQueryStringW(
            ASSOCF_IS_PROTOCOL,
            ASSOCSTR_EXECUTABLE,
            w!("https"),
            w!("open"),
            Some(PWSTR(buf.as_mut_ptr())),
            &mut len,
        )
    };
    if hr.0 != 0 || len < 2 {
        return None;
    }
    String::from_utf16(buf.get(..len as usize - 1)?).ok()
}

fn argument(exe: &Path, text: &str, native: bool) -> Option<String> {
    if !native {
        return Some(text.to_owned());
    }
    match exe.file_name()?.to_str()?.to_ascii_lowercase().as_str() {
        "firefox.exe" | "chrome.exe" | "msedge.exe" | "brave.exe" | "vivaldi.exe"
        | "browser.exe" | "opera.exe" | "chromium.exe" => Some(format!("? {text}")),
        _ => None,
    }
}

pub fn launch(browser: String, text: String, native: bool) -> Result<(), String> {
    let browser = if browser.is_empty() {
        default_browser().ok_or(
            "Не удалось определить браузер Windows. Выберите браузер в настройках веб-поиска.",
        )?
    } else {
        browser
    };
    let path = Path::new(&browser);
    if !path.is_absolute() || !path.is_file() || !browser.to_ascii_lowercase().ends_with(".exe") {
        return Err("Проверьте путь к браузеру в настройках веб-поиска.".into());
    }
    let arg = argument(path, &text, native)
        .ok_or("Для этого браузера задайте шаблон URL в настройках веб-поиска.")?;
    std::process::Command::new(path)
        .arg(arg)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Не удалось открыть браузер. {e}"))
}

#[derive(Deserialize)]
struct Bookmarks {
    roots: BTreeMap<String, Node>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Node {
    name: String,
    url: String,
    children: Vec<Node>,
}

const MAX: u64 = 4 * 1024 * 1024;
fn read(path: &Path) -> Option<Bookmarks> {
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX {
        return None;
    }
    let mut data = Vec::new();
    file.take(MAX + 1).read_to_end(&mut data).ok()?;
    if data.len() > MAX as usize {
        return None;
    }
    serde_json::from_slice(&data).ok()
}

pub fn bookmarks(q: &str, seq: &AtomicU64, ticket: u64) -> Result<Vec<Item>, String> {
    let base = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from);
    search(base.as_deref(), q, seq, ticket)
}

fn search(base: Option<&Path>, q: &str, seq: &AtomicU64, ticket: u64) -> Result<Vec<Item>, String> {
    let q = q.to_lowercase();
    let mut rows = Vec::new();
    let mut loaded = false;
    let mut skipped = false;
    for dir in [
        r"Microsoft\Edge\User Data",
        r"Google\Chrome\User Data",
        r"BraveSoftware\Brave-Browser\User Data",
        r"Yandex\YandexBrowser\User Data",
    ] {
        if seq.load(Ordering::Relaxed) != ticket {
            return Err("cancelled".into());
        }
        let Some(root) = base else { break };
        let path = root.join(dir).join(r"Default\Bookmarks");
        let Some(tree) = read(&path) else {
            skipped |= path.exists();
            continue;
        };
        loaded = true;
        let mut stack: Vec<_> = tree.roots.values().rev().collect();
        while let Some(node) = stack.pop() {
            if seq.load(Ordering::Relaxed) != ticket {
                return Err("cancelled".into());
            }
            stack.extend(node.children.iter().rev());
            let url = &node.url;
            if !url.contains("://") || url.chars().any(char::is_control) {
                continue;
            }
            let title = node.name.to_lowercase();
            let link = url.to_lowercase();
            if !q
                .split_whitespace()
                .all(|w| title.contains(w) || link.contains(w))
            {
                continue;
            }
            let Some(target) = crate::address::web(url) else {
                continue;
            };
            if rows
                .iter()
                .any(|i: &Item| matches!(&i.action,Action::Open(old) if old==&target))
            {
                continue;
            }
            let mut row = Item::new(
                if node.name.is_empty() {
                    url
                } else {
                    &node.name
                },
                url,
                None,
                0,
                Action::Open(target),
            );
            row.glyph = Some('\u{E734}');
            rows.push(row);
            if rows.len() == 32 {
                return Ok(rows);
            }
        }
    }
    if rows.is_empty() {
        let msg = if skipped {
            "Не удалось прочитать закладки. Лимит файла — 4 МиБ"
        } else if loaded {
            "Совпадений нет"
        } else {
            "Не найдены закладки в профилях Default"
        };
        rows.push(Item::new(
            msg,
            "Edge, Chrome, Brave и Яндекс Браузер",
            None,
            0,
            Action::Nothing,
        ));
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_web() {
        let mut cfg = crate::config::Config::default();
        assert!(matches!(web("", &cfg)[0].action, Action::Nothing));
        assert!(matches!(web("я", &cfg)[0].action, Action::Browser(_, true)));
        cfg.web_template = "https://example.org/?q={q}".into();
        assert!(
            matches!(&web("я &?",&cfg)[0].action,Action::Open(s) if s.ends_with("%D1%8F%20%26%3F"))
        );
        cfg.web_browser = r"C:\test\chrome.exe".into();
        assert!(matches!(
            web("я", &cfg)[0].action,
            Action::Browser(_, false)
        ));
        assert_eq!(
            argument(Path::new("chrome.exe"), "--test", true).unwrap(),
            "? --test"
        );
        assert!(argument(Path::new("unknown.exe"), "test", true).is_none());
        assert!(template_url("https://{q}/", "abc").is_none());
        assert!(template_url("https://example.org/", "abc").is_none());
    }
    #[test]
    fn offline_bookmarks() {
        let seq = AtomicU64::new(1);
        assert!(matches!(
            search(None, "a", &seq, 1).unwrap()[0].action,
            Action::Nothing
        ));
        let base = std::env::temp_dir().join(format!(
            "ll-bookmarks-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dir = base.join(r"Microsoft\Edge\User Data\Default");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Bookmarks");
        std::fs::write(&file, b"{").unwrap();
        assert!(read(&file).is_none());
        std::fs::write(&file,r#"{"roots":{"bar":{"children":[{"name":"Тест","url":"https://example.org/"},{"name":"Тест","url":"https://example.org/"},{"name":"Тест","url":"file:///example.org/"},{"name":"Тест","url":"javascript:example.org()"}]}}}"#).unwrap();
        let rows = search(Some(&base), "ТЕСТ example", &seq, 1).unwrap();
        std::fs::remove_dir_all(&base).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(matches!(&rows[0].action,Action::Open(s) if s=="https://example.org/"));
        assert!(search(None, "a", &seq, 0).is_err());
    }
}
