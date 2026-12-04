# ergosteam

Steam Controller (2026) as a desktop control station on Wayland/niri.

- `deskpad` (Rust): reads the controller via SDL3 HIDAPI, outputs a virtual uinput mouse + keyboard.
  Trackpad cursor with one-euro smoothing, trackball roll, glide scrolling, tap/press to click,
  native pad haptics (tick/click effects via hidraw report 0x82), stick scroll, per-button actions
  (clicks, key combos, shell/niri commands). Pauses while a Steam game runs.
- `ui/` (Tauri + React): pywal-themed settings app with live input view.

Config: `~/.config/deskpad/config.toml` (reloaded live). Service: `deskpad.service` (systemd user).

Why not Steam's Desktop Layout? On niri it injects via XTest into Xwayland only, so the real
cursor never moves.

## Build / install

    cargo build --release && install -m755 target/release/deskpad ~/.local/bin/
    cp deskpad.service ~/.config/systemd/user/ && systemctl --user enable --now deskpad
    cd ui && npm install && npx tauri build --no-bundle && install -m755 src-tauri/target/release/deskpad-ui ~/.local/bin/
