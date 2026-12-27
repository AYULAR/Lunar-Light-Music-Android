package com.ayular.lunar_light_music

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.annotation.Config

/** The connection to YouTube Music with made-up answers in the shape of the real ones. */
@RunWith(org.robolectric.RobolectricTestRunner::class)
@Config(sdk = [35])
class RemoteTest {
    private val asked = ArrayList<Pair<String, JSONObject>>(); private val answers = HashMap<String, String>()
    private val net = Net { cmd, a -> asked += cmd to a; JSONObject(answers[cmd] ?: "{ok:true}") }
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
    private fun song(id: String, list: String? = null) = JSONObject().put("id", id).put("title", "曲 $id").put("subtitle", "歌手 • アルバム • 3:00").put("kind", "song").put("artistName", "歌手").put("artistId", "UC1").put("albumId", "MP1").put("playlistId", list ?: JSONObject.NULL).put("thumbnail", "")
    private fun songs(vararg id: String) = JSONArray(id.map { song(it) })
    private val sound = FakePlayback()
    private fun model() = PlayerModel(scope, sound).also { it.account = Account(scope, net) }
    private fun PlayerModel.ids() = queue.map { it.id }

    @Test fun oneSongBringsTheRest() { val m = model()
        answers["up_next"] = JSONObject().put("ok", true).put("items", songs("z", "a", "b", "c")).toString()
        m.play(trackOf(song("a", "PL9"))); assertEquals(listOf("z", "a", "b", "c"), m.ids()); assertEquals(1, m.queue.indexOf(m.track)); assertEquals("PL9", asked.last { it.first == "up_next" }.second.getString("list"))
        // Another song of the same list is only jumped to.
        val before = asked.count { it.first == "up_next" }; m.play(trackOf(song("c", "PL9"))); assertEquals("c", m.track!!.id); assertEquals(4, m.queue.size); assertEquals(before, asked.count { it.first == "up_next" })
        m.next(); assertEquals("the end stays the end", "c", m.track!!.id)
        m.radio(trackOf(song("b"))); assertEquals("RDAMVMb", m.queueList); assertEquals("b", m.track!!.id) }

    @Test fun lastSongEnds() { val m = model(); m.playAll(listOf(trackOf(song("a")), trackOf(song("b"))), false); sound.onEnded(); assertEquals("b", m.track!!.id); sound.onEnded(); assertEquals("b", m.track!!.id); assertFalse(m.playing)
        sound.log.clear(); m.toggle(); assertEquals(listOf("seek 0.0", "playing true"), sound.log) }

    @Test fun shuffleHearsEachOnce() { val m = model(); m.playAll(List(9) { trackOf(song("$it")) }, true)
        val order = arrayListOf(m.track!!.id); repeat(8) { m.next(); order += m.track!!.id }; assertEquals(9, order.toSet().size); m.next(); assertEquals(order[8], m.track!!.id)
        sound.pos = 0.0; m.prev(); assertEquals("the way back", order[7], m.track!!.id); sound.pos = 0.0; m.prev(); assertEquals(order[6], m.track!!.id); m.next(); assertEquals(order[7], m.track!!.id) }

    @Test fun pages() = runBlocking { val c = RemoteCatalog(net)
        answers["home"] = JSONObject().put("ok", true).put("page", JSONObject().put("kind", "home").put("hasMore", true).put("quickPicks", songs("q")).put("sections", JSONArray().put(JSONObject().put("title", "棚").put("items", songs("a"))))).toString()
        val home = c.page("home", "", null); assertEquals("q", home.picks.single().id); assertNotNull(home.more)
        answers["home_more"] = JSONObject().put("ok", true).put("hasMore", false).put("sections", JSONArray().put(JSONObject().put("title", "棚").put("items", songs("a"))).put(JSONObject().put("title", "次").put("items", songs("b")))).toString()
        val more = c.more(home, ""); assertEquals("the same shelf comes once", listOf("棚", "次"), more.sections.map { it.title }); assertNull(more.more)
        answers["playlist"] = JSONObject().put("ok", true).put("page", JSONObject().put("kind", "playlist").put("owned", true).put("title", "p").put("sections", JSONArray().put(JSONObject().put("title", "").put("items", songs("a")))).put("more", JSONObject().put("token", "t").put("secs", 5))).toString()
        answers["playlist_rest"] = JSONObject().put("ok", true).put("items", songs("b", "c")).put("subtitle", "3曲").put("complete", true).toString()
        val p = c.more(c.page("playlist", "PL1", null), "PL1"); assertEquals(3, p.sections[0].items.size); assertEquals("3曲", p.subtitle); assertTrue(p.owned); assertEquals("t", asked.last().second.getJSONObject("more").getString("token"))
        answers["library"] = "{ok:false,needsLogin:true,error:'x'}"
        try { c.page("library", "", null); fail() } catch (e: LoginNeeded) { } }

    @Test fun account() { val m = model(); var told = 0; m.onPlaylists = { told++ }; val t = trackOf(song("a")); m.play(t)
        m.addToPlaylist(Playlist("PL1", "夜", "", "", emptyList()), t); assertEquals("プレイリストに追加しました", m.toast!!.title); assertEquals(1, told)
        answers["playlist_add"] = "{ok:false,error:'ログインが必要です'}"; m.addToPlaylist(Playlist("PL1", "夜", "", "", emptyList()), t); assertEquals("追加できませんでした", m.toast!!.title); assertEquals("ログインが必要です", m.toast!!.artist); assertEquals(1, told)
        answers["like"] = "{ok:false,liked:false,error:'x'}"; m.toggleLike(); assertFalse("the account refused", "a" in m.liked)
        answers["like"] = "{ok:true,liked:true}"; m.toggleLike(); assertTrue("a" in m.liked) }

    @Test fun pictureAddresses() {
        assertEquals("https://lh3.googleusercontent.com/x=w544-h544-l90-rj", Pictures.urls("https://lh3.googleusercontent.com/x=w60-h60-l90-rj", 432).single())
        assertEquals("https://lh3.googleusercontent.com/x=w1200-h1200-l90-rj", Pictures.urls("https://lh3.googleusercontent.com/x=w60-h60-l90-rj", 1200).single())
        assertTrue(Pictures.urls("https://i.ytimg.com/vi/abcdefghijk/sddefault.jpg?sqp=1", 120)[0].endsWith("/abcdefghijk/mqdefault.jpg")) }
}
