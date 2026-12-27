# ergosteam

Turn the 2026 Steam Controller into a desktop control station on Linux/Wayland and on Windows: a
smooth trackpad cursor with the controller's own haptics, glide scrolling, and every button
mappable to clicks, key combos or shell commands. On Linux it's built for niri, but it works on
any compositor because it outputs through ordinary virtual input devices. There's a
[Windows build](#windows) too.

Version **0.4.0**.

## Why

Steam's Desktop Layout doesn't work properly on niri. Steam injects its mouse and keyboard events
through XTest into Xwayland, so only X11 windows ever see them. Hover effects show up in Steam, but
the real cursor never moves and Wayland apps get nothing.

ergosteam reads the controller directly (SDL3 HIDAPI, with or without Steam running) and writes to
uinput devices (`ergosteam mouse` and `ergosteam keyboard`). Every app and the compositor itself
see them as real hardware.

## Features

**Trackpads**
- Cursor, scroll or off, set per pad.
- One-euro smoothing: steady during slow, fine movement and quick on fast swipes. Has an
  acceleration curve.
- Trackball roll after a flick on the cursor pad, and glide after a flick on the scroll pad. Each
  pad has its own slow-down setting.
- Edge push: while dragging (a mouse button held), a finger resting at the edge of the cursor pad
  keeps the cursor moving that way, so windows can be dragged across screens.
- Pressing a pad or tapping it gives a click (any action). The cursor is held still briefly around
  each press so the press doesn't nudge it.
- Native pad haptics: the controller's own CLICK effect on press and release, and TICK effects as
  the cursor travels or the view scrolls, played on the pad's own actuator. These are not rumble
  motors.

**Sticks:** scroll (vertical and horizontal, smooth hi-res wheel), cursor, arrow keys, or off.
Each has its own speed and deadzone.

**Buttons:** A/B/X/Y, bumpers, triggers (with a click point), D-pad, View/Menu/Steam/QAM, stick
clicks, the four back paddles, pad presses, and the thumb-on-stick and grip sensors. Each one can
be:

| Action | Example |
| --- | --- |
| Mouse click (held while the button is held) | `click:left`, `right`, `middle`, `back`, `forward` |
| Key combo (held while the button is held) | `key:ctrl+shift+t`, `key:super`, `key:alt+left` |
| Shell command | `cmd:niri msg action focus-workspace-up` |
| Scroll one notch | `scroll:up`, `down`, `left`, `right` |
| Turn ergosteam on or off | `toggle` |

**Light:** the LED above the Steam button can be any colour, at any brightness. Pick it in the
settings app, or set `led.color` (`"#rrggbb"`) and `led.brightness` (0-100, 0 = off). On Linux
`led.color = "pywal"` follows your pywal palette's accent (`"pywal:5"` picks another of the sixteen
colours), brightened for a light, and changes when you run `wal`. Leave the colour empty for the
controller's own, which shows how it's connected (white on the puck, blue on Bluetooth, green on
USB). While it charges, the controller pulses its own colour whatever you set. The controller
forgets the light when it powers off, so ergosteam sets it on every connection; Steam sets its own
brightness while it has the controller.

