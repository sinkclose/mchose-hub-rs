//! Runtime UI language (Russian or English).
//!
//! The source strings are Russian and double as translation keys: text is run
//! through [`tr`] where it is drawn, so Russian passes straight through and
//! English is looked up. Exact matches win; strings assembled at runtime
//! ("Слой 2", error chains from the worker) fall back to replacing the known
//! fragments inside them. A test checks that every Cyrillic literal in the
//! sources translates to text with no Cyrillic left.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Ru,
    En,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::Ru => "ru",
            Lang::En => "en",
        }
    }

    pub fn toggled(self) -> Self {
        match self {
            Lang::Ru => Lang::En,
            Lang::En => Lang::Ru,
        }
    }
}

static LANG: AtomicU8 = AtomicU8::new(0);

#[cfg(test)]
thread_local! {
    static TEST_LANG: std::cell::Cell<Lang> = const { std::cell::Cell::new(Lang::Ru) };
}

#[cfg(not(test))]
pub fn current() -> Lang {
    match LANG.load(Ordering::Relaxed) {
        0 => Lang::Ru,
        _ => Lang::En,
    }
}

#[cfg(not(test))]
pub fn set(lang: Lang) {
    LANG.store(u8::from(lang == Lang::En), Ordering::Relaxed);
}

/// Tests run in parallel threads, so the language is per thread there.
#[cfg(test)]
pub fn current() -> Lang {
    let _ = &LANG;
    TEST_LANG.with(|lang| lang.get())
}

#[cfg(test)]
pub fn set(lang: Lang) {
    TEST_LANG.with(|cell| cell.set(lang));
}

fn config_path() -> Option<PathBuf> {
    let root = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|dir| PathBuf::from(dir).join(".config")))?;
    Some(root.join("mchose-hub/language"))
}

fn from_code(code: &str) -> Option<Lang> {
    match code.trim().to_ascii_lowercase().get(..2)? {
        "ru" => Some(Lang::Ru),
        "en" => Some(Lang::En),
        _ => None,
    }
}

fn from_environment() -> Lang {
    ["LC_ALL", "LC_MESSAGES", "LANGUAGE", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.is_empty() && value != "C" && value != "POSIX")
        .map_or(Lang::En, |value| from_code(&value).unwrap_or(Lang::En))
}

/// Picks the saved language, else the one the session locale asks for.
pub fn init() {
    let saved = config_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| from_code(&text));
    set(saved.unwrap_or_else(from_environment));
}

pub fn save() {
    let Some(path) = config_path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, current().code());
}

/// Translates a UI string into the current language.
pub fn tr(text: &str) -> Cow<'_, str> {
    match current() {
        Lang::Ru => Cow::Borrowed(text),
        Lang::En => to_english(text),
    }
}

fn has_cyrillic(text: &str) -> bool {
    text.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c))
}

fn to_english(text: &str) -> Cow<'_, str> {
    if !has_cyrillic(text) {
        return Cow::Borrowed(text);
    }
    if let Some(english) = exact().get(text) {
        return Cow::Borrowed(english);
    }
    let mut out = text.to_owned();
    for (ru, en) in fragments() {
        if out.contains(ru) {
            out = out.replace(ru, en);
        }
    }
    Cow::Owned(out)
}

fn exact() -> &'static HashMap<&'static str, &'static str> {
    static MAP: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    MAP.get_or_init(|| TABLE.iter().copied().collect())
}

fn fragments() -> &'static [(&'static str, &'static str)] {
    static LIST: OnceLock<Vec<(&str, &str)>> = OnceLock::new();
    LIST.get_or_init(|| {
        let mut list: Vec<_> = TABLE.iter().chain(FRAGMENTS).copied().collect();
        list.sort_by_key(|(ru, _)| std::cmp::Reverse(ru.len()));
        list
    })
}

