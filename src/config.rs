//! config.toml (~/.config/ergosteam, or %APPDATA%\ergosteam on Windows): what each control does.
//! Re-read whenever the file changes.

use crate::keys::{self, Key};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const BUTTONS: [&str; 26] = [
    "a", "b", "x", "y", "view", "steam", "menu", "ls", "rs", "lb", "rb", "up", "down", "left", "right", "qam",
    "rp1", "lp1", "rp2", "lp2", "lpad", "rpad", "ls_touch", "rs_touch", "lgrip", "rgrip",
];
/// Triggers act as buttons too (past `trigger_threshold`).
pub const LT: &str = "lt";
pub const RT: &str = "rt";

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub led: Led,
    pub pads: Sides<Pad>,
    pub sticks: Sides<Stick>,
    /// button name -> action string (see `Action::parse`).
    pub buttons: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct General {
    /// Stop mapping while a Steam game runs (Steam Input takes over).
    pub pause_in_games: bool,
    /// Stop mapping while a Steam window (the client or Big Picture) has focus. On Linux this
    /// needs niri.
    pub pause_in_steam: bool,
    /// Holding all of these toggles ergosteam on/off.
    pub toggle: Vec<String>,
    /// Holding all of these switches between desktop mode and Xbox mode (virtual Xbox 360 pad).
    pub xbox: Vec<String>,
    /// Switch to Xbox mode while one of these programs runs outside Steam (on Linux: Windows
    /// programs under Wine/Proton), and back afterwards. File names, case-insensitive. Only
    /// listed programs count: other Wine apps aren't games.
    pub xbox_apps: Vec<String>,
    pub trigger_threshold: f32,
    /// Strength 0-1 of the haptic "clonk" when a trackpad is pressed (0 = off).
    pub click_haptics: f32,
    /// Trackpad calibration has been run (the settings app offers it until then).
    pub pads_calibrated: bool,
    /// Turn the controller off once every screen has been off this many minutes (0 = never).
    pub sleep_minutes: f32,
}

