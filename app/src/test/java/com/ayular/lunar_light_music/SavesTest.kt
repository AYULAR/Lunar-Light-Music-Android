package com.ayular.lunar_light_music

import android.content.Context
import android.net.ConnectivityManager
import android.net.Uri
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.media3.common.C
import androidx.media3.datasource.BaseDataSource
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.cache.CacheDataSource
import androidx.media3.datasource.cache.CacheWriter
import androidx.test.core.app.ApplicationProvider
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File
import java.io.IOException

/** Songs as YouTube would give them: made-up bytes, with a connection that can break. */
class FakeSongs(private val size: Int = 150_000) {
    val opened = ArrayList<Pair<String, Long>>(); val refused = HashSet<String>(); var breakAt = -1L; var down = false; var grown = 0
    fun bytes(id: String, n: Int = size) = ByteArray(n) { (id.hashCode() + it * 31).toByte() }
    fun source(): DataSource = object : BaseDataSource(true) {
        private var id = ""; private var at = 0L; private var u: Uri? = null
        override fun open(s: DataSpec): Long { id = s.uri.schemeSpecificPart; at = s.position; u = s.uri; opened += id to at; if (down) throw IOException("通信がありません"); if (id in refused) throw IOException("X unplayable (ERROR: gone)"); return size + grown - at }
        override fun read(b: ByteArray, off: Int, n: Int): Int {
            if (breakAt in 1..at) { breakAt = -1; throw IOException("途中で切れました") }
            val left = (size + grown - at).toInt(); if (left <= 0) return C.RESULT_END_OF_INPUT
            val k = minOf(n, left, 10_000); bytes(id, size + grown).copyInto(b, off, at.toInt(), at.toInt() + k); at += k; return k
        }
        override fun getUri() = u
        override fun close() {}
    }
}
fun songInfo(id: String, list: String? = null, title: String = "曲 $id", artist: String = "歌手", face: String = "") = JSONObject().put("id", id).put("title", title).put("subtitle", "$artist • アルバム • 3:00").put("duration", "3:00").put("kind", "song").put("artistName", artist).put("playlistId", list ?: JSONObject.NULL).put("thumbnail", face)
fun listJson(kind: String, id: String, vararg songs: String) = JSONObject().put("kind", kind).put("title", "リスト $id").put("subtitle", "").put("thumbnail", "").put("sections", JSONArray().put(JSONObject().put("title", "収録曲").put("items", JSONArray(songs.map { songInfo(it, id) }))))

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class SavesTest {
    @get:Rule val tmp = TemporaryFolder()
    private val songs = FakeSongs(); private val asked = ArrayList<Pair<String, JSONObject>>(); private var down = false; private var woken = 0
    private fun saves() = Saves(tmp.root, songs::source, { c, a -> asked += c to a; if (a.optString("id") == "b") JSONObject("{ok:false,error:'歌詞が見つかりませんでした'}") else JSONObject("{ok:true,lines:['ら']}") }, { down }).also { it.wake = { on -> if (on) woken++ }; it.start() }
    private fun Saves.settle() = later {}.get()!!
    private fun list(kind: String, id: String, vararg s: String) = pageOf(listJson(kind, id, *s))
    private val never = { false }

    @Test fun listStays() = runBlocking { val s = saves(); s.keep(list("playlist", "VLPL1", "a", "b", "c"), "VLPL1"); s.settle(); assertEquals(1, woken); assertTrue(s.waiting())
        assertFalse(s.run(never)); assertEquals(setOf("a", "b", "c"), s.done); assertArrayEquals(songs.bytes("b"), s.file("b")!!.readBytes()); assertFalse(s.running)
        assertEquals("ら", s.lyrics("a")!!.getJSONArray("lines").getString(0)); assertNull(s.lyrics("b")); assertEquals(180, asked[0].second.getInt("duration"))
        // As after a new start of the app.
        val again = saves(); again.settle(); assertEquals(s.done, again.done); assertEquals(listOf("a", "b", "c"), again.tracks("PL1").map { it.id }); assertNotNull(again.find("playlist", "VLPL1")); assertEquals("プレイリスト • 3曲", again.all[0].item.subtitle)
        val n = asked.size; val o = songs.opened.size; assertFalse(again.run(never)); assertEquals("nothing twice", n to o, asked.size to songs.opened.size) }

    @Test fun brokenConnection() { val s = saves(); s.keep(list("album", "MP1", "a", "b"), "MP1"); s.settle(); songs.breakAt = 60_000
        assertFalse(s.run(never)); assertArrayEquals(songs.bytes("a"), s.file("a")!!.readBytes()); assertEquals("goes on where it broke", 60_000L, songs.opened[1].second)
        s.keep(trackOf(songInfo("c"))); s.settle(); down = true; songs.down = true; assertTrue("left for later", s.run(never)); assertNull(s.file("c")); assertTrue(s.failed.isEmpty()); assertTrue(File(tmp.root, "audio").list()!!.none { it.endsWith(".part") })
        down = false; songs.down = false; assertFalse(s.run(never)); assertNotNull(s.file("c")) }

    @Test fun refusedSongs() { val s = saves(); songs.refused += "b"; s.keep(list("playlist", "PL1", "a", "b", "c"), "PL1"); s.settle(); assertFalse(s.run(never)); assertEquals(setOf("a", "c"), s.done); assertEquals(setOf("b"), s.failed); assertFalse(s.waiting()); assertEquals(3, s.got(s.all[0]))
        songs.refused.clear(); s.keep(list("playlist", "PL1", "a", "b", "c"), "PL1"); s.settle(); assertTrue("asked for again", s.waiting()); assertFalse(s.run(never)); assertEquals(3, s.done.size)
        // YouTube refuses everything for a while: that is not held against the songs.
        val many = Array(9) { "x$it" }; songs.refused += many; s.keep(list("playlist", "PL2", *many), "PL2"); s.settle(); assertTrue(s.run(never)); assertTrue(s.failed.isEmpty()); assertTrue(s.waiting()) }

    @Test fun lettingGo() { val s = saves(); s.keep(list("playlist", "PL1", "a", "b"), "PL1"); s.keep(list("album", "MP1", "b", "c"), "MP1"); s.keep(trackOf(songInfo("a", "PL1"))); s.settle(); s.run(never); assertEquals("each only once", 3, songs.opened.size)
        s.drop(s.find("playlist", "PL1")!!); s.settle(); assertEquals(setOf("a", "b", "c"), s.done); s.drop(s.find("album", "MP1")!!); s.settle(); assertEquals(setOf("a"), s.done); assertNull(s.file("c"))
        s.dropAll(); s.settle(); assertTrue(s.done.isEmpty()); assertEquals(0, File(tmp.root, "audio").list()!!.size) }

    @Test fun stoppedMidway() { val s = saves(); s.keep(list("playlist", "PL1", "a", "b"), "PL1"); s.settle(); var n = 0; assertTrue(s.run({ ++n > 6 })); assertNull(s.file("b")); assertFalse(s.running); assertFalse(s.run(never)); assertEquals(2, s.done.size) }

    @Test fun catalogWithoutConnection() = runBlocking { val s = saves(); val answers = HashMap<String, String>(); var calls = 0
        val c = RemoteCatalog({ cmd, _ -> if (cmd != "playlists_here") { calls++; if (down) throw IOException("x") }; JSONObject(answers[cmd] ?: "{ok:false,error:'x'}") }, s) { down }
        fun answer(vararg l: String) { answers["playlist"] = JSONObject().put("ok", true).put("page", listJson("playlist", "PL1", *l)).toString() }
        answer("a", "b"); val p = c.page("playlist", "PL1", null); s.settle(); assertTrue("only looked at", s.all.isEmpty())
        s.keep(p, "PL1", p.whole); s.settle(); s.run(never)
        answer("b", "c"); c.page("playlist", "PL1", null); s.settle(); assertEquals("follows the list", listOf("b", "c"), s.all[0].ids); assertNull(s.file("a")); assertTrue(s.waiting()); s.run(never)
        down = true; calls = 0; val off = c.page("playlist", "VLPL1", null); assertTrue(off.local); assertEquals(listOf("b", "c"), off.sections[0].items.map { it.id }); assertEquals("PL1", off.sections[0].items[0].track!!.known("playlistId"))
        assertEquals(listOf("PL1"), c.page("library", "", null).sections[0].items.map { it.id }); assertEquals("no waiting", 0, calls)
        // The playlists that are only on the phone need no connection either, and come first.
        answers["playlists_here"] = "{ok:true,items:[{kind:'playlist',id:'LOCAL_1',title:'x'}]}"; assertEquals(listOf(listOf("LOCAL_1"), listOf("PL1")), c.page("library", "", null).sections.map { x -> x.items.map { it.id } }); assertEquals(0, calls)
        try { c.page("album", "MP9", null); fail() } catch (e: IOException) { }
        down = false; answers["library"] = "{ok:false,needsLogin:true,error:'x'}"; assertTrue(c.page("library", "", null).local) }

    @Test fun playingWithoutConnection() { val s = saves(); s.keep(list("playlist", "PL1", "a", "b", "c", "d"), "PL1"); s.settle(); songs.refused += "b"; s.run(never)
        val sound = FakePlayback(); val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        val m = PlayerModel(scope, sound); m.account = Account(scope) { _, _ -> throw IOException("x") }; m.saves = s; m.offline = { down }; m.here = { s.file(it.id) != null }; down = true
        val l = s.all[0].ids.map { trackOf(songInfo(it, "PL1")) }
        m.play(l[0]); val t0 = System.currentTimeMillis(); while (m.queue.size < 3 && System.currentTimeMillis() - t0 < 5000) Thread.sleep(10)
        assertEquals("the saved list lines up", listOf("a", "c", "d"), m.queue.map { it.id })
        m.playAll(l, false); m.next(); assertEquals("over what is not there", "c", m.track!!.id); sound.onEnded(); assertEquals("d", m.track!!.id)
        down = false; m.playAll(l, false); m.next(); assertEquals("b", m.track!!.id) }

    /** What the player reads: a saved song from its file, a song heard before from the cache; both without a connection. */
    @Test fun soundWithoutConnection() { val app = ApplicationProvider.getApplicationContext<Context>()
        Shadows.shadowOf(app.getSystemService(ConnectivityManager::class.java)).setDefaultNetworkActive(false); Shadows.shadowOf(app.getSystemService(ConnectivityManager::class.java)).setActiveNetworkInfo(null)
        assertTrue(offline(app)); val st = Streams.of(app); val s = saves(); st.saved = s::file; s.keep(trackOf(songInfo("a"))); s.settle(); s.run(never)
        val fill = CacheDataSource.Factory().setCache(st.cache).setUpstreamDataSourceFactory(songs::source).setCacheKeyFactory { it.uri.schemeSpecificPart }.createDataSource()
        CacheWriter(fill, DataSpec(songUri("heard")), null, null).cache()
        CacheWriter(fill, DataSpec(songUri("begun"), 0, 50_000), null, null).cache()
        assertTrue(st.here("a")); assertTrue(st.here("heard")); assertFalse(st.here("begun")); assertFalse(st.here("new"))
        fun all(id: String, from: Long = 0): ByteArray { val d = st.factory.createDataSource(); val n = d.open(DataSpec(songUri(id), from, C.LENGTH_UNSET.toLong())).toInt(); val b = ByteArray(n); var at = 0; while (at < n) at += d.read(b, at, n - at); d.close(); return b }
        assertArrayEquals(songs.bytes("a"), all("a")); assertArrayEquals(songs.bytes("a").drop(70_000).toByteArray(), all("a", 70_000)); assertArrayEquals(songs.bytes("heard"), all("heard"))
        try { all("new"); fail() } catch (e: IOException) { assertEquals("通信がありません", e.message) }
        // Saving takes what the cache has.
        val d = st.forKeeping(); assertEquals(150_000L, d.open(DataSpec(songUri("heard"), 0, C.LENGTH_UNSET.toLong()))); d.close() }

    /** What Android is asked for: a run on Wi-Fi unless the settings say otherwise, and none any more once nothing is wanted. */
    @Test fun job() { val app = ApplicationProvider.getApplicationContext<Context>(); val jobs = app.getSystemService(android.app.job.JobScheduler::class.java); val s = Saves.of(app)
        s.keep(list("playlist", "PL1", "a", "b"), "PL1"); s.settle(); var j = jobs.allPendingJobs.single(); assertEquals(android.app.job.JobInfo.NETWORK_TYPE_UNMETERED, j.networkType); assertTrue(j.isUserInitiated)
        app.getSharedPreferences("lunar", Context.MODE_PRIVATE).edit().putString("settings", Settings().apply { put("saveWifiOnly" to false) }.json()).commit()
        SaveJob.ask(app, true, anew = true); j = jobs.allPendingJobs.single(); assertEquals(android.app.job.JobInfo.NETWORK_TYPE_ANY, j.networkType)
        s.drop(s.all[0]); s.settle(); assertTrue(jobs.allPendingJobs.isEmpty()) }
}

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w412dp-h915dp-420dpi")
class SavesShotTest {
    @get:Rule val rule = createAndroidComposeRule<androidx.activity.ComponentActivity>()
    @get:Rule val tmp = TemporaryFolder()
    private fun tap(l: String) = rule.onAllNodesWithContentDescription(l)[0].performTouchInput { click() }
    private fun has(l: String) = rule.onAllNodes(hasContentDescription(l, substring = true)).fetchSemanticsNodes().isNotEmpty()

