package com.ayular.lunar_light_music

import android.content.Context
import android.content.Intent
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Handler
import android.os.Looper
import android.webkit.CookieManager
import androidx.core.content.ContextCompat

object MediaBridge {
  @JvmStatic
  external fun nativeMediaAction(action: String)

  @JvmStatic
  external fun nativeLoginCookies(cookieHeader: String)

  @Volatile
  var activeService: MediaPlaybackService? = null

  @Volatile
  var activeActivity: java.lang.ref.WeakReference<MainActivity>? = null

  @Volatile
  var lastLightBars: Boolean = false

  @Volatile
  var lastHighRefreshRate: Boolean = false

  @JvmStatic
  fun setHighRefreshRate(on: Boolean) {
    lastHighRefreshRate = on
    activeActivity?.get()?.applyHighRefreshRate(on)
  }

  @JvmStatic
  fun setSystemBarAppearance(isLight: Boolean, followSystem: Boolean) {
    lastLightBars = isLight
    activeActivity?.get()?.let {
      it.setSystemBarAppearance(isLight)
      it.rememberTheme(isLight, followSystem)
    }
  }

  fun safeAction(action: String) {
    try {
      nativeMediaAction(action)
    } catch (_: Throwable) {
      // Ignore if native library or callback state is unavailable.
    }
  }

  fun safeLoginCookies(cookieHeader: String) {
    try {
      nativeLoginCookies(cookieHeader)
    } catch (_: Throwable) {
      // Ignore if native library or callback state is unavailable.
    }
  }

  @JvmStatic
  fun openLoginActivity(context: Context) {
    val intent = Intent(context, LoginActivity::class.java).apply {
      addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    }
    context.startActivity(intent)
  }

  /** Opens the system share sheet for a link. */
  @JvmStatic
  fun shareLink(context: Context, url: String, title: String) {
    val send = Intent(Intent.ACTION_SEND).apply {
      type = "text/plain"
      putExtra(Intent.EXTRA_TEXT, url)
      if (title.isNotEmpty()) {
        putExtra(Intent.EXTRA_TITLE, title)
        putExtra(Intent.EXTRA_SUBJECT, title)
      }
    }
    val chooser = Intent.createChooser(send, null)
    val activity = activeActivity?.get()
    if (activity != null) {
      activity.startActivity(chooser)
    } else {
      context.startActivity(chooser.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }
  }

  /** 0: offline, 1: mobile data (also under a VPN), 2: anything else. */
  @JvmStatic
  fun networkKind(context: Context): Int {
    return try {
      val cm = context.getSystemService(ConnectivityManager::class.java) ?: return 2
      val caps = cm.getNetworkCapabilities(cm.activeNetwork) ?: return 0
      when {
        caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> 2
        caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> 1
        else -> 2
      }
    } catch (_: Throwable) {
      2
    }
  }

  /** Only the login screen puts cookies there; the app's own page has none. */
  @JvmStatic
  fun clearLoginCookies() {
    Handler(Looper.getMainLooper()).post {
      val cm = CookieManager.getInstance()
      cm.removeAllCookies { cm.flush() }
    }
  }

  @JvmStatic
  fun readLoginCookies(): String {
    val cm = CookieManager.getInstance()
    cm.flush()
    val merged = LinkedHashMap<String, String>()
    for (url in listOf("https://music.youtube.com/", "https://www.youtube.com/")) {
      val raw = cm.getCookie(url) ?: continue
      for (part in raw.split(";")) {
        val trimmed = part.trim()
        val eq = trimmed.indexOf('=')
        if (eq > 0) {
          val name = trimmed.substring(0, eq).trim()
          val value = trimmed.substring(eq + 1).trim()
          if (name.isNotEmpty() && !merged.containsKey(name)) {
            merged[name] = value
          }
        }
      }
    }
    return merged.entries.joinToString("; ") { "${it.key}=${it.value}" }
  }

  @JvmStatic
  fun syncPlayback(
    context: Context,
    title: String,
    artist: String,
    album: String,
    thumbnailUrl: String,
    statusCode: Int,
    positionMs: Long,
    durationMs: Long,
  ) {
    val service = activeService
    if (service != null) {
      if (statusCode == 0 && title.isEmpty()) {
        service.stopPlaybackService()
      } else {
        service.updateState(title, artist, album, thumbnailUrl, statusCode, positionMs, durationMs)
      }
      return
    }

    if ((statusCode == MediaPlaybackService.STATUS_PLAYING || statusCode == MediaPlaybackService.STATUS_PAUSED) && title.isNotEmpty()) {
      val appCtx = context.applicationContext ?: context
      val intent = Intent(appCtx, MediaPlaybackService::class.java).apply {
        putExtra(MediaPlaybackService.EXTRA_TITLE, title)
        putExtra(MediaPlaybackService.EXTRA_ARTIST, artist)
        putExtra(MediaPlaybackService.EXTRA_ALBUM, album)
        putExtra(MediaPlaybackService.EXTRA_THUMBNAIL_URL, thumbnailUrl)
        putExtra(MediaPlaybackService.EXTRA_STATUS_CODE, statusCode)
        putExtra(MediaPlaybackService.EXTRA_POSITION_MS, positionMs)
        putExtra(MediaPlaybackService.EXTRA_DURATION_MS, durationMs)
      }
      try {
        if (statusCode == MediaPlaybackService.STATUS_PLAYING) {
          ContextCompat.startForegroundService(appCtx, intent)
        } else {
          appCtx.startService(intent)
        }
      } catch (_: Throwable) {
        // Ignore background service launch restrictions.
      }
    }
  }
}
