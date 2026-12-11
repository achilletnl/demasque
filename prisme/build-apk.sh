#!/usr/bin/env bash
# Construit dist/Prisme.apk (arm64, armv7, x86_64).
# Prérequis : Rust + cibles Android, cargo-apk, SDK Android (build-tools 34, platform 34) et NDK.
set -euo pipefail
cd "$(dirname "$0")"
: "${ANDROID_HOME:=/opt/android-sdk}"
: "${ANDROID_NDK_ROOT:=$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}"
export ANDROID_HOME ANDROID_NDK_ROOT
mkdir -p keystore
if [ ! -f keystore/prisme.jks ]; then
  keytool -genkeypair -keystore keystore/prisme.jks -alias prisme -keyalg RSA -keysize 2048 \
    -validity 10000 -storepass prisme123 -keypass prisme123 -dname "CN=Prisme Launcher"
fi
export CARGO_APK_RELEASE_KEYSTORE="$PWD/keystore/prisme.jks"
export CARGO_APK_RELEASE_KEYSTORE_PASSWORD=prisme123
cargo apk build --release --lib
mkdir -p dist
cp target/release/apk/Prisme.apk dist/Prisme.apk
echo "APK : $PWD/dist/Prisme.apk"
