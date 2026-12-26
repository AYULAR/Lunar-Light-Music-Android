package com.ayular.lunar_light_music

import android.Manifest
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.os.Build
import android.os.Bundle
import android.view.View
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.view.WindowInsetsControllerCompat
import java.lang.ref.WeakReference

class MainActivity : TauriActivity() {
  private var appWebView: WebView? = null

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    appWebView = webView
    webView.setBackgroundColor(themeColor())
    if (MediaBridge.lastHighRefreshRate) applyHighRefreshRate(true)
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    window.setBackgroundDrawable(ColorDrawable(themeColor()))
    super.onCreate(savedInstanceState)
    MediaBridge.activeActivity = WeakReference(this)
    setSystemBarAppearance(MediaBridge.lastLightBars)

    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        val wv = appWebView
        if (wv != null) {
          wv.evaluateJavascript("window.__llmAndroidBack ? window.__llmAndroidBack() : false") { result ->
            if (result != "true") {
              moveTaskToBack(true)
            }
          }
        } else {
          moveTaskToBack(true)
        }
      }
    })

    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
      if (ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS)
        != PackageManager.PERMISSION_GRANTED
      ) {
        window.decorView.postDelayed({
          if (!isFinishing && !isDestroyed) {
            ActivityCompat.requestPermissions(
              this,
              arrayOf(Manifest.permission.POST_NOTIFICATIONS),
              1001,
            )
          }
        }, 2500L)
      }
    }
  }

  override fun onDestroy() {
    if (MediaBridge.activeActivity?.get() === this) {
      MediaBridge.activeActivity = null
    }
    super.onDestroy()
  }

  /** Off clears the request, which leaves the rate to the system again. */
  fun applyHighRefreshRate(on: Boolean) {
    runOnUiThread {
      val target = if (on) highestRefreshRate() else 0f
      val attrs = window.attributes
      attrs.preferredRefreshRate = target
      window.attributes = attrs
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.VANILLA_ICE_CREAM) {
        appWebView?.requestedFrameRate =
          if (target > 0f) target else View.REQUESTED_FRAME_RATE_CATEGORY_DEFAULT
      }
    }
  }

  /** The fastest mode at the current resolution, or 0 when the display is unknown. */
  private fun highestRefreshRate(): Float {
    val screen = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
      display
    } else {
      @Suppress("DEPRECATION")
      windowManager.defaultDisplay
    } ?: return 0f
    val current = screen.mode
    return screen.supportedModes
      .filter { it.physicalWidth == current.physicalWidth && it.physicalHeight == current.physicalHeight }
      .maxOfOrNull { it.refreshRate } ?: 0f
  }

  private val look by lazy { getSharedPreferences("look", MODE_PRIVATE) }

  /** The page's own background, so that nothing else shows before its first frame. */
  private fun themeColor(): Int {
    val light = when (look.getString("theme", "dark")) {
      "light" -> true
      "system" -> resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK !=
        Configuration.UI_MODE_NIGHT_YES
      else -> false
    }
    return Color.parseColor(if (light) "#EFEDF6" else "#0D0C13")
  }

  /** Keeps the app's theme for the next start, which is drawn before any page is loaded. */
  fun rememberTheme(isLight: Boolean, followSystem: Boolean) {
    val theme = if (followSystem) "system" else if (isLight) "light" else "dark"
    runOnUiThread {
      look.edit().putString("theme", theme).apply()
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        splashScreen.setSplashScreenTheme(
          when (theme) {
            "light" -> R.style.Theme_llm_tauri_Light
            "dark" -> R.style.Theme_llm_tauri_Dark
            else -> R.style.Theme_llm_tauri
          }
        )
      }
      window.setBackgroundDrawable(ColorDrawable(themeColor()))
      appWebView?.setBackgroundColor(themeColor())
    }
  }

  fun setSystemBarAppearance(isLight: Boolean) {
    runOnUiThread {
      val controller = WindowInsetsControllerCompat(window, window.decorView)
      controller.isAppearanceLightStatusBars = isLight
      controller.isAppearanceLightNavigationBars = isLight
    }
  }
}
