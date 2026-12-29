package com.ayular.lunar_light_music

import android.content.Context
import android.graphics.ImageDecoder
import android.net.ConnectivityManager
import android.net.Uri
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

/** The current app's connection to YouTube Music, in Rust (rust/crates/bridge). Both calls block. */
object Lunar {
    @JvmStatic external fun context(app: Context)
    @JvmStatic external fun open(files: String, cache: String): String
    @JvmStatic external fun call(cmd: String, args: String): String
}

class LoginNeeded(message: String) : IOException(message)

/** Asks the Rust side. What it could not do comes back as an IOException with its words. */
fun interface Net {
    suspend fun call(cmd: String, args: JSONObject): JSONObject
}
suspend fun Net.ask(cmd: String, vararg args: Pair<String, Any?>): JSONObject {
    val o = call(cmd, JSONObject().apply { for ((k, v) in args) if (v != null) put(k, if (v is Collection<*>) JSONArray(v) else v) })
    if (o.optBoolean("ok")) return o
    val why = o.optString("error").ifEmpty { "不明なエラー" }
    throw if (o.optBoolean("needsLogin")) LoginNeeded(why) else IOException(why)
}

/** Opens the Rust side in the background; calls wait until it is there. */
class RustNet(context: Context, scope: CoroutineScope) : Net {
    private val app = context.applicationContext; private val ready = CompletableDeferred<String>()
    init { scope.launch(Dispatchers.IO) { ready.complete(open(app)) } }
    override suspend fun call(cmd: String, args: JSONObject): JSONObject {
        ready.await().let { if (it.isNotEmpty()) throw IOException(it) }
        return withContext(Dispatchers.IO) { JSONObject(Lunar.call(cmd, args.toString())) }
    }
    companion object {
        private var opened: String? = null
        @Synchronized fun open(app: Context): String = opened ?: runCatching { System.loadLibrary("lunar"); Lunar.context(app); Lunar.open(File(app.filesDir, "lunar").path, File(app.cacheDir, "lunar").path) }.getOrElse { it.message ?: "開始できませんでした" }.also { opened = it }
        /** For the player's own loading thread. */
        fun now(app: Context, cmd: String, args: JSONObject): JSONObject { open(app).let { if (it.isNotEmpty()) throw IOException(it) }; return JSONObject(Lunar.call(cmd, args.toString())) }
    }
}

// ---- pictures ----

/** Gives a picture at least so many pixels wide. May wait for the network. */
typealias Picture = (Int) -> ImageDecoder.Source?

/** Pictures from the web, kept on the phone. */
object Pictures {
    private const val KEEP = 96L shl 20
    @Volatile private var dir: File? = null
    fun open(cache: File) {
        val d = File(cache, "art").apply { mkdirs() }; dir = d
        val files = d.listFiles().orEmpty().sortedByDescending { it.lastModified() }; var sum = 0L
        for (f in files) { sum += f.length(); if (sum > KEEP) f.delete() }
    }
    fun of(url: String): Picture? = if (url.isEmpty()) null else { px -> file(url, px)?.let(ImageDecoder::createSource) }

    private val VIDEO = Regex("""i\.ytimg\.com/vi(?:_webp)?/([\w-]{11})/""")
    private val SIZED = Regex("""=([sw])\d+(?:-h\d+)?""")
    /** The addresses to try, the best first. Videos' `hqdefault` has black bars, so it only comes last. */
    fun urls(url: String, px: Int): List<String> {
        VIDEO.find(url)?.let { v -> return (if (px <= 320) listOf("mqdefault", "hqdefault") else listOf("hq720", "sddefault", "mqdefault", "hqdefault")).map { "https://i.ytimg.com/vi/${v.groupValues[1]}/$it.jpg" } }
        val size = intArrayOf(120, 226, 544).firstOrNull { it >= px } ?: 1200
        return listOf(url.replace(SIZED) { if (it.groupValues[1] == "s") "=s$size" else "=w$size-h$size" })
    }
    // Pictures of the music that stays on the phone lie apart, in one size.
    private const val KEPT = 544
    @Volatile private var own: File? = null; private var offline: () -> Boolean = { false }
    val closed get() = dir == null
    fun saved(d: File, offline: () -> Boolean) { own = d; this.offline = offline }
    private fun name(url: String) = MessageDigest.getInstance("SHA-1").digest(url.toByteArray()).joinToString("") { "%02x".format(it) }
    private fun ownFile(url: String) = own?.let { File(it, name(urls(url, KEPT)[0])) }
    fun save(url: String) { if (url.isEmpty()) return; val to = ownFile(url) ?: return; if (to.exists()) return
        val from = file(url, KEPT) ?: return; to.parentFile!!.mkdirs(); val t = File(to.path + ".tmp"); from.copyTo(t, true); t.renameTo(to) }
    fun keepOnly(used: Collection<String>) { val names = used.filter { it.isNotEmpty() }.mapTo(HashSet()) { name(urls(it, KEPT)[0]) }; for (f in own?.listFiles().orEmpty()) if (f.name !in names) f.delete() }

