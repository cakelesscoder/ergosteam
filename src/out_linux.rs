//! Virtual mouse + keyboard (uinput): real input devices, so niri and every app see them.
//! In Xbox mode, also a virtual Xbox 360 pad laid out like the kernel's xpad driver, so
//! browsers (Gamepad API), Wine/Proton and SDL games see a standard XInput controller.

use crate::keys::{self, Key};
use evdev::uinput::VirtualDevice;
use evdev::{AbsInfo, AbsoluteAxisCode as A, AttributeSet, BusType, EventType, InputEvent, InputId, KeyCode, RelativeAxisCode as R, UinputAbsSetup};

/// Product version of our virtual pad, so ergosteam never opens its own pad as a controller.
pub const XPAD_VERSION: u16 = 0xE570;

/// Is this gamepad our own virtual pad?
pub fn is_own_pad(vendor: u16, _product: u16, version: u16, _xbox_mode: bool) -> bool {
    vendor == 0x045e && version == XPAD_VERSION
}

/// Buttons, in xpad's codes.
pub const PAD_BUTTONS: [KeyCode; 11] = [
    KeyCode::BTN_SOUTH, KeyCode::BTN_EAST, KeyCode::BTN_NORTH, KeyCode::BTN_WEST, KeyCode::BTN_TL, KeyCode::BTN_TR,
    KeyCode::BTN_SELECT, KeyCode::BTN_START, KeyCode::BTN_MODE, KeyCode::BTN_THUMBL, KeyCode::BTN_THUMBR,
];
/// Axes: sticks -32768..32767 (up = negative), triggers 0..255, D-pad as a hat.
pub const PAD_AXES: [A; 8] = [A::ABS_X, A::ABS_Y, A::ABS_RX, A::ABS_RY, A::ABS_Z, A::ABS_RZ, A::ABS_HAT0X, A::ABS_HAT0Y];

/// A virtual Xbox 360 pad. Only sends what changed.
pub struct Xpad {
    dev: VirtualDevice,
    buttons: [bool; 11],
    axes: [i32; 8],
}

impl Xpad {
    pub fn new() -> std::io::Result<Xpad> {
        let mut keys = AttributeSet::<KeyCode>::new();
        PAD_BUTTONS.iter().for_each(|k| keys.insert(*k));
        let mut b = VirtualDevice::builder()?
            .name("ergosteam Xbox 360 pad")
            .input_id(InputId::new(BusType::BUS_USB, 0x045e, 0x028e, XPAD_VERSION))
            .with_keys(&keys)?;
        for a in PAD_AXES {
            let (min, max, fuzz, flat) = match a {
                A::ABS_Z | A::ABS_RZ => (0, 255, 0, 0),
                A::ABS_HAT0X | A::ABS_HAT0Y => (-1, 1, 0, 0),
                _ => (-32768, 32767, 16, 128),
            };
            b = b.with_absolute_axis(&UinputAbsSetup::new(a, AbsInfo::new(0, min, max, fuzz, flat, 0)))?;
        }
        Ok(Xpad { dev: b.build()?, buttons: [false; 11], axes: [0; 8] })
    }

    /// Send the whole pad state; only changes go out.
    pub fn send(&mut self, buttons: [bool; 11], axes: [i32; 8]) {
        let mut ev = vec![];
        for i in 0..11 {
            if buttons[i] != self.buttons[i] {
                ev.push(InputEvent::new(EventType::KEY.0, PAD_BUTTONS[i].code(), buttons[i] as i32));
            }
        }
        for i in 0..8 {
            if axes[i] != self.axes[i] {
                ev.push(InputEvent::new(EventType::ABSOLUTE.0, PAD_AXES[i].0, axes[i]));
            }
        }
        if !ev.is_empty() {
            let _ = self.dev.emit(&ev);
            self.buttons = buttons;
            self.axes = axes;
        }
    }
}

pub struct Out {
    mouse: VirtualDevice,
    kbd: VirtualDevice,
    /// Sub-unit remainders so slow movement isn't lost.
    rx: f32,
    ry: f32,
    wx: f32,
    wy: f32,
    wx_notch: i32,
    wy_notch: i32,
    pending: Vec<InputEvent>,
}

impl Out {
    pub fn new() -> std::io::Result<Out> {
        let mut mk = AttributeSet::<KeyCode>::new();
        for k in keys::MOUSE_BUTTONS {
            mk.insert(KeyCode::new(k));
        }
        let mut rel = AttributeSet::<R>::new();
        for r in [R::REL_X, R::REL_Y, R::REL_WHEEL, R::REL_HWHEEL, R::REL_WHEEL_HI_RES, R::REL_HWHEEL_HI_RES] {
            rel.insert(r);
        }
        let mouse = VirtualDevice::builder()?.name("ergosteam mouse").with_keys(&mk)?.with_relative_axes(&rel)?.build()?;
        let mut kk = AttributeSet::<KeyCode>::new();
        for c in 1..=248u16 {
            kk.insert(KeyCode::new(c));
        }
        let kbd = VirtualDevice::builder()?.name("ergosteam keyboard").with_keys(&kk)?.build()?;
        Ok(Out { mouse, kbd, rx: 0.0, ry: 0.0, wx: 0.0, wy: 0.0, wx_notch: 0, wy_notch: 0, pending: vec![] })
    }

    pub fn key(&mut self, k: Key, down: bool) {
        let ev = InputEvent::new(EventType::KEY.0, k, down as i32);
        if keys::is_mouse(k) { self.pending.push(ev) } else { let _ = self.kbd.emit(&[ev]); }
    }

    /// Pointer motion in pixels (fractions carried over).
    pub fn motion(&mut self, dx: f32, dy: f32) {
        self.rx += dx;
        self.ry += dy;
        let (ix, iy) = (self.rx.trunc(), self.ry.trunc());
        self.rx -= ix;
        self.ry -= iy;
        if ix != 0.0 { self.pending.push(InputEvent::new(EventType::RELATIVE.0, R::REL_X.0, ix as i32)); }
        if iy != 0.0 { self.pending.push(InputEvent::new(EventType::RELATIVE.0, R::REL_Y.0, iy as i32)); }
    }

    /// Scroll in notches (positive y = up, positive x = right); smooth via hi-res wheel units.
    pub fn scroll(&mut self, nx: f32, ny: f32) {
        self.wx += nx * 120.0;
        self.wy += ny * 120.0;
        let (ix, iy) = (self.wx.trunc() as i32, self.wy.trunc() as i32);
        self.wx -= ix as f32;
        self.wy -= iy as f32;
        if iy != 0 {
            self.pending.push(InputEvent::new(EventType::RELATIVE.0, R::REL_WHEEL_HI_RES.0, iy));
            self.wy_notch += iy;
            let n = self.wy_notch / 120;
            if n != 0 {
                self.wy_notch -= n * 120;
                self.pending.push(InputEvent::new(EventType::RELATIVE.0, R::REL_WHEEL.0, n));
            }
        }
        if ix != 0 {
            self.pending.push(InputEvent::new(EventType::RELATIVE.0, R::REL_HWHEEL_HI_RES.0, ix));
            self.wx_notch += ix;
            let n = self.wx_notch / 120;
            if n != 0 {
                self.wx_notch -= n * 120;
                self.pending.push(InputEvent::new(EventType::RELATIVE.0, R::REL_HWHEEL.0, n));
            }
        }
    }

    /// Send everything queued this frame as one report.
    pub fn flush(&mut self) {
        if !self.pending.is_empty() {
            let _ = self.mouse.emit(&self.pending);
            self.pending.clear();
        }
    }
}
