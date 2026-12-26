mod games;
use litelaunch_plugin::{Action, After, Host, Info, Item, Plugin, Reply, export_plugin, fuzzy};
use serde_json::{Value, json};
use std::{sync::Mutex, time::Instant};

#[derive(Default)]
struct Steam(Mutex<Option<(Instant, Vec<games::Game>)>>);

fn results(games: &[games::Game], q: &str) -> Vec<Item> {
    let mut rows: Vec<_> = games
        .iter()
        .filter_map(|g| {
            let id = g.appid.parse::<u64>().ok()?;
            let score = if q.is_empty() {
                0
            } else {
                fuzzy::score(&g.name, q)? as i64
            };
            let mut row = Item::new(
                &g.name,
                "Steam",
                g.icon.clone(),
                score,
                Action::Launch(format!("steam://rungameid/{id}")),
            );
            row.file = g.exe.clone();
            Some(row)
        })
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.score));
    if rows.is_empty() {
        rows.push(Item::new(
            "Игры не найдены",
            "Проверьте установку Steam и запрос",
            None,
            0,
            Action::Nothing,
        ));
    }
    rows
}
#[derive(serde::Serialize, serde::Deserialize)]
struct Settings {
    keyword: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            keyword: "st".into(),
        }
    }
}

impl Plugin for Steam {
    type Settings = Settings;
    type Op = ();
    fn info(&self, host: &Host) -> Info {
        Info {
            name: "Steam".into(),
            description: "Поиск установленных игр Steam".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            defaults: json!({"keyword":"st"}),
            icon: Some(host.data_dir.join("icon.png").to_string_lossy().into_owned()),
        }
    }
    fn init(&self, host: &Host) {
        litelaunch_plugin::util::unpack(&host.data_dir, &[("icon.png", include_bytes!("icon.png"))]);
    }

    fn query(&self, _: &Host, _: &Settings, q: &str) -> Reply {
        Reply {
            items: vec![],
            slow: Some(json!(q)),
            slow_note: Some("Поиск игр Steam…".into()),
        }
    }
    fn query_slow(&self, _: &Host, _: &Settings, data: Value) -> Result<Vec<Item>, String> {
        let mut cache = self.0.lock().unwrap();
        if cache
            .as_ref()
            .is_none_or(|(t, _)| t.elapsed().as_secs() > 60)
        {
            *cache = Some((Instant::now(), games::games()));
        }
        Ok(results(
            &cache.as_ref().unwrap().1,
            data.as_str().unwrap_or_default(),
        ))
    }
    fn run(&self, _: &Host, _: &mut Settings, _: ()) -> After {
        After::Nothing
    }
}
export_plugin!(Steam);

#[test]
fn game_links() {
    let game = |id: &str| games::Game {
        name: "Portal".into(),
        appid: id.into(),
        icon: None,
        exe: None,
    };
    let rows = results(&[game("400"), game("bad")], "port");
    assert_eq!(rows.len(), 1);
    assert!(matches!(&rows[0].action,Action::Launch(s) if s=="steam://rungameid/400"));
}
