#!/bin/bash
# Installs or updates clipsync on Mac or Linux, then opens it. Safe to run again.
#   curl -fsSL https://raw.githubusercontent.com/AskAlice/clipsync/main/setup.sh | bash
# `setup.sh phone` installs the app on Android phones connected over adb; clipsync's menu runs that.
set -euo pipefail

say() { printf '\n==> %s\n' "$*"; }
die() { printf '\nerror: %s\n' "$*" >&2; exit 1; }
yes() { local a; read -rp "$1 [y/N] " a; [[ $a == [yY]* ]]; }

if [ -z "${BASH_SOURCE[0]:-}" ]; then
  # Piped from curl: get the source, then run the copy in it.
  SRC=${XDG_DATA_HOME:-$HOME/.local/share}/clipsync
  command -v git >/dev/null || die "install git, then run this again"
  say "Downloading clipsync to $SRC"
  if [ -d "$SRC/.git" ]; then
    git -C "$SRC" pull -q --ff-only </dev/null || die "could not update $SRC; if you changed files there, undo that and run this again"
  else
    git clone -q --depth 1 https://github.com/AskAlice/clipsync.git "$SRC" </dev/null
  fi
  # stdin is this script, so take the terminal from stdout. Not /dev/tty: macOS can't wait for input on it.
  if [ -t 1 ]; then exec bash "$SRC/setup.sh" "$@" <&1; else exec bash "$SRC/setup.sh" "$@" </dev/null; fi
fi

cd "$(dirname "${BASH_SOURCE[0]}")"
CONFIG=${XDG_CONFIG_HOME:-$HOME/.config}/clipsync
OS=$(uname -s)

install_desktop() {
  export PATH="$HOME/.cargo/bin:$PATH"
  if [ "$OS" = Darwin ]; then
    xcode-select -p >/dev/null 2>&1 || die "run 'xcode-select --install', then run this again"
  else
    command -v cc >/dev/null || die "install a C compiler (Debian/Ubuntu: sudo apt install build-essential), then run this again"
  fi
  if ! command -v cargo >/dev/null; then
    say "Installing Rust"
    curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal
  fi
  say "Building and installing clipsync"
  if [ "$OS" = Darwin ]; then
    desktop/macos/install.sh
    CLIPSYNC=/Applications/clipsync.app/Contents/MacOS/clipsync
  else
    cargo install --locked --path desktop
    CLIPSYNC=${CARGO_HOME:-$HOME/.cargo}/bin/clipsync
    # Switches a running copy to the new version.
    systemctl --user try-restart clipsync 2>/dev/null || true
  fi
}

# The key and its password live in $CONFIG, so they outlast this folder.
signing_key() {
  [ ! -f android/keystore.properties ] || return 0
  local jks=$CONFIG/android-signing.jks props=$CONFIG/android-signing.properties pass
  if [ ! -f "$props" ]; then
    [ ! -e "$jks" ] || die "$jks exists but $props doesn't; restore it from your backup"
    pass=$(od -An -N24 -tx1 /dev/urandom | tr -d ' \n')
    mkdir -p "$CONFIG"
    (umask 077
      PASS=$pass keytool -genkeypair -keystore "$jks" -alias clipsync -keyalg RSA -keysize 4096 -validity 10000 \
        -dname CN=clipsync -storepass:env PASS -keypass:env PASS
      printf '%s\n' "storeFile=$jks" "storePassword=$pass" keyAlias=clipsync "keyPassword=$pass" >"$props")
    echo "Created an Android signing key. Back up $jks and $props: updates need both."
  fi
  ln -sf "$props" android/keystore.properties
}

install_phones() {
  local adb=adb sdk phones=() serial state _ apk=android/app/build/outputs/apk/release/app-release.apk
  for sdk in "${ANDROID_HOME:-}" ~/Library/Android/sdk ~/Android/Sdk; do
    [ -z "$sdk" ] || [ ! -d "$sdk" ] || { export ANDROID_HOME=$sdk; break; }
  done
  command -v adb >/dev/null || adb=${ANDROID_HOME:-}/platform-tools/adb
  if command -v "$adb" >/dev/null; then
    while read -r serial state _; do
      [ "$state" != device ] || [[ $serial == emulator-* ]] || phones+=("$serial")
    done < <("$adb" devices | tail -n +2)
  fi
  if [ ${#phones[@]} = 0 ]; then
    say "No Android phone connected; skipping it"
    echo "To add one, turn on USB debugging, plug it in and try again."
    return
  fi
  local s model built=
  for s in "${phones[@]}"; do
    model=$("$adb" -s "$s" shell getprop ro.product.model </dev/null | tr -d '\r')
    yes "Install clipsync on $model ($s)?" || continue
    if [ -z "$built" ]; then
      [ -d "${ANDROID_HOME:-}" ] || die "install Android Studio (or set ANDROID_HOME) to build the phone app, then run this again"
      java -version >/dev/null 2>&1 || die "install Java 17 or newer to build the phone app, then run this again"
      signing_key
      say "Building the Android app"
      (cd android && ./gradlew -q assembleRelease)
      built=1
    fi
    "$adb" -s "$s" install -r "$apk"
    "$adb" -s "$s" shell am start -n dev.clipsync/.MainActivity </dev/null >/dev/null
  done
  [ -z "$built" ] || echo "On the phone: scan the QR code clipsync shows with the camera, copy the text, paste it into clipsync and follow the buttons."
}

if [ "${1:-}" = phone ]; then install_phones; exit; fi
install_desktop
if [ -t 0 ] && [ -t 1 ]; then "$CLIPSYNC"; fi
if [ "$(command -v clipsync)" ]; then CLIPSYNC=clipsync; fi
say "Installed. Open it any time with: $CLIPSYNC"