    private fun file(url: String, px: Int): File? {
        val kept = ownFile(url)?.takeIf { it.exists() }
        return try { if (kept != null && offline()) cached(url, px) ?: kept else web(url, px) ?: kept } catch (e: IOException) { kept ?: throw e }
    }
    private fun cached(url: String, px: Int): File? = dir?.let { File(it, name(urls(url, px)[0])) }?.takeIf { it.exists() }
    private fun web(url: String, px: Int): File? {
        val d = dir ?: return null; val all = urls(url, px)
        val f = File(d, name(all[0]))
        if (f.exists()) { f.setLastModified(System.currentTimeMillis()); return f }
        for (u in all) {
            val c = URL(u).openConnection() as HttpURLConnection
            c.connectTimeout = 10_000; c.readTimeout = 15_000; c.setRequestProperty("User-Agent", "Mozilla/5.0")
            if (c.responseCode == 200) {
                val part = File.createTempFile("get", null, d)
                try { c.inputStream.use { i -> part.outputStream().use { i.copyTo(it) } }; if (part.renameTo(f)) return f } finally { part.delete() }
            } else c.errorStream?.use { it.skip(Long.MAX_VALUE) }
        }
        return null
    }
}

// ---- from JSON to what the screens show ----

const val SONG = "lunar"
fun songUri(id: String): Uri = Uri.fromParts(SONG, id, null)
fun JSONObject.str(k: String) = if (isNull(k)) "" else optString(k)
fun JSONArray?.all(): List<JSONObject> = if (this == null) emptyList() else List(length()) { getJSONObject(it) }

fun trackOf(o: JSONObject) = Track(o.str("id"), o.str("title"), o.str("artistName").ifEmpty { o.str("subtitle").substringBefore(" • ") }, o.str("albumName"), songUri(o.str("id")), Pictures.of(o.str("thumbnail")) ?: { null }, o)
fun itemOf(o: JSONObject): Item {
    val kind = o.str("kind").ifEmpty { "song" }
    return Item(kind, o.str("id"), o.str("title"), o.str("subtitle"), o.str("duration"), if (kind == "song" || kind == "video") trackOf(o) else null, Pictures.of(o.str("thumbnail")), o)
}
fun pageOf(o: JSONObject): Page {
    val kind = o.str("kind"); val thumb = o.str("thumbnail")
    return Page(kind, if (kind == "home") greeting() else o.str("title"), o.str("subtitle"), o.str("description"), if (thumb.isEmpty()) null else Item(kind, thumb, "", "", art = Pictures.of(thumb)), o.optBoolean("owned"),
        o.optJSONArray("quickPicks").all().map(::itemOf), sectionsOf(o.optJSONArray("sections")), o.optJSONObject("more") ?: if (o.optBoolean("hasMore")) JSONObject() else null)
}
private fun sectionsOf(a: JSONArray?) = a.all().map { s -> Section(s.str("title"), s.optJSONArray("items").all().map(::itemOf)) }

