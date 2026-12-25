package com.ayular.lunar_light_music

import android.app.Application
import androidx.annotation.OptIn
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewStartUpConfig
import java.util.concurrent.Executor

/**
 * Starts loading the two slowest parts of a cold start, the WebView engine and the
 * Rust library, on background threads while the system is still creating the activity.
 * Whoever needs them first simply waits for the rest of the load.
 */
class LunarApplication : Application() {
  @OptIn(WebViewCompat.ExperimentalAsyncStartUp::class)
  override fun onCreate() {
    super.onCreate()
    Thread({ runCatching { System.loadLibrary("llm_tauri_lib") } }, "llm-preload").start()
    runCatching {
      val background = Executor { task -> Thread(task, "webview-preload").start() }
      val config = WebViewStartUpConfig.Builder(background)
        .setShouldRunUiThreadStartUpTasks(true)
        .build()
      WebViewCompat.startUpWebView(this, config) {}
    }
  }
}
