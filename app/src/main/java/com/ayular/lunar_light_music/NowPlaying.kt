package com.ayular.lunar_light_music

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.drawable.Icon
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.IBinder
import androidx.compose.runtime.snapshotFlow
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** The song on the lock screen, in the notifications and for headset buttons. */
class NowPlaying(private val app: Context, private val core: Core) {
    private val m = core.model
    private val notes = app.getSystemService(NotificationManager::class.java)
    private val session = session(app)
    private data class Shown(val track: Track?, val playing: Boolean, val loading: Boolean, val length: Double, val speed: Float, val cover: Cover?, val far: Boolean = false)
    private var now = Shown(null, false, false, 0.0, 1f, null); private var note: Notification? = null; private var told: Shown? = null
    private var rest: Job? = null; var away = false; private set

    init {
        one = this
        notes.createNotificationChannel(NotificationChannel(CHANNEL, "再生の操作", NotificationManager.IMPORTANCE_LOW).apply { setShowBadge(false); setSound(null, null); enableVibration(false) })
        core.sound.onJump = { state() }
        core.scope.launch { snapshotFlow { Shown(m.track, m.reallyPlaying, m.playing && !m.reallyPlaying, m.duration, m.speed, m.cover, m.far != null) }.collect { now = it; if (it.track != null) show(it) } }
    }
    private fun play(on: Boolean) { if (m.far != null) { if (on) m.computer?.stay(); return }; if (on) { if (!m.playing || core.sound.held) m.toggle() } else if (m.playing && !core.sound.held) m.toggle() else m.pause() }
    fun act(what: String) { when (what) { PREV -> m.prev(); NEXT -> m.next(); TOGGLE -> play(!m.playing) } }

    private fun state() {
        val s = now
        session.setPlaybackState(PlaybackState.Builder().setActions(PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_PLAY_PAUSE or PlaybackState.ACTION_SKIP_TO_NEXT or PlaybackState.ACTION_SKIP_TO_PREVIOUS or PlaybackState.ACTION_STOP or PlaybackState.ACTION_SEEK_TO)
            .setState(if (s.playing) PlaybackState.STATE_PLAYING else if (s.loading) PlaybackState.STATE_BUFFERING else PlaybackState.STATE_PAUSED, (core.sound.positionSec * 1000).toLong(), if (s.playing) s.speed else 0f).build())
    }

