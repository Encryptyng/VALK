//! 1-to-1 Minecraft 1.8.9 Keybind Registry, LWJGL2 Keycode Mapper, F3 Debug
//! Chord Dispatcher, and Cinematic Smooth Camera (`MouseFilter`).
//!
//! References (decompiled vanilla Minecraft 1.8.9):
//! - `net.minecraft.client.settings.GameSettings`
//! - `net.minecraft.client.settings.KeyBinding`
//! - `net.minecraft.client.gui.GuiKeyBindingList`
//! - `net.minecraft.client.Minecraft` (`runTick`, `dispatchKeypresses`, F3 chords)
//! - `net.minecraft.util.MouseFilter`
//! - `net.minecraft.client.renderer.EntityRenderer` (`updateRenderer`, `updateCameraAndRender`)

use std::fmt::Write as _;

// ============================================================================
// 1. LWJGL 2 Scancode <-> Key Name / Logical Key Mapper
// ============================================================================

/// Exact LWJGL 2 (`org.lwjgl.input.Keyboard`) scancodes plus Minecraft 1.8.9's
/// negative mouse-button encoding (`button_index - 100`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(i32)]
pub enum LwjglKey {
    // Mouse buttons (`button_index - 100` in 1.8.9 GameSettings)
    MouseLeft = -100,
    MouseRight = -99,
    MouseMiddle = -98,
    Mouse4 = -97,
    Mouse5 = -96,
    Mouse6 = -95,
    Mouse7 = -94,
    Mouse8 = -93,

    // Keyboard (`org.lwjgl.input.Keyboard`)
    None = 0,
    Escape = 1,
    Key1 = 2,
    Key2 = 3,
    Key3 = 4,
    Key4 = 5,
    Key5 = 6,
    Key6 = 7,
    Key7 = 8,
    Key8 = 9,
    Key9 = 10,
    Key0 = 11,
    Minus = 12,
    Equals = 13,
    Back = 14,
    Tab = 15,
    Q = 16,
    W = 17,
    E = 18,
    R = 19,
    T = 20,
    Y = 21,
    U = 22,
    I = 23,
    O = 24,
    P = 25,
    LBracket = 26,
    RBracket = 27,
    Return = 28,
    LControl = 29,
    A = 30,
    S = 31,
    D = 32,
    F = 33,
    G = 34,
    H = 35,
    J = 36,
    K = 37,
    L = 38,
    Semicolon = 39,
    Apostrophe = 40,
    Grave = 41,
    LShift = 42,
    Backslash = 43,
    Z = 44,
    X = 45,
    C = 46,
    V = 47,
    B = 48,
    N = 49,
    M = 50,
    Comma = 51,
    Period = 52,
    Slash = 53,
    RShift = 54,
    Multiply = 55,
    LMenu = 56,
    Space = 57,
    Capital = 58,
    F1 = 59,
    F2 = 60,
    F3 = 61,
    F4 = 62,
    F5 = 63,
    F6 = 64,
    F7 = 65,
    F8 = 66,
    F9 = 67,
    F10 = 68,
    NumLock = 69,
    Scroll = 70,
    Numpad7 = 71,
    Numpad8 = 72,
    Numpad9 = 73,
    Subtract = 74,
    Numpad4 = 75,
    Numpad5 = 76,
    Numpad6 = 77,
    Add = 78,
    Numpad1 = 79,
    Numpad2 = 80,
    Numpad3 = 81,
    Numpad0 = 82,
    Decimal = 83,
    F11 = 87,
    F12 = 88,
    F13 = 100,
    F14 = 101,
    F15 = 102,
    F16 = 103,
    F17 = 104,
    F18 = 105,
    Kana = 112,
    F19 = 113,
    Convert = 121,
    NoConvert = 123,
    Yen = 125,
    NumpadEquals = 141,
    Circumflex = 144,
    At = 145,
    Colon = 146,
    Underline = 147,
    Kanji = 148,
    Stop = 149,
    Ax = 150,
    Unlabeled = 151,
    NumpadEnter = 156,
    RControl = 157,
    Section = 167,
    NumpadComma = 179,
    Divide = 181,
    SysRq = 183,
    RMenu = 184,
    Function = 196,
    Pause = 197,
    Home = 199,
    Up = 200,
    Prior = 201,
    Left = 203,
    Right = 205,
    End = 207,
    Down = 208,
    Next = 209,
    Insert = 210,
    Delete = 211,
    Clear = 218,
    LMeta = 219,
    RMeta = 220,
    Apps = 221,
    Power = 222,
    Sleep = 223,
}

impl LwjglKey {
    /// Complete table of every [`LwjglKey`] variant paired with its canonical
    /// LWJGL 2 name (or `"LMB"`/`"RMB"`/`"MMB"`/`"MOUSE4"`..`"MOUSE8"` for mouse buttons).
    pub const ALL: &'static [(Self, &'static str)] = &[
        (Self::MouseLeft, "LMB"),
        (Self::MouseRight, "RMB"),
        (Self::MouseMiddle, "MMB"),
        (Self::Mouse4, "MOUSE4"),
        (Self::Mouse5, "MOUSE5"),
        (Self::Mouse6, "MOUSE6"),
        (Self::Mouse7, "MOUSE7"),
        (Self::Mouse8, "MOUSE8"),
        (Self::None, "NONE"),
        (Self::Escape, "ESCAPE"),
        (Self::Key1, "1"),
        (Self::Key2, "2"),
        (Self::Key3, "3"),
        (Self::Key4, "4"),
        (Self::Key5, "5"),
        (Self::Key6, "6"),
        (Self::Key7, "7"),
        (Self::Key8, "8"),
        (Self::Key9, "9"),
        (Self::Key0, "0"),
        (Self::Minus, "MINUS"),
        (Self::Equals, "EQUALS"),
        (Self::Back, "BACK"),
        (Self::Tab, "TAB"),
        (Self::Q, "Q"),
        (Self::W, "W"),
        (Self::E, "E"),
        (Self::R, "R"),
        (Self::T, "T"),
        (Self::Y, "Y"),
        (Self::U, "U"),
        (Self::I, "I"),
        (Self::O, "O"),
        (Self::P, "P"),
        (Self::LBracket, "LBRACKET"),
        (Self::RBracket, "RBRACKET"),
        (Self::Return, "RETURN"),
        (Self::LControl, "LCONTROL"),
        (Self::A, "A"),
        (Self::S, "S"),
        (Self::D, "D"),
        (Self::F, "F"),
        (Self::G, "G"),
        (Self::H, "H"),
        (Self::J, "J"),
        (Self::K, "K"),
        (Self::L, "L"),
        (Self::Semicolon, "SEMICOLON"),
        (Self::Apostrophe, "APOSTROPHE"),
        (Self::Grave, "GRAVE"),
        (Self::LShift, "LSHIFT"),
        (Self::Backslash, "BACKSLASH"),
        (Self::Z, "Z"),
        (Self::X, "X"),
        (Self::C, "C"),
        (Self::V, "V"),
        (Self::B, "B"),
        (Self::N, "N"),
        (Self::M, "M"),
        (Self::Comma, "COMMA"),
        (Self::Period, "PERIOD"),
        (Self::Slash, "SLASH"),
        (Self::RShift, "RSHIFT"),
        (Self::Multiply, "MULTIPLY"),
        (Self::LMenu, "LMENU"),
        (Self::Space, "SPACE"),
        (Self::Capital, "CAPITAL"),
        (Self::F1, "F1"),
        (Self::F2, "F2"),
        (Self::F3, "F3"),
        (Self::F4, "F4"),
        (Self::F5, "F5"),
        (Self::F6, "F6"),
        (Self::F7, "F7"),
        (Self::F8, "F8"),
        (Self::F9, "F9"),
        (Self::F10, "F10"),
        (Self::NumLock, "NUMLOCK"),
        (Self::Scroll, "SCROLL"),
        (Self::Numpad7, "NUMPAD7"),
        (Self::Numpad8, "NUMPAD8"),
        (Self::Numpad9, "NUMPAD9"),
        (Self::Subtract, "SUBTRACT"),
        (Self::Numpad4, "NUMPAD4"),
        (Self::Numpad5, "NUMPAD5"),
        (Self::Numpad6, "NUMPAD6"),
        (Self::Add, "ADD"),
        (Self::Numpad1, "NUMPAD1"),
        (Self::Numpad2, "NUMPAD2"),
        (Self::Numpad3, "NUMPAD3"),
        (Self::Numpad0, "NUMPAD0"),
        (Self::Decimal, "DECIMAL"),
        (Self::F11, "F11"),
        (Self::F12, "F12"),
        (Self::F13, "F13"),
        (Self::F14, "F14"),
        (Self::F15, "F15"),
        (Self::F16, "F16"),
        (Self::F17, "F17"),
        (Self::F18, "F18"),
        (Self::Kana, "KANA"),
        (Self::F19, "F19"),
        (Self::Convert, "CONVERT"),
        (Self::NoConvert, "NOCONVERT"),
        (Self::Yen, "YEN"),
        (Self::NumpadEquals, "NUMPADEQUALS"),
        (Self::Circumflex, "CIRCUMFLEX"),
        (Self::At, "AT"),
        (Self::Colon, "COLON"),
        (Self::Underline, "UNDERLINE"),
        (Self::Kanji, "KANJI"),
        (Self::Stop, "STOP"),
        (Self::Ax, "AX"),
        (Self::Unlabeled, "UNLABELED"),
        (Self::NumpadEnter, "NUMPADENTER"),
        (Self::RControl, "RCONTROL"),
        (Self::Section, "SECTION"),
        (Self::NumpadComma, "NUMPADCOMMA"),
        (Self::Divide, "DIVIDE"),
        (Self::SysRq, "SYSRQ"),
        (Self::RMenu, "RMENU"),
        (Self::Function, "FUNCTION"),
        (Self::Pause, "PAUSE"),
        (Self::Home, "HOME"),
        (Self::Up, "UP"),
        (Self::Prior, "PRIOR"),
        (Self::Left, "LEFT"),
        (Self::Right, "RIGHT"),
        (Self::End, "END"),
        (Self::Down, "DOWN"),
        (Self::Next, "NEXT"),
        (Self::Insert, "INSERT"),
        (Self::Delete, "DELETE"),
        (Self::Clear, "CLEAR"),
        (Self::LMeta, "LMETA"),
        (Self::RMeta, "RMETA"),
        (Self::Apps, "APPS"),
        (Self::Power, "POWER"),
        (Self::Sleep, "SLEEP"),
    ];

    /// Returns the raw LWJGL 2 integer keycode (`options.txt` encoding).
    #[inline]
    pub const fn code(self) -> i32 {
        self as i32
    }

    /// Returns `true` if this key represents a mouse button (`-100..=-1`).
    #[inline]
    pub const fn is_mouse_button(self) -> bool {
        (self as i32) < 0
    }

    /// Returns the 0-based mouse button index (`0` = LMB, `1` = RMB, `2` = MMB)
    /// if this key is a mouse button.
    #[inline]
    pub const fn mouse_button_index(self) -> Option<u8> {
        let code = self as i32;
        if code >= -100 && code < 0 {
            Some((code + 100) as u8)
        } else {
            None
        }
    }

    /// Converts a raw LWJGL 2 integer keycode into a [`LwjglKey`].
    pub const fn from_code(code: i32) -> Option<Self> {
        match code {
            -100 => Some(Self::MouseLeft),
            -99 => Some(Self::MouseRight),
            -98 => Some(Self::MouseMiddle),
            -97 => Some(Self::Mouse4),
            -96 => Some(Self::Mouse5),
            -95 => Some(Self::Mouse6),
            -94 => Some(Self::Mouse7),
            -93 => Some(Self::Mouse8),
            0 => Some(Self::None),
            1 => Some(Self::Escape),
            2 => Some(Self::Key1),
            3 => Some(Self::Key2),
            4 => Some(Self::Key3),
            5 => Some(Self::Key4),
            6 => Some(Self::Key5),
            7 => Some(Self::Key6),
            8 => Some(Self::Key7),
            9 => Some(Self::Key8),
            10 => Some(Self::Key9),
            11 => Some(Self::Key0),
            12 => Some(Self::Minus),
            13 => Some(Self::Equals),
            14 => Some(Self::Back),
            15 => Some(Self::Tab),
            16 => Some(Self::Q),
            17 => Some(Self::W),
            18 => Some(Self::E),
            19 => Some(Self::R),
            20 => Some(Self::T),
            21 => Some(Self::Y),
            22 => Some(Self::U),
            23 => Some(Self::I),
            24 => Some(Self::O),
            25 => Some(Self::P),
            26 => Some(Self::LBracket),
            27 => Some(Self::RBracket),
            28 => Some(Self::Return),
            29 => Some(Self::LControl),
            30 => Some(Self::A),
            31 => Some(Self::S),
            32 => Some(Self::D),
            33 => Some(Self::F),
            34 => Some(Self::G),
            35 => Some(Self::H),
            36 => Some(Self::J),
            37 => Some(Self::K),
            38 => Some(Self::L),
            39 => Some(Self::Semicolon),
            40 => Some(Self::Apostrophe),
            41 => Some(Self::Grave),
            42 => Some(Self::LShift),
            43 => Some(Self::Backslash),
            44 => Some(Self::Z),
            45 => Some(Self::X),
            46 => Some(Self::C),
            47 => Some(Self::V),
            48 => Some(Self::B),
            49 => Some(Self::N),
            50 => Some(Self::M),
            51 => Some(Self::Comma),
            52 => Some(Self::Period),
            53 => Some(Self::Slash),
            54 => Some(Self::RShift),
            55 => Some(Self::Multiply),
            56 => Some(Self::LMenu),
            57 => Some(Self::Space),
            58 => Some(Self::Capital),
            59 => Some(Self::F1),
            60 => Some(Self::F2),
            61 => Some(Self::F3),
            62 => Some(Self::F4),
            63 => Some(Self::F5),
            64 => Some(Self::F6),
            65 => Some(Self::F7),
            66 => Some(Self::F8),
            67 => Some(Self::F9),
            68 => Some(Self::F10),
            69 => Some(Self::NumLock),
            70 => Some(Self::Scroll),
            71 => Some(Self::Numpad7),
            72 => Some(Self::Numpad8),
            73 => Some(Self::Numpad9),
            74 => Some(Self::Subtract),
            75 => Some(Self::Numpad4),
            76 => Some(Self::Numpad5),
            77 => Some(Self::Numpad6),
            78 => Some(Self::Add),
            79 => Some(Self::Numpad1),
            80 => Some(Self::Numpad2),
            81 => Some(Self::Numpad3),
            82 => Some(Self::Numpad0),
            83 => Some(Self::Decimal),
            87 => Some(Self::F11),
            88 => Some(Self::F12),
            100 => Some(Self::F13),
            101 => Some(Self::F14),
            102 => Some(Self::F15),
            103 => Some(Self::F16),
            104 => Some(Self::F17),
            105 => Some(Self::F18),
            112 => Some(Self::Kana),
            113 => Some(Self::F19),
            121 => Some(Self::Convert),
            123 => Some(Self::NoConvert),
            125 => Some(Self::Yen),
            141 => Some(Self::NumpadEquals),
            144 => Some(Self::Circumflex),
            145 => Some(Self::At),
            146 => Some(Self::Colon),
            147 => Some(Self::Underline),
            148 => Some(Self::Kanji),
            149 => Some(Self::Stop),
            150 => Some(Self::Ax),
            151 => Some(Self::Unlabeled),
            156 => Some(Self::NumpadEnter),
            157 => Some(Self::RControl),
            167 => Some(Self::Section),
            179 => Some(Self::NumpadComma),
            181 => Some(Self::Divide),
            183 => Some(Self::SysRq),
            184 => Some(Self::RMenu),
            196 => Some(Self::Function),
            197 => Some(Self::Pause),
            199 => Some(Self::Home),
            200 => Some(Self::Up),
            201 => Some(Self::Prior),
            203 => Some(Self::Left),
            205 => Some(Self::Right),
            207 => Some(Self::End),
            208 => Some(Self::Down),
            209 => Some(Self::Next),
            210 => Some(Self::Insert),
            211 => Some(Self::Delete),
            218 => Some(Self::Clear),
            219 => Some(Self::LMeta),
            220 => Some(Self::RMeta),
            221 => Some(Self::Apps),
            222 => Some(Self::Power),
            223 => Some(Self::Sleep),
            _ => None,
        }
    }

    /// Returns the canonical LWJGL 2 key name (e.g. `"ESCAPE"`, `"W"`,
    /// `"RETURN"`, `"LSHIFT"`, `"F3"`, `"LMB"`).
    pub const fn name(self) -> &'static str {
        match self {
            Self::MouseLeft => "LMB",
            Self::MouseRight => "RMB",
            Self::MouseMiddle => "MMB",
            Self::Mouse4 => "MOUSE4",
            Self::Mouse5 => "MOUSE5",
            Self::Mouse6 => "MOUSE6",
            Self::Mouse7 => "MOUSE7",
            Self::Mouse8 => "MOUSE8",
            Self::None => "NONE",
            Self::Escape => "ESCAPE",
            Self::Key1 => "1",
            Self::Key2 => "2",
            Self::Key3 => "3",
            Self::Key4 => "4",
            Self::Key5 => "5",
            Self::Key6 => "6",
            Self::Key7 => "7",
            Self::Key8 => "8",
            Self::Key9 => "9",
            Self::Key0 => "0",
            Self::Minus => "MINUS",
            Self::Equals => "EQUALS",
            Self::Back => "BACK",
            Self::Tab => "TAB",
            Self::Q => "Q",
            Self::W => "W",
            Self::E => "E",
            Self::R => "R",
            Self::T => "T",
            Self::Y => "Y",
            Self::U => "U",
            Self::I => "I",
            Self::O => "O",
            Self::P => "P",
            Self::LBracket => "LBRACKET",
            Self::RBracket => "RBRACKET",
            Self::Return => "RETURN",
            Self::LControl => "LCONTROL",
            Self::A => "A",
            Self::S => "S",
            Self::D => "D",
            Self::F => "F",
            Self::G => "G",
            Self::H => "H",
            Self::J => "J",
            Self::K => "K",
            Self::L => "L",
            Self::Semicolon => "SEMICOLON",
            Self::Apostrophe => "APOSTROPHE",
            Self::Grave => "GRAVE",
            Self::LShift => "LSHIFT",
            Self::Backslash => "BACKSLASH",
            Self::Z => "Z",
            Self::X => "X",
            Self::C => "C",
            Self::V => "V",
            Self::B => "B",
            Self::N => "N",
            Self::M => "M",
            Self::Comma => "COMMA",
            Self::Period => "PERIOD",
            Self::Slash => "SLASH",
            Self::RShift => "RSHIFT",
            Self::Multiply => "MULTIPLY",
            Self::LMenu => "LMENU",
            Self::Space => "SPACE",
            Self::Capital => "CAPITAL",
            Self::F1 => "F1",
            Self::F2 => "F2",
            Self::F3 => "F3",
            Self::F4 => "F4",
            Self::F5 => "F5",
            Self::F6 => "F6",
            Self::F7 => "F7",
            Self::F8 => "F8",
            Self::F9 => "F9",
            Self::F10 => "F10",
            Self::NumLock => "NUMLOCK",
            Self::Scroll => "SCROLL",
            Self::Numpad7 => "NUMPAD7",
            Self::Numpad8 => "NUMPAD8",
            Self::Numpad9 => "NUMPAD9",
            Self::Subtract => "SUBTRACT",
            Self::Numpad4 => "NUMPAD4",
            Self::Numpad5 => "NUMPAD5",
            Self::Numpad6 => "NUMPAD6",
            Self::Add => "ADD",
            Self::Numpad1 => "NUMPAD1",
            Self::Numpad2 => "NUMPAD2",
            Self::Numpad3 => "NUMPAD3",
            Self::Numpad0 => "NUMPAD0",
            Self::Decimal => "DECIMAL",
            Self::F11 => "F11",
            Self::F12 => "F12",
            Self::F13 => "F13",
            Self::F14 => "F14",
            Self::F15 => "F15",
            Self::F16 => "F16",
            Self::F17 => "F17",
            Self::F18 => "F18",
            Self::Kana => "KANA",
            Self::F19 => "F19",
            Self::Convert => "CONVERT",
            Self::NoConvert => "NOCONVERT",
            Self::Yen => "YEN",
            Self::NumpadEquals => "NUMPADEQUALS",
            Self::Circumflex => "CIRCUMFLEX",
            Self::At => "AT",
            Self::Colon => "COLON",
            Self::Underline => "UNDERLINE",
            Self::Kanji => "KANJI",
            Self::Stop => "STOP",
            Self::Ax => "AX",
            Self::Unlabeled => "UNLABELED",
            Self::NumpadEnter => "NUMPADENTER",
            Self::RControl => "RCONTROL",
            Self::Section => "SECTION",
            Self::NumpadComma => "NUMPADCOMMA",
            Self::Divide => "DIVIDE",
            Self::SysRq => "SYSRQ",
            Self::RMenu => "RMENU",
            Self::Function => "FUNCTION",
            Self::Pause => "PAUSE",
            Self::Home => "HOME",
            Self::Up => "UP",
            Self::Prior => "PRIOR",
            Self::Left => "LEFT",
            Self::Right => "RIGHT",
            Self::End => "END",
            Self::Down => "DOWN",
            Self::Next => "NEXT",
            Self::Insert => "INSERT",
            Self::Delete => "DELETE",
            Self::Clear => "CLEAR",
            Self::LMeta => "LMETA",
            Self::RMeta => "RMETA",
            Self::Apps => "APPS",
            Self::Power => "POWER",
            Self::Sleep => "SLEEP",
        }
    }

    /// Parses a canonical LWJGL 2 name or common alias (case-insensitive) into a [`LwjglKey`].
    pub fn from_name(name: &str) -> Option<Self> {
        lwjgl_from_name(name).and_then(Self::from_code)
    }

    /// Formats this key identically to vanilla 1.8.9 `GameSettings.getKeyDisplayString(int)`
    /// (with English `key.mouseButton = "Button %s"`).
    pub fn display_string(self) -> String {
        vanilla_key_display_string(self.code())
    }

    /// Parses a winit `KeyCode` / W3C DOM `KeyboardEvent.code` or mouse button name
    /// (e.g. `"KeyW"`, `"Space"`, `"ShiftLeft"`, `"Digit1"`, `"MouseLeft"`) into a [`LwjglKey`].
    pub fn from_winit_name(key_name: &str) -> Option<Self> {
        winit_key_to_lwjgl(key_name).and_then(Self::from_code)
    }

    /// Returns the canonical winit `KeyCode` / W3C DOM key name for this key
    /// (e.g. `"KeyW"`, `"Space"`, `"ShiftLeft"`, `"Digit1"`, `"MouseLeft"`).
    pub fn winit_name(self) -> Option<&'static str> {
        lwjgl_to_winit_key(self.code())
    }
}

