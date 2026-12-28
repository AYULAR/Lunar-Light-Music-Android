package com.ayular.lunar_light_music

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.media3.common.C
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.util.concurrent.Executors
import java.util.concurrent.Future

/** An album, a playlist or one song that was asked to stay on the phone. `ids`: its songs. */
class Saved(val kind: String, val id: String, val info: JSONObject, val ids: List<String>) {
    val key get() = "$kind:$id"
    val item by lazy { itemOf(info) }
}

/** Music that stays until it is taken away again, to be heard without a connection. Unlike the cache, Android and the size limit leave it alone. */
@Stable
class Saves(private val dir: File, private val read: () -> DataSource, private val ask: (String, JSONObject) -> JSONObject, private val offline: () -> Boolean = { false }) {
    private val audio = File(dir, "audio"); private val pages = File(dir, "pages"); private val words = File(dir, "words"); private val index = File(dir, "index.json")
    /** The newest first. */
    var all by mutableStateOf(emptyList<Saved>()); private set
    /** Songs that are there as a whole. */
    var done by mutableStateOf(emptySet<String>()); private set
    /** Songs YouTube would not give. */
    var failed by mutableStateOf(emptySet<String>()); private set
    var running by mutableStateOf(false); private set
    @Volatile private var wanted = emptySet<String>()
    /** Something waits to be fetched, or nothing does any more. */
    var wake: (Boolean) -> Unit = {}
    /** What is changed is changed in turn, away from the screen. */
    private val turn = Executors.newSingleThreadExecutor { Thread(it, "saves").apply { priority = Thread.MIN_PRIORITY } }
    private val lock = Any(); private val oneRun = Any()

    /** Reads what is there; `open`: some of it is still to be fetched. */
    fun start(open: () -> Unit = {}): Saves { turn.execute { runCatching { load() }; if (waiting()) open() }; return this }
    private fun load() {
        if (!dir.exists()) return
        audio.listFiles().orEmpty().filter { it.name.endsWith(PART) }.forEach { it.delete() }
        val o = if (index.exists()) runCatching { JSONObject(index.readText()) }.getOrElse { JSONObject() } else JSONObject()
        fun strings(a: JSONArray?) = List(a?.length() ?: 0) { a!!.getString(it) }
        val l = o.optJSONArray("all").let { a -> List(a?.length() ?: 0) { a!!.getJSONObject(it) } }.map { Saved(it.getString("kind"), it.getString("id"), it.getJSONObject("info"), strings(it.getJSONArray("ids"))) }
        synchronized(lock) { done = audio.list().orEmpty().toSet(); failed = strings(o.optJSONArray("failed")).toSet(); all = l; wanted = l.flatMapTo(HashSet()) { it.ids } }
    }
    /** Only after `load`: anything that has to know what is there waits for its turn. */
    fun <T> later(f: () -> T): Future<T> = turn.submit(f)

    private fun write(f: File, text: String) { f.parentFile!!.mkdirs(); val t = File(f.path + ".tmp"); t.writeText(text); if (!t.renameTo(f)) throw IOException("保存できませんでした") }
    private fun note() = write(index, JSONObject().put("failed", JSONArray(failed)).put("all", JSONArray(all.map { JSONObject().put("kind", it.kind).put("id", it.id).put("info", it.info).put("ids", JSONArray(it.ids)) })).toString())
    private fun set(l: List<Saved>) { synchronized(lock) { all = l; wanted = l.flatMapTo(HashSet()) { it.ids } } }
    private fun pageFile(kind: String, id: String) = File(pages, "$kind-$id.json")

    // ---- what is there ----

    /** Where a song lies, if it is there as a whole. */
    fun file(id: String): File? = File(audio, id).takeIf { ID.matches(id) && it.exists() }
    fun find(kind: String, id: String): Saved? = (if (kind == "playlist") bare(id) else id).let { i -> all.firstOrNull { it.id == i && it.kind == kind } }
    /** A song that is there because of a list it belongs to. */
    fun inList(id: String) = all.any { it.kind != "song" && id in it.ids }
    /** How many of its songs are settled: there, or not to be had. */
    fun got(s: Saved) = s.ids.count { it in done || it in failed }
    fun waiting() = wanted.any { it !in done && it !in failed }
    suspend fun page(kind: String, id: String): JSONObject? = find(kind, id)?.let { s -> withContext(Dispatchers.IO) { runCatching { JSONObject(pageFile(kind, s.id).readText()) }.getOrNull() } }
    /** The songs of a saved list that can be heard; for an empty id, those saved one by one. */
    suspend fun tracks(id: String): List<Track> {
        val s = all.firstOrNull { it.kind != "song" && it.id == bare(id) }
        return if (s != null) page(s.kind, s.id)?.let(::songsOf).orEmpty().map(::trackOf).filter { it.id in done } else if (id.isEmpty()) all.filter { it.kind == "song" && it.id in done }.mapNotNull { it.item.track } else emptyList()
    }
    /** Up to 0.4.0 these could be of a recording with another length. They serve until they are looked for again. */
    private val oldWords = File(dir, "lyrics")
    fun lyrics(id: String): JSONObject? = File(words, id).let { if (it.exists()) it else File(oldWords, id) }.takeIf { ID.matches(id) && it.length() > 0 }?.let { f -> runCatching { JSONObject(f.readText()) }.getOrNull() }
    /** Songs, pictures and texts together. */
    fun bytes() = if (dir.exists()) dir.walk().filter { it.isFile }.sumOf { it.length() } else 0L

