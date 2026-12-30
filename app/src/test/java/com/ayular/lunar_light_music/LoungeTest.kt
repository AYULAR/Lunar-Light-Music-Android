package com.ayular.lunar_light_music

import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performClick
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

/** Friends who are not there: writes down what is said to them, and says what the test wants. */
private class FakeFriends : Net {
    val said = mutableListOf<Pair<String, JSONObject>>(); val events = Channel<JSONObject>(Channel.UNLIMITED)
    /** What the next look says is to be done, and the next word about the queue. */
    val steps = ArrayDeque<List<JSONObject>>(); var order: List<Int>? = null
    val asked get() = said.filter { it.first == "lounge_ask" }.map { it.second.getString("do") }
    fun last(cmd: String) = said.last { it.first == cmd }.second
    override suspend fun call(cmd: String, args: JSONObject): JSONObject {
        if (cmd == "lounge_next") return events.receive()
        said += cmd to args; val o = JSONObject().put("ok", true)
        when (cmd) {
            "lounge_status" -> o.put("name", "あお"); "lounge_open" -> o.put("invite", "4827 1935").put("text", "Lunar Loungeの招待コード\n4827 1935"); "lounge_invite" -> o.put("invite", "0061 7342").put("text", "Lunar Loungeの招待コード\n0061 7342")
            "lounge_look" -> o.put("steps", JSONArray(steps.removeFirstOrNull().orEmpty()))
            "lounge_tell" -> if (args.has("from")) order?.let { o.put("order", JSONArray(it)); order = null }
            "lounge_close" -> event("closed")
        }
        return o
    }
    fun event(ev: String, vararg a: Pair<String, Any?>) { events.trySend(JSONObject().put("ev", ev).apply { for ((k, v) in a) put(k, v) }) }
    fun room(you: Int, play: Boolean = true, add: Boolean = true, arrange: Boolean = true, here: Boolean = true) = event("room", "you" to you, "here" to here, "play" to play, "add" to add, "arrange" to arrange, "turns" to true, "by" to JSONArray(listOf(0, 1)),
        "people" to JSONArray(listOf(JSONObject().put("n", 0).put("name", "あお").put("here", true), JSONObject().put("n", 1).put("name", "ミナト").put("here", true))))
    fun wants(from: Int, vararg a: Pair<String, Any?>) = event("do", "from" to from, "what" to step(*a))
}
private fun step(vararg a: Pair<String, Any?>) = JSONObject().apply { for ((k, v) in a) put(k, v) }
private fun song(id: String) = JSONObject().put("kind", "song").put("id", id).put("title", "曲$id").put("artistName", "だれか").put("duration", "3:20")

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w412dp-h915dp-420dpi")
class LoungeTest {
    @get:Rule val rule = createAndroidComposeRule<androidx.activity.ComponentActivity>()
    private fun Stage.lounge(f: FakeFriends): Lounge { lateinit var l: Lounge; rule.runOnIdle { l = Lounge(m.background, f, m); m.lounge = l }; settle(200); return l }
    /** What is said about it, read at once: it goes away by itself. */
    private fun Stage.told(what: () -> Unit): String? { var t: String? = null; rule.runOnIdle { what(); t = m.toast?.title }; settle(150); return t }
    private fun Stage.does(what: () -> Unit) { rule.runOnIdle(what); settle(150) }

    /** In a lounge of someone else, where "x" plays. */
    private fun Stage.come(f: FakeFriends): Lounge {
        val l = lounge(f); does { l.join("来て lunar-lounge-x") }; assertEquals("joining", l.step); assertFalse(l.on)
        f.event("in"); f.room(1); f.event("queue", "edition" to 1, "queue" to JSONArray(listOf(song("x"), song("y"), song("z")))); settle(100)
        f.steps += listOf(step("do" to "start", "track" to song("x"), "at" to 40.0, "playing" to true), step("do" to "speed", "to" to 1.0))
        f.event("state", "track" to song("x"), "playing" to true, "index" to 0, "shuffle" to false, "repeat" to "all", "speed" to 1.0); settle(300)
        return l
    }

