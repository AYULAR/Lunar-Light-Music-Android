package com.ayular.lunar_light_music

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.annotation.Config

/** Long playlists, whose first page comes before the rest. */
@RunWith(org.robolectric.RobolectricTestRunner::class)
@Config(sdk = [35])
class PlaylistTest {
    private val asked = ArrayList<Pair<String, JSONObject>>(); private var gate = CompletableDeferred<Unit>()
    private var broken = false; private var refuse = ""
    private fun song(i: Int) = JSONObject().put("id", "s$i").put("title", "曲 $i").put("subtitle", "歌手").put("kind", "song").put("playlistId", "PL1").put("setVideoId", "set$i").put("thumbnail", "")
    private val net = Net { cmd, a -> asked += cmd to a
        when (cmd) {
            "playlist" -> JSONObject().put("ok", true).put("page", JSONObject().put("kind", "playlist").put("owned", true).put("title", "長い").put("sections", JSONArray().put(JSONObject().put("title", "収録曲").put("items", JSONArray((0 until 100).map(::song))))).put("more", JSONObject().put("token", "t")))
            "playlist_rest" -> { gate.await(); if (broken) JSONObject("{ok:false,error:'x'}") else JSONObject().put("ok", true).put("subtitle", "250曲").put("items", JSONArray((100 until 250).map(::song))) }
            "playlists_for" -> JSONObject("{ok:true,items:[{id:'PLA',kind:'playlist',title:'あ',has:true},{id:'PLB',kind:'playlist',title:'い',has:false},{id:'PLC',kind:'playlist',title:'う',has:null}]}")
            refuse -> JSONObject("{ok:false,error:'x'}")
            else -> JSONObject("{ok:true}")
        } }
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
    private val m = PlayerModel(scope, FakePlayback()).also { it.account = Account(scope, net) }
    private val b = Browse(scope, RemoteCatalog(net)) { emptyList() }.also { m.listed = it::listed }
    private fun shown() = b.page!!.sections[0].items.map { it.track!! }
    private fun rests() = asked.count { it.first == "playlist_rest" }
    private fun whole() = (0 until 250).map { "s$it" }

    @Test fun aTappedSongBringsTheWholeList() { gate.complete(Unit); b.open(Place("playlist", "VLPL1")); assertEquals(250, shown().size)
        m.play(shown()[180]); assertEquals("s180", m.track!!.id); assertEquals(whole(), m.queue.map { it.id }); assertFalse(asked.any { it.first == "up_next" })
        m.play(shown()[3]); assertEquals("jumped to", 3, m.queue.indexOf(m.track)); assertEquals(250, m.queue.size) }

    @Test fun playedBeforeTheRestIsThere() { b.open(Place("playlist", "VLPL1")); assertEquals(100, shown().size)
        m.playAll(shown(), false, "PL1"); assertEquals(100, m.queue.size)
        b.back(); gate.complete(Unit)
        assertEquals("also once the screen is left", whole(), m.queue.map { it.id }); assertEquals("fetched once", 1, rests())
        b.open(Place("playlist", "VLPL1")); assertEquals("all of it is there the next time", 250, shown().size) }

    @Test fun anotherQueueIsLeftAlone() { b.open(Place("playlist", "VLPL1")); m.playAll(shown(), false, "PL1"); m.playAll(shown().take(2), false); gate.complete(Unit); assertEquals(2, m.queue.size) }
    @Test fun clearedStaysCleared() { b.open(Place("playlist", "VLPL1")); m.play(shown()[0]); m.clearUpcoming(); gate.complete(Unit); assertEquals(1, m.queue.size) }
    @Test fun noRest() { broken = true; gate.complete(Unit); b.open(Place("playlist", "VLPL1")); m.play(shown()[5]); assertEquals(100, m.queue.size); assertNull(b.error) }

    private fun edits(c: String) = asked.filter { it.first == c }.map { it.second }
    private val own = Playlist("VLPL1", "", "", "", emptyList())
    private fun seen() = b.shown(b.page!!)[0].items
    private fun open() { gate.complete(Unit); m.veil = b::veil; m.removed = b::removed; m.songsOf = b::songsOf; b.open(Place("playlist", "VLPL1")) }