/// The light above the Steam button (Steam Controller only).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Led {
    /// "#rrggbb"; "pywal" for your pywal palette's accent (colour 4; "pywal:5" picks another
    /// of the sixteen), followed as `wal` re-runs; or "" for the controller's own colour (it
    /// shows the connection: white on the puck, blue on Bluetooth, green on USB).
    pub color: String,
    /// Brightness in percent (0 = off). Also dims the controller's own colour.
    pub brightness: f32,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Sides<T> {
    pub left: T,
    pub right: T,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Pad {
    /// "mouse" | "scroll" | "none"
    pub mode: String,
    pub sensitivity: f32,
    /// Pointer acceleration (0 = linear).
    pub accel: f32,
    /// Scroll: content follows the finger, like a laptop touchpad.
    pub natural: bool,
    /// 0 = raw, 1 = very smooth (one-euro filter: steady when slow, quick when fast).
    pub smoothing: f32,
    /// Keep going after a flick: the cursor rolls like a trackball, scrolling glides on.
    pub inertia: bool,
    /// How fast the roll slows (higher stops sooner).
    pub friction: f32,
    /// Haptic tick strength 0-1 (0 = off).
    pub haptics: f32,
    /// Pixels of cursor travel per haptic tick (scroll ticks once per notch).
    pub haptic_step: f32,
    /// A quick tap (no push) does what pressing the pad does.
    pub tap: bool,
    /// While dragging (a mouse button held), a finger at the pad's edge keeps the cursor
    /// moving that way. Speed multiplier, 0 = off.
    pub edge_motion: f32,
    /// Resting deadzone (fraction of the pad width): a still finger's wobble inside this radius
    /// doesn't move anything. Set by calibration.
    pub jitter: f32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Stick {
    /// "scroll" | "mouse" | "arrows" | "none"
    pub mode: String,
    pub speed: f32,
    pub deadzone: f32,
}

impl Default for General {
    fn default() -> Self {
        // darner.exe: a Wine game known to want an Xbox pad. Windows starts with an empty list.
        let xbox_apps = if cfg!(windows) { vec![] } else { vec!["darner.exe".into()] };
        Self { pause_in_games: true, pause_in_steam: true, toggle: vec!["steam".into(), "menu".into()], xbox: vec!["steam".into(), "view".into()], xbox_apps, trigger_threshold: 0.4, click_haptics: 1.0, pads_calibrated: false, sleep_minutes: 10.0 }
    }
}
impl Default for Led {
    fn default() -> Self {
        // 50 % is what the controller itself starts at.
        Self { color: String::new(), brightness: 50.0 }
    }
}
impl Default for Pad {
    fn default() -> Self {
        Self { mode: "none".into(), sensitivity: 1.0, accel: 0.6, natural: true, smoothing: 0.5, inertia: true, friction: 5.0, haptics: 0.5, haptic_step: 60.0, tap: true, edge_motion: 1.0, jitter: 0.004 }
    }
}
impl Default for Stick {
    fn default() -> Self {
        Self { mode: "none".into(), speed: 1.0, deadzone: 0.15 }
    }
}

impl Default for Config {
    fn default() -> Self {
        let b = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        Self {
            general: General::default(),
            led: Led::default(),
            pads: Sides { left: Pad { mode: "scroll".into(), friction: 2.5, ..Pad::default() }, right: Pad { mode: "mouse".into(), ..Pad::default() } },
            sticks: Sides { left: Stick { mode: "none".into(), ..Stick::default() }, right: Stick { mode: "scroll".into(), ..Stick::default() } },
            buttons: b(&[
                ("lpad", "click:left"),
                ("rpad", "click:left"),
                ("a", "click:left"),
                ("b", "click:right"),
                ("x", "click:middle"),
                ("y", "key:super"),
                ("rt", "click:left"),
                ("lt", "click:right"),
                ("rs", "click:middle"),
                ("lb", WM[0]),
                ("rb", WM[1]),
                ("lp1", WM[2]),
                ("lp2", WM[3]),
                ("rp1", "key:alt+left"),
                ("rp2", "key:alt+right"),
                ("up", "key:up"),
                ("down", "key:down"),
                ("left", "key:left"),
                ("right", "key:right"),
                ("view", "key:esc"),
                ("menu", "key:enter"),
            ]),
        }
    }
}

/// Window-manager defaults for LB, RB, L4, L5. Linux: niri columns and workspaces.
#[cfg(not(windows))]
const WM: [&str; 4] = ["cmd:niri msg action focus-column-left", "cmd:niri msg action focus-column-right", "cmd:niri msg action focus-workspace-up", "cmd:niri msg action focus-workspace-down"];
/// Windows: previous / next virtual desktop, Task View, Alt+Tab.
#[cfg(windows)]
const WM: [&str; 4] = ["key:ctrl+super+left", "key:ctrl+super+right", "key:super+tab", "key:alt+tab"];

pub fn path() -> PathBuf {
    crate::sys::config_dir().join("ergosteam").join("config.toml")
}

pub fn load() -> (Config, Option<String>) {
    let p = path();
    match std::fs::read_to_string(&p) {
        Ok(text) => match toml::from_str::<Config>(&text) {
            Ok(c) => {
                // Settings added since the file was written: fill them in so the UI shows them.
                let file: toml::Value = toml::from_str(&text).unwrap_or(toml::Value::Table(Default::default()));
                let full = toml::Value::try_from(&c).unwrap();
                if !covers(&file, &full) {
                    let header: String = text.lines().take_while(|l| l.starts_with('#') || l.trim().is_empty()).map(|l| format!("{l}\n")).collect();
                    let _ = std::fs::write(&p, format!("{}{}", if header.is_empty() { HEADER.to_string() } else { header }, toml::to_string_pretty(&c).unwrap()));
                }
                (c, None)
            }
            Err(e) => (Config::default(), Some(format!("config error, using defaults: {e}"))),
        },
        Err(_) => {
            let c = Config::default();
            let _ = std::fs::create_dir_all(p.parent().unwrap());
            let _ = std::fs::write(&p, format!("{HEADER}{}", toml::to_string_pretty(&c).unwrap()));
            (c, None)
        }
    }
}

const HEADER: &str = "# ergosteam: Steam Controller -> desktop mouse/keyboard. Saved changes apply live.
# Buttons: a b x y view steam menu qam ls rs lb rb lt rt up down left right
#          lp1 lp2 rp1 rp2 (back paddles)  lpad rpad (pressing a trackpad)
#          ls_touch rs_touch (thumb on a stick)  lgrip rgrip (grip sensors)
# Actions: click:left|right|middle|back|forward   key:ctrl+shift+t   cmd:<shell command>
#          scroll:up|down|left|right   toggle (ergosteam on/off)   none
# Xbox mode (general.xbox chord, default Steam + View): the controller becomes a virtual Xbox 360
# pad for browsers, Wine and games; the mouse/keyboard mapping is off until you switch back.
# Pads: mode = mouse | scroll | none     Sticks: mode = scroll | mouse | arrows | none
# LED:  color = '#rrggbb' | 'pywal' (your pywal accent) | '' (the controller's own colour)
#       brightness = 0-100

";

#[derive(Clone, Debug)]
pub enum Action {
    None,
    Click(Key),
    Keys(Vec<Key>),
    Cmd(String),
    Scroll(i32, i32),
    Toggle,
}

impl Action {
    pub fn parse(s: &str) -> Result<Action, String> {
        let s = s.trim();
        let (kind, arg) = s.split_once(':').unwrap_or((s, ""));
        Ok(match kind {
            "" | "none" => Action::None,
            "toggle" => Action::Toggle,
            "cmd" => Action::Cmd(arg.to_string()),
            "click" => Action::Click(match arg {
                "left" => keys::BTN_LEFT,
                "right" => keys::BTN_RIGHT,
                "middle" => keys::BTN_MIDDLE,
                "back" | "side" => keys::BTN_SIDE,
                "forward" | "extra" => keys::BTN_EXTRA,
                o => return Err(format!("unknown click '{o}'")),
            }),
            "scroll" => match arg {
                "up" => Action::Scroll(0, 1),
                "down" => Action::Scroll(0, -1),
                "left" => Action::Scroll(-1, 0),
                "right" => Action::Scroll(1, 0),
                o => return Err(format!("unknown scroll '{o}'")),
            },
            "key" => Action::Keys(arg.split('+').map(keys::key).collect::<Result<_, _>>()?),
            o => return Err(format!("unknown action '{o}'")),
        })
    }
}

/// What `led.color` asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LedColor {
    /// The controller's own colour.
    Own,
    Rgb([u8; 3]),
    /// This colour (0-15) of the pywal palette.
    Pywal(usize),
}

impl LedColor {
    pub fn parse(s: &str) -> Result<LedColor, String> {
        let t = s.trim().to_lowercase();
        if t.is_empty() || t == "default" || t == "none" {
            return Ok(LedColor::Own);
        }
        if let Some(rest) = t.strip_prefix("pywal") {
            let n = rest.strip_prefix(':').unwrap_or(if rest.is_empty() { "4" } else { "x" }).trim_start_matches("color");
            return n.parse().ok().filter(|n| *n < 16).map(LedColor::Pywal).ok_or_else(|| format!("led.color: '{s}' isn't pywal or pywal:0 to pywal:15"));
        }
        rgb(&t).map(LedColor::Rgb).ok_or_else(|| format!("led.color: '{s}' isn't a colour like #ff8800, or pywal"))
    }
}

/// A palette colour for a light. Wallpaper palettes are muted, and a muted colour on an LED is
/// just a dim off-white, so keep the hue but make it bright and more saturated. (Brightness is
/// the LED's own setting.)
pub fn vivid([r, g, b]: [u8; 3]) -> [u8; 3] {
    let (max, min) = (r.max(g).max(b) as f32, r.min(g).min(b) as f32);
    if max == 0.0 || max == min {
        return [255, 255, 255];
    }
    // Saturation s becomes 1 - (1 - s)^3; the brightest channel becomes 255.
    let s = (max - min) / max;
    let floor = (1.0 - s).powi(3);
    [r, g, b].map(|c| {
        let hue = (c as f32 - min) / (max - min);
        (255.0 * (floor + (1.0 - floor) * hue)).round() as u8
    })
}

/// "#rrggbb" (or "#rgb", the # optional) -> [r, g, b].
pub fn rgb(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().trim_start_matches('#');
    if !h.is_ascii() {
        return None;
    }
    let p = |x: &str| u8::from_str_radix(x, 16).ok();
    match h.len() {
        6 => Some([p(&h[0..2])?, p(&h[2..4])?, p(&h[4..6])?]),
        3 => Some([p(&h[0..1])? * 17, p(&h[1..2])? * 17, p(&h[2..3])? * 17]),
        _ => None,
    }
}

/// Does `have` contain every key that `want` has (recursively, tables only)?
fn covers(have: &toml::Value, want: &toml::Value) -> bool {
    match (have, want) {
        (toml::Value::Table(h), toml::Value::Table(w)) => w.iter().all(|(k, wv)| h.get(k).is_some_and(|hv| covers(hv, wv))),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours() {
        assert_eq!(rgb("#ff8000"), Some([255, 128, 0]));
        assert_eq!(rgb("0af"), Some([0, 170, 255]));
        assert_eq!(rgb(""), None);
        assert_eq!(rgb("#ggg"), None);
        assert_eq!(rgb("#ff80"), None);
        assert_eq!(LedColor::parse(""), Ok(LedColor::Own));
        assert_eq!(LedColor::parse("#FF8000"), Ok(LedColor::Rgb([255, 128, 0])));
        assert_eq!(LedColor::parse("pywal"), Ok(LedColor::Pywal(4)));
        assert_eq!(LedColor::parse("pywal:color12"), Ok(LedColor::Pywal(12)));
        assert!(LedColor::parse("pywal:16").is_err());
        assert!(LedColor::parse("pywalx").is_err());
        assert!(LedColor::parse("purple").is_err());
    }

    #[test]
    fn vivid_keeps_the_hue() {
        // Already pure: unchanged. Grey: white.
        assert_eq!(vivid([255, 0, 0]), [255, 0, 0]);
        assert_eq!(vivid([90, 90, 90]), [255, 255, 255]);
        // A muted blue stays blue-led, at full brightness, with less white in it.
        let [r, g, b] = vivid([0x5a, 0x6b, 0x8c]);
        assert_eq!(b, 255);
        assert!(r < g && g < b);
        assert!((r as f32) / 255.0 < 0x5a as f32 / 0x8c as f32);
    }

    /// Every default binding parses, on this platform's key table.
    #[test]
    fn defaults_parse() {
        for (k, v) in &Config::default().buttons {
            Action::parse(v).unwrap_or_else(|e| panic!("{k}: {e}"));
        }
    }

    /// A config from before a setting existed still loads, with the new setting at its default.
    #[test]
    fn old_config_gets_new_settings() {
        let c: Config = toml::from_str("[general]\npause_in_games = false\n").unwrap();
        assert!(!c.general.pause_in_games);
        assert_eq!(c.led, Led::default());
    }
}
