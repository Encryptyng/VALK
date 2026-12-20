//! Authentic vanilla Minecraft 1.8.9 `LanguageManager`, `Locale`, and `I18n` localization.
//!
//! Supports `.lang` parsing (`key=value`, `#` comments), English base fallback overlaid by the
//! selected locale (case-insensitive matching for `ru_RU.lang` / `ru_ru.lang`), multi-pack
//! [`ResourcePackStack`] merging, built-in fallback tables when `client.zip` is absent, and
//! exact vanilla `Locale.formatMessage` formatting (`%s`, `%d`, `%1$s`, `%2$s`, `%%`).

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};

use serde::Deserialize;
use zip::ZipArchive;

use crate::resource_packs::{
    PACK_MCMETA_PATH, ResourcePackSource, ResourcePackStack, parse_pack_languages_json,
};

/// Metadata for a vanilla Minecraft 1.8.9 language (`net.minecraft.client.resources.Language`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageInfo {
    /// Vanilla locale code (e.g. `"en_US"`, `"ru_RU"`).
    pub code: Cow<'static, str>,
    /// Native language name (`language.name`).
    pub name: Cow<'static, str>,
    /// Region or country (`language.region`).
    pub region: Cow<'static, str>,
    /// Whether the language is right-to-left / bidirectional (`ar_SA`, `fa_IR`, `he_IL`).
    pub bidirectional: bool,
}

impl LanguageInfo {
    /// Construct a compile-time borrowed [`LanguageInfo`].
    pub const fn borrowed(
        code: &'static str,
        name: &'static str,
        region: &'static str,
        bidirectional: bool,
    ) -> Self {
        Self {
            code: Cow::Borrowed(code),
            name: Cow::Borrowed(name),
            region: Cow::Borrowed(region),
            bidirectional,
        }
    }

    /// Construct a [`LanguageInfo`] from owned or borrowed strings.
    pub fn new(
        code: impl Into<Cow<'static, str>>,
        name: impl Into<Cow<'static, str>>,
        region: impl Into<Cow<'static, str>>,
        bidirectional: bool,
    ) -> Self {
        Self {
            code: code.into(),
            name: name.into(),
            region: region.into(),
            bidirectional,
        }
    }
}

impl fmt::Display for LanguageInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.name, self.region)
    }
}

impl PartialOrd for LanguageInfo {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for LanguageInfo {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.code.as_ref().cmp(other.code.as_ref())
    }
}

/// All 75 vanilla Minecraft 1.8.9 languages (`en_US` + all 74 indexed `1.8.json` locales).
pub const SUPPORTED_LANGUAGES: &[LanguageInfo] = &[
    LanguageInfo::borrowed("en_US", "English", "US", false),
    LanguageInfo::borrowed("ru_RU", "Русский", "Россия", false),
    LanguageInfo::borrowed("en_GB", "English", "UK", false),
    LanguageInfo::borrowed("en_CA", "English", "Canada", false),
    LanguageInfo::borrowed("en_AU", "English", "Australia", false),
    LanguageInfo::borrowed("de_DE", "Deutsch", "Deutschland", false),
    LanguageInfo::borrowed("fr_FR", "Français", "France", false),
    LanguageInfo::borrowed("fr_CA", "Français", "Canada", false),
    LanguageInfo::borrowed("es_ES", "Español", "España", false),
    LanguageInfo::borrowed("es_MX", "Español", "México", false),
    LanguageInfo::borrowed("pt_BR", "Português", "Brasil", false),
    LanguageInfo::borrowed("pt_PT", "Português", "Portugal", false),
    LanguageInfo::borrowed("it_IT", "Italiano", "Italia", false),
    LanguageInfo::borrowed("nl_NL", "Nederlands", "Nederland", false),
    LanguageInfo::borrowed("pl_PL", "Polski", "Polska", false),
    LanguageInfo::borrowed("uk_UA", "Українська", "Україна", false),
    LanguageInfo::borrowed("cs_CZ", "Čeština", "Česko", false),
    LanguageInfo::borrowed("sk_SK", "Slovenčina", "Slovensko", false),
    LanguageInfo::borrowed("sv_SE", "Svenska", "Sverige", false),
    LanguageInfo::borrowed("no_NO", "Norsk", "Norge", false),
    LanguageInfo::borrowed("da_DK", "Dansk", "Danmark", false),
    LanguageInfo::borrowed("fi_FI", "Suomi", "Suomi", false),
    LanguageInfo::borrowed("hu_HU", "Magyar", "Magyarország", false),
    LanguageInfo::borrowed("ro_RO", "Română", "România", false),
    LanguageInfo::borrowed("bg_BG", "Български", "България", false),
    LanguageInfo::borrowed("el_GR", "Ελληνικά", "Ελλάδα", false),
    LanguageInfo::borrowed("tr_TR", "Türkçe", "Türkiye", false),
    LanguageInfo::borrowed("ja_JP", "日本語", "日本", false),
    LanguageInfo::borrowed("ko_KR", "한국어", "한국", false),
    LanguageInfo::borrowed("zh_CN", "简体中文", "中国", false),
    LanguageInfo::borrowed("zh_TW", "繁體中文", "台灣", false),
    LanguageInfo::borrowed("th_TH", "ภาษาไทย", "ประเทศไทย", false),
    LanguageInfo::borrowed("vi_VN", "Tiếng Việt", "Việt Nam", false),
    LanguageInfo::borrowed("ar_SA", "العربية", "العالم العربي", true),
    LanguageInfo::borrowed("he_IL", "עברית", "ישראל", true),
    LanguageInfo::borrowed("af_ZA", "Afrikaans", "Suid-Afrika", false),
    LanguageInfo::borrowed("ast_ES", "Asturianu", "Asturies", false),
    LanguageInfo::borrowed("az_AZ", "Azərbaycanca", "Azərbaycan", false),
    LanguageInfo::borrowed("ca_ES", "Català", "Catalunya", false),
    LanguageInfo::borrowed("cy_GB", "Cymraeg", "Cymru", false),
    LanguageInfo::borrowed("en_PT", "Pirate Speak", "The Seven Seas", false),
    LanguageInfo::borrowed("eo_UY", "Esperanto", "Esperantujo", false),
    LanguageInfo::borrowed("es_AR", "Español", "Argentina", false),
    LanguageInfo::borrowed("es_UY", "Español", "Uruguay", false),
    LanguageInfo::borrowed("es_VE", "Español", "Venezuela", false),
    LanguageInfo::borrowed("et_EE", "Eesti", "Eesti", false),
    LanguageInfo::borrowed("eu_ES", "Euskara", "Euskal Herria", false),
    LanguageInfo::borrowed("fa_IR", "فارسی", "ایران", true),
    LanguageInfo::borrowed("fil_PH", "Filipino", "Pilipinas", false),
    LanguageInfo::borrowed("ga_IE", "Gaeilge", "Éire", false),
    LanguageInfo::borrowed("gl_ES", "Galego", "Galiza", false),
    LanguageInfo::borrowed("gv_IM", "Gaelg", "Mannin", false),
    LanguageInfo::borrowed("hi_IN", "हिन्दी", "भारत", false),
    LanguageInfo::borrowed("hr_HR", "Hrvatski", "Hrvatska", false),
    LanguageInfo::borrowed("hy_AM", "Հայերեն", "Հայաստան", false),
    LanguageInfo::borrowed("id_ID", "Bahasa Indonesia", "Indonesia", false),
    LanguageInfo::borrowed("is_IS", "Íslenska", "Ísland", false),
    LanguageInfo::borrowed("ka_GE", "ქართული", "საქართველო", false),
    LanguageInfo::borrowed("kw_GB", "Kernewek", "Kernow", false),
    LanguageInfo::borrowed("la_LA", "Latina", "Latium", false),
    LanguageInfo::borrowed("lb_LU", "Lëtzebuergesch", "Lëtzebuerg", false),
    LanguageInfo::borrowed("lt_LT", "Lietuvių", "Lietuva", false),
    LanguageInfo::borrowed("lv_LV", "Latviešu", "Latvija", false),
    LanguageInfo::borrowed("mi_NZ", "Te Reo Māori", "Aotearoa", false),
    LanguageInfo::borrowed("ms_MY", "Bahasa Melayu", "Malaysia", false),
    LanguageInfo::borrowed("mt_MT", "Malti", "Malta", false),
    LanguageInfo::borrowed("nds_DE", "Plattdüütsch", "Düütschland", false),
    LanguageInfo::borrowed("nn_NO", "Norsk nynorsk", "Noreg", false),
    LanguageInfo::borrowed("oc_FR", "Occitan", "Occitània", false),
    LanguageInfo::borrowed("qya_AA", "Quenya", "Arda", false),
    LanguageInfo::borrowed("se_NO", "Davvisámegiella", "Sápmi", false),
    LanguageInfo::borrowed("sl_SI", "Slovenščina", "Slovenija", false),
    LanguageInfo::borrowed("sr_SP", "Српски", "Србија", false),
    LanguageInfo::borrowed("tlh_AA", "tlhIngan Hol", "tlhIngan wo'", false),
    LanguageInfo::borrowed("val_ES", "Català (Valencià)", "País Valencià", false),
];

/// Return all registered built-in vanilla 1.8.9 languages.
#[cfg(test)]
fn supported_languages() -> &'static [LanguageInfo] {
    SUPPORTED_LANGUAGES
}

/// Look up a supported language by locale code (case-insensitive, e.g. `"ru_RU"` or `"ru_ru"`).
pub fn find_language(code: &str) -> Option<&'static LanguageInfo> {
    SUPPORTED_LANGUAGES
        .iter()
        .find(|lang| lang.code.eq_ignore_ascii_case(code))
}

