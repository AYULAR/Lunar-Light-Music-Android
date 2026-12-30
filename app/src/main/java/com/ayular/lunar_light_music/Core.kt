package com.ayular.lunar_light_music

import android.content.Context
import android.content.Intent
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.platform.AndroidUiDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import java.util.concurrent.atomic.AtomicBoolean

/** What goes on without a screen: the player, the screens' contents and the connection. One for the whole app. */
class Core private constructor(app: Context, intent: Intent) {
    val scope = CoroutineScope(AndroidUiDispatcher.Main + SupervisorJob())
    val prefs = app.getSharedPreferences("lunar", Context.MODE_PRIVATE)
    val demo: Boolean; val set: Settings; val sound: ExoPlayback; val model: PlayerModel; val browse: Browse
    val stats: StatsBook?
    /** Only once, when the app has just been started. */
    var splash = false
    /** The settings have changed; for the screen that is open. */
    var rate: () -> Unit = {}

    init {
        // Compose tells of changed state only once a screen was there. The widget and the notification can come without one.
        val told = AtomicBoolean(); Snapshot.registerGlobalWriteObserver { if (told.compareAndSet(false, true)) scope.launch { told.set(false); Snapshot.sendApplyNotifications() } }
        val tap = PcmTap()
        // Made-up songs, for measuring from a computer without the network. Debug builds only: the files are not in others.
        demo = BuildConfig.DEBUG && (intent.hasExtra("track") || intent.hasExtra("demo"))
        set = Settings(prefs.getString("settings", null)); set.onSave = { prefs.edit().putString("settings", it).apply(); rate() }
        val streams = if (demo) null else Streams.of(app)
        fun wishes() { streams?.wish = Streams.wishOf(set); streams?.limit(set.text("audioCacheMaxMb").toLong()) }
        wishes(); val saves = if (demo) null else Saves.of(app); var wifi = set.on("saveWifiOnly")
        val save = set.onSave; set.onSave = { save(it); wishes(); if (wifi != set.on("saveWifiOnly")) { wifi = !wifi; if (saves?.waiting() == true) SaveJob.ask(app, true, anew = true) } }
        sound = ExoPlayback(app, tap, streams)
        model = PlayerModel(scope, sound, tap, set)
        model.lyrics = LrcLib(prefs, demoLyrics(app))
        val net = if (demo) null else { Pictures.open(app.cacheDir); RustNet(app, scope) }
        if (net == null) model.tracks.addAll(demoTracks(app)) else {
            val a = Account(scope, net); model.account = a; model.sameSongs = remoteSameSongs(net); a.start()
            model.lyrics = RemoteLyrics(net, model.lyrics!!, saves!!::lyrics).also { l -> l.picks = { t, x -> scope.launch { runCatching { l.keep(t, x) } } } }
            model.saves = saves; model.offline = { offline(app) }; model.here = { streams!!.here(it.id) }; model.savesLater = { offline(app) || set.on("saveWifiOnly") && metered(app) }
            model.ahead = { if (!metered(app)) streams!!.prepare(it.audio) }; model.kept = { streams!!.bytes to streams.songs }; model.dropKept = { streams!!.clear() }
            LoginActivity.onCookies = a::login; model.onLogin = { app.startActivity(Intent(app, LoginActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }; model.onLogout = LoginActivity::forget
            model.onOpen = { u -> if (u.startsWith("https://")) runCatching { app.startActivity(Intent(Intent.ACTION_VIEW, android.net.Uri.parse(u)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) } }
            // The first song then need not wait for the connection to be made ready.
            scope.launch { if (!offline(app)) runCatching { net.call("warm_up", org.json.JSONObject()) } }
            if (BuildConfig.UPDATE_FEED.isNotEmpty()) model.updates = Updates(scope, PhoneUpdates(app), set, prefs).also { u ->
                u.playing = { model.playing }; u.before = ::remember
                u.tell = { r -> model.showToast(ToastInfo("v${r.version} に更新できます", if (u.costs) "モバイル通信で${megas(r.size)}を使います" else "設定からも更新できます", null, false, act = "更新") { model.dismissToast(); u.update() }) }
                val keep = set.onSave; set.onSave = { keep(it); u.settle() }
                if (set.on("autoCheckUpdates") || prefs.contains("updateAsked")) scope.launch { kotlinx.coroutines.delay(3000); u.check() }
            }
            model.computer = Computer(scope, net, model, android.provider.Settings.Global.getString(app.contentResolver, android.provider.Settings.Global.DEVICE_NAME)?.ifBlank { null } ?: android.os.Build.MODEL)
            model.lounge = Lounge(scope, net, model).also { it.before = ::remember; it.knock = { n -> knock(app, n) } }
            model.syncLogin = { LoginActivity.cookies().let { c -> LoginActivity.signedIn(c).also { if (it) a.login(c) } } }
        }
        if (demo) prefs.getString("playlists", null)?.let { json ->
            val a = org.json.JSONArray(json)
            for (k in 0 until a.length()) { val o = a.getJSONObject(k); val ids = o.getJSONArray("songs"); model.playlists.add(Playlist(o.getString("id"), o.getString("title"), o.getString("description"), o.getString("privacy"), (0 until ids.length()).mapNotNull { n -> model.tracks.firstOrNull { it.id == ids.getString(n) } })) }
        }
        if (demo) model.onPlaylists = {
            prefs.edit().putString("playlists", org.json.JSONArray(model.playlists.map { p -> org.json.JSONObject().put("id", p.id).put("title", p.title).put("description", p.description).put("privacy", p.privacy).put("songs", org.json.JSONArray(p.songs.map { it.id })) }).toString()).apply()
        }
        // For measuring from a computer: start straight in the state to compare.
        val i = intent
        if (demo) {
            i.getStringExtra("theme")?.let { set.put("theme" to it) }; i.getStringExtra("viz")?.let { set.put("vizStyle" to it) }; if (i.hasExtra("fps")) set.put("vizFps" to i.getIntExtra("fps", 20).toFloat())
        }
        i.getStringExtra("track")?.let { id -> model.tracks.firstOrNull { it.id == "demo-$id" }?.let { model.select(it, i.getBooleanExtra("play", false)) } }
        browse = Browse(scope, if (net == null) DemoCatalog(app, model) else RemoteCatalog(net, saves) { offline(app) }) { l -> if (l != null) prefs.edit().putString("recent", l.joinToString("\n")).apply(); prefs.getString("recent", null)?.split("\n")?.filter { it.isNotEmpty() }.orEmpty() }
        if (model.track == null && set.on("resumePlayback")) (prefs.getString("lastInfo", null)?.takeIf { !demo }?.let { trackOf(org.json.JSONObject(it)) } ?: prefs.getString("last", null)?.let { id -> model.tracks.firstOrNull { it.id == id } })?.let { model.resume(it, prefs.getFloat("lastAt", 0f).toDouble(), model.account?.let { a -> { a.lastTime() } }) }
            ?: model.account?.let { a -> scope.launch { a.lastTime()?.let { l -> if (model.track == null) model.resume(l.track, l.at) { l } } } }
        if (!demo) (app.getSystemService(Context.CONNECTIVITY_SERVICE) as android.net.ConnectivityManager).registerDefaultNetworkCallback(object : android.net.ConnectivityManager.NetworkCallback() {
            private var lost = offline(app)
            override fun onLost(n: android.net.Network) { lost = true }
            override fun onAvailable(n: android.net.Network) { if (lost) { lost = false; scope.launch { kotlinx.coroutines.delay(300); Online.back++; model.computer?.network(); model.lounge?.network(); browse.online(); model.online() } } }
        })
        browse.invited = { model.lounge?.found(it) == true }
        model.listed = browse::listed; model.songsOf = browse::songsOf; model.veil = browse::veil; model.removed = browse::removed; model.refiled = { browse.renew("playlist") }
        model.onListChanged = { id -> saves?.find("playlist", id)?.let { s -> scope.launch { kotlinx.coroutines.delay(4000); browse.whole(s.item) {} } } }
        if (!demo) browse.early = { !offline(app) && !metered(app) }
        browse.keepSearches = { set.on("recordSearchHistory") }; browse.showLately = { set.on("showRecentPlays") }
        val saved = model.onPlaylists; model.onPlaylists = { saved(); if (demo) browse.forget("library") else { browse.renew("library"); browse.renew("playlist")
            // YouTube Music needs a moment before a new list is among the others.
            scope.launch { kotlinx.coroutines.delay(4000); browse.renew("library") } } }; model.account?.onChanged = { browse.forgetAll(); model.account = model.account }
        stats = model.account?.let { HeardBook(app, model, it) }
        splash = !demo && set.on("showSplash") && !set.on("reduceMotion") && !set.on("lowPowerMode")
        NowPlaying(app, this); PlayerWidget.Follower(app, this)
        model.onCard = { t -> scope.launch {
            val c = Covers().load(t)
            if (c == null || runCatching { ShareCard.share(app, t, c) }.isFailure) model.showToast(ToastInfo("カードを作れませんでした", if (c == null) "ジャケットを読み込めません" else t.title, null, false))
        } }
    }

    /** A link that was opened with the app, or a text that was shared with it. */
    fun arrive(i: Intent) {
        val text = when (i.action) { Intent.ACTION_VIEW -> i.dataString; Intent.ACTION_SEND -> i.getStringExtra(Intent.EXTRA_TEXT); else -> null } ?: return
        if (text.startsWith("lunarlight://pair/")) { model.computer?.meet(text); return }
        if (model.lounge?.found(text) == true) return
        val l = Link.find(text)
        if (l == null) model.showToast(ToastInfo("このリンクは開けません", "曲、アルバム、プレイリスト、歌い手のリンクが使えます", null, false))
        else if (l.kind == "song") model.openLink(l.id, l.list) else { browse.open(Place(l.kind, l.id)); model.showAs(false) }
    }

    /** Someone waits to be let in, and the app is not on the screen. */
    private fun knock(app: Context, name: String) {
        val notes = app.getSystemService(android.app.NotificationManager::class.java)
        if (name.isEmpty() || model.visible) { notes.cancel(KNOCK); return }
        notes.createNotificationChannel(android.app.NotificationChannel("lounge", "Lunar Loungeへの参加", android.app.NotificationManager.IMPORTANCE_HIGH))
        notes.notify(KNOCK, android.app.Notification.Builder(app, "lounge").setSmallIcon(R.drawable.ic_stat_lunar).setContentTitle("${name}が参加を待っています").setContentText("押すと、参加を許すか選べます").setAutoCancel(true)
            .setContentIntent(android.app.PendingIntent.getActivity(app, 4, Intent(app, MainActivity::class.java).setFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP), android.app.PendingIntent.FLAG_UPDATE_CURRENT or android.app.PendingIntent.FLAG_IMMUTABLE)).build())
    }

    fun remember() {
        // Asked of the player: without a screen nobody counts along. A song at its end starts over the next time.
        if (model.far != null && model.computer?.guest == true) return // The phone's own last song stays.
        if (model.lounge?.guest == true) return
        val at = model.at.let { if (model.duration > 0 && it >= model.duration - 1) 0.0 else it }
        model.account?.keep(model, at); model.track?.let { prefs.edit().putString("last", it.id).putString("lastInfo", it.info?.toString()).putFloat("lastAt", at.toFloat()).apply() }
    }

    companion object {
        private const val KNOCK = 4105
        private var one: Core? = null
        /** The one that is there already. */
        val now get() = one
        fun of(c: Context, i: Intent) = one ?: Core(c.applicationContext, i).also { one = it }
    }
}