    // ---- keeping and letting go ----

    /** Keeps a list, or takes over what has changed in it. `whole`: nothing was left out, so what is missing is gone from the list. */
    fun keep(p: Page, id: String, whole: Boolean = true, fresh: Boolean = true) = later {
        val i = if (p.kind == "playlist") bare(id) else id
        val old = find(p.kind, i); if (!ID.matches(i) || old == null && !fresh) return@later
        val songs = p.sections.flatMap { it.items }.mapNotNull { it.info?.takeIf { o -> ID.matches(o.optString("id")) } }.toMutableList()
        if (songs.isEmpty() && old == null) return@later
        if (!whole && old != null) { val have = songs.mapTo(HashSet()) { it.getString("id") }; runCatching { songsOf(JSONObject(pageFile(p.kind, i).readText())) }.getOrDefault(emptyList()).filterTo(songs) { it.getString("id") !in have } }
        val face = p.art?.id.orEmpty().ifEmpty { songs.firstOrNull()?.str("thumbnail").orEmpty() }
        val head = JSONObject().put("kind", p.kind).put("id", i).put("title", p.title).put("thumbnail", face)
        write(pageFile(p.kind, i), JSONObject(head.toString()).put("subtitle", p.subtitle).put("description", p.description).put("owned", p.owned)
            .put("sections", JSONArray().put(JSONObject().put("title", p.sections.firstOrNull()?.title.orEmpty()).put("items", JSONArray(songs)))).toString())
        val now = Saved(p.kind, i, head.put("subtitle", "${if (p.kind == "album") "アルバム" else "プレイリスト"} • ${songs.size}曲"), songs.map { it.getString("id") }.distinct())
        if (fresh) failed = failed - now.ids.toSet()
        set(if (old == null) listOf(now) + all else all.map { if (it === old) now else it }); note()
        if (old != null && old.ids.any { it !in wanted }) tidy()
        if (waiting()) wake(true)
    }
    fun keep(t: Track) = later {
        val o = t.info ?: return@later; if (!ID.matches(t.id)) return@later
        failed = failed - t.id
        if (find("song", t.id) == null) set(listOf(Saved("song", t.id, JSONObject(o.toString()).apply { remove("playlistId"); if (optString("kind") != "video") put("kind", "song") }, listOf(t.id))) + all)
        note(); if (waiting()) wake(true)
    }
    fun drop(s: Saved) = later { set(all.filter { it.key != s.key }); pageFile(s.kind, s.id).delete(); note(); tidy(); if (!waiting()) wake(false) }
    fun dropAll() = later { set(emptyList()); failed = emptySet(); note(); tidy(); wake(false) }

    /** Takes away what no list wants any more. */
    private fun tidy() {
        synchronized(lock) { done = done.filterTo(HashSet()) { it in wanted }; failed = failed.filterTo(HashSet()) { it in wanted } }
        for (d in listOf(audio, words, oldWords)) for (f in d.listFiles().orEmpty()) if (f.name.removeSuffix(PART) !in wanted) f.delete()
        val faces = HashSet<String>()
        for (s in all) { faces += s.info.str("thumbnail"); if (s.kind != "song") runCatching { songsOf(JSONObject(pageFile(s.kind, s.id).readText())).mapTo(faces) { it.str("thumbnail") } } }
        Pictures.keepOnly(faces)
    }

    // ---- fetching ----

