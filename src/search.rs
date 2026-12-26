//! Turns a query into results: keyword routing to Process Killer / Steam / Python plugins,
//! otherwise programs + calculator + keyword hints. Pinned results go first.

use crate::apps::App;
use crate::config::{Config, Hidden, PinnedAction, PinnedRow, Pins, PluginPins, Usage};
use crate::plugins::Native;
use crate::pyplugin::{PyResult, RpcAction};
use crate::{calc, fuzzy, procs};
use serde_json::Value;
use std::sync::{Arc, RwLock};

/// Plugin-pin scopes of the built-in shell and clipboard history (native plugins use their id).
const SHELL_SCOPE: &str = "shell";
const CLIP_SCOPE: &str = "clip";

pub struct Item {
    pub title: String,
    pub sub: String,
    /// Shell parsing name or file path to take the icon from.
    pub icon: Option<String>,
    pub score: i64,
    pub action: Action,
    /// Pinned to the current query: shown first, in the user's order.
    pub pinned: bool,
    /// The program's file on disk, for the actions menu.
    pub file: Option<String>,
    /// A Segoe Fluent Icons glyph drawn instead of `icon` (actions menu rows).
    pub glyph: Option<char>,
}

impl Item {
    pub fn new(title: impl Into<String>, sub: impl Into<String>, icon: Option<String>, score: i64, action: Action) -> Self {
        Self { title: title.into(), sub: sub.into(), icon, score, action, pinned: false, file: None, glyph: None }
    }

    fn with_file(mut self, file: Option<String>) -> Self {
        self.file = file;
        self
    }

    /// The actions menu (Right arrow) for this result; empty if it has none.
    pub fn actions(&self) -> Vec<Item> {
        let mut v = Vec::new();
        let action = |glyph: char, title: &str, action: Action| {
            let mut it = Item::new(title, self.title.clone(), None, 0, action);
            it.glyph = Some(glyph);
            it
        };
        if let Some(file) = &self.file {
            if file.to_lowercase().ends_with(".exe") {
                v.push(action('\u{E7EF}', "Запустить от имени администратора", Action::RunAsAdmin(file.clone())));
            }
            v.push(action('\u{E838}', "Показать в папке", Action::Reveal(file.clone())));
        }
        if let Some(target) = self.target() {
            v.push(action('\u{ED1A}', "Скрыть из результатов", Action::Hide(target.to_string())));
        }
        v
    }

    /// The launch target of results that can be pinned (apps, games).
    pub fn target(&self) -> Option<&str> {
        match &self.action {
            Action::Launch(t) => Some(t),
            _ => None,
        }
    }

    /// What identifies a row that can be pinned inside a plugin: its action.
    pub fn pin_key(&self) -> Option<String> {
        Some(match &self.action {
            Action::Launch(t) => format!("launch:{t}"),
            Action::Copy(s) => format!("copy:{s}"),
            Action::SetQuery(q) => format!("query:{q}"),
            Action::Shell(c) => format!("shell:{c}"),
            Action::Clip(c) => format!("clip:{c}"),
            Action::Native { op, .. } => format!("plugin:{op}"),
            _ => return None,
        })
    }

    /// A copy of the row to keep among a plugin's pins.
    pub fn to_pinned(&self) -> Option<PinnedRow> {
        let action = match &self.action {
            Action::Launch(t) => PinnedAction::Launch(t.clone()),
            Action::Copy(s) => PinnedAction::Copy(s.clone()),
            Action::SetQuery(q) => PinnedAction::SetQuery(q.clone()),
            Action::Shell(c) => PinnedAction::Shell(c.clone()),
            Action::Clip(c) => PinnedAction::Clip(c.clone()),
            Action::Native { op, hide_first, .. } => PinnedAction::Plugin { op: op.clone(), hide_first: *hide_first },
            _ => return None,
        };
        // A shell row's subtitle is about the typed command or the history, not about the pin.
        let sub = if matches!(action, PinnedAction::Shell(_)) { String::new() } else { self.sub.clone() };
        Some(PinnedRow { key: self.pin_key()?, title: self.title.clone(), sub, icon: self.icon.clone(), glyph: self.glyph, action })
    }
}

pub enum Action {
    Browser(String, bool),
    Open(String),
    Complete(String),
    System(crate::system_actions::Operation),
    /// ShellExecute target; also the usage-count and pin key.
    Launch(String),
    Copy(String),
    Kill(Vec<u32>),
    /// A PowerShell command (see shell.rs).
    Shell(String),
    ShellForget(String),
    /// A clipboard history entry: paste it (see clip.rs).
    Clip(String),
    ClipForget(String),
    ClipClear,
    SetQuery(String),
    /// Index into the config's Flow plugins.
    Py { plugin: usize, action: RpcAction },
    /// A native plugin's own action (index into Engine::natives), handed back to it.
    Native { plugin: usize, op: Value, hide_first: bool },
    RunAsAdmin(String),
    /// Opens Explorer with the file selected.
    Reveal(String),
    Hide(String),
    /// Removes a Python plugin from the config, or disables a built-in one (by keyword).
    RemovePlugin(String),
    /// Opens the plugin manager window.
    OpenManager,
    OpenSettings,
    /// Installs LiteLaunch's private Python (see python.rs).
    InstallPython,
    /// Pins a row inside a plugin (scope as in PluginPins), or unpins it.
    TogglePluginPin { scope: String, row: PinnedRow },
    /// Downloads and runs the newer LiteLaunch installer (update.rs).
    UpdateLauncher,
    /// Asks GitHub for a newer LiteLaunch now.
    CheckUpdates,
    Nothing,
}

