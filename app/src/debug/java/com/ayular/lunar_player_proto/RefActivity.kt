package com.ayular.lunar_light_music

import android.os.Bundle
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge

/** The current app's frontend with stand-in data, in this phone's own WebView; tools/reference drives it. */
class RefActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val s = if (intent.getBooleanExtra("light", false)) SystemBarStyle.light(0, 0) else SystemBarStyle.dark(0)
        enableEdgeToEdge(s, s); window.isNavigationBarContrastEnforced = false
        WebView.setWebContentsDebuggingEnabled(true)
        setContentView(WebView(this).apply { settings.javaScriptEnabled = true; settings.domStorageEnabled = true; isVerticalScrollBarEnabled = false; loadUrl("about:blank") })
    }
}
