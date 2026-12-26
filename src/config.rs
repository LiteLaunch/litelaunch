//! Settings in %APPDATA%\LiteLaunch\config.json, created with defaults on first run.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use crate::util::read_json;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    /// "Alt+Space", "Ctrl+Shift+K", "Win+F2"...
    pub hotkey: String,
    pub query_hotkeys: BTreeMap<String,String>,
    /// "auto" follows the Windows light/dark mode; "windows" also takes the Windows accent color;
    /// or a fixed "light", "dark", "amoled" (pure black).
    pub theme: String,
    pub max_results: usize,
    /// Window width in DIPs.
    pub width: u32,
    pub monitor: String,
    pub position: String,
    pub search_precision: String,
    /// Keep the last query when the window reopens (selected, so typing replaces it).
    pub keep_last_query: bool,
    pub home_commands: bool,
    pub home_mode: String,
    pub ignore_hotkeys_fullscreen: bool,
    /// Type Latin letters whatever the keyboard layout (switch layouts in the window to override).
    pub force_english: bool,
    /// Query font size in DIPs; the query band keeps Flow Launcher's proportions (3.55x as tall).
    pub input_font_size: f32,
    /// Height of the query band in DIPs, independent of the font; 0 = 3.55x the font size.
    pub input_height: f32,
    /// Apps left out of results: "@windows" (Windows' own apps, see apps::is_system),
    /// or an app's name, its exe name, or a folder it lives in.
    pub blacklist: Vec<String>,
    /// Shown even if blacklisted; same kinds of entries.
    pub whitelist: Vec<String>,
    /// Left of the query: empty for nothing, a path to an image/.ico/.exe, or any text (a symbol, an emoji).
    pub search_icon: String,
    pub calculator_enabled: bool,
    pub disabled_plugins: std::collections::BTreeSet<String>,
    pub kill_keyword: String,
    pub steam_keyword: String,
    pub bookmarks_keyword: String,
    pub web_browser: String,
    pub web_template: String,
    pub web_keyword: String,
    pub windows_settings_keyword: String,
    pub everything_keyword: String,
    /// Shell: `> command` in PowerShell 7; empty turns it off.
    pub shell_keyword: String,
    /// Window for shell commands: "auto" (lite-term if installed, else Windows Terminal,
    /// else a plain console), "lite-term", "wt", "console", or a path to a terminal exe
    /// that takes the command line as its arguments.
    pub shell_terminal: String,
    /// Clipboard history: `cb words`; empty turns it off (and stops recording).
    pub clip_keyword: String,
    /// pythonw.exe used for the plugins.
    pub python: String,
    /// Python plugins speaking Flow Launcher's JSON-RPC v1 (one process per call).
    pub plugins: Vec<PluginConfig>,
    pub aliases: BTreeMap<String, String>,
    pub system_actions: bool,
    /// Settings of the native (DLL) plugins by plugin id, e.g. "yad": {"keyword": "yad", ...}.
    /// A plugin missing here gets its defaults written on first start.
    pub plugin_settings: BTreeMap<String, Value>,
    /// Where the plugin manager takes the list of plugins from: a URL or a local plugins.json;
    /// empty for the official one on GitHub.
    pub plugin_catalog: String,
    /// Look for a new LiteLaunch on GitHub once a day.
    pub check_updates: bool,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
    #[serde(skip)]
    pub read_only: bool,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct PluginConfig {
    pub name: String,
    pub keyword: String,
    /// Plugin folder (the one with plugin.json).
    pub dir: String,
    /// Script inside `dir`, from plugin.json ExecuteFileName.
    pub entry: String,
    /// Icon inside `dir`.
    pub icon: String,
    /// A JSON file sent as "settings" with every request (Flow keeps one per plugin).
    pub settings_file: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hotkey: "Alt+Space".into(),
            query_hotkeys: BTreeMap::new(),
            theme: "auto".into(),
            max_results: 6,
            width: 680,
            monitor: "cursor".into(),
            position: "quarter".into(),
            search_precision: "fuzzy".into(),
            keep_last_query: true,
            home_commands: false,
            home_mode: String::new(),
            ignore_hotkeys_fullscreen: false,
            force_english: true,
            input_font_size: 18.0,
            input_height: 0.0,
            search_icon: String::new(),
            blacklist: vec!["@windows".into()],
            whitelist: vec!["Command Prompt".into(), "Windows PowerShell".into(), "PowerShell".into()],
            calculator_enabled: true,
            disabled_plugins: Default::default(),
            kill_keyword: "kill".into(),
            steam_keyword: "st".into(),
            bookmarks_keyword: "bm".into(),
            web_browser: String::new(),
            web_template: String::new(),
            web_keyword: "web".into(),
            windows_settings_keyword: "win".into(),
            everything_keyword: "f".into(),
            shell_keyword: ">".into(),
            shell_terminal: "auto".into(),
            clip_keyword: "cb".into(),
            python: "pythonw".into(),
            plugins: Vec::new(),
            aliases: BTreeMap::new(),
            system_actions: false,
            plugin_settings: BTreeMap::new(),
            plugin_catalog: String::new(),
            check_updates: true,
            extra: BTreeMap::new(),
            read_only: false,
        }
    }
}