impl From<LwjglKey> for i32 {
    #[inline]
    fn from(key: LwjglKey) -> Self {
        key.code()
    }
}

/// Maps an LWJGL 2 keycode (including `-100..=-93` mouse buttons) to its
/// canonical LWJGL 2 name (`"NONE"`, `"ESCAPE"`, `"1"`, `"TAB"`, `"RETURN"`,
/// `"LCONTROL"`, `"LSHIFT"`, `"RSHIFT"`, `"SPACE"`, `"F1"`..`"F12"`, `"LMB"`, etc.).
#[inline]
const fn lwjgl_key_name(code: i32) -> Option<&'static str> {
    match LwjglKey::from_code(code) {
        Some(key) => Some(key.name()),
        None => None,
    }
}

/// Maps an LWJGL 2 key name, optional `KEY_`-prefixed constant name, or common
/// alias (ASCII case-insensitive) back to its raw LWJGL 2 `i32` scancode.
///
/// Supports dynamic mouse button names (`"Button 1"`..`"Button 100"`,
/// `"Mouse1"`..`"Mouse100"`) mapped to `-100..=-1`.
pub fn lwjgl_from_name(name: &str) -> Option<i32> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }

    let upper = trimmed.to_ascii_uppercase();
    let normalized = upper.strip_prefix("KEY_").unwrap_or(&upper);

    // Exact canonical match
    for &(key, canonical) in LwjglKey::ALL {
        if canonical == normalized {
            return Some(key.code());
        }
    }

    // Dynamic "MOUSE<N>" or "BUTTON<N>" (1-based N in 1..=100 -> -100..=-1)
    if let Some(rest) = normalized
        .strip_prefix("MOUSE")
        .or_else(|| normalized.strip_prefix("BUTTON"))
        .map(|s| s.trim_start_matches([' ', '_']))
        && let Ok(n) = rest.parse::<u8>()
        && (1..=100).contains(&n)
    {
        return Some(i32::from(n - 1) - 100);
    }

    // Common human-readable / symbol / alternate LWJGL 2 aliases
    match normalized {
        "UNBOUND" => Some(LwjglKey::None.code()),
        "ESC" => Some(LwjglKey::Escape.code()),
        "-" => Some(LwjglKey::Minus.code()),
        "=" => Some(LwjglKey::Equals.code()),
        "BACKSPACE" => Some(LwjglKey::Back.code()),
        "[" => Some(LwjglKey::LBracket.code()),
        "]" => Some(LwjglKey::RBracket.code()),
        "ENTER" => Some(LwjglKey::Return.code()),
        "LCTRL" | "LEFTCTRL" | "LEFT_CTRL" | "LEFT_CONTROL" => Some(LwjglKey::LControl.code()),
        "RCTRL" | "RIGHTCTRL" | "RIGHT_CTRL" | "RIGHT_CONTROL" => Some(LwjglKey::RControl.code()),
        ";" => Some(LwjglKey::Semicolon.code()),
        "'" => Some(LwjglKey::Apostrophe.code()),
        "`" | "TILDE" => Some(LwjglKey::Grave.code()),
        "LEFTSHIFT" | "LEFT_SHIFT" => Some(LwjglKey::LShift.code()),
        "RIGHTSHIFT" | "RIGHT_SHIFT" => Some(LwjglKey::RShift.code()),
        "\\" => Some(LwjglKey::Backslash.code()),
        "," => Some(LwjglKey::Comma.code()),
        "." => Some(LwjglKey::Period.code()),
        "/" => Some(LwjglKey::Slash.code()),
        "NUMPAD*" | "NUMPAD_MULTIPLY" => Some(LwjglKey::Multiply.code()),
        "LALT" | "LEFTALT" | "LEFT_ALT" => Some(LwjglKey::LMenu.code()),
        "RALT" | "RIGHTALT" | "RIGHT_ALT" => Some(LwjglKey::RMenu.code()),
        "CAPSLOCK" | "CAPS_LOCK" => Some(LwjglKey::Capital.code()),
        "NUM_LOCK" => Some(LwjglKey::NumLock.code()),
        "SCROLLLOCK" | "SCROLL_LOCK" => Some(LwjglKey::Scroll.code()),
        "NUMPAD-" | "NUMPAD_SUBTRACT" => Some(LwjglKey::Subtract.code()),
        "NUMPAD+" | "NUMPAD_ADD" => Some(LwjglKey::Add.code()),
        "NUMPAD." | "NUMPAD_DECIMAL" => Some(LwjglKey::Decimal.code()),
        "NUMPAD=" | "NUMPAD_EQUALS" => Some(LwjglKey::NumpadEquals.code()),
        "NUMPAD_ENTER" => Some(LwjglKey::NumpadEnter.code()),
        "NUMPAD/" | "NUMPAD_DIVIDE" => Some(LwjglKey::Divide.code()),
        "PRINTSCREEN" | "PRINT_SCREEN" => Some(LwjglKey::SysRq.code()),
        "PAGEUP" | "PAGE_UP" => Some(LwjglKey::Prior.code()),
        "PAGEDOWN" | "PAGE_DOWN" => Some(LwjglKey::Next.code()),
        "INS" => Some(LwjglKey::Insert.code()),
        "DEL" => Some(LwjglKey::Delete.code()),
        "LWIN" | "LSUPER" | "LEFT_META" => Some(LwjglKey::LMeta.code()),
        "RWIN" | "RSUPER" | "RIGHT_META" => Some(LwjglKey::RMeta.code()),
        "LEFTMOUSE" | "LEFT_MOUSE" => Some(LwjglKey::MouseLeft.code()),
        "RIGHTMOUSE" | "RIGHT_MOUSE" => Some(LwjglKey::MouseRight.code()),
        "MIDDLEMOUSE" | "MIDDLE_MOUSE" => Some(LwjglKey::MouseMiddle.code()),
        _ => None,
    }
}

/// Exact 1-to-1 port of `GameSettings.getKeyDisplayString(int)` in Minecraft 1.8.9
/// (using default English `en_US` translation `key.mouseButton=Button %s`).
fn vanilla_key_display_string(code: i32) -> String {
    if code < 0 {
        format!("Button {}", code + 101)
    } else if code < 256 {
        lwjgl_key_name(code)
            .map(str::to_string)
            .unwrap_or_else(|| format!("NONE({code})"))
    } else {
        let ch = char::from_u32((code - 256) as u32).unwrap_or('?');
        ch.to_uppercase().collect()
    }
}