    private fun show(s: Shown) {
        val t = s.track!!
        // Nothing is heard here: the phone's own controls would steer nothing.
        if (s.far) { if (session.isActive) { session.isActive = false; putAway() }; told = null; now = s.copy(playing = false, loading = false); return }
        if (!session.isActive) { if (!s.playing && !s.loading) return; session.isActive = true } // A song that only waits from last time needs no notification.
        val before = told; told = s
        if (before != null && before.track !== t) core.remember()
        state()
        if (before?.track !== t || before.cover !== s.cover || before.length != s.length) session.setMetadata(MediaMetadata.Builder().putString(MediaMetadata.METADATA_KEY_TITLE, t.title).putString(MediaMetadata.METADATA_KEY_ARTIST, t.artist).putString(MediaMetadata.METADATA_KEY_ALBUM, t.album)
            .putLong(MediaMetadata.METADATA_KEY_DURATION, (s.length * 1000).toLong()).apply { s.cover?.let { putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, it.card) } }.build())
        val going = s.playing || s.loading
        fun act(a: String, icon: Int, label: String, code: Int) = Notification.Action.Builder(Icon.createWithResource(app, icon), label, PendingIntent.getService(app, code, Intent(app, PlayService::class.java).setAction(a), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)).build()
        val n = Notification.Builder(app, CHANNEL).setSmallIcon(R.drawable.ic_stat_lunar).setContentTitle(t.title).setContentText(t.artist).setSubText(t.album.ifEmpty { null }).setLargeIcon(s.cover?.card)
            .setContentIntent(PendingIntent.getActivity(app, 0, Intent(app, MainActivity::class.java).setFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE))
            .setVisibility(Notification.VISIBILITY_PUBLIC).setOnlyAlertOnce(true).setOngoing(going)
            .addAction(act(PREV, android.R.drawable.ic_media_previous, "前の曲", 1)).addAction(act(TOGGLE, if (going) android.R.drawable.ic_media_pause else android.R.drawable.ic_media_play, if (going) "一時停止" else "再生", 2)).addAction(act(NEXT, android.R.drawable.ic_media_next, "次の曲", 3))
            .setStyle(Notification.MediaStyle().setMediaSession(session.sessionToken).setShowActionsInCompactView(0, 1, 2)).build()
        note = n
        if (going) { rest?.cancel(); rest = null; away = false }
        if (going && PlayService.on == null) {
            // Android can refuse this to an app in the background; the music goes on all the same.
            runCatching { app.startForegroundService(Intent(app, PlayService::class.java)) }.onFailure { notes.notify(ID, n) }
        } else if (going) PlayService.on!!.front(n)
        else {
            if (!away) notes.notify(ID, n)
            // After a call it goes on by itself, which only a service still in front may do.
            if (core.sound.held) { rest?.cancel(); rest = null } else rest()
            core.remember()
        }
    }
    /** Paused, the service stays in front for a while. */
    fun rest() { if (!away && rest?.isActive != true) rest = core.scope.launch(Dispatchers.Main) { delay(REST); if (!going) putAway() } }
    /**
     * Takes the notification away. One that outlives the app has a dead play button; without one, Android shows the last
     * song by itself and starts the app for it (Recent).
     */
    fun putAway() { rest?.cancel(); rest = null; away = true; core.remember(); PlayService.on?.leave(); notes.cancel(ID) }
    /** Android wants to see a notification at once from a service it has just started. */
    fun current(): Notification? = note
    val going get() = now.playing || now.loading || core.sound.held

    companion object {
        const val CHANNEL = "playback"; const val ID = 4101; const val PREV = "prev"; const val NEXT = "next"; const val TOGGLE = "toggle"
        private const val REST = 600_000L
        var one: NowPlaying? = null; private set
        private var made: Pair<Context, MediaSession>? = null
        /** One for the whole app. Android can ask for it before anything else of the app is there. */
        fun session(app: Context): MediaSession = made?.takeIf { it.first === app }?.second ?: MediaSession(app, "Lunar").also { made = app to it; it.setCallback(Asked(app)) }
    }
    /** What Android's own controls ask for. When the app was closed they still have a play button, and the song of last time goes on. */
    private class Asked(private val app: Context) : MediaSession.Callback() {
        private fun now(what: NowPlaying.() -> Unit) { one?.what() }
        override fun onPlay() { val n = one; if (n != null) n.play(true) else MainScope().launch {
            val m = Core.of(app, Intent()).model
            withTimeoutOrNull(8000) { snapshotFlow { m.track }.first { it != null } }
            if (m.track != null) one?.play(true)
        } }
        override fun onPause() = now { play(false) }
        override fun onStop() = now { play(false) }
        override fun onSkipToNext() = now { m.next() }
        override fun onSkipToPrevious() = now { m.prev() }
        override fun onSeekTo(pos: Long) = now { m.seekTo(pos / 1000.0) }
    }
}

/** Keeps the app going while music plays and nobody looks at it. */
class PlayService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null
    fun front(n: Notification) { runCatching { startForeground(NowPlaying.ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK) }.onFailure { getSystemService(NotificationManager::class.java).notify(NowPlaying.ID, n) } }
    fun leave() { stopForeground(STOP_FOREGROUND_REMOVE); stopSelf() }
    /** Swiped away from the recent apps: music goes on, a paused song is put away. */
    override fun onTaskRemoved(rootIntent: Intent?) { NowPlaying.one?.let { if (!it.going) it.putAway() } }
    override fun onCreate() { super.onCreate(); on = this }
    override fun onDestroy() { on = null; super.onDestroy() }
    /** From the home screen, or from a notification that has outlived the app: the app may have to start first, and Android wants a notification whatever comes of it. */
    private fun fromOutside(what: String) {
        val m = Core.of(this, Intent()).model; val now = NowPlaying.one!!
        front(now.current() ?: Notification.Builder(this, NowPlaying.CHANNEL).setSmallIcon(R.drawable.ic_stat_lunar).setContentTitle(m.track?.title ?: getString(R.string.app_name)).setContentText(m.track?.artist).build())
        MainScope().launch {
            // The song of last time is asked for while the app starts.
            withTimeoutOrNull(8000) { snapshotFlow { m.track }.first { it != null } }
            if (what != NowPlaying.TOGGLE) withTimeoutOrNull(5000) { snapshotFlow { m.queue.size }.first { it > 1 } }
            if (m.track != null) now.act(what)
            delay(1500); if (!now.going) { if (now.current() == null || now.away) now.putAway() else now.rest() }
        }
    }
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val now = NowPlaying.one; val what = intent?.action
        if (what != null && (now == null || intent.getBooleanExtra(WIDGET, false))) fromOutside(what)
        else if (now == null) stopSelf()
        else if (what != null) now.act(what)
        else now.current()?.let { front(it); if (!now.going) now.rest() }
        return START_NOT_STICKY
    }
    companion object { const val WIDGET = "widget"; var on: PlayService? = null; private set }
}
