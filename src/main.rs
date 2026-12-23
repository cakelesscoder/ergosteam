//! ergosteam: Steam Controller as a desktop mouse/keyboard on Wayland.
//!
//! Reads the controller with SDL3 (HIDAPI, works with or without Steam) and writes to a virtual
//! uinput mouse + keyboard, so the cursor, clicks, scrolling and keys reach niri and every app.
//! Idle cost: the loop sleeps in SDL_WaitEventTimeout and only ticks fast while a stick is held.

mod config;
mod focus;
mod out;

use config::{Action, Config, BUTTONS, LT, RT};
use sdl3_sys::everything::*;
use std::collections::HashMap;
use std::ffi::CStr;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

struct Client {
    stream: UnixStream,
    reader: BufReader<UnixStream>,
}

#[derive(Default, Clone, Copy)]
struct Finger {
    down: bool,
    /// Raw position (for the UI).
    x: f32,
    y: f32,
    /// One-euro filtered position and its filtered velocity (pad widths/s).
    fx: f32,
    fy: f32,
    dx: f32,
    dy: f32,
    t: u64,
    /// Cursor velocity in px/s, for inertia.
    vx: f32,
    vy: f32,
    coast: bool,
    /// Distance since the last haptic tick (px, or notches when scrolling).
    travel: f32,
    last_pulse: Option<Instant>,
    /// Ignore motion until then (a press or release wobbles the finger).
    freeze: Option<Instant>,
    /// Tap detection: when and where the finger landed, how far it went, and whether it pushed.
    landed: Option<Instant>,
    sx: f32,
    sy: f32,
    wander: f32,
    pushed: bool,
    /// Resting: motion is ignored until the filtered position leaves `jitter` around (ax, ay).
    still: bool,
    ax: f32,
    ay: f32,
    /// When the finger slowed down (ns timestamp, 0 = moving); it settles after a short while.
    slow_t: u64,
}

/// Trackpad calibration length (the first 0.7 s is settling time).
const CALIB_SECS: f32 = 4.0;
const HAPTIC_TICK: u8 = 1;
const HAPTIC_CLICK: u8 = 2;

fn alpha(dt: f32, cutoff: f32) -> f32 {
    1.0 / (1.0 + 1.0 / (std::f32::consts::TAU * cutoff * dt))
}

struct App {
    cfg: Config,
    actions: HashMap<String, Action>,
    error: Option<String>,
    cfg_mtime: Option<SystemTime>,
    out: out::Out,
    pad: *mut SDL_Gamepad,
    pad_id: SDL_JoystickID,
    /// The controller's hidraw node: haptic effects (tick/click) go straight to the pad actuators.
    hid: Option<std::fs::File>,
    name: String,
    /// Buttons currently down (by name) and the action each fired, so release matches press.
    held: HashMap<String, Action>,
    down: Vec<String>,
    fingers: [Finger; 2],
    manual_pause: bool,
    game_pause: bool,
    /// Paused because a Steam window (client or Big Picture) has focus.
    steam_pause: bool,
    arrows: [bool; 4],
    /// Xbox mode: the controller drives a virtual Xbox 360 pad instead of the mouse/keyboard.
    xpad: Option<out::Xpad>,
    /// Xbox mode was switched on automatically for a Wine game (so it switches back after).
    auto_xbox: bool,
    wine_game: bool,
    /// Trackpad calibration in progress: filtered resting positions per pad.
    calib: Option<(Instant, [Vec<(f32, f32)>; 2])>,
    /// Last calibration result: suggested deadzone per pad (None = no finger seen, -1 = it moved).
    calib_result: Option<[Option<f32>; 2]>,
    /// When every screen went off (None = a screen is on), and whether the pad was put to sleep since.
    screens_off: Option<Instant>,
    slept: bool,
}

fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

impl App {
    fn paused(&self) -> bool {
        self.manual_pause || self.game_pause || self.steam_pause
    }

    /// After CALIB_SECS: per pad, the radius the resting finger stayed within (98th percentile
    /// of distance from its mean), with a margin, becomes the suggested deadzone.
    fn finish_calibration(&mut self) {
        let Some((start, pts)) = &self.calib else { return };
        if start.elapsed().as_secs_f32() < CALIB_SECS {
            return;
        }
        let r = pts.clone().map(|p| {
            if p.len() < 20 {
                return None;
            }
            let n = p.len() as f32;
            let (mx, my) = p.iter().fold((0.0, 0.0), |a, q| (a.0 + q.0 / n, a.1 + q.1 / n));
            let mut d: Vec<f32> = p.iter().map(|q| ((q.0 - mx).powi(2) + (q.1 - my).powi(2)).sqrt()).collect();
            d.sort_by(f32::total_cmp);
            let r98 = d[((d.len() as f32 * 0.98) as usize).min(d.len() - 1)];
            // A resting thumb wobbles well under 1.5% of the pad; more means it moved (-1).
            Some(if r98 > 0.015 { -1.0 } else { (r98 * 1.5 + 0.0005).clamp(0.001, 0.025) })
        });
        eprintln!("ergosteam: calibration: left {:?}, right {:?}", r[0], r[1]);
        self.calib = None;
        self.calib_result = Some(r);
    }