    @Test fun removalCanBeTakenBack() { open(); val l = shown()
        m.removeFromPlaylist(own, l[7]); assertEquals("gone at once", 249, seen().size); assertTrue("not yet at YouTube Music", edits("playlist_remove").isEmpty())
        m.toast!!.undo!!(); assertEquals("in its old place", "s7", seen()[7].id); m.finishRemoval(); assertTrue(edits("playlist_remove").isEmpty())
        m.removeFromPlaylist(own, l.subList(3, 5)); m.finishRemoval(); val e = edits("playlist_remove").single().getJSONArray("entries"); assertEquals(2, e.length()); assertEquals("set3", e.getJSONObject(0).getString("setVideoId")); assertEquals(248, seen().size); assertNull(m.toast) }
    @Test fun aNewRemovalFinishesTheLast() { open(); m.removeFromPlaylist(own, shown()[1]); m.removeFromPlaylist(own, shown()[2]); assertEquals(1, edits("playlist_remove").size); m.visible = true; m.visible = false; assertEquals("also when the app is left", 2, edits("playlist_remove").size) }
    @Test fun aRefusedRemovalComesBack() { open(); refuse = "playlist_remove"; m.removeFromPlaylist(own, shown()[1]); m.finishRemoval(); assertEquals(250, seen().size); assertEquals("削除できませんでした", m.toast!!.title) }

    @Test fun sortedAndSifted() { open(); val s = b.sift()
        s.query = "曲 24"; assertEquals(listOf("s24", "s124", "s224") + (240..249).map { "s$it" }, seen().map { it.id }); m.play(seen()[2].track!!); assertEquals("what is seen is what plays", 13, m.queue.size); assertEquals("s224", m.track!!.id)
        s.close(); m.play(shown()[24]); assertEquals("the whole list again", 250, m.queue.size)
        s.order = Order.Title; assertEquals(b.shown(b.page!!)[0].items.map { it.title }.toSet().size, 250); m.play(seen()[0].track!!); assertEquals(seen().map { it.id }, m.queue.map { it.id }) }
    @Test fun sortedBeforeTheRestIsThere() { b.open(Place("playlist", "VLPL1")); b.sift().order = Order.Title; m.play(shown()[5]); val t = m.track; gate.complete(Unit); assertEquals(seen().map { it.id }, m.queue.map { it.id }); assertSame(t, m.track); assertTrue(t in m.queue) }
    @Test fun kindIsNoSinger() {
        for ((sub, singer) in listOf("曲 • まかろり" to "まかろり", "sanoma • 2.6万回視聴" to "sanoma", "曲" to "曲"))
            assertEquals(singer, trackOf(JSONObject().put("id", "a").put("title", "t").put("subtitle", sub)).artist)
    }
    @Test fun lettersOfEveryKind() { assertEquals(plain("ヨルニカケル ＡＢＣ"), plain("よるにかける abc")) }

    @Test fun playedWithoutOpening() { open(); b.back(); val i = Item("playlist", "VLPL1", "長い", ""); m.withPlaylist(i, "play"); assertEquals(250, m.queue.size); assertEquals("s0", m.track!!.id); m.withPlaylist(i, "next"); assertEquals(500, m.queue.size); assertEquals("s0", m.queue[1].id); m.withPlaylist(i, "mix"); assertTrue(m.shuffle); assertEquals(250, m.queue.size); assertEquals("fetched once", 1, asked.count { it.first == "playlist" }) }

    @Test fun movedSongs() { open(); val l = b.page!!.sections[0].items; b.moved(l[5], l[1]); m.moveInPlaylist("VLPL1", l[5].track!!, l[1].track) { }
        assertEquals(listOf("s0", "s5", "s1", "s2"), seen().take(4).map { it.id }); edits("playlist_move").single().let { assertEquals("set5", it.getString("setVideoId")); assertEquals("set1", it.getString("before")) }
        b.moved(l[0], null); m.moveInPlaylist("VLPL1", l[0].track!!, null) { }; assertEquals("s0", seen().last().id); assertFalse(edits("playlist_move").last().has("before")) }

    @Test fun filing() = kotlinx.coroutines.runBlocking { open()
        val p = m.picksFor(shown().take(2)); assertEquals(listOf(true, false, null), p.map { it.has }); assertEquals("s1", edits("playlists_for").single().getJSONArray("videoIds").getString(1))
        val told = ArrayList<Pick>(); m.lookInside(shown().take(2), p) { told += it }; assertEquals("only the one that is not known is read", listOf("PLC" to true), told.map { it.id to it.has })
        m.refile(shown().take(2), listOf(p[1], p[2]), listOf(p[0])); assertEquals(listOf("PLB", "PLC"), edits("playlist_add").map { it.getString("id") }); assertEquals("PLA", edits("playlist_remove").single().getString("id"))
        assertEquals("used last, shown first", listOf("PLB", "PLC", "PLA"), m.picksFor(shown().take(1)).map { it.id }) }
}