/// Canonical bidirectional table mapping vanilla 1.8.9 LWJGL 2 keycodes to winit `KeyCode` /
/// W3C DOM `KeyboardEvent.code` (and mouse button) names.
pub const WINIT_KEY_MAPPINGS: &[(i32, &str)] = &[
    // Mouse buttons (`button_index - 100`)
    (LwjglKey::MouseLeft.code(), "MouseLeft"),
    (LwjglKey::MouseRight.code(), "MouseRight"),
    (LwjglKey::MouseMiddle.code(), "MouseMiddle"),
    (LwjglKey::Mouse4.code(), "Mouse4"),
    (LwjglKey::Mouse5.code(), "Mouse5"),
    (LwjglKey::Mouse6.code(), "Mouse6"),
    (LwjglKey::Mouse7.code(), "Mouse7"),
    (LwjglKey::Mouse8.code(), "Mouse8"),
    // Unbound
    (LwjglKey::None.code(), "None"),
    // Main keyboard
    (LwjglKey::Escape.code(), "Escape"),
    (LwjglKey::Key1.code(), "Digit1"),
    (LwjglKey::Key2.code(), "Digit2"),
    (LwjglKey::Key3.code(), "Digit3"),
    (LwjglKey::Key4.code(), "Digit4"),
    (LwjglKey::Key5.code(), "Digit5"),
    (LwjglKey::Key6.code(), "Digit6"),
    (LwjglKey::Key7.code(), "Digit7"),
    (LwjglKey::Key8.code(), "Digit8"),
    (LwjglKey::Key9.code(), "Digit9"),
    (LwjglKey::Key0.code(), "Digit0"),
    (LwjglKey::Minus.code(), "Minus"),
    (LwjglKey::Equals.code(), "Equal"),
    (LwjglKey::Back.code(), "Backspace"),
    (LwjglKey::Tab.code(), "Tab"),
    (LwjglKey::Q.code(), "KeyQ"),
    (LwjglKey::W.code(), "KeyW"),
    (LwjglKey::E.code(), "KeyE"),
    (LwjglKey::R.code(), "KeyR"),
    (LwjglKey::T.code(), "KeyT"),
    (LwjglKey::Y.code(), "KeyY"),
    (LwjglKey::U.code(), "KeyU"),
    (LwjglKey::I.code(), "KeyI"),
    (LwjglKey::O.code(), "KeyO"),
    (LwjglKey::P.code(), "KeyP"),
    (LwjglKey::LBracket.code(), "BracketLeft"),
    (LwjglKey::RBracket.code(), "BracketRight"),
    (LwjglKey::Return.code(), "Enter"),
    (LwjglKey::LControl.code(), "ControlLeft"),
    (LwjglKey::A.code(), "KeyA"),
    (LwjglKey::S.code(), "KeyS"),
    (LwjglKey::D.code(), "KeyD"),
    (LwjglKey::F.code(), "KeyF"),
    (LwjglKey::G.code(), "KeyG"),
    (LwjglKey::H.code(), "KeyH"),
    (LwjglKey::J.code(), "KeyJ"),
    (LwjglKey::K.code(), "KeyK"),
    (LwjglKey::L.code(), "KeyL"),
    (LwjglKey::Semicolon.code(), "Semicolon"),
    (LwjglKey::Apostrophe.code(), "Quote"),
    (LwjglKey::Grave.code(), "Backquote"),
    (LwjglKey::LShift.code(), "ShiftLeft"),
    (LwjglKey::Backslash.code(), "Backslash"),
    (LwjglKey::Z.code(), "KeyZ"),
    (LwjglKey::X.code(), "KeyX"),
    (LwjglKey::C.code(), "KeyC"),
    (LwjglKey::V.code(), "KeyV"),
    (LwjglKey::B.code(), "KeyB"),
    (LwjglKey::N.code(), "KeyN"),
    (LwjglKey::M.code(), "KeyM"),
    (LwjglKey::Comma.code(), "Comma"),
    (LwjglKey::Period.code(), "Period"),
    (LwjglKey::Slash.code(), "Slash"),
    (LwjglKey::RShift.code(), "ShiftRight"),
    (LwjglKey::Multiply.code(), "NumpadMultiply"),
    (LwjglKey::LMenu.code(), "AltLeft"),
    (LwjglKey::Space.code(), "Space"),
    (LwjglKey::Capital.code(), "CapsLock"),
    (LwjglKey::F1.code(), "F1"),
    (LwjglKey::F2.code(), "F2"),
    (LwjglKey::F3.code(), "F3"),
    (LwjglKey::F4.code(), "F4"),
    (LwjglKey::F5.code(), "F5"),
    (LwjglKey::F6.code(), "F6"),
    (LwjglKey::F7.code(), "F7"),
    (LwjglKey::F8.code(), "F8"),
    (LwjglKey::F9.code(), "F9"),
    (LwjglKey::F10.code(), "F10"),
    (LwjglKey::NumLock.code(), "NumLock"),
    (LwjglKey::Scroll.code(), "ScrollLock"),
    (LwjglKey::Numpad7.code(), "Numpad7"),
    (LwjglKey::Numpad8.code(), "Numpad8"),
    (LwjglKey::Numpad9.code(), "Numpad9"),
    (LwjglKey::Subtract.code(), "NumpadSubtract"),
    (LwjglKey::Numpad4.code(), "Numpad4"),
    (LwjglKey::Numpad5.code(), "Numpad5"),
    (LwjglKey::Numpad6.code(), "Numpad6"),
    (LwjglKey::Add.code(), "NumpadAdd"),
    (LwjglKey::Numpad1.code(), "Numpad1"),
    (LwjglKey::Numpad2.code(), "Numpad2"),
    (LwjglKey::Numpad3.code(), "Numpad3"),
    (LwjglKey::Numpad0.code(), "Numpad0"),
    (LwjglKey::Decimal.code(), "NumpadDecimal"),
    (LwjglKey::F11.code(), "F11"),
    (LwjglKey::F12.code(), "F12"),
    (LwjglKey::F13.code(), "F13"),
    (LwjglKey::F14.code(), "F14"),
    (LwjglKey::F15.code(), "F15"),
    (LwjglKey::F16.code(), "F16"),
    (LwjglKey::F17.code(), "F17"),
    (LwjglKey::F18.code(), "F18"),
    (LwjglKey::F19.code(), "F19"),
    (LwjglKey::NumpadEquals.code(), "NumpadEqual"),
    (LwjglKey::NumpadEnter.code(), "NumpadEnter"),
    (LwjglKey::RControl.code(), "ControlRight"),
    (LwjglKey::NumpadComma.code(), "NumpadComma"),
    (LwjglKey::Divide.code(), "NumpadDivide"),
    (LwjglKey::SysRq.code(), "PrintScreen"),
    (LwjglKey::RMenu.code(), "AltRight"),
    (LwjglKey::Pause.code(), "Pause"),
    (LwjglKey::Home.code(), "Home"),
    (LwjglKey::Up.code(), "ArrowUp"),
    (LwjglKey::Prior.code(), "PageUp"),
    (LwjglKey::Left.code(), "ArrowLeft"),
    (LwjglKey::Right.code(), "ArrowRight"),
    (LwjglKey::End.code(), "End"),
    (LwjglKey::Down.code(), "ArrowDown"),
    (LwjglKey::Next.code(), "PageDown"),
    (LwjglKey::Insert.code(), "Insert"),
    (LwjglKey::Delete.code(), "Delete"),
    (LwjglKey::LMeta.code(), "SuperLeft"),
    (LwjglKey::RMeta.code(), "SuperRight"),
    (LwjglKey::Apps.code(), "ContextMenu"),
];

/// Maps a winit `KeyCode` / W3C DOM `KeyboardEvent.code` or mouse button name
/// (e.g. `"KeyW"`, `"Space"`, `"ShiftLeft"`, `"ControlLeft"`, `"Digit1"`, `"MouseLeft"`)
/// to its vanilla 1.8.9 LWJGL 2 integer keycode (`options.txt` encoding).
///
/// Matching is ASCII case-insensitive and also accepts common DOM/winit variants
/// (`"MetaLeft"`, `"OSLeft"`, `"MouseBack"`, `"MouseForward"`, `"MouseOther(N)"`)
/// as well as canonical LWJGL 2 names (`"W"`, `"LSHIFT"`, `"Button 1"`).
fn winit_key_to_lwjgl(key_name: &str) -> Option<i32> {
    let trimmed = key_name.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Exact canonical winit/DOM table lookup (case-insensitive)
    for &(code, winit_name) in WINIT_KEY_MAPPINGS {
        if winit_name.eq_ignore_ascii_case(trimmed) {
            return Some(code);
        }
    }

    // Additional winit / W3C DOM aliases & dynamic `MouseOther(N)`
    let upper = trimmed.to_ascii_uppercase();
    if let Some(inner) = upper
        .strip_prefix("MOUSEOTHER(")
        .and_then(|s| s.strip_suffix(')'))
        && let Ok(idx) = inner.trim().parse::<u8>()
        && idx < 100
    {
        return Some(i32::from(idx) - 100);
    }

    match upper.as_str() {
        "METALEFT" | "OSLEFT" => return Some(LwjglKey::LMeta.code()),
        "METARIGHT" | "OSRIGHT" => return Some(LwjglKey::RMeta.code()),
        "MOUSEBUTTONLEFT" => return Some(LwjglKey::MouseLeft.code()),
        "MOUSEBUTTONRIGHT" => return Some(LwjglKey::MouseRight.code()),
        "MOUSEBUTTONMIDDLE" => return Some(LwjglKey::MouseMiddle.code()),
        "MOUSEBACK" | "MOUSEBUTTONBACK" => return Some(LwjglKey::Mouse4.code()),
        "MOUSEFORWARD" | "MOUSEBUTTONFORWARD" => return Some(LwjglKey::Mouse5.code()),
        "UNIDENTIFIED" => return Some(LwjglKey::None.code()),
        _ => {}
    }

    // Fallback to LWJGL 2 key name / "Button N" / "MouseN" parser
    lwjgl_from_name(trimmed)
}

/// Maps a vanilla 1.8.9 LWJGL 2 integer keycode back to its canonical winit `KeyCode` /
/// W3C DOM `KeyboardEvent.code` or mouse button name (`"KeyW"`, `"Space"`, `"ShiftLeft"`,
/// `"Digit1"`, `"MouseLeft"`, etc.).
fn lwjgl_to_winit_key(keycode: i32) -> Option<&'static str> {
    WINIT_KEY_MAPPINGS
        .iter()
        .find_map(|&(code, name)| (code == keycode).then_some(name))
}

/// Formats a vanilla 1.8.9 LWJGL 2 keycode as its Controls-screen display label
/// (e.g. `17` -> `"W"`, `57` -> `"SPACE"`, `42` -> `"LSHIFT"`, `-100` -> `"Button 1"`).
#[cfg(test)]
#[inline]
fn lwjgl_to_display_label(keycode: i32) -> String {
    vanilla_key_display_string(keycode)
}

/// Converts a winit/DOM key name directly into its vanilla 1.8.9 Controls display label
/// (e.g. `"KeyW"` -> `"W"`, `"Space"` -> `"SPACE"`, `"ShiftLeft"` -> `"LSHIFT"`,
/// `"MouseLeft"` -> `"Button 1"`).
#[cfg(test)]
fn winit_key_to_display_label(key_name: &str) -> Option<String> {
    winit_key_to_lwjgl(key_name).map(vanilla_key_display_string)
}

/// Type alias exposing [`KeybindMap`] as `KeybindRegistry` for live Controls integration.
pub type KeybindRegistry = KeybindMap;

// ============================================================================
// 2. Vanilla 1.8.9 Keybind Registry (All 33 Keybinds + Conflict Detection)
// ============================================================================

/// Vanilla 1.8.9 keybinding categories (`GameSettings.java`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeybindCategory {
    Movement,
    Gameplay,
    Inventory,
    Multiplayer,
    Misc,
    Stream,
}

impl KeybindCategory {
    /// Returns the exact vanilla 1.8.9 translation key (`"key.categories.*"`).
    pub const fn translation_key(self) -> &'static str {
        match self {
            Self::Movement => "key.categories.movement",
            Self::Gameplay => "key.categories.gameplay",
            Self::Inventory => "key.categories.inventory",
            Self::Multiplayer => "key.categories.multiplayer",
            Self::Misc => "key.categories.misc",
            Self::Stream => "key.categories.stream",
        }
    }
}

/// All 33 vanilla Minecraft 1.8.9 keybindings in exact
/// `GameSettings.keyBindings` array order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(usize)]
pub enum KeybindAction {
    Attack = 0,
    UseItem = 1,
    Forward = 2,
    Left = 3,
    Back = 4,
    Right = 5,
    Jump = 6,
    Sneak = 7,
    Sprint = 8,
    Drop = 9,
    Inventory = 10,
    Chat = 11,
    PlayerList = 12,
    PickBlock = 13,
    Command = 14,
    Screenshot = 15,
    TogglePerspective = 16,
    SmoothCamera = 17,
    StreamStartStop = 18,
    StreamPauseUnpause = 19,
    StreamCommercials = 20,
    StreamToggleMic = 21,
    Fullscreen = 22,
    SpectatorOutlines = 23,
    Hotbar1 = 24,
    Hotbar2 = 25,
    Hotbar3 = 26,
    Hotbar4 = 27,
    Hotbar5 = 28,
    Hotbar6 = 29,
    Hotbar7 = 30,
    Hotbar8 = 31,
    Hotbar9 = 32,
}

impl KeybindAction {
    /// Exact number of vanilla Minecraft 1.8.9 keybinds (`33`).
    pub const COUNT: usize = 33;

    /// All 33 vanilla keybinds in exact `GameSettings.keyBindings` serialization order.
    pub const ALL: [Self; Self::COUNT] = [
        Self::Attack,
        Self::UseItem,
        Self::Forward,
        Self::Left,
        Self::Back,
        Self::Right,
        Self::Jump,
        Self::Sneak,
        Self::Sprint,
        Self::Drop,
        Self::Inventory,
        Self::Chat,
        Self::PlayerList,
        Self::PickBlock,
        Self::Command,
        Self::Screenshot,
        Self::TogglePerspective,
        Self::SmoothCamera,
        Self::StreamStartStop,
        Self::StreamPauseUnpause,
        Self::StreamCommercials,
        Self::StreamToggleMic,
        Self::Fullscreen,
        Self::SpectatorOutlines,
        Self::Hotbar1,
        Self::Hotbar2,
        Self::Hotbar3,
        Self::Hotbar4,
        Self::Hotbar5,
        Self::Hotbar6,
        Self::Hotbar7,
        Self::Hotbar8,
        Self::Hotbar9,
    ];