    /// Mouse/keyboard mapping is off while paused or in Xbox mode.
    fn mapping_off(&self) -> bool {
        self.paused() || self.xpad.is_some()
    }

    fn set_xbox(&mut self, on: bool) {
        if on == self.xpad.is_some() {
            return;
        }
        self.release_all();
        if on {
            match out::Xpad::new() {
                Ok(x) => {
                    self.xpad = Some(x);
                    self.error = None;
                }
                Err(e) => self.error = Some(format!("can't create the virtual Xbox pad: {e}")),
            }
        } else {
            // Dropping the device unplugs the virtual pad.
            self.xpad = None;
        }
        eprintln!("ergosteam: {} mode", if self.xpad.is_some() { "xbox" } else { "desktop" });
    }

    /// Xbox mode: mirror the controller onto the virtual pad (neutral while paused).
    fn feed_xpad(&mut self) {
        let neutral = self.paused() || self.pad.is_null();
        let Some(x) = self.xpad.as_mut() else { return };
        if neutral {
            x.send([false; 11], [0, 0, 0, 0, 0, 0, 0, 0]);
            return;
        }
        let pad = self.pad;
        let b = |b: SDL_GamepadButton| unsafe { SDL_GetGamepadButton(pad, b) };
        let a = |a: SDL_GamepadAxis| unsafe { SDL_GetGamepadAxis(pad, a) } as i32;
        let buttons = [
            b(SDL_GAMEPAD_BUTTON_SOUTH), b(SDL_GAMEPAD_BUTTON_EAST), b(SDL_GAMEPAD_BUTTON_WEST), b(SDL_GAMEPAD_BUTTON_NORTH),
            b(SDL_GAMEPAD_BUTTON_LEFT_SHOULDER), b(SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER),
            b(SDL_GAMEPAD_BUTTON_BACK), b(SDL_GAMEPAD_BUTTON_START), b(SDL_GAMEPAD_BUTTON_GUIDE),
            b(SDL_GAMEPAD_BUTTON_LEFT_STICK), b(SDL_GAMEPAD_BUTTON_RIGHT_STICK),
        ];
        let hat = |neg, pos| b(pos) as i32 - b(neg) as i32;
        let axes = [
            a(SDL_GAMEPAD_AXIS_LEFTX), a(SDL_GAMEPAD_AXIS_LEFTY), a(SDL_GAMEPAD_AXIS_RIGHTX), a(SDL_GAMEPAD_AXIS_RIGHTY),
            // SDL triggers are 0..32767; xpad's are 0..255.
            a(SDL_GAMEPAD_AXIS_LEFT_TRIGGER) * 255 / 32767, a(SDL_GAMEPAD_AXIS_RIGHT_TRIGGER) * 255 / 32767,
            hat(SDL_GAMEPAD_BUTTON_DPAD_LEFT, SDL_GAMEPAD_BUTTON_DPAD_RIGHT), hat(SDL_GAMEPAD_BUTTON_DPAD_UP, SDL_GAMEPAD_BUTTON_DPAD_DOWN),
        ];
        x.send(buttons, axes);
    }

    fn reload(&mut self) {
        let (cfg, mut err) = config::load();
        let mut actions = HashMap::new();
        for (k, v) in &cfg.buttons {
            match Action::parse(v) {
                Ok(a) => {
                    actions.insert(k.clone(), a);
                }
                Err(e) => err = Some(format!("{k}: {e}")),
            }
        }
        if let Some(e) = &err {
            eprintln!("ergosteam: {e}");
        }
        self.release_all();
        self.cfg = cfg;
        self.actions = actions;
        self.error = err;
        self.cfg_mtime = std::fs::metadata(config::path()).and_then(|m| m.modified()).ok();
    }

    fn release_all(&mut self) {
        for (_, a) in std::mem::take(&mut self.held) {
            self.fire(&a, false);
        }
        self.set_arrows([false; 4]);
        self.out.flush();
        if self.xpad.is_some() {
            self.feed_xpad();
        }
    }

    /// Hand over to Steam Input, or take back. Any roll in progress ends here rather than
    /// carrying on after the pause.
    fn yield_to_steam(&mut self, game: bool, focused: bool) {
        if (game, focused) == (self.game_pause, self.steam_pause) {
            return;
        }
        self.game_pause = game;
        self.steam_pause = focused;
        if game || focused {
            self.release_all();
            self.fingers.iter_mut().for_each(|f| f.coast = false);
        }
        eprintln!("ergosteam: {}", if game { "paused (Steam game)" } else if focused { "paused (Steam focused)" } else { "resumed" });
    }

    fn set_paused(&mut self, manual: bool) {
        self.manual_pause = manual;
        if self.paused() {
            self.release_all();
        }
    }

