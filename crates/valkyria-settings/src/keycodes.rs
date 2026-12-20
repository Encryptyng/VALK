//! Bidirectional mapping between LWJGL 2 keycodes used in Minecraft 1.8.9
//! `options.txt` and human-readable key names.
//!
//! In Minecraft 1.8.9 (`GameSettings.java`):
//! - `0` represents an unbound key (`KEY_NONE`).
//! - Positive codes `1..=223` are LWJGL 2 `org.lwjgl.input.Keyboard` scan codes.
//! - Negative codes `-100..=-1` represent mouse buttons, encoded as
//!   `mouse_button_index - 100` (so `-100` is LMB / button 0, `-99` is RMB /
//!   button 1, `-98` is MMB / button 2).

/// Unbound key (`Keyboard.KEY_NONE`).
pub const KEY_NONE: i32 = 0;
pub const KEY_ESCAPE: i32 = 1;
pub const KEY_1: i32 = 2;
pub const KEY_2: i32 = 3;
pub const KEY_3: i32 = 4;
pub const KEY_4: i32 = 5;
pub const KEY_5: i32 = 6;
pub const KEY_6: i32 = 7;
pub const KEY_7: i32 = 8;
pub const KEY_8: i32 = 9;
pub const KEY_9: i32 = 10;
pub const KEY_0: i32 = 11;
pub const KEY_MINUS: i32 = 12;
pub const KEY_EQUALS: i32 = 13;
pub const KEY_BACKSPACE: i32 = 14;
pub const KEY_TAB: i32 = 15;
pub const KEY_Q: i32 = 16;
pub const KEY_W: i32 = 17;
pub const KEY_E: i32 = 18;
pub const KEY_R: i32 = 19;
pub const KEY_T: i32 = 20;
pub const KEY_Y: i32 = 21;
pub const KEY_U: i32 = 22;
pub const KEY_I: i32 = 23;
pub const KEY_O: i32 = 24;
pub const KEY_P: i32 = 25;
pub const KEY_LBRACKET: i32 = 26;
pub const KEY_RBRACKET: i32 = 27;
pub const KEY_RETURN: i32 = 28;
pub const KEY_LCONTROL: i32 = 29;
pub const KEY_A: i32 = 30;
pub const KEY_S: i32 = 31;
pub const KEY_D: i32 = 32;
pub const KEY_F: i32 = 33;
pub const KEY_G: i32 = 34;
pub const KEY_H: i32 = 35;
pub const KEY_J: i32 = 36;
pub const KEY_K: i32 = 37;
pub const KEY_L: i32 = 38;
pub const KEY_SEMICOLON: i32 = 39;
pub const KEY_APOSTROPHE: i32 = 40;
pub const KEY_GRAVE: i32 = 41;
pub const KEY_LSHIFT: i32 = 42;
pub const KEY_BACKSLASH: i32 = 43;
pub const KEY_Z: i32 = 44;
pub const KEY_X: i32 = 45;
pub const KEY_C: i32 = 46;
pub const KEY_V: i32 = 47;
pub const KEY_B: i32 = 48;
pub const KEY_N: i32 = 49;
pub const KEY_M: i32 = 50;
pub const KEY_COMMA: i32 = 51;
pub const KEY_PERIOD: i32 = 52;
pub const KEY_SLASH: i32 = 53;
pub const KEY_RSHIFT: i32 = 54;
pub const KEY_MULTIPLY: i32 = 55;
pub const KEY_LMENU: i32 = 56;
pub const KEY_SPACE: i32 = 57;
pub const KEY_CAPITAL: i32 = 58;
pub const KEY_F1: i32 = 59;
pub const KEY_F2: i32 = 60;
pub const KEY_F3: i32 = 61;
pub const KEY_F4: i32 = 62;
pub const KEY_F5: i32 = 63;
pub const KEY_F6: i32 = 64;
pub const KEY_F7: i32 = 65;
pub const KEY_F8: i32 = 66;
pub const KEY_F9: i32 = 67;
pub const KEY_F10: i32 = 68;
pub const KEY_NUMLOCK: i32 = 69;
pub const KEY_SCROLL: i32 = 70;
pub const KEY_NUMPAD7: i32 = 71;
pub const KEY_NUMPAD8: i32 = 72;
pub const KEY_NUMPAD9: i32 = 73;
pub const KEY_SUBTRACT: i32 = 74;
pub const KEY_NUMPAD4: i32 = 75;
pub const KEY_NUMPAD5: i32 = 76;
pub const KEY_NUMPAD6: i32 = 77;
pub const KEY_ADD: i32 = 78;
pub const KEY_NUMPAD1: i32 = 79;
pub const KEY_NUMPAD2: i32 = 80;
pub const KEY_NUMPAD3: i32 = 81;
pub const KEY_NUMPAD0: i32 = 82;
pub const KEY_DECIMAL: i32 = 83;
pub const KEY_F11: i32 = 87;
pub const KEY_F12: i32 = 88;
pub const KEY_F13: i32 = 100;
pub const KEY_F14: i32 = 101;
pub const KEY_F15: i32 = 102;
pub const KEY_F16: i32 = 103;
pub const KEY_F17: i32 = 104;
pub const KEY_F18: i32 = 105;
pub const KEY_F19: i32 = 113;
pub const KEY_NUMPADEQUALS: i32 = 141;
pub const KEY_NUMPADENTER: i32 = 156;
pub const KEY_RCONTROL: i32 = 157;
pub const KEY_DIVIDE: i32 = 181;
pub const KEY_SYSRQ: i32 = 183;
pub const KEY_RMENU: i32 = 184;
pub const KEY_PAUSE: i32 = 197;
pub const KEY_HOME: i32 = 199;
pub const KEY_UP: i32 = 200;
pub const KEY_PRIOR: i32 = 201;
pub const KEY_LEFT: i32 = 203;
pub const KEY_RIGHT: i32 = 205;
pub const KEY_END: i32 = 207;
pub const KEY_DOWN: i32 = 208;
pub const KEY_NEXT: i32 = 209;
pub const KEY_INSERT: i32 = 210;
pub const KEY_DELETE: i32 = 211;
pub const KEY_LMETA: i32 = 219;
pub const KEY_RMETA: i32 = 220;
pub const KEY_APPS: i32 = 221;