/// A native plugin's row as a result.
pub fn native_item(plugin: usize, it: litelaunch_plugin::Item) -> Item {
    use litelaunch_plugin::Action as A;
    let action = match it.action {
        A::Nothing => Action::Nothing,
        A::SetQuery(q) => Action::SetQuery(q),
        A::Copy(s) => Action::Copy(s),
        A::Launch(t) => Action::Launch(t),
        A::Plugin(op) => Action::Native { plugin, op, hide_first: it.hide_first },
        A::InstallPython => Action::InstallPython,
    };
    let mut item = Item::new(it.title, it.sub, it.icon, it.score, action).with_file(it.file);
    item.glyph = it.glyph;
    item
}

/// The plugin's view of one of its rows (for its actions menu).
fn to_native(item: &Item) -> litelaunch_plugin::Item {
    let action = match &item.action {
        Action::Native { op, .. } => litelaunch_plugin::Action::Plugin(op.clone()),
        _ => litelaunch_plugin::Action::Nothing,
    };
    let mut it = litelaunch_plugin::Item::new(item.title.clone(), item.sub.clone(), item.icon.clone(), item.score, action);
    it.file = item.file.clone();
    it
}

/// Slow plugin work for the background worker.
pub enum Slow {
    Bookmarks(String),
    Everything(String),
    /// A Flow plugin (index into the config's plugins) and the query text.
    Py(usize, String),
    /// A native plugin (index into Engine::natives), its data for query_slow, and the "…" row note.
    Native(usize, Value, Option<String>),
}

/// Plugin results as items, best first.
pub fn py_items(plugin: usize, mut results: Vec<PyResult>) -> Vec<Item> {
    results.sort_by(|a, b| b.score.cmp(&a.score));
    results
        .into_iter()
        .map(|r| {
            let action = r.action.map_or(Action::Nothing, |action| Action::Py { plugin, action });
            Item::new(r.title, r.sub, r.icon, r.score, action)
        })
        .collect()
}

pub struct Engine {
    pub cfg: Config,
    pub apps: Arc<RwLock<Vec<App>>>,
    pub usage: Usage,
    pub recent: crate::config::Recent,
    pub pins: Pins,
    /// Rows pinned under a plugin's keyword (shell, clipboard, native plugins).
    pub plugin_pins: PluginPins,
    pub hidden: Hidden,
    /// Native (DLL) plugins, see plugins.rs.
    pub natives: Vec<Arc<Native>>,
    pub shell_history: crate::shell::History,
    pub clip: crate::clip::History,
}

/// What the UI should do next besides showing `items`.
pub struct Outcome {
    pub items: Vec<Item>,
    /// Plugin work to run in the background.
    pub slow: Option<Slow>,
}

impl Engine {
    pub fn new(mut cfg: Config, apps: Arc<RwLock<Vec<App>>>, natives: Vec<Arc<Native>>) -> Self {
        // A newly installed plugin: its default settings go into config.json, where they can be edited.
        let mut added = false;
        for n in &natives {
            if !cfg.plugin_settings.contains_key(&n.id) && !n.info.defaults.is_null() {
                let mut defaults = n.info.defaults.clone();
                if n.id == "steam" && defaults.is_object() {
                    defaults["keyword"] = Value::String(cfg.steam_keyword.clone());
                }
                cfg.plugin_settings.insert(n.id.clone(), defaults);
                added = true;
            }
        }
        if added {
            crate::config::save(&cfg);
        }
        let recent = if cfg.home_mode == "recent" { crate::config::Recent::load() } else { Default::default() };
        Self { cfg, apps, recent, usage: Usage::load(), pins: Pins::load(), plugin_pins: PluginPins::load(), hidden: Hidden::load(), natives, shell_history: crate::shell::History::load(), clip: crate::clip::History::load() }
    }

    /// A native plugin's current settings.
    pub fn native_settings(&self, i: usize) -> Value {
        self.natives.get(i).map(|n| n.settings(&self.cfg.plugin_settings).clone()).unwrap_or(Value::Null)
    }

    /// Runs a native plugin's action; saves its settings if it changed them.
    pub fn run_native(&mut self, i: usize, op: Value) -> Result<litelaunch_plugin::After, String> {
        let Some(n) = self.natives.get(i).cloned() else { return Err("плагин не загружен".into()) };
        let (after, settings) = n.run(&self.native_settings(i), op).map_err(|e| format!("{}: {e}", n.info.name))?;
        if let Some(s) = settings {
            self.cfg.plugin_settings.insert(n.id.clone(), s);
            crate::config::save(&self.cfg);
        }
        Ok(after)
    }

