//! Fixed targets from https://learn.microsoft.com/windows/apps/develop/launch/launch-settings
use crate::search::{Action, Item};

const PAGES: &[(&str, &str, &str)] = &[
    (
        "Дисплей",
        "display",
        "экран яркость масштаб разрешение монитор",
    ),
    (
        "Звук",
        "sound",
        "громкость динамики наушники микрофон аудио",
    ),
    ("Уведомления", "notifications", "оповещения баннеры"),
    (
        "Питание и спящий режим",
        "powersleep",
        "сон батарея энергия",
    ),
    (
        "Память устройства",
        "storagesense",
        "диск место очистка хранилище",
    ),
    ("Буфер обмена", "clipboard", "история копирование"),
    ("О системе", "about", "характеристики версия компьютера"),
    ("Bluetooth и устройства", "bluetooth", "блютуз блютус"),
    ("Принтеры и сканеры", "printers", "печать"),
    ("Мышь", "mousetouchpad", "курсор указатель"),
    ("Сеть и Интернет", "network", "подключение"),
    ("Wi-Fi", "network-wifi", "вайфай беспроводная сеть"),
    ("VPN", "network-vpn", "впн сеть"),
    ("Прокси-сервер", "network-proxy", "сеть прокси"),
    (
        "Фон рабочего стола",
        "personalization-background",
        "обои картинка",
    ),
    ("Цвета", "colors", "акцент темная светлая тема"),
    ("Темы", "themes", "оформление персонализация"),
    ("Панель задач", "taskbar", "значки"),
    (
        "Установленные приложения",
        "appsfeatures",
        "программы удаление",
    ),
    (
        "Приложения по умолчанию",
        "defaultapps",
        "ассоциации расширения",
    ),
    ("Автозагрузка", "startupapps", "запуск программ"),
    ("Варианты входа", "signinoptions", "пароль пин pin hello"),
    ("Дата и время", "dateandtime", "часы часовой пояс"),
    ("Язык и регион", "regionlanguage", "раскладка клавиатура"),
    ("Камера", "privacy-webcam", "разрешения доступ вебкамера"),
    ("Микрофон", "privacy-microphone", "разрешения доступ"),
    (
        "Центр обновления Windows",
        "windowsupdate",
        "обновления update",
    ),
    ("Активация", "activation", "ключ лицензия"),
];

pub fn items(q: &str) -> Vec<Item> {
    let query = q.to_lowercase().replace('ё', "е");
    let mut rows = Vec::new();
    for &(title, page, tags) in PAGES {
        let label = title.to_lowercase();
        if !query
            .split_whitespace()
            .all(|word| label.contains(word) || page.contains(word) || tags.contains(word))
        {
            continue;
        }
        let mut row = Item::new(
            title,
            "Параметры Windows · Enter — открыть",
            None,
            0,
            Action::Open(format!("ms-settings:{page}")),
        );
        row.glyph = Some('\u{E713}');
        rows.push((!label.starts_with(&query), row));
    }
    rows.sort_by_key(|r| r.0);
    if rows.is_empty() {
        return vec![Item::new(
            "Раздел не найден",
            "Попробуйте «звук», «экран» или «сеть»",
            None,
            0,
            Action::Nothing,
        )];
    }
    rows.into_iter().map(|(_, row)| row).collect()
}

#[test]
fn local_catalog() {
    assert_eq!(items("").len(), PAGES.len());
    for (q, page) in [
        ("ЯРКОСТЬ экр", "display"),
        ("тёмная", "colors"),
        ("микрофон", "privacy-microphone"),
        ("WiFi", "network-wifi"),
    ] {
        assert!(
            matches!(&items(q)[0].action,Action::Open(uri) if uri==&format!("ms-settings:{page}"))
        );
    }
    assert!(matches!(
        items("https://example.org").first().unwrap().action,
        Action::Nothing
    ));
}