    /// Returns the exact vanilla `KeyBinding.keyDescription` (e.g. `"key.forward"`).
    pub const fn description(self) -> &'static str {
        match self {
            Self::Attack => "key.attack",
            Self::UseItem => "key.use",
            Self::Forward => "key.forward",
            Self::Left => "key.left",
            Self::Back => "key.back",
            Self::Right => "key.right",
            Self::Jump => "key.jump",
            Self::Sneak => "key.sneak",
            Self::Sprint => "key.sprint",
            Self::Drop => "key.drop",
            Self::Inventory => "key.inventory",
            Self::Chat => "key.chat",
            Self::PlayerList => "key.playerlist",
            Self::PickBlock => "key.pickItem",
            Self::Command => "key.command",
            Self::Screenshot => "key.screenshot",
            Self::TogglePerspective => "key.togglePerspective",
            Self::SmoothCamera => "key.smoothCamera",
            Self::StreamStartStop => "key.streamStartStop",
            Self::StreamPauseUnpause => "key.streamPauseUnpause",
            Self::StreamCommercials => "key.streamCommercial",
            Self::StreamToggleMic => "key.streamToggleMic",
            Self::Fullscreen => "key.fullscreen",
            Self::SpectatorOutlines => "key.spectatorOutlines",
            Self::Hotbar1 => "key.hotbar.1",
            Self::Hotbar2 => "key.hotbar.2",
            Self::Hotbar3 => "key.hotbar.3",
            Self::Hotbar4 => "key.hotbar.4",
            Self::Hotbar5 => "key.hotbar.5",
            Self::Hotbar6 => "key.hotbar.6",
            Self::Hotbar7 => "key.hotbar.7",
            Self::Hotbar8 => "key.hotbar.8",
            Self::Hotbar9 => "key.hotbar.9",
        }
    }

    /// Returns the exact `options.txt` key name (`"key_" + description`, e.g. `"key_key.forward"`).
    pub const fn options_key(self) -> &'static str {
        match self {
            Self::Attack => "key_key.attack",
            Self::UseItem => "key_key.use",
            Self::Forward => "key_key.forward",
            Self::Left => "key_key.left",
            Self::Back => "key_key.back",
            Self::Right => "key_key.right",
            Self::Jump => "key_key.jump",
            Self::Sneak => "key_key.sneak",
            Self::Sprint => "key_key.sprint",
            Self::Drop => "key_key.drop",
            Self::Inventory => "key_key.inventory",
            Self::Chat => "key_key.chat",
            Self::PlayerList => "key_key.playerlist",
            Self::PickBlock => "key_key.pickItem",
            Self::Command => "key_key.command",
            Self::Screenshot => "key_key.screenshot",
            Self::TogglePerspective => "key_key.togglePerspective",
            Self::SmoothCamera => "key_key.smoothCamera",
            Self::StreamStartStop => "key_key.streamStartStop",
            Self::StreamPauseUnpause => "key_key.streamPauseUnpause",
            Self::StreamCommercials => "key_key.streamCommercial",
            Self::StreamToggleMic => "key_key.streamToggleMic",
            Self::Fullscreen => "key_key.fullscreen",
            Self::SpectatorOutlines => "key_key.spectatorOutlines",
            Self::Hotbar1 => "key_key.hotbar.1",
            Self::Hotbar2 => "key_key.hotbar.2",
            Self::Hotbar3 => "key_key.hotbar.3",
            Self::Hotbar4 => "key_key.hotbar.4",
            Self::Hotbar5 => "key_key.hotbar.5",
            Self::Hotbar6 => "key_key.hotbar.6",
            Self::Hotbar7 => "key_key.hotbar.7",
            Self::Hotbar8 => "key_key.hotbar.8",
            Self::Hotbar9 => "key_key.hotbar.9",
        }
    }

    /// Returns the vanilla 1.8.9 category for this keybind.
    pub const fn category(self) -> KeybindCategory {
        match self {
            Self::Forward
            | Self::Left
            | Self::Back
            | Self::Right
            | Self::Jump
            | Self::Sneak
            | Self::Sprint => KeybindCategory::Movement,

            Self::Attack | Self::UseItem | Self::Drop | Self::PickBlock => {
                KeybindCategory::Gameplay
            }

            Self::Inventory
            | Self::Hotbar1
            | Self::Hotbar2
            | Self::Hotbar3
            | Self::Hotbar4
            | Self::Hotbar5
            | Self::Hotbar6
            | Self::Hotbar7
            | Self::Hotbar8
            | Self::Hotbar9 => KeybindCategory::Inventory,

            Self::Chat | Self::PlayerList | Self::Command => KeybindCategory::Multiplayer,

            Self::Screenshot
            | Self::TogglePerspective
            | Self::SmoothCamera
            | Self::Fullscreen
            | Self::SpectatorOutlines => KeybindCategory::Misc,

            Self::StreamStartStop
            | Self::StreamPauseUnpause
            | Self::StreamCommercials
            | Self::StreamToggleMic => KeybindCategory::Stream,
        }
    }

    /// Returns the default [`LwjglKey`] for this keybind in vanilla 1.8.9.
    pub const fn default_key(self) -> LwjglKey {
        match self {
            Self::Attack => LwjglKey::MouseLeft,
            Self::UseItem => LwjglKey::MouseRight,
            Self::Forward => LwjglKey::W,
            Self::Left => LwjglKey::A,
            Self::Back => LwjglKey::S,
            Self::Right => LwjglKey::D,
            Self::Jump => LwjglKey::Space,
            Self::Sneak => LwjglKey::LShift,
            Self::Sprint => LwjglKey::LControl,
            Self::Drop => LwjglKey::Q,
            Self::Inventory => LwjglKey::E,
            Self::Chat => LwjglKey::T,
            Self::PlayerList => LwjglKey::Tab,
            Self::PickBlock => LwjglKey::MouseMiddle,
            Self::Command => LwjglKey::Slash,
            Self::Screenshot => LwjglKey::F2,
            Self::TogglePerspective => LwjglKey::F5,
            Self::SmoothCamera => LwjglKey::None,
            Self::StreamStartStop => LwjglKey::F6,
            Self::StreamPauseUnpause => LwjglKey::F7,
            Self::StreamCommercials => LwjglKey::None,
            Self::StreamToggleMic => LwjglKey::None,
            Self::Fullscreen => LwjglKey::F11,
            Self::SpectatorOutlines => LwjglKey::None,
            Self::Hotbar1 => LwjglKey::Key1,
            Self::Hotbar2 => LwjglKey::Key2,
            Self::Hotbar3 => LwjglKey::Key3,
            Self::Hotbar4 => LwjglKey::Key4,
            Self::Hotbar5 => LwjglKey::Key5,
            Self::Hotbar6 => LwjglKey::Key6,
            Self::Hotbar7 => LwjglKey::Key7,
            Self::Hotbar8 => LwjglKey::Key8,
            Self::Hotbar9 => LwjglKey::Key9,
        }
    }

    /// Returns the default raw LWJGL 2 integer keycode for this action.
    #[inline]
    pub const fn default_keycode(self) -> i32 {
        self.default_key().code()
    }

    /// Looks up a [`KeybindAction`] by its vanilla `key.*` description.
    pub fn from_description(desc: &str) -> Option<Self> {
        match desc {
            "key.attack" => Some(Self::Attack),
            "key.use" => Some(Self::UseItem),
            "key.forward" => Some(Self::Forward),
            "key.left" => Some(Self::Left),
            "key.back" => Some(Self::Back),
            "key.right" => Some(Self::Right),
            "key.jump" => Some(Self::Jump),
            "key.sneak" => Some(Self::Sneak),
            "key.sprint" => Some(Self::Sprint),
            "key.drop" => Some(Self::Drop),
            "key.inventory" => Some(Self::Inventory),
            "key.chat" => Some(Self::Chat),
            "key.playerlist" => Some(Self::PlayerList),
            "key.pickItem" => Some(Self::PickBlock),
            "key.command" => Some(Self::Command),
            "key.screenshot" => Some(Self::Screenshot),
            "key.togglePerspective" => Some(Self::TogglePerspective),
            "key.smoothCamera" => Some(Self::SmoothCamera),
            "key.streamStartStop" => Some(Self::StreamStartStop),
            "key.streamPauseUnpause" => Some(Self::StreamPauseUnpause),
            "key.streamCommercial" => Some(Self::StreamCommercials),
            "key.streamToggleMic" => Some(Self::StreamToggleMic),
            "key.fullscreen" => Some(Self::Fullscreen),
            "key.spectatorOutlines" => Some(Self::SpectatorOutlines),
            "key.hotbar.1" => Some(Self::Hotbar1),
            "key.hotbar.2" => Some(Self::Hotbar2),
            "key.hotbar.3" => Some(Self::Hotbar3),
            "key.hotbar.4" => Some(Self::Hotbar4),
            "key.hotbar.5" => Some(Self::Hotbar5),
            "key.hotbar.6" => Some(Self::Hotbar6),
            "key.hotbar.7" => Some(Self::Hotbar7),
            "key.hotbar.8" => Some(Self::Hotbar8),
            "key.hotbar.9" => Some(Self::Hotbar9),
            _ => None,
        }
    }

    /// Looks up a [`KeybindAction`] by its `options.txt` `key_key.*` key.
    #[inline]
    pub fn from_options_key(key: &str) -> Option<Self> {
        key.strip_prefix("key_").and_then(Self::from_description)
    }
}

/// Complete registry of all 33 vanilla 1.8.9 keybindings with rebinding,
/// unbinding, conflict detection, reset, and `options.txt` `key_key.*`
/// serialization/parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeybindMap {
    bindings: [i32; KeybindAction::COUNT],
}

impl Default for KeybindMap {
    fn default() -> Self {
        Self::new()
    }
}

impl KeybindMap {
    /// Creates a [`KeybindMap`] populated with all 33 exact vanilla 1.8.9 defaults.
    pub const fn new() -> Self {
        let mut bindings = [0i32; KeybindAction::COUNT];
        let mut i = 0;
        while i < KeybindAction::COUNT {
            bindings[i] = KeybindAction::ALL[i].default_keycode();
            i += 1;
        }
        Self { bindings }
    }

    /// Returns the raw LWJGL 2 keycode currently bound to `action`.
    #[inline]
    pub const fn get(&self, action: KeybindAction) -> i32 {
        self.bindings[action as usize]
    }

    /// Returns the [`LwjglKey`] bound to `action` if it maps to a known constant.
    #[inline]
    pub const fn get_key(&self, action: KeybindAction) -> Option<LwjglKey> {
        LwjglKey::from_code(self.bindings[action as usize])
    }

    /// Rebinds `action` to a raw LWJGL 2 integer keycode (`0` unbinds).
    #[inline]
    pub fn rebind(&mut self, action: KeybindAction, keycode: i32) {
        self.bindings[action as usize] = keycode;
    }

    /// Rebinds `action` to a typed [`LwjglKey`].
    #[inline]
    pub fn rebind_key(&mut self, action: KeybindAction, key: LwjglKey) {
        self.bindings[action as usize] = key.code();
    }

    /// Unbinds `action` by setting its keycode to `0` (`LwjglKey::None`).
    #[inline]
    pub fn unbind(&mut self, action: KeybindAction) {
        self.bindings[action as usize] = LwjglKey::None.code();
    }

    /// Returns `true` if `action` is currently unbound (`keycode == 0`).
    #[inline]
    pub const fn is_unbound(&self, action: KeybindAction) -> bool {
        self.bindings[action as usize] == 0
    }

    /// Returns `true` if `action` is still bound to its vanilla 1.8.9 default.
    #[inline]
    pub const fn is_default(&self, action: KeybindAction) -> bool {
        self.bindings[action as usize] == action.default_keycode()
    }

    /// Resets a single `action` back to its vanilla 1.8.9 default keycode.
    #[inline]
    pub fn reset(&mut self, action: KeybindAction) {
        self.bindings[action as usize] = action.default_keycode();
    }

    /// Resets all 33 keybinds back to their vanilla 1.8.9 default keycodes.
    pub fn reset_all(&mut self) {
        *self = Self::new();
    }

    /// Returns all other actions sharing the same non-zero keycode as `action`.
    ///
    /// Matches `GuiKeyBindingList.KeyEntry.drawEntry` in 1.8.9: unbound keys
    /// (`keycode == 0`) never conflict with one another.
    pub fn conflicts(&self, action: KeybindAction) -> Vec<KeybindAction> {
        let code = self.get(action);
        if code == 0 {
            return Vec::new();
        }
        KeybindAction::ALL
            .into_iter()
            .filter(|&other| other != action && self.get(other) == code)
            .collect()
    }

    /// Returns `true` if any other action is bound to the same non-zero keycode.
    pub fn has_conflict(&self, action: KeybindAction) -> bool {
        let code = self.get(action);
        if code == 0 {
            return false;
        }
        KeybindAction::ALL
            .into_iter()
            .any(|other| other != action && self.get(other) == code)
    }

    /// Returns every non-zero keycode bound to two or more actions, along with
    /// all actions sharing that keycode in canonical [`KeybindAction::ALL`] order.
    pub fn all_conflicts(&self) -> Vec<(i32, Vec<KeybindAction>)> {
        let mut seen_codes: Vec<i32> = Vec::new();
        let mut result = Vec::new();
        for action in KeybindAction::ALL {
            let code = self.get(action);
            if code == 0 || seen_codes.contains(&code) {
                continue;
            }
            let group = self.actions_for_keycode(code);
            if group.len() >= 2 {
                seen_codes.push(code);
                result.push((code, group));
            }
        }
        result
    }

    /// Returns all actions currently bound to `keycode` (empty when `keycode == 0`).
    pub fn actions_for_keycode(&self, keycode: i32) -> Vec<KeybindAction> {
        if keycode == 0 {
            return Vec::new();
        }
        KeybindAction::ALL
            .into_iter()
            .filter(|&action| self.get(action) == keycode)
            .collect()
    }

    /// Returns the vanilla display string for the key currently bound to `action`.
    pub fn display_string(&self, action: KeybindAction) -> String {
        vanilla_key_display_string(self.get(action))
    }

    /// Rebinds `action` from a winit/DOM key name (e.g. `"KeyR"`, `"ShiftLeft"`, `"Mouse4"`).
    /// Returns `true` if `key_name` mapped to a valid LWJGL 2 keycode and the binding was updated.
    pub fn rebind_winit_key(&mut self, action: KeybindAction, key_name: &str) -> bool {
        if let Some(code) = winit_key_to_lwjgl(key_name) {
            self.rebind(action, code);
            true
        } else {
            false
        }
    }

