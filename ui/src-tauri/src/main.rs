//! ergosteam settings: edits config.toml (the service reloads it live) and shows the controller
//! live over the service's socket. Themed from pywal like the other apps, where there is one.

// No console window behind the app on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, UNIX_EPOCH};
use tauri::{Emitter, Manager};

type Res<T> = Result<T, String>;

fn env_dir(var: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(var).unwrap_or_default())
}
fn home() -> PathBuf {
    env_dir(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
}
/// The same file the service reads (its `config::path`).
fn config_path() -> PathBuf {
    let dir = if cfg!(windows) { env_dir("APPDATA") } else { std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config")) };
    dir.join("ergosteam").join("config.toml")
}

/// The service's socket (its `sys::connect`): a Unix socket on Linux.
#[cfg(not(windows))]
type Stream = std::os::unix::net::UnixStream;
#[cfg(not(windows))]
fn connect() -> std::io::Result<Stream> {
    Stream::connect(PathBuf::from(std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into())).join("ergosteam.sock"))
}

/// On Windows, a loopback port: the service writes "<port> <key>" to a file only this user can
/// read, and takes commands only after the key.
#[cfg(windows)]
type Stream = std::net::TcpStream;
#[cfg(windows)]
fn connect() -> std::io::Result<Stream> {
    let text = std::fs::read_to_string(env_dir("LOCALAPPDATA").join("ergosteam").join("ergosteam.port"))?;
    let (port, key) = text.trim().split_once(' ').ok_or(std::io::ErrorKind::InvalidData)?;
    let port: u16 = port.parse().map_err(|_| std::io::ErrorKind::InvalidData)?;
    let mut s = Stream::connect_timeout(&(std::net::Ipv4Addr::LOCALHOST, port).into(), Duration::from_secs(1))?;
    let _ = s.set_nodelay(true);
    writeln!(s, "{key}")?;
    Ok(s)
}

/// "windows" or "linux": the page shows what fits.
#[tauri::command]
fn platform() -> &'static str {
    std::env::consts::OS
}

#[tauri::command]
fn get_config() -> Res<Value> {
    let text = std::fs::read_to_string(config_path()).map_err(|e| format!("can't read config: {e}"))?;
    let t: toml::Value = toml::from_str(&text).map_err(|e| format!("config error: {e}"))?;
    serde_json::to_value(t).map_err(|e| e.to_string())
}

