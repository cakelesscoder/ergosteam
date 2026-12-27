//! Key names and codes. A key is a Linux input event code (KEY_* / BTN_*) on every platform, so a
//! config means the same thing everywhere; the Windows output turns the codes into scancodes.

pub type Key = u16;

pub const BTN_LEFT: Key = 0x110;
pub const BTN_RIGHT: Key = 0x111;
pub const BTN_MIDDLE: Key = 0x112;
pub const BTN_SIDE: Key = 0x113;
pub const BTN_EXTRA: Key = 0x114;
#[cfg(not(windows))]
pub const MOUSE_BUTTONS: [Key; 5] = [BTN_LEFT, BTN_RIGHT, BTN_MIDDLE, BTN_SIDE, BTN_EXTRA];
/// Up, down, left, right.
pub const ARROWS: [Key; 4] = [103, 108, 105, 106];

pub fn is_mouse(k: Key) -> bool {
    (0x110..0x118).contains(&k)
}

/// A key by name: the kernel's name without `KEY_` (`a`, `f5`, `leftctrl`, `pagedown`), or one of
/// the short forms (`ctrl`, `super`, `esc`, `-`).
pub fn key(name: &str) -> Result<Key, String> {
    let n = name.trim().to_lowercase();
    let alias = match n.as_str() {
        "ctrl" | "control" => "LEFTCTRL",
        "shift" => "LEFTSHIFT",
        "alt" => "LEFTALT",
        "altgr" => "RIGHTALT",
        "super" | "meta" | "win" | "mod" => "LEFTMETA",
        "esc" => "ESC",
        "return" => "ENTER",
        "del" => "DELETE",
        "pgup" => "PAGEUP",
        "pgdn" => "PAGEDOWN",
        "volup" => "VOLUMEUP",
        "voldown" => "VOLUMEDOWN",
        "playpause" => "PLAYPAUSE",
        "-" => "MINUS",
        "=" => "EQUAL",
        "," => "COMMA",
        "." => "DOT",
        "/" => "SLASH",
        _ => "",
    };
    let up = if alias.is_empty() { n.to_uppercase() } else { alias.to_string() };
    code(&up).ok_or_else(|| format!("unknown key '{name}'"))
}

/// Linux knows every key by name.
#[cfg(not(windows))]
fn code(name: &str) -> Option<Key> {
    use std::str::FromStr;
    evdev::KeyCode::from_str(&format!("KEY_{name}")).ok().map(|k| k.code())
}

#[cfg(windows)]
fn code(name: &str) -> Option<Key> {
    NAMES.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
}

/// The keys Windows can send, by kernel name. (Checked against the kernel's own table in the tests.)
#[cfg(any(windows, test))]
#[rustfmt::skip]
pub const NAMES: &[(&str, Key)] = &[
    ("ESC", 1), ("1", 2), ("2", 3), ("3", 4), ("4", 5), ("5", 6), ("6", 7), ("7", 8), ("8", 9), ("9", 10), ("0", 11),
    ("MINUS", 12), ("EQUAL", 13), ("BACKSPACE", 14), ("TAB", 15),
    ("Q", 16), ("W", 17), ("E", 18), ("R", 19), ("T", 20), ("Y", 21), ("U", 22), ("I", 23), ("O", 24), ("P", 25),
    ("LEFTBRACE", 26), ("RIGHTBRACE", 27), ("ENTER", 28), ("LEFTCTRL", 29),
    ("A", 30), ("S", 31), ("D", 32), ("F", 33), ("G", 34), ("H", 35), ("J", 36), ("K", 37), ("L", 38),
    ("SEMICOLON", 39), ("APOSTROPHE", 40), ("GRAVE", 41), ("LEFTSHIFT", 42), ("BACKSLASH", 43),
    ("Z", 44), ("X", 45), ("C", 46), ("V", 47), ("B", 48), ("N", 49), ("M", 50),
    ("COMMA", 51), ("DOT", 52), ("SLASH", 53), ("RIGHTSHIFT", 54), ("KPASTERISK", 55), ("LEFTALT", 56), ("SPACE", 57),
    ("CAPSLOCK", 58), ("F1", 59), ("F2", 60), ("F3", 61), ("F4", 62), ("F5", 63), ("F6", 64), ("F7", 65), ("F8", 66),
    ("F9", 67), ("F10", 68), ("NUMLOCK", 69), ("SCROLLLOCK", 70),
    ("KP7", 71), ("KP8", 72), ("KP9", 73), ("KPMINUS", 74), ("KP4", 75), ("KP5", 76), ("KP6", 77), ("KPPLUS", 78),
    ("KP1", 79), ("KP2", 80), ("KP3", 81), ("KP0", 82), ("KPDOT", 83), ("102ND", 86), ("F11", 87), ("F12", 88),
    ("KPENTER", 96), ("RIGHTCTRL", 97), ("KPSLASH", 98), ("SYSRQ", 99), ("RIGHTALT", 100),
    ("HOME", 102), ("UP", 103), ("PAGEUP", 104), ("LEFT", 105), ("RIGHT", 106), ("END", 107), ("DOWN", 108),
    ("PAGEDOWN", 109), ("INSERT", 110), ("DELETE", 111),
    ("MUTE", 113), ("VOLUMEDOWN", 114), ("VOLUMEUP", 115), ("PAUSE", 119),
    ("LEFTMETA", 125), ("RIGHTMETA", 126), ("COMPOSE", 127), ("CALC", 140), ("MAIL", 155), ("BACK", 158), ("FORWARD", 159),
    ("NEXTSONG", 163), ("PLAYPAUSE", 164), ("PREVIOUSSONG", 165), ("STOPCD", 166), ("HOMEPAGE", 172), ("REFRESH", 173),
    ("F13", 183), ("F14", 184), ("F15", 185), ("F16", 186), ("F17", 187), ("F18", 188), ("F19", 189), ("F20", 190),
    ("F21", 191), ("F22", 192), ("F23", 193), ("F24", 194), ("SEARCH", 217),
];