    @Test fun aGuestHearsWhatTheOthersHear() {
        val s = Stage(rule); val f = FakeFriends(); val m = s.m; val mine = m.track!!; val songs = m.queue.map { it.id }; val l = s.come(f)
        assertTrue(l.guest && l.here); assertEquals(listOf("x", "y", "z"), m.queue.map { it.id }); assertEquals("x", m.track!!.id); assertSame(m.queue[0], m.track); assertTrue(m.playing); assertEquals(Repeat.All, m.repeat)
        assertTrue(s.sound.log.any { it == "seek 40.0" }); assertEquals(listOf("あお", "ミナト"), l.people.map { it.name }); assertTrue(l.people[1].you)
        // A hair faster is not a speed anyone sees.
        f.steps += listOf(step("do" to "nudge", "to" to 1.005)); s.settle(2100); assertTrue(s.sound.log.last().startsWith("nudge 1.005")); assertEquals(1f, m.speed)
        // The end of a song starts nothing here.
        val n = s.sound.log.size; s.does { s.sound.onEnded() }; assertEquals(emptyList<String>(), s.sound.log.drop(n).filter { it.startsWith("load") }); assertEquals("x", m.track!!.id)
        s.does { l.leave() }; assertFalse(l.on); assertEquals(mine.id, m.track!!.id); assertEquals(songs, m.queue.map { it.id }); assertFalse(m.playing); assertTrue(s.sound.log.last { it.startsWith("seek") } == "seek 31.0"); assertEquals("lounge_close", f.said.last().first)
    }

    @Test fun aGuestAsks() {
        val s = Stage(rule); val f = FakeFriends(); val m = s.m; val l = s.come(f); val before = m.queue.map { it.id }; val n = s.sound.log.size
        s.does { m.toggle(); m.next(); m.prev(); m.seekTo(10.0); m.toggleShuffle(); m.cycleRepeat(); m.chooseSpeed(1.5f); m.select(m.queue[2]); m.move(1, 2); m.removeFromQueue(m.queue[1]); m.enqueue(m.tracks[1]); m.play(m.tracks[2]); m.playAll(m.tracks.take(3), false) }
        assertEquals(listOf("pause", "next", "back", "seek", "shuffle", "repeat", "speed", "jump", "move", "remove", "add", "add", "add"), f.asked)
        assertEquals("nothing changes before the answer", before, m.queue.map { it.id }); assertEquals(1f, m.speed); assertEquals(emptyList<String>(), s.sound.log.drop(n)); assertTrue(m.playing)
        assertEquals(3, f.last("lounge_ask").getJSONArray("queue").length()); assertTrue(f.last("lounge_ask").getBoolean("next"))
        val asked = f.asked.size; f.room(1, play = false, add = false); s.settle(100)
        assertEquals("この操作はできません", s.told { m.next() }); assertEquals("この操作はできません", s.told { m.enqueue(m.tracks[3]) }); assertEquals(asked, f.asked.size)
        s.does { m.clearUpcoming(); m.tapAb() }; assertEquals(before, m.queue.map { it.id }); assertNull(m.ab)
        f.event("lost"); f.room(1, here = false); s.settle(100); assertFalse(l.here); assertTrue(m.playing); assertEquals("切断されています", s.told { m.next() })
    }

    @Test fun headphonesComeOff() {
        val s = Stage(rule); val f = FakeFriends(); val m = s.m; val l = s.come(f)
        s.does { s.sound.setPlaying(false) }; s.settle(2100); assertTrue(l.aside); assertTrue(f.last("lounge_look").getBoolean("aside")); assertFalse(m.playing); val asked = f.asked.size
        f.steps += listOf(step("do" to "play")); s.does { m.toggle() }; assertFalse(l.aside); assertTrue(m.playing); assertEquals("the others notice nothing", asked, f.asked.size)
    }