/// Discover all available languages from `stack` (and any auto-discovered `.local/assets` index),
/// matching vanilla 1.8.9 `LanguageManager.parseLanguageMetadata` (`LanguageManager.java:30-49`)
/// and `DefaultResourcePack.getPackMetadata` (`DefaultResourcePack.java:60-69`).
///
/// - Reads `"language"` entries from Mojang's indexed `pack.mcmeta` object when present on disk
///   (`DefaultResourcePack.java:62`), plus `pack.mcmeta` inside `stack.base()` and every active
///   overlay resource pack in `stack`.
/// - Falls back to the built-in vanilla 1.8.9 language registry when neither `assets_dir` nor
///   `stack.base()` contains a `pack.mcmeta` `"language"` section (e.g. bare `1.8.9.jar` without
///   downloaded asset-index `pack.mcmeta`), while still appending any custom overlay pack languages.
/// - Returns languages sorted deterministically by locale `code` (`Language.compareTo`).
#[cfg(test)]
pub(crate) fn discover_languages(stack: &ResourcePackStack) -> Vec<LanguageInfo> {
    discover_languages_with_assets_dir(stack, None)
}

/// Discover all available languages from `stack` and an optional explicit Mojang `assets_dir`
/// (`indexes/1.8.json` + `objects/<h[0..2]>/<h>`), matching `LanguageManager.java:30-49` and
/// `DefaultResourcePack.java:60-69`.
pub fn discover_languages_with_assets_dir(
    stack: &ResourcePackStack,
    assets_dir: Option<&Path>,
) -> Vec<LanguageInfo> {
    let mut lang_map: BTreeMap<String, LanguageInfo> = BTreeMap::new();

    // 1. Vanilla `DefaultResourcePack.getPackMetadata(serializer, "language")` reads `pack.mcmeta`
    //    from the Mojang asset index (`mapAssets.get("pack.mcmeta")`).
    let discovered_assets;
    let resolved_assets_dir = match assets_dir {
        Some(dir) => Some(dir),
        None => match stack.base().path() {
            Some(base_path) => {
                discovered_assets = discover_assets_dir(base_path);
                discovered_assets.as_deref()
            }
            None => None,
        },
    };
    if let Some(dir) = resolved_assets_dir
        && let Some(bytes) = read_pack_mcmeta_from_assets_dir(dir)
    {
        for (code, entry) in parse_pack_languages_json(&bytes) {
            lang_map.entry(code.clone()).or_insert_with(|| {
                LanguageInfo::new(code, entry.name, entry.region, entry.bidirectional)
            });
        }
    }

    // 2. Base pack's own `pack.mcmeta` `"language"` section (e.g. synthetic base pack or modded jar).
    collect_pack_languages(stack.base(), &mut lang_map);

    // 3. When neither the asset index nor the base pack shipped a `pack.mcmeta` `"language"`
    //    section (bare Mojang `1.8.9.jar` / `client.zip` without cached `pack.mcmeta` object),
    //    seed all built-in vanilla 1.8.9 languages before merging custom overlay packs.
    if lang_map.is_empty() {
        for info in SUPPORTED_LANGUAGES {
            lang_map
                .entry(info.code.as_ref().to_owned())
                .or_insert_with(|| info.clone());
        }
    }

    // 4. Active overlay packs in vanilla lowest-to-highest order (`LanguageManager.java:33-42`).
    for pack in stack.overlays().iter().rev() {
        collect_pack_languages(pack, &mut lang_map);
    }

    lang_map.into_values().collect()
}

fn collect_pack_languages(
    pack: &ResourcePackSource,
    target: &mut BTreeMap<String, LanguageInfo>,
) {
    if let Some(mcmeta) = pack.pack_mcmeta()
        && !mcmeta.languages.is_empty()
    {
        for (code, entry) in &mcmeta.languages {
            target.entry(code.clone()).or_insert_with(|| {
                LanguageInfo::new(
                    code.clone(),
                    entry.name.clone(),
                    entry.region.clone(),
                    entry.bidirectional,
                )
            });
        }
        return;
    }
    // Fallback if a pack has a `pack.mcmeta` with `"language"` but omitted `"pack"`.
    if let Some(bytes) = pack.read_entry(PACK_MCMETA_PATH) {
        for (code, entry) in parse_pack_languages_json(&bytes) {
            target.entry(code.clone()).or_insert_with(|| {
                LanguageInfo::new(code, entry.name, entry.region, entry.bidirectional)
            });
        }
    }
}

fn read_pack_mcmeta_from_assets_dir(assets_dir: &Path) -> Option<Vec<u8>> {
    let index_path = find_asset_index_json(assets_dir)?;
    let idx_bytes = std::fs::read(index_path).ok()?;
    let index: AssetIndexFile = serde_json::from_slice(&idx_bytes).ok()?;
    let obj = index
        .objects
        .get("pack.mcmeta")
        .or_else(|| index.objects.get("minecraft/pack.mcmeta"))?;
    if obj.hash.len() < 2 || !obj.hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let obj_path = assets_dir
        .join("objects")
        .join(&obj.hash[..2])
        .join(&obj.hash);
    std::fs::read(obj_path).ok()
}

/// Core built-in English (`en_US`) fallback keys for menus, options, GUI, singleplayer,
/// and multiplayer screens when `client.zip` is absent.
const BUILTIN_EN_US: &[(&str, &str)] = &[
    ("language.name", "English"),
    ("language.region", "US"),
    ("language.code", "en_US"),
    // gui.*
    ("gui.done", "Done"),
    ("gui.cancel", "Cancel"),
    ("gui.back", "Back"),
    ("gui.toTitle", "Back to title screen"),
    ("gui.toMenu", "Back to server list"),
    ("gui.up", "Up"),
    ("gui.down", "Down"),
    ("gui.yes", "Yes"),
    ("gui.no", "No"),
    ("gui.none", "None"),
    ("gui.all", "All"),
    // menu.*
    ("menu.game", "Game menu"),
    ("menu.singleplayer", "Singleplayer"),
    ("menu.multiplayer", "Multiplayer"),
    ("menu.online", "Minecraft Realms"),
    ("menu.options", "Options..."),
    ("menu.quit", "Quit Game"),
    ("menu.returnToMenu", "Save and Quit to Title"),
    ("menu.disconnect", "Disconnect"),
    ("menu.returnToGame", "Back to Game"),
    ("menu.switchingLevel", "Switching worlds"),
    ("menu.generatingLevel", "Generating world"),
    ("menu.loadingLevel", "Loading world"),
    ("menu.generatingTerrain", "Building terrain"),
    ("menu.convertingLevel", "Converting world"),
    ("menu.simulating", "Simulating the world for a bit"),
    // options.*
    ("options.title", "Options"),
    ("options.on", "ON"),
    ("options.off", "OFF"),
    ("options.video", "Video Settings..."),
    ("options.sounds", "Music & Sounds..."),
    ("options.controls", "Controls..."),
    ("options.language", "Language..."),
    ("options.resourcepack", "Resource Packs..."),
    ("options.skinCustomisation", "Skin Customization..."),
    ("options.fov", "FOV"),
    ("options.fov.min", "Normal"),
    ("options.fov.max", "Quake Pro"),
    ("options.gamma", "Brightness"),
    ("options.sensitivity", "Sensitivity"),
    ("options.renderDistance", "Render Distance"),
    ("options.framerateLimit", "Max Framerate"),
    ("options.difficulty", "Difficulty"),
    ("options.graphics", "Graphics"),
    ("options.ao", "Smooth Lighting"),
    ("options.particles", "Particles"),
    ("options.renderClouds", "Clouds"),
    ("options.fullscreen", "Fullscreen"),
    ("options.vsync", "Use VSync"),
    ("options.viewBobbing", "View Bobbing"),
    ("options.guiScale", "GUI Scale"),
    ("options.anaglyph", "3D Anaglyph"),
    ("options.forceUnicodeFont", "Force Unicode Font"),
    ("options.snooper", "Allow Snooper"),
    // selectWorld.*
    ("selectWorld.title", "Select World"),
    ("selectWorld.empty", "empty"),
    ("selectWorld.world", "World"),
    ("selectWorld.select", "Play Selected World"),
    ("selectWorld.create", "Create New World"),
    ("selectWorld.recreate", "Re-Create"),
    ("selectWorld.delete", "Delete"),
    ("selectWorld.rename", "Rename"),
    ("selectWorld.gameMode", "Game Mode"),
    // multiplayer.* / addServer.*
    ("multiplayer.title", "Play Multiplayer"),
    ("multiplayer.connect", "Connect"),
    ("multiplayer.ipinfo", "Enter the IP of a server to connect to it:"),
    ("multiplayer.stopSleeping", "Leave Bed"),
    ("multiplayer.player.joined", "%s joined the game"),
    ("multiplayer.player.left", "%s left the game"),
    ("addServer.title", "Edit Server Info"),
    ("addServer.enterName", "Server Name"),
    ("addServer.enterIp", "Server Address"),
    ("addServer.add", "Done"),
];

