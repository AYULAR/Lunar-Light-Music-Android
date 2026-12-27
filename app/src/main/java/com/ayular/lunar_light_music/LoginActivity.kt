package com.ayular.lunar_light_music

import android.annotation.SuppressLint
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.util.TypedValue
import android.view.Gravity
import android.webkit.CookieManager
import android.webkit.WebChromeClient
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

/** YouTube Music's own page, where the person signs in. The app only reads the cookies it leaves. */
class LoginActivity : ComponentActivity() {
    private lateinit var web: WebView
    private var done = false
    private fun dp(v: Float) = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v, resources.displayMetrics).toInt()
    private fun finishWith(c: String) { if (c.isNotEmpty()) { done = true; onCookies(c) }; finish() }

    private fun pill(label: String, filled: Boolean, tap: () -> Unit) = TextView(this).apply {
        text = label; setTextColor(Color.parseColor("#F5F4FC")); setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f); setPadding(dp(12f), dp(6f), dp(12f), dp(6f))
        background = GradientDrawable().apply { cornerRadius = dp(999f).toFloat(); if (filled) setColor(Color.parseColor("#6D5CE7")) else { setColor(Color.parseColor("#242235")); setStroke(dp(1f), Color.parseColor("#3B3852")) } }
        setOnClickListener { tap() }
    }

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState); enableEdgeToEdge(androidx.activity.SystemBarStyle.dark(0), androidx.activity.SystemBarStyle.dark(0))
        web = WebView(this).apply {
            setBackgroundColor(Color.parseColor("#0D0C14"))
            settings.javaScriptEnabled = true; settings.domStorageEnabled = true; settings.setSupportMultipleWindows(false)
            settings.userAgentString = settings.userAgentString.replace("; wv)", ")")
            webChromeClient = WebChromeClient()
            webViewClient = object : WebViewClient() {
                override fun onPageFinished(view: WebView?, url: String?) { val c = cookies(); if (!done && signedIn(c)) finishWith(c) }
            }
        }
        CookieManager.getInstance().apply { setAcceptCookie(true); setAcceptThirdPartyCookies(web, true) }
        val head = LinearLayout(this).apply {
            gravity = Gravity.CENTER_VERTICAL; setPadding(dp(14f), dp(10f), dp(10f), dp(10f)); setBackgroundColor(Color.parseColor("#141320"))
            addView(TextView(context).apply { text = "YouTube Music ログイン"; setTextColor(Color.parseColor("#F1EFFA")); setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f) }, LinearLayout.LayoutParams(0, -2, 1f))
            addView(pill("同期して閉じる", true) { finishWith(cookies()) }, LinearLayout.LayoutParams(-2, -2).apply { marginEnd = dp(8f) })
            addView(pill("閉じる", false) { finish() })
        }
        val root = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setBackgroundColor(Color.parseColor("#0D0C14")); addView(head, LinearLayout.LayoutParams(-1, -2)); addView(web, LinearLayout.LayoutParams(-1, 0, 1f)) }
        // The keyboard may not lie over the page's fields.
        ViewCompat.setOnApplyWindowInsetsListener(root) { v, i ->
            head.setPadding(dp(14f), i.getInsets(WindowInsetsCompat.Type.statusBars()).top + dp(10f), dp(10f), dp(10f))
            v.setPadding(0, 0, 0, i.getInsets(WindowInsetsCompat.Type.ime() or WindowInsetsCompat.Type.navigationBars()).bottom); i
        }
        setContentView(root)
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) { override fun handleOnBackPressed() { if (web.canGoBack()) web.goBack() else finish() } })
        web.loadUrl("https://music.youtube.com/")
    }
    override fun onDestroy() { web.destroy(); super.onDestroy() }

    companion object {
        var onCookies: (String) -> Unit = {}
        fun signedIn(c: String) = "SAPISID=" in c || "__Secure-1PAPISID=" in c || "__Secure-3PAPISID=" in c
        fun cookies(): String {
            val m = CookieManager.getInstance(); m.flush(); val all = LinkedHashMap<String, String>()
            for (u in listOf("https://music.youtube.com/", "https://www.youtube.com/")) for (p in m.getCookie(u).orEmpty().split(";")) {
                val at = p.indexOf('='); if (at > 0) p.take(at).trim().let { if (it.isNotEmpty()) all.putIfAbsent(it, p.drop(at + 1).trim()) }
            }
            return all.entries.joinToString("; ") { "${it.key}=${it.value}" }
        }
        fun forget() { CookieManager.getInstance().apply { removeAllCookies(null); flush() }; android.webkit.WebStorage.getInstance().deleteAllData() }
    }
}