    fn fire(&mut self, a: &Action, down: bool) {
        match a {
            Action::None => {}
            Action::Click(k) => self.out.key(*k, down),
            Action::Keys(ks) => {
                if down {
                    ks.iter().for_each(|k| self.out.key(*k, true));
                } else {
                    ks.iter().rev().for_each(|k| self.out.key(*k, false));
                }
            }
            Action::Cmd(c) if down => {
                let _ = std::process::Command::new("sh").arg("-c").arg(c).spawn();
            }
            Action::Scroll(x, y) if down => self.out.scroll(*x as f32, *y as f32),
            Action::Toggle if down => {
                let m = !self.manual_pause;
                self.set_paused(m);
            }
            _ => {}
        }
    }

    fn button(&mut self, name: &str, down: bool) {
        // Pressing a trackpad: a firm clonk on the way down, a lighter one on release, and the
        // cursor held still for a moment so the press doesn't nudge it.
        if let Some(pad) = ["lpad", "rpad"].iter().position(|p| *p == name) {
            let h = self.cfg.general.click_haptics;
            self.effect(pad, HAPTIC_CLICK, if down { h } else { h * 0.4 });
            let f = &mut self.fingers[pad];
            if down {
                f.pushed = true;
            }
            f.freeze = Some(Instant::now() + Duration::from_millis(if down { 90 } else { 60 }));
            f.vx = 0.0;
            f.vy = 0.0;
        }
        if down {
            if !self.down.iter().any(|b| b == name) {
                self.down.push(name.to_string());
            }
            // Mode chord (desktop <-> Xbox): completes on this press, which then does nothing else.
            let chord = &self.cfg.general.xbox;
            if !chord.is_empty() && chord.iter().any(|c| c == name) && chord.iter().all(|c| self.down.contains(c)) {
                let on = self.xpad.is_none();
                self.set_xbox(on);
                self.auto_xbox = false;
                return;
            }
            // Toggle chord: completes on this press, which then does nothing else.
            let chord = &self.cfg.general.toggle;
            if !chord.is_empty() && chord.iter().any(|c| c == name) && chord.iter().all(|c| self.down.contains(c)) {
                let m = !self.manual_pause;
                self.release_all();
                self.set_paused(m);
                return;
            }
            if self.mapping_off() {
                return;
            }
            if !self.actions.contains_key(name) {
                eprintln!("ergosteam: {name} pressed (unmapped)");
            }
            if let Some(a) = self.actions.get(name).cloned() {
                self.fire(&a, true);
                self.held.insert(name.to_string(), a);
            }
        } else {
            self.down.retain(|b| b != name);
            if let Some(a) = self.held.remove(name) {
                self.fire(&a, false);
            }
        }
    }

    fn pad_cfg(&self, pad: usize) -> config::Pad {
        if pad == 0 { self.cfg.pads.left.clone() } else { self.cfg.pads.right.clone() }
    }

    /// A haptic tick on one pad (the controller's own TICK effect).
    fn pulse(&mut self, pad: usize, strength: f32) {
        let f = &mut self.fingers[pad];
        if f.last_pulse.is_some_and(|t| t.elapsed() < Duration::from_millis(14)) {
            return;
        }
        f.last_pulse = Some(Instant::now());
        self.effect(pad, HAPTIC_TICK, strength);
    }

    /// Send a pad haptic effect: report 0x82 [side 0=L 1=R, effect, gain dB].
    /// Strength 0-1 maps to gain (1 = 0 dB, 0.5 = -6 dB); falls back to rumble without hidraw.
    fn effect(&mut self, pad: usize, kind: u8, strength: f32) {
        if strength <= 0.0 || self.pad.is_null() {
            return;
        }
        let db = (20.0 * strength.min(2.0).log10()).clamp(-40.0, 6.0) as i8;
        if let Some(h) = &mut self.hid {
            if h.write(&[0x82, pad as u8, kind, db as u8]).is_ok() {
                return;
            }
        }
        let v = (strength.min(1.0) * 65535.0) as u16;
        let ms = if kind == HAPTIC_CLICK { 25 } else { 10 };
        unsafe { SDL_RumbleGamepad(self.pad, if pad == 0 { v } else { 0 }, if pad == 1 { v } else { 0 }, ms) };
    }

    fn haptic_travel(&mut self, pad: usize, amount: f32, step: f32, strength: f32) {
        let f = &mut self.fingers[pad];
        f.travel += amount;
        if f.travel >= step {
            f.travel %= step;
            self.pulse(pad, strength);
        }
    }

    /// Tap-to-click: the pad's press action, down and up, with a light click.
    fn tap(&mut self, pad: usize) {
        let name = if pad == 0 { "lpad" } else { "rpad" };
        let Some(a) = self.actions.get(name).cloned() else { return };
        self.effect(pad, HAPTIC_CLICK, self.cfg.general.click_haptics * 0.5);
        self.fire(&a, true);
        self.out.flush();
        self.fire(&a, false);
    }

