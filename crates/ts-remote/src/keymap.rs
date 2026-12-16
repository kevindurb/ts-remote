//! Browser key positions to Linux evdev codes.
//!
//! The client sends `KeyboardEvent.code`, a physical position such as `KeyA`
//! or `IntlBackslash`, never a character. The host's own layout decides what
//! that position produces. evdev codes are the shared position vocabulary;
//! the Windows and macOS backends translate from the same positions.

/// Translate a `KeyboardEvent.code` value into a Linux evdev key code.
pub fn evdev_for_code(code: &str) -> Option<u16> {
    letters(code)
        .or_else(|| digits(code))
        .or_else(|| punctuation(code))
        .or_else(|| modifiers(code))
        .or_else(|| editing(code))
        .or_else(|| function_keys(code))
        .or_else(|| numpad(code))
        .or_else(|| system_keys(code))
}

fn letters(code: &str) -> Option<u16> {
    Some(match code {
        "KeyA" => 30,
        "KeyB" => 48,
        "KeyC" => 46,
        "KeyD" => 32,
        "KeyE" => 18,
        "KeyF" => 33,
        "KeyG" => 34,
        "KeyH" => 35,
        "KeyI" => 23,
        "KeyJ" => 36,
        "KeyK" => 37,
        "KeyL" => 38,
        "KeyM" => 50,
        "KeyN" => 49,
        "KeyO" => 24,
        "KeyP" => 25,
        "KeyQ" => 16,
        "KeyR" => 19,
        "KeyS" => 31,
        "KeyT" => 20,
        "KeyU" => 22,
        "KeyV" => 47,
        "KeyW" => 17,
        "KeyX" => 45,
        "KeyY" => 21,
        "KeyZ" => 44,
        _ => return None,
    })
}

fn digits(code: &str) -> Option<u16> {
    Some(match code {
        "Digit1" => 2,
        "Digit2" => 3,
        "Digit3" => 4,
        "Digit4" => 5,
        "Digit5" => 6,
        "Digit6" => 7,
        "Digit7" => 8,
        "Digit8" => 9,
        "Digit9" => 10,
        "Digit0" => 11,
        _ => return None,
    })
}

fn punctuation(code: &str) -> Option<u16> {
    Some(match code {
        "Minus" => 12,
        "Equal" => 13,
        "BracketLeft" => 26,
        "BracketRight" => 27,
        "Backslash" => 43,
        "Semicolon" => 39,
        "Quote" => 40,
        "Backquote" => 41,
        "Comma" => 51,
        "Period" => 52,
        "Slash" => 53,
        "IntlBackslash" => 86,
        "IntlRo" => 89,
        "IntlYen" => 124,
        "Lang1" => 122,
        "Lang2" => 123,
        _ => return None,
    })
}

fn modifiers(code: &str) -> Option<u16> {
    Some(match code {
        "ShiftLeft" => 42,
        "ShiftRight" => 54,
        "ControlLeft" => 29,
        "ControlRight" => 97,
        "AltLeft" => 56,
        "AltRight" => 100,
        "MetaLeft" => 125,
        "MetaRight" => 126,
        "CapsLock" => 58,
        _ => return None,
    })
}

fn editing(code: &str) -> Option<u16> {
    Some(match code {
        "Space" => 57,
        "Enter" => 28,
        "Tab" => 15,
        "Backspace" => 14,
        "Escape" => 1,
        "Delete" => 111,
        "Insert" => 110,
        "Home" => 102,
        "End" => 107,
        "PageUp" => 104,
        "PageDown" => 109,
        "ArrowUp" => 103,
        "ArrowDown" => 108,
        "ArrowLeft" => 105,
        "ArrowRight" => 106,
        _ => return None,
    })
}

fn function_keys(code: &str) -> Option<u16> {
    Some(match code {
        "F1" => 59,
        "F2" => 60,
        "F3" => 61,
        "F4" => 62,
        "F5" => 63,
        "F6" => 64,
        "F7" => 65,
        "F8" => 66,
        "F9" => 67,
        "F10" => 68,
        "F11" => 87,
        "F12" => 88,
        _ => return None,
    })
}