/// Built-in Russian (`ru_RU`) fallback overlay for core UI screens when `ru_RU.lang`
/// is not shipped inside `client.zip` or a resource pack.
const BUILTIN_RU_RU: &[(&str, &str)] = &[
    ("language.name", "Русский"),
    ("language.region", "Россия"),
    ("language.code", "ru_RU"),
    // gui.*
    ("gui.done", "Готово"),
    ("gui.cancel", "Отмена"),
    ("gui.back", "Назад"),
    ("gui.toTitle", "В главное меню"),
    ("gui.toMenu", "К списку серверов"),
    ("gui.up", "Вверх"),
    ("gui.down", "Вниз"),
    ("gui.yes", "Да"),
    ("gui.no", "Нет"),
    ("gui.none", "Нет"),
    ("gui.all", "Все"),
    // menu.*
    ("menu.game", "Меню игры"),
    ("menu.singleplayer", "Одиночная игра"),
    ("menu.multiplayer", "Сетевая игра"),
    ("menu.online", "Minecraft Realms"),
    ("menu.options", "Настройки..."),
    ("menu.quit", "Выйти из игры"),
    ("menu.returnToMenu", "Сохранить и выйти в главное меню"),
    ("menu.disconnect", "Отключиться"),
    ("menu.returnToGame", "Вернуться к игре"),
    ("menu.switchingLevel", "Переключение миров"),
    ("menu.generatingLevel", "Генерация мира"),
    ("menu.loadingLevel", "Загрузка мира"),
    ("menu.generatingTerrain", "Построение ландшафта"),
    ("menu.convertingLevel", "Конвертация мира"),
    ("menu.simulating", "Симуляция мира"),
    // options.*
    ("options.title", "Настройки"),
    ("options.on", "ВКЛ"),
    ("options.off", "ВЫКЛ"),
    ("options.video", "Настройки графики..."),
    ("options.sounds", "Музыка и звуки..."),
    ("options.controls", "Управление..."),
    ("options.language", "Язык..."),
    ("options.resourcepack", "Пакеты ресурсов..."),
    ("options.skinCustomisation", "Настройка скина..."),
    ("options.fov", "Поле зрения"),
    ("options.fov.min", "Обычное"),
    ("options.fov.max", "Quake Pro"),
    ("options.gamma", "Яркость"),
    ("options.sensitivity", "Чувствительность"),
    ("options.renderDistance", "Дальность прорисовки"),
    ("options.framerateLimit", "Макс. частота кадров"),
    ("options.difficulty", "Сложность"),
    ("options.graphics", "Графика"),
    ("options.ao", "Мягкое освещение"),
    ("options.particles", "Частицы"),
    ("options.renderClouds", "Облака"),
    ("options.fullscreen", "Полноэкранный режим"),
    ("options.vsync", "Вертикальная синхронизация"),
    ("options.viewBobbing", "Покачивание камеры"),
    ("options.guiScale", "Интерфейс"),
    ("options.anaglyph", "3D-анаглиф"),
    ("options.forceUnicodeFont", "Шрифт Unicode"),
    ("options.snooper", "Отправка сведений"),
    // selectWorld.*
    ("selectWorld.title", "Выбор мира"),
    ("selectWorld.empty", "пусто"),
    ("selectWorld.world", "Мир"),
    ("selectWorld.select", "Играть в выбранном мире"),
    ("selectWorld.create", "Создать новый мир"),
    ("selectWorld.recreate", "Пересоздать"),
    ("selectWorld.delete", "Удалить"),
    ("selectWorld.rename", "Переименовать"),
    ("selectWorld.gameMode", "Режим игры"),
    // multiplayer.* / addServer.*
    ("multiplayer.title", "Сетевая игра"),
    ("multiplayer.connect", "Подключиться"),
    ("multiplayer.ipinfo", "Введите IP-адрес сервера для подключения:"),
    ("multiplayer.stopSleeping", "Покинуть кровать"),
    ("multiplayer.player.joined", "%s присоединился к игре"),
    ("multiplayer.player.left", "%s покинул игру"),
    ("addServer.title", "Редактирование сервера"),
    ("addServer.enterName", "Название сервера"),
    ("addServer.enterIp", "Адрес сервера"),
    ("addServer.add", "Готово"),
];

/// Thread-safe, `Clone`-able lazy cache for a computed boolean (`0 = unset, 1 = false, 2 = true`).
#[derive(Debug)]
struct CachedUnicodeFlag(AtomicU8);

impl CachedUnicodeFlag {
    #[inline]
    const fn unset() -> Self {
        Self(AtomicU8::new(0))
    }

    #[inline]
    fn get(&self) -> Option<bool> {
        match self.0.load(Ordering::Relaxed) {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        }
    }

    #[inline]
    fn set(&self, val: bool) {
        self.0.store(if val { 2 } else { 1 }, Ordering::Relaxed);
    }

    #[inline]
    fn invalidate(&mut self) {
        *self.0.get_mut() = 0;
    }
}

impl Clone for CachedUnicodeFlag {
    fn clone(&self) -> Self {
        Self(AtomicU8::new(self.0.load(Ordering::Relaxed)))
    }
}

/// Vanilla 1.8.9 `LanguageManager` + `Locale` + `I18n` localization store.
#[derive(Clone, Debug)]
pub struct I18n {
    active_lang: String,
    bidirectional: bool,
    translations: HashMap<String, String>,
    cached_unicode: CachedUnicodeFlag,
}

impl Default for I18n {
    fn default() -> Self {
        Self::new()
    }
}

impl I18n {
    /// Create a new `en_US` localization table pre-populated with built-in core UI fallbacks.
    pub fn new() -> Self {
        let mut i18n = Self {
            active_lang: "en_US".to_owned(),
            bidirectional: false,
            translations: HashMap::with_capacity(BUILTIN_EN_US.len()),
            cached_unicode: CachedUnicodeFlag::unset(),
        };
        i18n.insert_builtin_table(BUILTIN_EN_US);
        i18n
    }

    /// Create a completely empty localization table with no pre-loaded fallback entries.
    pub fn empty() -> Self {
        Self {
            active_lang: "en_US".to_owned(),
            bidirectional: false,
            translations: HashMap::new(),
            cached_unicode: CachedUnicodeFlag::unset(),
        }
    }

    /// Load localization from a Minecraft 1.8.9 `.jar` / `client.zip` archive, automatically
    /// discovering a sibling or `.local/assets` index (`indexes/1.8.json` + `objects/<h[0..2]>/<h>`)
    /// for the 74 non-English vanilla 1.8.9 `.lang` files that Mojang ships outside `client.zip`.
    ///
    /// Always loads `en_US.lang` first as the base fallback, then overlays `<lang_code>.lang`
    /// (case-insensitive filename matching so both `ru_RU.lang` and `ru_ru.lang` work). If neither
    /// the archive nor the asset index provides `<lang_code>.lang`, gracefully falls back to the
    /// built-in tables while preserving English for any missing keys.
    pub fn load_from_jar(jar_path: &Path, lang_code: &str) -> Self {
        Self::load_language(jar_path, None, None, lang_code)
    }

    /// Load localization for `lang_code` from a vanilla 1.8.9 `.jar` / `client.zip`, an optional
    /// Mojang `assets` directory (`indexes/1.8.json` + `objects/<hash[0..2]>/<hash>`), and an
    /// optional [`ResourcePackStack`] overlay.
    ///
    /// Strict layering priority order (lowest -> highest, matching vanilla 1.8.9 `LanguageManager` / `Locale`):
    /// 1. Built-in core `en_US` fallbacks
    /// 2. `en_US.lang` strictly layered: vanilla `jar_path` (or `stack.base()` if `jar_path` is
    ///    unreadable) -> `assets_dir` (or auto-discovered `.local/assets`) -> non-vanilla active
    ///    overlay packs in `pack_stack` lowest-to-highest (never re-parsing `jar_path` over `assets_dir`)
    /// 3. For non-`en_US` locales: `<lang_code>.lang` (case-insensitive) in the same strict order
    ///    (`jar_path` -> `assets_dir` -> non-vanilla active overlay packs lowest-to-highest).
    ///    Falls back to built-in locale tables only when none of those sources provided `<lang_code>.lang`.
    pub fn load_language(
        jar_path: &Path,
        assets_dir: Option<&Path>,
        pack_stack: Option<&ResourcePackStack>,
        lang_code: &str,
    ) -> Self {
        let canonical_lang = canonical_lang_code(lang_code);
        let mut i18n = Self::new();
        i18n.active_lang = canonical_lang.clone();

        let discovered_assets;
        let resolved_assets_dir = match assets_dir {
            Some(dir) => Some(dir),
            None => {
                discovered_assets = discover_assets_dir(jar_path);
                discovered_assets.as_deref()
            }
        };

        i18n.bidirectional = resolve_bidirectional(&canonical_lang, pack_stack, resolved_assets_dir);

        let mut archive = File::open(jar_path)
            .ok()
            .and_then(|file| ZipArchive::new(file).ok());

        let stack_domains = pack_stack.map(|stack| {
            let mut domains = stack.resource_domains();
            domains.insert("minecraft".to_owned());
            domains
        });

        // Pass 1: Load en_US.lang base fallback strictly:
        //   vanilla `jar_path` -> `assets_dir` -> non-vanilla active overlay packs lowest-to-highest.
        if let Some(ref mut zip) = archive {
            let en_entries = find_zip_lang_entries(zip, "en_US");
            for entry_name in en_entries {
                if let Some(text) = read_zip_entry_utf8(zip, &entry_name) {
                    i18n.load_from_str(&text);
                }
            }
        } else if let (Some(stack), Some(domains)) = (pack_stack, stack_domains.as_ref()) {
            load_lang_from_single_pack(&mut i18n, stack.base(), domains, "en_US");
        }
        if let Some(dir) = resolved_assets_dir {
            load_lang_from_asset_index(&mut i18n, dir, "en_US");
        }
        if let (Some(stack), Some(domains)) = (pack_stack, stack_domains.as_ref()) {
            load_lang_from_overlays(&mut i18n, stack, domains, "en_US");
        }

        // Pass 2: Overlay target locale if different from en_US (same strict layering).
        if !canonical_lang.eq_ignore_ascii_case("en_US") {
            let mut loaded_any = false;

            if let Some(ref mut zip) = archive {
                let target_entries = find_zip_lang_entries(zip, &canonical_lang);
                for entry_name in target_entries {
                    if let Some(text) = read_zip_entry_utf8(zip, &entry_name) {
                        i18n.load_from_str(&text);
                        loaded_any = true;
                    }
                }
            } else if let (Some(stack), Some(domains)) = (pack_stack, stack_domains.as_ref()) {
                if load_lang_from_single_pack(&mut i18n, stack.base(), domains, &canonical_lang) {
                    loaded_any = true;
                }
            }

            if let Some(dir) = resolved_assets_dir {
                if load_lang_from_asset_index(&mut i18n, dir, &canonical_lang) {
                    loaded_any = true;
                }
            }

            if let (Some(stack), Some(domains)) = (pack_stack, stack_domains.as_ref()) {
                if load_lang_from_overlays(&mut i18n, stack, domains, &canonical_lang) {
                    loaded_any = true;
                }
            }

            if !loaded_any {
                i18n.apply_builtin_overlay(&canonical_lang);
            }
        }

        i18n
    }

