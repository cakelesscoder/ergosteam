//! ~/.config/ergosteam/config.toml: what each control does. Re-read whenever the file changes.

use evdev::KeyCode;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::str::FromStr;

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
    /// Stop mapping while a Steam window (the client or Big Picture) has focus. niri only.
    pub pause_in_steam: bool,
    /// Holding all of these toggles ergosteam on/off.
    pub toggle: Vec<String>,
    /// Holding all of these switches between desktop mode and Xbox mode (virtual Xbox 360 pad).
    pub xbox: Vec<String>,
    /// Switch to Xbox mode while one of these Windows programs runs (Wine/Proton, outside
    /// Steam), and back afterwards. File names, case-insensitive. Only listed programs count:
    /// other Wine apps aren't games.
    pub xbox_apps: Vec<String>,
    pub trigger_threshold: f32,
    /// Strength 0-1 of the haptic "clonk" when a trackpad is pressed (0 = off).
    pub click_haptics: f32,
    /// Trackpad calibration has been run (the settings app offers it until then).
    pub pads_calibrated: bool,
    /// Turn the controller off once every screen has been off this many minutes (0 = never).
    pub sleep_minutes: f32,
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
        Self { pause_in_games: true, pause_in_steam: true, toggle: vec!["steam".into(), "menu".into()], xbox: vec!["steam".into(), "view".into()], xbox_apps: vec!["darner.exe".into()], trigger_threshold: 0.4, click_haptics: 1.0, pads_calibrated: false, sleep_minutes: 10.0 }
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
                ("lb", "cmd:niri msg action focus-column-left"),
                ("rb", "cmd:niri msg action focus-column-right"),
                ("lp1", "cmd:niri msg action focus-workspace-up"),
                ("lp2", "cmd:niri msg action focus-workspace-down"),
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

pub fn path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config"));
    base.join("ergosteam/config.toml")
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

";

#[derive(Clone, Debug)]
pub enum Action {
    None,
    Click(KeyCode),
    Keys(Vec<KeyCode>),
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
                "left" => KeyCode::BTN_LEFT,
                "right" => KeyCode::BTN_RIGHT,
                "middle" => KeyCode::BTN_MIDDLE,
                "back" | "side" => KeyCode::BTN_SIDE,
                "forward" | "extra" => KeyCode::BTN_EXTRA,
                o => return Err(format!("unknown click '{o}'")),
            }),
            "scroll" => match arg {
                "up" => Action::Scroll(0, 1),
                "down" => Action::Scroll(0, -1),
                "left" => Action::Scroll(-1, 0),
                "right" => Action::Scroll(1, 0),
                o => return Err(format!("unknown scroll '{o}'")),
            },
            "key" => Action::Keys(arg.split('+').map(key).collect::<Result<_, _>>()?),
            o => return Err(format!("unknown action '{o}'")),
        })
    }
}

pub fn key(name: &str) -> Result<KeyCode, String> {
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
    KeyCode::from_str(&format!("KEY_{up}")).map_err(|_| format!("unknown key '{name}'"))
}

/// Does `have` contain every key that `want` has (recursively, tables only)?
fn covers(have: &toml::Value, want: &toml::Value) -> bool {
    match (have, want) {
        (toml::Value::Table(h), toml::Value::Table(w)) => w.iter().all(|(k, wv)| h.get(k).is_some_and(|hv| covers(hv, wv))),
        _ => true,
    }
}
