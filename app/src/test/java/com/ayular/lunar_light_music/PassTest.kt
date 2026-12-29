package com.ayular.lunar_light_music

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.annotation.Config

/** Songs that are passed over where they come up by themselves. Those whose name begins with "ai" are said to be made with AI. */
@RunWith(org.robolectric.RobolectricTestRunner::class)
@Config(sdk = [35])
class PassTest {
    private var next = emptyList<String>(); private var reachable = true
    private val asked = ArrayList<Pair<String, JSONObject>>(); private val sound = FakePlayback()
    private val net = Net { cmd, a -> synchronized(asked) { asked += cmd to a }; when (cmd) {
        "liked_ids" -> JSONObject("{ok:true,ids:[]}"); "like_load" -> JSONObject("{ok:true,liked:false}")
        "up_next" -> JSONObject().put("ok", true).put("items", JSONArray(next.map(::song)))
        "ai_songs" -> { val ids = a.getJSONArray("ids"); JSONObject().put("ok", true).put("songs", JSONObject().apply { if (!a.getBoolean("stored") && reachable) for (i in 0 until ids.length()) put(ids.getString(i), ids.getString(i).startsWith("ai")) }) }
        else -> JSONObject("{ok:true}")
    } }
    private fun song(id: String) = JSONObject().put("id", id).put("title", id).put("artistName", if (id.startsWith("z")) "ゼット, 誰か" else "歌手").put("thumbnail", "")
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
    private fun model() = PlayerModel(scope, sound).also { it.account = Account(scope, net) }
    private val PlayerModel.ids get() = queue.joinToString(" ") { it.id }
    private val PlayerModel.gone get() = pass.out.joinToString(" ") { it.track.id }
    private fun asksFor() = asked.filter { it.first == "ai_songs" && !it.second.getBoolean("stored") }.map { it.second.getJSONArray("ids").getString(0) }

    @Test fun aRadioGoesOnWithout() {
        next = listOf("a", "ai1", "b", "ai2", "ai3", "c", "z1", "d", "e", "f", "g", "h", "i", "j"); val m = model(); m.radio(trackOf(song("a")))
        assertEquals("a b c z1 d e f g h i j", m.ids); assertEquals("ai1 ai2 ai3", m.gone); assertEquals("b", m.upcoming(1)[0].id)
        assertFalse("only the next few are asked about", "j" in asksFor()); assertEquals("each one once", asksFor().size, asksFor().toSet().size)
        // Back to where it was, and never taken out again.
        m.pass.takeBack(m.pass.out[1]); assertEquals("a b ai2 c z1 d e f g h i j", m.ids); assertEquals("ai1 ai3", m.gone); m.next(); m.next(); assertEquals("ai2", m.track!!.id); assertEquals(listOf("ai2"), m.set.list<String>("keptSongs"))
        // One whose neighbour was taken out as well stands where both were.
        m.prev(); m.prev(); m.pass.takeBack(m.pass.out[1]); assertEquals("a b ai2 ai3 c", m.ids.substringBefore(" z1"))
        m.set.put("aiSongs" to "play"); assertEquals("a ai1 b ai2 ai3 c z1 d e f g h i j", m.ids); assertEquals("", m.gone)
        m.set.put("aiSongs" to "pass"); assertEquals("ai1", m.gone)
    }
    @Test fun whatWasChosenPlays() {
        val m = model(); val l = listOf("a", "ai1", "b").map { trackOf(song(it)) }
        m.playAll(l, false, "PL1"); assertEquals("a ai1 b", m.ids); m.playAll(l, false, ""); assertEquals("an album", "a ai1 b", m.ids); m.playAll(l, false, "RDCLAK5uy"); assertEquals("a ai1 b", m.ids)
        assertTrue("nothing to ask about", asksFor().isEmpty())
        m.playAll(l, false, "RDMM"); assertEquals("a mix", "a b", m.ids); assertEquals("ai1", m.gone)
        m.playNext(trackOf(song("ai9"))); m.enqueue(trackOf(song("ai8"))); assertEquals("a ai9 b ai8", m.ids)
        next = listOf("ai5", "b"); m.radio(trackOf(song("ai5"))); assertEquals("the song itself", "ai5 b", m.ids); assertEquals("", m.gone)
    }
    @Test fun anArtistIsPassedOver() {
        next = listOf("a", "z1", "b", "z2"); val m = model(); m.radio(trackOf(song("a"))); m.pass.artist("ゼット"); assertEquals("a b", m.ids); assertEquals("z1 z2", m.gone); assertTrue(m.pass.isPassed("ゼット"))
        m.toast!!.undo!!(); assertEquals("a z1 b z2", m.ids); assertFalse(m.pass.isPassed("ゼット"))
        assertTrue(isBy("Tyler, The Creator", "tyler, the creator")); assertFalse(isBy("Adonis", "Ado")); assertFalse(isBy("", "Ado"))
        val kept = Settings(m.set.apply { put("passedArtists" to listOf("ゼット", "誰か")) }.json()); assertEquals(listOf("ゼット", "誰か"), kept.list<String>("passedArtists"))
    }
    /** Nothing is taken out by a guess, and the player does not keep asking. */
    @Test fun withoutAnAnswerAllPlays() {
        reachable = false; next = listOf("a", "ai1", "b", "ai2", "c", "d", "e", "f"); val m = model(); m.radio(trackOf(song("a")))
        assertEquals("a ai1 b ai2 c d e f", m.ids); assertEquals(Pass.AT_ONCE, asksFor().size)
        reachable = true; m.next(); assertEquals("ai1", m.track!!.id); assertEquals("a ai1 b c d e f", m.ids)
    }
    @Test fun theLastSongGoesOnWithout() {
        val m = model(); next = listOf("a", "ai1", "b"); m.playAll(listOf(trackOf(song("a"))), false, "PL1"); assertEquals("a", m.ids)
        // They are lined up a few seconds into the song, long before it ends.
        Thread.sleep(4500); assertEquals("a b", m.ids); sound.onEnded(); Thread.sleep(300); assertEquals("b", m.track!!.id)
    }
    @Test fun aMixedQueueLeavesThemOut() {
        next = listOf("a") + List(9) { "ai$it" } + "b"; val m = model(); m.radio(trackOf(song("a"))); m.toggleShuffle(); assertEquals("a b", m.ids); m.next(); assertEquals("b", m.track!!.id)
    }
    @Test fun lastTimesQueueIsKeptAlike() {
        next = listOf("a", "b", "c"); val m = model(); m.radio(trackOf(song("a"))); m.enqueue(trackOf(song("d"))); m.account!!.keep(m, 1.0)
        val sent = asked.last { it.first == "queue_save" }.second; assertEquals("[\"b\",\"c\"]", sent.getJSONArray("automatic").toString())
        val old = Account(scope, Net { _, _ -> JSONObject(sent.toString()).put("ok", true).put("track", song("a")) }); val n = model()
        n.resume(trackOf(song("a")), 1.0) { old.lastTime() }; assertEquals(listOf(false, true, true, false), n.queue.map { it.alone })
    }
    @Test fun listsHideThem() {
        val m = model(); val l = listOf("a", "ai1", "z1").map { itemOf(song(it)) }; m.pass.ask(l.map { it.track!! }); m.set.put("passedArtists" to listOf("ゼット"))
        assertEquals(3, m.pass.shown(l).size); m.set.put("aiSongs" to "hide"); assertEquals(listOf("a"), m.pass.shown(l).map { it.id })
    }
}