    fn touch(&mut self, pad: usize, down: bool, x: f32, y: f32, t: u64) {
        let p = self.pad_cfg(pad);
        let paused = self.mapping_off();
        let f = &mut self.fingers[pad];
        if !down {
            let tap = p.tap
                && !f.pushed
                && f.wander < 0.04
                && f.landed.is_some_and(|t| t.elapsed() < Duration::from_millis(200));
            f.down = false;
            // Flicked off the pad: keep rolling.
            // Mouse velocity is px/s; scroll velocity is notches/s.
            let min = if p.mode == "scroll" { 3.0 } else { 250.0 };
            f.coast = !tap && p.mode != "none" && p.inertia && (f.vx * f.vx + f.vy * f.vy).sqrt() > min;
            if tap && !paused {
                self.tap(pad);
            }
            return;
        }
        if !f.down {
            // First contact: no jump, and a touch stops any roll.
            *f = Finger { down: true, x, y, fx: x, fy: y, t, last_pulse: f.last_pulse, freeze: f.freeze, landed: Some(Instant::now()), sx: x, sy: y, still: true, ax: x, ay: y, ..Default::default() };
            return;
        }
        let dt = ((t.saturating_sub(f.t)) as f32 / 1e9).clamp(0.0005, 0.05);
        f.t = t;
        f.x = x;
        f.y = y;
        f.wander = f.wander.max(((x - f.sx).powi(2) + (y - f.sy).powi(2)).sqrt());
        // One-euro filter: heavy smoothing when slow (kills jitter), little lag when fast.
        let ad = alpha(dt, 1.0);
        f.dx += ad * ((x - f.fx) / dt - f.dx);
        f.dy += ad * ((y - f.fy) / dt - f.dy);
        let speed = (f.dx * f.dx + f.dy * f.dy).sqrt();
        let s = p.smoothing.clamp(0.0, 1.0);
        let a = if s <= 0.0 { 1.0 } else { alpha(dt, (30.0 * (1.0 - s) + 1.5 * s) + 6.0 * speed) };
        let (mut mx, mut my) = (a * (x - f.fx), a * (y - f.fy));
        f.fx += mx;
        f.fy += my;
        // Calibrating: record where the resting finger wanders (after it has settled), move nothing.
        if let Some((start, pts)) = self.calib.as_mut() {
            if start.elapsed() > Duration::from_millis(700) {
                pts[pad].push((f.fx, f.fy));
            }
            return;
        }
        // Resting deadzone: a still finger's wobble stays inside `jitter` of where it settled.
        // Leaving it moves only by the distance past the edge, so there's no jump.
        if f.still {
            let (ex, ey) = (f.fx - f.ax, f.fy - f.ay);
            let d = (ex * ex + ey * ey).sqrt();
            if d <= p.jitter {
                mx = 0.0;
                my = 0.0;
            } else {
                f.still = false;
                f.slow_t = 0;
                let k = (d - p.jitter) / d;
                (mx, my) = (ex * k, ey * k);
            }
        } else if speed < 0.05 {
            // Slow for 150 ms: settle here (slow deliberate moves keep going).
            if f.slow_t == 0 {
                f.slow_t = t;
            } else if t.saturating_sub(f.slow_t) > 150_000_000 {
                f.still = true;
                (f.ax, f.ay) = (f.fx, f.fy);
            }
        } else {
            f.slow_t = 0;
        }
        if paused || f.freeze.is_some_and(|t| Instant::now() < t) {
            f.vx = 0.0;
            f.vy = 0.0;
            return;
        }
        match p.mode.as_str() {
            "mouse" => {
                // ~1400 px across the pad at sensitivity 1; faster swipes go further.
                let gain = 1400.0 * p.sensitivity * (1.0 + p.accel * speed.min(3.0));
                let (px, py) = (mx * gain, my * gain);
                let k = alpha(dt, 8.0);
                f.vx += k * (px / dt - f.vx);
                f.vy += k * (py / dt - f.vy);
                self.out.motion(px, py);
                self.haptic_travel(pad, (px * px + py * py).sqrt(), p.haptic_step.max(5.0), p.haptics);
            }
            "scroll" => {
                // ~12 notches per full swipe.
                let k = 12.0 * p.sensitivity * if p.natural { 1.0 } else { -1.0 };
                let (nx, ny) = (-mx * k, my * k);
                let a = alpha(dt, 8.0);
                f.vx += a * (nx / dt - f.vx);
                f.vy += a * (ny / dt - f.vy);
                self.out.scroll(nx, ny);
                self.haptic_travel(pad, (mx * mx + my * my).sqrt() * k.abs(), 1.0, p.haptics);
            }
            _ => {}
        }
    }

    fn axis(&self, a: SDL_GamepadAxis) -> f32 {
        unsafe { SDL_GetGamepadAxis(self.pad, a) as f32 / 32767.0 }
    }

    fn set_arrows(&mut self, want: [bool; 4]) {
        use evdev::KeyCode as K;
        let keys = [K::KEY_UP, K::KEY_DOWN, K::KEY_LEFT, K::KEY_RIGHT];
        for i in 0..4 {
            if want[i] != self.arrows[i] {
                self.out.key(keys[i], want[i]);
            }
        }
        self.arrows = want;
    }