    /** Fetches what is missing, one song after the other. True: something is left for another time. */
    fun run(stopped: () -> Boolean, step: () -> Unit = {}): Boolean = synchronized(oneRun) {
        later {}.get() // The list has been read.
        val passed = HashSet<String>(); var refused = emptyList<String>()
        try {
            while (true) {
                if (stopped()) return true
                val id = synchronized(lock) { next(passed).also { running = it != null } } ?: break
                step()
                if (dir.usableSpace in 1 until ROOM) { trouble = "空き容量が足りません"; return false }
                try { fetch(id, stopped); refused = emptyList() } catch (e: IOException) {
                    if (stopped() || offline()) return true
                    passed += id
                    if ("unplayable" in e.message.orEmpty()) {
                        refused = refused + id; later { failed = failed + id; note() }.get()
                        // So many in a row are not the songs' fault: YouTube wants to be left alone for a while.
                        if (refused.size >= 5) { val r = refused; later { failed = failed - r.toSet(); note() }.get(); return true }
                    } else if (passed.size >= 8) return true
                }
            }
            trouble = ""
            texts(stopped)
            return passed.any { it in wanted && it !in failed }
        } finally { running = false; step() }
    }
    /** Why nothing more is fetched, in words for the person. */
    var trouble by mutableStateOf("")
    private fun next(passed: Set<String>) = all.firstNotNullOfOrNull { s -> s.ids.firstOrNull { it !in done && it !in failed && it !in passed } }

    private fun fetch(id: String, stopped: () -> Boolean) {
        audio.mkdirs(); val part = File(audio, id + PART)
        try {
            var at = 0L; var total = -1L; var tries = 0
            part.outputStream().use { out ->
                val b = ByteArray(64 * 1024)
                while (total < 0 || at < total) {
                    val d = read()
                    try {
                        val left = d.open(DataSpec(songUri(id), at, C.LENGTH_UNSET.toLong()))
                        if (left <= 0) throw IOException("曲の長さがわかりません")
                        if (total < 0) total = at + left
                        else if (total != at + left) { out.channel.truncate(0); out.channel.position(0); at = 0; total = -1; throw IOException("曲の形式が変わりました") }
                        while (true) {
                            if (stopped() || id !in wanted) throw IOException("やめました")
                            val n = d.read(b, 0, b.size); if (n == C.RESULT_END_OF_INPUT) break
                            out.write(b, 0, n); at += n
                        }
                    } catch (e: IOException) {
                        if (stopped() || id !in wanted || offline() || "unplayable" in e.message.orEmpty() || ++tries > 2) throw e
                        Thread.sleep(500L * tries)
                    } finally { d.close() }
                }
                out.fd.sync()
            }
            face(id)
            later { if (id in wanted && part.renameTo(File(audio, id))) synchronized(lock) { done = done + id } }.get()
        } finally { part.delete() }
    }
    /** The song's picture and those of the lists it is in. */
    private fun face(id: String) { for (s in all) if (id in s.ids) { runCatching { Pictures.save(s.info.str("thumbnail")) }; faces(s)[id]?.let { u -> runCatching { Pictures.save(u) } } } }
    private var facesOf: Saved? = null; private var faces = emptyMap<String, String>()
    private fun faces(s: Saved): Map<String, String> { if (facesOf !== s) { faces = infos(s).associate { it.getString("id") to it.str("thumbnail") }; facesOf = s }; return faces }
    private fun infos(s: Saved) = if (s.kind == "song") listOf(s.info) else runCatching { songsOf(JSONObject(pageFile(s.kind, s.id).readText())) }.getOrDefault(emptyList())

    /** The lyrics come last: they are looked for in several places, which takes longer than a song. An empty file: there are none. */
    private fun texts(stopped: () -> Boolean) {
        val open = LinkedHashMap<String, JSONObject>()
        for (s in all) if (s.ids.any { it in done && !File(words, it).exists() }) for (o in infos(s)) o.getString("id").let { if (it in done && !File(words, it).exists()) open[it] = o }
        words.mkdirs()
        for ((id, o) in open) {
            if (stopped() || offline() || next(emptySet()) != null) return
            val t = trackOf(o); val f = File(words, id)
            val l = runCatching { ask("lyrics", JSONObject().put("id", id).put("title", t.title).put("artist", t.artist).put("duration", secondsOf(o.str("duration")))) }.getOrNull() ?: return
            if (id !in wanted) continue
            if (l.optBoolean("ok")) write(f, l.toString()) else if ("見つかりません" in l.optString("error")) f.createNewFile()
            if (f.exists()) File(oldWords, id).delete()
        }
    }