/** The browsing screens' contents from YouTube Music. */
class RemoteCatalog(private val net: Net, private val saves: Saves? = null, private val offline: () -> Boolean = { false }) : Catalog {
    override fun keeps(kind: String) = when (kind) { "home", "history" -> 180_000L; "library", "playlist", "album", "artist" -> 600_000L; else -> null }
    override suspend fun page(kind: String, id: String) = page(kind, id, null)
    /** What was saved stands in for what cannot be had now; and what can be had brings the saved list up to date. */
    override suspend fun page(kind: String, id: String, from: Item?): Page {
        val list = kind == "playlist" || kind == "album"
        if (kind == "playlist" && isHere(id)) return asked(kind, id, from).also { saves?.keep(it, id, true, false) }
        suspend fun own(): Page? = if (list) saves?.page(kind, id)?.let { pageOf(it).here() } else if (kind == "library") listOf(Section("この端末だけのプレイリスト", here()), Section("保存した曲とリスト", saves?.all?.map { it.item }.orEmpty())).filter { it.items.isNotEmpty() }.takeIf { it.isNotEmpty() }?.let { Page(kind, "ライブラリ", sections = it, local = true) } else null
        if (offline()) own()?.let { return it }
        return try { asked(kind, id, from).also { if (list && it.more == null) saves?.keep(it, id, it.whole, false) } } catch (e: IOException) { own() ?: throw e }
    }
    private suspend fun here() = try { net.ask("playlists_here").optJSONArray("items").all().map(::itemOf) } catch (_: IOException) { emptyList() }
    private suspend fun asked(kind: String, id: String, from: Item?): Page = when (kind) {
        "stats", "settings" -> Page(kind, if (kind == "stats") "統計" else "設定")
        // An album is looked up along with what the tapped card already said about it.
        "album" -> pageOf(net.ask(kind, "id" to id, "title" to from?.title, "subtitle" to from?.subtitle, "thumbnail" to from?.info?.str("thumbnail")).getJSONObject("page"))
        "library" -> {
            val p = pageOf(net.ask(kind, "fresh" to true).getJSONObject("page"))
            Page(kind, p.title, p.subtitle, sections = listOf(Section("", p.sections.flatMap { it.items })))
        }
        "history" -> pageOf(net.ask(kind, "fresh" to true).getJSONObject("page"))
        else -> pageOf(net.ask(kind, "id" to id).getJSONObject("page"))
    }
    override suspend fun kept(kind: String, id: String): Page? = if (kind != "home") null else try { pageOf(net.ask("home_cached").getJSONObject("page")) } catch (_: IOException) { null }

    override suspend fun more(p: Page, id: String): Page {
        if (p.kind == "home") {
            val o = net.ask("home_more"); val seen = p.sections.map(::same).toHashSet()
            return p.with(p.sections + sectionsOf(o.optJSONArray("sections")).filter { seen.add(same(it)) }, if (o.optBoolean("hasMore")) JSONObject() else null)
        }
        val first = p.sections.first()
        val o = net.ask("playlist_rest", "id" to id, "shown" to first.items.size, "more" to p.more)
        return p.with(listOf(Section(first.title, first.items + o.optJSONArray("items").all().map(::itemOf))), null, o.str("subtitle")).also { saves?.keep(it, id, whole = o.optBoolean("complete"), fresh = false) }
    }
    private fun same(s: Section) = "${s.title}|${s.items.firstOrNull()?.id}|${s.items.size}"

    private fun found(o: JSONObject): Found {
        fun l(k: String) = o.optJSONArray(k).all().map(::itemOf)
        return Found(l("songs"), l("videos"), l("albums"), l("artists"), l("playlists"), o.optBoolean("more"))
    }
    override suspend fun search(q: String, filter: String) = found(net.ask("search", "q" to q, "filter" to filter))
    override suspend fun rest(q: String, filter: String) = found(net.ask("search_rest", "q" to q, "filter" to filter))
    override suspend fun suggest(q: String): Pair<List<String>, List<Item>> {
        val o = net.ask("suggest", "q" to q); val a = o.getJSONArray("suggestions")
        return List(a.length()) { a.getString(it) } to o.optJSONArray("rich").all().map(::itemOf)
    }
}

/** Lyrics as the current app finds them; songs from the phone and the samples keep their old way. */
class RemoteLyrics(private val net: Net, private val other: LyricsSource, private val saved: (String) -> JSONObject? = { null }) : LyricsSource {
    private fun read(o: JSONObject): Lyrics {
        val timed = o.optJSONArray("synced").all().map { LyricLine(it.getDouble("t"), it.str("text")) }
        if (timed.isNotEmpty()) return Lyrics(timed, true)
        val plain = o.optJSONArray("lines"); return Lyrics(List(plain?.length() ?: 0) { LyricLine(0.0, plain!!.getString(it)) }, false)
    }
    private fun write(l: Lyrics) = JSONObject().put("ok", true).put("source", "picked").put("lines", JSONArray(l.lines.map { it.text })).apply { if (l.timed) put("synced", JSONArray(l.lines.map { JSONObject().put("t", it.at).put("text", it.text) })) }
    override suspend fun find(t: Track, duration: Double): Lyrics {
        if (!t.remote) return other.find(t, duration)
        val o = net.call("lyrics", JSONObject().put("id", t.id).put("title", t.title).put("artist", t.artist).put("duration", duration))
        if (o.optBoolean("ok")) return read(o)
        withContext(Dispatchers.IO) { saved(t.id) }?.let { return read(it) }
        val why = o.str("error"); if ("見つかりません" in why) return Lyrics(emptyList(), false)
        throw IOException(why)
    }
    override suspend fun search(text: String, t: Track, duration: Double): Pair<String, List<RankedHit>> {
        val o = net.ask("lyrics_search", "q" to text, "id" to if (t.remote) t.id else "", "title" to t.title, "artist" to t.artist, "duration" to duration)
        return o.str("query") to o.optJSONArray("items").all().map { val l = it.getJSONObject("lyrics"); RankedHit(LyricHit(it.str("title"), it.str("artist"), it.optDouble("duration", 0.0), read(l), l.str("source")), it.optBoolean("near")) }
    }
    override fun pick(t: Track, l: Lyrics) { if (t.remote) picks(t, l) else other.pick(t, l) }
    var picks: (Track, Lyrics) -> Unit = { _, _ -> }
    suspend fun keep(t: Track, l: Lyrics) { net.ask("lyrics_pick", "id" to t.id, "lyrics" to write(l)) }
}