    pub fn search(&mut self, query: &str) -> Outcome {
        let mut out = Outcome { items: Vec::new(), slow: None };
        if query.trim().is_empty() {
            out.items = self.home();
            return out;
        }
        if let Some(cmd) = crate::shell::strip(&self.cfg.shell_keyword, query) {
            out.items = crate::shell::search(&self.shell_history, cmd);
            self.apply_plugin_pins(SHELL_SCOPE, cmd, &mut out.items);
            return out;
        }
        if let Some((kw, rest)) = query.split_once(' ') {
            if !self.cfg.kill_keyword.is_empty() && kw.eq_ignore_ascii_case(&self.cfg.kill_keyword) {
                out.items = self.kill(rest.trim());
                return out;
            }
            if !self.cfg.clip_keyword.is_empty() && kw.eq_ignore_ascii_case(&self.cfg.clip_keyword) {
                out.items = crate::clip::search(&self.clip, rest.trim());
                self.apply_plugin_pins(CLIP_SCOPE, rest.trim(), &mut out.items);
                return out;
            }
            for (i, n) in self.natives.iter().enumerate() {
                let settings = n.settings(&self.cfg.plugin_settings);
                let nkw = n.keyword(settings);
                if nkw.is_empty() || !kw.eq_ignore_ascii_case(&nkw) {
                    continue;
                }
                match n.query(settings, rest.trim()) {
                    Ok(reply) => {
                        out.items = reply.items.into_iter().map(|it| native_item(i, it)).collect();
                        out.slow = reply.slow.map(|data| Slow::Native(i, data, reply.slow_note));
                    }
                    Err(e) => out.items = vec![Item::new(format!("{}: ошибка", n.info.name), e, n.info.icon.clone(), 0, Action::Nothing)],
                }
                let id = n.id.clone();
                self.apply_plugin_pins(&id, rest.trim(), &mut out.items);
                return out;
            }
            if let Some(i) = self.cfg.plugins.iter().position(|p| !p.keyword.is_empty() && p.keyword.eq_ignore_ascii_case(kw)) {
                out.slow = Some(Slow::Py(i, rest.trim().to_string()));
                return out;
            }
        }
        if let Some(filter) = query.trim().strip_prefix('?') {
            out.items = self.commands(filter.trim(), true);
            return out;
        }
        let (key, arg) = query.trim_start().split_once(' ').unwrap_or((query.trim(), ""));
        if self.cfg.system_actions && key.eq_ignore_ascii_case("sys") && !self.reserved("sys") {
            out.items = crate::system_actions::items(arg.trim());
            return out;
        }
        if let Some((name, template)) = self.cfg.aliases.iter().find(|(k, _)| k.eq_ignore_ascii_case(key))
            && !self.alias_conflict(name)
        {
            let arg = arg.trim();
            let item = if template.contains("{q}") && arg.is_empty() {
                Item::new("Введите поисковый запрос", name, None, 0, Action::Complete(format!("{name} ")))
            } else if let Some(target) = crate::address::alias(template, arg) {
                Item::new(&target, "Алиас · Enter — открыть", None, 0, Action::Open(target.clone()))
            } else {
                Item::new("Проверьте адрес или аргументы алиаса", name, None, 0, Action::Nothing)
            };
            out.items.push(item);
            return out;
        }
        if query.trim_start().contains(' ') {
            if key.eq_ignore_ascii_case(&self.cfg.bookmarks_keyword) && self.browser_enabled(key, false) {
                if arg.trim().is_empty() {
                    out.items.push(Item::new("Закладки браузеров", "Введите часть названия или адреса", None, 0, Action::Nothing));
                } else {
                    out.slow = Some(Slow::Bookmarks(arg.trim().into()));
                }
                return out;
            }
            if key.eq_ignore_ascii_case(&self.cfg.web_keyword) && self.browser_enabled(key, true) {
                out.items = crate::browser_search::web(arg.trim(), &self.cfg);
                return out;
            }
        }
        if query.trim_start().contains(' ') && key.eq_ignore_ascii_case(&self.cfg.windows_settings_keyword)
            && self.settings_enabled()
        {
            out.items = crate::windows_settings::items(arg.trim());
            return out;
        }
        // Existing plugins and user aliases always own their prefixes.
        if query.trim_start().contains(' ') && key.eq_ignore_ascii_case(&self.cfg.everything_keyword) && self.files_enabled() {
            let text=arg.trim();
            if text.is_empty() {
                out.items.push(Item::new("Поиск файлов и папок","Введите часть имени, например отчёт.pdf. Нужен запущенный Everything.",None,0,Action::Nothing));
            } else {
                out.slow=Some(Slow::Everything(text.to_owned()));
            }
            return out;
        }
        if let Some(target) = crate::address::resolve(query) {
            out.items.push(Item::new(&target, "Enter — открыть", None, 0, Action::Open(target.clone())));
            self.apply_pins(query, &mut out.items);
            return out;
        }
        out.items = self.global(query.trim());
        self.apply_pins(query, &mut out.items);
        out
    }

    /// The actions menu for a result under `query`: pinning it inside its plugin, its own
    /// actions, plus removing the plugin on keyword rows.
    pub fn actions(&self, query: &str, item: &Item) -> Vec<Item> {
        let mut v = Vec::new();
        if let Action::Native { plugin, .. } = &item.action
            && let Some(n) = self.natives.get(*plugin)
        {
            let extra = n.actions(n.settings(&self.cfg.plugin_settings), to_native(item));
            v.extend(extra.into_iter().map(|it| native_item(*plugin, it)));
        }
        // After the plugin's own rows, so their place (Right, Enter) stays the same.
        if let Some((scope, _)) = self.pin_scope(query)
            && let Some(row) = item.to_pinned()
        {
            let (glyph, title) = if self.plugin_pins.contains(&scope, &row.key) {
                ('\u{E77A}', "Открепить (Ctrl+P)")
            } else {
                ('\u{E718}', "Закрепить в плагине (Ctrl+P)")
            };
            let mut it = Item::new(title, item.title.clone(), None, 0, Action::TogglePluginPin { scope, row });
            it.glyph = Some(glyph);
            v.push(it);
        }
        v.extend(item.actions());
        if let Action::SetQuery(q) = &item.action {
            let kw = q.trim();
            let title = if self.cfg.plugins.iter().any(|p| p.keyword.eq_ignore_ascii_case(kw)) {
                "Удалить плагин"
            } else {
                "Отключить"
            };
            let mut it = Item::new(title, item.title.clone(), None, 0, Action::RemovePlugin(kw.to_string()));
            it.glyph = Some('\u{E74D}');
            v.push(it);
        }
        if let Action::Clip(text) = &item.action {
            let row = |glyph: char, title: &str, action: Action| {
                let mut it = Item::new(title, item.title.clone(), None, 0, action);
                it.glyph = Some(glyph);
                it
            };
            v.push(row('\u{E8C8}', "Скопировать", Action::Copy(text.clone())));
            v.push(row('\u{E74D}', "Удалить из истории", Action::ClipForget(text.clone())));
            v.push(row('\u{E894}', "Очистить всю историю буфера", Action::ClipClear));
        }
        if let (Action::Shell(cmd), "Из истории") = (&item.action, item.sub.as_str()) {
            let mut it = Item::new("Удалить из истории", cmd.clone(), None, 0, Action::ShellForget(cmd.clone()));
            it.glyph = Some('\u{E74D}');
            v.push(it);
        }
        v
    }

