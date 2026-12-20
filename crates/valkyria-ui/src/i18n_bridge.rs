//! Lightweight zero-dependency live localization bridge for vanilla 1.8.9 UI menus.
//!
//! Stores the currently active `.lang` translation map in a global [`RwLock`] initialized
//! via [`OnceLock`]. When no translations are loaded (the default state in unit tests and
//! before a language pack is activated), [`tr`] returns the borrowed English fallback string
//! with zero heap allocations.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

fn translation_store() -> &'static RwLock<HashMap<String, String>> {
    static STORE: OnceLock<RwLock<HashMap<String, String>>> = OnceLock::new();
    STORE.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Replaces the active UI translation table with `entries`.
pub fn set_ui_translations(entries: HashMap<String, String>) {
    let mut guard = translation_store()
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *guard = entries;
}

/// Clears all active UI translations, restoring built-in English fallbacks.
#[cfg(test)]
fn clear_ui_translations() {
    let mut guard = translation_store()
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.clear();
}

/// Looks up `key` in the active UI translation table.
///
/// Returns [`Cow::Owned`] with the localized value when `key` is present and non-empty;
/// otherwise returns [`Cow::Borrowed`] with `fallback`.
pub fn tr<'a>(key: &str, fallback: &'a str) -> Cow<'a, str> {
    let guard = translation_store()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(val) = guard.get(key)
        && !val.is_empty()
    {
        return Cow::Owned(val.clone());
    }
    Cow::Borrowed(fallback)
}

/// Looks up `key` in the active UI translation table and formats placeholders using exact
/// vanilla 1.8.9 `Locale.formatMessage` / Java `Formatter` semantics (`%s`, `%d`, `%f`,
/// `%1$s`, `%2$s`, `%1$d`, optional width/precision like `%.2f`, and escaped `%%`).
pub(crate) fn tr_fmt(key: &str, fallback: &str, args: &[&str]) -> String {
    let pattern = tr(key, fallback);
    format_vanilla_message(&pattern, args)
}

/// Vanilla 1.8.9 `Locale.formatMessage` / Java `Formatter` subset formatter.
///
/// Supports sequential (`%s`, `%d`, `%f`) and 1-based positional (`%1$s`, `%2$s`, `%1$d`, ...)
/// placeholders, optional width/precision (`%.2f`), and `%%`. Positional specifiers do NOT
/// advance the sequential argument cursor, matching Java `String.format`.
pub(crate) fn format_vanilla_message(pattern: &str, args: &[&str]) -> String {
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
            let ch = pattern[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        if i + 1 >= len {
            out.push('%');
            break;
        }
        if bytes[i + 1] == b'%' {
            out.push('%');
            i += 2;
            continue;
        }

        let mut cursor = i + 1;
        let digit_start = cursor;
        while cursor < len && bytes[cursor].is_ascii_digit() {
            cursor += 1;
        }
        let explicit_pos: Option<usize> =
            if cursor > digit_start && cursor < len && bytes[cursor] == b'$' {
                let parsed = pattern[digit_start..cursor].parse::<usize>().ok();
                cursor += 1;
                parsed
            } else {
                cursor = i + 1;
                None
            };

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
                out.push_str(&pattern[i..token_end]);
            }
            i = token_end;
        } else {
            out.push('%');
            i += 1;
        }
    }

    out
}

/// Runs `f` with a shared read borrow of the active `.lang` translation table.
///
/// Used by the client to resolve `{"translate": "..."}` chat, title, sign, container,
/// and disconnect components against the active language pack (`StringTranslate`).
pub fn with_ui_translations<R>(f: impl FnOnce(&HashMap<String, String>) -> R) -> R {
    let guard = translation_store()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    f(&guard)
}

/// Returns the number of entries currently stored in the active UI translation table.
#[cfg(test)]
fn active_translation_count() -> usize {
    let guard = translation_store()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.len()
}

#[cfg(test)]
fn test_lock() -> &'static RwLock<()> {
    static TEST_LOCK: OnceLock<RwLock<()>> = OnceLock::new();
    TEST_LOCK.get_or_init(|| RwLock::new(()))
}

/// Shared read guard used by unit tests that expect default English UI strings
/// so they never race with tests mutating the global translation table.
#[cfg(test)]
pub(crate) fn test_read_guard() -> std::sync::RwLockReadGuard<'static, ()> {
    test_lock()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Exclusive write guard used by unit tests that temporarily mutate the global UI translation table.
