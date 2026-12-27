//! What ergosteam asks of the system, on Windows: paths, the status socket, shell commands,
//! running games, screen power, the controller's HID device, and starting with Windows.

use sdl3_sys::everything::*;
use std::ffi::c_void;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::os::windows::io::IntoRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::{FILE_TYPE_UNKNOWN, GetFileType};
use windows_sys::Win32::System::Console::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Power::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, GetForegroundWindow, GetWindowThreadProcessId, PBT_POWERSETTINGCHANGE};

/// A connection between the service and a client (the settings app, `ergosteam mode`).
pub type Stream = std::net::TcpStream;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn env_dir(var: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

/// %LOCALAPPDATA%\ergosteam: the port file and the log.
fn local_dir() -> PathBuf {
    let d = env_dir("LOCALAPPDATA").join("ergosteam");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Where config.toml's folder lives: %APPDATA%.
pub fn config_dir() -> PathBuf {
    env_dir("APPDATA")
}

/// pywal's palette, for `led.color = "pywal"` (where pywal's Windows ports put it).
pub fn pywal_file() -> PathBuf {
    env_dir("USERPROFILE").join(".cache").join("wal").join("colors.json")
}

/// The service listens on a loopback TCP port and writes "<port> <key>" here. Only this user
/// can read the file, and a client must send the key first, so other users and web pages
/// (which can reach loopback ports) can't send commands.
fn port_file() -> PathBuf {
    local_dir().join("ergosteam.port")
}

/// Connect to the running service.
pub fn connect() -> std::io::Result<Stream> {
    let text = std::fs::read_to_string(port_file())?;
    let (port, key) = text.trim().split_once(' ').ok_or(std::io::ErrorKind::InvalidData)?;
    let port: u16 = port.parse().map_err(|_| std::io::ErrorKind::InvalidData)?;
    let mut s = Stream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_secs(1))?;
    let _ = s.set_nodelay(true);
    writeln!(s, "{key}")?;
    Ok(s)
}

/// The service's end: the listening port, and connections that haven't sent the key yet.
pub struct Listener {
    tcp: TcpListener,
    key: String,
    waiting: Vec<(Stream, Vec<u8>, Instant)>,
}

impl Listener {
    /// Open the port. None: a service is already running.
    pub fn bind() -> std::io::Result<Option<Listener>> {
        // Running: it answers the key with a status line. (A stale port file may point at
        // some other program's port by now, which wouldn't.)
        if let Ok(s) = connect() {
            let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
            let mut line = String::new();
            if BufReader::new(s).read_line(&mut line).is_ok() && line.starts_with('{') {
                return Ok(None);
            }
        }
        let tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        tcp.set_nonblocking(true)?;
        let random = || std::collections::hash_map::RandomState::new().build_hasher().finish();
        let key = format!("{:016x}{:016x}", random(), random());
        std::fs::write(port_file(), format!("{} {key}\n", tcp.local_addr()?.port()))?;
        Ok(Some(Listener { tcp, key, waiting: vec![] }))
    }

    /// The next new client that has sent the key, if any. Never blocks.
    pub fn accept(&mut self) -> Option<Stream> {
        while let Ok((s, _)) = self.tcp.accept() {
            if s.set_nonblocking(true).is_ok() {
                let _ = s.set_nodelay(true);
                self.waiting.push((s, vec![], Instant::now()));
            }
        }
        let mut ready = None;
        let mut i = 0;
        while i < self.waiting.len() && ready.is_none() {
            let (s, line, since) = &mut self.waiting[i];
            // Byte by byte, so nothing after the key's line is swallowed.
            let mut b = [0u8];
            let mut done = false;
            while !done && line.len() <= self.key.len() {
                match s.read(&mut b) {
                    Ok(1) if b[0] == b'\n' => done = true,
                    Ok(1) => line.push(b[0]),
                    Ok(_) => line.resize(self.key.len() + 1, 0),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(_) => line.resize(self.key.len() + 1, 0),
                }
            }
            let good = done && line.strip_suffix(b"\r").unwrap_or(line) == self.key.as_bytes();
            if good {
                ready = Some(self.waiting.remove(i).0);
            } else if done || line.len() > self.key.len() || since.elapsed() > Duration::from_secs(2) {
                self.waiting.remove(i);
            } else {
                i += 1;
            }
        }
        ready
    }

    pub fn close(self) {
        let _ = std::fs::remove_file(port_file());
    }
}

/// Once at startup. ergosteam has no console window of its own, so: started from a terminal,
/// print there; otherwise the service logs to %LOCALAPPDATA%\ergosteam\ergosteam.log.
/// Output that was redirected (`ergosteam mode > file`, a pipe) is left alone.
pub fn init(service: bool) {
    unsafe {
        let console = AttachConsole(ATTACH_PARENT_PROCESS) != 0;
        for id in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            let h = GetStdHandle(id);
            if !h.is_null() && h != INVALID_HANDLE_VALUE && GetFileType(h) != FILE_TYPE_UNKNOWN {
                continue;
            }
            let file = if console {
                std::fs::OpenOptions::new().read(true).write(true).open("CONOUT$").ok()
            } else if service && id == STD_ERROR_HANDLE {
                std::fs::File::create(local_dir().join("ergosteam.log")).ok()
            } else {
                None
            };
            if let Some(f) = file {
                // Kept open for the life of the process.
                SetStdHandle(id, f.into_raw_handle() as HANDLE);
            }
        }
    }
}