    /// Load localization from a [`ResourcePackStack`] following vanilla 1.8.9
    /// `Locale.loadLocaleDataFiles` priority order.
    ///
    /// Loads `en_US.lang` across all packs from lowest priority (vanilla base) to highest priority
    /// (top user overlay), then overlays `<lang_code>.lang` (case-insensitive filename matching)
    /// across all packs in the same lowest-to-highest order. Missing keys always fall back to
    /// English.
    pub fn load_from_pack_stack(stack: &ResourcePackStack, lang_code: &str) -> Self {
        let canonical_lang = canonical_lang_code(lang_code);
        let mut i18n = Self::new();
        i18n.active_lang = canonical_lang.clone();
        i18n.bidirectional = resolve_bidirectional(&canonical_lang, Some(stack), None);

        let mut domains = stack.resource_domains();
        domains.insert("minecraft".to_owned());

        // Pass 1: Base en_US.lang across all packs (lowest -> highest priority).
        load_lang_from_stack(&mut i18n, stack, &domains, "en_US");

        // Pass 2: Target locale across all packs (lowest -> highest priority).
        if !canonical_lang.eq_ignore_ascii_case("en_US") {
            let loaded_any = load_lang_from_stack(&mut i18n, stack, &domains, &canonical_lang);
            if !loaded_any {
                i18n.apply_builtin_overlay(&canonical_lang);
            }
        }

        i18n
    }

    /// Parse Minecraft `.lang` text (`key=value` lines) and merge into this table.
    ///
    /// Ignores empty lines and `#` comment lines, strips an optional leading UTF-8 BOM,
    /// normalizes numeric format placeholders (`%(\d+\$)?[\d\.]*[df]` -> `%$1s`, matching
    /// `Locale.java:18, 81`), and overwrites existing keys so higher-priority locales/packs
    /// override base entries.
    pub fn load_from_str(&mut self, lang_text: &str) {
        let clean = lang_text.strip_prefix('\u{FEFF}').unwrap_or(lang_text);
        for raw_line in clean.lines() {
            let line = raw_line.trim_end_matches('\r');
            let trimmed = line.trim_start();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                let key = key.trim();
                if !key.is_empty() {
                    self.translations
                        .insert(key.to_owned(), normalize_locale_format(value));
                }
            }
        }
        self.cached_unicode.invalidate();
    }

    /// Translate `key`, returning the localized string or `key` itself if missing.
    pub fn translate<'a>(&'a self, key: &'a str) -> &'a str {
        self.translations
            .get(key)
            .map(String::as_str)
            .unwrap_or(key)
    }

    /// Translate and format `key` with `args`, matching vanilla 1.8.9 `Locale.formatMessage`.
    ///
    /// Supports:
    /// - Sequential placeholders: `%s`, `%d`, `%f` (and precision variants like `%.2f`)
    /// - Positional 1-based placeholders: `%1$s`, `%2$s`, `%1$d`, `%2$d`, etc.
    /// - Escaped percent sign: `%%` -> `%`
    /// - Safe fallback on malformed/trailing `%` or out-of-range argument indices (never panics).
    pub fn format(&self, key: &str, args: &[&str]) -> String {
        let pattern = self.translate(key);
        format_vanilla_message(pattern, args)
    }

    /// Returns `true` if `key` exists in the loaded translation table.
    pub fn has_key(&self, key: &str) -> bool {
        self.translations.contains_key(key)
    }

    /// Number of loaded translation entries.
    pub fn len(&self) -> usize {
        self.translations.len()
    }

    /// Returns `true` if the translation table contains no entries.
    pub fn is_empty(&self) -> bool {
        self.translations.is_empty()
    }

    /// Currently active locale code (e.g. `"en_US"`, `"ru_RU"`).
    pub fn active_lang(&self) -> &str {
        &self.active_lang
    }

    /// Returns `true` if the active language is right-to-left / bidirectional (`ar_SA`, `fa_IR`,
    /// `he_IL`, or custom pack-declared `"bidirectional": true`).
    pub fn is_bidirectional(&self) -> bool {
        self.bidirectional
            || find_language(&self.active_lang).is_some_and(|info| info.bidirectional)
    }

    /// Exact port of vanilla 1.8.9 `Locale.checkUnicode()` (`Locale.java:43-61`):
    /// returns `true` when strictly more than 10% (`> 0.1`) of UTF-16 code units across all
    /// loaded translation values have codepoint `>= 256`.
    pub fn check_unicode(&self) -> bool {
        if let Some(cached) = self.cached_unicode.get() {
            return cached;
        }
        let mut non_latin1: u64 = 0;
        let mut total: u64 = 0;
        for val in self.translations.values() {
            for unit in val.encode_utf16() {
                total += 1;
                if unit >= 256 {
                    non_latin1 += 1;
                }
            }
        }
        let result = total != 0 && non_latin1.saturating_mul(10) > total;
        self.cached_unicode.set(result);
        result
    }

    /// Alias for [`Self::check_unicode`] matching `Locale.isUnicode()`.
    pub fn is_unicode(&self) -> bool {
        self.check_unicode()
    }

    /// Borrow the full loaded `key -> localized text` translation table.
    pub fn entries(&self) -> &HashMap<String, String> {
        &self.translations
    }

    fn insert_builtin_table(&mut self, table: &[(&str, &str)]) {
        for &(k, v) in table {
            self.translations
                .insert(k.to_owned(), normalize_locale_format(v));
        }
        self.cached_unicode.invalidate();
    }

    fn apply_builtin_overlay(&mut self, lang_code: &str) {
        if lang_code.eq_ignore_ascii_case("ru_RU") {
            self.insert_builtin_table(BUILTIN_RU_RU);
        }
    }
}

/// Vanilla 1.8.9 `Locale.java:18, 81` format placeholder normalization:
/// replaces every `%(\d+\$)?[\d\.]*[df]` specifier with `%$1s`.
pub fn normalize_locale_format(value: &str) -> String {
    if !value.contains('%') {
        return value.to_owned();
    }
    let bytes = value.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0usize;

    while i < len {
        if bytes[i] != b'%' {
            let start = i;
            i += 1;
            while i < len && bytes[i] != b'%' {
                i += 1;
            }
            out.push_str(&value[start..i]);
            continue;
        }

        let mut cursor = i + 1;
        let digit_start = cursor;
        while cursor < len && bytes[cursor].is_ascii_digit() {
            cursor += 1;
        }

        let group1: Option<&str> =
            if cursor > digit_start && cursor < len && bytes[cursor] == b'$' {
                let g = &value[digit_start..=cursor];
                cursor += 1;
                Some(g)
            } else {
                cursor = i + 1;
                None
            };

        while cursor < len && (bytes[cursor].is_ascii_digit() || bytes[cursor] == b'.') {
            cursor += 1;
        }

        if cursor < len && matches!(bytes[cursor], b'd' | b'f') {
            out.push('%');
            if let Some(g) = group1 {
                out.push_str(g);
            }
            out.push('s');
            i = cursor + 1;
        } else {
            out.push('%');
            i += 1;
        }
    }

    out
}

fn resolve_bidirectional(
    lang_code: &str,
    pack_stack: Option<&ResourcePackStack>,
    assets_dir: Option<&Path>,
) -> bool {
    if let Some(stack) = pack_stack
        && let Some(info) = discover_languages_with_assets_dir(stack, assets_dir)
            .into_iter()
            .find(|l| l.code.eq_ignore_ascii_case(lang_code))
    {
        return info.bidirectional;
    }
    find_language(lang_code).is_some_and(|info| info.bidirectional)
}

