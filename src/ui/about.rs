//! On-demand diagnostics for the settings window. No recursive profile scans.
use super::*;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::result::Result;
use std::sync::mpsc::{Receiver, channel};

pub(super) const DONE: u32 = WM_APP + 38;
const REPARSE_POINT: u32 = 0x400;
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Icons,
    Logs,
}

impl Kind {
    fn accepts(self, path: &Path) -> bool {
        let Some(name) = path.file_name().and_then(|v| v.to_str()) else {
            return false;
        };
        match self {
            Self::Logs => path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("log")),
            Self::Icons => {
                // catalog::icon writes <id>-<version>.png. Leave unrelated images alone.
                let Some((id, v)) = name.strip_suffix(".png").and_then(|s| s.rsplit_once('-'))
                else {
                    return false;
                };
                !id.is_empty()
                    && v.contains('.')
                    && v.split('.')
                        .all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()))
            }
        }
    }

    fn folder(self, root: &Path) -> std::io::Result<Option<std::path::PathBuf>> {
        let mut path = root.to_path_buf();
        if !path.is_absolute() {
            return Err(std::io::Error::other("Не задана папка данных."));
        }
        let parts: &[&str] = match self {
            Self::Icons => &["cache", "icons"],
            Self::Logs => &["logs"],
        };
        for part in std::iter::once(&"").chain(parts) {
            if !part.is_empty() {
                path.push(part);
            }
            match fs::symlink_metadata(&path) {
                Ok(m) if m.is_dir() && m.file_attributes() & REPARSE_POINT == 0 => {}
                Ok(_) => return Err(std::io::Error::other("Путь не является обычной папкой.")),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(e),
            }
        }
        Ok(Some(path))
    }
}

#[derive(Default, Debug)]
struct Stats {
    bytes: u64,
    count: usize,
    removed: usize,
    failed: usize,
}
impl Stats {
    fn label(&self) -> String {
        let size = match self.bytes {
            0..=1023 => format!("{} Б", self.bytes),
            1024..=1048575 => format!("{:.1} КБ", self.bytes as f64 / 1024.),
            _ => format!("{:.1} МБ", self.bytes as f64 / 1048576.),
        };
        let mut s = format!("{} · файлов: {}", size.replace('.', ","), self.count);
        if self.removed != 0 {
            s.push_str(&format!(" · удалено: {}", self.removed));
        }
        if self.failed != 0 {
            s.push_str(&format!(" · ошибок: {}", self.failed));
        }
        s
    }
}

fn inspect(root: &Path, kind: Kind, clean: bool) -> std::io::Result<Stats> {
    let mut stats = Stats::default();
    let Some(folder) = kind.folder(root)? else {
        return Ok(stats);
    };
    for entry in fs::read_dir(folder)? {
        let Ok(item) = entry else {
            stats.failed += 1;
            continue;
        };
        let path = item.path();
        if !kind.accepts(&path) {
            continue;
        }
        let Ok(meta) = item.metadata() else {
            stats.failed += 1;
            continue;
        };
        // FILE_ATTRIBUTE_REPARSE_POINT includes symlinks and junctions.
        if !meta.is_file() || meta.file_attributes() & REPARSE_POINT != 0 {
            continue;
        }
        if clean {
            if fs::remove_file(&path).is_ok() {
                stats.removed += 1;
                continue;
            }
            stats.failed += 1;
        }
        stats.bytes += meta.len();
        stats.count += 1;
    }
    Ok(stats)
}

type Report = Result<Stats, String>;
enum Reply {
    Storage(Report, Report),
    Update(Result<Option<String>, String>),
}
#[derive(Default)]
pub(super) struct About {
    rx: Option<Receiver<Reply>>,
    pub cleaning: bool,
    pub version: String,
    pub icons: String,
    pub logs: String,
    pub can_clean: [bool; 2],
}

impl About {
    pub fn busy(&self) -> bool {
        self.rx.is_some()
    }