/// Pieces of strings that are built at runtime.
const FRAGMENTS: &[(&str, &str)] = &[
    ("мс", "ms"),
    ("Обнаружено: ", "Found: "),
    (", усиление", ", gain"),
    (", гамма (100% без изменений)", ", gamma (100% = unchanged)"),
    (
        " из 16. «Применить» заменит текущую подсветку сохранённой.",
        " of 16. “Apply” replaces the current lighting with the saved one.",
    ),
    ("Последние кадры: ", "Latest frames: "),
    (". Новые записи показаны первыми.", ". Newest entries first."),
    ("Шаг ", "Step "),
    (" из 3", " of 3"),
    ("Эффект ", "Effect "),
    ("Слой ", "Layer "),
    ("Выбрано: ", "Selected: "),
    ("Каталог: ", "Catalog: "),
    ("Чтение цветов: ", "Reading colors: "),
    ("Подсветка: ", "Lighting: "),
    ("Записано клавиш: ", "Keys written: "),
    ("Цвета клавиш: ", "Key colors: "),
    ("Расширенные настройки: ", "Advanced settings: "),
    ("Активен профиль ", "Active profile "),
    ("Профиль: ", "Profile: "),
    ("Профиль BY: ", "BY profile: "),
    ("Имя профиля: ", "Profile name: "),
    ("Калибровка: ", "Calibration: "),
    ("Не удалось вернуть подсветку: ", "Could not restore the lighting: "),
    (" не найден", " not found"),
    ("нет доступа к ", "no access to "),
    ("CDN недоступен: ", "CDN unreachable: "),
    ("CDN ответил ", "CDN returned "),
    (" для ", " for "),
    ("не удалось загрузить конфигурации: ", "failed to load configs: "),
    (
        "не удалось вернуть предыдущую подсветку: ",
        "could not restore the previous lighting: ",
    ),
    ("неизвестная зона подсветки: ", "unknown lighting zone: "),
    ("нет клавиши BY с индексом ", "no BY key with index "),
    (
        "pkexec не найден. Установите правило вручную:\n",
        "pkexec not found. Install the rule manually:\n",
    ),
    ("установка правила не удалась", "rule installation failed"),
    ("(код ", "(code "),
    ("Правило установлено: ", "Rule installed: "),
    (
        "\nПереподключите клавиатуру или перезапустите сессию, если доступ не появился.",
        "\nReplug the keyboard or restart your session if access doesn't appear.",
    ),
    ("ошибка записи HID: ", "HID write error: "),
    ("ошибка чтения HID: ", "HID read error: "),
    (
        "таймаут ответа на команду ",
        "timed out waiting for a response to command ",
    ),
    (
        "пустой ответ на чтение команды ",
        "empty response to a read of command ",
    ),
    ("нет свойства ", "no property "),
];