fn canonical_lang_code(lang_code: &str) -> String {
    let trimmed = lang_code.trim();
    if trimmed.is_empty() {
        return "en_US".to_owned();
    }
    if let Some(info) = find_language(trimmed) {
        info.code.as_ref().to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn lang_filename_matches(path: &str, lang_code: &str) -> bool {
    let norm = path.replace('\\', "/");
    let Some(filename) = norm.rsplit('/').next() else {
        return false;
    };
    let expected = format!("{lang_code}.lang");
    filename.eq_ignore_ascii_case(&expected)
}

fn is_lang_asset_entry(path: &str, lang_code: &str) -> bool {
    let norm = path.replace('\\', "/");
    let Some(rest) = norm.strip_prefix("assets/") else {
        return false;
    };
    let Some((_domain, sub)) = rest.split_once('/') else {
        return false;
    };
    let Some(file) = sub.strip_prefix("lang/") else {
        return false;
    };
    !file.contains('/') && lang_filename_matches(file, lang_code)
}

fn find_zip_lang_entries(archive: &ZipArchive<File>, lang_code: &str) -> Vec<String> {
    let mut minecraft_entries = Vec::new();
    let mut other_entries = Vec::new();

    for i in 0..archive.len() {
        if let Some(Ok(name)) = archive.name_for_index(i) {
            if is_lang_asset_entry(&name, lang_code) {
                let norm = name.replace('\\', "/");
                if norm.starts_with("assets/minecraft/lang/") {
                    minecraft_entries.push(name.into_owned());
                } else {
                    other_entries.push(name.into_owned());
                }
            }
        }
    }

    minecraft_entries.sort();
    other_entries.sort();
    minecraft_entries.extend(other_entries);
    minecraft_entries
}

fn read_zip_entry_utf8(archive: &mut ZipArchive<File>, entry_name: &str) -> Option<String> {
    let mut entry = archive.by_name(entry_name).ok()?;
    let mut bytes = Vec::with_capacity(entry.size() as usize);
    entry.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

#[derive(Deserialize)]
struct AssetIndexFile {
    #[serde(default)]
    objects: HashMap<String, AssetIndexObject>,
}

#[derive(Deserialize)]
struct AssetIndexObject {
    hash: String,
}

/// Discover a Mojang `assets` directory (containing `indexes/1.8.json` or another index JSON)
/// relative to `jar_path` (e.g. `<jar_dir>/.local/assets`, `<jar_dir>/assets`,
/// `<jar_dir>/../assets`, or `.local/assets` when `jar_path` is a bare relative filename).
pub fn discover_assets_dir(jar_path: &Path) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(parent) = jar_path.parent() {
        if !parent.as_os_str().is_empty() {
            candidates.push(parent.join(".local").join("assets"));
            candidates.push(parent.join("assets"));
            if let Some(grandparent) = parent.parent() {
                if !grandparent.as_os_str().is_empty() {
                    candidates.push(grandparent.join(".local").join("assets"));
                    candidates.push(grandparent.join("assets"));
                }
            }
        } else if jar_path.exists() {
            candidates.push(PathBuf::from(".local").join("assets"));
            candidates.push(PathBuf::from("assets"));
        }
    }

    candidates
        .into_iter()
        .find(|dir| find_asset_index_json(dir).is_some())
}

fn find_asset_index_json(assets_dir: &Path) -> Option<PathBuf> {
    let indexes_dir = assets_dir.join("indexes");
    let preferred = indexes_dir.join("1.8.json");
    if preferred.is_file() {
        return Some(preferred);
    }
    let mut json_files: Vec<PathBuf> = std::fs::read_dir(&indexes_dir)
        .ok()?
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        })
        .collect();
    json_files.sort();
    json_files.into_iter().next()
}

fn is_index_lang_key(key: &str, lang_code: &str) -> bool {
    let norm = key.replace('\\', "/");
    let rest = norm.strip_prefix("assets/").unwrap_or(&norm);
    let Some((_domain, sub)) = rest.split_once('/') else {
        return false;
    };
    let Some(file) = sub.strip_prefix("lang/") else {
        return false;
    };
    !file.contains('/') && lang_filename_matches(file, lang_code)
}

/// Look up all `(asset_key, sha1_hash)` entries for `lang_code` (case-insensitive) inside a
/// Mojang asset index JSON file (e.g. `.local/assets/indexes/1.8.json`), ordering
/// `minecraft/lang/...` before secondary domains such as `realms/lang/...`.
pub fn find_lang_objects_in_index(index_path: &Path, lang_code: &str) -> Vec<(String, String)> {
    let Ok(bytes) = std::fs::read(index_path) else {
        return Vec::new();
    };
    let Ok(index) = serde_json::from_slice::<AssetIndexFile>(&bytes) else {
        return Vec::new();
    };

    let mut minecraft_matches = Vec::new();
    let mut other_matches = Vec::new();

    for (key, obj) in index.objects {
        if is_index_lang_key(&key, lang_code) {
            let norm = key.replace('\\', "/");
            let rest = norm.strip_prefix("assets/").unwrap_or(&norm);
            if rest.starts_with("minecraft/lang/") {
                minecraft_matches.push((key, obj.hash));
            } else {
                other_matches.push((key, obj.hash));
            }
        }
    }

    minecraft_matches.sort_by(|a, b| a.0.cmp(&b.0));
    other_matches.sort_by(|a, b| a.0.cmp(&b.0));
    minecraft_matches.extend(other_matches);
    minecraft_matches
}

fn load_lang_from_asset_index(i18n: &mut I18n, assets_dir: &Path, lang_code: &str) -> bool {
    let Some(index_path) = find_asset_index_json(assets_dir) else {
        return false;
    };
    let matches = find_lang_objects_in_index(&index_path, lang_code);
    if matches.is_empty() {
        return false;
    }

    let objects_dir = assets_dir.join("objects");
    let mut loaded_any = false;
    for (_key, hash) in matches {
        if hash.len() < 2 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let obj_path = objects_dir.join(&hash[..2]).join(&hash);
        if let Ok(bytes) = std::fs::read(&obj_path) {
            let text = String::from_utf8_lossy(&bytes);
            i18n.load_from_str(&text);
            loaded_any = true;
        }
    }

    loaded_any
}

fn load_lang_from_single_pack(
    i18n: &mut I18n,
    pack: &ResourcePackSource,
    domains: &std::collections::BTreeSet<String>,
    lang_code: &str,
) -> bool {
    let mut loaded_any = false;
    for domain in domains {
        let prefix = format!("assets/{domain}/lang/");
        for entry in pack.list_entries(&prefix) {
            let rel = entry.strip_prefix(&prefix).unwrap_or("");
            if !rel.contains('/') && lang_filename_matches(rel, lang_code) {
                if let Some(bytes) = pack.read_entry(&entry) {
                    let text = String::from_utf8_lossy(&bytes);
                    i18n.load_from_str(&text);
                    loaded_any = true;
                }
            }
        }
    }
    loaded_any
}

fn load_lang_from_overlays(
    i18n: &mut I18n,
    stack: &ResourcePackStack,
    domains: &std::collections::BTreeSet<String>,
    lang_code: &str,
) -> bool {
    let mut loaded_any = false;
    for domain in domains {
        let prefix = format!("assets/{domain}/lang/");
        for pack in stack.overlays().iter().rev() {
            for entry in pack.list_entries(&prefix) {
                let rel = entry.strip_prefix(&prefix).unwrap_or("");
                if !rel.contains('/') && lang_filename_matches(rel, lang_code) {
                    if let Some(bytes) = pack.read_entry(&entry) {
                        let text = String::from_utf8_lossy(&bytes);
                        i18n.load_from_str(&text);
                        loaded_any = true;
                    }
                }
            }
        }
    }
    loaded_any
}

fn load_lang_from_stack(
    i18n: &mut I18n,
    stack: &ResourcePackStack,
    domains: &std::collections::BTreeSet<String>,
    lang_code: &str,
) -> bool {
    let mut loaded_any = false;
    for domain in domains {
        let prefix = format!("assets/{domain}/lang/");
        for pack in stack.iter_lowest_to_highest() {
            for entry in pack.list_entries(&prefix) {
                let rel = entry.strip_prefix(&prefix).unwrap_or("");
                if !rel.contains('/') && lang_filename_matches(rel, lang_code) {
                    if let Some(bytes) = pack.read_entry(&entry) {
                        let text = String::from_utf8_lossy(&bytes);
                        i18n.load_from_str(&text);
                        loaded_any = true;
                    }
                }
            }
        }
    }
    loaded_any
}

