package com.ayular.lunar_light_music

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import kotlinx.coroutines.channels.Channel
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** A computer that is not there: it writes down what it is asked, and says what the test wants. */
private class FakeComputer(var known: String = "デスクトップPC") : Net {
    val said = mutableListOf<Pair<String, JSONObject>>(); val events = Channel<JSONObject>(Channel.UNLIMITED); var code = "K7MWPR4T"
    val asked get() = said.map { it.first }.filter { it !in setOf("pc_status", "pc_start", "pc_stop") }
    override suspend fun call(cmd: String, args: JSONObject): JSONObject {
        if (cmd == "pc_next") return events.receive()
        said += cmd to args; val o = JSONObject().put("ok", true)
        return when (cmd) { "pc_status" -> o.put("name", known.ifEmpty { JSONObject.NULL }); "pc_pair" -> if (args.getString("code").uppercase() == code) o.put("name", "デスクトップPC") else JSONObject().put("ok", false).put("error", "コードが違います"); else -> o }
    }
    fun there() { events.trySend(JSONObject().put("ev", "there").put("name", "デスクトップPC")) }
    fun state(ids: List<Track>?, index: Int, playing: Boolean = true, at: Double = 42.0, what: String = "state", now: Track? = ids?.get(index), auto: List<String> = emptyList()) { events.trySend(JSONObject().put("ev", what).put("playing", playing).put("at", at).put("seconds", 95).put("speed", 1.0).put("volume", .6).put("shuffle", false).put("repeat", "off").put("index", index)
        .put("track", now?.let(::song)).apply { if (ids != null) put("queue", JSONArray(ids.map(::song))); if (auto.isNotEmpty()) put("auto", JSONArray(auto)) }) }
    private fun song(t: Track) = JSONObject().put("id", t.id).put("title", t.title).put("artistName", t.artist).put("duration", "1:35")
}

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w412dp-h915dp-420dpi")
class ComputerTest {
    @get:Rule val rule = createAndroidComposeRule<androidx.activity.ComponentActivity>()
    private fun has(text: String) = rule.onAllNodes(hasContentDescription(text, substring = true)).fetchSemanticsNodes().isNotEmpty()
    private fun tap(text: String) = rule.onAllNodes(hasContentDescription(text, substring = true)).onFirst().performClick()
    private fun Stage.join(pc: FakeComputer): Computer {
        lateinit var c: Computer
        rule.runOnIdle { c = Computer(m.background, pc, m, "Xperia"); m.computer = c; c.appear() }; settle(300)
        return c
    }

    @Test fun nothingChangesWithoutOne() { val s = Stage(rule); val pc = FakeComputer(""); s.join(pc); assertFalse(has("どこで聴くか")); assertEquals(listOf("pc_status"), pc.said.map { it.first }) }

    @Test fun steersWhatPlaysThere() {
        val s = Stage(rule); val pc = FakeComputer(); val c = s.join(pc); val m = s.m; val l = listOf(m.tracks[2], m.tracks[1], m.tracks[3])
        pc.there(); pc.state(l, 1); s.settle()
        assertEquals("デスクトップPC", m.far?.name); assertEquals(l.map { it.id }, m.queue.map { it.id }); assertEquals(m.tracks[1].id, m.track!!.id); assertTrue(m.playing); assertTrue(m.at in 41.9..60.0)
        assertTrue("the phone is silent", s.sound.log.none { it.startsWith("load") || it == "playing true" }); assertTrue(has("デスクトップPCで再生中")); s.shot("pc-player")
        rule.runOnIdle { m.toggle() }; s.settle(100); assertEquals("pc_pause", pc.asked.last()); assertFalse(m.playing)
        rule.runOnIdle { m.toggle(); m.next(); m.seekTo(10.0) }; s.settle(100); assertEquals(listOf("pc_play", "pc_skip", "pc_seek"), pc.asked.takeLast(3))
        rule.runOnIdle { m.select(m.queue[2]) }; s.settle(400); assertEquals("pc_jump", pc.asked.last()); assertEquals(2, pc.said.last().second.getInt("index"))
        rule.runOnIdle { m.enqueue(m.tracks[4]) }; s.settle(600); assertEquals("pc_give", pc.asked.last()); assertEquals(4, pc.said.last().second.getJSONArray("queue").length())
        rule.runOnIdle { c.nudge(1) }; s.settle(400); assertEquals(.65, pc.said.last { it.first == "pc_volume" }.second.getDouble("to"), .001); s.shot("pc-volume"); s.settle(6000)
        tap("どこで聴くか"); s.settle(600); assertTrue(has("PCの音量")); s.shot("pc-sheet")
    }