/// Write the config back, keeping the comment header at the top of the file.
#[tauri::command]
fn save_config(value: Value) -> Res<()> {
    let p = config_path();
    let old = std::fs::read_to_string(&p).unwrap_or_default();
    let header: String = old.lines().take_while(|l| l.starts_with('#') || l.trim().is_empty()).map(|l| format!("{l}\n")).collect();
    let t: toml::Value = serde_json::from_value(value).map_err(|e| e.to_string())?;
    let body = toml::to_string_pretty(&t).map_err(|e| e.to_string())?;
    let tmp = p.with_extension("toml.tmp");
    std::fs::write(&tmp, header + &body).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

#[tauri::command]
fn read_pywal() -> Res<Value> {
    let p = home().join(".cache/wal/colors.json");
    let text = std::fs::read_to_string(&p).map_err(|_| "Pywal colours not found (~/.cache/wal/colors.json)".to_string())?;
    let mut v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let mtime = std::fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
    v["mtime"] = mtime.into();
    Ok(v)
}

#[tauri::command]
fn read_wallpaper(path: String) -> Res<tauri::ipc::Response> {
    std::fs::read(&path).map(tauri::ipc::Response::new).map_err(|e| format!("couldn't read wallpaper: {e}"))
}

struct Conn(Mutex<Option<Stream>>);

/// Send a command to the service (pause / resume / toggle / reload).
/// While recording a key combo: grab the keyboard. On Wayland GTK then asks the compositor to
/// inhibit its shortcuts (keyboard-shortcuts-inhibit), so Super+Enter etc. reach the recorder
/// instead of niri.
#[tauri::command]
fn grab_keys(window: tauri::WebviewWindow, on: bool) -> Res<()> {
    #[cfg(target_os = "linux")]
    {
        let w = window.clone();
        window
            .run_on_main_thread(move || {
                use gtk::prelude::*;
                let Ok(gw) = w.gtk_window() else { return };
                let Some(gdkw) = gw.window() else { return };
                let Some(seat) = gdkw.display().default_seat() else { return };
                if on {
                    seat.grab(&gdkw, gtk::gdk::SeatCapabilities::KEYBOARD, false, None, None, None);
                } else {
                    seat.ungrab();
                }
            })
            .map_err(|e| e.to_string())?;
    }
    // Elsewhere the page records what the system lets through.
    #[cfg(not(target_os = "linux"))]
    let _ = (window, on);
    Ok(())
}

#[tauri::command]
fn service_cmd(cmd: String, conn: tauri::State<Conn>) -> Res<()> {
    let mut g = conn.0.lock().unwrap();
    let s = g.as_mut().ok_or("ergosteam service isn't running")?;
    s.write_all(format!("{cmd}\n").as_bytes()).map_err(|e| e.to_string())
}

#[cfg(not(windows))]
#[tauri::command]
fn start_service() -> Res<()> {
    let ok = std::process::Command::new("systemctl").args(["--user", "restart", "ergosteam.service"]).status().map_err(|e| e.to_string())?;
    if ok.success() { Ok(()) } else { Err("systemctl --user restart ergosteam failed".into()) }
}

/// ergosteam.exe, which sits next to this program.
#[cfg(windows)]
fn service_exe() -> Res<std::process::Command> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("ergosteam.exe");
    if !exe.exists() {
        return Err(format!("{} not found: keep ergosteam.exe next to ergosteam-ui.exe", exe.display()));
    }
    let mut c = std::process::Command::new(exe);
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    Ok(c)
}

#[cfg(windows)]
#[tauri::command]
fn start_service() -> Res<()> {
    service_exe()?.spawn().map(|_| ()).map_err(|e| format!("couldn't start ergosteam.exe: {e}"))
}

/// Windows: does the service start when you sign in? `on`: change it first.
/// (`ergosteam autostart [on|off]` prints the state.) Linux uses the systemd unit: None.
#[tauri::command]
fn autostart(on: Option<bool>) -> Res<Option<bool>> {
    #[cfg(windows)]
    {
        let mut c = service_exe()?;
        c.arg("autostart");
        if let Some(on) = on {
            c.arg(if on { "on" } else { "off" });
        }
        let out = c.output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        Ok(Some(String::from_utf8_lossy(&out.stdout).trim() == "on"))
    }
    #[cfg(not(windows))]
    {
        let _ = on;
        Ok(None)
    }
}

/// Relay the service's live status lines to the page as "status" events; reconnect as needed.
fn status_thread(app: tauri::AppHandle) {
    std::thread::spawn(move || loop {
        match connect() {
            Ok(s) => {
                if let Ok(w) = s.try_clone() {
                    *app.state::<Conn>().0.lock().unwrap() = Some(w);
                }
                for line in BufReader::new(s).lines() {
                    let Ok(line) = line else { break };
                    let _ = app.emit("status", line);
                }
                *app.state::<Conn>().0.lock().unwrap() = None;
            }
            Err(_) => {
                let _ = app.emit("status", "null".to_string());
            }
        }
        std::thread::sleep(Duration::from_millis(800));
    });
}

fn main() {
    tauri::Builder::default()
        .manage(Conn(Mutex::new(None)))
        .setup(|app| {
            status_thread(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![get_config, save_config, read_pywal, read_wallpaper, service_cmd, start_service, grab_keys, platform, autostart])
        .run(tauri::generate_context!())
        .expect("error while running ergosteam");
}