/// Vanilla 1.8.9 `Locale.formatMessage` / Java `Formatter` subset formatter.
///
/// Exact semantics for `%s`, `%d`, `%f`, `%<n>$s`, `%<n>$d`, `%<n>$f`, optional numeric
/// width/precision (e.g. `%.2f`), and `%%`. Positional specifiers do NOT advance the
/// sequential argument index, matching Java `String.format` and Minecraft's
/// `translation.test.complex`.
fn format_vanilla_message(pattern: &str, args: &[&str]) -> String {
    if !pattern.contains('%') {
        return pattern.to_owned();
    }

    let bytes = pattern.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(pattern.len() + args.len() * 8);
    let mut i = 0usize;
    let mut seq_idx = 0usize;

    while i < len {
        if bytes[i] != b'%' {
            // Advance by full UTF-8 char.
            let ch = pattern[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }

        // Trailing '%' at end of string -> literal '%'.
        if i + 1 >= len {
            out.push('%');
            break;
        }

        // Escaped '%%' -> literal '%'.
        if bytes[i + 1] == b'%' {
            out.push('%');
            i += 2;
            continue;
        }

        // Try to parse optional positional index (`<digits>$`), optional width/precision (`[0-9.]*`),
        // and conversion specifier (`s`, `d`, `f`).
        let mut cursor = i + 1;
        let digit_start = cursor;
        while cursor < len && bytes[cursor].is_ascii_digit() {
            cursor += 1;
        }

        let explicit_pos: Option<usize> =
            if cursor > digit_start && cursor < len && bytes[cursor] == b'$' {
                let parsed = pattern[digit_start..cursor].parse::<usize>().ok();
                cursor += 1; // consume '$'
                parsed
            } else {
                // Not positional; rewind to scan optional width/precision digits.
                cursor = i + 1;
                None
            };

        // Optional width / precision (e.g. `02`, `.2`, `4.1`) as allowed by vanilla Locale regex.
        while cursor < len && (bytes[cursor].is_ascii_digit() || bytes[cursor] == b'.') {
            cursor += 1;
        }

        if cursor < len && matches!(bytes[cursor], b's' | b'd' | b'f') {
            let token_end = cursor + 1;
            let resolved = match explicit_pos {
                Some(pos_1based) => pos_1based.checked_sub(1).and_then(|idx| args.get(idx)),
                None => {
                    let idx = seq_idx;
                    seq_idx += 1;
                    args.get(idx)
                }
            };

            if let Some(arg) = resolved {
                out.push_str(arg);
            } else {
                // Out-of-bounds argument index -> preserve original specifier without panicking.
                out.push_str(&pattern[i..token_end]);
            }
            i = token_end;
        } else {
            // Invalid specifier (e.g. "hi %  s") -> emit literal '%' and continue.
            out.push('%');
            i += 1;
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::path::PathBuf;

    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    use crate::resource_packs::ResourcePackSource;

    use super::*;

    fn build_zip_bytes(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut writer = ZipWriter::new(std::io::Cursor::new(&mut buf));
            let opts = SimpleFileOptions::default();
            for &(path, content) in entries {
                writer.start_file(path, opts).unwrap();
                writer.write_all(content.as_bytes()).unwrap();
            }
            writer.finish().unwrap();
        }
        buf
    }

    fn temp_jar_path(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "valkyria_i18n_test_{tag}_{}_{}.jar",
            std::process::id(),
            nanos
        ))
    }

    #[test]
    fn parses_lang_str_ignoring_comments_blanks_and_bom() {
        let mut i18n = I18n::empty();
        i18n.load_from_str(
            "\u{FEFF}# Vanilla comment\r\n\
             \r\n\
               # Indented comment\n\
             gui.done=Done\r\n\
             expr.eq=a=b=c\n\
             malformed_line_without_equals\n\
             =missing_key\n",
        );

        assert_eq!(i18n.len(), 2);
        assert!(i18n.has_key("gui.done"));
        assert!(!i18n.has_key("gui.cancel"));
        assert_eq!(i18n.translate("gui.done"), "Done");
        assert_eq!(i18n.translate("expr.eq"), "a=b=c");
        assert_eq!(i18n.translate("missing.key"), "missing.key");
    }

    #[test]
    fn formats_vanilla_message_specifiers_and_edge_cases() {
        let mut i18n = I18n::empty();
        i18n.load_from_str(
            "translation.test.none=Hello, world!\n\
             translation.test.complex=Prefix, %s%2$s again %s and %1$s lastly %s and also %1$s again!\n\
             translation.test.escape=%%s %%%s %%%%s %%%%%s\n\
             translation.test.invalid=hi %\n\
             translation.test.invalid2=hi %  s\n\
             container.repair.cost=Enchantment Cost: %1$d\n\
             multiplayer.player.joined=%s joined the game\n\
             stats.pct=Progress: %d%%\n",
        );

        assert_eq!(i18n.format("translation.test.none", &[]), "Hello, world!");
        assert_eq!(
            i18n.format("translation.test.complex", &["a", "b", "c", "d"]),
            "Prefix, ab again b and a lastly c and also a again!"
        );
        assert_eq!(
            i18n.format("translation.test.escape", &["4", "5"]),
            "%s %4 %%s %%5"
        );
        assert_eq!(i18n.format("translation.test.invalid", &[]), "hi %");
        assert_eq!(i18n.format("translation.test.invalid2", &["x"]), "hi %  s");
        assert_eq!(
            i18n.format("container.repair.cost", &["17"]),
            "Enchantment Cost: 17"
        );
        assert_eq!(
            i18n.format("multiplayer.player.joined", &["Steve"]),
            "Steve joined the game"
        );
        assert_eq!(i18n.format("stats.pct", &["75"]), "Progress: 75%");
        // Missing arg never panics and preserves placeholder
        assert_eq!(
            i18n.format("multiplayer.player.joined", &[]),
            "%s joined the game"
        );
        // Missing key formats the key itself safely
        assert_eq!(i18n.format("unknown.key", &["arg"]), "unknown.key");
    }

    #[test]
    fn loads_jar_with_case_insensitive_ru_overlay_and_english_fallback() {
        let jar_path = temp_jar_path("ru_overlay");
        let bytes = build_zip_bytes(&[
            (
                "assets/minecraft/lang/en_US.lang",
                "menu.singleplayer=Singleplayer\n\
                 menu.multiplayer=Multiplayer\n\
                 item.swordDiamond.name=Diamond Sword\n",
            ),
            (
                // Deliberately lowercase filename to verify case-insensitive matching!
                "assets/minecraft/lang/ru_ru.lang",
                "menu.singleplayer=Одиночная игра\n\
                 menu.multiplayer=Сетевая игра\n",
            ),
        ]);
        std::fs::write(&jar_path, bytes).expect("write temp jar");

        let i18n = I18n::load_from_jar(&jar_path, "ru_RU");
        assert_eq!(i18n.active_lang(), "ru_RU");
        assert_eq!(i18n.translate("menu.singleplayer"), "Одиночная игра");
        assert_eq!(i18n.translate("menu.multiplayer"), "Сетевая игра");
        // Key omitted from ru_ru.lang cleanly falls back to en_US.lang!
        assert_eq!(i18n.translate("item.swordDiamond.name"), "Diamond Sword");

        let _ = std::fs::remove_file(&jar_path);
    }

    #[test]
    fn loads_from_pack_stack_respecting_priority_and_fallback() {
        let base_bytes = build_zip_bytes(&[
            (
                "assets/minecraft/lang/en_US.lang",
                "menu.singleplayer=Vanilla SP\n\
                 menu.options=Vanilla Options\n\
                 tile.stone.name=Stone\n",
            ),
            (
                "assets/minecraft/lang/ru_RU.lang",
                "menu.singleplayer=Ванильная Одиночная\n\
                 tile.stone.name=Камень\n",
            ),
        ]);
        let overlay_bytes = build_zip_bytes(&[
            (
                "pack.mcmeta",
                r#"{"pack":{"pack_format":1,"description":"Custom Russian Pack"}}"#,
            ),
            (
                "assets/minecraft/lang/en_US.lang",
                "menu.options=Pack English Options\n",
            ),
            (
                "assets/minecraft/lang/ru_ru.lang",
                "menu.singleplayer=Кастомная Одиночная\n",
            ),
        ]);

        let base = ResourcePackSource::from_zip_bytes("base.jar", base_bytes).unwrap();
        let overlay = ResourcePackSource::from_zip_bytes("overlay.zip", overlay_bytes).unwrap();
        let stack = ResourcePackStack::with_overlays(base, vec![overlay]);

        let i18n = I18n::load_from_pack_stack(&stack, "ru_RU");
        assert_eq!(i18n.active_lang(), "ru_RU");
        // Overlay's ru_ru.lang overrides base's ru_RU.lang
        assert_eq!(i18n.translate("menu.singleplayer"), "Кастомная Одиночная");
        // Base's ru_RU.lang is preserved where overlay didn't override it
        assert_eq!(i18n.translate("tile.stone.name"), "Камень");
        // Missing in both ru_RU layers falls back to overlay's en_US.lang
        assert_eq!(i18n.translate("menu.options"), "Pack English Options");
    }

    #[test]
    fn builtin_fallback_works_when_jar_is_missing_and_registers_34_plus_languages() {
        assert!(supported_languages().len() >= 34);
        assert_eq!(find_language("ru_ru").unwrap().code, "ru_RU");
        assert!(find_language("ar_SA").unwrap().bidirectional);
        assert!(!find_language("en_US").unwrap().bidirectional);

        let missing = Path::new("definitely_does_not_exist_189.jar");
        let en = I18n::load_from_jar(missing, "en_US");
        assert_eq!(en.active_lang(), "en_US");
        assert_eq!(en.translate("menu.singleplayer"), "Singleplayer");
        assert_eq!(en.translate("options.title"), "Options");
        assert_eq!(en.translate("gui.done"), "Done");
        assert_eq!(en.translate("selectWorld.title"), "Select World");
        assert_eq!(en.translate("multiplayer.title"), "Play Multiplayer");

        let ru = I18n::load_from_jar(missing, "ru_RU");
        assert_eq!(ru.active_lang(), "ru_RU");
        assert_eq!(ru.translate("menu.singleplayer"), "Одиночная игра");
        assert_eq!(ru.translate("options.title"), "Настройки");
        assert_eq!(ru.translate("gui.done"), "Готово");
        assert_eq!(ru.translate("selectWorld.title"), "Выбор мира");
        assert_eq!(ru.translate("multiplayer.title"), "Сетевая игра");
        assert_eq!(
            ru.format("multiplayer.player.joined", &["Alex"]),
            "Alex присоединился к игре"
        );
    }

    #[test]
    fn loads_real_vanilla_189_client_zip_en_us_and_ru_ru_fallback() {
        let jar_path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
        if !jar_path.exists() {
            eprintln!("skipping real client.zip i18n test: client.zip not found");
            return;
        }

        let en = I18n::load_from_jar(jar_path, "en_US");
        assert_eq!(en.active_lang(), "en_US");
        assert!(
            en.len() > 2400,
            "expected 2400+ vanilla 1.8.9 en_US keys, got {}",
            en.len()
        );
        assert_eq!(en.translate("menu.singleplayer"), "Singleplayer");
        assert_eq!(en.translate("item.swordDiamond.name"), "Diamond Sword");
        assert_eq!(
            en.format("translation.test.complex", &["1", "2", "3"]),
            "Prefix, 12 again 2 and 1 lastly 3 and also 1 again!"
        );
        assert_eq!(
            en.format("book.pageIndicator", &["3", "12"]),
            "Page 3 of 12"
        );

        // Vanilla 1.8.9 jar ships en_US.lang only: requesting ru_RU loads full Russian from
        // `.local/assets/objects/` if present, otherwise falls back to built-in Russian UI + en_US.
        let ru = I18n::load_from_jar(jar_path, "ru_RU");
        assert_eq!(ru.active_lang(), "ru_RU");
        assert_eq!(ru.translate("menu.singleplayer"), "Одиночная игра");
        assert!(ru.len() > 2400);
    }

    #[test]
    fn loads_locale_from_asset_index_objects_with_case_insensitive_match_and_pack_override() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!(
            "valkyria_i18n_assets_idx_{}_{}",
            std::process::id(),
            nanos
        ));
        let assets_dir = root.join(".local").join("assets");
        let indexes_dir = assets_dir.join("indexes");
        let ru_hash = "dfb8059176413255e670b9cc82ad1f62ab5bd057";
        let de_hash = "0980bf808e738eeac691559f771e68bbd23c6d98";
        std::fs::create_dir_all(&indexes_dir).unwrap();
        std::fs::create_dir_all(assets_dir.join("objects").join(&ru_hash[..2])).unwrap();
        std::fs::create_dir_all(assets_dir.join("objects").join(&de_hash[..2])).unwrap();

        // Client jar ships ONLY en_US.lang (matching real 1.8.9.jar / client.zip).
        let jar_path = root.join("client.zip");
        let jar_bytes = build_zip_bytes(&[(
            "assets/minecraft/lang/en_US.lang",
            "menu.singleplayer=Singleplayer\n\
             item.swordDiamond.name=Diamond Sword\n\
             en.only.fallback=English Fallback Value\n",
        )]);
        std::fs::write(&jar_path, &jar_bytes).unwrap();

        // Build a realistic 2,100+ entry Russian .lang blob stored under objects/df/<hash>.
        let mut ru_lang = String::from(
            "menu.singleplayer=Одиночная игра\n\
             item.swordDiamond.name=Алмазный меч\n",
        );
        for i in 0..2100 {
            ru_lang.push_str(&format!("tile.mock_{i}.name=Блок {i}\n"));
        }
        std::fs::write(
            assets_dir.join("objects").join(&ru_hash[..2]).join(ru_hash),
            &ru_lang,
        )
        .unwrap();
        std::fs::write(
            assets_dir.join("objects").join(&de_hash[..2]).join(de_hash),
            "menu.singleplayer=Einzelspieler\nitem.swordDiamond.name=Diamantschwert\n",
        )
        .unwrap();

        // Use lowercase `ru_ru.lang` and mixed-case `de_DE.lang` to test case-insensitive matching.
        let index_json = format!(
            r#"{{
                "objects": {{
                    "minecraft/lang/ru_ru.lang": {{ "hash": "{ru_hash}", "size": {} }},
                    "minecraft/lang/de_DE.lang": {{ "hash": "{de_hash}", "size": 64 }}
                }}
            }}"#,
            ru_lang.len()
        );
        std::fs::write(indexes_dir.join("1.8.json"), index_json).unwrap();

        // 1. Auto-discovery via `load_from_jar` finds `<jar_dir>/.local/assets` automatically.
        let ru = I18n::load_from_jar(&jar_path, "ru_RU");
        assert_eq!(ru.active_lang(), "ru_RU");
        assert!(
            ru.len() >= 2100,
            "expected 2,100+ translations loaded from asset index, got {}",
            ru.len()
        );
        assert_eq!(ru.translate("item.swordDiamond.name"), "Алмазный меч");
        assert_eq!(ru.translate("en.only.fallback"), "English Fallback Value");

        // 2. German locale resolves cleanly from the same asset index.
        let de = I18n::load_language(&jar_path, Some(&assets_dir), None, "de_de");
        assert_eq!(de.active_lang(), "de_DE");
        assert_eq!(de.translate("item.swordDiamond.name"), "Diamantschwert");
        assert_eq!(de.translate("en.only.fallback"), "English Fallback Value");

        // 3. Resource pack overlay overrides asset-index Russian entries.
        let base_pack = ResourcePackSource::from_zip_bytes("base.jar", jar_bytes).unwrap();
        let overlay_bytes = build_zip_bytes(&[(
            "assets/minecraft/lang/ru_RU.lang",
            "item.swordDiamond.name=Кастомный Алмазный Меч\n",
        )]);
        let overlay_pack =
            ResourcePackSource::from_zip_bytes("custom_ru.zip", overlay_bytes).unwrap();
        let stack = ResourcePackStack::with_overlays(base_pack, vec![overlay_pack]);

        let ru_pack = I18n::load_language(&jar_path, Some(&assets_dir), Some(&stack), "ru_RU");
        assert!(ru_pack.len() >= 2100);
        assert_eq!(
            ru_pack.translate("item.swordDiamond.name"),
            "Кастомный Алмазный Меч"
        );
        assert_eq!(ru_pack.translate("tile.mock_42.name"), "Блок 42");
        assert_eq!(
            ru_pack.translate("en.only.fallback"),
            "English Fallback Value"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_real_local_asset_index_1_8_json_for_vanilla_locales() {
        let jar_path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
        let assets_dir =
            Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.local/assets"));
        let index_path = assets_dir.join("indexes").join("1.8.json");
        if !index_path.is_file() {
            return;
        }

        // Verify auto-discovery from real client.zip finds `.local/assets`.
        if jar_path.is_file() {
            let discovered = discover_assets_dir(jar_path);
            assert_eq!(discovered.as_deref(), Some(assets_dir));
        }

        // Verify real 1.8.json resolves hashes for Russian, Ukrainian, and German case-insensitively.
        let ru_matches = find_lang_objects_in_index(&index_path, "ru_ru");
        assert!(
            ru_matches.iter().any(|(k, _)| k.eq_ignore_ascii_case("minecraft/lang/ru_RU.lang")),
            "real 1.8.json must contain minecraft/lang/ru_RU.lang"
        );
        assert!(
            !find_lang_objects_in_index(&index_path, "uk_UA").is_empty(),
            "real 1.8.json must contain uk_UA.lang"
        );
        assert!(
            !find_lang_objects_in_index(&index_path, "de_DE").is_empty(),
            "real 1.8.json must contain de_DE.lang"
        );

        // If the Russian object blob is present on disk, verify 2,000+ real vanilla translations load!
        if let Some((_, hash)) = ru_matches.first() {
            let obj_path = assets_dir.join("objects").join(&hash[..2]).join(hash);
            if obj_path.is_file() {
                let ru = I18n::load_language(jar_path, Some(assets_dir), None, "ru_RU");
                assert!(
                    ru.len() >= 2000,
                    "expected 2,000+ real vanilla ru_RU translations, got {}",
                    ru.len()
                );
                assert_ne!(ru.translate("item.swordDiamond.name"), "Diamond Sword");
            }
        }
    }

    #[test]
    fn normalize_locale_format_and_check_unicode_match_vanilla_locale() {
        // Exact vanilla Locale.java:18, 81 `%(\d+\$)?[\d\.]*[df]` -> `%$1s`.
        assert_eq!(normalize_locale_format("Cost: %d"), "Cost: %s");
        assert_eq!(normalize_locale_format("Cost: %1$d"), "Cost: %1$s");
        assert_eq!(normalize_locale_format("Rate: %.2f / %2$04.1f"), "Rate: %s / %2$s");
        assert_eq!(normalize_locale_format("Res: %dx%d (100%%)"), "Res: %sx%s (100%%)");
        assert_eq!(normalize_locale_format("%s %1$s %%s"), "%s %1$s %%s");
        assert_eq!(normalize_locale_format("hi %  s"), "hi %  s");

        let mut i18n = I18n::empty();
        i18n.load_from_str(
            "cost=Enchantment Cost: %1$d\n\
             fps=FPS: %.2f (%d)\n",
        );
        assert_eq!(i18n.translate("cost"), "Enchantment Cost: %1$s");
        assert_eq!(i18n.translate("fps"), "FPS: %s (%s)");
        assert_eq!(i18n.format("cost", &["15"]), "Enchantment Cost: 15");
        assert_eq!(i18n.format("fps", &["60.0", "16"]), "FPS: 60.0 (16)");

        // Exact vanilla Locale.java:43-61 `checkUnicode()` (> 10% chars >= 256).
        assert!(!I18n::empty().check_unicode());
        assert!(!I18n::new().check_unicode());

        // Exactly 10% non-Latin-1 (1 of 10 chars >= 256) -> NOT strictly > 0.1 -> false.
        let mut exact_10 = I18n::empty();
        exact_10.load_from_str("k=abcdefghiД\n");
        assert!(!exact_10.check_unicode());

        // 2 of 10 chars >= 256 (20% > 10%) -> true.
        let mut over_10 = I18n::empty();
        over_10.load_from_str("k=abcdefghДЖ\n");
        assert!(over_10.check_unicode());
        assert!(over_10.is_unicode());

        // Built-in Russian fallback has well over 10% Cyrillic chars -> true.
        let ru_builtin = I18n::load_from_jar(Path::new("nonexistent_unicode_test.jar"), "ru_RU");
        assert!(ru_builtin.check_unicode());

        // Real vanilla client.zip en_US is ASCII/Latin-1 -> false.
        let jar_path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
        if jar_path.is_file() {
            let en = I18n::load_from_jar(jar_path, "en_US");
            assert!(!en.check_unicode());
        }
    }

    #[test]
    fn load_language_strictly_layers_jar_then_assets_dir_then_overlays_without_double_parse() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!(
            "valkyria_i18n_layering_{}_{}",
            std::process::id(),
            nanos
        ));
        let assets_dir = root.join(".local").join("assets");
        let indexes_dir = assets_dir.join("indexes");
        let en_hash = "1111111111111111111111111111111111111111";
        let fr_hash = "2222222222222222222222222222222222222222";
        std::fs::create_dir_all(&indexes_dir).unwrap();
        std::fs::create_dir_all(assets_dir.join("objects").join("11")).unwrap();
        std::fs::create_dir_all(assets_dir.join("objects").join("22")).unwrap();

        let jar_path = root.join("client.zip");
        let jar_bytes = build_zip_bytes(&[
            (
                "assets/minecraft/lang/en_US.lang",
                "k.jar_only=FromJar\n\
                 k.assets_wins=FromJar\n\
                 k.low_wins=FromJar\n\
                 k.high_wins=FromJar\n",
            ),
            (
                "assets/minecraft/lang/fr_FR.lang",
                "fr.assets_wins=FrFromJar\n\
                 fr.overlay_wins=FrFromJar\n",
            ),
        ]);
        std::fs::write(&jar_path, &jar_bytes).unwrap();

        // Asset index overrides k.assets_wins, k.low_wins, k.high_wins AND fr.assets_wins.
        std::fs::write(
            assets_dir.join("objects").join("11").join(en_hash),
            "k.assets_wins=FromAssetsDir\n\
             k.low_wins=FromAssetsDir\n\
             k.high_wins=FromAssetsDir\n",
        )
        .unwrap();
        std::fs::write(
            assets_dir.join("objects").join("22").join(fr_hash),
            "fr.assets_wins=FrFromAssetsDir\n\
             fr.overlay_wins=FrFromAssetsDir\n",
        )
        .unwrap();
        std::fs::write(
            indexes_dir.join("1.8.json"),
            format!(
                r#"{{
                    "objects": {{
                        "minecraft/lang/en_US.lang": {{ "hash": "{en_hash}", "size": 64 }},
                        "minecraft/lang/fr_FR.lang": {{ "hash": "{fr_hash}", "size": 64 }}
                    }}
                }}"#
            ),
        )
        .unwrap();

        let base_pack = ResourcePackSource::from_zip_bytes("client.zip", jar_bytes).unwrap();
        let low_pack = ResourcePackSource::from_zip_bytes(
            "low.zip",
            build_zip_bytes(&[
                (
                    "pack.mcmeta",
                    r#"{"pack":{"pack_format":1,"description":"Low"}}"#,
                ),
                (
                    "assets/minecraft/lang/en_US.lang",
                    "k.low_wins=FromLowPack\nk.high_wins=FromLowPack\n",
                ),
                (
                    "assets/minecraft/lang/fr_FR.lang",
                    "fr.overlay_wins=FrFromLowPack\n",
                ),
            ]),
        )
        .unwrap();
        let high_pack = ResourcePackSource::from_zip_bytes(
            "high.zip",
            build_zip_bytes(&[
                (
                    "pack.mcmeta",
                    r#"{"pack":{"pack_format":1,"description":"High"}}"#,
                ),
                (
                    "assets/minecraft/lang/en_US.lang",
                    "k.high_wins=FromHighPack\n",
                ),
            ]),
        )
        .unwrap();
        let stack = ResourcePackStack::with_overlays(base_pack, vec![high_pack, low_pack]);

        let fr = I18n::load_language(&jar_path, Some(&assets_dir), Some(&stack), "fr_FR");
        // Critical regression assertions: stack.base() MUST NOT overwrite assets_dir!
        assert_eq!(fr.translate("k.jar_only"), "FromJar");
        assert_eq!(fr.translate("k.assets_wins"), "FromAssetsDir");
        assert_eq!(fr.translate("k.low_wins"), "FromLowPack");
        assert_eq!(fr.translate("k.high_wins"), "FromHighPack");
        assert_eq!(fr.translate("fr.assets_wins"), "FrFromAssetsDir");
        assert_eq!(fr.translate("fr.overlay_wins"), "FrFromLowPack");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn discover_languages_parses_pack_mcmeta_asset_index_and_custom_packs() {
        // 1. Synthetic base pack with 91 declared languages + custom overlay adding a custom RTL language.
        let mut lang_entries = Vec::with_capacity(91);
        lang_entries.push(
            r#""en_US":{"name":"English","region":"US","bidirectional":false}"#.to_owned(),
        );
        lang_entries.push(
            r#""ar_SA":{"name":"العربية","region":"العالم العربي","bidirectional":true}"#
                .to_owned(),
        );
        for i in 2..91 {
            lang_entries.push(format!(
                r#""v{i:02}_AA":{{"name":"Vanilla {i}","region":"Region {i}","bidirectional":false}}"#
            ));
        }
        let base_mcmeta = format!(
            r#"{{"pack":{{"pack_format":1,"description":"Vanilla 91"}},"language":{{{}}}}}"#,
            lang_entries.join(",")
        );
        let base_pack = ResourcePackSource::from_zip_bytes(
            "vanilla_91.jar",
            build_zip_bytes(&[("pack.mcmeta", &base_mcmeta)]),
        )
        .unwrap();
        let custom_pack = ResourcePackSource::from_zip_bytes(
            "custom_lang.zip",
            build_zip_bytes(&[(
                "pack.mcmeta",
                r#"{
                    "pack": { "pack_format": 1, "description": "Custom Langs" },
                    "language": {
                        "en_US": { "name": "Hijacked", "region": "No", "bidirectional": true },
                        "zz_RTL": { "name": "Custom RTL", "region": "Custom", "bidirectional": true }
                    }
                }"#,
            )]),
        )
        .unwrap();
        let stack = ResourcePackStack::with_overlays(base_pack, vec![custom_pack]);

        let discovered = discover_languages(&stack);
        assert_eq!(discovered.len(), 92);
        // Sorted lexicographically by code (Language.compareTo).
        assert!(discovered.windows(2).all(|w| w[0].code <= w[1].code));
        // LanguageManager.java:38: base definition of en_US is preserved over duplicate overlay entry!
        let en = discovered.iter().find(|l| l.code == "en_US").unwrap();
        assert_eq!(en.name, "English");
        assert!(!en.bidirectional);
        // Custom overlay language is added with bidirectional: true!
        let rtl = discovered.iter().find(|l| l.code == "zz_RTL").unwrap();
        assert_eq!(rtl.name, "Custom RTL");
        assert_eq!(rtl.region, "Custom");
        assert!(rtl.bidirectional);

        // 2. DefaultResourcePack asset-index `pack.mcmeta` object path (`DefaultResourcePack.java:62`).
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!(
            "valkyria_i18n_discover_idx_{}_{}",
            std::process::id(),
            nanos
        ));
        let assets_dir = root.join(".local").join("assets");
        let pm_hash = "a1ee4b8b62d984d924e14f40855c3797a4c5c18a";
        std::fs::create_dir_all(assets_dir.join("indexes")).unwrap();
        std::fs::create_dir_all(assets_dir.join("objects").join("a1")).unwrap();
        std::fs::write(
            assets_dir.join("indexes").join("1.8.json"),
            format!(r#"{{"objects":{{"pack.mcmeta":{{"hash":"{pm_hash}","size":200}}}}}}"#),
        )
        .unwrap();
        std::fs::write(
            assets_dir.join("objects").join("a1").join(pm_hash),
            &base_mcmeta,
        )
        .unwrap();

        let bare_base = ResourcePackSource::from_zip_bytes(
            "bare_client.zip",
            build_zip_bytes(&[("assets/minecraft/lang/en_US.lang", "gui.done=Done\n")]),
        )
        .unwrap();
        let bare_stack = ResourcePackStack::new(bare_base);
        let from_idx = discover_languages_with_assets_dir(&bare_stack, Some(&assets_dir));
        assert_eq!(from_idx.len(), 91);
        assert!(from_idx.iter().any(|l| l.code == "ar_SA" && l.bidirectional));
        let _ = std::fs::remove_dir_all(&root);

        // 3. Real client.zip check: discovers all vanilla languages cleanly sorted (91 if
        //    indexed pack.mcmeta object is cached on disk, or all 75 built-in 1.8.9 locales otherwise).
        let jar_path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
        if jar_path.is_file() {
            let real_base = ResourcePackSource::open_zip(jar_path).unwrap();
            let real_stack = ResourcePackStack::new(real_base);
            let real_langs = discover_languages(&real_stack);
            assert!(
                real_langs.len() >= 75,
                "expected at least 75 vanilla 1.8.9 languages, got {}",
                real_langs.len()
            );
            assert!(real_langs.windows(2).all(|w| w[0].code <= w[1].code));
            assert!(real_langs.iter().any(|l| l.code == "en_US" && !l.bidirectional));
            assert!(real_langs.iter().any(|l| l.code == "ru_RU" && !l.bidirectional));
            assert!(real_langs.iter().any(|l| l.code == "ar_SA" && l.bidirectional));
            assert!(real_langs.iter().any(|l| l.code == "fa_IR" && l.bidirectional));
            assert!(real_langs.iter().any(|l| l.code == "he_IL" && l.bidirectional));
            assert!(real_langs.iter().any(|l| l.code == "en_PT"));
            assert!(real_langs.iter().any(|l| l.code == "qya_AA"));
            assert!(real_langs.iter().any(|l| l.code == "tlh_AA"));
        }
    }
}
