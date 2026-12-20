//! Mappings between LWJGL 2 options and winit physical keys.

use valkyria_ui::settings_screens::format_lwjgl_key;

pub(crate) fn lwjgl_name_to_winit_code(name: &str) -> &'static str {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return "";
    }
    // Check mouse button display forms (`"Button 1"`, `"Button 2"`, `"Button 3"`, `"Mouse0"`, etc.)
    if trimmed.eq_ignore_ascii_case("button 1")
        || trimmed.eq_ignore_ascii_case("lmb")
        || trimmed.eq_ignore_ascii_case("mouse0")
        || trimmed.eq_ignore_ascii_case("mouseleft")
    {
        return "Mouse0";
    }
    if trimmed.eq_ignore_ascii_case("button 2")
        || trimmed.eq_ignore_ascii_case("rmb")
        || trimmed.eq_ignore_ascii_case("mouse1")
        || trimmed.eq_ignore_ascii_case("mouseright")
    {
        return "Mouse1";
    }
    if trimmed.eq_ignore_ascii_case("button 3")
        || trimmed.eq_ignore_ascii_case("mmb")
        || trimmed.eq_ignore_ascii_case("mouse2")
        || trimmed.eq_ignore_ascii_case("mousemiddle")
    {
        return "Mouse2";
    }
    if trimmed.eq_ignore_ascii_case("button 4") || trimmed.eq_ignore_ascii_case("mouse3") {
        return "Mouse3";
    }
    if trimmed.eq_ignore_ascii_case("button 5") || trimmed.eq_ignore_ascii_case("mouse4") {
        return "Mouse4";
    }

    match trimmed.to_ascii_uppercase().as_str() {
        "NONE" | "UNBOUND" => "",
        "ESCAPE" | "ESC" => "Escape",
        "A" | "KEYA" => "KeyA",
        "B" | "KEYB" => "KeyB",
        "C" | "KEYC" => "KeyC",
        "D" | "KEYD" => "KeyD",
        "E" | "KEYE" => "KeyE",
        "F" | "KEYF" => "KeyF",
        "G" | "KEYG" => "KeyG",
        "H" | "KEYH" => "KeyH",
        "I" | "KEYI" => "KeyI",
        "J" | "KEYJ" => "KeyJ",
        "K" | "KEYK" => "KeyK",
        "L" | "KEYL" => "KeyL",
        "M" | "KEYM" => "KeyM",
        "N" | "KEYN" => "KeyN",
        "O" | "KEYO" => "KeyO",
        "P" | "KEYP" => "KeyP",
        "Q" | "KEYQ" => "KeyQ",
        "R" | "KEYR" => "KeyR",
        "S" | "KEYS" => "KeyS",
        "T" | "KEYT" => "KeyT",
        "U" | "KEYU" => "KeyU",
        "V" | "KEYV" => "KeyV",
        "W" | "KEYW" => "KeyW",
        "X" | "KEYX" => "KeyX",
        "Y" | "KEYY" => "KeyY",
        "Z" | "KEYZ" => "KeyZ",
        "0" | "DIGIT0" => "Digit0",
        "1" | "DIGIT1" => "Digit1",
        "2" | "DIGIT2" => "Digit2",
        "3" | "DIGIT3" => "Digit3",
        "4" | "DIGIT4" => "Digit4",
        "5" | "DIGIT5" => "Digit5",
        "6" | "DIGIT6" => "Digit6",
        "7" | "DIGIT7" => "Digit7",
        "8" | "DIGIT8" => "Digit8",
        "9" | "DIGIT9" => "Digit9",
        "MINUS" => "Minus",
        "EQUALS" | "EQUAL" => "Equal",
        "BACK" | "BACKSPACE" => "Backspace",
        "TAB" => "Tab",
        "LBRACKET" | "BRACKETLEFT" => "BracketLeft",
        "RBRACKET" | "BRACKETRIGHT" => "BracketRight",
        "RETURN" | "ENTER" => "Enter",
        "LCONTROL" | "CONTROLLEFT" => "ControlLeft",
        "RCONTROL" | "CONTROLRIGHT" => "ControlRight",
        "LSHIFT" | "SHIFTLEFT" => "ShiftLeft",
        "RSHIFT" | "SHIFTRIGHT" => "ShiftRight",
        "LMENU" | "ALTLEFT" => "AltLeft",
        "RMENU" | "ALTRIGHT" => "AltRight",
        "LMETA" | "SUPERLEFT" | "METALEFT" => "SuperLeft",
        "RMETA" | "SUPERRIGHT" | "METARIGHT" => "SuperRight",
        "SEMICOLON" => "Semicolon",
        "APOSTROPHE" | "QUOTE" => "Quote",
        "GRAVE" | "BACKQUOTE" => "Backquote",
        "BACKSLASH" => "Backslash",
        "COMMA" => "Comma",
        "PERIOD" => "Period",
        "SLASH" => "Slash",
        "SPACE" => "Space",
        "CAPITAL" | "CAPSLOCK" => "CapsLock",
        "NUMLOCK" => "NumLock",
        "SCROLL" | "SCROLLLOCK" => "ScrollLock",
        "F1" => "F1",
        "F2" => "F2",
        "F3" => "F3",
        "F4" => "F4",
        "F5" => "F5",
        "F6" => "F6",
        "F7" => "F7",
        "F8" => "F8",
        "F9" => "F9",
        "F10" => "F10",
        "F11" => "F11",
        "F12" => "F12",
        "F13" => "F13",
        "F14" => "F14",
        "F15" => "F15",
        "F16" => "F16",
        "F17" => "F17",
        "F18" => "F18",
        "F19" => "F19",
        "NUMPAD0" => "Numpad0",
        "NUMPAD1" => "Numpad1",
        "NUMPAD2" => "Numpad2",
        "NUMPAD3" => "Numpad3",
        "NUMPAD4" => "Numpad4",
        "NUMPAD5" => "Numpad5",
        "NUMPAD6" => "Numpad6",
        "NUMPAD7" => "Numpad7",
        "NUMPAD8" => "Numpad8",
        "NUMPAD9" => "Numpad9",
        "MULTIPLY" | "NUMPADMULTIPLY" => "NumpadMultiply",
        "SUBTRACT" | "NUMPADSUBTRACT" => "NumpadSubtract",
        "ADD" | "NUMPADADD" => "NumpadAdd",
        "DECIMAL" | "NUMPADDECIMAL" => "NumpadDecimal",
        "DIVIDE" | "NUMPADDIVIDE" => "NumpadDivide",
        "NUMPADENTER" => "NumpadEnter",
        "NUMPADEQUALS" | "NUMPADEQUAL" => "NumpadEqual",
        "HOME" => "Home",
        "UP" | "ARROWUP" => "ArrowUp",
        "PRIOR" | "PAGEUP" => "PageUp",
        "LEFT" | "ARROWLEFT" => "ArrowLeft",
        "RIGHT" | "ARROWRIGHT" => "ArrowRight",
        "END" => "End",
        "DOWN" | "ARROWDOWN" => "ArrowDown",
        "NEXT" | "PAGEDOWN" => "PageDown",
        "INSERT" => "Insert",
        "DELETE" => "Delete",
        "PAUSE" => "Pause",
        "SYSRQ" | "PRINTSCREEN" => "PrintScreen",
        _ => "",
    }
}

