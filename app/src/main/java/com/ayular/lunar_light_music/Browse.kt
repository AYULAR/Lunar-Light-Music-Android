package com.ayular.lunar_light_music

import android.content.Context
import android.graphics.ImageDecoder
import android.util.LruCache
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException
import java.util.Calendar
import kotlin.math.min
import kotlin.math.roundToInt

/** `kind`: song, video, playlist, album or artist. */
class Item(val kind: String, val id: String, val title: String, val subtitle: String, val duration: String = "", val track: Track? = null, val art: Picture? = null, val info: JSONObject? = null) {
    val playable get() = kind == "song" || kind == "video"
}
class Section(val title: String, val items: List<Item>)
class Page(val kind: String, val title: String, val subtitle: String = "", val description: String = "", val art: Item? = null, val owned: Boolean = false, val picks: List<Item> = emptyList(), val sections: List<Section> = emptyList(),
    /** There is more to load after what is here; what a playlist needs for it. */
    val more: JSONObject? = null,
    /** From the phone, because there was no connection. */
    val local: Boolean = false) {
    /** Without a login only the first hundred or so of a playlist come, and nothing says so. */
    val whole get() = more == null && (kind != "playlist" || sections.sumOf { it.items.size } < 90)
    fun here() = Page(kind, title, subtitle, description, art, owned, picks, sections, null, true)
    fun with(sections: List<Section>, more: JSONObject?, subtitle: String = this.subtitle) = Page(kind, title, subtitle, description, art, owned, picks, sections, more, local)
}
class Found(val songs: List<Item>, val videos: List<Item>, val albums: List<Item>, val artists: List<Item>, val playlists: List<Item>, val more: Boolean = false) {
    fun copy(songs: List<Item>, videos: List<Item>) = Found(songs, videos, albums, artists, playlists, more)
    val total get() = songs.size + videos.size + albums.size + artists.size + playlists.size
}

/** Where the browsing screens get their contents. */
interface Catalog {
    suspend fun page(kind: String, id: String): Page
    suspend fun search(q: String, filter: String): Found
    suspend fun suggest(q: String): Pair<List<String>, List<Item>>

    /** How long a page stays as it is before it is loaded again, in milliseconds; null: it is not kept at all. */
    fun keeps(kind: String): Long? = if (kind == "home" || kind == "library" || kind == "history") 0 else null
    /** `from` is the card that was tapped. */
    suspend fun page(kind: String, id: String, from: Item?): Page = page(kind, id)
    /** What was there the last time the app ran, to look at until the new one has come. */
    suspend fun kept(kind: String, id: String): Page? = null
    /** The page with its next part. */
    suspend fun more(p: Page, id: String): Page = p
    /** All results of a search whose first ones have `more`. */
    suspend fun rest(q: String, filter: String): Found = search(q, filter)
}

/** Made-up contents, and the playlists and songs that are really on the phone. */
class DemoCatalog(private val context: Context, private val m: PlayerModel) : Catalog {
    private val d by lazy { JSONObject(context.assets.open("demo/pages.json").bufferedReader().use { it.readText() }) }
    private fun <T> JSONArray.all(f: (Int) -> T) = List(length(), f)
    private fun song(id: String, kind: String = "song"): Item {
        val s = d.getJSONObject("songs").getJSONArray(id)
        val t = m.tracks.first { it.id == "demo-$id" }
        return Item(kind, t.id, s.getString(0), "${s.getString(1)} • ${s.getString(2).ifEmpty { "シングル" }} • 1:35", "1:35", t, t.art)
    }
    private fun own(t: Track) = Item("song", t.id, t.title, listOf(t.artist, t.album).filter { it.isNotEmpty() }.joinToString(" • "), "", t, t.art)
    private fun card(a: JSONArray) = Item(a.getString(0), a.getString(1), a.getString(2), a.getString(3), art = a.getString(4).ifEmpty { null }?.let { n -> { ImageDecoder.createSource(context.assets, "demo/$n.jpg") } })
    private fun songs(a: JSONArray?) = a?.all { song(a.getString(it)) }.orEmpty()
    private fun cards(a: JSONArray?) = a?.all { card(a.getJSONArray(it)) }.orEmpty()
    private fun sections(a: JSONArray) = a.all { a.getJSONObject(it).let { s -> Section(s.getString("title"), songs(s.optJSONArray("songs")) + cards(s.optJSONArray("cards"))) } }

