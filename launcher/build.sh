#!/usr/bin/env bash
# Compile Plume en APK sans Gradle (aapt2 + javac + d8 + apksigner).
# Usage : ANDROID_HOME=/chemin/vers/sdk ./build.sh
set -euo pipefail
cd "$(dirname "$0")"
SDK="${ANDROID_HOME:?Définis ANDROID_HOME (dossier du SDK Android)}"
BT="$SDK/build-tools/${BUILD_TOOLS:-35.0.0}"
JAR="$SDK/platforms/android-${PLATFORM:-35}/android.jar"
SRC=app/src/main
OUT=build
rm -rf "$OUT" && mkdir -p "$OUT/gen" "$OUT/classes" "$OUT/dex"

"$BT/aapt2" compile --dir "$SRC/res" -o "$OUT/res.zip"
"$BT/aapt2" link -o "$OUT/base.apk" -I "$JAR" --manifest "$SRC/AndroidManifest.xml" \
  --java "$OUT/gen" --min-sdk-version 24 --target-sdk-version 35 \
  --version-code 1 --version-name 1.0 "$OUT/res.zip"

javac -nowarn --release 11 -classpath "$JAR" -d "$OUT/classes" \
  $(find "$SRC/java" "$OUT/gen" -name '*.java')

"$BT/d8" --release --min-api 24 --lib "$JAR" --output "$OUT/dex" $(find "$OUT/classes" -name '*.class')
cp "$OUT/base.apk" "$OUT/unsigned.apk"
(cd "$OUT/dex" && zip -q -j ../unsigned.apk classes.dex)
"$BT/zipalign" -f 4 "$OUT/unsigned.apk" "$OUT/aligned.apk"

KS="${KEYSTORE:-plume.keystore}"
if [ ! -f "$KS" ]; then
  keytool -genkeypair -keystore "$KS" -storepass plume123 -keypass plume123 -alias plume \
    -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Plume" >/dev/null 2>&1
fi
"$BT/apksigner" sign --ks "$KS" --ks-pass pass:plume123 --ks-key-alias plume --out Plume.apk "$OUT/aligned.apk"
echo "OK -> $(pwd)/Plume.apk ($(du -k Plume.apk | cut -f1) Ko)"
