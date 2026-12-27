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
    private var broken = false
    private fun song(i: Int) = JSONObject().put("id", "s$i").put("title", "曲 $i").put("subtitle", "歌手").put("kind", "song").put("playlistId", "PL1").put("setVideoId", "set$i").put("thumbnail", "")
    private val net = Net { cmd, a -> asked += cmd to a
        when (cmd) {
            "playlist" -> JSONObject().put("ok", true).put("page", JSONObject().put("kind", "playlist").put("owned", true).put("title", "長い").put("sections", JSONArray().put(JSONObject().put("title", "収録曲").put("items", JSONArray((0 until 100).map(::song))))).put("more", JSONObject().put("token", "t")))
            "playlist_rest" -> { gate.await(); if (broken) JSONObject("{ok:false,error:'x'}") else JSONObject().put("ok", true).put("subtitle", "250曲").put("items", JSONArray((100 until 250).map(::song))) }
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

    @Test fun removesOnePlace() { gate.complete(Unit); b.open(Place("playlist", "VLPL1")); m.removeFromPlaylist(Playlist("VLPL1", "", "", "", emptyList()), shown()[7]); assertEquals("set7", asked.first { it.first == "playlist_remove" }.second.getString("setVideoId")) }
}