    @Test fun handsOverAndBack() {
        val s = Stage(rule); val pc = FakeComputer(); val c = s.join(pc); val m = s.m
        rule.runOnIdle { m.toggle() }; pc.there(); pc.state(null, -1, playing = false, now = null); s.settle(300); assertNull(m.far); assertEquals("pc_mine", pc.asked.last()); assertFalse(has("このスマホで再生中")); s.shot("pc-here")
        tap("どこで聴くか"); s.settle(500); s.shot("pc-sheet-here"); tap("デスクトップPC"); s.settle(300)
        assertEquals("pc_give", pc.asked.last()); assertTrue("it goes on here until it is heard there", s.sound.on); assertNull(m.far)
        pc.events.trySend(JSONObject().put("ev", "taken").put("ok", true)); s.settle(300); assertFalse(s.sound.on); assertNotNull(m.far); assertTrue(m.playing); assertTrue(m.at >= 31)
        rule.runOnIdle { c.toPhone() }; s.settle(100); assertEquals("pc_fetch", pc.asked.last())
        pc.state(listOf(m.tracks[0], m.tracks[1]), 1, what = "give"); s.settle(600)
        assertNull(m.far); assertTrue(s.sound.on); assertEquals(m.tracks[1].id, m.track!!.id); assertTrue(s.sound.log.any { it == "seek 42.0" }); assertEquals("pc_taken", pc.asked.last()); assertTrue(pc.said.last().second.getBoolean("ok")); assertFalse("the computer is silent now", c.going)
    }

    @Test fun refusedMusicStays() {
        val s = Stage(rule); val pc = FakeComputer(); s.join(pc); val m = s.m
        rule.runOnIdle { m.toggle() }; pc.there(); s.settle(300); rule.runOnIdle { m.computer!!.toComputer() }; s.settle(200)
        pc.events.trySend(JSONObject().put("ev", "taken").put("ok", false)); s.settle(300); assertNull(m.far); assertTrue(s.sound.on); assertTrue(m.playing)
    }

    @Test fun goesOnHereWhenItIsLost() {
        val s = Stage(rule); val pc = FakeComputer(); s.join(pc); val m = s.m; pc.there(); pc.state(m.tracks.take(3), 2); s.settle()
        pc.events.trySend(JSONObject().put("ev", "lost")); s.settle(7000); assertTrue(has("PCにつながりません")); assertFalse(m.playing); s.shot("pc-lost-player")
        tap("どこで聴くか"); s.settle(600); s.shot("pc-lost"); tap("このスマホで続きを聴く"); s.settle(500)
        assertNull(m.far); assertTrue(s.sound.on); assertEquals(m.tracks[2].id, m.track!!.id); assertTrue(s.sound.log.any { it.startsWith("seek 4") })
    }

    @Test fun meets() {
        val s = Stage(rule); val pc = FakeComputer(""); val c = s.join(pc)
        rule.runOnIdle { c.meet() }; s.settle(500); s.shot("pc-meet"); rule.onNode(hasContentDescription("例: K7MWPR4T")).performTextInput("aaaa-bbbb"); tap("つなぐ"); s.settle(500); assertEquals("コードが違います", c.trouble); assertEquals("ask", c.step); s.shot("pc-meet-wrong")
        rule.runOnIdle { c.meet("lunarlight://pair/K7MWPR4T") }; s.settle(500); assertTrue("a link asks first", "pc_pair" == pc.said.last().first && c.step == "ask"); s.shot("pc-meet-link")
        rule.runOnIdle { c.join() }; s.settle(900); assertEquals("done", c.step); assertEquals("デスクトップPC", c.name); s.shot("pc-met")
        // Once more with the same computer: the connection begins anew, or nobody would say that it is there.
        rule.runOnIdle { c.close() }; pc.there(); s.settle(300); assertTrue(c.there); pc.said.clear()
        rule.runOnIdle { c.meet("lunarlight://pair/K7MWPR4T"); c.join() }; s.settle(900); assertEquals(listOf("pc_stop", "pc_pair", "pc_start"), pc.said.map { it.first }.filter { it in setOf("pc_stop", "pc_pair", "pc_start") })
        // Given up halfway: the old connection comes back.
        rule.runOnIdle { c.close(); pc.said.clear(); c.meet("lunarlight://pair/K7MWPR4T"); c.join(); c.close() }; s.settle(900); assertEquals("pc_start", pc.said.last { it.first != "pc_next" }.first)
        rule.runOnIdle { c.close(); c.forget() }; s.settle(200); assertNull(c.name); assertEquals("pc_forget", pc.said.last().first)
    }

    @Test fun aloneSurvivesHandover() {
        val s = Stage(rule); val pc = FakeComputer(); val c = s.join(pc); val m = s.m
        rule.runOnIdle { m.queue[1].alone = true; m.toggle() }; pc.there(); s.settle(300)
        rule.runOnIdle { c.toComputer() }; s.settle(300)
        val given = pc.said.last { it.first == "pc_give" }.second
        assertEquals(listOf(m.queue[1].id), (0 until given.getJSONArray("auto").length()).map { given.getJSONArray("auto").getString(it) })
        pc.events.trySend(JSONObject().put("ev", "taken").put("ok", true)); s.settle(300)
        pc.state(listOf(m.tracks[0], m.tracks[1]), 0, what = "give", auto = listOf(m.tracks[1].id))
        s.settle(600)
        assertFalse(m.queue[0].alone); assertTrue(m.queue[1].alone)
    }

    @Test fun light() { val s = Stage(rule, light = true); val pc = FakeComputer(); s.join(pc); pc.there(); pc.state(s.m.tracks.take(3), 1); s.settle(); s.shot("pc-player-light"); tap("どこで聴くか"); s.settle(600); s.shot("pc-sheet-light") }
}
