package com.ayular.lunar_light_music

import android.app.Application
import android.appwidget.AppWidgetManager
import android.content.Intent
import android.os.Looper
import android.widget.TextView
import androidx.test.core.app.ApplicationProvider
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The app without any screen, as Android starts it for a button of the widget or the notification. Nothing here may help Compose along: no screen does, either. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-420dpi") // Another one than the other tests': their screens would have started what is looked for here.
class BackgroundTest {
    private val app: Application = ApplicationProvider.getApplicationContext()
    private fun pass() { shadowOf(Looper.getMainLooper()).idleFor(50, java.util.concurrent.TimeUnit.MILLISECONDS); Thread.sleep(10) }
    private fun until(what: String, ok: () -> Boolean) { val end = System.currentTimeMillis() + 20_000; while (!ok()) { if (System.currentTimeMillis() > end) fail(what); pass() } }
    private fun forget() { Core::class.java.getDeclaredField("one").apply { isAccessible = true }.set(null, null); NowPlaying::class.java.getDeclaredField("one").apply { isAccessible = true }.set(null, null) }
    private var made: Core? = null
    private fun core(): Core { forget(); return Core.of(app, Intent().putExtra("track", "paper")).also { made = it } }
    /** Work left lying in the main thread is lost between two tests, and Compose's dispatcher would wait for it forever. */
    @After fun rest() { made?.scope?.cancel(); repeat(10) { pass() } }

    @Test fun widgetFollowsWithoutAScreen() {
        val mgr = AppWidgetManager.getInstance(app); val id = shadowOf(mgr).createWidget(PlayerWidget::class.java, R.layout.widget_tall); val m = core().model
        fun title() = shadowOf(mgr).getViewFor(id).findViewById<TextView>(R.id.title).text.toString()
        until("the song is on the widget") { title() == "紙の月" }; m.next(); until("the next one") { m.track!!.title != "紙の月" && title() == m.track!!.title }
    }

    /** The notification outlives the app. */
    @Test fun notificationStartsTheApp() {
        forget(); val s = Robolectric.buildService(PlayService::class.java, Intent(app, PlayService::class.java).setAction(NowPlaying.TOGGLE)).create().startCommand(0, 1)
        assertNotNull("the player is there again", NowPlaying.one); assertNotNull("in front at once", shadowOf(s.get()).lastForegroundNotification)
    }

    @Test fun pausedAtTheEndStaysThere() {
        val core = core(); val m = core.model; until("length") { m.duration > 0 }; val t = m.track
        m.seekTo(m.duration); repeat(60) { pass() }; assertSame(t, m.track); assertFalse(m.playing)
        m.toggle(); until("goes on when asked to") { m.track !== t }
    }

    /** The place is kept while nobody looks, too. */
    @Test fun placeIsKeptWithoutAScreen() {
        val core = core(); val m = core.model; until("length") { m.duration > 0 }; m.seekTo(12.0); core.sound.seek(20.0); core.remember()
        assertEquals(20f, core.prefs.getFloat("lastAt", 0f), .5f)
        m.seekTo(m.duration); core.remember(); assertEquals("a song at its end starts over", 0f, core.prefs.getFloat("lastAt", 9f), 0f)
    }
}