    /// Returns the canonical winit/DOM key name currently bound to `action`, if mapped.
    pub fn winit_key_name(&self, action: KeybindAction) -> Option<&'static str> {
        lwjgl_to_winit_key(self.get(action))
    }

    /// Returns `true` if `key_name` (winit/DOM name) matches the non-zero keycode bound to `action`.
    pub fn matches_winit_key(&self, action: KeybindAction, key_name: &str) -> bool {
        let bound = self.get(action);
        bound != 0 && winit_key_to_lwjgl(key_name) == Some(bound)
    }

    /// Returns all actions currently bound to the given winit/DOM `key_name`.
    pub fn actions_for_winit_key(&self, key_name: &str) -> Vec<KeybindAction> {
        match winit_key_to_lwjgl(key_name) {
            Some(code) => self.actions_for_keycode(code),
            None => Vec::new(),
        }
    }

    /// Iterates over all 33 `(KeybindAction, keycode)` pairs in canonical
    /// `GameSettings.keyBindings` order.
    pub fn iter(&self) -> impl Iterator<Item = (KeybindAction, i32)> + '_ {
        KeybindAction::ALL
            .into_iter()
            .map(|action| (action, self.get(action)))
    }

    /// Serializes all 33 keybinds to vanilla 1.8.9 `options.txt` lines
    /// (`key_key.<name>:<keycode>\n`) in exact `GameSettings.keyBindings` order.
    pub fn to_options_txt(&self) -> String {
        let mut out = String::with_capacity(KeybindAction::COUNT * 28);
        for action in KeybindAction::ALL {
            let _ = writeln!(out, "{}:{}", action.options_key(), self.get(action));
        }
        out
    }

    /// Parses `key_key.*:<i32>` lines from an `options.txt` document and
    /// overlays valid bindings onto `self`, skipping non-keybind or malformed
    /// lines just like `GameSettings.loadOptions()`.
    pub fn parse_options_txt_into(&mut self, text: &str) {
        for raw_line in text.lines() {
            let line = raw_line.trim_end_matches('\r');
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            if let Some(action) = KeybindAction::from_options_key(key)
                && let Ok(code) = value.trim().parse::<i32>()
            {
                self.rebind(action, code);
            }
        }
    }

    /// Parses an `options.txt` document starting from vanilla 1.8.9 defaults
    /// and overlaying every valid `key_key.*:<i32>` entry.
    pub fn from_options_txt(text: &str) -> Self {
        let mut map = Self::new();
        map.parse_options_txt_into(text);
        map
    }
}

/// Runtime keybind press/click tracker mirroring `net.minecraft.client.settings.KeyBinding`
/// (`pressed` + `pressTime` queue, `onTick`, `setKeyBindState`, `isPressed`, `unPressAllKeys`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeybindInputState {
    pressed: [bool; KeybindAction::COUNT],
    press_time: [u32; KeybindAction::COUNT],
}

impl Default for KeybindInputState {
    fn default() -> Self {
        Self::new()
    }
}

impl KeybindInputState {
    pub const fn new() -> Self {
        Self {
            pressed: [false; KeybindAction::COUNT],
            press_time: [0; KeybindAction::COUNT],
        }
    }

    /// Mirrors `KeyBinding.setKeyBindState(int keyCode, boolean pressed)`.
    pub fn set_key_bind_state(&mut self, keybinds: &KeybindMap, keycode: i32, is_pressed: bool) {
        if keycode == 0 {
            return;
        }
        for action in KeybindAction::ALL {
            if keybinds.get(action) == keycode {
                self.pressed[action as usize] = is_pressed;
            }
        }
    }

    /// Mirrors `KeyBinding.onTick(int keyCode)` (increments click queue on keydown).
    pub fn on_tick(&mut self, keybinds: &KeybindMap, keycode: i32) {
        if keycode == 0 {
            return;
        }
        for action in KeybindAction::ALL {
            if keybinds.get(action) == keycode {
                self.press_time[action as usize] =
                    self.press_time[action as usize].saturating_add(1);
            }
        }
    }

    /// Mirrors `KeyBinding.isKeyDown()`.
    #[inline]
    pub const fn is_key_down(&self, action: KeybindAction) -> bool {
        self.pressed[action as usize]
    }

    /// Mirrors `KeyBinding.isPressed()`: consumes one queued press and returns `true`.
    #[inline]
    pub fn is_pressed(&mut self, action: KeybindAction) -> bool {
        let count = &mut self.press_time[action as usize];
        if *count == 0 {
            false
        } else {
            *count -= 1;
            true
        }
    }

    /// Mirrors `KeyBinding.unPressAllKeys()`.
    pub fn unpress_all(&mut self) {
        self.pressed = [false; KeybindAction::COUNT];
        self.press_time = [0; KeybindAction::COUNT];
    }
}

// ============================================================================
// 3. Exact 1.8.9 F3 Debug Chord Dispatcher
// ============================================================================

/// Default `F3+C` hold duration (6 seconds) required to trigger a manual debug
/// crash (`Minecraft.java:1434`, `debugCrashKeyPressTime >= 6000L`).
pub const DEBUG_CRASH_HOLD_MS: u64 = 6_000;

/// Original 1.8.9 `Minecraft.java` `debugCrashKeyPressTime` threshold (`6000L` ms).
pub const DEBUG_CRASH_HOLD_MS_VANILLA_1_8_9: u64 = 6_000;

/// Actions dispatched by the F3 debug chord state machine (`Minecraft.java:1433-1515`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum F3ChordAction {
    /// `F3` pressed -> immediately toggles `gameSettings.showDebugInfo` (`Minecraft.java:1511-1515`).
    ToggleDebugHud {
        /// `Shift+F3` -> `gameSettings.showDebugProfilerChart`
        profiler_chart: bool,
        /// `Alt+F3` -> `gameSettings.showLagometer`
        lagometer: bool,
    },
    /// `F3+A` -> `renderGlobal.loadRenderers()` (silent in 1.8.9).
    ReloadChunks,
    /// `F3+B` -> `renderManager.setDebugBoundingBox(...)` (silent in 1.8.9).
    ToggleEntityHitboxes,
    /// `F3+D` -> Clear chat history (`ingameGUI.getChatGUI().clearChatMessages()`).
    ClearChat,
    /// `F3+F` (`+1`) / `F3+Shift+F` (`-1`) -> adjust render distance (silent in 1.8.9).
    CycleRenderDistance(i8),
    /// `F3+H` -> toggle `advancedItemTooltips` (silent in 1.8.9).
    ToggleAdvancedTooltips,
    /// `F3+P` -> toggle `pauseOnLostFocus` (silent in 1.8.9).
    TogglePauseOnLostFocus,
    /// `F3+S` -> `refreshResources()` (silent in 1.8.9).
    ReloadSoundAndResources,
    /// `F3+T` -> `refreshResources()` (silent in 1.8.9).
    ReloadResources,
    /// Retained for API compatibility; vanilla 1.8.9 does not emit a chat warning on `F3+C` press.
    DebugCrashWarning,
    /// Retained for API compatibility; vanilla 1.8.9 does not copy coordinates on early `F3+C` release.
    CopyDebugCoords,
    /// `F3+C` held continuously for 6 seconds (`6_000` ms) -> trigger manual debug crash.
    TriggerDebugCrash,
}

impl F3ChordAction {
    /// Returns the vanilla 1.8.9 static feedback string, if any.
    ///
    /// Vanilla 1.8.9 (`Minecraft.java:1433-1515`) does not print `[Debug]:` chat messages
    /// for F3 chords (those were added in 1.10+); only `TriggerDebugCrash` carries the
    /// vanilla crash report title `"Manually triggered debug crash"`.
    pub const fn static_feedback(self) -> Option<&'static str> {
        match self {
            Self::TriggerDebugCrash => Some("Manually triggered debug crash"),
            Self::ToggleDebugHud { .. }
            | Self::ReloadChunks
            | Self::ToggleEntityHitboxes
            | Self::ClearChat
            | Self::CycleRenderDistance(_)
            | Self::ToggleAdvancedTooltips
            | Self::TogglePauseOnLostFocus
            | Self::ReloadSoundAndResources
            | Self::ReloadResources
            | Self::DebugCrashWarning
            | Self::CopyDebugCoords => None,
        }
    }

    /// Returns vanilla 1.8.9 toggle feedback for F3 chords (`None` in 1.8.9, since
    /// `[Debug]:` chat messages were added in 1.10+).
    pub fn toggle_feedback(self, _enabled: bool) -> Option<&'static str> {
        self.static_feedback()
    }

    /// Formats the render distance string (retained for API compatibility; vanilla 1.8.9
    /// `F3+F` does not print a chat message).
    pub fn render_distance_feedback(new_render_distance: u8) -> String {
        format!("RenderDistance: {new_render_distance}")
    }
}

/// Applies a `CycleRenderDistance(delta)` step clamped to `[min_chunks, max_chunks]`
/// (vanilla 1.8.9 uses `min = 2`, `max = 16` or `32` on 64-bit JVMs).
#[cfg(test)]
#[inline]
fn cycle_render_distance(current: u8, delta: i8, min_chunks: u8, max_chunks: u8) -> u8 {
    let next = i16::from(current) + i16::from(delta);
    next.clamp(i16::from(min_chunks), i16::from(max_chunks)) as u8
}

/// Stateful 1.8.9 F3 debug chord dispatcher implementing `actionKeyF3` release
/// suppression and `F3+C` timed crash / coordinate-copy handling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct F3ChordState {
    f3_down: bool,
    action_key_f3: bool,
    lshift_down: bool,
    rshift_down: bool,
    lalt_down: bool,
    ralt_down: bool,
    c_down: bool,
    debug_crash_press_time_ms: Option<u64>,
    debug_crash_hold_ms: u64,
}

impl Default for F3ChordState {
    fn default() -> Self {
        Self::new()
    }
}

impl F3ChordState {
    /// Creates a new [`F3ChordState`] with the default 10-second `F3+C` crash
    /// hold threshold ([`DEBUG_CRASH_HOLD_MS`]).
    pub const fn new() -> Self {
        Self::with_crash_hold_ms(DEBUG_CRASH_HOLD_MS)
    }

    /// Creates a new [`F3ChordState`] with a custom `F3+C` hold threshold in
    /// milliseconds (e.g. [`DEBUG_CRASH_HOLD_MS_VANILLA_1_8_9`] = `6_000`).
    pub const fn with_crash_hold_ms(debug_crash_hold_ms: u64) -> Self {
        Self {
            f3_down: false,
            action_key_f3: false,
            lshift_down: false,
            rshift_down: false,
            lalt_down: false,
            ralt_down: false,
            c_down: false,
            debug_crash_press_time_ms: None,
            debug_crash_hold_ms,
        }
    }

    /// Returns `true` while F3 is held down.
    #[inline]
    pub const fn is_f3_down(&self) -> bool {
        self.f3_down
    }

    /// Returns `true` if an F3 chord has fired during the current F3 hold,
    /// meaning releasing F3 will suppress toggling the debug HUD.
    #[inline]
    pub const fn action_key_f3(&self) -> bool {
        self.action_key_f3
    }

    /// Returns `true` if either Left Shift or Right Shift is currently held.
    #[inline]
    pub const fn is_shift_down(&self) -> bool {
        self.lshift_down || self.rshift_down
    }

    /// Returns `true` if either Left Alt or Right Alt is currently held.
    #[inline]
    pub const fn is_alt_down(&self) -> bool {
        self.lalt_down || self.ralt_down
    }

    /// Returns the timestamp (in milliseconds) when the current `F3+C` hold
    /// started, if active.
    #[inline]
    pub const fn debug_crash_press_time_ms(&self) -> Option<u64> {
        self.debug_crash_press_time_ms
    }

    /// Returns the configured `F3+C` crash hold duration in milliseconds.
    #[inline]
    pub const fn debug_crash_hold_ms(&self) -> u64 {
        self.debug_crash_hold_ms
    }

    /// Resets all held-key and chord state (e.g. when the game loses window
    /// focus or opens a modal GUI screen).
    pub fn reset(&mut self) {
        self.f3_down = false;
        self.action_key_f3 = false;
        self.lshift_down = false;
        self.rshift_down = false;
        self.lalt_down = false;
        self.ralt_down = false;
        self.c_down = false;
        self.debug_crash_press_time_ms = None;
    }

    /// Processes a single LWJGL 2 keyboard press/release event at `now_ms`, matching
    /// vanilla Minecraft 1.8.9 `Minecraft.java:1433-1515`:
    ///
    /// - Pressing `F3` immediately toggles the debug HUD (`ToggleDebugHud`) with the
    ///   current Shift (`profiler_chart`) and Alt (`lagometer`) modifier state.
    /// - Pressing a chord key (`A`, `B`, `D`, `F`, `H`, `P`, `S`, `T`) while `F3` is
    ///   held dispatches the corresponding [`F3ChordAction`].
    /// - Holding `F3+C` continuously for `debug_crash_hold_ms` (`6_000` ms default)
    ///   emits [`F3ChordAction::TriggerDebugCrash`]; releasing early cancels silently
    ///   (no 1.13+ `CopyDebugCoords` and no 1.10+ chat warning).
    pub fn on_key_event(
        &mut self,
        keycode: i32,
        pressed: bool,
        is_repeat: bool,
        now_ms: u64,
    ) -> Option<F3ChordAction> {
        // Track modifier state regardless of repeat flag.
        match keycode {
            x if x == LwjglKey::LShift.code() => self.lshift_down = pressed,
            x if x == LwjglKey::RShift.code() => self.rshift_down = pressed,
            x if x == LwjglKey::LMenu.code() => self.lalt_down = pressed,
            x if x == LwjglKey::RMenu.code() => self.ralt_down = pressed,
            _ => {}
        }

        // Handle F3 press and release (Minecraft.java:1433-1443, 1511-1515).
        if keycode == LwjglKey::F3.code() {
            if pressed {
                if !is_repeat && !self.f3_down {
                    self.f3_down = true;
                    self.action_key_f3 = false;
                    // If C was already held before F3 went down, arm the 6s crash timer.
                    if self.c_down && self.debug_crash_press_time_ms.is_none() {
                        self.debug_crash_press_time_ms = Some(now_ms);
                    }
                    // Vanilla 1.8.9 toggles the debug HUD immediately on F3 key press.
                    return Some(F3ChordAction::ToggleDebugHud {
                        profiler_chart: self.is_shift_down(),
                        lagometer: self.is_alt_down(),
                    });
                }
                return self.tick(now_ms);
            }

            // F3 released: check if F3+C already met the crash threshold, else cancel silently.
            let active_crash_start = self.debug_crash_press_time_ms.take();
            self.f3_down = false;
            self.action_key_f3 = false;

            if let Some(start_ms) = active_crash_start
                && now_ms.saturating_sub(start_ms) >= self.debug_crash_hold_ms
            {
                return Some(F3ChordAction::TriggerDebugCrash);
            }
            return None;
        }

        // Handle C press/release for F3+C 6-second hold-to-crash (Minecraft.java:1433-1443).
        if keycode == LwjglKey::C.code() {
            if pressed {
                self.c_down = true;
                if self.f3_down && !is_repeat && self.debug_crash_press_time_ms.is_none() {
                    self.action_key_f3 = true;
                    self.debug_crash_press_time_ms = Some(now_ms);
                    return None;
                }
                return self.tick(now_ms);
            } else {
                self.c_down = false;
                if let Some(start_ms) = self.debug_crash_press_time_ms.take()
                    && now_ms.saturating_sub(start_ms) >= self.debug_crash_hold_ms
                {
                    return Some(F3ChordAction::TriggerDebugCrash);
                }
                return None;
            }
        }

        // Ignore key releases and OS key repeats for remaining F3 chords.
        if !pressed || is_repeat || !self.f3_down {
            return None;
        }

        let action = match LwjglKey::from_code(keycode) {
            Some(LwjglKey::A) => Some(F3ChordAction::ReloadChunks),
            Some(LwjglKey::B) => Some(F3ChordAction::ToggleEntityHitboxes),
            Some(LwjglKey::D) => Some(F3ChordAction::ClearChat),
            Some(LwjglKey::F) => Some(F3ChordAction::CycleRenderDistance(if self.is_shift_down() {
                -1
            } else {
                1
            })),
            Some(LwjglKey::H) => Some(F3ChordAction::ToggleAdvancedTooltips),
            Some(LwjglKey::P) => Some(F3ChordAction::TogglePauseOnLostFocus),
            Some(LwjglKey::S) => Some(F3ChordAction::ReloadSoundAndResources),
            Some(LwjglKey::T) => Some(F3ChordAction::ReloadResources),
            _ => None,
        };

        if action.is_some() {
            self.action_key_f3 = true;
        }
        action
    }

