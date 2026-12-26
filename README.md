<img src="assets/icon-256.png" width="96" align="right" alt="">

# LiteLaunch 0.2.0

[Изменения версии](CHANGELOG.md) · [План разработки](ROADMAP.md) · [Скачать](https://github.com/LiteLaunch/litelaunch/releases/tag/v0.2.0)

Native keystroke launcher for Windows, a lightweight replacement for Flow Launcher.
Rust + Win32 + GDI. Настройки работают в отдельном процессе. Дополнительные DLL подключаются через менеджер плагинов.

| Query | What it does |
|---|---|
| `tel` | Programs from the Start menu (Win32 and Store), ranked by match and launch count. Ctrl+Shift+Enter — run as admin |
| `2+2*2`, `sqrt(16)^2` | Calculator, Enter copies the result |
| `kill chrome` | Process Killer: processes grouped by exe, sorted by memory; Enter kills all instances |
| `st dead` | Installed games (optional Steam plugin) |
| `yad <url>` | Yandex Music downloader (plugin): the query is native, Python (`ymd`) runs only for the download. Empty query offers a link from the clipboard; `yad y0_…` saves the token, `yad reset token` clears it |
| `vd <url>` | Video downloader (yt-dlp, plugin): the link is checked natively, Python runs only to read the formats and to download. Empty query offers a link from the clipboard |
| `z <name>` | zapret (Flowseal) config picker (plugin): Enter restarts winws.exe with the chosen `general*.bat` (UAC), Right arrow adds it to favorites. Keeps its own zapret in `%APPDATA%\LiteLaunch\zapret` (or a folder you pick), installs and updates it from GitHub keeping your settings; rows for `service.bat` and the folder |
| `<keyword> …` | Python plugins in Flow Launcher's JSON-RPC v1 format (`plugins` in the config), run only while a query is in flight |

Keys: ↑/↓, PgUp/PgDn, Enter, Tab (complete), Esc, Ctrl+Backspace.

Pins: Ctrl+P pins the selected result, Ctrl+↑/↓ moves it among the pins, Ctrl+P again unpins.
In the main search an app or game is pinned to the exact query. Under a plugin's keyword
(`>`, `cb`, `z`, `vd`, `yad`) the row is pinned inside that plugin: it is shown first whenever
the keyword is typed with nothing after it, and while typing, if its title matches. The same is
in the actions menu (→). Stored in `%APPDATA%\LiteLaunch\plugin_pins.json`.

## Установка

1. Скачайте `LiteLaunch-<версия>-x64-setup.exe` со страницы [Releases](https://github.com/LiteLaunch/litelaunch/releases/latest)
   и запустите. Права администратора не нужны, нужна Windows 10 или 11 (64-бит).
2. Установщик не подписан. Сверьте результат `Get-FileHash .\LiteLaunch-0.2.0-x64-setup.exe` со значением из `SHA256SUMS.txt` на странице выпуска.
3. В установщике выберите плагины и автозапуск. Для поиска игр установите Steam в разделе «Плагины» после запуска.

Дальше LiteLaunch живёт в трее. **Alt+Space** открывает поиск: пишите название программы, выражение
(`2+2*2`) или ключевое слово плагина (`vd`, `yad`, `z`, `st`, `kill`, `cb`, `>`).

- **Плагины** — `плагины` в поиске или трей → «Плагины…»: установить, обновить, удалить, включить или
  выключить встроенные функции, с описанием каждого.
- **Настройки** — введите `настройки` в поиске или выберите «Настройки…» в трее. Для редактирования префиксов оставлен пункт «Открыть config.json».
- **Обновления** LiteLaunch проверяет сам раз в день и сообщает уведомлением; `обновить` в поиске ставит
  новую версию, плагины и настройки сохраняются.
- **Python** нужен плагинам `vd` и `yad`. Если его нет, плагин предложит поставить свой (~25 МБ с
  python.org, только для LiteLaunch, систему не трогает).
- **Удаление** — «Параметры → Приложения → LiteLaunch»; установщик спросит, удалить ли настройки и данные.

## Command directory and input

- Type `?` to list active command prefixes. Filter with `? steam` or `?cb`. Enter inserts the prefix.
- Set `"home_mode": "commands"` for commands, `"pinned"` for global pins, `"frequent"` for frequently launched apps or `"recent"` for recent apps. An empty or missing mode respects `home_commands` (default false). Use `"off"` to force a blank page. Set `keep_last_query` to false to start with empty input every time.
- Ctrl+Shift+P toggles a global pin for an app or Steam game. Ctrl+P on empty input toggles the same pin. In pinned mode Ctrl+Up/Down reorders it. Query pins keep their own lists in pins.json. The empty key holds global pins.
- Frequent uses existing usage.json counters. Only recent mode records recent apps (up to 32 distinct targets in recent.json). Neither list shows clipboard entries or terminal commands.
- Set `"ignore_hotkeys_fullscreen": true` to skip hotkey activation when the foreground window exactly covers its monitor. Explicit --show still works. Both options default to false.
- Calculator supports 0xFF, 0b1010, min(1,2,3) and max(1.5,2). Inside min/max use a decimal point. Outside lists a decimal comma also works. `hex(255)` copies as `0xFF` on Enter (integers with absolute value below 2^53). `round(1,234;2)` returns `1.23`. Precision accepts 0–10 decimal places.

## Закладки и веб-поиск

- `bm rust` ищет по названию и адресу закладки. Можно ввести несколько слов в любом порядке. Поддерживаются файлы Bookmarks профиля Default в Edge, Chrome, Brave и Яндекс Браузере. Обрабатываются только HTTP(S)-ссылки. Лимит составляет 4 МиБ на файл и 32 уникальных результата на запрос. Файлы читаются в рабочем потоке после паузы в наборе. Копия закладок на диске не создаётся.
- `web погода` передаёт запрос поисковику браузера по Enter. По умолчанию используется обработчик HTTPS в Windows. В «Плагины → Поиск в интернете» выберите браузер или задайте путь к его EXE. Этот выбор действует только для команды веб-поиска.
- Поле поисковика принимает «Поиск браузера», Яндекс, Google, DuckDuckGo или собственный URL, например `https://example.org/search?q={q}`. Текст запроса кодируется для URL. Для своего адреса выберите «Свой URL…», для пути к EXE — «Свой путь…». Чтобы вернуть автоматический выбор, выберите «Поиск браузера» и «Браузер по умолчанию». Нажмите «Сохранить» под полями. В config.json это `web_template` и `web_browser`.
- Штатный поиск использует аргумент `? запрос` в Windows ([Chromium](https://github.com/chromium/chromium/blob/main/chrome/browser/ui/startup/startup_tab_provider.cc), [Firefox](https://github.com/mozilla-firefox/firefox/blob/main/browser/components/BrowserContentHandler.sys.mjs)). Для несовместимых браузеров задайте явный шаблон.

Оба модуля можно отключить отдельно в разделе «Плагины». В config.json ключи `bookmarks_keyword` и `web_keyword` задают префиксы, пустая строка отключает соответствующий модуль. Если префикс занят существующей командой, выберите другой.

## Параметры Windows

Введите `win ` с пробелом для списка разделов или уточните запрос, например `win яркость`, `win звук`, `win раскладка`. Enter открывает выбранную страницу через [системную ссылку Windows](https://learn.microsoft.com/windows/apps/develop/launch/launch-settings). Доступность страниц зависит от версии Windows и оборудования.

Поиск работает локально по встроенному списку. Отключить его можно в разделе «Плагины» или задав `"windows_settings_keyword": ""` в config.json. По умолчанию используется `win`. При конфликте с пользовательской командой, плагином или поиском файлов выберите другой префикс.

## Поиск файлов через Everything

Запустите [Everything](https://www.voidtools.com/downloads/) в стандартном экземпляре и введите `f отчёт.pdf`. После короткой паузы LiteLaunch запрашивает до 32 совпадений через [локальный интерфейс Everything](https://www.voidtools.com/support/everything/sdk/ipc/). Enter открывает файл или папку, стрелка вправо показывает действия.

- `f ` без текста показывает подсказку. Если Everything не запущен, ссылка на загрузку откроется только после нажатия Enter.
- Отключить поиск можно в разделе «Плагины» или через `"everything_keyword": ""` в config.json. Чтобы сменить префикс, задайте, например, `"everything_keyword": "files"`.
- Если префикс уже занят плагином или пользовательской командой, приоритет сохраняется за ними. LiteLaunch не запускает Everything и не создаёт собственный индекс.

## Предпросмотр по F1

Выберите результат и нажмите F1. Под списком появится панель, а в списке останется до трёх видимых строк. Панель следует за выбором. Повторное нажатие F1 или закрытие лаунчера выключает режим.

Текст загружается в отдельном потоке после паузы 100 мс. Поддерживаются UTF-8 и UTF-16 с BOM. Для локальных текстовых файлов размером до 1 МиБ читается начало до 8 КиБ с одним дополнительным байтом для определения обрезки. Панель показывает столько строк, сколько помещается. Для других форматов выводятся сведения о файле, для команд — описание. Сетевые пути, точки повторного анализа и файлы с признаками отложенной загрузки пропускаются.

## Dialog Jump

В «Настройки → Горячие клавиши» добавьте в поле «Сочетания для запросов» строку `Alt+G = @dialog-jump` и сохраните. Можно выбрать другое свободное сочетание. Оно регистрируется глобально, поэтому по умолчанию привязки нет.

Откройте нужную папку, затем нажмите сочетание в стандартном системном диалоге «Открыть» или «Сохранить как». LiteLaunch выбирает ближайшее видимое, несвёрнутое окно файлового менеджера в порядке наложения и передаёт путь в адресную строку. Имя файла сохраняется. Подтверждение открытия или сохранения остаётся за пользователем.

Для Проводника используется активное представление оболочки. Для Arke читается сохранённый сеанс из `%APPDATA%\Arke\session.json`. Если заголовок окна не совпадает с активной папкой в сеансе или в сеансе есть разные пути с одинаковым именем, переход отменяется. При задержке обновления сеанса возможен устаревший путь. Нестандартные диалоги приложений не поддерживаются.

## Горячие клавиши

Основное сочетание показывает и скрывает окно. В разделе «Горячие клавиши» можно изменить его и назначить до 128 сочетаний для запросов. Пример для поля «Сочетания для запросов» (по одной строке на привязку):

```text
Ctrl+Alt+H = ?
Ctrl+Alt+S = st portal
Ctrl+Alt+J = ? игры
```

При нажатии LiteLaunch показывает соответствующий запрос и помещает курсор в конец. Для команды с пустым аргументом оставьте пробел после префикса, например `cb `. Действие из выдачи выбирается отдельно. Если включено игнорирование горячих клавиш в полноэкранном режиме, оно действует и для этих сочетаний.

Используйте латинские A–Z, цифры, Space, Tab, Enter или клавишу обратной кавычки вместе с Ctrl, Alt, Shift или Win. F1–F24 можно указывать без модификаторов. Некоторые сочетания зарезервированы Windows. Если проверка перед сохранением выявит конфликт, файл останется без изменений. Для удаления привязки удалите её строку.

В config.json это поле называется `query_hotkeys`. По умолчанию список пуст.

```json
{
  "hotkey": "Alt+Space",
  "query_hotkeys": {
    "Ctrl+Alt+H": "?",
    "Ctrl+Alt+C": "cb "
  }
}
```

## Адреса и пользовательские команды

Введите `example.org`, `http://localhost:8080`, IP-адрес, `C:\Мои документы`, `%USERPROFILE%\Downloads` или `\\server\share`. Enter открывает цель в Windows. Для адресов без схемы используется HTTPS. Для локальных HTTP-сервисов укажите `http://` явно. Проверка доступности при наборе не выполняется.

Пример полей для добавления в существующий config.json:

```json
{
  "aliases": {
    "док": "%USERPROFILE%\\Documents",
    "блокнот": "%SystemRoot%\\System32\\notepad.exe",
    "поиск": "https://www.google.com/search?q={q}"
  },
  "system_actions": false
}
```

- Введите `док` или `блокнот` и нажмите Enter. Алиасы файлов и папок не принимают аргументы.
- Введите `поиск чай & кофе`. Подстановка `{q}` кодирует текст в UTF-8 для URL и допускается только после имени сервера в HTTP(S)-адресе. Запрос передаётся браузеру по Enter.
- Справочник `?` показывает алиасы и конфликты префиксов. Встроенные команды и плагины сохраняют приоритет. После редактирования файла перезапустите LiteLaunch.
- При `"system_actions": true` команда `sys ` предлагает выход из учётной записи, перезагрузку и выключение. Для каждого действия требуется подтверждение, по умолчанию выбрано «Нет».
- Если config.json не читается или типы полей неверны, LiteLaunch предупреждает об ошибке и отключает сохранение настроек до перезапуска. Неизвестные поля верхнего уровня сохраняются.

## О программе

Раздел открывается командой `litelaunch --settings about`. Здесь можно узнать версию и архитектуру сборки, перейти на GitHub или страницу релизов, открыть папку данных. «Проверить обновления» запрашивает информацию о последнем релизе по нажатию. Установщик не запускается. Настройки фоновой проверки остаются прежними.

При открытии раздела и по кнопке «Обновить размеры» LiteLaunch подсчитывает размер файлов, доступных для очистки. Иконки каталога в `cache\icons` с именами вида `yad-1.0.0.png` и файлы `.log` в `logs` очищаются отдельно, после подтверждения. Подпапки и ссылки пропускаются. Содержимое буфера обмена, история команд, закрепления и настройки плагинов не затрагиваются. Кэшированные иконки могут появиться снова при загрузке каталога.

## Config

Файл `%APPDATA%\LiteLaunch\config.json` создаётся при первом запуске. Настройки и плагины открываются в одном окне Win32. Центр работает в отдельном процессе только пока окно открыто.

| Команда | Раздел |
|---|---|
| `litelaunch --settings` | Основные |
| `litelaunch --settings appearance` | Внешний вид и предпросмотр |
| `litelaunch --settings search` | Поиск |
| `litelaunch --settings hotkeys` | Горячие клавиши |
| `litelaunch --settings about` | О программе |
| `litelaunch --plugins` или `litelaunch --settings plugins` | Плагины |

Стрелка рядом с LiteLaunch сворачивает меню до иконок. Кнопка ☰ возвращает подписи. Для перехода используйте боковую панель, Ctrl+Tab или Ctrl+Shift+Tab. Повторный вызов открывает нужный раздел в действующем окне. Тема меняется для предпросмотра сразу. На вкладке «Внешний вид» при достаточной высоте окна виден уменьшенный пример поиска.

Правки формы сохраняются между разделами до нажатия «Сохранить». Изменения плагинов применяются сразу и остаются в силе при отмене правок формы. Каталог запрашивается при первом переходе в «Плагины». Во время установки, удаления или переключения плагина дождитесь завершения операции перед выходом.

После сохранения формы запущенный лаунчер перезапускается. Для ручных правок JSON используйте «Перезапустить» в трее.

| Поле | Допустимые значения в диалоге |
|---|---|
| `theme` | `auto`, `windows`, `light`, `dark`, `amoled` |
| `width`, `max_results` | Ширина 320–2000 DIP, от 1 до 30 строк |
| `monitor` | `cursor` под указателем, `primary` основной, `active` у активного окна |
| `position` | `quarter` в верхней четверти, `center` по центру при открытии, `top` сверху |
| `search_precision` | `fuzzy` нечёткий, `contains` по подстроке, `prefix` с начала названия программы |

В диалоге также доступны автозапуск, главная страница, сохранение запроса, английская раскладка и поведение в полноэкранном режиме. Автозапуск использует тот же параметр Windows, что и меню трея.

Перед сохранением диалог создаёт `config.before-settings.json` рядом с действующим файлом. Изменения других полей сохраняются. Если одно поле изменили дважды или файл изменился в момент сохранения, откройте окно заново. Для ручного восстановления закройте LiteLaunch и скопируйте резервную копию поверх `config.json`.

`python`: pythonw.exe for the plugins; if it doesn't exist, LiteLaunch's private Python in `%APPDATA%\LiteLaunch\python`
(the official embeddable build plus pip, installed from a plugin row by `src/python-setup.ps1`), else one on PATH.
`check_updates`: ask GitHub for a new release once a day (`src/update.rs`); an update downloads the setup exe, checks
GitHub's SHA-256 and runs it with `/SILENT /restart=1`.

`litelaunch --show [query]` opens the running instance, `litelaunch --exit` closes it.

## Устанавливаемый плагин Steam

В «Плагины → Доступные» выберите Steam и нажмите «Установить». Введите `st ` или `st portal`. Сканирование библиотек выполняется в рабочем потоке, результаты кэшируются на минуту. При первой установке плагин наследует прежний `steam_keyword`. Затем используется `plugin_settings.steam.keyword`. Старые закрепления сохраняют адрес запуска. Если ярлык отсутствует, вместо названия может отображаться идентификатор игры.

Для локальной поставки рядом с litelaunch.exe оставьте папку optional с steam.dll, steam.png и steam.json. Сборка пакета требует Python 3.11+ только на машине разработчика.

```text
cargo build --release --locked --manifest-path plugins/steam/Cargo.toml --target-dir target/plugins
python scripts/package-steam.py target/release
```

## Отключение плагинов

В разделе «Плагины» выберите калькулятор или установленный DLL-плагин и нажмите «Выключить». Менеджер перезапустит лаунчер. Настройки, ключевые слова и закрепления сохраняются. Для возврата нажмите «Включить».

В config.json поле `calculator_enabled` по умолчанию равно `true`, а `disabled_plugins` содержит список отключённых идентификаторов, например `["yad", "vd"]`. При запуске лаунчер пропускает эти DLL. Для отображения карточек отдельный процесс менеджера читает сведения обо всех установленных DLL без вызова инициализации плагинов.

## Plugins

`yad`, `vd` and `z` are DLLs in `%APPDATA%\LiteLaunch\plugins\<id>\<id>.dll`, loaded at startup
(installing or removing one takes a restart). The installer offers them as components. Each keeps its settings in
`plugin_settings.<id>` of the config and its data in `%APPDATA%\LiteLaunch\<id>`.

A plugin is a `cdylib` crate built against the SDK in `sdk/` (crate `litelaunch-plugin`): implement the
`Plugin` trait and call `export_plugin!`. The DLL exports three C functions (`ll_abi`, `ll_call`,
`ll_free`) and everything else goes through them as JSON, so no Rust type crosses the boundary and a
panic in a plugin comes back as an error instead of taking the launcher down. Tray notifications from a
plugin's helper process use `<id>.ico` from its data folder.

```
powershell -File scripts\build-plugins.ps1            # → target\plugins\out\<id>\<id>.dll
powershell -File scripts\build-plugins.ps1 -Install   # also into %APPDATA%, restarting the launcher
```

### Plugin manager

Tray → «Плагины…», the `плагины` query and `litelaunch --plugins` open the Plugins page in the shared settings window. It lists installed plugins, the ones in the catalog and the built-in features, with
descriptions, and installs, updates and removes plugins or turns built-ins on and off. Each change stops the
launcher, applies, and starts it again. Downloads go through `curl.exe` and are checked against the catalog's
SHA-256; removing a plugin keeps its data and settings. The manager never loads plugin DLLs itself
(`litelaunch --plugin-info` reports what is installed), so it never locks them.

The catalog is `plugins.json` in this repository (`plugin_catalog` in the config overrides it with a URL or a
local file). Each plugin repo has a `plugin.json` with its name and description; the scripts add version, size and
hash:

```
powershell -File scripts\make-catalog.ps1 -Local     # target\plugins\out\plugins.json with local paths, for testing
powershell -File scripts\release-plugins.ps1          # GitHub release per new plugin version (gh), then plugins.json
```

## yad

Scripts live in `plugins/yad/` (its own repo) and are embedded in the DLL; on start they are unpacked to
`%APPDATA%\LiteLaunch\yad` (token in `token.json`, DPAPI-encrypted; deps in `lib`).
If `lib` is missing, `yad` offers to build it with pip. Check: `python yad.py doctor`.

`plugins/yad/ymd_fast.py` runs ymd's CLI in-process with three replacements: one keep-alive HTTP session,
a pool of `parallel_downloads` tracks (default 3), and a track download that fetches the cover once
per album and streams the file to disk with on-the-fly decryption. 11-track album: 53 s → 19 s,
byte-identical files, peak RAM ~110 MB (was ~97 MB + a second Python process).

## vd

Replaces Flow's AnyVideo Downloader. `plugins/vd/vd.py` is embedded in the DLL and unpacked to `%APPDATA%\LiteLaunch\vd`.
- No Python until the text is a link; results are cached per link for an hour.
- The query saves yt-dlp's unprocessed info to `%TEMP%\LiteLaunch-vd`; the download reuses it
  instead of extracting again (processed info gives 403 on YouTube https formats).
- YouTube is asked with the `visionos` client alone (~2 s instead of ~4.5 s for the default set,
  whose `tv` client solves the player JS in node); default clients if that returns nothing.
- yt-dlp updates itself weekly in the background (`pip --target lib.new`, then folders are swapped).
- `vd.prewarm` (off by default): start Python when `vd ` is typed so a pasted link skips the
  ~0.7 s import; costs ~50 MB for up to 30 s.

## Layout

```
src/            the launcher
sdk/            litelaunch-plugin: the plugin SDK (DLL interface, result types, shared helpers)
plugins/steam/  optional Steam DLL shipped with the launcher
plugins/yad/    submodule: litelaunch-yad (yad.dll + its Python worker)
plugins/vd/     submodule: litelaunch-vd  (vd.dll + its Python worker)
plugins/zapret/ submodule: litelaunch-zapret (zapret.dll + update.ps1 and icons)
scripts/        build-plugins.ps1, make-catalog.ps1, release-plugins.ps1
plugins.json    the plugin catalog the manager reads
assets/         the app icon (icon.ico), the tray icon (tray.ico) and their SVG sources
```

The three external plugins live in their own repositories in the [LiteLaunch](https://github.com/LiteLaunch) organization
and are pulled in as git submodules:
[litelaunch-yad](https://github.com/LiteLaunch/litelaunch-yad),
[litelaunch-vd](https://github.com/LiteLaunch/litelaunch-vd),
[litelaunch-zapret](https://github.com/LiteLaunch/litelaunch-zapret).

```
git clone --recursive https://github.com/LiteLaunch/litelaunch.git
git submodule update --remote      # take the plugins' latest commits
```

## Build

```
cargo build --release                       # the launcher
powershell -File scripts\build-plugins.ps1  # the plugins
```

## Installer

```
powershell -File installer\build.ps1     # → target\installer\LiteLaunch-<version>-x64-setup.exe
```

Packaging requires Python 3.11+ for the offline Steam package. The launcher itself does not need Python.
Needs Inno Setup 6 (`winget install JRSoftware.InnoSetup`). The installer is x64-only and per-user
(no admin): `%LOCALAPPDATA%\Programs\LiteLaunch`, plugins as components (vd ticked by default), Start menu shortcut, optional autostart and desktop
icon. It closes a running instance with `--exit` before updating; the uninstaller removes autostart
and asks whether to delete `%APPDATA%\LiteLaunch`.

## Credits

LiteLaunch grew out of [Flow Launcher](https://github.com/Flow-Launcher/Flow.Launcher) and speaks its
JSON-RPC v1 plugin protocol. The built-in features keep the keywords of the Flow plugins they take over
from; their code is written from scratch:

- `st`: [Steam Search](https://github.com/Garulf/Steam-Search) by Garulf.
- `vd`: [AnyVideo Downloader](https://github.com/z1nc0r3/AnyVideo-Downloader-Flow-Plugin) by z1nc0r3.

Downloads go through [yt-dlp](https://github.com/yt-dlp/yt-dlp) (`vd`) and
[yandex-music-downloader](https://github.com/llistochek/yandex-music-downloader) (`yad`); `z` drives
Flowseal's [zapret-discord-youtube](https://github.com/Flowseal/zapret-discord-youtube).
