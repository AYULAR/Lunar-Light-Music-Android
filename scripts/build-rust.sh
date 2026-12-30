#!/usr/bin/env bash
# Builds liblunar.so for the phone and puts it where Gradle packs it from.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
SDK="${ANDROID_HOME:-$HOME/Android/Sdk}"
NDK="${NDK_HOME:-$(ls -1d "$SDK"/ndk/* | sort -V | tail -n 1)}"
T="$NDK/toolchains/llvm/prebuilt/linux-x86_64"
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$T/bin/aarch64-linux-android29-clang"
export CC_aarch64_linux_android="$T/bin/aarch64-linux-android29-clang" AR_aarch64_linux_android="$T/bin/llvm-ar"
export CXX_aarch64_linux_android="$T/bin/aarch64-linux-android29-clang++"
export BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android="--sysroot=$T/sysroot -target aarch64-linux-android29"
# Paths of this computer stay out of the APK.
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,--icf=all --remap-path-prefix=$HOME=~ --remap-path-prefix=$PWD=lunar"
export CFLAGS_aarch64_linux_android="-ffile-prefix-map=$PWD=lunar -ffile-prefix-map=$HOME=~" CXXFLAGS_aarch64_linux_android="-ffile-prefix-map=$PWD=lunar -ffile-prefix-map=$HOME=~"
# The Opus decoder (libopus) is built with CMake.
export NDK_HOME="$NDK" CMAKE_TOOLCHAIN_FILE_aarch64_linux_android="$PWD/scripts/cmake/android-arm64.toolchain.cmake" CMAKE_POLICY_VERSION_MINIMUM=3.5
if command -v ninja >/dev/null; then export CMAKE_GENERATOR=Ninja; else export CMAKE_GENERATOR='Unix Makefiles'; fi
nice cargo build --release --locked --target aarch64-linux-android -p lunar-bridge
OUT=app/src/main/jniLibs/arm64-v8a
mkdir -p "$OUT"
cp target/aarch64-linux-android/release/liblunar.so "$OUT/"