const TABLE: &[(&str, &str)] = &[
    // zones and pages
    ("Основная", "Main"),
    ("Боковая", "Side"),
    ("Боковая 2", "Side 2"),
    ("Устройство", "Device"),
    ("Подсветка", "Lighting"),
    ("Профили", "Profiles"),
    ("Диагностика", "Diagnostics"),
    (
        "Подключите клавиатуру, проверьте заряд и настройте производительность.",
        "Connect your keyboard, check the battery and tune performance.",
    ),
    (
        "Настройте эффекты подсветки и цвета отдельных клавиш. Изменения отправляются на клавиатуру только после применения.",
        "Set lighting effects and per-key colors. Changes reach the keyboard only after you apply them.",
    ),
    (
        "Сохраняйте настройки и переключайтесь между готовыми наборами.",
        "Save your settings and switch between ready-made sets.",
    ),
    (
        "Проверьте доступ к клавиатуре, ответы устройства и журнал обмена HID.",
        "Check access to the keyboard, device responses and the HID exchange log.",
    ),
    // toasts and app bar
    ("Рабочий поток недоступен", "Worker thread unavailable"),
    ("Устройство отключено", "Device disconnected"),
    ("Рабочий поток остановился", "Worker thread stopped"),
    ("Клавиатура подключена", "Keyboard connected"),
    ("Нет подключения", "Not connected"),
    ("Светлая тема", "Light theme"),
    ("Тёмная тема", "Dark theme"),
    ("Обновить устройства", "Refresh devices"),
    ("Язык интерфейса", "Interface language"),
    ("Клавиатура не подключена", "Keyboard not connected"),
    (
        "Подключите клавиатуру и выберите её на экране «Устройство».",
        "Connect a keyboard and pick it on the Device page.",
    ),
    ("Открыть «Устройство»", "Open Device"),
    // device page
    ("Нет доступа к hidraw", "No access to hidraw"),
    (
        "Linux ограничил доступ к устройству. Установите правило udev, чтобы приложение могло управлять клавиатурой.",
        "Linux restricted access to the device. Install a udev rule so the app can control the keyboard.",
    ),
    (
        "pkexec отсутствует в системе — скопируйте правило и установите его вручную.",
        "pkexec is not installed: copy the rule and install it manually.",
    ),
    ("Установить правило", "Install rule"),
    ("Скрыть правило", "Hide rule"),
    ("Показать правило", "Show rule"),
    ("Копировать правило", "Copy rule"),
    ("Правило скопировано в буфер обмена", "Rule copied to the clipboard"),
    ("2,4 ГГц", "2.4 GHz"),
    ("Беспроводное", "Wireless"),
    ("Подключено", "Connected"),
    ("Подключение", "Connection"),
    ("Прошивка", "Firmware"),
    ("Нет данных", "No data"),
    ("Заряд батареи", "Battery level"),
    ("Заряжается", "Charging"),
    ("Найти устройства", "Find devices"),
    ("Поиск устройств…", "Searching for devices…"),
    ("Устройства не найдены", "No devices found"),
    (
        "Подключите клавиатуру кабелем или через радиоприёмник и повторите поиск.",
        "Connect the keyboard by cable or through the wireless receiver and search again.",
    ),
    ("Данные из локального кеша", "Data from the local cache"),
    ("Данные загружены", "Data loaded"),
    ("Данные ещё не загружены", "Data not loaded yet"),
    ("Каталог MCHOSE", "MCHOSE catalog"),
    ("Обновить каталог", "Refresh catalog"),
    ("Модели", "Models"),
    ("Пресеты", "Presets"),
    ("Прошивки", "Firmware"),
    (
        "Обновите каталог, чтобы загрузить пресеты для устройств.",
        "Refresh the catalog to download presets for your devices.",
    ),
    ("Пресет устройства", "Device preset"),
    ("Пресет недоступен", "Preset unavailable"),
    ("Не найден", "Not found"),
    ("Расширенные настройки", "Advanced settings"),
    ("Сон и скорость отклика", "Sleep and responsiveness"),
    ("Ревизия донгла", "Receiver revision"),
    ("Ревизия USB", "USB revision"),
    ("Таймер сна", "Sleep timer"),
    ("Только в беспроводном режиме.", "Wireless mode only."),
    ("Текущее время сна неизвестно.", "The current sleep delay is unknown."),
    ("Не переходить в сон", "Never sleep"),
    ("мин", "min"),
    ("с", "s"),
    (
        "Не удалось считать параметры. Нажмите «Обновить» в верхней панели.",
        "Could not read the settings. Press Refresh in the top bar.",
    ),
    ("Частота опроса", "Polling rate"),
    (
        "Как часто клавиатура передаёт данные компьютеру.",
        "How often the keyboard reports to the computer.",
    ),
    ("Режим минимальной задержки ввода", "Minimum input latency mode"),
    ("Сверхнизкая задержка", "Ultra Low Latency"),
    ("Текущее состояние неизвестно.", "The current state is unknown."),
    ("Применить", "Apply"),
    ("Отменить изменения", "Discard changes"),
    // lighting page
    ("Подсветка недоступна", "Lighting unavailable"),
    (
        "Не удалось считать параметры подсветки с устройства.",
        "Could not read the lighting settings from the device.",
    ),
    ("Зона подсветки", "Lighting zone"),
    ("Включена", "On"),
    (
        "Включите, чтобы настроить эффекты и цвет",
        "Turn on to set effects and color",
    ),
    ("Эффекты", "Effects"),
    ("Скорость и яркость", "Speed and brightness"),
    ("Применяем настройки…", "Applying settings…"),
    (
        "Нет ответа от клавиатуры. Попробуйте обновить подключение.",
        "The keyboard did not respond. Try refreshing the connection.",
    ),
    ("Есть неприменённые изменения.", "There are unapplied changes."),
    ("Настройки получены с клавиатуры.", "Settings were read from the keyboard."),
    ("Эффект", "Effect"),
    ("Яркость", "Brightness"),
    ("Скорость", "Speed"),
    (
        "У этого эффекта нет настройки скорости и яркости.",
        "This effect has no speed or brightness setting.",
    ),
    (
        "Выберите клавиши на раскладке, чтобы записать цвет.",
        "Select keys on the layout to write a color.",
    ),
    (
        "Цвет будет записан только на выбранные клавиши.",
        "The color will be written to the selected keys only.",
    ),
    ("Применить к выбранным", "Apply to selected"),
    ("Считать цвета", "Read colors"),
    ("Цвет клавиш", "Key color"),
    ("Цвет", "Color"),
    ("У этого эффекта нет настройки цвета.", "This effect has no color setting."),
    (
        "Зажмите кнопку мыши и проведите по клавишам, чтобы выбрать несколько.",
        "Hold the mouse button and drag across keys to select several.",
    ),
    (
        "Сохранённые цвета клавиш. Чтобы менять их по отдельности, включите режим «Цвета отдельных клавиш».",
        "Saved key colors. To change them individually, switch to the “Per-key colors” effect.",
    ),
    (
        "Включите подсветку, чтобы красить клавиши.",
        "Turn the lighting on to color keys.",
    ),
    ("Клавиатура", "Keyboard"),
    ("Слой", "Layer"),
    ("Включить режим", "Enable mode"),
    ("Выбрать все", "Select all"),
    ("Снять выделение", "Clear selection"),
    (
        "Прокрутите раскладку вправо, чтобы увидеть остальные клавиши.",
        "Scroll the layout right to see the remaining keys.",
    ),
    ("Многоцветный режим", "Multicolor mode"),
    ("Случайный цвет", "Random color"),
    ("Эффект сам выбирает цвета", "The effect picks colors itself"),
    ("Свой цвет", "Custom color"),
    // effect names
    ("Постоянный свет", "Static"),
    ("Дыхание", "Breathing"),
    ("Радуга", "Rainbow"),
    ("Вспышки", "Sparkle"),
    ("Дождь", "Rain"),
    ("Волны от клавиш", "Key ripples"),
    ("Звёзды", "Stars"),
    ("Поток", "Flow"),
    ("Прилив", "Tide"),
    ("Свет и тень", "Light and shadow"),
    ("Синусоида", "Sine wave"),
    ("Ветряная мельница", "Windmill"),
    ("Водопад", "Waterfall"),
    ("Цветы", "Flowers"),
    ("Цвета отдельных клавиш", "Per-key colors"),
    ("250 Гц", "250 Hz"),
    ("500 Гц", "500 Hz"),
    ("1000 Гц", "1000 Hz"),
    // colour correction and calibration
    ("Коррекция цвета", "Color correction"),
    (
        "Баланс RGB и гамма для светодиодов этой клавиатуры",
        "RGB balance and gamma for this keyboard's LEDs",
    ),
    (
        "Поправка применяется ко всем цветам при записи, к клавишам и к эффектам. Подберите значения вручную или запустите подбор: клавиатура покажет несколько цветов, а вы скажете, правильно ли они выглядят.",
        "The correction is applied to every color on write, to keys and to effects. Set the values by hand or start the guided match: the keyboard shows a few colors and you say whether they look right.",
    ),
    ("Красный", "Red"),
    ("Зелёный", "Green"),
    ("Синий", "Blue"),
    ("Выбрано", "Selected"),
    ("Уйдёт на клавиатуру", "Sent to keyboard"),
    ("Подобрать автоматически", "Match automatically"),
    ("Сбросить", "Reset"),
    ("Красноватый", "Reddish"),
    ("Жёлтый", "Yellow"),
    ("Зеленоватый", "Greenish"),
    ("Голубой", "Cyan"),
    ("Синеватый", "Bluish"),
    ("Пурпурный", "Magenta"),
    (
        "Возвращаем прежнюю подсветку…",
        "Restoring the previous lighting…",
    ),
    (
        "Не удалось вернуть прежнюю подсветку. Клавиатура может остаться в цвете калибровки.",
        "Could not restore the previous lighting. The keyboard may stay in the calibration color.",
    ),
    ("Повторить", "Retry"),
    ("Закрыть", "Close"),
    (
        "Все клавиши горят белым. Если у белого заметен оттенок, выберите его. Если белый нейтральный, нажмите «Нейтральный».",
        "All keys are lit white. If the white has a tint, pick it. If it looks neutral, press “Neutral”.",
    ),
    (
        "Клавиши горят средним серым. Снова выберите оттенок, если он заметен, или нажмите «Нейтральный».",
        "The keys are lit mid grey. Pick the tint again if you can see one, or press “Neutral”.",
    ),
    (
        "Клавиши показывают розовый. Он должен быть розовым, без фиолетового или красного уклона.",
        "The keys show pink. It should be pink, with no purple or red cast.",
    ),
    ("Эталон", "Reference"),
    ("Всё верно, сохранить", "Looks right, save"),
    ("Подстроить серый ещё", "Refine the grey further"),
    ("Отмена", "Cancel"),
    ("Нейтральный", "Neutral"),
    ("Отмена и вернуть подсветку", "Cancel and restore lighting"),
    // profiles
    ("Профили недоступны", "Profiles unavailable"),
    (
        "Профили подсветки этой модели пока не поддерживаются.",
        "Lighting profiles are not supported on this model yet.",
    ),
    (
        "Не удалось считать список профилей с устройства.",
        "Could not read the profile list from the device.",
    ),
    ("Профили клавиатуры", "Keyboard profiles"),
    (
        "Активный профиль используется сейчас. Сохранение имени не переключает профиль.",
        "The active profile is in use now. Saving a name does not switch profiles.",
    ),
    ("Активный профиль", "Active profile"),
    ("Активировать", "Activate"),
    ("Сохранить имя", "Save name"),
    ("Имя профиля", "Profile name"),
    ("Новый профиль", "New profile"),
    (
        "Сохраните текущую подсветку, чтобы быстро вернуться к ней. Профили хранятся на этом компьютере.",
        "Save the current lighting to come back to it quickly. Profiles are stored on this computer.",
    ),
    ("Сохранить профиль", "Save profile"),
    ("Достигнут предел в 16 профилей.", "The limit of 16 profiles is reached."),
    ("Сохранённые профили", "Saved profiles"),
    ("Сохранённых профилей пока нет.", "No saved profiles yet."),
    ("Переименовать", "Rename"),
    // diagnostics
    ("Транспорт", "Transport"),
    ("Клавиатура не подключена.", "Keyboard not connected."),
    ("ответ получен", "response received"),
    ("Идентификатор модели", "Model identifier"),
    ("Батарея", "Battery"),
    ("нет ответа", "no response"),
    ("нет данных", "no data"),
    ("Базовое состояние", "Base state"),
    ("pkexec доступен", "pkexec available"),
    ("pkexec не найден", "pkexec not found"),
    ("Доступ к устройству", "Device access"),
    ("Ожидаем результат поиска устройств.", "Waiting for the device search result."),
    (
        "Нет устройств для проверки прав доступа.",
        "No devices to check access for.",
    ),
    ("доступен", "accessible"),
    ("недоступен", "inaccessible"),
    ("правило установлено", "rule installed"),
    ("правила нет", "no rule"),
    ("Журнал HID", "HID log"),
    ("Обновить журнал", "Refresh log"),
    (
        "Кадров пока нет. Выполните любое действие с клавиатурой.",
        "No frames yet. Do anything with the keyboard.",
    ),
    ("Время, мс", "Time, ms"),
    ("Направление", "Direction"),
    ("Команда", "Command"),
    ("Смещение", "Offset"),
    ("Байты", "Bytes"),
    ("Закрыть сообщение", "Dismiss message"),
    ("Подключить", "Connect"),
    ("Нет доступа", "No access"),
    // worker toasts
    ("Каталог загружен", "Catalog loaded"),
    ("Подсветка применена", "Lighting applied"),
    ("Расширенные настройки сохранены", "Advanced settings saved"),
    ("Имя профиля сохранено", "Profile name saved"),
    ("Профиль сохранён", "Profile saved"),
    ("Профиль переименован", "Profile renamed"),
    ("Профиль применён", "Profile applied"),
    ("Подсветка восстановлена", "Lighting restored"),
    // tray
    ("Батарея заряжается", "Battery is charging"),
    ("Заряд батареи клавиатуры", "Keyboard battery level"),
    ("Заряд батареи недоступен", "Battery level unavailable"),
    ("Открыть MCHOSE Hub", "Open MCHOSE Hub"),
    // errors
    ("не удалось найти каталог настроек", "could not find the settings directory"),
    ("не удалось прочитать профили BY", "could not read the BY profiles"),
    ("нет каталога для профилей BY", "no directory for BY profiles"),
    ("введите имя до 48 символов", "enter a name up to 48 characters long"),
    ("профиль с таким именем уже существует", "a profile with this name already exists"),
    ("доступно до 16 профилей подсветки", "up to 16 lighting profiles are available"),
    ("профиль не найден", "profile not found"),
    ("некорректный JSON конфигурации", "invalid configuration JSON"),
    (
        "не удалось декодировать base64 конфигурации",
        "could not decode the configuration base64",
    ),
    ("некорректный zip", "invalid zip"),
    ("в архиве нет data.json", "data.json is missing from the archive"),
    ("не удалось прочитать ответ CDN", "could not read the CDN response"),
    ("некорректный JSON пресета", "invalid preset JSON"),
    ("не удалось открыть hidraw", "could not open hidraw"),
    ("короткий ответ о модели клавиатуры", "short keyboard model response"),
    ("неизвестная модель проводной клавиатуры BY", "unknown wired BY keyboard model"),
    ("версия прошивки недоступна через BY", "firmware version is unavailable over BY"),
    ("короткий ответ о заряде от BY", "short battery response from BY"),
    ("некорректный заряд от BY", "invalid battery level from BY"),
    (
        "имена профилей превышают доступный объём памяти",
        "profile names exceed the available memory",
    ),
    ("операция пока недоступна через BY", "this operation is not available over BY yet"),
    ("неизвестная схема параметров BY", "unknown BY settings schema"),
    ("неизвестный формат параметров BY", "unknown BY settings format"),
    (
        "клавиатура вернула другие значения после записи",
        "the keyboard returned different values after the write",
    ),
    (
        "неизвестный формат сохранённого профиля BY",
        "unknown format of the saved BY profile",
    ),
    (
        "предыдущие настройки подсветки восстановлены",
        "the previous lighting settings were restored",
    ),
    ("неизвестный формат палитры BY", "unknown BY palette format"),
    ("клавиатура не сохранила палитру подсветки", "the keyboard did not save the lighting palette"),
    (
        "эффект или зона подсветки BY не поддерживаются",
        "the BY lighting effect or zone is not supported",
    ),
    (
        "профиль не поддерживает эту зону подсветки",
        "the profile does not support this lighting zone",
    ),
    (
        "устройство отклонило настройку подсветки",
        "the device rejected the lighting setting",
    ),
    ("неизвестная матрица подсветки BY", "unknown BY lighting matrix"),
    ("неизвестный формат цветов клавиш BY", "unknown BY key color format"),
    (
        "у подсветки BY один набор цветов клавиш",
        "BY lighting has a single set of key colors",
    ),
    ("не удалось запустить pkexec", "could not start pkexec"),
    ("не удалось дождаться pkexec", "could not wait for pkexec"),
    ("не удалось передать правило udev", "could not pass the udev rule on"),
    ("устройство отключено", "device disconnected"),
    (
        "команда пока не поддерживается для BY",
        "this command is not supported for BY yet",
    ),
    ("некорректный ответ HID Feature Report", "invalid HID Feature Report response"),
    ("недопустимая команда записи BY", "invalid BY write command"),
    ("недопустимый размер блока BY", "invalid BY block size"),
    ("пустой блок BY", "empty BY block"),
    ("нет ответа от устройства", "no response from the device"),
    ("HID-поток чтения остановлен", "the HID read thread stopped"),
    ("блочные команды недоступны на BY", "block commands are unavailable on BY"),
    ("не удалось запустить рабочий поток", "could not start the worker thread"),
    ("клавиатура отключена", "keyboard disconnected"),
    ("клавиатура BY отключена", "BY keyboard disconnected"),
    (
        "устройство не ответило по протоколу GLW или QHW",
        "the device did not answer over GLW or QHW",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn cyrillic_literals() -> Vec<String> {
        let sources = [
            include_str!("app.rs"),
            include_str!("by_profiles.rs"),
            include_str!("calibration.rs"),
            include_str!("catalog.rs"),
            include_str!("device.rs"),
            include_str!("permissions.rs"),
            include_str!("protocol.rs"),
            include_str!("tray.rs"),
            include_str!("widgets.rs"),
            include_str!("worker.rs"),
        ];
        let mut found = Vec::new();
        for source in sources {
            let mut chars = source.chars().peekable();
            while let Some(c) = chars.next() {
                if c != '"' {
                    continue;
                }
                let mut literal = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('\n') => {
                                while chars.peek().is_some_and(|c| c.is_whitespace()) {
                                    chars.next();
                                }
                            }
                            Some('n') => literal.push('\n'),
                            Some(other) => literal.push(other),
                            None => break,
                        },
                        c => literal.push(c),
                    }
                }
                if has_cyrillic(&literal) {
                    found.push(literal);
                }
            }
        }
        found
    }

    #[test]
    fn every_russian_literal_in_the_sources_has_an_english_translation() {
        let literals = cyrillic_literals();
        assert!(literals.len() > 250, "scanner found {} literals", literals.len());
        for literal in literals {
            let english = to_english(&literal);
            assert!(!has_cyrillic(&english), "no English for {literal:?} -> {english:?}");
        }
    }

    #[test]
    fn runtime_built_strings_are_translated_by_fragments() {
        for (ru, en) in [
            ("Слой 2", "Layer 2"),
            ("Эффект 205", "Effect 205"),
            ("Выбрано: 5", "Selected: 5"),
            ("Шаг 2 из 3", "Step 2 of 3"),
            ("Красный, усиление", "Red, gain"),
            ("Обнаружено: 3", "Found: 3"),
            (
                "Подсветка: профиль не найден",
                "Lighting: profile not found",
            ),
        ] {
            assert_eq!(to_english(ru), en);
        }
    }

    #[test]
    fn language_codes_and_locale_values_are_recognised() {
        assert_eq!(from_code("ru_RU.UTF-8"), Some(Lang::Ru));
        assert_eq!(from_code("EN\n"), Some(Lang::En));
        assert_eq!(from_code("de_DE"), None);
        assert_eq!(Lang::Ru.toggled(), Lang::En);
    }
}
