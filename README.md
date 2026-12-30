<p align="center">
  <img src="docs/icon.png" alt="Lunar Light Music icon" width="112" height="112">
</p>

<h1 align="center">Lunar Light Music for Android</h1>

<p align="center">
  Unofficial YouTube Music client for Android, built with <strong>Kotlin (Jetpack Compose) + Rust</strong>.
</p>

<p align="center">
  <a href="https://github.com/AYULAR/Lunar-Light-Music-Android/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/AYULAR/Lunar-Light-Music-Android?style=flat-square"></a>
  <img alt="License: GPL-3.0 (app) / MIT (source)" src="https://img.shields.io/badge/license-GPL--3.0%20(app)%20%2F%20MIT%20(source)-blue?style=flat-square">
  <img alt="Platform: Android 10+ (arm64)" src="https://img.shields.io/badge/platform-Android%2010%2B%20(arm64)-lightgrey?style=flat-square">
  <img alt="Built with Kotlin + Rust" src="https://img.shields.io/badge/built%20with-Kotlin%20%2B%20Rust-orange?style=flat-square">
</p>

<p align="center">
  <a href="https://ayular.github.io/Lunar-Light-Music/"><strong>The desktop app / PC版の紹介ページ</strong></a>
</p>

<p align="center">
  <a href="#english">English</a> | <a href="#ja">日本語</a>
</p>

> **Unofficial project.** Not affiliated with Google or YouTube.
> All artwork and metadata belong to their respective owners.

---

<a id="english"></a>

## English