    /// Sticks and triggers. Returns true while something needs continuous ticking.
    fn tick(&mut self, dt: f32) -> bool {
        if self.pad.is_null() {
            return false;
        }
        // Triggers as buttons (edge-detected).
        let th = self.cfg.general.trigger_threshold;
        for (name, ax) in [(LT, SDL_GAMEPAD_AXIS_LEFT_TRIGGER), (RT, SDL_GAMEPAD_AXIS_RIGHT_TRIGGER)] {
            let pressed = self.axis(ax) > th;
            if pressed != self.down.iter().any(|b| b == name) {
                self.button(name, pressed);
            }
        }
        if self.xpad.is_some() {
            self.feed_xpad();
            return false;
        }
        if self.paused() {
            return false;
        }
        let mut active = false;
        // Edge motion: while dragging, a finger parked at the pad's edge keeps the cursor going
        // that way (faster the closer to the rim), so windows can be dragged across screens.
        if self.held.values().any(|a| matches!(a, Action::Click(_))) {
            for pad in 0..2 {
                let p = self.pad_cfg(pad);
                let f = self.fingers[pad];
                if !f.down || p.mode != "mouse" || p.edge_motion <= 0.0 {
                    continue;
                }
                let (dx, dy) = (f.x - 0.5, f.y - 0.5);
                const ZONE: f32 = 0.42;
                let edge = dx.abs().max(dy.abs());
                if edge <= ZONE {
                    continue;
                }
                let depth = ((edge - ZONE) / (0.5 - ZONE)).min(1.0);
                let len = (dx * dx + dy * dy).sqrt().max(1e-3);
                let v = 1500.0 * p.edge_motion * (0.4 + 0.6 * depth) * dt;
                let (mx, my) = (dx / len * v, dy / len * v);
                self.out.motion(mx, my);
                self.haptic_travel(pad, v, p.haptic_step.max(5.0), p.haptics * 0.5);
                active = true;
            }
        }
        // Trackball roll after a flick.
        for pad in 0..2 {
            if !self.fingers[pad].coast {
                continue;
            }
            let p = self.pad_cfg(pad);
            let f = &mut self.fingers[pad];
            let (px, py) = (f.vx * dt, f.vy * dt);
            let decay = (-p.friction.max(0.1) * dt).exp();
            f.vx *= decay;
            f.vy *= decay;
            let scroll = p.mode == "scroll";
            if (f.vx * f.vx + f.vy * f.vy).sqrt() < if scroll { 0.6 } else { 40.0 } {
                f.coast = false;
            }
            if scroll {
                self.out.scroll(px, py);
                self.haptic_travel(pad, (px * px + py * py).sqrt(), 1.0, p.haptics * 0.7);
            } else {
                self.out.motion(px, py);
                self.haptic_travel(pad, (px * px + py * py).sqrt(), p.haptic_step.max(5.0), p.haptics * 0.7);
            }
            active = true;
        }
        let mut arrows = [false; 4];
        for (stick, x, y) in [
            (self.cfg.sticks.left.clone(), SDL_GAMEPAD_AXIS_LEFTX, SDL_GAMEPAD_AXIS_LEFTY),
            (self.cfg.sticks.right.clone(), SDL_GAMEPAD_AXIS_RIGHTX, SDL_GAMEPAD_AXIS_RIGHTY),
        ] {
            let (sx, sy) = (self.axis(x), self.axis(y));
            let mag = (sx * sx + sy * sy).sqrt();
            if mag < stick.deadzone || stick.mode == "none" {
                continue;
            }
            // Rescale past the deadzone, squared for fine control near centre.
            let m = ((mag - stick.deadzone) / (1.0 - stick.deadzone)).min(1.0);
            // Gentle curve: fine near centre, but quick to get going.
            let c = m.powf(1.5);
            let (ux, uy) = (sx / mag * c, sy / mag * c);
            match stick.mode.as_str() {
                "scroll" => {
                    self.out.scroll(ux * 30.0 * stick.speed * dt, -uy * 30.0 * stick.speed * dt);
                    active = true;
                }
                "mouse" => {
                    self.out.motion(ux * 1600.0 * stick.speed * dt, uy * 1600.0 * stick.speed * dt);
                    active = true;
                }
                "arrows" => {
                    arrows = [arrows[0] || sy < -0.5, arrows[1] || sy > 0.5, arrows[2] || sx < -0.5, arrows[3] || sx > 0.5];
                }
                _ => {}
            }
        }
        self.set_arrows(arrows);
        active
    }