    private fun all(light: Boolean) { val c = if (light) "light" else "dark"; val songs = FakeSongs(); val app = ApplicationProvider.getApplicationContext<Context>()
        val art = File(tmp.root, "saved/art").apply { mkdirs() }
        val faces = DEMO.associate { d -> val u = "https://i.example/${d[0]}=w120-h120"; val n = java.security.MessageDigest.getInstance("SHA-1").digest(Pictures.urls(u, 544)[0].toByteArray()).joinToString("") { "%02x".format(it) }
            app.assets.open("demo/${d[0]}.jpg").use { i -> File(art, n).outputStream().use { i.copyTo(it) } }; d[0] to u }
        Pictures.saved(art) { true }
        val s = Saves(File(tmp.root, "saved"), songs::source, { _, _ -> JSONObject("{ok:true}") }).start()
        val st = Stage(rule, light = light, expanded = false); st.settle(1500)
        rule.runOnIdle { st.m.saves = s; st.catalog.change = { p -> if (p.kind != "playlist" && p.kind != "album") p else Page(p.kind, p.title, p.subtitle, p.description, p.art?.let { a -> Item(p.kind, faces.getValue(a.id.removePrefix("demo-")), "", "", art = a.art) }, p.owned, sections = p.sections.map { x -> Section(x.title, x.items.map { i -> Item(i.kind, i.id, i.title, i.subtitle, i.duration, i.track, i.art, songInfo(i.id, "PL1", i.title, i.track!!.artist, faces.getValue(i.id.removePrefix("demo-")))) }) }) } }
        rule.runOnIdle { st.nav.open(Item("playlist", "PL1", "夜更けの五曲", "")) }; st.settle(1500); st.shot("save-0-$c")
        tap("オフラインに保存"); rule.waitUntil(5000) { s.all.size == 1 }; s.run({ s.done.size >= 2 }); st.settle(1500); assertTrue(has("オフラインに保存中 2 / ")); st.shot("save-1-$c")
        s.run({ false }); st.settle(5000); assertTrue(has("オフラインに保存済み")); assertTrue(has("保存済み ")); st.shot("save-2-$c")
        tap("オフラインに保存済み"); st.settle(); assertTrue(has("オフライン保存を削除")); st.shot("save-3-$c"); rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }; st.settle()
        s.keep(trackOf(songInfo("demo-neon", null, "Neon Tide", "夜更かし楽団", faces.getValue("neon")))); s.later {}.get()
        tap("Library"); st.settle(1500); rule.onNodeWithText("保存済み").performScrollTo().performTouchInput { click() }; st.settle(1500); Thread.sleep(300); st.settle(); st.shot("save-4-$c")
        tap("Settings"); st.settle(1500); rule.runOnIdle { st.nav.list("settings:").requestScrollToItem(7) }; st.settle(); tap(SETTING_GROUPS[7]); st.settle(1500); assertTrue(has("Wi-Fiのときだけ保存する 有効")); st.shot("save-5-$c")
        tap("すべて削除"); st.settle(); assertEquals(2, s.all.size); tap("本当に削除しますか？（もう一度タップ）"); s.later {}.get(); st.settle(); assertTrue(s.all.isEmpty()) }
    @Test fun dark() = all(false)
    @Test fun light() = all(true)
}