    fn start(&mut self, h: HWND, work: impl FnOnce() -> Reply + Send + 'static) {
        let (tx, rx) = channel();
        let handle = h.0 as isize;
        let result = std::thread::Builder::new().spawn(move || {
            if tx.send(work()).is_ok() {
                unsafe {
                    let _ = PostMessageW(Some(HWND(handle as _)), DONE, WPARAM(0), LPARAM(0));
                }
            }
        });
        if result.is_ok() {
            self.rx = Some(rx);
        } else {
            self.cleaning = false;
            self.version = "Не удалось запустить проверку".into();
            self.icons = "Повторите попытку".into();
            self.logs = self.icons.clone();
        }
    }

    pub fn storage(&mut self, h: HWND, clean: Option<Kind>) {
        if self.busy() {
            return;
        }
        self.cleaning = clean.is_some();
        self.icons = "Подсчёт…".into();
        self.logs = self.icons.clone();
        self.can_clean = [false; 2];
        self.start(h, move || {
            let root = config::dir();
            let report =
                |kind| inspect(&root, kind, clean == Some(kind)).map_err(|e| e.to_string());
            Reply::Storage(report(Kind::Icons), report(Kind::Logs))
        });
    }

    pub fn check(&mut self, h: HWND) {
        if self.busy() {
            return;
        }
        self.version = "Проверяем обновления…".into();
        self.start(h, || {
            Reply::Update(crate::update::query_newer().map(|r| r.map(|r| r.version)))
        });
    }

    pub fn finish(&mut self) {
        let Some(rx) = &self.rx else { return };
        let Ok(reply) = rx.try_recv() else { return };
        self.rx = None;
        self.cleaning = false;
        match reply {
            Reply::Storage(icons, logs) => {
                self.can_clean = [&icons, &logs].map(|r| r.as_ref().is_ok_and(|s| s.count > 0));
                let label = |r: Report| match r {
                    Ok(s) => s.label(),
                    Err(e) => format!("Недоступно · {e}"),
                };
                self.icons = label(icons);
                self.logs = label(logs);
            }
            Reply::Update(result) => {
                self.version = match result {
                    Ok(Some(v)) => format!("Доступна версия {v} · откройте «Релизы»"),
                    Ok(None) => "Установлена актуальная версия".into(),
                    Err(e) => format!("Не удалось проверить обновления · {e}"),
                }
            }
        }
    }
}

#[test]
fn cleanup_is_scoped() {
    let root = std::env::temp_dir().join(format!("litelaunch-about-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let icons = root.join("cache/icons");
    let logs = root.join("logs");
    assert_eq!(inspect(&root, Kind::Logs, false).unwrap().bytes, 0);
    fs::create_dir_all(&icons).unwrap();
    fs::create_dir(&logs).unwrap();
    let kept = [
        "config.json",
        "pins.json",
        "plugin_pins.json",
        "clipboard.json",
        "shell_history.json",
        "recent.json",
        "usage.json",
        "cache/icons/custom.png",
        "logs/config.json",
        "outside.log",
    ];
    for name in kept {
        fs::write(root.join(name), b"keep").unwrap();
    }
    fs::write(icons.join("example-name-1.0.0.png"), b"abc").unwrap();
    fs::write(logs.join("app.log"), b"abcd").unwrap();
    assert_eq!(inspect(&root, Kind::Icons, false).unwrap().bytes, 3);
    assert_eq!(inspect(&root, Kind::Icons, true).unwrap().removed, 1);
    assert_eq!(inspect(&root, Kind::Logs, false).unwrap().bytes, 4);
    assert_eq!(inspect(&root, Kind::Logs, true).unwrap().removed, 1);
    assert_eq!(inspect(&root, Kind::Logs, true).unwrap().removed, 0);
    for name in kept {
        assert_eq!(fs::read(root.join(name)).unwrap(), b"keep");
        fs::remove_file(root.join(name)).unwrap();
    }
    for dir in [icons, logs, root.join("cache"), root] {
        fs::remove_dir(dir).unwrap();
    }
}