    @Test fun endsAndFails() {
        val s = Stage(rule); val f = FakeFriends(); val mine = s.m.track!!.id; val l = s.come(f)
        f.event("ended"); f.event("closed"); s.settle(300); assertFalse(l.on); assertEquals(mine, s.m.track!!.id); assertEquals("Lunar Loungeが終わりました", s.m.toast!!.title)
        s.does { l.join("lunar-lounge-x") }; f.event("failed", "why" to "招待の期限が切れています", "inside" to false); f.event("closed"); s.settle(300); assertEquals("", l.step); assertEquals("招待の期限が切れています", l.trouble); assertEquals(mine, s.m.track!!.id)
        // The next one hears nothing of the last.
        s.does { l.join("lunar-lounge-x") }; assertEquals("joining", l.step); f.event("in"); s.settle(200); assertTrue(l.guest)
    }

    @Test fun theOneWhoInvitesTellsAndObeys() {
        val s = Stage(rule); val f = FakeFriends(); val m = s.m; val l = s.lounge(f)
        s.does { l.open() }; assertTrue(l.host); assertEquals("4827 1935", l.invite); assertEquals(m.queue.size, f.last("lounge_tell").getJSONArray("queue").length())
        f.event("asks", "name" to "ミナト"); s.settle(100); assertEquals("ミナト", l.asking); s.does { l.answer(true) }; assertEquals("", l.asking); assertTrue(f.last("lounge_answer").getBoolean("yes"))
        f.room(0); s.settle(1200); assertFalse("only a new queue is sent", f.last("lounge_tell").has("queue"))
        f.wants(1, "do" to "play"); s.settle(100); assertTrue(m.playing); assertTrue(f.last("lounge_tell").getBoolean("playing"))
        f.wants(1, "do" to "seek", "at" to 12.0); s.settle(100); assertEquals(12.0, f.last("lounge_tell").getDouble("at"), .01)
        f.wants(1, "do" to "repeat", "mode" to "one"); s.settle(100); assertEquals(Repeat.One, m.repeat); f.wants(1, "do" to "repeat", "mode" to "off"); s.settle(100)
        val third = m.queue[2]; f.wants(1, "do" to "jump", "index" to 2); s.settle(200); assertSame(third, m.track); assertEquals(2, f.last("lounge_tell").getInt("index"))
        // Songs that come go round.
        val was = m.queue.toList(); val n = was.size; f.order = (0..2) + listOf(n) + (3 until n)
        f.wants(1, "do" to "add", "queue" to JSONArray(listOf(song("new"))), "next" to false); s.settle(300)
        assertEquals("new", m.queue[3].id); assertSame(was[3], m.queue[4]); assertEquals(1, f.said.last { it.first == "lounge_tell" && it.second.has("from") }.second.getInt("from")); assertEquals("new", f.said.last { it.first == "lounge_tell" && it.second.has("queue") }.second.getJSONArray("queue").getJSONObject(3).getString("id"))
        // A song chosen now does not throw the queue away.
        val all = m.queue.size; s.does { m.start(m.tracks[0], "") }; assertEquals(all + 1, m.queue.size); assertEquals(m.tracks[0].id, m.track!!.id)
        s.does { l.leave() }; assertFalse(l.on); assertTrue("the music goes on", m.playing); assertEquals(all + 1, m.queue.size)
    }

    @Test fun aCodeInTheMessageOfAFriend() { val s = Stage(rule); val l = s.lounge(FakeFriends()); s.settle(200)
        s.does { for (t in listOf("1234 5678", "Lunar Lounge", "lunar lounge 123456789")) assertFalse(t, l.found(t)) }; assertFalse(l.window)
        s.does { assertTrue(l.found("Lunar Loungeの招待コード\n4827 1935\n1時間使えます。")) }; assertTrue(l.window)
        s.does { l.shut(); assertTrue(l.found("来て lunar-lounge-x")) }; assertTrue(l.window)
    }
    @Test fun refusingSomeoneEndsTheCode() { val s = Stage(rule); val f = FakeFriends(); val l = s.lounge(f); var sent = ""
        s.does { l.open { sent = it } }; assertEquals("4827 1935", l.invite); assertTrue("4827 1935" in sent)
        s.does { l.answer(false) }; assertEquals("", l.invite)
        s.does { l.renew { sent = it } }; assertEquals("0061 7342", l.invite); assertTrue("0061 7342" in sent); assertFalse(l.signing)
    }
    @Test fun nothingWithoutOne() { val s = Stage(rule); val f = FakeFriends(); s.lounge(f); s.does { s.m.toggle(); s.m.next(); s.m.enqueue(s.m.tracks[3]) }; assertEquals(listOf("lounge_status"), f.said.map { it.first }) }