    override suspend fun page(kind: String, id: String): Page = when (kind) {
        "home" -> {
            val picks = songs(d.getJSONArray("quick")); val ids = picks.map { it.id }.toSet()
            // The feed's own first songs go when the tiles above already show most of them.
            val secs = sections(d.getJSONArray("home")).toMutableList()
            val i = secs.indexOfFirst { s -> s.items.any { it.playable } }
            if (i >= 0) { val n = secs[i].items.count { it.id in ids }; if (n >= maxOf(3f, secs[i].items.size / 2f)) secs.removeAt(i) }
            Page("home", greeting(), picks = picks, sections = secs)
        }
        "library" -> {
            val files = m.tracks.filter { it.id.startsWith("content:") }.map(::own)
            val mine = m.playlists.map { p -> Item("playlist", p.id, p.title, "プレイリスト • ${p.songs.size}曲", art = p.songs.firstOrNull()?.art) }
            Page("library", "ライブラリ", sections = listOf(Section("", cards(d.getJSONArray("library")) + mine + songs(d.getJSONArray("librarySongs")) + files)))
        }
        "history" -> Page("history", "履歴", sections = sections(d.getJSONArray("history")))
        "artist" -> d.getJSONObject("artist").let { Page("artist", it.getString("title"), it.getString("subtitle"), it.getString("description"), hero(it), sections = sections(it.getJSONArray("sections"))) }
        "album" -> d.getJSONObject("album").let { Page("album", it.getString("title"), it.getString("subtitle"), art = hero(it), sections = listOf(Section("", songs(it.getJSONArray("songs"))))) }
        "playlist" -> m.playlists.firstOrNull { it.id == id }?.let { p ->
            Page("playlist", p.title, "${p.songs.size}曲", p.description, p.songs.firstOrNull()?.let(::own), true, sections = listOf(Section("", p.songs.map(::own))))
        } ?: d.getJSONObject("playlist").let { Page("playlist", it.getString("title"), it.getString("subtitle"), it.getString("description"), hero(it), true, sections = listOf(Section("", songs(d.getJSONArray("list"))))) }
        else -> Page(kind, if (kind == "stats") "統計" else "設定")
    }
    private fun hero(o: JSONObject) = song(o.getString("art"))

    override suspend fun search(q: String, filter: String): Found = d.getJSONObject("search").let { s ->
        fun on(f: String) = filter == "all" || filter == f
        fun has(i: Item) = q == "月" || i.title.contains(q, true) || i.subtitle.contains(q, true)
        Found(if (on("song")) (songs(s.getJSONArray("songs")) + m.tracks.filter { it.id.startsWith("content:") }.map(::own).filter { it.title.contains(q, true) || it.subtitle.contains(q, true) }).filter(::has) else emptyList(),
            if (on("video")) s.getJSONArray("videos").let { a -> a.all { song(a.getString(it), "video") } }.filter(::has) else emptyList(),
            if (on("album")) cards(s.getJSONArray("albums")).filter(::has) else emptyList(), if (on("artist")) cards(s.getJSONArray("artists")).filter(::has) else emptyList(),
            if (on("playlist")) cards(s.getJSONArray("playlists")).filter(::has) else emptyList())
    }
    override suspend fun suggest(q: String): Pair<List<String>, List<Item>> {
        if (q == "月") return d.getJSONArray("suggest").let { a -> a.all { a.getString(it) } } to listOf(song("neon"))
        val t = m.tracks.filter { it.title.contains(q, true) || it.artist.contains(q, true) }
        return t.map { it.title }.take(5) to t.take(3).map(::own)
    }
}

fun greeting(hour: Int = Calendar.getInstance().get(Calendar.HOUR_OF_DAY)) = if (hour in 4..10) "おはようございます" else if (hour in 11..16) "こんにちは" else "こんばんは"

/** Counts how often the connection came back; pictures that are missing are then asked for again. */
object Online { var back by mutableIntStateOf(0) }

/** Small pictures for lists, no larger than they are shown. */
object Thumbs {
    private val cache = object : LruCache<String, ImageBitmap>(24 shl 20) { override fun sizeOf(key: String, v: ImageBitmap) = v.width * v.height * 4 }
    private val work = Dispatchers.Default.limitedParallelism(2)
    fun cached(id: String, px: Int): ImageBitmap? = cache["$id@$px"]
    private val fetch = Dispatchers.IO.limitedParallelism(6)
    suspend fun load(id: String, px: Int, art: Picture): ImageBitmap? = cached(id, px) ?: withContext(fetch) { runCatching { art(px) }.getOrNull() }?.let { src -> withContext(work) {
        runCatching {
            src.let { ImageDecoder.decodeBitmap(it) { d, info, _ ->
                val s = min(1f, px / min(info.size.width, info.size.height).toFloat())
                if (s < 1) d.setTargetSize((info.size.width * s).roundToInt().coerceAtLeast(1), (info.size.height * s).roundToInt().coerceAtLeast(1))
                d.memorySizePolicy = ImageDecoder.MEMORY_POLICY_DEFAULT
            } }.asImageBitmap()
        }.getOrNull()
    } }?.also { cache.put("$id@$px", it) }
}

