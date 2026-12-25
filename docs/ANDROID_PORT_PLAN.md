# Lunar Light Music — Android 移植計画 (Tauri v2 Android)

本ドキュメントは、`LunarLightMusic`（Rust + Tauri v2）を **単一リポジトリ共有構成** のまま Android アプリへ移植するための設計方針・ロードマップ・ビルド環境構築手順をまとめたものです。

---

## 1. 採用アーキテクチャ

**Tauri v2 Android + 既存 Rust コア再利用** を採用します。

| レイヤー | デスクトップ | Android |
| :--- | :--- | :--- |
| UI フロントエンド | `crates/llm-tauri/frontend/` (HTML/CSS/JS) | 同左（モバイル縦画面レスポンシブ CSS + セーフエリア対応） |
| シェル / IPC | Tauri v2 (`llm-tauri`) | Tauri v2 Android (`llm_tauri_lib`, `#[tauri::mobile_entry_point]`) |
| オーディオ再生 / DSP | `llm-audio` (`symphonia` + `opus` + `cpal` + `rubato` + `rustfft`) | 同左（`cpal` は Android で Oboe / AAudio バックエンド） |
| ストリーム URL 解決 | `YtDlpResolver`（同梱 `yt-dlp`） | `RustyPipeResolver`（Pure Rust, Phase 1）/ 必要時 NewPipeExtractor Kotlin プラグイン（Phase 3） |
| メタデータ / 歌詞 / SponsorBlock | `llm-ytm` (`rustypipe` + `reqwest`) | 同左（`rustls-tls` のため OpenSSL 不要） |
| ストレージ / 認証 | `llm-storage` (`rusqlite` bundled + `keyring` / `0600` file) | `rusqlite` bundled + アプリ専用プライベート領域 (`0600` file; 将来 Android Keystore) |
| バックグラウンド再生 / メディア操作 | Linux MPRIS / Windows SMTC / Tray / Global Shortcut | Kotlin Tauri プラグイン（Foreground Service + MediaSession + AudioFocus） |
| データ保存先 | `dirs::config_dir()/lunar-light-music` 維持 | `app.path().app_config_dir()` / `app.path().app_cache_dir()` を注入 |

---

## 2. 4 フェーズロードマップ

### Phase 1: Rust 基盤分離 & Pure Rust ストリーム解決器（完了）
デスクトップ版のデータ互換性と挙動を一切壊さずに、モバイル向けコンパイル境界を整える。
- `llm-core`: `AudioSourceResolver::set_cookie_path`（デフォルト no-op）を追加し、`TauriAppState.resolver` を `Arc<dyn AudioSourceResolver>` へ抽象化
- `llm-storage`: `keyring` 依存を `cfg(not(any(target_os = "android", target_os = "ios")))` に限定（モバイルは `PrivateFile` 専用）
- `llm-ytm`: Pure Rust の `RustyPipeResolver`（`ClientType::{Android, Ios, Tv}`）とストリーム選択関数 `select_rustypipe_audio_stream` を追加
- `llm-tauri`: `lib.rs`（`#[tauri::mobile_entry_point] pub fn run()`）+ 薄い `main.rs` へ分割。デスクトップ専用プラグイン（`single-instance`, `global-shortcut`, `updater`, `tray-icon`, `dialog`）・ウィンドウ装飾・MPRIS/SMTC/Discord RPC を `cfg(desktop)` で分離
- `llm-tauri`: `AppPaths`（デスクトップは `dirs::config_dir()` / `dirs::cache_dir()` 維持、モバイルは `app.path().app_config_dir()` / `app_cache_dir()`）を `.setup()` 内で注入し、全ストアと `DiskLruCache` を初期化（単体テスト追加済み）
- `crates/llm-tauri/tauri.android.conf.json` を追加