pub fn dir() -> PathBuf {
    PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("LiteLaunch")
}

pub fn path() -> PathBuf {
    dir().join("config.json")
}

fn decode(raw: Option<&Value>, missing: bool) -> Config {
    if missing { return Config::default(); }
    raw.filter(|v| v.is_object()).and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_else(|| Config { read_only: true, check_updates: false, clip_keyword: String::new(), ..Default::default() })
}

#[test]
fn config_compatibility() {
    let json = serde_json::json!({"hotkey":"Ctrl+Space","future":{"color":12}});
    let cfg = decode(Some(&json), false);
    assert!(!cfg.read_only && !cfg.system_actions && cfg.aliases.is_empty());
    assert_eq!(serde_json::to_value(&cfg).unwrap()["future"], json["future"]);
    assert!(decode(Some(&serde_json::json!({"aliases":42})), false).read_only);
    assert!(decode(None, false).read_only);
    assert!(!decode(None, true).read_only);
}

pub fn load() -> Config {
    let raw = read_json(&path());
    let mut cfg = decode(raw.as_ref(), raw.is_none() && matches!(path().try_exists(), Ok(false)));
    if cfg.read_only { return cfg; }
    // Before plugins became DLLs their settings sat at the top level ("yad": {...}).
    // Saving drops those keys, so the old file is kept once.
    if raw.as_ref().is_some_and(|r| r.get("plugin_settings").is_none() && r.get("yad").is_some()) {
        let _ = std::fs::copy(path(), dir().join("config.before-dll-plugins.json"));
    }
    for id in ["yad", "vd", "zapret"] {
        if let Some(old) = raw.as_ref().and_then(|r| r.get(id)).filter(|v| v.is_object()) {
            cfg.plugin_settings.entry(id.to_string()).or_insert_with(|| old.clone());
            cfg.extra.remove(id);
        }
    }
    cfg.input_font_size = cfg.input_font_size.clamp(10.0, 40.0);
    if cfg.input_height > 0.0 {
        // At least room for the text itself.
        cfg.input_height = cfg.input_height.clamp(cfg.input_font_size * 1.6, 200.0);
    }
    save(&cfg);
    cfg
}

/// Write on the same volume so a failed replacement leaves the original intact.
pub fn atomic_write(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = std::fs::OpenOptions::new().create_new(true).write(true).open(&temp)?;
    let result = (|| {
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, path)
    })();
    if result.is_err() { let _ = std::fs::remove_file(temp); }
    result
}

pub fn save(cfg: &Config) {
    if cfg.read_only { return; }
    let _ = std::fs::create_dir_all(dir());
    if let Ok(s) = serde_json::to_vec_pretty(cfg) {
        let _ = atomic_write(&path(), &s);
    }
}

#[derive(Default)]
pub struct Recent(pub Vec<String>);

impl Recent {
    pub fn load() -> Self {
        let mut entries: Vec<String> = read_json(&dir().join("recent.json"))
            .and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        entries.truncate(32);
        Self(entries)
    }

    fn remember(&mut self, target: &str) {
        self.0.retain(|t| t != target);
        self.0.insert(0, target.to_owned());
        self.0.truncate(32);
    }

    pub fn record(&mut self, target: &str) {
        self.remember(target);
        if let Ok(data) = serde_json::to_vec(&self.0) {
            let _ = std::fs::write(dir().join("recent.json"), data);
        }
    }
}

#[test]
fn recent_is_bounded_and_unique() {
    let mut list = Recent::default();
    for i in 0..40 { list.remember(&i.to_string()); }
    list.remember("12");
    assert_eq!(list.0.len(), 32);
    assert_eq!(&list.0[..2], ["12", "39"]);
    assert_eq!(list.0.iter().filter(|t| *t == "12").count(), 1);
}

/// Launch counts per target, used to rank frequently used results higher.
pub struct Usage(pub HashMap<String, u32>);

impl Usage {
    fn path() -> PathBuf {
        dir().join("usage.json")
    }

    pub fn load() -> Self {
        Self(std::fs::read_to_string(Self::path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default())
    }

    pub fn bump(&mut self, key: &str) {
        let count = self.0.entry(key.to_string()).or_default();
        *count = count.saturating_add(1);
        let _ = std::fs::create_dir_all(dir());
        if let Ok(s) = serde_json::to_string(&self.0) {
            let _ = std::fs::write(Self::path(), s);
        }
    }

    pub fn get(&self, key: &str) -> u32 {
        self.0.get(key).copied().unwrap_or(0)
    }
}

/// Pinned results: an exact query (lowercased, trimmed) -> launch targets in display order.
/// Edited from the window (Ctrl+P, Ctrl+Up/Down), stored in pins.json.
pub struct Pins(pub HashMap<String, Vec<String>>);

impl Pins {
    fn path() -> PathBuf {
        dir().join("pins.json")
    }

