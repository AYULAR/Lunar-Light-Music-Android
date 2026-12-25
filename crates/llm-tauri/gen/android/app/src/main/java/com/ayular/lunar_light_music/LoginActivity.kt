package com.ayular.lunar_light_music

import android.annotation.SuppressLint
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.util.TypedValue
import android.view.Gravity
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class LoginActivity : ComponentActivity() {
  private lateinit var webView: WebView
  private var finishedWithCookies = false

  @SuppressLint("SetJavaScriptEnabled")
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)

    val root = LinearLayout(this).apply {
      orientation = LinearLayout.VERTICAL
      setBackgroundColor(Color.parseColor("#0D0C14"))
      layoutParams = ViewGroup.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        ViewGroup.LayoutParams.MATCH_PARENT,
      )
    }

    val header = LinearLayout(this).apply {
      orientation = LinearLayout.HORIZONTAL
      gravity = Gravity.CENTER_VERTICAL
      setBackgroundColor(Color.parseColor("#141320"))
      setPadding(dp(14), dp(10), dp(10), dp(10))
      layoutParams = LinearLayout.LayoutParams(
        LinearLayout.LayoutParams.MATCH_PARENT,
        LinearLayout.LayoutParams.WRAP_CONTENT,
      )
    }

    ViewCompat.setOnApplyWindowInsetsListener(header) { v, insets ->
      val top = insets.getInsets(WindowInsetsCompat.Type.statusBars()).top
      v.setPadding(dp(14), top + dp(10), dp(10), dp(10))
      insets
    }

    val titleView = TextView(this).apply {
      text = "YouTube Music ログイン"
      setTextColor(Color.parseColor("#F1EFFA"))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
      layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
    }

    val syncBtn = makePillButton("同期して閉じる", filled = true).apply {
      setOnClickListener {
        val headerCookies = MediaBridge.readLoginCookies()
        if (headerCookies.isNotEmpty()) {
          finishedWithCookies = true
          MediaBridge.safeLoginCookies(headerCookies)
        }
        finish()
      }
    }

    val closeBtn = makePillButton("閉じる", filled = false).apply {
      setOnClickListener { finish() }
    }

    header.addView(titleView)
    header.addView(syncBtn, LinearLayout.LayoutParams(
      LinearLayout.LayoutParams.WRAP_CONTENT,
      LinearLayout.LayoutParams.WRAP_CONTENT,
    ).apply { marginEnd = dp(8) })
    header.addView(closeBtn)

    webView = WebView(this).apply {
      layoutParams = LinearLayout.LayoutParams(
        LinearLayout.LayoutParams.MATCH_PARENT,
        0,
        1f,
      )
      setBackgroundColor(Color.parseColor("#0D0C14"))
      settings.javaScriptEnabled = true
      settings.domStorageEnabled = true
      @Suppress("DEPRECATION")
      settings.databaseEnabled = true
      settings.setSupportMultipleWindows(false)
      val ua = settings.userAgentString
      if (ua.contains("; wv)")) {
        settings.userAgentString = ua.replace("; wv)", ")")
      }
      webChromeClient = WebChromeClient()
      webViewClient = object : WebViewClient() {
        override fun shouldOverrideUrlLoading(
          view: WebView?,
          request: WebResourceRequest?,
        ): Boolean = false

        override fun onPageFinished(view: WebView?, url: String?) {
          super.onPageFinished(view, url)
          if (finishedWithCookies) return
          val cookies = MediaBridge.readLoginCookies()
          if (hasSapisid(cookies)) {
            finishedWithCookies = true
            MediaBridge.safeLoginCookies(cookies)
            finish()
          }
        }
      }
    }

    val cookieManager = CookieManager.getInstance()
    cookieManager.setAcceptCookie(true)
    cookieManager.setAcceptThirdPartyCookies(webView, true)

    root.addView(header)
    root.addView(webView)
    setContentView(root)

    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        if (webView.canGoBack()) {
          webView.goBack()
        } else {
          finish()
        }
      }
    })

    webView.loadUrl("https://music.youtube.com/")
  }

  private fun hasSapisid(cookieHeader: String): Boolean {
    return cookieHeader.contains("SAPISID=") ||
      cookieHeader.contains("__Secure-1PAPISID=") ||
      cookieHeader.contains("__Secure-3PAPISID=")
  }

  private fun makePillButton(label: String, filled: Boolean): TextView {
    val bg = GradientDrawable().apply {
      cornerRadius = dp(999).toFloat()
      if (filled) {
        setColor(Color.parseColor("#6D5CE7"))
      } else {
        setColor(Color.parseColor("#242235"))
        setStroke(dp(1), Color.parseColor("#3B3852"))
      }
    }
    return TextView(this).apply {
      text = label
      setTextColor(Color.parseColor("#F5F4FC"))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
      background = bg
      setPadding(dp(12), dp(6), dp(12), dp(6))
    }
  }

  private fun dp(value: Int): Int {
    return TypedValue.applyDimension(
      TypedValue.COMPLEX_UNIT_DIP,
      value.toFloat(),
      resources.displayMetrics,
    ).toInt()
  }

  override fun onDestroy() {
    if (::webView.isInitialized) {
      webView.destroy()
    }
    super.onDestroy()
  }
}