// ---- the account ----

/** Who is signed in, and everything that changes something there. */
@Stable
class Account(private val scope: CoroutineScope, private val net: Net) {
    /** Null until it is known. */
    var signedIn by mutableStateOf<Boolean?>(null); private set
    var name by mutableStateOf(""); private set
    /** Names of the login's parts, never their contents. */
    var parts by mutableStateOf<JSONObject?>(null); private set
    var note by mutableStateOf(""); private set
    /** The person's own playlists; null while they are not loaded. */
    var playlists by mutableStateOf<List<Item>?>(null); private set
    var playlistsError by mutableStateOf(""); private set
    var onChanged: () -> Unit = {}
    /** A saved playlist can take a while to show up in the account's own list. */
    private val lately = HashMap<String, Boolean>()

    private fun take(o: JSONObject) { signedIn = o.optBoolean("authenticated"); name = o.str("account"); parts = o.optJSONObject("diagnostic") }
    fun start() { scope.launch { try { take(net.ask("auth_status")); if (signedIn == true) loadPlaylists() } catch (e: IOException) { note = e.message.orEmpty() } } }
    fun login(cookies: String) { scope.launch {
        note = "確認しています…"
        try { take(net.ask("login", "cookies" to cookies)); note = ""; lately.clear(); onChanged(); loadPlaylists() } catch (e: IOException) { note = "エラー: ${e.message}" }
    } }
    fun logout(after: () -> Unit) { scope.launch { try { take(net.ask("logout")); playlists = null; lately.clear(); note = ""; after(); onChanged() } catch (e: IOException) { note = "エラー: ${e.message}" } } }