/// Left Mouse Button (`-100` in 1.8.9 `options.txt`).
pub const MOUSE_LEFT: i32 = -100;
/// Right Mouse Button (`-99` in 1.8.9 `options.txt`).
pub const MOUSE_RIGHT: i32 = -99;
/// Middle Mouse Button (`-98` in 1.8.9 `options.txt`).
pub const MOUSE_MIDDLE: i32 = -98;
/// Mouse Button 4 (`-97` in 1.8.9 `options.txt`).
pub const MOUSE_4: i32 = -97;
/// Mouse Button 5 (`-96` in 1.8.9 `options.txt`).
pub const MOUSE_5: i32 = -96;

/// Canonical bidirectional table of LWJGL 2 keycodes and their readable names.
pub const ALL_KEYCODES: &[(i32, &str)] = &[
    (MOUSE_LEFT, "LMB"),
    (MOUSE_RIGHT, "RMB"),
    (MOUSE_MIDDLE, "MMB"),
    (MOUSE_4, "Mouse4"),
    (MOUSE_5, "Mouse5"),
    (-95, "Mouse6"),
    (-94, "Mouse7"),
    (-93, "Mouse8"),
    (KEY_NONE, "None"),
    (KEY_ESCAPE, "Esc"),
    (KEY_1, "1"),
    (KEY_2, "2"),
    (KEY_3, "3"),
    (KEY_4, "4"),
    (KEY_5, "5"),
    (KEY_6, "6"),
    (KEY_7, "7"),
    (KEY_8, "8"),
    (KEY_9, "9"),
    (KEY_0, "0"),
    (KEY_MINUS, "-"),
    (KEY_EQUALS, "="),
    (KEY_BACKSPACE, "Backspace"),
    (KEY_TAB, "Tab"),
    (KEY_Q, "Q"),
    (KEY_W, "W"),
    (KEY_E, "E"),
    (KEY_R, "R"),
    (KEY_T, "T"),
    (KEY_Y, "Y"),
    (KEY_U, "U"),
    (KEY_I, "I"),
    (KEY_O, "O"),
    (KEY_P, "P"),
    (KEY_LBRACKET, "["),
    (KEY_RBRACKET, "]"),
    (KEY_RETURN, "Enter"),
    (KEY_LCONTROL, "LCtrl"),
    (KEY_A, "A"),
    (KEY_S, "S"),
    (KEY_D, "D"),
    (KEY_F, "F"),
    (KEY_G, "G"),
    (KEY_H, "H"),
    (KEY_J, "J"),
    (KEY_K, "K"),
    (KEY_L, "L"),
    (KEY_SEMICOLON, ";"),
    (KEY_APOSTROPHE, "'"),
    (KEY_GRAVE, "`"),
    (KEY_LSHIFT, "LShift"),
    (KEY_BACKSLASH, "\\"),
    (KEY_Z, "Z"),
    (KEY_X, "X"),
    (KEY_C, "C"),
    (KEY_V, "V"),
    (KEY_B, "B"),
    (KEY_N, "N"),
    (KEY_M, "M"),
    (KEY_COMMA, ","),
    (KEY_PERIOD, "."),
    (KEY_SLASH, "/"),
    (KEY_RSHIFT, "RShift"),
    (KEY_MULTIPLY, "Numpad*"),
    (KEY_LMENU, "LAlt"),
    (KEY_SPACE, "Space"),
    (KEY_CAPITAL, "CapsLock"),
    (KEY_F1, "F1"),
    (KEY_F2, "F2"),
    (KEY_F3, "F3"),
    (KEY_F4, "F4"),
    (KEY_F5, "F5"),
    (KEY_F6, "F6"),
    (KEY_F7, "F7"),
    (KEY_F8, "F8"),
    (KEY_F9, "F9"),
    (KEY_F10, "F10"),
    (KEY_NUMLOCK, "NumLock"),
    (KEY_SCROLL, "ScrollLock"),
    (KEY_NUMPAD7, "Numpad7"),
    (KEY_NUMPAD8, "Numpad8"),
    (KEY_NUMPAD9, "Numpad9"),
    (KEY_SUBTRACT, "Numpad-"),
    (KEY_NUMPAD4, "Numpad4"),
    (KEY_NUMPAD5, "Numpad5"),
    (KEY_NUMPAD6, "Numpad6"),
    (KEY_ADD, "Numpad+"),
    (KEY_NUMPAD1, "Numpad1"),
    (KEY_NUMPAD2, "Numpad2"),
    (KEY_NUMPAD3, "Numpad3"),
    (KEY_NUMPAD0, "Numpad0"),
    (KEY_DECIMAL, "Numpad."),
    (KEY_F11, "F11"),
    (KEY_F12, "F12"),
    (KEY_F13, "F13"),
    (KEY_F14, "F14"),
    (KEY_F15, "F15"),
    (KEY_F16, "F16"),
    (KEY_F17, "F17"),
    (KEY_F18, "F18"),
    (KEY_F19, "F19"),
    (KEY_NUMPADEQUALS, "Numpad="),
    (KEY_NUMPADENTER, "NumpadEnter"),
    (KEY_RCONTROL, "RCtrl"),
    (KEY_DIVIDE, "Numpad/"),
    (KEY_SYSRQ, "PrintScreen"),
    (KEY_RMENU, "RAlt"),
    (KEY_PAUSE, "Pause"),
    (KEY_HOME, "Home"),
    (KEY_UP, "Up"),
    (KEY_PRIOR, "PageUp"),
    (KEY_LEFT, "Left"),
    (KEY_RIGHT, "Right"),
    (KEY_END, "End"),
    (KEY_DOWN, "Down"),
    (KEY_NEXT, "PageDown"),
    (KEY_INSERT, "Insert"),
    (KEY_DELETE, "Delete"),
    (KEY_LMETA, "LMeta"),
    (KEY_RMETA, "RMeta"),
    (KEY_APPS, "Apps"),
];

