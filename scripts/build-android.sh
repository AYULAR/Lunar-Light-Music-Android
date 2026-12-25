#!/usr/bin/env bash
set -euo pipefail

# Usage: build-android.sh [--release] [extra tauri args]
#   default    debug APK
#   --bench    the release build as a separate app ("Lunar Bench") with WebView
#              devtools on, for measuring on a phone that has the real app
#   --release  optimized APK; signed when the file named by
#              ANDROID_KEYSTORE_PROPERTIES exists (default: ~/.tauri/lunar-light-music-android.properties)
BUILD_ARGS=(--debug)
if [[ "${1:-}" == "--release" ]]; then
  BUILD_ARGS=()
  shift
elif [[ "${1:-}" == "--bench" ]]; then
  BUILD_ARGS=(--features tauri/devtools)
  export LLM_ANDROID_BENCH=1
  shift
fi

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

export PATH="$HOME/.cargo/bin:$PATH"
export JAVA_HOME="${JAVA_HOME:-/usr/lib/jvm/java-17-openjdk}"
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"

if [[ -z "${NDK_HOME:-}" ]]; then
  NDK_DIR="$(ls -1d "$ANDROID_HOME/ndk/"* 2>/dev/null | sort -V | tail -n 1 || true)"
  if [[ -z "$NDK_DIR" ]]; then
    echo "Error: NDK_HOME is unset and no NDK found under $ANDROID_HOME/ndk/" >&2
    exit 1
  fi
  export NDK_HOME="$NDK_DIR"
fi

export ANDROID_KEYSTORE_PROPERTIES="${ANDROID_KEYSTORE_PROPERTIES:-$HOME/.tauri/lunar-light-music-android.properties}"
export ANDROID_NDK_HOME="$NDK_HOME"
export ANDROID_NDK_ROOT="$NDK_HOME"
export CMAKE_TOOLCHAIN_FILE_aarch64_linux_android="$REPO_ROOT/scripts/cmake/android-arm64.toolchain.cmake"
if command -v ninja >/dev/null 2>&1; then
  export CMAKE_GENERATOR="Ninja"
else
  export CMAKE_GENERATOR="Unix Makefiles"
fi
export CMAKE_POLICY_VERSION_MINIMUM=3.5
export BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android="--sysroot=$NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/sysroot -target aarch64-linux-android24"
export CARGO_PROFILE_DEV_OPT_LEVEL="${CARGO_PROFILE_DEV_OPT_LEVEL:-2}"
export CARGO_PROFILE_DEV_DEBUG="${CARGO_PROFILE_DEV_DEBUG:-0}"

# tauri.conf.json has no version, so without this the APK is stamped 1.0 (code 1).
# Use the workspace version, as the desktop builds do.
APP_VERSION="$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version *= *"\([^"]*\)".*/\1/p' "$REPO_ROOT/Cargo.toml")"
if [[ -z "$APP_VERSION" ]]; then
  echo "Error: no [workspace.package] version in Cargo.toml" >&2
  exit 1
fi

cd "$REPO_ROOT/crates/llm-tauri"
exec cargo tauri android build --config "{\"version\":\"$APP_VERSION\"}" "${BUILD_ARGS[@]}" --apk --target aarch64 "$@"
