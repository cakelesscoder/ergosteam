//! Virtual mouse + keyboard (uinput): real input devices, so niri and every app see them.

use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, EventType, InputEvent, KeyCode, RelativeAxisCode as R};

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

fn is_mouse(k: KeyCode) -> bool {
    (0x110..0x118).contains(&k.code())
}

impl Out {
    pub fn new() -> std::io::Result<Out> {
        let mut mk = AttributeSet::<KeyCode>::new();
        for k in [KeyCode::BTN_LEFT, KeyCode::BTN_RIGHT, KeyCode::BTN_MIDDLE, KeyCode::BTN_SIDE, KeyCode::BTN_EXTRA] {
            mk.insert(k);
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

    pub fn key(&mut self, k: KeyCode, down: bool) {
        let ev = InputEvent::new(EventType::KEY.0, k.code(), down as i32);
        if is_mouse(k) { self.pending.push(ev) } else { let _ = self.kbd.emit(&[ev]); }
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
