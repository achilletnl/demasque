#!/usr/bin/env bash
# Construit les trois APK de Prisme dans dist/ :
#   Prisme.apk         launcher (NativeActivity, 100 % Rust)
#   PrismeClavier.apk  clavier (service Java minimal + Rust)
#   PrismeWeb.apk      navigateur (activité Java minimale + WebView + Rust)
# Une seule bibliothèque libprisme.so (arm64, armv7, x86_64) est partagée.
# Prérequis : Rust + cibles Android, cargo-apk, SDK Android (build-tools 34, platform 34), NDK, JDK.
set -euo pipefail
cd "$(dirname "$0")"
: "${ANDROID_HOME:=/opt/android-sdk}"
: "${ANDROID_NDK_ROOT:=$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}"
export ANDROID_HOME ANDROID_NDK_ROOT
BT="$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)"
JAR="$ANDROID_HOME/platforms/android-34/android.jar"

mkdir -p keystore dist
if [ ! -f keystore/prisme.jks ]; then
  keytool -genkeypair -keystore keystore/prisme.jks -alias prisme -keyalg RSA -keysize 2048 \
    -validity 10000 -storepass prisme123 -keypass prisme123 -dname "CN=Prisme Launcher"
fi
export CARGO_APK_RELEASE_KEYSTORE="$PWD/keystore/prisme.jks"
export CARGO_APK_RELEASE_KEYSTORE_PASSWORD=prisme123

# 1. Bibliothèque Rust (3 ABI) + APK du launcher.
cargo apk build --release --lib
cp target/release/apk/Prisme.apk dist/Prisme.apk
LIBS="$PWD/target/release/apk/lib"

# 2. Applis avec un pont Java : manifeste et ressources à la main.
build_app() {
  local name="$1" out="$2"
  local B="$PWD/target/apps/$name"
  rm -rf "$B" && mkdir -p "$B/classes" "$B/stage"
  javac -nowarn -Xlint:-options -source 8 -target 8 -bootclasspath "$JAR" -d "$B/classes" \
    $(find "android/java/com/prisme/$name" -name '*.java')
  "$BT/d8" --release --min-api 26 --lib "$JAR" --output "$B/stage" $(find "$B/classes" -name '*.class')
  "$BT/aapt2" compile --dir "android/$name/res" -o "$B/res.zip"
  "$BT/aapt2" link -o "$B/base.apk" -I "$JAR" --manifest "android/$name/AndroidManifest.xml" \
    --min-sdk-version 26 --target-sdk-version 34 "$B/res.zip"
  cp -r "$LIBS" "$B/stage/lib"
  (cd "$B/stage" && zip -qr "$B/base.apk" classes.dex lib)
  "$BT/zipalign" -p -f 4 "$B/base.apk" "$B/aligned.apk"
  "$BT/apksigner" sign --ks keystore/prisme.jks --ks-pass pass:prisme123 --out "dist/$out" "$B/aligned.apk"
  rm -f "dist/$out.idsig"
  echo "APK : $PWD/dist/$out"
}
build_app clavier PrismeClavier.apk
[ -d android/java/com/prisme/web ] && build_app web PrismeWeb.apk
echo "APK : $PWD/dist/Prisme.apk"
