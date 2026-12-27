//! Is Steam the focused window? Watched on a background thread: niri's event stream on Linux,
//! the foreground window on Windows.

use sdl3_sys::everything::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
#[cfg(not(windows))]
use {
    serde_json::Value,
    std::collections::HashSet,
    std::io::{BufRead, BufReader, Write},
    std::os::unix::net::UnixStream,
};

/// Which windows are Steam's, and which window has focus.
#[cfg(not(windows))]
#[derive(Default)]
struct Windows {
    steam: HashSet<u64>,
    focused: Option<u64>,
}

#[cfg(not(windows))]
impl Windows {
    fn window(&mut self, w: &Value) {
        let Some(id) = w["id"].as_u64() else { return };
        // The client, its dialogs and Big Picture all use the class "steam". Games are
        // "steam_app_<id>" and don't count here (`pause_in_games` covers them).
        if w["app_id"].as_str().is_some_and(|a| a.eq_ignore_ascii_case("steam")) {
            self.steam.insert(id);
        } else {
            self.steam.remove(&id);
        }
        if w["is_focused"] == true {
            self.focused = Some(id);
        } else if self.focused == Some(id) {
            self.focused = None;
        }
    }

    fn event(&mut self, e: &Value) {
        if let Some(ws) = e["WindowsChanged"]["windows"].as_array() {
            *self = Self::default();
            ws.iter().for_each(|w| self.window(w));
        } else if let Some(o) = e.get("WindowOpenedOrChanged") {
            self.window(&o["window"]);
        } else if let Some(c) = e.get("WindowClosed") {
            if let Some(id) = c["id"].as_u64() {
                self.steam.remove(&id);
                if self.focused == Some(id) {
                    self.focused = None;
                }
            }
        } else if let Some(f) = e.get("WindowFocusChanged") {
            // null: nothing focused, or a launcher/panel has the keyboard.
            self.focused = f["id"].as_u64();
        }
    }

    fn steam_focused(&self) -> bool {
        self.focused.is_some_and(|id| self.steam.contains(&id))
    }
}

/// Follow focus for the life of the process. Always false when not running under niri.
#[cfg(not(windows))]
pub fn watch() -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    if let Some(path) = std::env::var_os("NIRI_SOCKET") {
        let f = flag.clone();
        std::thread::spawn(move || {
            loop {
                if let Err(e) = follow(&path, &f) {
                    eprintln!("ergosteam: niri event stream: {e}");
                }
                // Lost the stream: don't stay paused on stale news.
                set(&f, false);
                std::thread::sleep(Duration::from_secs(5));
            }
        });
    } else {
        eprintln!("ergosteam: NIRI_SOCKET not set, can't tell when Steam is focused");
    }
    flag
}

#[cfg(not(windows))]
fn follow(path: &std::ffi::OsStr, flag: &AtomicBool) -> std::io::Result<()> {
    let mut s = UnixStream::connect(path)?;
    s.write_all(b"\"EventStream\"\n")?;
    let mut win = Windows::default();
    for line in BufReader::new(s).lines() {
        if let Ok(e) = serde_json::from_str(&line?) {
            win.event(&e);
            set(flag, win.steam_focused());
        }
    }
    Err(std::io::ErrorKind::UnexpectedEof.into())
}

/// Store the state, waking the main loop (asleep in SDL_WaitEventTimeout) when it changed.
fn set(flag: &AtomicBool, on: bool) {
    if flag.swap(on, Ordering::Relaxed) != on {
        unsafe {
            let mut ev: SDL_Event = std::mem::zeroed();
            ev.r#type = SDL_EVENT_USER.0;
            SDL_PushEvent(&mut ev);
        }
    }
}

/// Follow focus for the life of the process: is the foreground window one of Steam's?
#[cfg(windows)]
pub fn watch() -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    let f = flag.clone();
    std::thread::spawn(move || {
        loop {
            set(&f, crate::sys::steam_focused());
            std::thread::sleep(Duration::from_millis(300));
        }
    });
    flag
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;
    use serde_json::json;

    fn win(id: u64, app: Value, focused: bool) -> Value {
        json!({"id": id, "app_id": app, "title": "", "is_focused": focused})
    }

    #[test]
    fn follows_focus() {
        let mut w = Windows::default();
        w.event(&json!({"WindowsChanged": {"windows": [win(1, json!("foot"), true), win(2, json!("steam"), false), win(3, json!("steam_app_620"), false)]}}));
        assert!(!w.steam_focused());
        w.event(&json!({"WindowFocusChanged": {"id": 2}}));
        assert!(w.steam_focused());
        w.event(&json!({"WindowFocusChanged": {"id": 3}}));
        assert!(!w.steam_focused());
        w.event(&json!({"WindowFocusChanged": {"id": 2}}));
        w.event(&json!({"WindowFocusChanged": {"id": null}}));
        assert!(!w.steam_focused());
    }

    #[test]
    fn late_app_id_and_close() {
        let mut w = Windows::default();
        // X11 windows can map before their class is known.
        w.event(&json!({"WindowOpenedOrChanged": {"window": win(5, json!(null), true)}}));
        assert!(!w.steam_focused());
        w.event(&json!({"WindowOpenedOrChanged": {"window": win(5, json!("steam"), true)}}));
        assert!(w.steam_focused());
        w.event(&json!({"WindowClosed": {"id": 5}}));
        assert!(!w.steam_focused());
    }
}