private val EARLY = setOf("playlist", "album", "artist")

class Place(val kind: String, val id: String = "", val item: Item? = null, val query: String = "", val filter: String = "all") { val key get() = if (kind == "search") "search" else "$kind:$id" }

/** Which screen is open, the way back, and where each screen was scrolled to. */
@Stable
class Browse(private val scope: CoroutineScope, private val catalog: Catalog, private val recentStore: (List<String>?) -> List<String>) {
    var place by mutableStateOf(Place("home")); private set
    private val behind = mutableStateListOf<Place>()
    val canBack get() = behind.isNotEmpty()
    var page by mutableStateOf<Page?>(null); private set
    var error by mutableStateOf<String?>(null); private set
    var found by mutableStateOf<Found?>(null); private set
    /** What the library shows: its playlists first. */
    var chip by mutableStateOf("playlist")
    /** Changes with every screen that should come in with its little animation. */
    var entrance by mutableStateOf(0); private set
    /** The page is only there for those who are signed in. */
    var needsLogin by mutableStateOf(false); private set
    private class Kept(val page: Page, val at: Long)
    private val lists = HashMap<String, LazyListState>()
    private val pages = object : LinkedHashMap<String, Kept>(16, .75f, true) { override fun removeEldestEntry(e: MutableMap.MutableEntry<String, Kept>) = size > 30 }
    /** A page from the phone is asked for again as soon as it is opened again. */
    private fun keepPage(p: Place, got: Page) { pages[p.key] = Kept(got, if (got.local) now() - (catalog.keeps(p.kind) ?: 0) else now()) }
    private fun now() = android.os.SystemClock.elapsedRealtime()
    /** Pages that are asked for before they are tapped. */
    private class Ahead(val job: Deferred<Kept?>) { var got: Kept? = null }
    private val ahead = object : LinkedHashMap<String, Ahead>() { override fun removeEldestEntry(e: MutableMap.MutableEntry<String, Ahead>) = size > 30 }
    private val slots = Semaphore(2)
    fun list(key: String) = lists.getOrPut(key) { LazyListState() }
    private var job: Job? = null

    var typed by mutableStateOf("")
    var recents by mutableStateOf(recentStore(null)); private set
    var suggested by mutableStateOf<Pair<List<String>, List<Item>>?>(null); private set
    var lately by mutableStateOf(emptyList<Item>()); private set
    private var suggestJob: Job? = null

    init { load(Place("home")) }

    // ---- pages that are asked for before they are tapped ----
    /** Whether the connection is one for that. */
    var early: () -> Boolean = { false }
    /** A card has been on screen for a moment; cancelled when it leaves before its turn has come. */
    suspend fun seen(i: Item) {
        val key = Place(i.kind, i.id).key
        fun wanted() = i.id.isNotEmpty() && i.kind in EARLY && early() && key !in pages && key !in ahead
        if (!wanted()) return
        slots.acquire()
        if (!wanted()) { slots.release(); return }
        val a = Ahead(scope.async { try { Kept(catalog.page(i.kind, i.id, i), now()).takeIf { !it.page.local } } catch (_: IOException) { null } })
        ahead[key] = a
        a.job.invokeOnCompletion { slots.release() }
        scope.launch { a.got = a.job.await(); if (a.got == null && ahead[key] === a) ahead.remove(key) }
    }
    /** Hands out what came ahead, once. */
    private fun ahead(p: Place) = ahead.remove(p.key)?.takeIf { a -> a.got.let { it == null || now() - it.at < (catalog.keeps(p.kind) ?: 0) } }
    private fun drop(kind: String) { for (m in listOf(pages, ahead)) m.keys.removeAll { it.startsWith("$kind:") } }