/// How Windows is told to press a key.
#[cfg(any(windows, test))]
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum WinKey {
    /// Hardware scancode (set 1), and whether it's an extended (E0) key.
    Scan(u16, bool),
    /// Virtual-key code, for keys keyboards don't send as plain scancodes.
    Vk(u16),
}

/// Linux key code -> Windows key. The main block's codes are the set-1 scancodes themselves.
#[cfg(any(windows, test))]
pub fn win_key(k: Key) -> Option<WinKey> {
    use WinKey::*;
    Some(match k {
        // Windows has NumLock and Pause the other way round from the scancode table: by name is safer.
        69 => Vk(0x90),
        119 => Vk(0x13),
        1..=83 | 86..=88 => Scan(k, false),
        96 => Scan(0x1c, true),
        97 => Scan(0x1d, true),
        98 => Scan(0x35, true),
        99 => Scan(0x37, true),
        100 => Scan(0x38, true),
        102 => Scan(0x47, true),
        103 => Scan(0x48, true),
        104 => Scan(0x49, true),
        105 => Scan(0x4b, true),
        106 => Scan(0x4d, true),
        107 => Scan(0x4f, true),
        108 => Scan(0x50, true),
        109 => Scan(0x51, true),
        110 => Scan(0x52, true),
        111 => Scan(0x53, true),
        125 => Scan(0x5b, true),
        126 => Scan(0x5c, true),
        127 => Scan(0x5d, true),
        // F13-F23 are 0x64-0x6e, F24 is 0x76.
        183..=193 => Scan(k - 183 + 0x64, false),
        194 => Scan(0x76, false),
        // Media and browser keys.
        113 => Vk(0xad),
        114 => Vk(0xae),
        115 => Vk(0xaf),
        140 => Vk(0xb7),
        155 => Vk(0xb4),
        158 => Vk(0xa6),
        159 => Vk(0xa7),
        163 => Vk(0xb0),
        164 => Vk(0xb3),
        165 => Vk(0xb1),
        166 => Vk(0xb2),
        172 => Vk(0xac),
        173 => Vk(0xa8),
        217 => Vk(0xaa),
        _ => return None,
    })
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;
    use std::str::FromStr;

    /// The Windows table has the kernel's codes, and every key in it can be sent.
    #[test]
    fn names_match_the_kernel() {
        for (name, code) in NAMES {
            let k = evdev::KeyCode::from_str(&format!("KEY_{name}")).unwrap_or_else(|_| panic!("KEY_{name} isn't a kernel key"));
            assert_eq!(k.code(), *code, "KEY_{name}");
            assert!(win_key(*code).is_some(), "KEY_{name} has no Windows key");
        }
        assert_eq!(evdev::KeyCode::BTN_LEFT.code(), BTN_LEFT);
        assert_eq!(evdev::KeyCode::BTN_EXTRA.code(), BTN_EXTRA);
        assert_eq!(ARROWS.map(evdev::KeyCode::new), [evdev::KeyCode::KEY_UP, evdev::KeyCode::KEY_DOWN, evdev::KeyCode::KEY_LEFT, evdev::KeyCode::KEY_RIGHT]);
    }

    #[test]
    fn aliases_and_windows_keys() {
        assert_eq!(key("ctrl"), Ok(29));
        assert_eq!(key("Super"), Ok(125));
        assert_eq!(key("-"), Ok(12));
        assert_eq!(key("f5"), Ok(63));
        assert!(key("nosuchkey").is_err());
        assert_eq!(win_key(key("a").unwrap()), Some(WinKey::Scan(0x1e, false)));
        assert_eq!(win_key(key("up").unwrap()), Some(WinKey::Scan(0x48, true)));
        assert_eq!(win_key(key("f13").unwrap()), Some(WinKey::Scan(0x64, false)));
        assert_eq!(win_key(key("volup").unwrap()), Some(WinKey::Vk(0xaf)));
    }
}