#[cfg(test)]
pub(crate) fn test_write_guard() -> std::sync::RwLockWriteGuard<'static, ()> {
    test_lock()
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menus::{
        AddServerState, OptionsSliderValues, ShareToLanState, build_add_server_screen,
        build_death_screen, build_main_menu, build_multiplayer_menu, build_options_menu,
        build_share_to_lan_screen, build_sleep_screen,
    };
    use crate::screens::ScreenTexture;
    use crate::vanilla_hud::calc_gui_scale;

    struct TranslationTestGuard {
        _lock: std::sync::RwLockWriteGuard<'static, ()>,
    }

    impl TranslationTestGuard {
        fn acquire() -> Self {
            let lock = test_lock()
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            clear_ui_translations();
            Self { _lock: lock }
        }
    }

    impl Drop for TranslationTestGuard {
        fn drop(&mut self) {
            clear_ui_translations();
        }
    }

    #[test]
    fn default_fallback_returns_exact_english_strings() {
        let _guard = TranslationTestGuard::acquire();
        assert_eq!(active_translation_count(), 0);

        let sp = tr("menu.singleplayer", "Singleplayer");
        assert!(matches!(sp, Cow::Borrowed("Singleplayer")));
        assert_eq!(tr("menu.multiplayer", "Multiplayer"), "Multiplayer");
        assert_eq!(tr("menu.options", "Options..."), "Options...");
        assert_eq!(tr("menu.quit", "Quit Game"), "Quit Game");
        assert_eq!(tr("gui.done", "Done"), "Done");

        // Empty string values fall back to the English default.
        let mut entries = HashMap::new();
        entries.insert("menu.singleplayer".to_string(), String::new());
        set_ui_translations(entries);
        assert_eq!(active_translation_count(), 1);
        assert!(matches!(
            tr("menu.singleplayer", "Singleplayer"),
            Cow::Borrowed("Singleplayer")
        ));
    }

    #[test]
    fn russian_translations_render_main_menu_cyrillic_and_clear_restores_english() {
        let _guard = TranslationTestGuard::acquire();
        let res = calc_gui_scale(1280, 720, 0);

        let mut ru = HashMap::new();
        ru.insert("menu.singleplayer".to_string(), "Одиночная игра".to_string());
        ru.insert("menu.multiplayer".to_string(), "Сетевая игра".to_string());
        ru.insert("menu.options".to_string(), "Настройки...".to_string());
        ru.insert("menu.quit".to_string(), "Выйти из игры".to_string());
        set_ui_translations(ru);
        assert_eq!(active_translation_count(), 4);
        assert_eq!(tr("menu.singleplayer", "Singleplayer"), "Одиночная игра");

        let ru_batches = build_main_menu(res, 0.0, 0.0, 0.25);
        let cyrillic_quads: usize = ru_batches
            .batches
            .iter()
            .filter(|(tex, _)| *tex == ScreenTexture::FontUnicode04)
            .map(|(_, list)| list.quad_count())
            .sum();
        // 13 ("Одиночная игра") + 11 ("Сетевая игра") + 9 ("Настройки...") + 11 ("Выйти из игры")
        // = 44 Cyrillic glyphs * 2 (drop shadow + foreground) = 88 quads.
        assert_eq!(
            cyrillic_quads, 88,
            "expected 88 Cyrillic FontUnicode04 quads for Russian MainMenu labels"
        );

        clear_ui_translations();
        assert_eq!(active_translation_count(), 0);
        assert!(matches!(
            tr("menu.singleplayer", "Singleplayer"),
            Cow::Borrowed("Singleplayer")
        ));

        let en_batches = build_main_menu(res, 0.0, 0.0, 0.25);
        assert!(
            !en_batches
                .batches
                .iter()
                .any(|(tex, _)| *tex == ScreenTexture::FontUnicode04),
            "cleared translations must restore pure FontAscii MainMenu batches"
        );
        assert!(
            en_batches
                .batches
                .iter()
                .any(|(tex, _)| *tex == ScreenTexture::FontAscii),
            "English MainMenu must emit FontAscii batch"
        );
    }

    #[test]
    fn russian_translations_render_all_menus_with_unicode04() {
        let _guard = TranslationTestGuard::acquire();
        let res = calc_gui_scale(1280, 720, 0);

        let mut ru = HashMap::new();
        // Options
        ru.insert("options.title".to_string(), "Настройки".to_string());
        ru.insert("options.fov".to_string(), "Поле зрения".to_string());
        ru.insert("options.sensitivity".to_string(), "Чувствительность".to_string());
        ru.insert("options.renderDistance".to_string(), "Дальность прорисовки".to_string());
        ru.insert("options.guiScale".to_string(), "Интерфейс".to_string());
        ru.insert("options.video".to_string(), "Настройки графики...".to_string());
        ru.insert("options.controls".to_string(), "Управление...".to_string());
        ru.insert("options.sounds".to_string(), "Музыка и звуки...".to_string());
        ru.insert("options.language".to_string(), "Язык...".to_string());
        ru.insert("options.resourcepack".to_string(), "Пакеты ресурсов...".to_string());
        ru.insert("gui.done".to_string(), "Готово".to_string());
        // Multiplayer
        ru.insert("multiplayer.title".to_string(), "Сетевая игра".to_string());
        ru.insert("selectServer.select".to_string(), "Подключиться".to_string());
        ru.insert("selectServer.direct".to_string(), "По адресу".to_string());
        ru.insert("selectServer.add".to_string(), "Добавить".to_string());
        ru.insert("selectServer.edit".to_string(), "Настроить".to_string());
        ru.insert("selectServer.delete".to_string(), "Удалить".to_string());
        ru.insert("selectServer.refresh".to_string(), "Обновить".to_string());
        ru.insert("gui.cancel".to_string(), "Отмена".to_string());
        // Death
        ru.insert("deathScreen.title".to_string(), "Вы погибли!".to_string());
        ru.insert("deathScreen.respawn".to_string(), "Возродиться".to_string());
        ru.insert("deathScreen.titleScreen".to_string(), "Главное меню".to_string());
        // Sleep
        ru.insert("multiplayer.stopSleeping".to_string(), "Покинуть кровать".to_string());
        // ShareToLan
        ru.insert("lanServer.title".to_string(), "Настройки мира для сети".to_string());
        ru.insert("lanServer.start".to_string(), "Открыть мир для сети".to_string());
        // AddServer
        ru.insert("addServer.title".to_string(), "Настройка сервера".to_string());
        set_ui_translations(ru);

        for (name, batches) in [
            ("options", build_options_menu(res, &OptionsSliderValues::default(), 0.0, 0.0)),
            ("multiplayer", build_multiplayer_menu(res, &[], None, 0.0, 0.0)),
            ("death", build_death_screen(res, 42, 0.0, 0.0)),
            ("sleep", build_sleep_screen(res, 0.0, 0.0)),
            ("share_to_lan", build_share_to_lan_screen(res, &ShareToLanState::default(), 0.0, 0.0)),
            ("add_server", build_add_server_screen(res, &AddServerState::default(), 0.0, 0.0, 0.0)),
        ] {
            assert!(
                batches
                    .batches
                    .iter()
                    .any(|(tex, list)| *tex == ScreenTexture::FontUnicode04 && !list.is_empty()),
                "{name} menu must emit non-empty FontUnicode04 batch under Russian localization"
            );
        }
    }

    #[test]
    fn tr_fmt_handles_vanilla_positional_and_sequential_placeholders() {
        let _guard = TranslationTestGuard::acquire();
        let mut en = HashMap::new();
        en.insert("achievement.requires".to_string(), "Requires '%1$s'".to_string());
        en.insert(
            "achievement.openInventory.desc".to_string(),
            "Press '%1$s' to open your inventory.".to_string(),
        );
        // After `valkyria-assets` Locale normalization (`%1$d` -> `%1$s`)
        en.insert("container.repair.cost".to_string(), "Enchantment Cost: %1$s".to_string());
        en.insert("book.pageIndicator".to_string(), "Page %2$s / %1$s (100%%)".to_string());
        set_ui_translations(en);

        assert_eq!(
            tr_fmt("achievement.requires", "Requires '%1$s'", &["Benchmarking"]),
            "Requires 'Benchmarking'"
        );
        assert_eq!(
            tr_fmt(
                "achievement.openInventory.desc",
                "Press '%1$s' to open your inventory.",
                &["E"],
            ),
            "Press 'E' to open your inventory."
        );
        assert_eq!(
            tr_fmt("container.repair.cost", "Enchantment Cost: %1$d", &["7"]),
            "Enchantment Cost: 7"
        );
        assert_eq!(
            tr_fmt("book.pageIndicator", "Page %1$s of %2$s", &["2", "5"]),
            "Page 5 / 2 (100%)"
        );
    }
}