    private fun load(p: Place, again: Boolean = false) {
        job?.cancel(); place = p; error = null; needsLogin = false; moreJob?.cancel()
        if (p.kind == "search") {
            typed = p.query; page = null
            if (p.query.isEmpty()) { found = null; return }
            found = null; entrance++
            job = scope.launch { try { found = catalog.search(p.query, p.filter) } catch (e: IOException) { error = e.message ?: "不明なエラー"; return@launch }
                if (found?.more == true) try { found = catalog.rest(p.query, p.filter) } catch (_: IOException) { } }
            return
        }
        val kept = if (again) null else pages[p.key]; val keep = catalog.keeps(p.kind)
        val before = if (kept == null && !again) ahead(p) else null
        page = kept?.page ?: before?.got?.page; if (kept == null) entrance++
        // Left before all of a long list was there: the rest is still wanted.
        if (kept != null && keep != null && now() - kept.at < keep && (p.kind == "home" || kept.page.more == null)) return
        job = scope.launch {
            try {
                if (kept == null && !again && page == null) page = catalog.kept(p.kind, p.id)
                var got = before?.job?.await()?.page ?: catalog.page(p.kind, p.id, p.item)
                if (keep != null) keepPage(p, got)
                if (p.kind == "library" && got.local && chip == "playlist") chip = "all" // Without a connection, everything that is on the phone.
                // Never swapped under a finger, nor away from where the person has scrolled to: it is there the next time.
                val l = list(p.key); if (page == null || !l.isScrollInProgress && l.firstVisibleItemIndex == 0 && l.firstVisibleItemScrollOffset < 24) page = got
                if (p.kind != "home" && got.more != null) { got = whole(got, p.id); if (keep != null) pages[p.key] = Kept(got, now()); page = got }
            } catch (e: IOException) { if (page == null) { needsLogin = e is LoginNeeded; error = e.message ?: "不明なエラー" } }
        }
    }
    private var ending: Pair<Page, Deferred<Result<Page>>>? = null
    /** All of a long list. Fetched once for the screen and the queue, and to its end even if the screen is left. */
    private suspend fun whole(p: Page, id: String): Page {
        val d = ending?.takeIf { it.first === p }?.second ?: scope.async { try { Result.success(catalog.more(p, id)) } catch (e: IOException) { Result.failure(e) } }.also { ending = p to it }
        return d.await().getOrThrow()
    }
    /** The songs of the list on screen, if it is this one. */
    fun listed(list: String): Listed? {
        val at = place; val p = page ?: return null
        if (at.kind != "playlist" && at.kind != "album" || bare(at.id) != list) return null
        val s = sift(at.key); val q = s.query; val o = s.order
        fun Page.songs() = shown(this, at, q, o).flatMap { it.items }.mapNotNull { it.track }
        return Listed(p.songs(), if (p.more == null) null else { { whole(p, at.id).songs() } }, s.sign)
    }
    /** The songs of a playlist that is not open. */
    suspend fun songsOf(i: Item): Listed {
        val at = Place(i.kind, i.id, i)
        val p = pages[at.key]?.page ?: (ahead(at)?.job?.await()?.page ?: catalog.page(i.kind, i.id, i)).also { pages[at.key] = Kept(it, now()) }
        fun Page.songs() = shown(this, at, "", Order.Own).flatMap { it.items }.mapNotNull { it.track }
        return Listed(p.songs(), if (p.more == null) null else { { whole(p, at.id).songs() } })
    }