    private fun has(text: String) = rule.onAllNodes(hasContentDescription(text, substring = true)).fetchSemanticsNodes().isNotEmpty()
    private fun tap(text: String) = rule.onAllNodes(hasContentDescription(text, substring = true)).onFirst().performClick()
    private fun four(rio: Boolean = false) = JSONArray(listOf("あお", "ミナト", "ハル", "リオ").mapIndexed { i, n -> step("n" to i, "name" to n, "here" to (i < 3 || rio)) })
    private fun pictures(light: Boolean) {
        val s = Stage(rule, light = light, expanded = false); val f = FakeFriends(); val m = s.m; val l = s.lounge(f); s.does { listOf("夜の作業用", "朝の支度", "ドライブ").forEachIndexed { i, n -> m.playlists.add(Playlist("p$i", n, "", "PRIVATE", m.tracks.drop(i), m.tracks[i].art)) } }; val x = if (light) "-light" else ""
        s.shot("lounge-home$x"); tap("Lunar Lounge"); s.settle(600); s.shot("lounge-start$x")
        s.does { l.paste = "4827 1935" }; s.settle(300); s.shot("lounge-join$x"); tap("参加する"); s.settle(400); s.shot("lounge-wait$x"); tap("やめる"); s.settle(300); assertEquals("", l.step); assertTrue(l.window)
        s.does { l.paste = "" }; tap("始めて、招待コードを送る"); s.settle(400); assertTrue(l.host); assertFalse(l.busyScreen)
        fun room(vararg by: Int) { f.event("room", "you" to 0, "here" to true, "play" to true, "add" to true, "arrange" to false, "turns" to true, "by" to JSONArray(by.toList()), "people" to four()); s.settle(300) }
        rule.runOnIdle { m.showAs(true) }; f.event("room", "you" to 0, "here" to false, "play" to true, "add" to true, "arrange" to true, "turns" to true, "by" to JSONArray(), "people" to JSONArray(listOf(step("n" to 0, "name" to "あお", "here" to true)))); s.settle(900); assertTrue(has("参加待ち")); s.shot("lounge-alone$x")
        room(0, 1, 2, 0, 1); assertTrue(has("接続中")); s.shot("lounge-player$x")
        f.event("asks", "name" to "ナギ"); s.settle(500); s.shot("lounge-ask$x"); tap("参加を許す"); s.settle(400); assertFalse(has("参加を待っています"))
        tap("Lunar Lounge、"); s.settle(600); s.shot("lounge-sheet$x"); tap("曲を足す"); s.settle(100); assertEquals("add", f.last("lounge_switch").getString("what")); assertFalse(f.last("lounge_switch").getBoolean("on"))
        tap("ミナト、退出"); s.settle(300); tap("ミナトを退出させる"); s.settle(100); assertEquals(1, f.last("lounge_send_away").getInt("n"))
        s.does { assertTrue(l.back()) }; s.settle(300); tap("キュー"); s.settle(900); Thread.sleep(1500); s.settle(300); s.shot("lounge-queue$x"); tap("プレイリストを足す"); s.settle(600); tap("夜の作業用"); s.settle(300); Thread.sleep(1500); s.settle(300); s.shot("lounge-lists$x")
    }
    @Test fun screens() = pictures(false)
    @Test fun screensLight() = pictures(true)
}
