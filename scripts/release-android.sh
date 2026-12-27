#!/usr/bin/env bash
set -euo pipefail

# Build the signed release APK on this machine and, with --publish, put it on
# GitHub Releases. Bump the version in Cargo.toml and commit before running.
#
# Usage: release-android.sh             build and verify only
#        release-android.sh --publish   also push the tag and create the release

cd "$(dirname "${BASH_SOURCE[0]}")/.."
REPO="AYULAR/Lunar-Light-Music-Android"
# SHA-256 of the release certificate. Android refuses to update an installed app
# with an APK signed by any other key.
CERT_SHA256="906582a2f25157642aee4aab39ceece72b06780ec0406976542a246772413795"

PUBLISH=0
case "${1:-}" in
  "") ;;
  --publish) PUBLISH=1 ;;
  *) echo "Unknown option: $1" >&2; exit 1 ;;
esac

VERSION="$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version *= *"\([^"]*\)".*/\1/p' Cargo.toml)"
TAG="v$VERSION"

if (( PUBLISH )); then
  [[ -z "$(git status --porcelain)" ]] || { echo "Error: uncommitted changes" >&2; exit 1; }
  gh auth status >/dev/null 2>&1 || { echo "Error: run gh auth login first" >&2; exit 1; }
  # The release must land on the Android repository, never on the desktop one.
  [[ "$(git remote get-url origin)" == *"$REPO"* ]] || { echo "Error: origin is not $REPO" >&2; exit 1; }
  if [[ -n "$(git ls-remote --tags origin "refs/tags/$TAG")" ]]; then
    echo "Error: $TAG is already released; bump the version" >&2
    exit 1
  fi
fi

export JAVA_HOME="${JAVA_HOME:-/usr/lib/jvm/java-17-openjdk}"
export ANDROID_KEYSTORE_PROPERTIES="${ANDROID_KEYSTORE_PROPERTIES:-$HOME/.tauri/lunar-light-music-android.properties}"
./scripts/build-rust.sh
./scripts/licenses.py
if (( PUBLISH )) && [[ -n "$(git status --porcelain)" ]]; then
  echo "Error: the license texts have changed; commit them first" >&2
  exit 1
fi
./gradlew :app:assembleRelease

BUILD_TOOLS="$(ls -1d "${ANDROID_HOME:-$HOME/Android/Sdk}/build-tools/"* | sort -V | tail -n 1)"
APK="app/build/outputs/apk/release/app-release.apk"
# Capture first: grep -q closing the pipe early would fail the check under pipefail.
CERTS="$("$BUILD_TOOLS/apksigner" verify --print-certs "$APK" 2>/dev/null || true)"
BADGING="$("$BUILD_TOOLS/aapt2" dump badging "$APK")"
grep -q "$CERT_SHA256" <<<"$CERTS" \
  || { echo "Error: APK is not signed with the release key" >&2; exit 1; }
grep -q "versionName='$VERSION'" <<<"$BADGING" \
  || { echo "Error: APK version is not $VERSION" >&2; exit 1; }

OUT="target/release-android/Lunar-Light-Music-$TAG-android-arm64.apk"
mkdir -p "$(dirname "$OUT")"
cp "$APK" "$OUT"
echo "Built $OUT"

if (( PUBLISH )); then
  git tag "$TAG"
  git push origin "refs/tags/$TAG"
  gh release create "$TAG" "$OUT" --repo "$REPO" --verify-tag --title "$TAG" --generate-notes
fi