    /// Python plugins leave the config (their files stay); built-ins lose their keyword,
    /// which turns them off. Saved to config.json; a keyword can be restored there.
    pub fn remove_plugin(&mut self, kw: &str) {
        if kw.eq_ignore_ascii_case(&self.cfg.bookmarks_keyword) && self.browser_enabled(kw, false) {
            self.cfg.bookmarks_keyword.clear();
            crate::config::save(&self.cfg);
            return;
        }
        if kw.eq_ignore_ascii_case(&self.cfg.web_keyword) && self.browser_enabled(kw, true) {
            self.cfg.web_keyword.clear();
            crate::config::save(&self.cfg);
            return;
        }
        if kw.eq_ignore_ascii_case(&self.cfg.windows_settings_keyword) && self.settings_enabled() {
            self.cfg.windows_settings_keyword.clear();
            crate::config::save(&self.cfg);
            return;
        }
        if kw.eq_ignore_ascii_case(&self.cfg.everything_keyword) && self.files_enabled() {
            self.cfg.everything_keyword.clear();
            crate::config::save(&self.cfg);
            return;
        }
        let cfg = &mut self.cfg;
        cfg.plugins.retain(|p| !p.keyword.eq_ignore_ascii_case(kw));
        if cfg.kill_keyword.eq_ignore_ascii_case(kw) {
            cfg.kill_keyword.clear();
        }
        if cfg.clip_keyword.eq_ignore_ascii_case(kw) {
            cfg.clip_keyword.clear();
        }
        if cfg.shell_keyword.eq_ignore_ascii_case(kw) {
            cfg.shell_keyword.clear();
        }
        for n in &self.natives {
            let mut settings = n.settings(&cfg.plugin_settings).clone();
            if n.keyword(&settings).eq_ignore_ascii_case(kw)
                && let Some(obj) = settings.as_object_mut()
            {
                obj.insert("keyword".into(), Value::String(String::new()));
                cfg.plugin_settings.insert(n.id.clone(), settings);
            }
        }
        crate::config::save(cfg);
    }

