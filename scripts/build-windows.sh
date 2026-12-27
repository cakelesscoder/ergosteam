#!/bin/sh
# Cross-build the Windows release on Linux: dist/ergosteam-<version>-windows-x64.zip.
# Needs: rustup target add x86_64-pc-windows-msvc, cargo-xwin, clang, lld, llvm (llvm-rc), cmake,
# Node, python3.
set -eu
cd "$(dirname "$0")/.."
target=x86_64-pc-windows-msvc
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
export CARGO_PROFILE_RELEASE_STRIP=true

# The service links the C runtime in, so it runs without the Visual C++ redistributable.
# (The settings app must not get this flag: Tauri links its own.)
cargo xwin build --release --target "$target" \
    --config "target.$target.rustflags=['-C', 'target-feature=+crt-static']"
(cd ui && npm install --no-audit --no-fund && npx tauri build --no-bundle --runner cargo-xwin --target "$target")

name="ergosteam-$version-windows-x64"
out="dist/$name"
rm -rf "$out" "dist/$name.zip"
mkdir -p "$out"
cp "target/$target/release/ergosteam.exe" "ui/src-tauri/target/$target/release/ergosteam-ui.exe" "$out/"
cat > "$out/README.txt" <<TXT
ergosteam $version for Windows (64-bit, Windows 10 or 11)

Keep both programs in the same folder.

  ergosteam-ui.exe   Settings. Start here: press "Start service", and turn on
                     "Start with Windows" to have it running after every sign-in.
  ergosteam.exe      The service. It has no window.
                       ergosteam quit              stop it
                       ergosteam autostart on|off  start with Windows, or not
                       ergosteam mode toggle       desktop mode <-> Xbox mode

Config:  %APPDATA%\\ergosteam\\config.toml
Log:     %LOCALAPPDATA%\\ergosteam\\ergosteam.log

If Steam is running, turn off its own Desktop Layout (Steam > Settings > Controller),
or both will move the cursor.
Xbox mode needs the ViGEmBus driver: https://github.com/nefarius/ViGEmBus/releases
The settings app needs the WebView2 runtime (already part of Windows 11 and current Windows 10).

Everything else: https://github.com/cakelesscoder/ergosteam
TXT
sed -i 's/$/\r/' "$out/README.txt"
(cd dist && python3 -m zipfile -c "$name.zip" "$name")
echo "dist/$name.zip"