    suspend fun loadPlaylists() {
        playlistsError = ""
        try { playlists = net.ask("playlists_mine").optJSONArray("items").all().map(::itemOf) } catch (e: IOException) { playlistsError = e.message.orEmpty(); if (playlists == null) playlists = emptyList() }
    }
    /** The playlists `songs` can be added to, and which of them have them already; where YouTube Music does not say, the library's. */
    suspend fun playlistsFor(songs: List<String>): List<Item> {
        val l = try { net.ask("playlists_for", "videoIds" to songs).optJSONArray("items").all().map(::itemOf) } catch (_: IOException) { emptyList() }
        if (l.isEmpty()) { loadPlaylists(); return playlists.orEmpty() }
        return l.map { i -> if (i.art != null) i else Item(i.kind, i.id, i.title, i.subtitle, art = playlists.orEmpty().firstOrNull { bare(it.id) == bare(i.id) }?.art, info = i.info) }
    }
    private val insides = HashMap<String, Pair<String, Set<String>>>()
    /** The songs in one of the user's playlists; null when that cannot be told. `about` changes along with the list. */
    suspend fun inside(id: String, about: String): Set<String>? {
        insides[bare(id)]?.takeIf { it.first == about }?.let { return it.second }
        return try {
            val p = pageOf(net.ask("playlist", "id" to id).getJSONObject("page")); val ids = p.sections.flatMap { it.items }.mapTo(HashSet()) { it.id }
            val rest = p.more?.let { net.ask("playlist_rest", "id" to id, "shown" to ids.size, "more" to it) }
            rest?.optJSONArray("items").all().forEach { ids += itemOf(it).id }
            // Only a list read to its end can say that a song is missing.
            if (p.more == null || rest!!.optBoolean("complete")) insides[bare(id)] = about to ids
            ids
        } catch (_: IOException) { null }
    }
    /** One change; what went wrong, or null. */
    suspend fun edit(cmd: String, vararg args: Pair<String, Any?>): String? = try { insides.clear(); net.ask(cmd, *args); null } catch (e: IOException) { e.message ?: "不明なエラー" }
    fun owns(id: String) = bare(id).let { b -> lately[b] ?: playlists.orEmpty().any { bare(it.id) == b } }
    /** Runs a change; `done` hears what went wrong, or null. */
    fun change(cmd: String, vararg args: Pair<String, Any?>, done: (String?) -> Unit) { scope.launch {
        try { if (cmd.startsWith("playlist_")) insides.clear(); net.ask(cmd, *args); if (cmd.startsWith("playlist_")) { args.firstOrNull { it.first == "keep" }?.let { k -> lately[bare(args.first { it.first == "id" }.second as String)] = k.second as Boolean }; done(null); loadPlaylists() } else done(null) }
        catch (e: IOException) { done(e.message ?: "不明なエラー") }
    } }
    suspend fun likes(): List<String> = net.ask("liked_ids").getJSONArray("ids").let { a -> List(a.length()) { a.getString(it) } }
    fun like(id: String, on: Boolean, now: (Boolean) -> Unit) { scope.launch { try { val o = net.call("like", JSONObject().put("id", id).put("liked", on)); if (o.has("liked")) now(o.getBoolean("liked")) } catch (_: IOException) { } } }
    suspend fun liked(id: String): Boolean? = try { net.ask("like_load", "id" to id).getBoolean("liked") } catch (_: IOException) { null }
    suspend fun upNext(id: String, list: String): List<Track> = net.ask("up_next", "id" to id, "list" to list).optJSONArray("items").all().map(::trackOf)
    /** Which of these were made with AI, as YouTube Music says; those it could not be asked about are missing. `stored`: only what is known already. */
    suspend fun aiSongs(ids: List<String>, stored: Boolean): Map<String, Boolean> = net.ask("ai_songs", "ids" to ids, "stored" to stored).optJSONObject("songs").let { o -> if (o == null) emptyMap() else o.keys().asSequence().associateWith { o.getBoolean(it) } }
    suspend fun tick(t: Track, playing: Boolean, ended: Boolean, at: Double, length: Double, record: Boolean, skip: List<String>, lastfm: Boolean = false): Double? = try { net.ask("tick", "track" to t.info, "playing" to playing, "ended" to ended, "at" to at, "length" to length, "record" to record, "skip" to skip, "lastfm" to lastfm).let { if (it.isNull("jump")) null else it.getDouble("jump") } } catch (_: IOException) { null }
    suspend fun stats(range: String): JSONObject = net.ask("stats", "range" to range)
    /** The queue is kept on the Rust side, in Lunar's own format. */
    fun keep(m: PlayerModel, at: Double) {
        val t = m.track?.takeIf { it.remote } ?: return; val songs = m.queue.filter { it.remote }
        val o = JSONObject().put("queue", JSONArray(songs.map { it.info })).put("index", songs.indexOf(t)).put("at", at).put("length", m.duration).put("shuffle", m.shuffle).put("repeat", m.repeat.name.lowercase()).put("list", m.queueList).put("automatic", JSONArray(songs.filter { it.alone }.map { it.id }))
        scope.launch { runCatching { net.call("queue_save", o) } }
    }
    suspend fun lastTime(): LastTime? = try { net.ask("queue_load").let { o -> o.optJSONObject("track")?.let { t ->
        LastTime(trackOf(t), o.optDouble("at", 0.0), o.optJSONArray("queue").all().map(::trackOf), o.optInt("index", -1), o.str("list"), o.optBoolean("shuffle"), Repeat.entries.firstOrNull { it.name.lowercase() == o.str("repeat") } ?: Repeat.Off, o.optJSONArray("automatic").let { a -> (0 until (a?.length() ?: 0)).mapTo(HashSet()) { a!!.getString(it) } })
    } } } catch (_: IOException) { null }

    // ---- Last.fm ----
    var lastfm by mutableStateOf<JSONObject?>(null); private set
    var lastfmNote by mutableStateOf(""); private set
    fun lastfm(cmd: String = "status", vararg args: Pair<String, Any?>, then: (JSONObject) -> Unit = {}) { scope.launch {
        try { val o = net.ask("lastfm_$cmd", *args); lastfmNote = ""; then(o) } catch (e: IOException) { lastfmNote = "エラー: ${e.message}" }
        runCatching { lastfm = net.ask("lastfm_status") }
    } }
    suspend fun clearStats() { net.ask("stats_clear") }
}
/** A playlist that is only on this phone. */
fun isHere(id: String) = id.startsWith("LOCAL_")
const val HERE = "この端末だけ"
/** As barePlId in utils.js: the id without what opens it as a page. */
fun bare(id: String) = if (id.startsWith("VL")) id.drop(2) else id

/** On a connection that costs money. */
fun offline(c: Context) = (c.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager).activeNetwork == null
fun metered(c: Context) = (c.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager).isActiveNetworkMetered