    /// The plugin a query is under, for plugin pins: its scope ("shell", "clip" or a native
    /// plugin's id) and the text after the keyword. None outside plugins (apps, Steam, kill).
    pub fn pin_scope<'a>(&self, query: &'a str) -> Option<(String, &'a str)> {
        if let Some(cmd) = crate::shell::strip(&self.cfg.shell_keyword, query) {
            return Some((SHELL_SCOPE.into(), cmd));
        }
        let (kw, rest) = query.split_once(' ')?;
        if !self.cfg.clip_keyword.is_empty() && kw.eq_ignore_ascii_case(&self.cfg.clip_keyword) {
            return Some((CLIP_SCOPE.into(), rest.trim()));
        }
        self.natives.iter().find(|n| {
            let nkw = n.keyword(n.settings(&self.cfg.plugin_settings));
            !nkw.is_empty() && kw.eq_ignore_ascii_case(&nkw)
        })
        .map(|n| (n.id.clone(), rest.trim()))
    }

    /// Pins the row under the query's plugin, or unpins it. Returns its key, or None if the query
    /// is not under a plugin or the row cannot be pinned.
    pub fn toggle_plugin_pin(&mut self, query: &str, item: &Item) -> Option<String> {
        let (scope, _) = self.pin_scope(query)?;
        let row = item.to_pinned()?;
        let key = row.key.clone();
        self.plugin_pins.toggle(&scope, row);
        Some(key)
    }

    /// Plugin pins for results that arrive later (a plugin's slow query replaces the list).
    pub fn pin_results(&mut self, query: &str, items: &mut Vec<Item>) {
        if let Some((scope, rest)) = self.pin_scope(query) {
            if scope == "steam" {
                items.retain(|it| !it.target().is_some_and(|t| self.hidden.contains(t)));
                for it in items.iter_mut() {
                    if let Some(t) = it.target() { it.score += self.boost(t); }
                }
                items.sort_by(|a,b| b.score.cmp(&a.score));
                self.apply_pins(query, items);
            }
            self.apply_plugin_pins(&scope, rest, items);
        }
    }

    /// The plugin's pinned rows. With nothing typed after the keyword they all go first, in the
    /// user's order (the plugin's live row replaces the saved copy, so its text is current).
    /// While typing, the plugin's own order stays (its first row is usually what was typed):
    /// live pinned rows just get the mark, and pinned rows that match the text but are missing
    /// come right after the first row.
    fn apply_plugin_pins(&self, scope: &str, rest: &str, items: &mut Vec<Item>) {
        place_pins(self.plugin_pins.get(scope), rest, items, |row| self.pinned_item(scope, row));
    }

    /// A saved pinned row as a result; None if its plugin is no longer loaded.
    fn pinned_item(&self, scope: &str, row: &PinnedRow) -> Option<Item> {
        let action = match &row.action {
            PinnedAction::Launch(t) => Action::Launch(t.clone()),
            PinnedAction::Copy(s) => Action::Copy(s.clone()),
            PinnedAction::SetQuery(q) => Action::SetQuery(q.clone()),
            PinnedAction::Shell(c) => Action::Shell(c.clone()),
            PinnedAction::Clip(c) => Action::Clip(c.clone()),
            PinnedAction::Plugin { op, hide_first } => {
                let plugin = self.natives.iter().position(|n| n.id == scope)?;
                Action::Native { plugin, op: op.clone(), hide_first: *hide_first }
            }
        };
        let mut it = Item::new(row.title.clone(), row.sub.clone(), row.icon.clone(), 0, action);
        it.glyph = row.glyph;
        Some(it)
    }

    /// Puts the query's pinned targets first, in their saved order, whether or not they match it.
    fn apply_pins(&mut self, query: &str, items: &mut Vec<Item>) {
        let pins = self.pins.get(query).to_vec();
        if pins.is_empty() {
            return;
        }
        items.retain(|it| !it.target().is_some_and(|t| pins.iter().any(|p| p == t)));
        let pinned: Vec<Item> = pins
            .iter()
            .filter_map(|t| self.item_for_target(t))
            .map(|mut it| {
                it.pinned = true;
                it
            })
            .collect();
        items.splice(0..0, pinned);
    }

    /// The result for a launch target: an installed app or a Steam game.
    fn item_for_target(&mut self, target: &str) -> Option<Item> {
        if let Some(app) = self.apps.read().unwrap().iter().find(|a| a.target() == target) {
            return Some(app_item(app, 0));
        }
        if target.starts_with("steam://") {
            let id = target.strip_prefix("steam://rungameid/")?.parse::<u64>().ok()?;
            return Some(Item::new(format!("Steam · {id}"), target, None, 0, Action::Launch(target.into())));
        }
        None
    }

    /// Left out by the config's blacklist and not brought back by the whitelist.
    fn blacklisted(&self, app: &App) -> bool {
        let listed = |list: &[String]| list.iter().any(|p| matches_app(app, p));
        listed(&self.cfg.blacklist) && !listed(&self.cfg.whitelist)
    }

    fn boost(&self, target: &str) -> i64 {
        (self.usage.get(target) as i64 * 25).min(300)
    }

    fn home(&mut self) -> Vec<Item> {
        let pins = self.pins.get("");
        let mut rows = Vec::new();
        match self.cfg.home_mode.as_str() {
            "commands" => return self.commands("", true),
            "" if self.cfg.home_commands => return self.commands("", true),
            "pinned" => {
                let targets = pins.to_vec();
                for target in targets {
                    if self.hidden.contains(&target) { continue; }
                    if let Some(mut item) = self.item_for_target(&target) {
                        item.pinned = true;
                        rows.push(item);
                    }
                }
            }
            "frequent" | "recent" => {
                let apps = self.apps.read().unwrap();
                let mut ranked = Vec::new();
                for app in apps.iter().filter(|a| !a.is_steam_game()) {
                    let target = app.target();
                    let score = if self.cfg.home_mode == "recent" {
                        self.recent.0.iter().position(|t| t == &target).map_or(0, |i| 32 - i as i64)
                    } else {
                        self.usage.get(&target) as i64
                    };
                    if score > 0 && !self.hidden.contains(&target) && !self.blacklisted(app) {
                        ranked.push((score, app, pins.contains(&target)));
                    }
                }
                ranked.sort_unstable_by_key(|(score, app, _)| (-score, &app.name));
                for (score, app, pinned) in ranked.into_iter().take(32) {
                    let mut item = app_item(app, score);
                    item.pinned = pinned;
                    rows.push(item);
                }
            }
            _ => {}
        }
        rows
    }

    fn reserved(&self, key: &str) -> bool {
        let c = &self.cfg;
        key.is_empty() || key.starts_with('?') || key.chars().any(char::is_whitespace)
            || [&c.kill_keyword, &c.clip_keyword, &c.shell_keyword]
                .iter().any(|k| k.eq_ignore_ascii_case(key))
            || crate::shell::strip(&c.shell_keyword, key).is_some()
            || c.plugins.iter().any(|p| p.keyword.eq_ignore_ascii_case(key))
            || self.natives.iter().any(|n| n.keyword(n.settings(&c.plugin_settings)).eq_ignore_ascii_case(key))
    }

    fn browser_enabled(&self, key: &str, web: bool) -> bool {
        !self.alias_conflict(key)
            && !self.cfg.aliases.keys().any(|k| k.eq_ignore_ascii_case(key))
            && !key.eq_ignore_ascii_case(&self.cfg.everything_keyword)
            && !key.eq_ignore_ascii_case(&self.cfg.windows_settings_keyword)
            && !(web && key.eq_ignore_ascii_case(&self.cfg.bookmarks_keyword))
    }

    fn settings_enabled(&self) -> bool {
        let key = &self.cfg.windows_settings_keyword;
        !key.eq_ignore_ascii_case(&self.cfg.everything_keyword)
            && !self.alias_conflict(key)
            && !self.cfg.aliases.keys().any(|k| k.eq_ignore_ascii_case(key))
    }

    fn files_enabled(&self) -> bool {
        let key=&self.cfg.everything_keyword;
        !self.alias_conflict(key) && !self.cfg.aliases.keys().any(|k|k.eq_ignore_ascii_case(key))
    }

    fn alias_conflict(&self, key: &str) -> bool {
        self.reserved(key) || (self.cfg.system_actions && key.eq_ignore_ascii_case("sys"))
            || self.cfg.aliases.keys().any(|k| k != key && k.eq_ignore_ascii_case(key))
    }

    fn commands(&self, q: &str, directory: bool) -> Vec<Item> {
        let mut items = Vec::new();
        // Built-in and plugin keywords, so they can be found by typing their start or name.
        let mut hints: Vec<(String, String, Option<String>)> =
            vec![(self.cfg.kill_keyword.clone(), "Завершить процесс (Process Killer)".into(), Some("C:\\Windows\\System32\\Taskmgr.exe".into()))];
        hints.push((self.cfg.clip_keyword.clone(), "История буфера обмена".into(), None));
        hints.push((self.cfg.shell_keyword.clone(), "Терминал (PowerShell)".into(), None));
        if directory {
            if self.browser_enabled(&self.cfg.bookmarks_keyword, false) {
                hints.push((self.cfg.bookmarks_keyword.clone(), "Закладки браузеров".into(), None));
            }
            if self.browser_enabled(&self.cfg.web_keyword, true) {
                hints.push((self.cfg.web_keyword.clone(), "Поиск в интернете".into(), None));
            }
            if self.settings_enabled() {
                hints.push((self.cfg.windows_settings_keyword.clone(), "Параметры Windows".into(), None));
            }
            if self.files_enabled() {
                hints.push((self.cfg.everything_keyword.clone(),"Поиск файлов · Everything".into(),None));
            }
        }
        for n in &self.natives {
            hints.push((n.keyword(n.settings(&self.cfg.plugin_settings)), n.info.name.clone(), n.info.icon.clone()));
        }
        for p in &self.cfg.plugins {
            let icon = std::path::Path::new(&p.dir).join(&p.icon);
            hints.push((p.keyword.clone(), p.name.clone(), icon.exists().then(|| icon.to_string_lossy().into())));
        }
        let filter = q.to_lowercase();
        if directory {
            let mut add = |key: &str, title: &str, conflict: bool| {
                if !key.to_lowercase().starts_with(&filter) && !title.to_lowercase().contains(&filter) { return; }
                let (sub, action) = if conflict {
                    ("Префикс занят или недопустим · измените config.json", Action::Nothing)
                } else {
                    ("Enter — подставить команду", Action::Complete(format!("{key} ")))
                };
                items.push(Item::new(format!("{key} · {title}"), sub, None, 900, action));
            };
            for key in self.cfg.aliases.keys() {
                add(key, "Алиас", self.alias_conflict(key));
            }
            if self.cfg.system_actions { add("sys", "Системные действия", self.reserved("sys")); }
        }
        for (kw, name, icon) in hints.into_iter().filter(|(kw, _, _)| !kw.is_empty()) {
            let by_kw = kw.to_lowercase().starts_with(&filter);
            if directory {
                if q.is_empty() || by_kw || name.to_lowercase().contains(&filter) {
                    items.push(Item::new(name, format!("{kw} · Enter — подставить команду"), icon, 900, Action::SetQuery(format!("{kw} "))));
                }
            } else if by_kw || fuzzy::score(&name, q).is_some_and(|s| s >= 450) {
                items.push(Item::new(name, "", icon, if by_kw { 900 } else { 300 }, Action::SetQuery(format!("{kw} "))));
            }
        }
        items
    }

    fn global(&mut self, q: &str) -> Vec<Item> {
        let mut items = Vec::new();
        if self.cfg.calculator_enabled && let Some(s) = calc::result(q) {
            let calc_icon = Some("C:\\Windows\\System32\\calc.exe".to_string());
            items.push(Item::new(format!("= {s}"), "Калькулятор · Enter — скопировать", calc_icon, 2000, Action::Copy(s)));
        }
        for app in self.apps.read().unwrap().iter() {
            // Steam games are found only through the Steam keyword.
            if app.is_steam_game() || self.hidden.contains(&app.target()) || self.blacklisted(app) {
                continue;
            }
            if let Some(sc) = program_score(&app.name, q, &self.cfg.search_precision) {
                items.push(app_item(app, sc as i64 + self.boost(&app.target())));
            }
        }
        items.extend(self.commands(q, false));
        if q.eq_ignore_ascii_case("settings") || (q.len() == "настройки".len() && q.to_lowercase() == "настройки") {
            items.push(Item::new("Настройки LiteLaunch", "Окно, поиск и запуск", None, 850, Action::OpenSettings));
        }
        // The plugin manager: "плагины", "plugins", "расширения".
        let manager = ["Плагины", "Plugins", "Расширения"].iter().filter_map(|w| fuzzy::score(w, q)).max();
        if let Some(sc) = manager.filter(|&s| s >= 450) {
            let exe = std::env::current_exe().ok().map(|p| p.to_string_lossy().into_owned());
            items.push(Item::new("Плагины", "Установить, обновить, удалить, включить и выключить", exe, sc as i64, Action::OpenManager));
        }
        // Updates of LiteLaunch itself: "обновить", "update".
        let update = ["Обновить LiteLaunch", "Обновление", "Update LiteLaunch"].iter().filter_map(|w| fuzzy::score(w, q)).max();
        if let Some(sc) = update.filter(|&s| s >= 450) {
            let exe = std::env::current_exe().ok().map(|p| p.to_string_lossy().into_owned());
            let item = match crate::update::AVAILABLE.lock().unwrap().clone() {
                Some(r) => Item::new(
                    format!("Обновить LiteLaunch до {}", r.version),
                    format!("Сейчас {} · Enter скачает и установит, плагины и настройки сохранятся", crate::update::CURRENT),
                    exe,
                    sc as i64 + 100,
                    Action::UpdateLauncher,
                ),
                None => Item::new("Проверить обновления LiteLaunch", format!("Установлена версия {}", crate::update::CURRENT), exe, sc as i64, Action::CheckUpdates),
            };
            items.push(item);
        }
        items.sort_by(|a, b| b.score.cmp(&a.score));
        items.truncate(50);
        items
    }

    fn kill(&self, q: &str) -> Vec<Item> {
        let mut items: Vec<Item> = procs::list()
            .into_iter()
            .filter_map(|p| {
                let score = if q.is_empty() { 0 } else { fuzzy::score(&p.name, q)? as i64 };
                let count = if p.pids.len() > 1 { format!(" ×{}", p.pids.len()) } else { String::new() };
                let sub = format!("{} · {}", procs::format_mem(p.mem), p.path.as_deref().unwrap_or("нет доступа к пути"));
                Some(Item::new(format!("{}{count}", p.name), sub, p.path.clone(), score, Action::Kill(p.pids)))
            })
            .collect();
        // Stable: among equal scores the memory order from procs::list stays.
        items.sort_by(|a, b| b.score.cmp(&a.score));
        items
    }


}