**Xbox mode:** the controller becomes a virtual Xbox 360 pad (`ergosteam Xbox 360 pad`,
045e:028e, laid out like the kernel's xpad driver). Browser games (Gamepad API), Wine/Proton and
SDL games see a standard XInput controller, and Steam doesn't need to be running. The mouse and
keyboard mapping is off until you switch back. Switch with Steam + View (configurable chord),
`ergosteam mode toggle`, the settings app, or the Noctalia bar widget in `noctalia/`. It also
switches on by itself while a listed Windows program runs under Wine/Proton outside Steam
(`general.xbox_apps`, default `["darner.exe"]`; only listed programs count, since plenty of Wine
apps aren't games) and back when it exits, unless you switched by hand in between. A
Steam game or a pause sends a neutral pad state. Rumble isn't passed through. The pad unplugs
when you go back to desktop mode.

**Behaviour**
- Pauses automatically while a Steam game runs, so Steam Input takes over, and resumes afterwards.
- Also pauses while a Steam window has focus, Big Picture included, and resumes when you focus
  something else (`general.pause_in_steam`, on by default). Needs niri: focus comes from its IPC.
- Steam + Menu (configurable chord) turns it on or off by hand.
- Sleep: once every screen has been off for `general.sleep_minutes` (default 10, 0 = never;
  slider in the settings app) the controller is switched off. `ergosteam off` does it now.
- Settings reload live from the config file.
- Low overhead: the event loop sleeps until input arrives and only ticks fast while a stick is
  held or something is rolling. About 8 MB of RAM.

## Settings app

`ergosteam-ui` is a Tauri + React app themed from your pywal palette, with your wallpaper blurred
behind glass panels. It follows `wal` re-runs.

- A live input panel shows held buttons, finger positions on the pads, stick and trigger levels,
  and the touch sensors.
- Press a control on the controller, or click its row, to edit it.
- Key combos can be recorded straight from the keyboard. niri actions are one click away.
- The Light section sets the LED: the controller's own colour, your pywal accent, or a colour you
  pick, and its brightness.
- Changes save as you make them, are written immediately if you close the window, and the service
  applies them at once.
- Pause/Resume and service status live in the top bar.

## Install

You need SDL3 (3.4+), a Rust toolchain, Node, and membership of the `input` group (for
`/dev/uinput`). The controller's hidraw node must be readable by your user; the stock uaccess
rules handle that.

```sh
# service
cargo build --release
install -m755 target/release/ergosteam ~/.local/bin/
cp ergosteam.service ~/.config/systemd/user/
systemctl --user enable --now ergosteam

# settings app
cd ui && npm install && npx tauri build --no-bundle
install -m755 src-tauri/target/release/ergosteam-ui ~/.local/bin/
```

The service starts with `graphical-session.target` and restarts itself if it crashes.

## Windows

Download `ergosteam-<version>-windows-x64.zip` from the releases page, unzip it anywhere, and run
`ergosteam-ui.exe`. Press **Start service**, and turn on **Start with Windows** if you want it
running after every sign-in. Windows 10 or 11, 64-bit. The settings app needs the WebView2
runtime, which Windows 11 and current Windows 10 already have.

The Windows build has not been run on a real Windows PC yet: it was built on Linux and checked
under Wine, which can't show the settings app or drive the controller's own HID interface. Please
report what doesn't work.

What's different from Linux:

- The mouse and keyboard are injected with `SendInput`. Windows doesn't let that reach programs
  running as administrator, or the lock and UAC screens.
- **Steam:** Steam's own Desktop Layout works on Windows, so with Steam open both would move the
  cursor. Turn Steam's off (Steam > Settings > Controller > Desktop Layout, or disable Steam Input
  for the desktop), or quit Steam. ergosteam still pauses while a Steam game runs and while a
  Steam window has focus.
- **Xbox mode** needs the [ViGEmBus](https://github.com/nefarius/ViGEmBus/releases) driver for the
  virtual Xbox 360 pad. Without it, switching to Xbox mode shows an error and nothing else changes.
- `general.xbox_apps` lists ordinary programs (`game.exe`), and starts empty.
- `cmd:` actions run with `cmd.exe`. LB/RB default to previous/next virtual desktop, L4 to Task
  View and L5 to Alt+Tab.
- Sleep follows the display going off (Windows' own display timeout).
- The settings app uses its built-in colours: there's no pywal theme, and no pywal option for the
  light.
- `ergosteam.exe` has no window. `ergosteam quit` stops it, `ergosteam autostart [on|off]` sets
  whether it starts with Windows, and its log is `%LOCALAPPDATA%\ergosteam\ergosteam.log`.

To build it yourself on Linux (needs the `x86_64-pc-windows-msvc` Rust target,
[cargo-xwin](https://github.com/rust-cross/cargo-xwin), clang, lld, cmake and Node):
`scripts/build-windows.sh` writes `dist/ergosteam-<version>-windows-x64.zip`. On Windows itself,
`cargo build --release` and `npx tauri build --no-bundle` in `ui` work as on Linux; SDL is built
from source and linked in (needs CMake).

## Files

| Path | What |
| --- | --- |
| `~/.config/ergosteam/config.toml` | Mapping and tuning. Created with defaults on first run; settings added in newer versions are filled in automatically. On Windows: `%APPDATA%\ergosteam\config.toml`. |
| `$XDG_RUNTIME_DIR/ergosteam.sock` | Live status (JSON lines, about 30 per second) and commands (`pause`, `resume`, `toggle`, `reload`, `xbox`, `desktop`, `mode`, `off`, `quit`). On Windows it's a loopback TCP port instead: the port and a key that clients must send first are in `%LOCALAPPDATA%\ergosteam\ergosteam.port`. |
| `ergosteam mode [status\|xbox\|desktop\|toggle]` | Ask the running service; prints `<connected\|none>⇥<xbox\|desktop>`. |
| `ergosteam off`, `ergosteam quit` | Switch the controller off; stop the service. |
| `noctalia/ergosteam-mode/` | Noctalia bar widget (copy to your local plugin source): hidden without a controller, click switches modes. |
| `journalctl --user -u ergosteam` | Log. Unmapped buttons are logged when pressed, which helps when mapping. |

Set `ERGOSTEAM_DEBUG=1` to log raw trackpad pressure.

## Default layout

| Control | Action |
| --- | --- |
| Right pad | Cursor (press or tap: left click) |
| Left pad | Scroll with glide (press or tap: left click) |
| Right stick | Scroll |
| A / RT | Left click |
| B / LT | Right click |
| X / RS click | Middle click |
| Y | Super |
| LB / RB | niri: focus column left / right |
| L4 / L5 | niri: focus workspace up / down |
| R4 / R5 | Alt+Left / Alt+Right (back / forward) |
| D-pad | Arrow keys |
| View / Menu | Esc / Enter |
| Steam + Menu | ergosteam on/off |

## Notes on the hardware

These were worked out the hard way:

- **Pad haptics** use HID output report `0x82`: `[0x82, side, effect, gain_dB]`. Side is 0 for
  left, 1 for right and 2 for both. Effect is 1 for tick and 2 for click. The report is written
  straight to the controller's hidraw node. `SDL_RumbleGamepad` only drives the rumble motors.
- **Pad presses** arrive as SDL gamepad buttons 20 (left) and 21 (right). Stick touch is 22 and 23,
  and the grips are 24 and 25, each left then right.
- **Stick-touch muting:** the controller stops reporting a trackpad while a thumb touches the stick
  on the same side. Steam's preference for this is on by default, and games expect it, so
  ergosteam leaves it alone.
- **LED:** commands go in feature report `0x01` as `[0x01, command, length, payload]`, 64 bytes.
  Brightness is setting 45: `[0x87, 3, 45, percent, 0]`. The colour needs setting 37 (LED
  override) set to 1, then `[0xC5, 4, r, g, b, w]` with each channel 0-200 (it's an RGBW LED).
  Reading the colour back (`0xE9`) only gives 0, 100 or 200 per channel, but the light itself
  shows every step. With the override off the controller picks the colour. Nothing is kept across
  a power cycle, and SDL's `SDL_SetGamepadLED` doesn't support this controller.
- **Shutdown:** SDL catches SIGTERM and turns it into `SDL_EVENT_QUIT`, which the service handles to
  shut down cleanly.

## Related projects

- **Steam Input:** the full-featured option, but on niri its desktop mode only reaches X11 apps.
- **[SDL3](https://phoronix.com/news/sdl-steam-controller-2026):** supports the 2026 controller
  without Steam. ergosteam is built on it.
- **Kernel `hid-steam`:** [initial 2026 controller support landed in Linux
  7.3](https://phoronix.com/news/Linux-7.3-HID).
- **[sc-evdev](https://github.com/Rune580/sc-evdev):** a work-in-progress userspace driver.
  Haptics weren't done yet when last checked.
- **sc-controller, InputPlumber:** established mappers. No confirmed 2026 controller support yet.