    // ---- what is looked for in a playlist, and what was just taken out of it ----
    private val sifts = HashMap<String, Sift>()
    fun sift(key: String = place.key) = sifts.getOrPut(key) { Sift() }
    var gone by mutableStateOf(emptySet<String>()); private set
    fun spot(list: String, t: Track) = t.known("setVideoId").ifEmpty { "${bare(list)}/${t.id}" }
    /** Takes songs off the screen, or puts them back. */
    fun veil(list: String, l: List<Track>, on: Boolean) { val s = l.map { spot(list, it) }.toSet(); gone = if (on) gone + s else gone - s }
    /** They are out of the playlist for good. A place that YouTube Music has named never comes back; a song may. */
    fun removed(list: String, l: List<Track>) { if (l.any { it.known("setVideoId").isEmpty() }) { drop("playlist"); scope.launch { if (place.kind == "playlist") refresh(); veil(list, l, false) } } }
    /** Puts a song of the open playlist before another, or at its end. */
    fun moved(i: Item, before: Item?) {
        val p = page ?: return; val s = p.sections.firstOrNull { i in it.items } ?: return
        val l = s.items - i; val at = if (before == null) l.size else l.indexOf(before); if (at < 0) return
        val n = p.with(p.sections.map { if (it === s) Section(s.title, l.take(at) + i + l.drop(at)) else it }, p.more)
        page = n; pages[place.key]?.let { pages[place.key] = Kept(n, it.at) }
    }
    fun shown(p: Page, at: Place = place, query: String = sift(at.key).query, order: Order = sift(at.key).order): List<Section> {
        if (at.kind != "playlist") return p.sections
        return p.sections.map { s -> Section(s.title, sift(at.key).view(if (gone.isEmpty()) s.items else s.items.filter { i -> i.track == null || spot(at.id, i.track) !in gone }, query, order)) }
    }
    private var moreJob: Job? = null
    /** The end of the home screen is near. */
    fun more() {
        val p = page ?: return; val at = place
        if (at.kind != "home" || p.more == null || moreJob?.isActive == true) return
        moreJob = scope.launch {
            try { val got = catalog.more(p, at.id); if (page === p) { page = got; pages[at.key] = Kept(got, pages[at.key]?.at ?: now()) } } catch (_: IOException) { kotlinx.coroutines.delay(5000) }
        }
    }
    /** Everything a card stands for; null when it cannot be had. */
    fun whole(i: Item, then: (Page?) -> Unit) { scope.launch { then(try { var got = catalog.page(i.kind, i.id, i); if (got.more != null) got = catalog.more(got, i.id); got } catch (_: IOException) { null }) } }
    fun retry() = load(place, true)
    /** The connection is back: what it did not bring is asked for again. */
    fun online() {
        val p = place
        if (error != null) { if (!needsLogin) retry() }
        // The home screen of the last time is still there.
        else if (p.kind == "home" && page != null && pages[p.key] == null && job?.isActive != true) list(p.key).let { l -> if (l.firstVisibleItemIndex == 0 && l.firstVisibleItemScrollOffset < 24) scope.launch { refresh() } }
    }
    /** Loads the screen again without taking it away; the pull at the top. */
    suspend fun refresh() { val p = place; try { var got = catalog.page(p.kind, p.id, p.item); if (p.kind != "home" && got.more != null) got = catalog.more(got, p.id); if (place === p) { moreJob?.cancel(); keepPage(p, got); page = got; error = null; needsLogin = false } } catch (_: IOException) { } }

    fun open(p: Place) { behind.add(place); if (p.kind == "library" && place.kind != "library" && chip != "playlist") { chip = "playlist"; list(p.key).requestScrollToItem(0) }; load(p) }
    fun open(i: Item) = open(Place(i.kind, i.id, i))
    fun back() { if (behind.isNotEmpty()) load(behind.removeAt(behind.lastIndex)) }

    /** What the settings allow to be kept and shown. */
    var keepSearches: () -> Boolean = { true }; var showLately: () -> Boolean = { true }
    /** Takes an invitation that was pasted into the search. */
    var invited: (String) -> Boolean = { false }
    fun search(q: String, filter: String = "all") {
        if (q.isEmpty()) return
        if (invited(q)) { typed = ""; return }
        if (keepSearches()) remember((listOf(q) + recents.filter { it != q }).take(8))
        lists.remove("search")
        if (place.kind == "search") load(Place("search", query = q, filter = filter)) else open(Place("search", query = q, filter = filter))
    }
    fun filter(f: String) { if (place.query.isNotEmpty()) { lists.remove("search"); load(Place("search", query = place.query, filter = f)) } }
    fun openSearch() { if (place.kind != "search") open(Place("search")) }
    fun remember(l: List<String>) { recents = recentStore(l) }

    fun suggest(q: String, wait: Boolean) {
        suggestJob?.cancel()
        suggestJob = scope.launch {
            if (wait) kotlinx.coroutines.delay(250)
            try {
                if (q.isEmpty()) { suggested = null; lately = if (!showLately()) emptyList() else history().sections.firstOrNull()?.items.orEmpty().take(5) } else suggested = catalog.suggest(q)
            } catch (e: IOException) { android.util.Log.w("browse", "suggest: ${e.message}"); suggested = null }
        }
    }
    private suspend fun history(): Page {
        val keep = catalog.keeps("history") ?: 0
        return pages["history:"]?.takeIf { now() - it.at < keep }?.page ?: catalog.page("history", "").also { pages["history:"] = Kept(it, now()) }
    }
    fun forget(kind: String) { drop(kind); if (place.kind == kind) load(place) }
    /** Loads what is on screen again and swaps it in place. */
    fun renew(kind: String) { drop(kind); if (place.kind == kind) scope.launch { refresh() } }
    /** Someone else is signed in: nothing of before may stay. */
    fun forgetAll() { pages.clear(); ahead.clear(); lately = emptyList(); load(place) }
}
