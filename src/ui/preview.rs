//! The preview worker lives only while F1 mode is active.
use super::*;
use std::io::Read;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::sync::mpsc;
use windows::Win32::Storage::FileSystem::*;

const LIMIT: u64 = 1024 * 1024;
const SAMPLE: usize = 8192;
const LOCAL: &str = "Предпросмотр доступен только для локальных файлов без ссылок.";
pub(super) const DONE: u32 = WM_APP + 21;
pub(super) const HEIGHT: f32 = 158.0;

fn content(buf: &[u8], truncated: bool) -> Option<String> {
    let text = if buf.starts_with(&[0xff, 0xfe]) || buf.starts_with(&[0xfe, 0xff]) {
        let le = buf[0] == 0xff;
        let mut units: Vec<_> = buf[2..]
            .chunks_exact(2)
            .map(|p| {
                if le {
                    u16::from_le_bytes([p[0], p[1]])
                } else {
                    u16::from_be_bytes([p[0], p[1]])
                }
            })
            .collect();
        if truncated && units.last().is_some_and(|v| (0xd800..=0xdbff).contains(v)) {
            units.pop();
        }
        String::from_utf16(&units).ok()?
    } else {
        let bytes = buf.strip_prefix(&[239, 187, 191]).unwrap_or(buf);
        match std::str::from_utf8(bytes) {
            Ok(s) => s.to_owned(),
            Err(e) if truncated && e.error_len().is_none() => {
                std::str::from_utf8(&bytes[..e.valid_up_to()])
                    .ok()?
                    .to_owned()
            }
            _ => return None,
        }
    };
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return None;
    }
    Some(text)
}

fn inspect(path: &str) -> std::result::Result<String, &'static str> {
    let b = path.as_bytes();
    if b.len() < 3
        || !b[0].is_ascii_alphabetic()
        || b[1] != b':'
        || !matches!(b[2], b'/' | b'\\')
        || path[2..].contains(':')
    {
        return Err(LOCAL);
    }
    let root = HSTRING::from(format!("{}:\\", b[0] as char));
    if unsafe { GetDriveTypeW(&root) } != 3 {
        return Err(LOCAL);
    }
    let p = Path::new(path);
    let unavailable = "Не удалось прочитать файл.";
    let mut parts: Vec<_> = p.ancestors().collect();
    if parts.len() > 128 {
        return Err(LOCAL);
    }
    while let Some(part) = parts.pop() {
        let m = std::fs::symlink_metadata(part).map_err(|_| unavailable)?;
        if m.file_attributes()
            & (FILE_ATTRIBUTE_REPARSE_POINT.0 | FILE_ATTRIBUTE_OFFLINE.0 | 0x00440000)
            != 0
        {
            return Err(LOCAL);
        }
        if part == p {
            if m.is_dir() {
                return Ok(format!("Папка\n{path}"));
            }
            if m.len() > LIMIT {
                return Ok(format!(
                    "{} байт · Лимит предпросмотра — 1 МиБ\n{path}",
                    m.len()
                ));
            }
        }
    }
    let ext = p
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(
        ext.as_str(),
        "txt"
            | "md"
            | "log"
            | "json"
            | "toml"
            | "yaml"
            | "yml"
            | "ini"
            | "cfg"
            | "csv"
            | "xml"
            | "html"
            | "css"
            | "js"
            | "ts"
            | "py"
            | "rs"
            | "c"
            | "h"
            | "cpp"
            | "cs"
            | "go"
            | "java"
            | "ps1"
            | "bat"
            | "sql"
            | "svg"
            | "srt"
            | "tsv"
            | "sh"
            | ""
    ) {
        return Ok(format!("Для этого формата доступен только путь.\n{path}"));
    }
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(p)
        .map_err(|_| unavailable)?;
    let m = file.metadata().map_err(|_| unavailable)?;
    if !m.is_file() || m.len() > LIMIT || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
    {
        return Err(unavailable);
    }
    let mut bytes = Vec::new();
    file.take(SAMPLE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| unavailable)?;
    let truncated = bytes.len() > SAMPLE;
    bytes.truncate(SAMPLE);
    let mut text =
        content(&bytes, truncated).ok_or("Двоичный файл или неподдерживаемая кодировка.")?;
    if truncated {
        text.push('…');
    }
    if text.is_empty() {
        text = "Пустой файл".into();
    }
    Ok(text)
}