This is the Android port of [Lunar Light Music](https://github.com/AYULAR/Lunar-Light-Music), the desktop client for Windows / macOS / Linux. It keeps the desktop app's look and shares its Rust code for YouTube Music, statistics and Last.fm. The screens and the player are native Android code since v0.3.0; versions up to v0.2.12 showed the desktop app's web page in a WebView.

### Screenshots

| | Player | Home | Queue | Playlist |
| --- | --- | --- | --- | --- |
| Dark | <img src="docs/screenshots/dark-player.webp" alt="Player (Dark)" width="180"> | <img src="docs/screenshots/dark-home.webp" alt="Home (Dark)" width="180"> | <img src="docs/screenshots/dark-queue.webp" alt="Queue (Dark)" width="180"> | <img src="docs/screenshots/dark-playlist.webp" alt="Playlist (Dark)" width="180"> |
| Light | <img src="docs/screenshots/light-player.webp" alt="Player (Light)" width="180"> | <img src="docs/screenshots/light-home.webp" alt="Home (Light)" width="180"> | <img src="docs/screenshots/light-queue.webp" alt="Queue (Light)" width="180"> | <img src="docs/screenshots/light-playlist.webp" alt="Playlist (Light)" width="180"> |

### Download

Get the APK from [GitHub Releases](https://github.com/AYULAR/Lunar-Light-Music-Android/releases).

| Platform | Asset |
| --- | --- |
| Android 10 or later (arm64) | `*-android-arm64.apk` |

> Android asks for permission to install apps from your browser or file manager the first time.
> To update, install the newer APK over the current one. The app tells you in Settings when a new version is out.
> You can sign in to YouTube Music from the settings page; playback also works without signing in.
> Share a song, playlist or artist from YouTube or YouTube Music with this app to open it here.
> v0.3.0 and later do not take over the settings, statistics and login of v0.2.12 and earlier.

### Differences from the desktop version

- Audio streams are resolved in pure Rust (`rustypipe`), so `yt-dlp` and `ffmpeg` are not bundled.
- Songs, albums and playlists can be saved inside the app and played without a connection.
- Downloads as files, Discord Rich Presence, the local HTTP API, mini window and global shortcuts are desktop only.

### Build from source

Requires `rustup` with the `aarch64-linux-android` target, CMake, Python 3, JDK 17, and the Android SDK and NDK.

```sh
./scripts/build-rust.sh           # the Rust part
./gradlew :app:assembleDebug      # debug APK
```

Release APKs are built and signed on the maintainer's machine with `scripts/release-android.sh`.

### Development

```sh
cargo test --workspace            # Rust unit tests
./gradlew :app:testDebugUnitTest  # screen and player tests, without a phone
```

---

<a id="ja"></a>

## 日本語

Windows / macOS / Linux 向けデスクトップクライアント [Lunar Light Music](https://github.com/AYULAR/Lunar-Light-Music) の Android 版です。見た目はデスクトップ版にそろえ、YouTube Music との通信、統計、Last.fm の Rust コードを共有しています。画面と再生は v0.3.0 から Android ネイティブです（v0.2.12 までは WebView でデスクトップ版の画面を表示していました）。

### スクリーンショット

| | 拡大プレイヤー | ホーム | キュー | プレイリスト |
| --- | --- | --- | --- | --- |
| ダーク | <img src="docs/screenshots/dark-player.webp" alt="拡大プレイヤー (ダーク)" width="180"> | <img src="docs/screenshots/dark-home.webp" alt="ホーム (ダーク)" width="180"> | <img src="docs/screenshots/dark-queue.webp" alt="キュー (ダーク)" width="180"> | <img src="docs/screenshots/dark-playlist.webp" alt="プレイリスト (ダーク)" width="180"> |
| ライト | <img src="docs/screenshots/light-player.webp" alt="拡大プレイヤー (ライト)" width="180"> | <img src="docs/screenshots/light-home.webp" alt="ホーム (ライト)" width="180"> | <img src="docs/screenshots/light-queue.webp" alt="キュー (ライト)" width="180"> | <img src="docs/screenshots/light-playlist.webp" alt="プレイリスト (ライト)" width="180"> |

### ダウンロード

APK は [GitHub Releases](https://github.com/AYULAR/Lunar-Light-Music-Android/releases) から入手できます。

| プラットフォーム | 配布ファイル |
| --- | --- |
| Android 10 以降（arm64） | `*-android-arm64.apk` |

> 初回は、ブラウザやファイルアプリからのインストールを許可するか確認されます。
> 更新するときは、新しい APK をそのまま上書きインストールしてください。新しいバージョンが出ると、設定画面に表示されます。
> 設定ページから YouTube Music にログインできます（未ログインのまま再生も可能です）。
> YouTube や YouTube Music の「共有」からこのアプリを選ぶと、曲、プレイリスト、アーティストをここで開けます。
> v0.3.0 以降は、v0.2.12 以前の設定、統計、ログインを引き継ぎません。

### デスクトップ版との違い

- 音声ストリームの取得は Pure Rust（`rustypipe`）で行うため、`yt-dlp` と `ffmpeg` は同梱していません。
- 曲、アルバム、プレイリストをアプリの中に保存し、通信なしで再生できます。
- ファイルとしてのダウンロード、Discord Rich Presence、ローカル HTTP API、ミニウィンドウ、グローバルショートカットはデスクトップ版のみの機能です。

### ソースからビルド

`rustup`（`aarch64-linux-android` ターゲット）、CMake、Python 3、JDK 17、Android SDK / NDK が必要です。

```sh
./scripts/build-rust.sh           # Rust の部分
./gradlew :app:assembleDebug      # デバッグ版 APK
```

配布用の APK は、開発者の PC で `scripts/release-android.sh` を使ってビルド・署名しています。

### 開発

```sh
cargo test --workspace            # Rust ユニットテスト
./gradlew :app:testDebugUnitTest  # 画面と再生のテスト（スマートフォン不要）
```

---

## ライセンス / License

自作のソースコードは [MIT License](./LICENSE) です。配布するアプリは GPL-3.0 の [rustypipe](https://codeberg.org/ThetaDev/rustypipe) を組み込んでいるため、アプリ全体を [GNU General Public License v3.0](./LICENSE-GPL-3.0) の条件で配布します。

Our own source code is under the [MIT License](./LICENSE). The distributed app includes [rustypipe](https://codeberg.org/ThetaDev/rustypipe) (GPL-3.0), so the app as a whole is distributed under the [GNU General Public License v3.0](./LICENSE-GPL-3.0).

使っているライブラリのライセンスは [licenses.txt](./app/src/main/assets/licenses.txt) にあり、アプリの設定からも読めます。/ The licenses of the libraries are in [licenses.txt](./app/src/main/assets/licenses.txt) and in the app's settings.

## 免責事項 / Disclaimer

本ソフトウェアは非公式のサードパーティ製クライアントであり、Google LLC または YouTube / YouTube Music とは一切関係ありません。This is an unofficial third-party client and is not affiliated with, endorsed by, or connected to Google LLC or YouTube Music.