    /// Convenience wrapper around [`Self::on_key_event`] taking a typed [`LwjglKey`].
    #[inline]
    pub fn on_key(
        &mut self,
        key: LwjglKey,
        pressed: bool,
        is_repeat: bool,
        now_ms: u64,
    ) -> Option<F3ChordAction> {
        self.on_key_event(key.code(), pressed, is_repeat, now_ms)
    }

    /// Advances time-based F3 chord checks (specifically the `F3+C` hold timer).
    /// Call once per client tick or frame with monotonic millisecond time `now_ms`.
    pub fn tick(&mut self, now_ms: u64) -> Option<F3ChordAction> {
        if let Some(start_ms) = self.debug_crash_press_time_ms {
            if !self.f3_down || !self.c_down {
                self.debug_crash_press_time_ms = None;
                return None;
            }
            if now_ms.saturating_sub(start_ms) >= self.debug_crash_hold_ms {
                self.debug_crash_press_time_ms = None;
                return Some(F3ChordAction::TriggerDebugCrash);
            }
        }
        None
    }
}

// ============================================================================
// 4. Exact 1.8.9 Cinematic Smooth Camera (`MouseFilter` + `SmoothCameraFilter`)
// ============================================================================

/// Exact 1-to-1 port of `net.minecraft.util.MouseFilter` from Minecraft 1.8.9.
///
/// Low-pass velocity-damped smoothing filter used for cinematic smooth camera
/// yaw and pitch motion.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MouseFilter {
    /// Accumulated target sum (`field_76336_a` / `targetValue`).
    target_value: f32,
    /// Accumulated emitted sum (`field_76334_b` / `remainingValue`).
    remaining_value: f32,
    /// Exponentially damped rate limiter (`field_76335_c` / `lastAmount`).
    last_amount: f32,
}

impl MouseFilter {
    /// Creates a zero-initialized [`MouseFilter`].
    pub const fn new() -> Self {
        Self {
            target_value: 0.0,
            remaining_value: 0.0,
            last_amount: 0.0,
        }
    }

    /// Exact 1-to-1 port of `MouseFilter.smooth(float p_76333_1_, float p_76333_2_)`.
    ///
    /// ```java
    /// this.targetValue += p_76333_1_;
    /// p_76333_1_ = (this.targetValue - this.remainingValue) * p_76333_2_;
    /// this.lastAmount += (p_76333_1_ - this.lastAmount) * 0.5F;
    /// if (p_76333_1_ > 0.0F && p_76333_1_ > this.lastAmount
    ///     || p_76333_1_ < 0.0F && p_76333_1_ < this.lastAmount) {
    ///     p_76333_1_ = this.lastAmount;
    /// }
    /// this.remainingValue += p_76333_1_;
    /// return p_76333_1_;
    /// ```
    pub fn smooth(&mut self, mut delta: f32, sensitivity: f32) -> f32 {
        self.target_value += delta;
        delta = (self.target_value - self.remaining_value) * sensitivity;
        self.last_amount = self.last_amount + (delta - self.last_amount) * 0.5_f32;
        if (delta > 0.0_f32 && delta > self.last_amount)
            || (delta < 0.0_f32 && delta < self.last_amount)
        {
            delta = self.last_amount;
        }
        self.remaining_value += delta;
        delta
    }

    /// Exact 1-to-1 port of `MouseFilter.reset()`.
    pub fn reset(&mut self) {
        self.target_value = 0.0;
        self.remaining_value = 0.0;
        self.last_amount = 0.0;
    }

    /// Returns the internal `targetValue` (`field_76336_a`).
    #[inline]
    pub const fn target_value(&self) -> f32 {
        self.target_value
    }

    /// Returns the internal `remainingValue` (`field_76334_b`).
    #[inline]
    pub const fn remaining_value(&self) -> f32 {
        self.remaining_value
    }

    /// Returns the internal `lastAmount` (`field_76335_c`).
    #[inline]
    pub const fn last_amount(&self) -> f32 {
        self.last_amount
    }
}

/// Exact 1-to-1 port of Minecraft 1.8.9's cinematic smooth camera pipeline from
/// `EntityRenderer.updateRenderer()` and `EntityRenderer.updateCameraAndRender()`.
///
/// Wraps independent [`MouseFilter`] instances for yaw (`mouseFilterXAxis`) and
/// pitch (`mouseFilterYAxis`), tracks per-tick accumulated deltas and partial-tick
/// interpolation, and resets both filters whenever `smoothCamera` is toggled off.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SmoothCameraFilter {
    enabled: bool,
    yaw_filter: MouseFilter,
    pitch_filter: MouseFilter,
    smooth_cam_yaw: f32,
    smooth_cam_pitch: f32,
    smooth_cam_filter_x: f32,
    smooth_cam_filter_y: f32,
    smooth_cam_partial_ticks: f32,
}

impl SmoothCameraFilter {
    /// Creates a new [`SmoothCameraFilter`] with smooth camera disabled
    /// (matching vanilla `GameSettings.smoothCamera = false`).
    pub const fn new() -> Self {
        Self {
            enabled: false,
            yaw_filter: MouseFilter::new(),
            pitch_filter: MouseFilter::new(),
            smooth_cam_yaw: 0.0,
            smooth_cam_pitch: 0.0,
            smooth_cam_filter_x: 0.0,
            smooth_cam_filter_y: 0.0,
            smooth_cam_partial_ticks: 0.0,
        }
    }

