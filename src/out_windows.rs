//! Mouse and keyboard on Windows: injected with SendInput, which every app sees as real input
//! (except windows running as administrator, and the lock and UAC screens).
//! In Xbox mode, also a virtual Xbox 360 pad through the ViGEmBus driver.

use crate::keys::{self, Key, WinKey};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

/// Is this gamepad our own virtual pad? ViGEm's pad can't be marked, so while it's plugged in
/// no Microsoft pad is taken as the controller.
pub fn is_own_pad(vendor: u16, _product: u16, _version: u16, xbox_mode: bool) -> bool {
    xbox_mode && vendor == 0x045e
}

/// A virtual Xbox 360 pad. Only sends what changed.
pub struct Xpad {
    target: vigem_client::Xbox360Wired<vigem_client::Client>,
    buttons: [bool; 11],
    axes: [i32; 8],
}

impl Xpad {
    pub fn new() -> std::io::Result<Xpad> {
        let err = |what: &str, e: vigem_client::Error| std::io::Error::other(format!("{what}: {e:?}"));
        let client = vigem_client::Client::connect().map_err(|e| err("Xbox mode needs the ViGEmBus driver (github.com/nefarius/ViGEmBus/releases)", e))?;
        let mut target = vigem_client::Xbox360Wired::new(client, vigem_client::TargetId::XBOX360_WIRED);
        target.plugin().map_err(|e| err("plugging in", e))?;
        target.wait_ready().map_err(|e| err("waiting for the pad", e))?;
        Ok(Xpad { target, buttons: [false; 11], axes: [0; 8] })
    }

    /// Send the whole pad state; only changes go out.
    /// Buttons: A B X Y LB RB Back Start Guide LS RS. Axes: sticks -32768..32767 (up = negative),
    /// triggers 0..255, D-pad x and y (-1, 0, 1; down = positive).
    pub fn send(&mut self, buttons: [bool; 11], axes: [i32; 8]) {
        if buttons == self.buttons && axes == self.axes {
            return;
        }
        use vigem_client::XButtons as B;
        const BITS: [u16; 11] = [B::A, B::B, B::X, B::Y, B::LB, B::RB, B::BACK, B::START, B::GUIDE, B::LTHUMB, B::RTHUMB];
        let mut raw = 0;
        for i in 0..11 {
            if buttons[i] {
                raw |= BITS[i];
            }
        }
        for (v, neg, pos) in [(axes[6], B::LEFT, B::RIGHT), (axes[7], B::UP, B::DOWN)] {
            raw |= if v < 0 { neg } else if v > 0 { pos } else { 0 };
        }
        let stick = |v: i32| v.clamp(-32767, 32767) as i16;
        let pad = vigem_client::XGamepad {
            buttons: vigem_client::XButtons { raw },
            left_trigger: axes[4].clamp(0, 255) as u8,
            right_trigger: axes[5].clamp(0, 255) as u8,
            thumb_lx: stick(axes[0]),
            // XInput has up = positive.
            thumb_ly: stick(-axes[1]),
            thumb_rx: stick(axes[2]),
            thumb_ry: stick(-axes[3]),
        };
        if self.target.update(&pad).is_ok() {
            self.buttons = buttons;
            self.axes = axes;
        }
    }
}

pub struct Out {
    /// Sub-unit remainders so slow movement isn't lost.
    rx: f32,
    ry: f32,
    wx: f32,
    wy: f32,
    pending: Vec<INPUT>,
}

fn mouse(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: i32) -> INPUT {
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: data as _, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
}

fn send(inputs: &[INPUT]) {
    if !inputs.is_empty() {
        unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
    }
}

impl Out {
    pub fn new() -> std::io::Result<Out> {
        Ok(Out { rx: 0.0, ry: 0.0, wx: 0.0, wy: 0.0, pending: vec![] })
    }

    pub fn key(&mut self, k: Key, down: bool) {
        if keys::is_mouse(k) {
            const XBUTTON1: i32 = 1;
            const XBUTTON2: i32 = 2;
            let (press, release, data) = match k {
                keys::BTN_LEFT => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
                keys::BTN_RIGHT => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
                keys::BTN_MIDDLE => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
                keys::BTN_SIDE => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON1),
                keys::BTN_EXTRA => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON2),
                _ => return,
            };
            self.pending.push(mouse(if down { press } else { release }, 0, 0, data));
            return;
        }
        let up = if down { 0 } else { KEYEVENTF_KEYUP };
        let ki = match keys::win_key(k) {
            Some(WinKey::Scan(code, ext)) => KEYBDINPUT { wVk: 0, wScan: code, dwFlags: KEYEVENTF_SCANCODE | up | if ext { KEYEVENTF_EXTENDEDKEY } else { 0 }, time: 0, dwExtraInfo: 0 },
            Some(WinKey::Vk(vk)) => KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: up, time: 0, dwExtraInfo: 0 },
            None => return,
        };
        send(&[INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }]);
    }

    /// Pointer motion in pixels (fractions carried over).
    pub fn motion(&mut self, dx: f32, dy: f32) {
        self.rx += dx;
        self.ry += dy;
        let (ix, iy) = (self.rx.trunc(), self.ry.trunc());
        self.rx -= ix;
        self.ry -= iy;
        if ix != 0.0 || iy != 0.0 {
            self.pending.push(mouse(MOUSEEVENTF_MOVE, ix as i32, iy as i32, 0));
        }
    }

    /// Scroll in notches (positive y = up, positive x = right). Windows takes fractions of a
    /// notch (120 units each), which is what makes it smooth.
    pub fn scroll(&mut self, nx: f32, ny: f32) {
        self.wx += nx * 120.0;
        self.wy += ny * 120.0;
        let (ix, iy) = (self.wx.trunc() as i32, self.wy.trunc() as i32);
        self.wx -= ix as f32;
        self.wy -= iy as f32;
        if iy != 0 {
            self.pending.push(mouse(MOUSEEVENTF_WHEEL, 0, 0, iy));
        }
        if ix != 0 {
            self.pending.push(mouse(MOUSEEVENTF_HWHEEL, 0, 0, ix));
        }
    }

    /// Send everything queued this frame in one call.
    pub fn flush(&mut self) {
        send(&self.pending);
        self.pending.clear();
    }
}