fn numpad(code: &str) -> Option<u16> {
    Some(match code {
        "Numpad0" => 82,
        "Numpad1" => 79,
        "Numpad2" => 80,
        "Numpad3" => 81,
        "Numpad4" => 75,
        "Numpad5" => 76,
        "Numpad6" => 77,
        "Numpad7" => 71,
        "Numpad8" => 72,
        "Numpad9" => 73,
        "NumpadAdd" => 78,
        "NumpadSubtract" => 74,
        "NumpadMultiply" => 55,
        "NumpadDivide" => 98,
        "NumpadDecimal" => 83,
        "NumpadEnter" => 96,
        _ => return None,
    })
}

fn system_keys(code: &str) -> Option<u16> {
    Some(match code {
        "PrintScreen" => 99,
        "ScrollLock" => 70,
        "Pause" => 119,
        "NumLock" => 69,
        "ContextMenu" => 127,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_map_to_evdev_positions() {
        assert_eq!(evdev_for_code("KeyQ"), Some(16));
        assert_eq!(evdev_for_code("KeyA"), Some(30));
        assert_eq!(evdev_for_code("KeyM"), Some(50));
        assert_eq!(evdev_for_code("KeyZ"), Some(44));
    }

    #[test]
    fn digits_and_punctuation_map() {
        assert_eq!(evdev_for_code("Digit1"), Some(2));
        assert_eq!(evdev_for_code("Digit0"), Some(11));
        assert_eq!(evdev_for_code("Semicolon"), Some(39));
        assert_eq!(evdev_for_code("Quote"), Some(40));
        assert_eq!(evdev_for_code("Backslash"), Some(43));
        assert_eq!(evdev_for_code("Slash"), Some(53));
    }

    #[test]
    fn both_modifiers_map() {
        assert_eq!(evdev_for_code("ShiftLeft"), Some(42));
        assert_eq!(evdev_for_code("ShiftRight"), Some(54));
        assert_eq!(evdev_for_code("ControlLeft"), Some(29));
        assert_eq!(evdev_for_code("ControlRight"), Some(97));
        assert_eq!(evdev_for_code("AltLeft"), Some(56));
        assert_eq!(evdev_for_code("AltRight"), Some(100));
        assert_eq!(evdev_for_code("MetaLeft"), Some(125));
        assert_eq!(evdev_for_code("MetaRight"), Some(126));
    }

    #[test]
    fn non_us_positions_map() {
        // ISO key between LeftShift and Z, JIS Ro and Yen, Korean Lang keys.
        assert_eq!(evdev_for_code("IntlBackslash"), Some(86));
        assert_eq!(evdev_for_code("IntlRo"), Some(89));
        assert_eq!(evdev_for_code("IntlYen"), Some(124));
        assert_eq!(evdev_for_code("Lang1"), Some(122));
        assert_eq!(evdev_for_code("Lang2"), Some(123));
    }

    #[test]
    fn navigation_and_function_keys_map() {
        assert_eq!(evdev_for_code("Escape"), Some(1));
        assert_eq!(evdev_for_code("Enter"), Some(28));
        assert_eq!(evdev_for_code("Space"), Some(57));
        assert_eq!(evdev_for_code("ArrowLeft"), Some(105));
        assert_eq!(evdev_for_code("F12"), Some(88));
        assert_eq!(evdev_for_code("NumpadEnter"), Some(96));
    }

    #[test]
    fn unknown_codes_are_rejected() {
        assert_eq!(evdev_for_code("Unidentified"), None);
        assert_eq!(evdev_for_code(""), None);
        assert_eq!(evdev_for_code("KeyÅ"), None);
    }

    #[test]
    fn mapping_is_one_to_one() {
        let mut seen = std::collections::HashSet::new();
        for code in [
            "KeyA", "KeyB", "Digit0", "Digit1", "Semicolon", "ShiftLeft", "ShiftRight",
            "IntlBackslash", "Numpad0", "F1",
        ] {
            let value = evdev_for_code(code).unwrap();
            assert!(seen.insert(value), "{code} collides with another code");
        }
    }
}