    fn open(&mut self, id: SDL_JoystickID) {
        if !self.pad.is_null() {
            return;
        }
        // Never our own virtual Xbox pad.
        unsafe {
            if SDL_GetGamepadVendorForID(id) == 0x045e && SDL_GetGamepadProductVersionForID(id) == out::XPAD_VERSION {
                return;
            }
        }
        let g = unsafe { SDL_OpenGamepad(id) };
        if g.is_null() {
            return;
        }
        self.pad = g;
        self.pad_id = id;
        self.hid = unsafe {
            let p = SDL_GetGamepadPath(g);
            if p.is_null() { None } else {
                let path = CStr::from_ptr(p).to_string_lossy().into_owned();
                std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(&path).ok()
            }
        };
        self.name = unsafe {
            let n = SDL_GetGamepadName(g);
            if n.is_null() { "Gamepad".into() } else { CStr::from_ptr(n).to_string_lossy().into_owned() }
        };
        eprintln!("ergosteam: connected {}", self.name);
    }

    fn close(&mut self, id: SDL_JoystickID) {
        if self.pad.is_null() || self.pad_id != id {
            return;
        }
        self.release_all();
        self.down.clear();
        self.fingers = Default::default();
        self.hid = None;
        unsafe { SDL_CloseGamepad(self.pad) };
        self.pad = std::ptr::null_mut();
        eprintln!("ergosteam: disconnected");
        // Another controller may be plugged in.
        unsafe {
            let mut n = 0;
            let ids = SDL_GetGamepads(&mut n);
            if !ids.is_null() {
                for i in 0..n as usize {
                    if *ids.add(i) != id {
                        self.open(*ids.add(i));
                        break;
                    }
                }
                SDL_free(ids as *mut _);
            }
        }
    }

    /// Switch the controller off (feature report 0x9F "off!", as Steam does).
    fn power_off(&mut self) -> bool {
        if self.pad.is_null() {
            return false;
        }
        self.release_all();
        let mut r = [0u8; 64];
        r[..7].copy_from_slice(&[0x01, 0x9f, 0x04, b'o', b'f', b'f', b'!']);
        let ok = unsafe { SDL_SendGamepadEffect(self.pad, r.as_ptr() as *const _, r.len() as i32) };
        eprintln!("ergosteam: power off {}", if ok { "sent" } else { "failed" });
        ok
    }

    fn status(&self) -> String {
        let battery = if self.pad.is_null() {
            -1
        } else {
            let mut pct = -1;
            unsafe { SDL_GetGamepadPowerInfo(self.pad, &mut pct) };
            pct
        };
        let ax = |a| if self.pad.is_null() { 0.0 } else { self.axis(a) };
        serde_json::json!({
            "connected": !self.pad.is_null(),
            "name": self.name,
            "battery": battery,
            "paused": self.paused(),
            "mode": if self.xpad.is_some() { "xbox" } else { "desktop" },
            "pause_reason": if self.manual_pause { Some("manual") } else if self.game_pause { Some("game") } else if self.steam_pause { Some("steam") } else { None },
            "error": self.error,
            "config": config::path(),
            "down": self.down,
            "axes": {
                "lx": ax(SDL_GAMEPAD_AXIS_LEFTX), "ly": ax(SDL_GAMEPAD_AXIS_LEFTY),
                "rx": ax(SDL_GAMEPAD_AXIS_RIGHTX), "ry": ax(SDL_GAMEPAD_AXIS_RIGHTY),
                "lt": ax(SDL_GAMEPAD_AXIS_LEFT_TRIGGER), "rt": ax(SDL_GAMEPAD_AXIS_RIGHT_TRIGGER),
            },
            "calib": match (&self.calib, &self.calib_result) {
                (Some((start, _)), _) => serde_json::json!({"running": true, "progress": (start.elapsed().as_secs_f32() / CALIB_SECS).min(1.0)}),
                (None, Some(r)) => serde_json::json!({"running": false, "left": r[0], "right": r[1]}),
                _ => serde_json::Value::Null,
            },
            "pads": self.fingers.iter().map(|f| serde_json::json!({"down": f.down, "x": f.x, "y": f.y})).collect::<Vec<_>>(),
        })
        .to_string()
    }
}

