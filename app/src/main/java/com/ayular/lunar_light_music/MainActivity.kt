package com.ayular.lunar_light_music

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.drawable.ColorDrawable
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.LaunchedEffect

class MainActivity : ComponentActivity() {
    private lateinit var core: Core
    private lateinit var model: PlayerModel
    private fun bars(light: Boolean) { val s = if (light) SystemBarStyle.light(0, 0) else SystemBarStyle.dark(0); enableEdgeToEdge(s, s); window.isNavigationBarContrastEnforced = false }

    /** The phone shows its starting screen before the app runs, so it is told now how the next one should look. */
    private fun lastTheme(theme: String) {
        if (Build.VERSION.SDK_INT >= 31) splashScreen.setSplashScreenTheme(when (theme) { "light" -> R.style.Theme_Lunar_Light; "system" -> android.content.res.Resources.ID_NULL; else -> R.style.Theme_Lunar_Dark })
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        core = Core.of(this, intent); model = core.model; val set = core.set; val browse = core.browse; val i = intent
        core.rate = { rate() }; rate(); lastTheme(set.text("theme"))
        // As in the current app: asked for once it has settled.
        if (Build.VERSION.SDK_INT >= 33 && !core.demo && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED)
            window.decorView.postDelayed({ if (!isFinishing && !isDestroyed) requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1001) }, 2500)
        // Before the first picture, so that no grey strip shows behind the clock.
        val night = resources.configuration.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK == android.content.res.Configuration.UI_MODE_NIGHT_YES
        bars(set.text("theme").let { it == "light" || it == "system" && !night })
        // From Android 17 on the way through one's own network has to be allowed. Without it the connection goes through a relay.
        model.computer?.near = { if (Build.VERSION.SDK_INT >= 37 && checkSelfPermission("android.permission.ACCESS_LOCAL_NETWORK") != PackageManager.PERMISSION_GRANTED) requestPermissions(arrayOf("android.permission.ACCESS_LOCAL_NETWORK"), 1002) }
        val barsHost = android.widget.FrameLayout(this)
        setContent {
            val light = when (set.text("theme")) { "light" -> true; "system" -> isSystemInDarkTheme().not(); else -> false }
            val covered = model.backdrop != null // Then the page paints every pixel, and a background below it would only be painted for nothing.
            LaunchedEffect(light, covered) { bars(light); window.setBackgroundDrawable(if (covered) null else ColorDrawable(if (light) 0xFFEFEDF6.toInt() else 0xFF0D0C13.toInt())) }
            LaunchedEffect(set.text("theme")) { lastTheme(set.text("theme")) }
            LunarApp(model, light, i.getBooleanExtra("expanded", set.text("startView") == "player" && model.track != null), onShare = { title, text ->
                startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text).putExtra(Intent.EXTRA_SUBJECT, title), null))
            }, browse = browse, barsHost = barsHost, stats = core.stats, splash = core.splash, onSplash = { core.splash = false })
        }
        if (savedInstanceState == null && i.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY == 0) core.arrive(i)
        addContentView(barsHost, android.view.ViewGroup.LayoutParams(-1, -1))
    }

    override fun onNewIntent(intent: Intent) { super.onNewIntent(intent); core.arrive(intent) }

    /** The highest refresh rate the screen has at its present size, when asked for. */
    private fun rate() {
        @Suppress("DEPRECATION") val d = windowManager.defaultDisplay
        val now = d?.mode ?: return
        val id = if (model.set.on("highRefreshRate")) d.supportedModes.filter { it.physicalWidth == now.physicalWidth && it.physicalHeight == now.physicalHeight }.maxByOrNull { it.refreshRate }?.modeId ?: 0 else 0
        if (window.attributes.preferredDisplayModeId != id) window.attributes = window.attributes.apply { preferredDisplayModeId = id }
    }

    override fun onStart() { super.onStart(); model.visible = true; model.computer?.appear(); model.updates?.back(); model.viz.setShown(shownBefore) }
    private var shownBefore = false
    /** While the computer plays, the volume keys are for it. */
    override fun dispatchKeyEvent(e: android.view.KeyEvent): Boolean {
        val by = when (e.keyCode) { android.view.KeyEvent.KEYCODE_VOLUME_UP -> 1; android.view.KeyEvent.KEYCODE_VOLUME_DOWN -> -1; else -> 0 }
        if (by != 0 && model.far != null) { if (e.action == android.view.KeyEvent.ACTION_DOWN) model.computer?.nudge(by); return true }
        return super.dispatchKeyEvent(e)
    }
    override fun onStop() { super.onStop(); core.remember(); model.visible = false; model.computer?.vanish(); shownBefore = model.expanded; model.viz.setShown(false) }
    override fun onDestroy() { core.rate = {}; model.computer?.near = {}; super.onDestroy() }
}