/// Returns `true` if `keycode` encodes a mouse button (`-100..=-1`).
#[cfg(test)]
#[inline]
fn is_mouse_button(keycode: i32) -> bool {
    (-100..0).contains(&keycode)
}

/// Converts an LWJGL 2 mouse keycode (`-100..=-1`) to its 0-based mouse button
/// index (`0` = LMB, `1` = RMB, `2` = MMB, ...).
#[cfg(test)]
#[inline]
fn mouse_button_index(keycode: i32) -> Option<u8> {
    if is_mouse_button(keycode) {
        Some((keycode + 100) as u8)
    } else {
        None
    }
}

/// Converts a 0-based mouse button index (`0..=99`) into its 1.8.9 LWJGL 2
/// keycode (`-100..=-1`).
#[cfg(test)]
#[inline]
fn mouse_button_to_keycode(button_index: u8) -> Option<i32> {
    if button_index < 100 {
        Some(i32::from(button_index) - 100)
    } else {
        None
    }
}

/// Maps an LWJGL 2 keycode to its canonical readable name.
#[cfg(test)]
fn keycode_to_name(keycode: i32) -> Option<&'static str> {
    ALL_KEYCODES
        .iter()
        .find_map(|&(code, name)| (code == keycode).then_some(name))
}

/// Formats any LWJGL 2 keycode for display, falling back to `Mouse<N>` for
/// extra mouse buttons or `Key(<code)>` for unknown keyboard codes.
#[cfg(test)]
fn format_keycode(keycode: i32) -> String {
    if let Some(name) = keycode_to_name(keycode) {
        return name.to_string();
    }
    if let Some(idx) = mouse_button_index(keycode) {
        return format!("Mouse{}", usize::from(idx) + 1);
    }
    format!("Key({keycode})")
}