/// See Engine::apply_plugin_pins; `make` turns a saved row into a result.
fn place_pins(pins: &[PinnedRow], rest: &str, items: &mut Vec<Item>, make: impl Fn(&PinnedRow) -> Option<Item>) {
    if pins.is_empty() {
        return;
    }
    let mut extra = Vec::new();
    for row in pins {
        match items.iter().position(|it| it.pin_key().as_deref() == Some(row.key.as_str())) {
            Some(i) if rest.is_empty() => {
                let mut it = items.remove(i);
                it.pinned = true;
                extra.push(it);
            }
            Some(i) => items[i].pinned = true,
            None if rest.is_empty() || fuzzy::score(&row.title, rest).is_some() => {
                if let Some(mut it) = make(row) {
                    it.pinned = true;
                    extra.push(it);
                }
            }
            None => {}
        }
    }
    let at = if rest.is_empty() { 0 } else { items.len().min(1) };
    items.splice(at..at, extra);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell(cmd: &str, sub: &str) -> Item {
        Item::new(cmd, sub, None, 0, Action::Shell(cmd.into()))
    }

    fn pins(cmds: &[&str]) -> Vec<PinnedRow> {
        cmds.iter().map(|c| shell(c, "").to_pinned().unwrap()).collect()
    }

    fn make(row: &PinnedRow) -> Option<Item> {
        let PinnedAction::Shell(c) = &row.action else { return None };
        Some(shell(c, "saved"))
    }

    fn titles(items: &[Item]) -> Vec<(&str, bool)> {
        items.iter().map(|it| (it.title.as_str(), it.pinned)).collect()
    }

    #[test]
    fn home_modes() {
        let cfg: Config = serde_json::from_str(r#"{"keep_last_query":false}"#).unwrap();
        assert!(!cfg.home_commands && !cfg.ignore_hotkeys_fullscreen && cfg.home_mode.is_empty());
        let mut e = Engine::new(cfg, Arc::default(), vec![]);
        let app = |id: &str| App { id: id.into(), name: id.into(), location: String::new(),
            icon: None, file: None, system: false };
        let (a, b) = (app("Alpha"), app("Beta"));
        e.usage = Usage([(a.target(), 1), (b.target(), 5)].into());
        e.recent.0 = vec![a.target(), b.target()];
        e.pins = Pins([("".into(), vec![a.target()]), ("x".into(), vec![b.target()])].into());
        e.hidden.0.clear();
        *e.apps.write().unwrap() = vec![a, b];
        e.cfg.home_mode = "pinned".into();
        assert_eq!(titles(&e.search(" ").items), [("Alpha", true)]);
        e.cfg.home_mode = "recent".into();
        assert_eq!(titles(&e.search("").items), [("Alpha", true), ("Beta", false)]);
        e.cfg.home_mode = "frequent".into();
        assert_eq!(titles(&e.search("").items), [("Beta", false), ("Alpha", true)]);
        assert_eq!(e.search("x").items[0].title, "Beta");
    }

    #[test]
    fn explicit_commands_win_over_aliases_and_addresses() {
        let mut cfg = Config::default();
        cfg.plugins = vec![crate::config::PluginConfig { keyword: "custom".into(), ..Default::default() }];
        cfg.aliases = [
            ("custom".into(), "https://ignored.org".into()),
            ("поиск".into(), "https://example.org/?q={q}".into()),
            ("app".into(), r"%SystemRoot%\notepad.exe".into()),
        ].into();
        let mut e = Engine::new(cfg, Arc::default(), vec![]);
        e.pins.0.clear();
        assert!(matches!(e.search("custom example.org").slow, Some(Slow::Py(0, _))));
        assert!(e.search("? custom").items.iter().any(|i| matches!(i.action, Action::Nothing)));
        assert!(matches!(&e.search("поиск  a & b").items[0].action,
            Action::Open(s) if s == "https://example.org/?q=a%20%26%20b"));
        assert!(matches!(e.search("app").items[0].action, Action::Open(_)));
        assert!(matches!(e.search("app /c").items[0].action, Action::Nothing));
        assert!(matches!(&e.search("example.org").items[0].action,
            Action::Open(s) if s == "https://example.org"));
        for q in ["unknown example.org", "sys ", "2+2"] {
            assert!(e.search(q).items.iter().all(|i| !matches!(i.action, Action::Open(_) | Action::System(_))));
        }
        e.cfg.system_actions = true;
        assert_eq!(e.search("sys ").items.len(), 3);
        assert!(matches!(e.search("sys перез").items[0].action, Action::System(_)));
    }

    #[test]
    fn calculator_switch() {
        let mut engine = Engine::new(Config::default(), Arc::default(), vec![]);
        for on in [true, false, true] {
            engine.cfg.calculator_enabled = on;
            assert_eq!(engine.search("2+2").items.iter().any(|i| matches!(&i.action, Action::Copy(s) if s=="4")), on);
        }
    }

    #[test]
    fn browser_routing() {
        let mut e = Engine::new(Config::default(), Arc::default(), vec![]);
        assert!(matches!(e.search("BM test").slow, Some(Slow::Bookmarks(_))));
        assert!(e.search("bm ").slow.is_none());
        assert!(matches!(e.search("web ").items[0].action, Action::Nothing));
        assert!(matches!(e.search("web тест").items[0].action, Action::Browser(_, true)));
        assert!(e.search("неизвестный запрос").items.iter().all(|i| !matches!(i.action, Action::Open(_))));
        e.cfg.aliases.insert("web".into(),"https://example.org/{q}".into());
        assert_eq!(e.search("web тест").items.len(), 1);
        e.cfg.bookmarks_keyword.clear();
        assert!(e.search("bm test").slow.is_none());
    }

    #[test]
    fn windows_settings_routing() {
        let mut engine = Engine::new(Config::default(), Arc::default(), vec![]);
        assert!(engine.search("win").items.iter().all(|i| !matches!(&i.action, Action::Open(p) if p.starts_with("ms-settings:"))));
        assert_eq!(engine.search("win ").items.len(), crate::windows_settings::items("").len());
        assert!(matches!(&engine.search("WIN звук").items[0].action, Action::Open(p) if p=="ms-settings:sound"));
        assert!(matches!(&engine.search("? параметры windows").items[0].action, Action::SetQuery(p) if p=="win "));
        engine.cfg.aliases.insert("win".into(), "https://example.org/?q={q}".into());
        assert!(!engine.settings_enabled());
        engine.cfg.windows_settings_keyword="f".into();
        assert!(!engine.settings_enabled());
        engine.cfg.windows_settings_keyword.clear();
        assert!(!engine.settings_enabled());
    }

    #[test]
    fn everything_routing() {
        let mut engine=Engine::new(Config::default(),Arc::default(),vec![]);
        assert!(engine.search("f").slow.is_none());
        assert!(engine.search("f ").slow.is_none());
        assert!(matches!(engine.search("F  мой отчёт ").slow,Some(Slow::Everything(q)) if q=="мой отчёт"));
        assert!(matches!(&engine.search("? everything").items[0].action,Action::SetQuery(q) if q=="f "));
        engine.cfg.plugins.push(crate::config::PluginConfig{keyword:"f".into(),..Default::default()});
        assert!(matches!(engine.search("f x").slow,Some(Slow::Py(_, _))));
        assert!(engine.search("? everything").items.is_empty());
        engine.cfg.plugins.clear();
        engine.cfg.aliases.insert("f".into(),"https://example.org/?q={q}".into());
        assert!(matches!(engine.search("f x").items[0].action,Action::Open(_)));
        engine.cfg.everything_keyword="files".into();
        assert!(matches!(engine.search("files abc").slow,Some(Slow::Everything(_))));
        engine.cfg.everything_keyword.clear();
        assert!(engine.search("files abc").slow.is_none());
    }

    #[test]
    fn command_directory() {
        let mut cfg = Config::default();
        cfg.kill_keyword.clear();
        let mut engine = Engine::new(cfg, Arc::default(), vec![]);
        assert!(engine.search("").items.is_empty());
        assert!(engine.search("? kill").items.is_empty());
        engine.cfg.home_commands = true;
        assert_eq!(engine.search("").items.len(), engine.search("?").items.len());
        engine.cfg.bookmarks_keyword.clear();
        engine.cfg.web_keyword.clear();
        engine.cfg.windows_settings_keyword.clear();
        engine.cfg.everything_keyword.clear();
        engine.cfg.shell_keyword.clear();
        engine.cfg.clip_keyword.clear();
        engine.cfg.plugins = vec![crate::config::PluginConfig::default()];
        assert!(engine.search("?").items.is_empty());
        assert!(engine.search(" ?").slow.is_none());
        engine.cfg.plugins[0].keyword = "py".into();
        engine.cfg.plugins[0].name = "Проверка".into();
        assert!(matches!(&engine.search("? пров").items[0].action, Action::SetQuery(q) if q == "py "));
    }

    #[test]
    fn empty_query_puts_pins_first_in_order() {
        let mut items = vec![shell("ls", "Из истории"), shell("git pull", "Из истории")];
        place_pins(&pins(&["git pull", "winget upgrade"]), "", &mut items, make);
        assert_eq!(titles(&items), [("git pull", true), ("winget upgrade", true), ("ls", false)]);
        // The live row is used, not the saved copy.
        assert_eq!(items[0].sub, "Из истории");
        assert_eq!(items[1].sub, "saved");
    }

    #[test]
    fn typing_keeps_the_typed_row_first() {
        let mut items = vec![shell("git", ""), shell("git pull", "Из истории")];
        place_pins(&pins(&["git pull", "git status", "winget upgrade"]), "git", &mut items, make);
        assert_eq!(titles(&items), [("git", false), ("git status", true), ("git pull", true)]);
    }

    #[test]
    fn pinned_row_round_trips_through_json() {
        let mut it = Item::new("ALT 2", "general (ALT2).bat", None, 0, Action::Native { plugin: 0, op: serde_json::json!({"run": "x"}), hide_first: true });
        it.glyph = Some('\u{E756}');
        let row = it.to_pinned().unwrap();
        let back: PinnedRow = serde_json::from_str(&serde_json::to_string(&row).unwrap()).unwrap();
        assert_eq!(back, row);
        assert_eq!(row.key, it.pin_key().unwrap());
    }
}

/// A blacklist/whitelist entry: "@windows", an app name, an exe name, or a folder path.
fn matches_app(app: &App, pattern: &str) -> bool {
    if pattern.eq_ignore_ascii_case("@windows") {
        return app.system;
    }
    let p = pattern.to_lowercase();
    let location = app.location.to_lowercase();
    app.name.to_lowercase() == p
        || location.rsplit('\\').next() == Some(p.as_str())
        || (p.contains('\\') && location.starts_with(p.trim_end_matches('\\')))
}

fn program_score(name: &str, query: &str, precision: &str) -> Option<i32> {
    let score = fuzzy::score(name, query)?;
    match precision {
        "contains" if !name.to_lowercase().contains(&query.to_lowercase()) => None,
        "prefix" if !name.to_lowercase().starts_with(&query.to_lowercase()) => None,
        _ => Some(score),
    }
}

#[test]
fn program_precision() {
    assert!(program_score("Visual Studio", "vs", "fuzzy").is_some());
    assert!(program_score("Visual Studio", "vs", "contains").is_none());
    assert!(program_score("Visual Studio", "studio", "contains").is_some());
    assert!(program_score("Visual Studio", "studio", "prefix").is_none());
    assert!(program_score("Блокнот", "бло", "prefix").is_some());
}

fn app_item(app: &App, score: i64) -> Item {
    let target = app.target();
    let icon = app.icon.clone().unwrap_or_else(|| target.clone());
    Item::new(app.name.clone(), "", Some(icon), score, Action::Launch(target)).with_file(app.file.clone())
}