/// Bidirectional winit physical `KeyCode` Debug name -> LWJGL 2 name mapper.
#[cfg(test)]
pub(crate) fn winit_code_to_lwjgl_name(code: &str) -> &'static str {
    let trimmed = code.trim();
    if trimmed.is_empty() {
        return "NONE";
    }
    match trimmed.to_ascii_uppercase().as_str() {
        "ESCAPE" => "ESCAPE",
        "KEYA" | "A" => "A",
        "KEYB" | "B" => "B",
        "KEYC" | "C" => "C",
        "KEYD" | "D" => "D",
        "KEYE" | "E" => "E",
        "KEYF" | "F" => "F",
        "KEYG" | "G" => "G",
        "KEYH" | "H" => "H",
        "KEYI" | "I" => "I",
        "KEYJ" | "J" => "J",
        "KEYK" | "K" => "K",
        "KEYL" | "L" => "L",
        "KEYM" | "M" => "M",
        "KEYN" | "N" => "N",
        "KEYO" | "O" => "O",
        "KEYP" | "P" => "P",
        "KEYQ" | "Q" => "Q",
        "KEYR" | "R" => "R",
        "KEYS" | "S" => "S",
        "KEYT" | "T" => "T",
        "KEYU" | "U" => "U",
        "KEYV" | "V" => "V",
        "KEYW" | "W" => "W",
        "KEYX" | "X" => "X",
        "KEYY" | "Y" => "Y",
        "KEYZ" | "Z" => "Z",
        "DIGIT0" | "0" => "0",
        "DIGIT1" | "1" => "1",
        "DIGIT2" | "2" => "2",
        "DIGIT3" | "3" => "3",
        "DIGIT4" | "4" => "4",
        "DIGIT5" | "5" => "5",
        "DIGIT6" | "6" => "6",
        "DIGIT7" | "7" => "7",
        "DIGIT8" | "8" => "8",
        "DIGIT9" | "9" => "9",
        "MINUS" => "MINUS",
        "EQUAL" | "EQUALS" => "EQUALS",
        "BACKSPACE" | "BACK" => "BACK",
        "TAB" => "TAB",
        "BRACKETLEFT" | "LBRACKET" => "LBRACKET",
        "BRACKETRIGHT" | "RBRACKET" => "RBRACKET",
        "ENTER" | "RETURN" => "RETURN",
        "CONTROLLEFT" | "LCONTROL" => "LCONTROL",
        "CONTROLRIGHT" | "RCONTROL" => "RCONTROL",
        "SHIFTLEFT" | "LSHIFT" => "LSHIFT",
        "SHIFTRIGHT" | "RSHIFT" => "RSHIFT",
        "ALTLEFT" | "LMENU" => "LMENU",
        "ALTRIGHT" | "RMENU" => "RMENU",
        "SUPERLEFT" | "METALEFT" | "LMETA" => "LMETA",
        "SUPERRIGHT" | "METARIGHT" | "RMETA" => "RMETA",
        "SEMICOLON" => "SEMICOLON",
        "QUOTE" | "APOSTROPHE" => "APOSTROPHE",
        "BACKQUOTE" | "GRAVE" => "GRAVE",
        "BACKSLASH" => "BACKSLASH",
        "COMMA" => "COMMA",
        "PERIOD" => "PERIOD",
        "SLASH" => "SLASH",
        "SPACE" => "SPACE",
        "CAPSLOCK" | "CAPITAL" => "CAPITAL",
        "NUMLOCK" => "NUMLOCK",
        "SCROLLLOCK" | "SCROLL" => "SCROLL",
        "F1" => "F1",
        "F2" => "F2",
        "F3" => "F3",
        "F4" => "F4",
        "F5" => "F5",
        "F6" => "F6",
        "F7" => "F7",
        "F8" => "F8",
        "F9" => "F9",
        "F10" => "F10",
        "F11" => "F11",
        "F12" => "F12",
        "F13" => "F13",
        "F14" => "F14",
        "F15" => "F15",
        "F16" => "F16",
        "F17" => "F17",
        "F18" => "F18",
        "F19" => "F19",
        "NUMPAD0" => "NUMPAD0",
        "NUMPAD1" => "NUMPAD1",
        "NUMPAD2" => "NUMPAD2",
        "NUMPAD3" => "NUMPAD3",
        "NUMPAD4" => "NUMPAD4",
        "NUMPAD5" => "NUMPAD5",
        "NUMPAD6" => "NUMPAD6",
        "NUMPAD7" => "NUMPAD7",
        "NUMPAD8" => "NUMPAD8",
        "NUMPAD9" => "NUMPAD9",
        "NUMPADMULTIPLY" | "MULTIPLY" => "MULTIPLY",
        "NUMPADSUBTRACT" | "SUBTRACT" => "SUBTRACT",
        "NUMPADADD" | "ADD" => "ADD",
        "NUMPADDECIMAL" | "DECIMAL" => "DECIMAL",
        "NUMPADDIVIDE" | "DIVIDE" => "DIVIDE",
        "NUMPADENTER" => "NUMPADENTER",
        "NUMPADEQUAL" | "NUMPADEQUALS" => "NUMPADEQUALS",
        "HOME" => "HOME",
        "ARROWUP" | "UP" => "UP",
        "PAGEUP" | "PRIOR" => "PRIOR",
        "ARROWLEFT" | "LEFT" => "LEFT",
        "ARROWRIGHT" | "RIGHT" => "RIGHT",
        "END" => "END",
        "ARROWDOWN" | "DOWN" => "DOWN",
        "PAGEDOWN" | "NEXT" => "NEXT",
        "INSERT" => "INSERT",
        "DELETE" => "DELETE",
        "PAUSE" => "PAUSE",
        "PRINTSCREEN" | "SYSRQ" => "SYSRQ",
        "MOUSE0" | "LMB" => "Button 1",
        "MOUSE1" | "RMB" => "Button 2",
        "MOUSE2" | "MMB" => "Button 3",
        "MOUSE3" => "Button 4",
        "MOUSE4" => "Button 5",
        _ => "NONE",
    }
}

pub(crate) fn lwjgl_keycode_to_winit_code(key_code: i32) -> &'static str {
    let name = format_lwjgl_key(key_code);
    lwjgl_name_to_winit_code(&name)
}
