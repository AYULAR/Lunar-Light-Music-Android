#!/usr/bin/env bash
set -euo pipefail

# Tries the update on a phone without publishing anything and without touching
# the real app: builds the measuring app (-Pbench) twice, installs the older one
# and offers it the newer one from this computer, over the USB cable.
#
# Usage: try-update.sh build    makes both APKs; no phone needed
#        try-update.sh serve    installs the older one and serves the newer one
#        try-update.sh clean    removes the measuring app from the phone

cd "$(dirname "${BASH_SOURCE[0]}")/.."
OUT="target/try-update"
PORT=8123
APP="com.ayular.lunar_light_music.kotlin"
ADB="${ANDROID_HOME:-$HOME/Android/Sdk}/platform-tools/adb"
export JAVA_HOME="${JAVA_HOME:-/usr/lib/jvm/java-17-openjdk}"

case "${1:-}" in
  build)
    BASE="$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version *= *"\([0-9]*\.[0-9]*\)\..*/\1/p' Cargo.toml)"
    mkdir -p "$OUT/www"
    # .900 is installed; .901 and .902 are offered one after the other.
    for n in 900 901 902; do
      ./gradlew --max-workers="${WORKERS:-8}" -q -Pbench -PasPatch="$n" -PupdateFeed="http://127.0.0.1:$PORT/" :app:assembleRelease
      cp app/build/outputs/apk/release/app-release.apk "$OUT/www/$BASE.$n-android-arm64.apk"
    done
    offer() {
      local f="$OUT/www/$BASE.$1-android-arm64.apk"
      printf '{"tag_name":"v%s","html_url":"","assets":[{"name":"%s","size":%s,"digest":"sha256:%s","browser_download_url":"http://127.0.0.1:%s/%s"}]}\n' \
        "$BASE.$1" "$(basename "$f")" "$(stat -c %s "$f")" "$(sha256sum "$f" | cut -d' ' -f1)" "$PORT" "$(basename "$f")" >"$OUT/$1.json"
    }
    offer 901; offer 902
    cp "$OUT/901.json" "$OUT/www/latest.json"
    ;;
  serve)
    "$ADB" install -r "$OUT"/www/*.900-android-arm64.apk
    "$ADB" reverse "tcp:$PORT" "tcp:$PORT"
    echo "For the second update: cp $OUT/902.json $OUT/www/latest.json"
    exec python3 -m http.server "$PORT" --bind 127.0.0.1 --directory "$OUT/www"
    ;;
  clean)
    "$ADB" uninstall "$APP"
    "$ADB" reverse --remove "tcp:$PORT"
    ;;
  *) sed -n '4,11s/^# \{0,1\}//p' "$0"; exit 1 ;;
esac
