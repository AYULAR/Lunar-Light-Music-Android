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

    /** The media controls of a closed app: play goes on with the last song. */
    @Test fun mediaControlsStartTheApp() {
        forget(); app.getSharedPreferences("lunar", 0).edit().putString("last", "demo-paper").putFloat("lastAt", 20f).commit()
        val s = NowPlaying.session(app); assertNull("nothing is started for the question alone", NowPlaying.one)
        val asked = NowPlaying::class.java.declaredClasses.first { it.simpleName == "Asked" }.getDeclaredConstructor(android.content.Context::class.java).apply { isAccessible = true }.newInstance(app) as android.media.session.MediaSession.Callback
        Intent().let { made = Core.of(app, it.putExtra("demo", true)) }; val m = made!!.model; asked.onPlay()
        until("the last song plays") { m.playing && m.track?.id == "demo-paper" }; assertTrue(made!!.sound.positionSec >= 19); assertSame(s, NowPlaying.session(app)); asked.onPause(); assertFalse(m.playing)
    }
    /** A notification that outlives the app has a dead button. */
    @Test fun pausedNotificationIsPutAway() {
        val core = core(); val m = core.model; val notes = shadowOf(app.getSystemService(android.app.NotificationManager::class.java)); fun there() = notes.getNotification(NowPlaying.ID) != null || PlayService.on?.let { shadowOf(it).lastForegroundNotification != null && !shadowOf(it).isForegroundStopped } == true
        val s = Robolectric.buildService(PlayService::class.java, Intent(app, PlayService::class.java)).create(); fun wait(min: Long) = shadowOf(Looper.getMainLooper()).idleFor(min, java.util.concurrent.TimeUnit.MINUTES)
        m.toggle(); until("plays") { m.reallyPlaying }; until("shown") { NowPlaying.one!!.current() != null }; s.startCommand(0, 1)
        s.get().onTaskRemoved(null); assertTrue("music goes on", there()); m.toggle(); assertFalse(m.playing); until("paused") { !NowPlaying.one!!.going }
        repeat(5) { pass() }; assertTrue("stays for a while", there()); assertFalse(shadowOf(s.get()).isStoppedBySelf)
        s.get().onTaskRemoved(null); assertFalse("swiped away", there()); assertTrue(shadowOf(s.get()).isStoppedBySelf)
        m.toggle(); until("plays again") { NowPlaying.one!!.going }; assertFalse(NowPlaying.one!!.away); m.toggle(); until("paused again") { !NowPlaying.one!!.going }; repeat(5) { pass() }
        wait(5); assertFalse(NowPlaying.one!!.away); wait(6); assertTrue("after a while", NowPlaying.one!!.away); assertNull(notes.getNotification(NowPlaying.ID))
    }
    @Test fun onlyAndroidLearnsTheLastSong() {
        forget(); val p = app.getSharedPreferences("lunar", 0); val r = Robolectric.buildService(Recent::class.java).create().get(); val pm = shadowOf(app.packageManager)
        fun ask(who: String, uid: Int, recent: Boolean = true) = r.onGetRoot(who, uid, android.os.Bundle().apply { if (recent) putBoolean(android.service.media.MediaBrowserService.BrowserRoot.EXTRA_RECENT, true) })
        fun there(name: String, uid: Int, key: String) { pm.installPackage(android.content.pm.PackageInfo().apply { packageName = name; @Suppress("DEPRECATION") signatures = arrayOf(android.content.pm.Signature(key)); applicationInfo = android.content.pm.ApplicationInfo().apply { packageName = name; this.uid = uid } }); pm.setPackagesForUid(uid, name) }
        there("android", 1000, "aa"); there("com.android.systemui", 10100, "aa"); there("some.other", 10200, "bb")
        assertNull("nothing was heard", ask("com.android.systemui", 10100))
        p.edit().putString("lastInfo", "{id:'abcdefghijk',title:'曲',artistName:'歌手',thumbnail:''}").commit()
        assertNotNull(ask("com.android.systemui", 10100)); assertNull(ask("com.android.systemui", 10100, false)); assertNull(ask("some.other", 10200)); assertNull("a borrowed name", ask("com.android.systemui", 10200))
        assertEquals("曲", Recent.last(app)!!.title); assertNull(NowPlaying.one)
        p.edit().putString("settings", "{resumePlayback:false}").commit(); assertNull("switched off", ask("com.android.systemui", 10100))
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