    pub fn load() -> Self {
        Self(read_json(&Self::path()).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default())
    }

    fn save(&self) {
        let _ = std::fs::create_dir_all(dir());
        if let Ok(s) = serde_json::to_string_pretty(&self.0) {
            let _ = std::fs::write(Self::path(), s);
        }
    }

    fn key(query: &str) -> String {
        query.trim().to_lowercase()
    }

    pub fn get(&self, query: &str) -> &[String] {
        self.0.get(&Self::key(query)).map_or(&[], Vec::as_slice)
    }

    /// Pins `target` at the end of the query's list, or unpins it.
    pub fn toggle(&mut self, query: &str, target: &str) {
        let key = Self::key(query);
        // The empty key is reserved for global home pins.
        let list = self.0.entry(key.clone()).or_default();
        match list.iter().position(|t| t == target) {
            Some(i) => {
                list.remove(i);
            }
            None => list.push(target.to_string()),
        }
        if list.is_empty() {
            self.0.remove(&key);
        }
        self.save();
    }

    /// Moves a pinned target one place up (-1) or down (+1).
    pub fn shift(&mut self, query: &str, target: &str, delta: isize) {
        let Some(list) = self.0.get_mut(&Self::key(query)) else { return };
        let Some(i) = list.iter().position(|t| t == target) else { return };
        let j = i as isize + delta;
        if j >= 0 && (j as usize) < list.len() {
            list.swap(i, j as usize);
            self.save();
        }
    }
}

/// A row pinned under a plugin's keyword: a copy of it, shown first whenever the keyword is typed,
/// even if the plugin does not offer the row at the moment.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PinnedRow {
    /// What identifies the row among the plugin's results (see search::Item::pin_key).
    pub key: String,
    pub title: String,
    #[serde(default)]
    pub sub: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glyph: Option<char>,
    pub action: PinnedAction,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum PinnedAction {
    Launch(String),
    Copy(String),
    SetQuery(String),
    Shell(String),
    Clip(String),
    /// A native plugin's own action, handed back to it.
    Plugin {
        op: Value,
        #[serde(default)]
        hide_first: bool,
    },
}

/// Rows pinned inside plugins: scope ("shell", "clip" or a native plugin's id) -> rows in
/// display order. Edited from the window (Ctrl+P, Ctrl+Up/Down, actions menu), stored in
/// plugin_pins.json.
#[derive(Default)]
pub struct PluginPins(pub BTreeMap<String, Vec<PinnedRow>>);

impl PluginPins {
    fn path() -> PathBuf {
        dir().join("plugin_pins.json")
    }

    pub fn load() -> Self {
        Self(read_json(&Self::path()).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default())
    }

    fn save(&self) {
        let _ = std::fs::create_dir_all(dir());
        if let Ok(s) = serde_json::to_string_pretty(&self.0) {
            let _ = std::fs::write(Self::path(), s);
        }
    }

    pub fn get(&self, scope: &str) -> &[PinnedRow] {
        self.0.get(scope).map_or(&[], Vec::as_slice)
    }

    pub fn contains(&self, scope: &str, key: &str) -> bool {
        self.get(scope).iter().any(|r| r.key == key)
    }

    /// Pins the row at the end of the scope's list, or unpins it.
    pub fn toggle(&mut self, scope: &str, row: PinnedRow) {
        let list = self.0.entry(scope.to_string()).or_default();
        match list.iter().position(|r| r.key == row.key) {
            Some(i) => {
                list.remove(i);
            }
            None => list.push(row),
        }
        if list.is_empty() {
            self.0.remove(scope);
        }
        self.save();
    }

    /// Moves a pinned row one place up (-1) or down (+1).
    pub fn shift(&mut self, scope: &str, key: &str, delta: isize) {
        let Some(list) = self.0.get_mut(scope) else { return };
        let Some(i) = list.iter().position(|r| r.key == key) else { return };
        let j = i as isize + delta;
        if j >= 0 && (j as usize) < list.len() {
            list.swap(i, j as usize);
            self.save();
        }
    }
}

/// Results hidden with "Скрыть из результатов" (launch targets), stored in hidden.json.
/// The tray menu brings them back.
pub struct Hidden(pub Vec<String>);

impl Hidden {
    fn path() -> PathBuf {
        dir().join("hidden.json")
    }

    pub fn load() -> Self {
        Self(read_json(&Self::path()).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default())
    }

    fn save(&self) {
        let _ = std::fs::create_dir_all(dir());
        if let Ok(s) = serde_json::to_string_pretty(&self.0) {
            let _ = std::fs::write(Self::path(), s);
        }
    }

    pub fn contains(&self, target: &str) -> bool {
        self.0.iter().any(|t| t == target)
    }

    pub fn add(&mut self, target: &str) {
        if !self.contains(target) {
            self.0.push(target.to_string());
            self.save();
        }
    }

    pub fn clear(&mut self) {
        self.0.clear();
        self.save();
    }
}