pub(super) struct Panel {
    tx: mpsc::Sender<String>,
    reply: Arc<Mutex<Option<(String, String)>>>,
    current: String,
    body: String,
}
impl Panel {
    fn new(hwnd: HWND) -> Option<Self> {
        let (tx, rx) = mpsc::channel::<String>();
        let reply = Arc::new(Mutex::new(None));
        let out = reply.clone();
        let handle = hwnd.0 as usize;
        std::thread::Builder::new()
            .spawn(move || {
                while let Ok(mut path) = rx.recv() {
                    loop {
                        match rx.recv_timeout(Duration::from_millis(100)) {
                            Ok(next) => path = next,
                            Err(mpsc::RecvTimeoutError::Disconnected) => return,
                            Err(mpsc::RecvTimeoutError::Timeout) => break,
                        }
                    }
                    let text = inspect(&path).unwrap_or_else(str::to_owned);
                    *out.lock().unwrap() = Some((path, text));
                    unsafe {
                        let _ = PostMessageW(Some(HWND(handle as _)), DONE, WPARAM(0), LPARAM(0));
                    }
                }
            })
            .ok()?;
        Some(Self {
            tx,
            reply,
            current: String::new(),
            body: String::new(),
        })
    }

    pub(super) fn update<'a>(&'a mut self, item: &'a Item) -> &'a str {
        let path = item.file.as_deref().or_else(|| match &item.action {
            Action::Open(v) | Action::Launch(v) if Path::new(v).is_absolute() => Some(v.as_str()),
            _ => None,
        });
        let Some(path) = path else {
            self.current.clear();
            return if item.sub.is_empty() {
                &item.title
            } else {
                &item.sub
            };
        };
        if self.current != path {
            self.current = path.to_owned();
            self.body = "Загрузка…".into();
            let _ = self.tx.send(self.current.clone());
        }
        if let Some((id, text)) = self.reply.lock().unwrap().take()
            && id == self.current
        {
            self.body = text;
        }
        &self.body
    }
}
pub(super) fn toggle(hwnd: HWND) {
    with(|s| {
        if s.preview.take().is_none() {
            s.preview = Panel::new(hwnd);
        }
        s.top = s.top.min(s.items.len().saturating_sub(s.visible_rows()));
        s.select(s.sel);
    });
    relayout(hwnd);
}
#[test]
fn bounded_file() {
    let path = std::env::temp_dir().join(format!(
        "ll-f1-{}-{}.txt",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut f = std::fs::File::create_new(&path).unwrap();
    use std::io::Write;
    f.write_all("Пример".as_bytes()).unwrap();
    let name = path.to_str().unwrap();
    assert_eq!(inspect(name).unwrap(), "Пример");
    f.write_all(&vec![b'a'; SAMPLE]).unwrap();
    assert!(inspect(name).unwrap().ends_with('…'));
    f.set_len(LIMIT + 1).unwrap();
    assert!(inspect(name).unwrap().contains("1 МиБ"));
    drop(f);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn decoding() {
    assert_eq!(content(b"\xef\xbb\xbfhello", false).unwrap(), "hello");
    assert_eq!(content(&[255, 254, 47, 4], false).unwrap(), "Я");
    assert_eq!(content(&[65, 208], true).unwrap(), "A");
    assert!(content(b"A\0B", false).is_none());
    assert!(inspect(r"\\server\share\a.txt").is_err());
    assert!(inspect(r"C:\a.txt:hidden").is_err());
}
