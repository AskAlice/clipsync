#!/bin/bash
# Builds, signs and installs clipsync.app, plus a `clipsync` command and a login item.
# Uses the first Developer ID on this Mac; override with SIGN_ID=<name or hash>, or "-" for ad hoc.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --locked
SIGN_ID=${SIGN_ID:-$(security find-identity -v -p codesigning | awk '/Developer ID Application/ {print $2; exit}')}
APP=target/clipsync.app
rm -rf "$APP"; mkdir -p "$APP/Contents/MacOS"
cp target/release/clipsync "$APP/Contents/MacOS/clipsync"
cp macos/Info.plist "$APP/Contents/Info.plist"
codesign --force --options runtime --timestamp$([ "${SIGN_ID:--}" = - ] && echo =none) --sign "${SIGN_ID:--}" "$APP"
codesign --verify --strict --verbose=2 "$APP"

AGENT=~/Library/LaunchAgents/dev.clipsync.plist
launchctl bootout "gui/$UID/dev.clipsync" 2>/dev/null || true
rm -rf /Applications/clipsync.app
ditto "$APP" /Applications/clipsync.app
mkdir -p ~/.local/bin ~/Library/LaunchAgents ~/Library/Logs
ln -sf /Applications/clipsync.app/Contents/MacOS/clipsync ~/.local/bin/clipsync
sed "s|@HOME@|$HOME|" macos/dev.clipsync.plist > "$AGENT"
if [ -f "${XDG_CONFIG_HOME:-$HOME/.config}/clipsync/pairing" ]; then
  # Fails if you turned syncing off in clipsync's menu, which is fine.
  launchctl bootstrap "gui/$UID" "$AGENT" 2>/dev/null || echo "Not started: syncing is turned off."
fi
echo "Installed. Log: ~/Library/Logs/clipsync.log"
