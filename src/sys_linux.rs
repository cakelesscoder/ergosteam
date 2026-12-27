//! What ergosteam asks of the system, on Linux: paths, the status socket, shell commands,
//! running games, screen power, and the controller's hidraw node.

use sdl3_sys::everything::*;
use std::ffi::CStr;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;

/// A connection between the service and a client (the settings app, `ergosteam mode`).
pub type Stream = std::os::unix::net::UnixStream;

/// Where config.toml's folder lives.
pub fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config"))
}

/// pywal's palette, for `led.color = "pywal"`.
pub fn pywal_file() -> PathBuf {
    let cache = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".cache"));
    cache.join("wal").join("colors.json")
}

/// The status and command socket: $XDG_RUNTIME_DIR/ergosteam.sock.
fn socket_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("ergosteam.sock")
}

/// Connect to the running service.
pub fn connect() -> std::io::Result<Stream> {
    Stream::connect(socket_path())
}

/// The service's end of the socket.
pub struct Listener(UnixListener);

impl Listener {
    /// Open the socket. None: a service is already running.
    pub fn bind() -> std::io::Result<Option<Listener>> {
        if connect().is_ok() {
            return Ok(None);
        }
        let _ = std::fs::remove_file(socket_path());
        let l = UnixListener::bind(socket_path())?;
        l.set_nonblocking(true)?;
        Ok(Some(Listener(l)))
    }

    /// The next new client, if one is waiting. Never blocks.
    pub fn accept(&mut self) -> Option<Stream> {
        self.0.accept().ok().map(|(s, _)| s)
    }

    pub fn close(self) {
        let _ = std::fs::remove_file(socket_path());
    }
}

/// Once at startup. `service`: this is the long-running service, not a one-shot command.
pub fn init(service: bool) {
    if service {
        // Child processes from cmd: actions are reaped automatically.
        unsafe { libc::signal(libc::SIGCHLD, libc::SIG_IGN) };
    }
}

/// Run a `cmd:` action.
pub fn spawn(cmd: &str) {
    let _ = std::process::Command::new("sh").arg("-c").arg(cmd).spawn();
}

/// (Steam game running, a listed program running).
/// Steam game: Steam's launch wrapper ("reaper ... SteamLaunch") exists.
/// Listed program: argv[0] is a Windows path (`Z:\...\darner.exe`) whose file name is in `apps`.
/// Only listed programs count: plenty of Wine apps aren't games.
pub fn games_running(apps: &[String]) -> (bool, bool) {
    let (mut steam, mut wine) = (false, false);
    let Ok(dir) = std::fs::read_dir("/proc") else { return (false, false) };
    for e in dir.flatten() {
        let name = e.file_name();
        if !name.as_encoded_bytes().iter().all(u8::is_ascii_digit) {
            continue;
        }
        let cmd = std::fs::read(e.path().join("cmdline")).unwrap_or_default();
        let arg0 = cmd.split(|b| *b == 0).next().unwrap_or_default().to_ascii_lowercase();
        if arg0.ends_with(b"reaper") || arg0.ends_with(b"/reaper") {
            if cmd.windows(11).any(|w| w == b"SteamLaunch") {
                steam = true;
            }
        } else if !wine && arg0.len() > 3 && arg0[1] == b':' && arg0[2] == b'\\' {
            let file = arg0.rsplit(|b| *b == b'\\').next().unwrap_or_default();
            wine = apps.iter().any(|a| a.to_ascii_lowercase().as_bytes() == file);
        }
    }
    (steam, wine)
}

/// True when no connected display is powered on (DRM DPMS; niri's power-off-monitors sets it).
pub fn screens_off() -> bool {
    let Ok(dir) = std::fs::read_dir("/sys/class/drm") else { return false };
    let mut any = false;
    for e in dir.flatten() {
        let p = e.path();
        if std::fs::read_to_string(p.join("status")).map(|s| s.trim() == "connected").unwrap_or(false) {
            any = true;
            if std::fs::read_to_string(p.join("dpms")).map(|s| s.trim() == "On").unwrap_or(true) {
                return false;
            }
        }
    }
    any
}

/// The controller's hidraw node, for output reports SDL has no call for (pad haptics).
pub struct Hid(std::fs::File);

impl Hid {
    pub fn open(pad: *mut SDL_Gamepad) -> Option<Hid> {
        let p = unsafe { SDL_GetGamepadPath(pad) };
        if p.is_null() {
            return None;
        }
        let path = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
        std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(&path).ok().map(Hid)
    }

    /// Send an output report (first byte: the report number).
    pub fn write(&mut self, report: &[u8]) -> bool {
        self.0.write(report).is_ok()
    }
}

/// Valve (28DE) hidraw nodes this process doesn't have open, identified by sysfs path
/// (which changes every time the receiver re-enumerates, unlike the hidrawN name).
/// SDL can miss a node when the receiver re-enumerates: it tries to open it before udev grants
/// access, and never retries. A node listed here while no controller is open means a rescan.
pub fn unopened_controllers() -> Vec<String> {
    let held: Vec<String> = std::fs::read_dir("/proc/self/fd")
        .map(|d| d.flatten().filter_map(|e| std::fs::read_link(e.path()).ok()).map(|p| p.to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    let Ok(dir) = std::fs::read_dir("/sys/class/hidraw") else { return vec![] };
    let mut v: Vec<String> = dir
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let valve = std::fs::read_to_string(e.path().join("device/uevent")).map(|u| u.contains("000028DE")).unwrap_or(false);
            valve && !held.iter().any(|h| h == &format!("/dev/{name}"))
        })
        .filter_map(|e| std::fs::canonicalize(e.path()).ok().map(|p| p.to_string_lossy().into_owned()))
        .collect();
    v.sort();
    v
}