/// Maps a readable key name (or common LWJGL 2 alias) back to its LWJGL 2
/// keycode. Matching is ASCII case-insensitive.
#[cfg(test)]
fn name_to_keycode(name: &str) -> Option<i32> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some(&(code, _)) = ALL_KEYCODES
        .iter()
        .find(|&&(_, canonical)| canonical.eq_ignore_ascii_case(trimmed))
    {
        return Some(code);
    }

    // Dynamic "Mouse<N>" or "Button<N>" (1-based, N in 1..=100)
    let upper = trimmed.to_ascii_uppercase();
    if let Some(rest) = upper
        .strip_prefix("MOUSE")
        .or_else(|| upper.strip_prefix("BUTTON"))
        .map(|s| s.trim_start_matches([' ', '_']))
        && let Ok(n) = rest.parse::<u8>()
        && (1..=100).contains(&n)
    {
        return mouse_button_to_keycode(n - 1);
    }

    // Common LWJGL 2 / human aliases
    match upper.as_str() {
        "UNBOUND" | "KEY_NONE" => Some(KEY_NONE),
        "ESCAPE" => Some(KEY_ESCAPE),
        "MINUS" => Some(KEY_MINUS),
        "EQUALS" => Some(KEY_EQUALS),
        "BACK" => Some(KEY_BACKSPACE),
        "LBRACKET" => Some(KEY_LBRACKET),
        "RBRACKET" => Some(KEY_RBRACKET),
        "RETURN" => Some(KEY_RETURN),
        "LCONTROL" | "LEFTCTRL" | "LEFT_CTRL" | "LEFT_CONTROL" => Some(KEY_LCONTROL),
        "RCONTROL" | "RIGHTCTRL" | "RIGHT_CTRL" | "RIGHT_CONTROL" => Some(KEY_RCONTROL),
        "SEMICOLON" => Some(KEY_SEMICOLON),
        "APOSTROPHE" => Some(KEY_APOSTROPHE),
        "GRAVE" | "TILDE" => Some(KEY_GRAVE),
        "LEFTSHIFT" | "LEFT_SHIFT" => Some(KEY_LSHIFT),
        "RIGHTSHIFT" | "RIGHT_SHIFT" => Some(KEY_RSHIFT),
        "BACKSLASH" => Some(KEY_BACKSLASH),
        "COMMA" => Some(KEY_COMMA),
        "PERIOD" => Some(KEY_PERIOD),
        "SLASH" => Some(KEY_SLASH),
        "MULTIPLY" | "NUMPAD_MULTIPLY" => Some(KEY_MULTIPLY),
        "LMENU" | "LEFTALT" | "LEFT_ALT" => Some(KEY_LMENU),
        "RMENU" | "RIGHTALT" | "RIGHT_ALT" => Some(KEY_RMENU),
        "CAPITAL" | "CAPS_LOCK" => Some(KEY_CAPITAL),
        "NUM_LOCK" => Some(KEY_NUMLOCK),
        "SCROLL" | "SCROLL_LOCK" => Some(KEY_SCROLL),
        "SUBTRACT" | "NUMPAD_SUBTRACT" => Some(KEY_SUBTRACT),
        "ADD" | "NUMPAD_ADD" => Some(KEY_ADD),
        "DECIMAL" | "NUMPAD_DECIMAL" => Some(KEY_DECIMAL),
        "NUMPADEQUALS" | "NUMPAD_EQUALS" => Some(KEY_NUMPADEQUALS),
        "NUMPAD_ENTER" => Some(KEY_NUMPADENTER),
        "DIVIDE" | "NUMPAD_DIVIDE" => Some(KEY_DIVIDE),
        "SYSRQ" | "PRINT_SCREEN" => Some(KEY_SYSRQ),
        "PRIOR" | "PAGE_UP" => Some(KEY_PRIOR),
        "NEXT" | "PAGE_DOWN" => Some(KEY_NEXT),
        "DEL" => Some(KEY_DELETE),
        "INS" => Some(KEY_INSERT),
        "LWIN" | "LSUPER" | "LEFT_META" => Some(KEY_LMETA),
        "RWIN" | "RSUPER" | "RIGHT_META" => Some(KEY_RMETA),
        "LEFTMOUSE" | "LEFT_MOUSE" => Some(MOUSE_LEFT),
        "RIGHTMOUSE" | "RIGHT_MOUSE" => Some(MOUSE_RIGHT),
        "MIDDLEMOUSE" | "MIDDLE_MOUSE" => Some(MOUSE_MIDDLE),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn canonical_table_has_unique_codes_and_names() {
        let mut codes = HashSet::new();
        let mut names = HashSet::new();
        for &(code, name) in ALL_KEYCODES {
            assert!(codes.insert(code), "duplicate keycode {code}");
            assert!(
                names.insert(name.to_ascii_uppercase()),
                "duplicate key name {name}"
            );
        }
    }

    #[test]
    fn all_lwjgl2_keycodes_roundtrip() {
        for &(code, name) in ALL_KEYCODES {
            assert_eq!(keycode_to_name(code), Some(name));
            assert_eq!(name_to_keycode(name), Some(code));
            assert_eq!(name_to_keycode(&name.to_ascii_lowercase()), Some(code));
            assert_eq!(name_to_keycode(&name.to_ascii_uppercase()), Some(code));
        }
    }

    #[test]
    fn common_vanilla_keybinds_map_as_expected() {
        let expected = [
            (17, "W"),
            (30, "A"),
            (31, "S"),
            (32, "D"),
            (57, "Space"),
            (42, "LShift"),
            (29, "LCtrl"),
            (18, "E"),
            (20, "T"),
            (15, "Tab"),
            (1, "Esc"),
            (2, "1"),
            (3, "2"),
            (4, "3"),
            (5, "4"),
            (6, "5"),
            (7, "6"),
            (8, "7"),
            (9, "8"),
            (10, "9"),
            (-100, "LMB"),
            (-99, "RMB"),
            (-98, "MMB"),
        ];
        for (code, name) in expected {
            assert_eq!(keycode_to_name(code), Some(name));
            assert_eq!(name_to_keycode(name), Some(code));
        }
    }

    #[test]
    fn aliases_and_mouse_helpers_work() {
        assert_eq!(name_to_keycode("Escape"), Some(KEY_ESCAPE));
        assert_eq!(name_to_keycode("LControl"), Some(KEY_LCONTROL));
        assert_eq!(name_to_keycode("Return"), Some(KEY_RETURN));
        assert_eq!(name_to_keycode("Button1"), Some(MOUSE_LEFT));
        assert_eq!(name_to_keycode("Mouse2"), Some(MOUSE_RIGHT));
        assert_eq!(name_to_keycode("Mouse3"), Some(MOUSE_MIDDLE));
        assert_eq!(name_to_keycode("Mouse12"), Some(-89));
        assert_eq!(format_keycode(-89), "Mouse12");
        assert_eq!(format_keycode(250), "Key(250)");

        assert!(is_mouse_button(-100));
        assert!(is_mouse_button(-1));
        assert!(!is_mouse_button(0));
        assert!(!is_mouse_button(17));
        assert_eq!(mouse_button_index(-100), Some(0));
        assert_eq!(mouse_button_index(-99), Some(1));
        assert_eq!(mouse_button_index(-98), Some(2));
        assert_eq!(mouse_button_to_keycode(0), Some(-100));
        assert_eq!(mouse_button_to_keycode(1), Some(-99));
        assert_eq!(mouse_button_to_keycode(2), Some(-98));
        assert_eq!(mouse_button_to_keycode(100), None);
    }
}