### Phase 2: Android ツールチェーン導入 & APK ビルド疎通（APK ビルド完了・実機確認待ち）
- 完了: `jdk17-openjdk`、`rustup`（`aarch64-linux-android`, `armv7-linux-androideabi`, `x86_64-linux-android`, `i686-linux-android`）、`cargo-tauri`（CLI v2.13.1）、Android SDK（API 35/36/37）+ NDK `30.0.16248370`
- 完了: `cargo tauri android init` で `crates/llm-tauri/gen/android` を生成（`applicationId`: `com.ayular.lunar_light_music`）
- 完了: `rustypipe` を `default-features = false, features = ["rustls-tls-webpki-roots"]` に変更し `openssl-sys` 依存を完全排除
- 完了: `crates/llm-ytm/Cargo.toml` で Android ターゲット限定で `rquickjs` の `bindgen` feature を有効化
- 完了: `crates/llm-tauri/capabilities/default.json` から `dialog:allow-open` を `desktop.json`（`linux`, `macOS`, `windows`）へ分離
- 完了: `scripts/cmake/android-arm64.toolchain.cmake` を追加し、`audiopus_sys` を 64-bit `arm64-v8a` (`EM_AARCH64`) でビルド
- 完了: `cargo tauri android build --debug --apk --target aarch64` が成功
  - 出力 APK: `crates/llm-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk`
  - 補足: Debug ビルドは `keepDebugSymbols` 有効のため 360MB（リリースビルドで縮小予定）
- 今後: 実機 / エミュレータでの起動・検索・`RustyPipeResolver` 再生確認

### Phase 3: Kotlin Tauri プラグイン（音楽アプリ必須機能）
- 完了（ビルド済み・実機確認待ち）: `MediaPlaybackService` + `MediaSessionCompat` + `FOREGROUND_SERVICE_MEDIA_PLAYBACK` によるバックグラウンド再生維持と通知コントロール
- 完了（ビルド済み・実機確認待ち）: `AudioManager` による AudioFocus 制御（着信・他アプリ再生時の一時停止、復帰再開、`ACTION_AUDIO_BECOMING_NOISY` でイヤホン切断時一時停止）
- 完了（ビルド済み・実機確認待ち）: `android_media.rs` JNI 双方向ブリッジ（再生・一時停止・次曲・前曲・シーク・メタデータ/サムネイル同期）& Android 13+ 通知権限リクエスト
- 完了: 再利用ビルドスクリプト `scripts/build-android.sh` 追加
- 今後: Android WebView ログイン画面 + `CookieManager` による認証 Cookie 取得
- 今後: `RustyPipeResolver` で 403 / PO Token 制約が顕在化した場合の `NewPipeExtractor` Kotlin ブリッジ実装

### Phase 4: モバイル UI/UX 最適化（基盤準備完了）
- 完了: `viewport-fit=cover`、`is-mobile` 判定、`tauri-bridge.js` のドラッグ無効化 / `window.lunar.isMobile` 公開
- 完了: セーフエリア（`env(safe-area-inset-*)`）・`100dvh`・640px 以下向けボトムナビゲーション / 簡易ミニプレイヤー / 2 列カードグリッド / フル幅サイドパネル CSS
- 完了: モバイル初回起動時の `lightweight_mode` デフォルト有効化（`settings.json` 未作成時）
- 今後: タッチ / スワイプ操作最適化（キュー操作・ミニプレイヤー拡大）

---

## 3. Android ビルド環境構築手順（Arch Linux 例）

現在の環境では Arch Linux パッケージの `rustc`/`cargo` と JDK 27 が入っていますが、Android ビルドには `rustup`・Android SDK/NDK・JDK 17 が推奨されます。

```sh
# 1. JDK 17（AGP 互換）
sudo pacman -S jdk17-openjdk
export JAVA_HOME=/usr/lib/jvm/java-17-openjdk

# 2. rustup と Android ターゲット
sudo pacman -S rustup
rustup default stable
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android

# 3. Tauri CLI v2
cargo install tauri-cli --version "^2.0.0"

# 4. Android SDK / NDK（Android Studio または cmdline-tools）
export ANDROID_HOME="$HOME/Android/Sdk"
export NDK_HOME="$ANDROID_HOME/ndk/<installed-version>"
sdkmanager "platform-tools" "platforms;android-35" "build-tools;35.0.0" "ndk;<installed-version>"

# 5. Android プロジェクト初期化 & デバッグビルド
cd crates/llm-tauri
cargo tauri android init

# NDK 30 / CMake 4+ / rquickjs-sys bindgen 用環境変数（aarch64）
export ANDROID_NDK_HOME="$NDK_HOME"
export ANDROID_NDK_ROOT="$NDK_HOME"
export CMAKE_TOOLCHAIN_FILE_aarch64_linux_android="$(pwd)/../../scripts/cmake/android-arm64.toolchain.cmake"
export CMAKE_GENERATOR="Ninja"
export CMAKE_POLICY_VERSION_MINIMUM=3.5
export BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android="--sysroot=$NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/sysroot -target aarch64-linux-android24"

cargo tauri android build --debug --apk --target aarch64
```
