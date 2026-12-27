package com.ayular.lunar_light_music

import android.app.Application
import android.appwidget.AppWidgetManager
import android.content.Intent
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Looper
import android.widget.TextView
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performTouchInput
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w412dp-h915dp-420dpi")
class WidgetLifeTest {
    private val app: Application = ApplicationProvider.getApplicationContext()
    private fun until(what: String, ok: () -> Boolean) { val end = System.currentTimeMillis() + 20_000
        while (!ok()) { if (System.currentTimeMillis() > end) fail(what); Snapshot.sendApplyNotifications(); shadowOf(Looper.getMainLooper()).idleFor(50, java.util.concurrent.TimeUnit.MILLISECONDS); Thread.sleep(10) } }
    private fun core(): Core { Core::class.java.getDeclaredField("one").apply { isAccessible = true }.set(null, null); return Core.of(app, Intent().putExtra("track", "paper")) }

    @Test fun playsFromTheHomeScreen() {
        val mgr = AppWidgetManager.getInstance(app); val id = shadowOf(mgr).createWidget(PlayerWidget::class.java, R.layout.widget_tall)
        val core = core(); val m = core.model
        fun text(i: Int) = shadowOf(mgr).getViewFor(id).findViewById<TextView>(i).text.toString()
        fun says() = shadowOf(mgr).getViewFor(id).findViewById<android.view.View>(R.id.toggle).contentDescription
        until("the song is on the widget") { text(R.id.title) == "紙の月" }; assertEquals("Lunar Demo", text(R.id.artist)); assertEquals("再生", says())
        until("its picture is kept") { java.io.File(app.filesDir, "widget.jpg").exists() }
        fun press(what: String) = Robolectric.buildService(PlayService::class.java, Intent(app, PlayService::class.java).setAction(what).putExtra(PlayService.WIDGET, true)).create().startCommand(0, 1)
        val s = press(NowPlaying.TOGGLE); assertNotNull("in front at once", shadowOf(s.get()).lastForegroundNotification)
        until("plays") { m.playing && says() == "一時停止" }
        press(NowPlaying.NEXT); until("next song") { m.track!!.title != "紙の月" && text(R.id.title) == m.track!!.title }
        press(NowPlaying.TOGGLE); until("stops") { !m.playing && says() == "再生" }
    }

    @Test fun nothingIsDrawnWithoutAWidget() { val core = core(); until("cover") { core.model.cover != null }; repeat(20) { shadowOf(Looper.getMainLooper()).idleFor(50, java.util.concurrent.TimeUnit.MILLISECONDS) }; assertFalse(PlayerWidget.one!!.placed); assertFalse(java.io.File(app.filesDir, "widget.jpg").exists()) }

    @Test fun cardGoesToTheShareSheet() {
        val m = core().model; m.onCard(m.track!!); var i: Intent? = null
        until("share sheet") { i = shadowOf(app).nextStartedActivity ?: i; i != null }
        assertEquals(Intent.ACTION_CHOOSER, i!!.action); @Suppress("DEPRECATION") val send = i!!.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)!!; assertEquals("image/png", send.type)
        @Suppress("DEPRECATION") val uri = send.getParcelableExtra<Uri>(Intent.EXTRA_STREAM)!!; assertEquals(app.packageName + ".cards", uri.authority)
        val b = app.contentResolver.openInputStream(uri).use { BitmapFactory.decodeStream(it) }; assertEquals(1600, b.width)
    }
}

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w412dp-h915dp-420dpi")
class ShareMenuTest {
    @get:Rule val rule = createAndroidComposeRule<androidx.activity.ComponentActivity>()
    private fun tap(l: String) = rule.onNodeWithContentDescription(l).performTouchInput { click() }
    @Test fun offersBoth() { val s = Stage(rule); var card: Track? = null; s.m.onCard = { card = it }
        tap("その他の操作"); s.settle(); tap("共有"); s.settle(); s.shot("share-sheet"); rule.onNodeWithContentDescription("リンクを共有").fetchSemanticsNode(); tap("カードを共有"); s.settle(); assertSame(s.m.track, card) }
}
