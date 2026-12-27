#!/bin/bash
# Builds FUTO Keyboard with clipsync.patch applied. Needs the Android SDK, NDK 28.2.13676358 and
# JDK 17+. Uses the clipsync signing key, because the two apps must be signed alike.
# FUTO's license allows modified copies for non-commercial use only: https://github.com/futo-org/android-keyboard
set -euo pipefail
cd "$(dirname "$0")"
COMMIT=1749202f997ed1c12515dc39cda2dd60457a6ebb
KEYS=$PWD/../android/keystore.properties
[ -f "$KEYS" ] || { echo "Install clipsync on a phone first: that creates the signing key"; exit 1; }
if [ ! -d build/src ]; then
  git init -q build/src
  git -C build/src fetch -q --depth 1 https://github.com/futo-org/android-keyboard.git $COMMIT
  git -C build/src checkout -q FETCH_HEAD
  git -C build/src submodule update -q --init --recursive --depth 1
  git -C build/src apply "$PWD/clipsync.patch"
fi
cp "$KEYS" build/src/keystore.properties
export ANDROID_HOME=${ANDROID_HOME:-$HOME/Library/Android/sdk} BRANCH_NAME=clipsync VERSION_NAME=${COMMIT:0:7}
export VERSION_CODE=${VERSION_CODE:-1}
(cd build/src && ./gradlew assembleUnstableRelease --console=plain)
cp build/src/build/outputs/apk/unstable/release/*.apk futo-keyboard-clipsync.apk
echo "Built futo/futo-keyboard-clipsync.apk"