/// Run a `cmd:` action with cmd.exe, without a console window flashing up.
pub fn spawn(cmd: &str) {
    let _ = std::process::Command::new("cmd").arg("/C").raw_arg(cmd).creation_flags(CREATE_NO_WINDOW).spawn();
}

fn file_name(path: &[u16]) -> String {
    let len = path.iter().position(|c| *c == 0).unwrap_or(path.len());
    let s = String::from_utf16_lossy(&path[..len]);
    s.rsplit(['\\', '/']).next().unwrap_or_default().to_lowercase()
}

fn reg_dword(key: &str, value: &str) -> Option<u32> {
    let (mut data, mut size) = (0u32, 4u32);
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(value).as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut data as *mut u32 as *mut c_void, &mut size) };
    (r == ERROR_SUCCESS).then_some(data)
}

/// (Steam game running, a listed program running).
/// Steam game: Steam keeps the running game's id in the registry (0 when none).
/// Listed program: a process whose file name is in `apps`.
pub fn games_running(apps: &[String]) -> (bool, bool) {
    let steam = reg_dword("Software\\Valve\\Steam", "RunningAppID").is_some_and(|id| id != 0);
    let mut listed = false;
    if !apps.is_empty() {
        let apps: Vec<String> = apps.iter().map(|a| a.to_lowercase()).collect();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap != INVALID_HANDLE_VALUE {
                let mut e: PROCESSENTRY32W = std::mem::zeroed();
                e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
                let mut more = Process32FirstW(snap, &mut e) != 0;
                while more && !listed {
                    listed = apps.contains(&file_name(&e.szExeFile));
                    more = Process32NextW(snap, &mut e) != 0;
                }
                CloseHandle(snap);
            }
        }
    }
    (steam, listed)
}

/// Is the foreground window one of Steam's (the client or Big Picture)? Games are their own
/// programs and don't count here.
pub fn steam_focused() -> bool {
    unsafe {
        let w = GetForegroundWindow();
        if w.is_null() {
            return false;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(w, &mut pid);
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(h);
        ok && matches!(file_name(&buf[..len as usize]).as_str(), "steam.exe" | "steamwebhelper.exe")
    }
}

static DISPLAY_OFF: AtomicBool = AtomicBool::new(false);

/// Windows calls this when the display goes off (0), on (1) or dim (2), and once on registering.
unsafe extern "system" fn display_state(_context: *const c_void, kind: u32, setting: *const c_void) -> u32 {
    if kind == PBT_POWERSETTINGCHANGE && !setting.is_null() {
        let s = unsafe { &*(setting as *const POWERBROADCAST_SETTING) };
        let g = GUID_CONSOLE_DISPLAY_STATE;
        let same = (s.PowerSetting.data1, s.PowerSetting.data2, s.PowerSetting.data3, s.PowerSetting.data4) == (g.data1, g.data2, g.data3, g.data4);
        if same && s.DataLength >= 1 {
            DISPLAY_OFF.store(s.Data[0] == 0, Ordering::Relaxed);
        }
    }
    0
}

/// True while Windows has the display switched off.
pub fn screens_off() -> bool {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| unsafe {
        // Leaked: Windows keeps using it.
        let params = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(display_state), Context: std::ptr::null_mut() }));
        let mut handle = std::ptr::null_mut();
        PowerSettingRegisterNotification(&GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_CALLBACK, params as *mut _ as HANDLE, &mut handle);
    });
    DISPLAY_OFF.load(Ordering::Relaxed)
}

/// The controller's HID device, for output reports SDL's gamepad calls don't cover (pad
/// haptics). Opened a second time next to SDL's own handle.
pub struct Hid(*mut SDL_hid_device);

impl Hid {
    pub fn open(pad: *mut SDL_Gamepad) -> Option<Hid> {
        let path = unsafe { SDL_GetGamepadPath(pad) };
        if path.is_null() {
            return None;
        }
        let dev = unsafe { SDL_hid_open_path(path) };
        (!dev.is_null()).then_some(Hid(dev))
    }

    /// Send an output report (first byte: the report number).
    pub fn write(&mut self, report: &[u8]) -> bool {
        unsafe { SDL_hid_write(self.0, report.as_ptr(), report.len()) >= 0 }
    }
}

impl Drop for Hid {
    fn drop(&mut self) {
        unsafe { SDL_hid_close(self.0) };
    }
}

/// Linux needs this to find controllers SDL missed; Windows doesn't.
pub fn unopened_controllers() -> Vec<String> {
    vec![]
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

/// `ergosteam autostart [on|off]`: start the service when you sign in to Windows (a value in
/// your user's Run key). Without an argument, prints "on" or "off".
pub fn autostart(arg: Option<&str>) -> i32 {
    let (key, name) = (wide(RUN_KEY), wide("ergosteam"));
    let is_on = || unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) == ERROR_SUCCESS };
    let r = match arg {
        None | Some("status") => ERROR_SUCCESS,
        Some("on") => {
            let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            let cmd = wide(&format!("\"{exe}\""));
            unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, cmd.as_ptr() as *const c_void, (cmd.len() * 2) as u32) }
        }
        Some("off") => match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) } {
            ERROR_FILE_NOT_FOUND => ERROR_SUCCESS,
            r => r,
        },
        Some(_) => {
            eprintln!("usage: ergosteam autostart [on|off]");
            return 2;
        }
    };
    if r != ERROR_SUCCESS {
        eprintln!("ergosteam: couldn't change the Run key (error {r})");
        return 1;
    }
    println!("{}", if is_on() { "on" } else { "off" });
    0
}