/// (Steam game running, a listed Wine program running).
/// Steam game: Steam's launch wrapper ("reaper ... SteamLaunch") exists.
/// Wine program: argv[0] is a Windows path (`Z:\...\darner.exe`) whose file name is in `apps`.
/// Only listed programs count: plenty of Wine apps aren't games.
fn games_running(apps: &[String]) -> (bool, bool) {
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
fn screens_off() -> bool {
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

/// Valve (28DE) hidraw nodes this process doesn't have open, identified by sysfs path
/// (which changes every time the receiver re-enumerates, unlike the hidrawN name).
fn unheld_valve_hidraw() -> Vec<String> {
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

/// `ergosteam mode [xbox|desktop|toggle]`: ask the running service, print
/// "<connected|none>\t<xbox|desktop>".
fn cli_mode(arg: Option<&str>) -> ! {
    let cmd = match arg {
        None | Some("status") => None,
        Some("xbox") => Some("xbox"),
        Some("desktop") => Some("desktop"),
        Some("toggle") => Some("mode"),
        Some(_) => {
            eprintln!("usage: ergosteam mode [status|xbox|desktop|toggle]");
            std::process::exit(2);
        }
    };
    let Ok(mut s) = UnixStream::connect(runtime_dir().join("ergosteam.sock")) else {
        eprintln!("ergosteam: service not running");
        std::process::exit(1);
    };
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    if let Some(c) = cmd {
        let _ = writeln!(s, "{c}");
    }
    // The service handles commands just before it sends status, so the 2nd line reflects it.
    let mut r = BufReader::new(s);
    let mut line = String::new();
    for _ in 0..if cmd.is_some() { 2 } else { 1 } {
        line.clear();
        if r.read_line(&mut line).unwrap_or(0) == 0 {
            eprintln!("ergosteam: no reply from service");
            std::process::exit(1);
        }
    }
    let v: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
    let conn = if v["connected"].as_bool() == Some(true) { "connected" } else { "none" };
    println!("{conn}\t{}", v["mode"].as_str().unwrap_or("desktop"));
    std::process::exit(0);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("off") {
        let Ok(mut s) = UnixStream::connect(runtime_dir().join("ergosteam.sock")) else {
            eprintln!("ergosteam: service not running");
            std::process::exit(1);
        };
        let _ = writeln!(s, "off");
        // Wait for the first status line so the command is read before we hang up.
        let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = BufReader::new(s).read_line(&mut String::new());
        std::process::exit(0);
    }
    if args.get(1).map(String::as_str) == Some("mode") {
        cli_mode(args.get(2).map(String::as_str));
    }
    // Child processes from cmd: actions are reaped automatically.
    unsafe { libc::signal(libc::SIGCHLD, libc::SIG_IGN) };
    unsafe {
        SDL_SetHint(SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, c"1".as_ptr());
        if !SDL_Init(SDL_INIT_GAMEPAD) {
            eprintln!("ergosteam: SDL_Init failed: {}", CStr::from_ptr(SDL_GetError()).to_string_lossy());
            std::process::exit(1);
        }
    }
    let out = match out::Out::new() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("ergosteam: can't create uinput devices ({e}); is /dev/uinput writable (input group)?");
            std::process::exit(1);
        }
    };
    let mut app = App {
        cfg: Config::default(),
        actions: HashMap::new(),
        error: None,
        cfg_mtime: None,
        out,
        pad: std::ptr::null_mut(),
        pad_id: SDL_JoystickID(0),
        hid: None,
        name: String::new(),
        held: HashMap::new(),
        down: vec![],
        fingers: Default::default(),
        manual_pause: false,
        game_pause: false,
        steam_pause: false,
        arrows: [false; 4],
        xpad: None,
        auto_xbox: false,
        wine_game: false,
        calib: None,
        calib_result: None,
        screens_off: None,
        slept: false,
    };
    app.reload();

    let sock = runtime_dir().join("ergosteam.sock");
    if UnixStream::connect(&sock).is_ok() {
        eprintln!("ergosteam: already running");
        std::process::exit(0);
    }
    let _ = std::fs::remove_file(&sock);
    let listener = UnixListener::bind(&sock).expect("bind socket");
    listener.set_nonblocking(true).unwrap();
    let mut clients: Vec<Client> = vec![];

    let steam_focused = focus::watch();

    let mut last = Instant::now();
    let mut last_house = Instant::now() - Duration::from_secs(10);
    let mut last_rescan = Instant::now();
    let mut rescanned_for: Vec<String> = vec![];
    let mut last_status = Instant::now();
    let mut active = false;
    let mut ev: SDL_Event = unsafe { std::mem::zeroed() };
    loop {
        let timeout = if active { 8 } else if !clients.is_empty() { 33 } else { 1000 };
        let mut got = unsafe { SDL_WaitEventTimeout(&mut ev, timeout) };
        while got {
            let t = unsafe { ev.r#type };
            unsafe {
                if t == SDL_EVENT_QUIT.0 {
                    app.release_all();
                    let _ = std::fs::remove_file(&sock);
                    return;
                } else if t == SDL_EVENT_GAMEPAD_ADDED.0 {
                    app.open(ev.gdevice.which);
                } else if t == SDL_EVENT_GAMEPAD_REMOVED.0 {
                    app.close(ev.gdevice.which);
                } else if (t == SDL_EVENT_GAMEPAD_BUTTON_DOWN.0 || t == SDL_EVENT_GAMEPAD_BUTTON_UP.0) && ev.gbutton.which == app.pad_id {
                    if let Some(name) = BUTTONS.get(ev.gbutton.button as usize) {
                        app.button(name, ev.gbutton.down);
                    }
                } else if (t == SDL_EVENT_GAMEPAD_TOUCHPAD_DOWN.0 || t == SDL_EVENT_GAMEPAD_TOUCHPAD_MOTION.0 || t == SDL_EVENT_GAMEPAD_TOUCHPAD_UP.0)
                    && ev.gtouchpad.which == app.pad_id
                    && ev.gtouchpad.finger == 0
                    && (0..2).contains(&ev.gtouchpad.touchpad)
                {
                    let tp = ev.gtouchpad;
                    if std::env::var_os("ERGOSTEAM_DEBUG").is_some() { eprintln!("pad {} p={:.3}", tp.touchpad, tp.pressure); }
                    app.touch(tp.touchpad as usize, t != SDL_EVENT_GAMEPAD_TOUCHPAD_UP.0, tp.x, tp.y, tp.timestamp);
                }
            }
            got = unsafe { SDL_PollEvent(&mut ev) };
        }
        // Before tick(), so a trigger pull right after the focus change isn't mapped.
        let focused = app.cfg.general.pause_in_steam && steam_focused.load(std::sync::atomic::Ordering::Relaxed);
        app.yield_to_steam(app.game_pause, focused);
        let now = Instant::now();
        app.finish_calibration();
        let dt = now.duration_since(last).as_secs_f32().min(0.02);
        last = now;
        active = app.tick(dt);
        app.out.flush();

        // Housekeeping: config changes and Steam games, every 2 s.
        if now.duration_since(last_house) > Duration::from_secs(2) {
            last_house = now;
            let m = std::fs::metadata(config::path()).and_then(|m| m.modified()).ok();
            if m != app.cfg_mtime {
                app.reload();
                eprintln!("ergosteam: config reloaded");
            }
            let (steam, wine) = games_running(&app.cfg.general.xbox_apps);
            // Listed Wine game outside Steam (Steam games get Steam Input): Xbox mode while it runs.
            let wine = wine && !steam;
            if wine != app.wine_game {
                app.wine_game = wine;
                if wine && app.xpad.is_none() {
                    app.set_xbox(true);
                    app.auto_xbox = true;
                    eprintln!("ergosteam: Wine game running");
                } else if !wine && app.auto_xbox {
                    app.set_xbox(false);
                    app.auto_xbox = false;
                }
            }
            // Sleep: once the screens have been off `sleep_minutes`, switch the controller off.
            if screens_off() {
                let since = *app.screens_off.get_or_insert(now);
                let mins = app.cfg.general.sleep_minutes;
                if mins > 0.0 && !app.slept && !app.pad.is_null() && now.duration_since(since).as_secs_f32() > mins * 60.0 {
                    app.slept = app.power_off();
                }
            } else {
                app.screens_off = None;
                app.slept = false;
            }
            let g = app.cfg.general.pause_in_games && steam;
            app.yield_to_steam(g, app.steam_pause);
            // SDL can miss a hidraw node when the receiver re-enumerates (it tries to open
            // it before udev grants access, and never retries). If we're disconnected and a
            // Valve hidraw node exists that we don't hold, re-init the gamepad subsystem.
            // Only once per distinct set, since some receiver interfaces are never opened.
            if app.pad.is_null() && now.duration_since(last_rescan) > Duration::from_secs(5) {
                let unheld = unheld_valve_hidraw();
                if !unheld.is_empty() && unheld != rescanned_for {
                    last_rescan = now;
                    rescanned_for = unheld;
                eprintln!("ergosteam: rescanning for controller");
                unsafe {
                    SDL_QuitSubSystem(SDL_INIT_GAMEPAD);
                    SDL_InitSubSystem(SDL_INIT_GAMEPAD);
                    }
                }
            }
        }

        // Status socket: UI clients get live state ~30x/s and can send commands.
        while let Ok((s, _)) = listener.accept() {
            let _ = s.set_nonblocking(true);
            if let Ok(r) = s.try_clone() {
                clients.push(Client { stream: s, reader: BufReader::new(r) });
            }
        }
        if !clients.is_empty() && now.duration_since(last_status) > Duration::from_millis(30) {
            last_status = now;
            let mut cmds = vec![];
            for c in &mut clients {
                let mut line = String::new();
                while c.reader.read_line(&mut line).map(|n| n > 0).unwrap_or(false) {
                    cmds.push(line.trim().to_string());
                    line.clear();
                }
            }
            for c in cmds {
                match c.as_str() {
                    "pause" => app.set_paused(true),
                    "resume" => app.set_paused(false),
                    "toggle" => app.set_paused(!app.manual_pause),
                    "reload" => app.reload(),
                    "off" => {
                        app.power_off();
                    }
                    "calibrate" => {
                        app.release_all();
                        app.calib = Some((Instant::now(), [vec![], vec![]]));
                        app.calib_result = None;
                    }
                    "calibrate-cancel" => {
                        app.calib = None;
                        app.calib_result = None;
                    }
                    "xbox" | "desktop" | "mode" => {
                        let on = match c.as_str() { "xbox" => true, "desktop" => false, _ => app.xpad.is_none() };
                        app.set_xbox(on);
                        app.auto_xbox = false;
                    }
                    _ => {}
                }
            }
            let line = app.status() + "\n";
            clients.retain_mut(|c| match c.stream.write(line.as_bytes()) {
                Ok(_) => true,
                Err(e) => e.kind() == std::io::ErrorKind::WouldBlock,
            });
        }
    }
}