    companion object {
        private const val PART = ".part"; private const val ROOM = 300L shl 20
        private val ID = Regex("[\\w-]{1,120}")
        private fun songsOf(page: JSONObject): List<JSONObject> = page.optJSONArray("sections").let { a -> List(a?.length() ?: 0) { a!!.getJSONObject(it) } }.flatMap { s -> s.getJSONArray("items").let { a -> List(a.length()) { a.getJSONObject(it) } } }
        fun secondsOf(s: String) = s.split(":").map { it.trim().toIntOrNull() ?: return 0 }.fold(0) { a, b -> a * 60 + b }

        private var one: Saves? = null
        /** One for the whole app; the job that fetches may run without a screen. */
        @Synchronized fun of(c: Context): Saves = one ?: c.applicationContext.let { app ->
            val s = Streams.of(app); val dir = File(app.filesDir, "saved"); Pictures.saved(File(dir, "art")) { offline(app) }
            Saves(dir, s::forKeeping, { cmd, a -> RustNet.now(app, cmd, a) }, { offline(app) }).also { v -> one = v; s.saved = v::file; v.wake = { on -> SaveJob.ask(app, on) }; v.start { SaveJob.goOn(app) } }
        }
    }
}

/** Fetches in the background. Android starts it when there is a connection of the wanted kind, and again when it was cut short. */
class SaveJob : JobService() {
    private class Run { @Volatile var over = false }
    private var now: Run? = null
    override fun onStartJob(p: JobParameters): Boolean {
        val r = Run(); now = r; val s = Saves.of(this)
        if (Pictures.closed) Pictures.open(cacheDir)
        if (Build.VERSION.SDK_INT >= 34) setNotification(p, NOTE, notice(this, s), JOB_END_NOTIFICATION_POLICY_REMOVE)
        Thread({
            val more = runCatching { s.run({ r.over }) { if (Build.VERSION.SDK_INT >= 34 && !r.over && s.running) runCatching { setNotification(p, NOTE, notice(this, s), JOB_END_NOTIFICATION_POLICY_REMOVE) } } }.getOrElse { android.util.Log.w("saves", it); true }
            if (!r.over) jobFinished(p, more)
        }, "save").apply { priority = Thread.MIN_PRIORITY }.start()
        return true
    }
    override fun onStopJob(p: JobParameters): Boolean { now?.over = true; return Saves.of(this).waiting() }

    companion object {
        private const val JOB = 4102; private const val NOTE = 4102; private const val CHANNEL = "saving"
        private fun notice(c: Context, s: Saves): Notification {
            c.getSystemService(NotificationManager::class.java).createNotificationChannel(NotificationChannel(CHANNEL, "曲の保存", NotificationManager.IMPORTANCE_LOW).apply { setShowBadge(false); setSound(null, null); enableVibration(false) })
            val ids = s.all.flatMapTo(HashSet()) { it.ids }; val got = ids.count { it in s.done || it in s.failed }
            return Notification.Builder(c, CHANNEL).setSmallIcon(R.drawable.ic_stat_lunar).setContentTitle("曲を保存しています").setContentText("$got / ${ids.size}曲").setProgress(ids.size, got, ids.isEmpty()).setOnlyAlertOnce(true).setOngoing(true)
                .setContentIntent(PendingIntent.getActivity(c, 0, Intent(c, MainActivity::class.java).setFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)).build()
        }
        fun wifiOnly(c: Context) = Settings(c.getSharedPreferences("lunar", Context.MODE_PRIVATE).getString("settings", null)).on("saveWifiOnly")
        /** After a new start of the app: what was left waiting still waits, unless Android has forgotten it. */
        fun goOn(c: Context) { if (c.getSystemService(JobScheduler::class.java).getPendingJob(JOB) == null) ask(c, true) }
        /** Asks for a run, or calls it off. `anew`: under other conditions than the one that waits. */
        fun ask(c: Context, on: Boolean, anew: Boolean = false) {
            val jobs = c.getSystemService(JobScheduler::class.java)
            if (!on) { jobs.cancel(JOB); return }
            // One that runs finds the new songs by itself.
            if (!anew && Saves.of(c).running) return
            fun job(asked: Boolean) = JobInfo.Builder(JOB, ComponentName(c, SaveJob::class.java)).setRequiredNetworkType(if (wifiOnly(c)) JobInfo.NETWORK_TYPE_UNMETERED else JobInfo.NETWORK_TYPE_ANY).apply { if (asked && Build.VERSION.SDK_INT >= 34) setUserInitiated(true) }.build()
            // Only an app on screen may ask for one that runs as long as it takes; the other kind goes on in parts.
            if (Build.VERSION.SDK_INT < 34 || runCatching { jobs.schedule(job(true)) }.getOrDefault(JobScheduler.RESULT_FAILURE) != JobScheduler.RESULT_SUCCESS) jobs.schedule(job(false))
        }
    }
}