    /// Returns whether cinematic smooth camera is currently enabled.
    #[inline]
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Sets `smoothCamera` on or off; immediately calls [`Self::reset`] when
    /// turning smooth camera off.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.reset();
        }
    }

    /// Toggles `smoothCamera` (mirroring `keyBindSmoothCamera.isPressed()` in
    /// `Minecraft.runTick`), automatically resetting both filters on toggle-off.
    pub fn toggle(&mut self) -> bool {
        let next = !self.enabled;
        self.set_enabled(next);
        next
    }

    /// Resets both yaw and pitch [`MouseFilter`] states and all accumulated
    /// smooth camera fields to zero.
    pub fn reset(&mut self) {
        self.yaw_filter.reset();
        self.pitch_filter.reset();
        self.smooth_cam_yaw = 0.0;
        self.smooth_cam_pitch = 0.0;
        self.smooth_cam_filter_x = 0.0;
        self.smooth_cam_filter_y = 0.0;
        self.smooth_cam_partial_ticks = 0.0;
    }

    /// Computes vanilla 1.8.9's cubic mouse sensitivity multiplier:
    /// `f = mouseSensitivity * 0.6 + 0.2; scale = f * f * f * 8.0`.
    #[inline]
    pub fn sensitivity_scale(mouse_sensitivity: f32) -> f32 {
        let f = mouse_sensitivity * 0.6_f32 + 0.2_f32;
        f * f * f * 8.0_f32
    }

    /// Exact 1-to-1 port of `EntityRenderer.updateRenderer()` lines 263-276
    /// (called once per 20 Hz game tick).
    pub fn tick(&mut self, mouse_sensitivity: f32) {
        if self.enabled {
            let scale = Self::sensitivity_scale(mouse_sensitivity);
            self.smooth_cam_filter_x = self.yaw_filter.smooth(self.smooth_cam_yaw, 0.05_f32 * scale);
            self.smooth_cam_filter_y = self
                .pitch_filter
                .smooth(self.smooth_cam_pitch, 0.05_f32 * scale);
            self.smooth_cam_partial_ticks = 0.0;
            self.smooth_cam_yaw = 0.0;
            self.smooth_cam_pitch = 0.0;
        } else {
            self.smooth_cam_filter_x = 0.0;
            self.smooth_cam_filter_y = 0.0;
            self.yaw_filter.reset();
            self.pitch_filter.reset();
        }
    }

    /// Exact 1-to-1 port of `EntityRenderer.updateCameraAndRender()` lines 848-869
    /// (called each render frame).
    ///
    /// Returns `(yaw_angles, pitch_angles)` ready to pass into `Entity.setAngles(yaw, pitch)`
    /// (where `Entity.setAngles` applies `rotationYaw += yaw * 0.15` and
    /// `rotationPitch -= pitch * 0.15`).
    pub fn apply_frame(
        &mut self,
        raw_dx: f32,
        raw_dy: f32,
        mouse_sensitivity: f32,
        invert_mouse: bool,
        partial_ticks: f32,
    ) -> (f32, f32) {
        let scale = Self::sensitivity_scale(mouse_sensitivity);
        let mut dx = raw_dx * scale;
        let mut dy = raw_dy * scale;
        let invert_sign: f32 = if invert_mouse { -1.0 } else { 1.0 };

        if self.enabled {
            self.smooth_cam_yaw += dx;
            self.smooth_cam_pitch += dy;
            let dt = partial_ticks - self.smooth_cam_partial_ticks;
            self.smooth_cam_partial_ticks = partial_ticks;
            dx = self.smooth_cam_filter_x * dt;
            dy = self.smooth_cam_filter_y * dt;
            (dx, dy * invert_sign)
        } else {
            self.smooth_cam_yaw = 0.0;
            self.smooth_cam_pitch = 0.0;
            (dx, dy * invert_sign)
        }
    }

    /// Same as [`Self::apply_frame`], additionally applying `Entity.setAngles`'s
    /// `0.15` degrees-per-unit conversion (`(delta_yaw_deg, delta_pitch_deg)`
    /// where positive `delta_pitch_deg` pitches downward, matching
    /// `rotationPitch -= pitch_angles * 0.15`).
    pub fn apply_frame_degrees(
        &mut self,
        raw_dx: f32,
        raw_dy: f32,
        mouse_sensitivity: f32,
        invert_mouse: bool,
        partial_ticks: f32,
    ) -> (f32, f32) {
        let (yaw_angles, pitch_angles) = self.apply_frame(
            raw_dx,
            raw_dy,
            mouse_sensitivity,
            invert_mouse,
            partial_ticks,
        );
        (
            (f64::from(yaw_angles) * 0.15_f64) as f32,
            -(f64::from(pitch_angles) * 0.15_f64) as f32,
        )
    }

    /// Direct per-step smoothing helper for callers driving yaw/pitch directly
    /// through the underlying [`MouseFilter`] pair when enabled, or passing
    /// deltas through unmodified when disabled.
    pub fn smooth_step(
        &mut self,
        delta_yaw: f32,
        delta_pitch: f32,
        sensitivity_factor: f32,
    ) -> (f32, f32) {
        if self.enabled {
            (
                self.yaw_filter.smooth(delta_yaw, sensitivity_factor),
                self.pitch_filter.smooth(delta_pitch, sensitivity_factor),
            )
        } else {
            (delta_yaw, delta_pitch)
        }
    }

    /// Read-only access to the underlying X-axis (yaw) [`MouseFilter`].
    #[inline]
    pub const fn yaw_filter(&self) -> &MouseFilter {
        &self.yaw_filter
    }

    /// Read-only access to the underlying Y-axis (pitch) [`MouseFilter`].
    #[inline]
    pub const fn pitch_filter(&self) -> &MouseFilter {
        &self.pitch_filter
    }

    /// Current per-tick smoothed yaw rate (`smoothCamFilterX`).
    #[inline]
    pub const fn smooth_cam_filter_x(&self) -> f32 {
        self.smooth_cam_filter_x
    }

    /// Current per-tick smoothed pitch rate (`smoothCamFilterY`).
    #[inline]
    pub const fn smooth_cam_filter_y(&self) -> f32 {
        self.smooth_cam_filter_y
    }
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    // ------------------------------------------------------------------------
    // LWJGL2 Scancode Mapping Tests
    // ------------------------------------------------------------------------

    #[test]
    fn lwjgl2_table_has_unique_codes_and_names_and_roundtrips() {
        let mut seen_codes = HashSet::new();
        let mut seen_names = HashSet::new();

        for &(key, name) in LwjglKey::ALL {
            let code = key.code();
            assert!(seen_codes.insert(code), "duplicate LWJGL2 code {code}");
            assert!(seen_names.insert(name), "duplicate LWJGL2 name {name}");

            assert_eq!(LwjglKey::from_code(code), Some(key));
            assert_eq!(key.name(), name);
            assert_eq!(lwjgl_key_name(code), Some(name));
            assert_eq!(lwjgl_from_name(name), Some(code));
            assert_eq!(lwjgl_from_name(&name.to_ascii_lowercase()), Some(code));
            assert_eq!(LwjglKey::from_name(name), Some(key));
        }
    }

    #[test]
    fn lwjgl2_core_scancodes_match_1_8_9_spec() {
        let expected: &[(i32, LwjglKey, &str)] = &[
            (0, LwjglKey::None, "NONE"),
            (1, LwjglKey::Escape, "ESCAPE"),
            (2, LwjglKey::Key1, "1"),
            (3, LwjglKey::Key2, "2"),
            (4, LwjglKey::Key3, "3"),
            (5, LwjglKey::Key4, "4"),
            (6, LwjglKey::Key5, "5"),
            (7, LwjglKey::Key6, "6"),
            (8, LwjglKey::Key7, "7"),
            (9, LwjglKey::Key8, "8"),
            (10, LwjglKey::Key9, "9"),
            (11, LwjglKey::Key0, "0"),
            (15, LwjglKey::Tab, "TAB"),
            (16, LwjglKey::Q, "Q"),
            (17, LwjglKey::W, "W"),
            (18, LwjglKey::E, "E"),
            (19, LwjglKey::R, "R"),
            (20, LwjglKey::T, "T"),
            (28, LwjglKey::Return, "RETURN"),
            (29, LwjglKey::LControl, "LCONTROL"),
            (30, LwjglKey::A, "A"),
            (31, LwjglKey::S, "S"),
            (32, LwjglKey::D, "D"),
            (33, LwjglKey::F, "F"),
            (35, LwjglKey::H, "H"),
            (42, LwjglKey::LShift, "LSHIFT"),
            (46, LwjglKey::C, "C"),
            (48, LwjglKey::B, "B"),
            (50, LwjglKey::M, "M"),
            (53, LwjglKey::Slash, "SLASH"),
            (54, LwjglKey::RShift, "RSHIFT"),
            (57, LwjglKey::Space, "SPACE"),
            (59, LwjglKey::F1, "F1"),
            (60, LwjglKey::F2, "F2"),
            (61, LwjglKey::F3, "F3"),
            (62, LwjglKey::F4, "F4"),
            (63, LwjglKey::F5, "F5"),
            (64, LwjglKey::F6, "F6"),
            (65, LwjglKey::F7, "F7"),
            (66, LwjglKey::F8, "F8"),
            (67, LwjglKey::F9, "F9"),
            (68, LwjglKey::F10, "F10"),
            (87, LwjglKey::F11, "F11"),
            (88, LwjglKey::F12, "F12"),
            (199, LwjglKey::Home, "HOME"),
            (200, LwjglKey::Up, "UP"),
            (201, LwjglKey::Prior, "PRIOR"),
            (203, LwjglKey::Left, "LEFT"),
            (205, LwjglKey::Right, "RIGHT"),
            (207, LwjglKey::End, "END"),
            (208, LwjglKey::Down, "DOWN"),
            (209, LwjglKey::Next, "NEXT"),
            (210, LwjglKey::Insert, "INSERT"),
            (211, LwjglKey::Delete, "DELETE"),
            (-100, LwjglKey::MouseLeft, "LMB"),
            (-99, LwjglKey::MouseRight, "RMB"),
            (-98, LwjglKey::MouseMiddle, "MMB"),
        ];

        for &(code, key, name) in expected {
            assert_eq!(key.code(), code);
            assert_eq!(LwjglKey::from_code(code), Some(key));
            assert_eq!(lwjgl_key_name(code), Some(name));
            assert_eq!(lwjgl_from_name(name), Some(code));
        }

        // Aliases & vanilla display string formatting
        assert_eq!(lwjgl_from_name("KEY_LSHIFT"), Some(42));
        assert_eq!(lwjgl_from_name("esc"), Some(1));
        assert_eq!(lwjgl_from_name("Enter"), Some(28));
        assert_eq!(lwjgl_from_name("LCtrl"), Some(29));
        assert_eq!(lwjgl_from_name("Button 1"), Some(-100));
        assert_eq!(lwjgl_from_name("Button 2"), Some(-99));
        assert_eq!(lwjgl_from_name("Button 3"), Some(-98));
        assert_eq!(lwjgl_from_name("Mouse10"), Some(-91));
        assert_eq!(lwjgl_from_name(""), None);
        assert_eq!(lwjgl_from_name("NOT_A_KEY"), None);

        assert_eq!(vanilla_key_display_string(-100), "Button 1");
        assert_eq!(vanilla_key_display_string(-99), "Button 2");
        assert_eq!(vanilla_key_display_string(-98), "Button 3");
        assert_eq!(vanilla_key_display_string(17), "W");
        assert_eq!(vanilla_key_display_string(256 + ('a' as i32)), "A");
    }

    // ------------------------------------------------------------------------
    // All 33 Vanilla Keybinds + Conflict Detection + options.txt Round-Trip
    // ------------------------------------------------------------------------

    #[test]
    fn all_33_vanilla_keybinds_match_game_settings_defaults() {
        assert_eq!(KeybindAction::COUNT, 33);
        assert_eq!(KeybindAction::ALL.len(), 33);

        let map = KeybindMap::default();
        let expected: &[(KeybindAction, &str, i32)] = &[
            (KeybindAction::Attack, "key.attack", -100),
            (KeybindAction::UseItem, "key.use", -99),
            (KeybindAction::Forward, "key.forward", 17),
            (KeybindAction::Left, "key.left", 30),
            (KeybindAction::Back, "key.back", 31),
            (KeybindAction::Right, "key.right", 32),
            (KeybindAction::Jump, "key.jump", 57),
            (KeybindAction::Sneak, "key.sneak", 42),
            (KeybindAction::Sprint, "key.sprint", 29),
            (KeybindAction::Drop, "key.drop", 16),
            (KeybindAction::Inventory, "key.inventory", 18),
            (KeybindAction::Chat, "key.chat", 20),
            (KeybindAction::PlayerList, "key.playerlist", 15),
            (KeybindAction::PickBlock, "key.pickItem", -98),
            (KeybindAction::Command, "key.command", 53),
            (KeybindAction::Screenshot, "key.screenshot", 60),
            (KeybindAction::TogglePerspective, "key.togglePerspective", 63),
            (KeybindAction::SmoothCamera, "key.smoothCamera", 0),
            (KeybindAction::StreamStartStop, "key.streamStartStop", 64),
            (
                KeybindAction::StreamPauseUnpause,
                "key.streamPauseUnpause",
                65,
            ),
            (KeybindAction::StreamCommercials, "key.streamCommercial", 0),
            (KeybindAction::StreamToggleMic, "key.streamToggleMic", 0),
            (KeybindAction::Fullscreen, "key.fullscreen", 87),
            (
                KeybindAction::SpectatorOutlines,
                "key.spectatorOutlines",
                0,
            ),
            (KeybindAction::Hotbar1, "key.hotbar.1", 2),
            (KeybindAction::Hotbar2, "key.hotbar.2", 3),
            (KeybindAction::Hotbar3, "key.hotbar.3", 4),
            (KeybindAction::Hotbar4, "key.hotbar.4", 5),
            (KeybindAction::Hotbar5, "key.hotbar.5", 6),
            (KeybindAction::Hotbar6, "key.hotbar.6", 7),
            (KeybindAction::Hotbar7, "key.hotbar.7", 8),
            (KeybindAction::Hotbar8, "key.hotbar.8", 9),
            (KeybindAction::Hotbar9, "key.hotbar.9", 10),
        ];

        assert_eq!(expected.len(), 33);
        for (idx, &(action, desc, code)) in expected.iter().enumerate() {
            assert_eq!(KeybindAction::ALL[idx], action);
            assert_eq!(action.description(), desc);
            assert_eq!(action.options_key(), format!("key_{desc}"));
            assert_eq!(KeybindAction::from_description(desc), Some(action));
            assert_eq!(
                KeybindAction::from_options_key(&format!("key_{desc}")),
                Some(action)
            );
            assert_eq!(action.default_keycode(), code);
            assert_eq!(map.get(action), code);
            assert!(map.is_default(action));
        }

        // Default bindings have zero conflicts even though 4 actions are unbound (0).
        assert!(map.all_conflicts().is_empty());
        assert!(!map.has_conflict(KeybindAction::SmoothCamera));
        assert!(!map.has_conflict(KeybindAction::SpectatorOutlines));
    }

    #[test]
    fn keybind_rebind_unbind_conflicts_and_reset() {
        let mut map = KeybindMap::new();

        // Bind Sprint to W (conflicts with Forward).
        map.rebind_key(KeybindAction::Sprint, LwjglKey::W);
        assert_eq!(map.get(KeybindAction::Sprint), LwjglKey::W.code());
        assert!(!map.is_default(KeybindAction::Sprint));
        assert!(map.has_conflict(KeybindAction::Forward));
        assert!(map.has_conflict(KeybindAction::Sprint));
        assert_eq!(
            map.conflicts(KeybindAction::Forward),
            vec![KeybindAction::Sprint]
        );
        assert_eq!(
            map.all_conflicts(),
            vec![(
                LwjglKey::W.code(),
                vec![KeybindAction::Forward, KeybindAction::Sprint]
            )]
        );

        // Unbind Forward -> conflict disappears; multiple unbound keys never conflict.
        map.unbind(KeybindAction::Forward);
        assert!(map.is_unbound(KeybindAction::Forward));
        assert!(!map.has_conflict(KeybindAction::Forward));
        assert!(!map.has_conflict(KeybindAction::Sprint));
        assert!(map.all_conflicts().is_empty());

        // Reset one action vs reset all.
        map.reset(KeybindAction::Forward);
        assert_eq!(map.get(KeybindAction::Forward), LwjglKey::W.code());
        assert!(map.has_conflict(KeybindAction::Forward));

        map.rebind_key(KeybindAction::Hotbar9, LwjglKey::R);
        map.reset_all();
        assert_eq!(map, KeybindMap::default());
        assert!(map.all_conflicts().is_empty());
    }

    #[test]
    fn keybind_options_txt_full_33_roundtrip() {
        let mut custom = KeybindMap::new();
        custom.rebind_key(KeybindAction::Sprint, LwjglKey::R);
        custom.rebind_key(KeybindAction::Hotbar8, LwjglKey::F);
        custom.rebind_key(KeybindAction::Hotbar9, LwjglKey::Mouse4);
        custom.rebind_key(KeybindAction::SmoothCamera, LwjglKey::C);
        custom.unbind(KeybindAction::StreamStartStop);

        let serialized = custom.to_options_txt();
        let lines: Vec<&str> = serialized.lines().collect();
        assert_eq!(lines.len(), 33);
        assert_eq!(lines[0], "key_key.attack:-100");
        assert_eq!(lines[8], "key_key.sprint:19");
        assert_eq!(lines[17], "key_key.smoothCamera:46");
        assert_eq!(lines[18], "key_key.streamStartStop:0");
        assert_eq!(lines[31], "key_key.hotbar.8:33");
        assert_eq!(lines[32], "key_key.hotbar.9:-97");

        // Round-trip directly and also mixed with non-key options + malformed lines + CRLF.
        assert_eq!(KeybindMap::from_options_txt(&serialized), custom);

        let mixed = format!(
            "mouseSensitivity:0.5\r\nkey_key.forward:bad_int\r\n{}\r\nrenderDistance:12\r\n",
            serialized.replace('\n', "\r\n")
        );
        assert_eq!(KeybindMap::from_options_txt(&mixed), custom);
    }

    #[test]
    fn keybind_input_state_tracks_held_and_click_queue() {
        let map = KeybindMap::default();
        let mut input = KeybindInputState::new();

        input.set_key_bind_state(&map, LwjglKey::W.code(), true);
        input.on_tick(&map, LwjglKey::W.code());
        input.on_tick(&map, LwjglKey::W.code());

        assert!(input.is_key_down(KeybindAction::Forward));
        assert!(input.is_pressed(KeybindAction::Forward));
        assert!(input.is_pressed(KeybindAction::Forward));
        assert!(!input.is_pressed(KeybindAction::Forward));

        input.unpress_all();
        assert!(!input.is_key_down(KeybindAction::Forward));
    }

    // ------------------------------------------------------------------------
    // F3 Debug Chord Dispatcher + actionKeyF3 Suppression Tests
    // ------------------------------------------------------------------------

    #[test]
    fn f3_alone_toggles_debug_hud_immediately_on_press_with_shift_and_alt() {
        let mut state = F3ChordState::new();

        // Vanilla 1.8.9 (Minecraft.java:1511-1515): F3 press immediately toggles HUD; release is a no-op.
        assert_eq!(
            state.on_key(LwjglKey::F3, true, false, 100),
            Some(F3ChordAction::ToggleDebugHud {
                profiler_chart: false,
                lagometer: false,
            })
        );
        assert!(state.is_f3_down());
        assert!(!state.action_key_f3());
        assert_eq!(state.on_key(LwjglKey::F3, false, false, 150), None);

        // Shift + F3 -> profiler chart on press.
        assert_eq!(state.on_key(LwjglKey::LShift, true, false, 200), None);
        assert_eq!(
            state.on_key(LwjglKey::F3, true, false, 210),
            Some(F3ChordAction::ToggleDebugHud {
                profiler_chart: true,
                lagometer: false,
            })
        );
        assert_eq!(state.on_key(LwjglKey::F3, false, false, 220), None);
        assert_eq!(state.on_key(LwjglKey::LShift, false, false, 230), None);

        // Alt + F3 -> lagometer on press.
        assert_eq!(state.on_key(LwjglKey::LMenu, true, false, 300), None);
        assert_eq!(
            state.on_key(LwjglKey::F3, true, false, 310),
            Some(F3ChordAction::ToggleDebugHud {
                profiler_chart: false,
                lagometer: true,
            })
        );
        assert_eq!(state.on_key(LwjglKey::F3, false, false, 320), None);
        assert_eq!(state.on_key(LwjglKey::LMenu, false, false, 330), None);
    }

    #[test]
    fn all_f3_chords_fire_without_invented_1_10_chat_feedback() {
        let chords: &[(LwjglKey, bool, F3ChordAction)] = &[
            (LwjglKey::A, false, F3ChordAction::ReloadChunks),
            (LwjglKey::B, false, F3ChordAction::ToggleEntityHitboxes),
            (LwjglKey::D, false, F3ChordAction::ClearChat),
            (LwjglKey::F, false, F3ChordAction::CycleRenderDistance(1)),
            (LwjglKey::F, true, F3ChordAction::CycleRenderDistance(-1)),
            (LwjglKey::H, false, F3ChordAction::ToggleAdvancedTooltips),
            (LwjglKey::P, false, F3ChordAction::TogglePauseOnLostFocus),
            (LwjglKey::S, false, F3ChordAction::ReloadSoundAndResources),
            (LwjglKey::T, false, F3ChordAction::ReloadResources),
        ];

        let mut state = F3ChordState::new();
        let mut t = 1_000_u64;

        for &(key, with_shift, expected_action) in chords {
            if with_shift {
                assert_eq!(state.on_key(LwjglKey::LShift, true, false, t), None);
                t += 10;
            }
            assert_eq!(
                state.on_key(LwjglKey::F3, true, false, t),
                Some(F3ChordAction::ToggleDebugHud {
                    profiler_chart: with_shift,
                    lagometer: false,
                })
            );
            t += 10;
            assert_eq!(state.on_key(key, true, false, t), Some(expected_action));
            assert!(state.action_key_f3());
            t += 10;
            // Repeat events must not re-fire chord.
            assert_eq!(state.on_key(key, true, true, t), None);
            t += 10;
            assert_eq!(state.on_key(key, false, false, t), None);
            t += 10;
            assert_eq!(state.on_key(LwjglKey::F3, false, false, t), None);
            assert!(!state.is_f3_down());
            assert!(!state.action_key_f3());
            t += 10;
            if with_shift {
                assert_eq!(state.on_key(LwjglKey::LShift, false, false, t), None);
                t += 10;
            }
        }

        // Vanilla 1.8.9 F3 chords emit NO [Debug]: chat feedback (only TriggerDebugCrash has a crash title).
        assert_eq!(F3ChordAction::ReloadChunks.static_feedback(), None);
        assert_eq!(F3ChordAction::ToggleEntityHitboxes.toggle_feedback(true), None);
        assert_eq!(F3ChordAction::ToggleEntityHitboxes.toggle_feedback(false), None);
        assert_eq!(F3ChordAction::ClearChat.static_feedback(), None);
        assert_eq!(
            F3ChordAction::render_distance_feedback(cycle_render_distance(12, 1, 2, 16)),
            "RenderDistance: 13"
        );
        assert_eq!(
            F3ChordAction::render_distance_feedback(cycle_render_distance(2, -1, 2, 16)),
            "RenderDistance: 2"
        );
        assert_eq!(F3ChordAction::ToggleAdvancedTooltips.toggle_feedback(true), None);
        assert_eq!(F3ChordAction::ToggleAdvancedTooltips.toggle_feedback(false), None);
        assert_eq!(F3ChordAction::TogglePauseOnLostFocus.toggle_feedback(true), None);
        assert_eq!(F3ChordAction::TogglePauseOnLostFocus.toggle_feedback(false), None);
        assert_eq!(F3ChordAction::ReloadSoundAndResources.static_feedback(), None);
        assert_eq!(F3ChordAction::ReloadResources.static_feedback(), None);
        assert_eq!(
            F3ChordAction::TriggerDebugCrash.static_feedback(),
            Some("Manually triggered debug crash")
        );
    }

    #[test]
    fn f3_plus_c_early_release_is_silent_and_6s_hold_triggers_crash() {
        let mut state = F3ChordState::new();
        assert_eq!(state.debug_crash_hold_ms(), 6_000);

        // Short press (< 6s): no warning, no CopyDebugCoords on early release.
        assert_eq!(
            state.on_key(LwjglKey::F3, true, false, 1_000),
            Some(F3ChordAction::ToggleDebugHud {
                profiler_chart: false,
                lagometer: false,
            })
        );
        assert_eq!(state.on_key(LwjglKey::C, true, false, 1_050), None);
        assert_eq!(state.tick(5_000), None);
        assert_eq!(state.on_key(LwjglKey::C, false, false, 5_500), None);
        assert_eq!(state.on_key(LwjglKey::F3, false, false, 5_600), None);

        // Full 6s hold (Minecraft.java:1434): does not crash at 5_999ms elapsed, crashes at 6_000ms.
        assert_eq!(
            state.on_key(LwjglKey::F3, true, false, 20_000),
            Some(F3ChordAction::ToggleDebugHud {
                profiler_chart: false,
                lagometer: false,
            })
        );
        assert_eq!(state.on_key(LwjglKey::C, true, false, 20_100), None);
        assert_eq!(state.tick(26_099), None);
        assert_eq!(state.tick(26_100), Some(F3ChordAction::TriggerDebugCrash));
        // Subsequent release after crash already triggered is a no-op.
        assert_eq!(state.on_key(LwjglKey::C, false, false, 26_200), None);
        assert_eq!(state.on_key(LwjglKey::F3, false, false, 26_300), None);
    }

    // ------------------------------------------------------------------------
    // Exact MouseFilter & SmoothCameraFilter Tests
    // ------------------------------------------------------------------------

    #[test]
    fn mouse_filter_matches_exact_vanilla_1_8_9_math() {
        // Exact hand-verified trace of net.minecraft.util.MouseFilter.smooth(delta, sens)
        // with sensitivity = 0.25_f32:
        //
        // Step 1: delta = 10.0, sens = 0.25
        //   target = 10.0
        //   d = (10.0 - 0.0) * 0.25 = 2.5
        //   last = 0.0 + (2.5 - 0.0) * 0.5 = 1.25
        //   d > 0 && d > last => d = 1.25
        //   remaining = 1.25, return 1.25
        //
        // Step 2: delta = 0.0, sens = 0.25
        //   target = 10.0
        //   d = (10.0 - 1.25) * 0.25 = 2.1875
        //   last = 1.25 + (2.1875 - 1.25) * 0.5 = 1.71875
        //   d > 0 && d > last => d = 1.71875
        //   remaining = 2.96875, return 1.71875
        //
        // Step 3: delta = 0.0, sens = 0.25
        //   target = 10.0
        //   d = (10.0 - 2.96875) * 0.25 = 1.7578125
        //   last = 1.71875 + (1.7578125 - 1.71875) * 0.5 = 1.73828125
        //   d > 0 && d > last => d = 1.73828125
        //   remaining = 4.70703125, return 1.73828125
        //
        // Step 4: delta = 0.0, sens = 0.25
        //   target = 10.0
        //   d = (10.0 - 4.70703125) * 0.25 = 1.3232421875
        //   last = 1.73828125 + (1.3232421875 - 1.73828125) * 0.5 = 1.53076171875
        //   d > 0 && d > last is FALSE (1.3232421875 <= 1.53076171875) => d unchanged!
        //   remaining = 6.0302734375, return 1.3232421875
        let mut filter = MouseFilter::new();

        let s1 = filter.smooth(10.0, 0.25);
        assert_eq!(s1, 1.25);
        assert_eq!(filter.target_value(), 10.0);
        assert_eq!(filter.remaining_value(), 1.25);
        assert_eq!(filter.last_amount(), 1.25);

        let s2 = filter.smooth(0.0, 0.25);
        assert_eq!(s2, 1.71875);
        assert_eq!(filter.remaining_value(), 2.96875);
        assert_eq!(filter.last_amount(), 1.71875);

        let s3 = filter.smooth(0.0, 0.25);
        assert_eq!(s3, 1.73828125);
        assert_eq!(filter.remaining_value(), 4.70703125);
        assert_eq!(filter.last_amount(), 1.73828125);

        let s4 = filter.smooth(0.0, 0.25);
        assert_eq!(s4, 1.3232421875);
        assert_eq!(filter.remaining_value(), 6.0302734375);
        assert_eq!(filter.last_amount(), 1.53076171875);

        // Negative impulse symmetry:
        filter.reset();
        assert_eq!(filter.target_value(), 0.0);
        assert_eq!(filter.remaining_value(), 0.0);
        assert_eq!(filter.last_amount(), 0.0);

        let neg1 = filter.smooth(-10.0, 0.25);
        assert_eq!(neg1, -1.25);
        assert_eq!(filter.remaining_value(), -1.25);
        assert_eq!(filter.last_amount(), -1.25);
    }

    #[test]
    fn smooth_camera_filter_tick_frame_and_reset_on_toggle_off() {
        let mut cam = SmoothCameraFilter::new();
        assert!(!cam.is_enabled());

        // Vanilla default sensitivity = 0.5 -> f = 0.5, scale = 0.125 * 8.0 = 1.0.
        assert_eq!(SmoothCameraFilter::sensitivity_scale(0.5), 1.0);

        // When disabled, apply_frame passes raw*scale straight through (with invert flag).
        assert_eq!(cam.apply_frame(12.0, -4.0, 0.5, false, 0.5), (12.0, -4.0));
        assert_eq!(cam.apply_frame(12.0, -4.0, 0.5, true, 0.75), (12.0, 4.0));

        // Toggle smooth camera ON.
        assert!(cam.toggle());
        assert!(cam.is_enabled());

        // Frame 1 accumulates raw mouse input; before first tick smoothCamFilterX/Y are 0.
        let (dx0, dy0) = cam.apply_frame(20.0, -10.0, 0.5, false, 0.5);
        assert_eq!((dx0, dy0), (0.0, 0.0));

        // Tick runs MouseFilter::smooth(accum, 0.05 * scale) with scale = 1.0 -> sens = 0.05.
        // Expected: target = 20.0, d = 20 * 0.05 = 1.0, last = 0.5, clamped to 0.5.
        // Pitch: target = -10.0, d = -0.5, last = -0.25, clamped to -0.25.
        cam.tick(0.5);
        assert_eq!(cam.smooth_cam_filter_x(), 0.5);
        assert_eq!(cam.smooth_cam_filter_y(), -0.25);

        // Next frame at partial_ticks = 0.5 emits filter * (0.5 - 0.0).
        let (dx1, dy1) = cam.apply_frame(0.0, 0.0, 0.5, false, 0.5);
        assert_eq!(dx1, 0.25);
        assert_eq!(dy1, -0.125);

        // Next frame at partial_ticks = 1.0 emits filter * (1.0 - 0.5).
        let (dx2, dy2) = cam.apply_frame(0.0, 0.0, 0.5, false, 1.0);
        assert_eq!(dx2, 0.25);
        assert_eq!(dy2, -0.125);

        // Toggling OFF must immediately reset both MouseFilters and smooth state.
        assert!(!cam.toggle());
        assert!(!cam.is_enabled());
        assert_eq!(cam.smooth_cam_filter_x(), 0.0);
        assert_eq!(cam.smooth_cam_filter_y(), 0.0);
        assert_eq!(cam.yaw_filter().target_value(), 0.0);
        assert_eq!(cam.yaw_filter().remaining_value(), 0.0);
        assert_eq!(cam.yaw_filter().last_amount(), 0.0);
        assert_eq!(cam.pitch_filter().target_value(), 0.0);
        assert_eq!(cam.pitch_filter().remaining_value(), 0.0);
        assert_eq!(cam.pitch_filter().last_amount(), 0.0);
    }

    // ------------------------------------------------------------------------
    // Winit/DOM Key <-> LWJGL 2 Keycode & Display Label Mapping Tests
    // ------------------------------------------------------------------------

    #[test]
    fn winit_key_table_has_unique_codes_and_names_and_roundtrips() {
        let mut seen_codes = HashSet::new();
        let mut seen_names = HashSet::new();

        for &(code, winit_name) in WINIT_KEY_MAPPINGS {
            assert!(seen_codes.insert(code), "duplicate LWJGL code {code}");
            assert!(
                seen_names.insert(winit_name.to_ascii_uppercase()),
                "duplicate winit key name {winit_name}"
            );
            assert_eq!(lwjgl_to_winit_key(code), Some(winit_name));
            assert_eq!(winit_key_to_lwjgl(winit_name), Some(code));
            assert_eq!(
                winit_key_to_lwjgl(&winit_name.to_ascii_lowercase()),
                Some(code)
            );
            let key = LwjglKey::from_code(code).expect("valid LwjglKey");
            assert_eq!(key.winit_name(), Some(winit_name));
            assert_eq!(LwjglKey::from_winit_name(winit_name), Some(key));
        }
    }

    #[test]
    fn winit_dom_keys_map_to_vanilla_lwjgl_codes_and_display_labels() {
        let cases: &[(&str, i32, &str)] = &[
            ("KeyW", 17, "W"),
            ("KeyA", 30, "A"),
            ("KeyS", 31, "S"),
            ("KeyD", 32, "D"),
            ("Space", 57, "SPACE"),
            ("ShiftLeft", 42, "LSHIFT"),
            ("ShiftRight", 54, "RSHIFT"),
            ("ControlLeft", 29, "LCONTROL"),
            ("ControlRight", 157, "RCONTROL"),
            ("AltLeft", 56, "LMENU"),
            ("AltRight", 184, "RMENU"),
            ("KeyE", 18, "E"),
            ("KeyQ", 16, "Q"),
            ("KeyT", 20, "T"),
            ("KeyF", 33, "F"),
            ("F3", 61, "F3"),
            ("F5", 63, "F5"),
            ("Tab", 15, "TAB"),
            ("Escape", 1, "ESCAPE"),
            ("Slash", 53, "SLASH"),
            ("Digit1", 2, "1"),
            ("Digit2", 3, "2"),
            ("Digit3", 4, "3"),
            ("Digit4", 5, "4"),
            ("Digit5", 6, "5"),
            ("Digit6", 7, "6"),
            ("Digit7", 8, "7"),
            ("Digit8", 9, "8"),
            ("Digit9", 10, "9"),
            ("Digit0", 11, "0"),
            ("MouseLeft", -100, "Button 1"),
            ("MouseRight", -99, "Button 2"),
            ("MouseMiddle", -98, "Button 3"),
            ("Mouse4", -97, "Button 4"),
            ("Mouse5", -96, "Button 5"),
        ];

        for &(winit_name, expected_code, expected_label) in cases {
            assert_eq!(winit_key_to_lwjgl(winit_name), Some(expected_code));
            assert_eq!(lwjgl_to_winit_key(expected_code), Some(winit_name));
            assert_eq!(
                winit_key_to_display_label(winit_name).as_deref(),
                Some(expected_label)
            );
            assert_eq!(lwjgl_to_display_label(expected_code), expected_label);
        }

        // Common DOM / winit aliases
        assert_eq!(winit_key_to_lwjgl("MetaLeft"), Some(219));
        assert_eq!(winit_key_to_lwjgl("OSRight"), Some(220));
        assert_eq!(winit_key_to_lwjgl("MouseBack"), Some(-97));
        assert_eq!(winit_key_to_lwjgl("MouseForward"), Some(-96));
        assert_eq!(winit_key_to_lwjgl("MouseOther(3)"), Some(-97));
        assert_eq!(winit_key_to_lwjgl("Unidentified"), Some(0));
        assert_eq!(winit_key_to_lwjgl("UnknownWinitKey"), None);
        assert_eq!(winit_key_to_display_label("UnknownWinitKey"), None);
    }

    #[test]
    fn keybind_registry_live_winit_rebind_and_options_txt_persistence() {
        let mut reg = KeybindRegistry::new();

        // Default checks via winit names
        assert_eq!(reg.winit_key_name(KeybindAction::Forward), Some("KeyW"));
        assert!(reg.matches_winit_key(KeybindAction::Forward, "KeyW"));
        assert!(reg.matches_winit_key(KeybindAction::Attack, "MouseLeft"));
        assert_eq!(
            reg.actions_for_winit_key("ShiftLeft"),
            vec![KeybindAction::Sneak]
        );

        // Live rebind from Controls screen using winit key names -> persist to options.txt
        assert!(reg.rebind_winit_key(KeybindAction::Sprint, "KeyR"));
        assert!(reg.rebind_winit_key(KeybindAction::Drop, "KeyG"));
        assert!(reg.rebind_winit_key(KeybindAction::Hotbar9, "MouseBack"));
        assert!(!reg.rebind_winit_key(KeybindAction::Jump, "NotARealKey"));

        assert_eq!(reg.display_string(KeybindAction::Sprint), "R");
        assert_eq!(reg.display_string(KeybindAction::Drop), "G");
        assert_eq!(reg.display_string(KeybindAction::Hotbar9), "Button 4");
        assert!(reg.matches_winit_key(KeybindAction::Sprint, "KeyR"));
        assert!(reg.matches_winit_key(KeybindAction::Hotbar9, "Mouse4"));

        // Round-trip through vanilla options.txt
        let saved = reg.to_options_txt();
        let reloaded = KeybindRegistry::from_options_txt(&saved);
        assert_eq!(reloaded, reg);
        assert_eq!(reloaded.winit_key_name(KeybindAction::Sprint), Some("KeyR"));
        assert_eq!(reloaded.winit_key_name(KeybindAction::Drop), Some("KeyG"));
        assert_eq!(
            reloaded.winit_key_name(KeybindAction::Hotbar9),
            Some("Mouse4")
        );
    }
}
