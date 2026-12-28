package com.ayular.lunar_light_music

import androidx.compose.ui.graphics.luminance
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.annotation.Config

/** The queue of last time, and one song into the next. */
@RunWith(org.robolectric.RobolectricTestRunner::class)
@Config(sdk = [35])
class QueueTest {
    private val answers = hashMapOf("liked_ids" to "{ok:true,ids:[]}", "like_load" to "{ok:true,liked:false}"); private val asked = ArrayList<Pair<String, JSONObject>>()
    private val net = Net { cmd, a -> asked += cmd to a; JSONObject(answers[cmd] ?: "{ok:true}") }
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined); private val sound = FakePlayback()
    private fun song(id: String) = JSONObject().put("id", id).put("title", id).put("artistName", "歌手").put("thumbnail", "")

    @Test fun queueComesBack() {
        val m = PlayerModel(scope, sound); val a = Account(scope, net); m.account = a
        m.playAll(listOf("a", "b", "c").map { trackOf(song(it)) }, false, "PL1"); m.next(); m.cycleRepeat(); a.keep(m, 12.0)
        val sent = asked.last { it.first == "queue_save" }.second; assertEquals(1, sent.getInt("index")); assertEquals("all", sent.getString("repeat")); assertEquals(3, sent.getJSONArray("queue").length())
        answers["queue_load"] = JSONObject(sent.toString()).put("ok", true).put("track", song("b")).toString()
        val n = PlayerModel(scope, sound); val b = Account(scope, net); n.account = b
        n.resume(trackOf(song("b")), 12.0) { b.lastTime() }
        assertEquals(listOf("a", "b", "c"), n.queue.map { it.id }); assertEquals("b", n.track!!.id); assertSame(n.track, n.queue[1]); assertEquals(Repeat.All, n.repeat); assertEquals("PL1", n.queueList); assertFalse(n.playing); assertEquals(12.0, sound.pos, 0.0)
        // Nothing kept for this song: what YouTube Music puts after it.
        answers["up_next"] = JSONObject().put("ok", true).put("items", JSONArray(listOf(song("x"), song("y")))).toString()
        n.resume(trackOf(song("x")), 0.0) { b.lastTime() }; assertEquals(listOf("x", "y"), n.queue.map { it.id })
    }

    @Test fun blendLengths() { assertEquals(0, blendSec(0, 200.0)); assertEquals(5, blendSec(5, 200.0)); assertEquals(3, blendSec(12, 9.0)); assertEquals(0, blendSec(5, 7.9)) }

    @Test fun songsBlendNearTheEnd() {
        val m = PlayerModel(scope, sound); m.set.put("crossfadeSec" to 5f)
        sound.dur = 95.0; m.playAll(listOf("a", "b").map { trackOf(song(it)) }, false); Thread.sleep(50); assertEquals("a", m.track!!.id)
        sound.pos = 91.0; m.set.put("crossfadeSec" to 0f); m.set.put("crossfadeSec" to 5f); Thread.sleep(100)
        assertEquals("b", m.track!!.id); assertTrue(sound.log.toString(), "blend b 4" in sound.log)
        // The last song has nothing to go into.
        sound.pos = 93.0; Thread.sleep(700); assertEquals("b", m.track!!.id)
    }

    @Test fun similarSongsFollowTheLast() {
        answers["up_next"] = JSONObject().put("ok", true).put("items", JSONArray(listOf(song("b"), song("a"), song("x"), song("y")))).toString()
        val m = PlayerModel(scope, sound); m.account = Account(scope, net); m.playAll(listOf("a", "b").map { trackOf(song(it)) }, false); m.next(); assertEquals("b", m.track!!.id)
        // None were there in time: the song is over before they are asked for.
        sound.onEnded(); Thread.sleep(300)
        assertEquals(listOf("a", "b", "x", "y"), m.queue.map { it.id }); assertEquals("x", m.track!!.id); assertTrue(m.playing); assertEquals("RDAMVMb", asked.last { it.first == "up_next" }.second.getString("list"))
        m.next(); m.set.put("autoContinue" to false); sound.onEnded(); Thread.sleep(300); assertEquals("switched off", 4, m.queue.size); assertEquals("y", m.track!!.id)
    }
    @Test fun clearedQueueComesBack() {
        val m = PlayerModel(scope, sound); m.playAll(listOf("a", "b", "c").map { trackOf(song(it)) }, false); m.clearUpcoming(); assertEquals(listOf("a"), m.queue.map { it.id })
        m.toast!!.undo!!(); assertEquals(listOf("a", "b", "c"), m.queue.map { it.id }); m.next(); m.next(); m.dismissToast(); m.clearUpcoming(); assertNull("nothing to bring back", m.toast)
    }

    @Test fun refusedSongIsPassed() {
        val m = PlayerModel(scope, sound); m.playAll(listOf("a", "b", "c").map { trackOf(song(it)) }, false)
        sound.on = false; sound.onChange(false, false, "ANDROID_VR unplayable (UNPLAYABLE: Video unavailable)"); Thread.sleep(1500)
        assertEquals("b", m.track!!.id); assertTrue(m.playing)
        // Without the network the next one would fail as well.
        sound.on = false; sound.onChange(false, false, "error sending request"); Thread.sleep(1500); assertEquals("b", m.track!!.id); assertFalse(m.playing)
        Thread.sleep(1200); assertEquals("b", m.track!!.id); assertTrue("goes on once the network is back", m.playing)
    }
    @Test fun refusedSongsComeToAnEnd() {
        var loads = 0
        val refusing = object : Playback by sound { override fun load(uri: android.net.Uri, play: Boolean) { loads++; sound.onChange(false, play, null); sound.onChange(false, false, "unplayable") } }
        val m = PlayerModel(scope, refusing); m.cycleRepeat(); assertEquals(Repeat.All, m.repeat)
        m.playAll(listOf("a", "b").map { trackOf(song(it)) }, false); Thread.sleep(9000); assertEquals(6, loads); assertFalse(m.playing)
    }
    /** After the last song: the place chosen on the slider counts, not the beginning. */
    @Test fun placeChosenAfterTheEndStays() {
        val m = PlayerModel(scope, sound); m.playAll(listOf("a").map { trackOf(song(it)) }, false); sound.pos = 95.0; sound.onEnded(); assertFalse(m.playing)
        m.seekBy(-60.0); sound.log.clear(); m.toggle(); assertTrue(m.playing); assertEquals(listOf("playing true"), sound.log)
        // Untouched, it starts over.
        sound.pos = 95.0; sound.onEnded(); sound.log.clear(); m.toggle(); assertEquals(listOf("seek 0.0", "playing true"), sound.log)
    }
    @Test fun pauseInARepeatedSongKeepsThePlace() {
        val m = PlayerModel(scope, sound); m.playAll(listOf("a").map { trackOf(song(it)) }, false); m.cycleRepeat(); m.cycleRepeat(); assertEquals(Repeat.One, m.repeat)
        sound.pos = 95.0; sound.onEnded(); assertTrue(m.playing); sound.pos = 40.0; sound.log.clear(); m.toggle(); m.toggle(); assertEquals(listOf("playing false", "playing true"), sound.log)
    }
    /** Waiting for the network ends with a pause: nothing starts by itself afterwards. */
    @Test fun pauseEndsTheWaiting() {
        val m = PlayerModel(scope, sound); m.playAll(listOf("a").map { trackOf(song(it)) }, false)
        fun fails() { sound.on = false; sound.onChange(false, false, "error sending request") }
        fails(); m.pause(); Thread.sleep(2500); assertFalse(m.playing)
        m.toggle(); fails(); m.toggle(); m.toggle(); assertFalse(m.playing); Thread.sleep(2500); assertFalse(m.playing)
    }
    @Test fun goesOnAsSoonAsTheConnectionIsBack() {
        val m = PlayerModel(scope, sound); m.playAll(listOf("a").map { trackOf(song(it)) }, false)
        fun fails() { sound.on = false; sound.onChange(false, false, "error sending request") }
        fails(); assertFalse(m.playing); m.online(); assertTrue("without the wait", m.playing)
        fails(); m.pause(); m.online(); assertFalse("paused by hand", m.playing)
        m.toggle(); sound.log.clear(); m.online(); assertTrue(sound.log.isEmpty())
    }
    /** Chosen without a connection, a song gets its picture as soon as it plays with one. */
    @Test fun missingCoverIsAskedForAgain() {
        val app = androidx.test.core.app.ApplicationProvider.getApplicationContext<android.app.Application>(); var there = false
        val m = PlayerModel(scope, sound); m.select(Track("a", "a", "", "", songUri("a"), { if (there) android.graphics.ImageDecoder.createSource(app.assets, "demo/paper.jpg") else null })); Thread.sleep(500); assertNull(m.cover)
        m.toggle(); there = true; m.toggle(); val end = System.currentTimeMillis() + 8000; while (m.cover == null && System.currentTimeMillis() < end) Thread.sleep(50); assertNotNull(m.cover)
    }
    @Test fun nextIsNextInAMixToo() {
        val m = PlayerModel(scope, sound); m.playAll((1..30).map { trackOf(song("s$it")) }, true); m.playNext(trackOf(song("x"))); m.next(); assertEquals("x", m.track!!.id)
        m.line(listOf("y", "z").map { trackOf(song(it)) }, true); m.next(); assertEquals("y", m.track!!.id); m.next(); assertEquals("z", m.track!!.id)
        val far = m.queue.last { it !== m.track }; m.moveFront(far); m.next(); assertSame(far, m.track)
    }

    @Test fun lyricsOffsetStays() {
        var kept = ""; val set = Settings().apply { onSave = { kept = it } }
        val m = PlayerModel(scope, sound, set = set); m.playAll(listOf("a").map { trackOf(song(it)) }, false); m.nudgeLyrics(.5); m.nudgeLyrics(.5)
        assertEquals(1.0, PlayerModel(scope, sound, set = Settings(kept)).lyricOffsets["a"]!!, 1e-6)
        m.nudgeLyrics(null); assertTrue(PlayerModel(scope, sound, set = Settings(kept)).lyricOffsets.isEmpty())
    }

    /** They are there before the panel opens, but only while somebody looks. */
    @Test fun lyricsComeAhead() {
        val found = ArrayList<String>(); val source = object : LyricsSource {
            override suspend fun find(t: Track, duration: Double): Lyrics { found += t.id; return Lyrics(listOf(LyricLine(0.0, "x")), true) }
            override suspend fun search(text: String, t: Track, duration: Double) = text to emptyList<RankedHit>()
            override fun pick(t: Track, l: Lyrics) {}
        }
        val m = PlayerModel(scope, sound); m.account = Account(scope, net); m.lyrics = source; sound.dur = 200.0
        m.playAll(listOf("a", "b").map { trackOf(song(it)) }, false); Thread.sleep(5600); assertEquals("nobody looks", emptyList<String>(), found)
        m.visible = true; m.next(); Thread.sleep(5600); assertEquals(listOf("b"), found); assertTrue(m.lyricsTimed)
        m.openLyrics(); assertEquals("not again", listOf("b"), found)
    }

    /** The lyrics are asked for as the song begins, before the player knows how long it is. */
    @Test fun lyricsKnowTheLength() {
        val asked = ArrayList<Double>()
        val source = object : LyricsSource {
            override suspend fun find(t: Track, duration: Double): Lyrics { asked += duration; return Lyrics(emptyList(), false) }
            override suspend fun search(text: String, t: Track, duration: Double) = text to emptyList<RankedHit>()
            override fun pick(t: Track, l: Lyrics) {}
        }
        sound.dur = 0.0; val m = PlayerModel(scope, sound); m.lyrics = source
        m.playAll(listOf("a").map { trackOf(songInfo(it)) }, false); m.openLyrics(); Thread.sleep(300); assertEquals("as listed", listOf(180.0), asked.toList())
        m.playAll(listOf(trackOf(songInfo("b").put("duration", ""))), false); m.openLyrics(); Thread.sleep(300); assertEquals("waits", 1, asked.size)
        sound.dur = 201.0; sound.onChange(true, false, null); androidx.compose.runtime.snapshots.Snapshot.sendApplyNotifications(); Thread.sleep(300); assertEquals(listOf(180.0, 201.0), asked.toList())
    }

    @Test fun links() {
        fun f(s: String) = Link.find(s)
        assertEquals(Link("song", "ZRtdQ81jPUQ", "RDAMVMZRtdQ81jPUQ"), f("聴いて https://music.youtube.com/watch?v=ZRtdQ81jPUQ&list=RDAMVMZRtdQ81jPUQ&si=x"))
        for (u in listOf("https://youtu.be/ZRtdQ81jPUQ?si=abc", "https://www.youtube.com/shorts/ZRtdQ81jPUQ", "https://m.youtube.com/watch?app=desktop&v=ZRtdQ81jPUQ#t=3")) assertEquals(Link("song", "ZRtdQ81jPUQ"), f(u))
        assertEquals(Link("playlist", "PLabc_1"), f("https://www.youtube.com/playlist?list=PLabc_1")); assertEquals(Link("artist", "UCabc"), f("https://music.youtube.com/channel/UCabc")); assertEquals(Link("album", "MPREb_x"), f("https://music.youtube.com/browse/MPREb_x"))
        assertNull(f("https://example.com/watch?v=ZRtdQ81jPUQ")); assertNull(f("ただの文")); assertNull(f("https://www.youtube.com/@someone"))
    }
    @Test fun wordsCanBeRead() {
        fun ratio(a: androidx.compose.ui.graphics.Color, b: androidx.compose.ui.graphics.Color) = (maxOf(a.luminance(), b.luminance()) + .05f) / (minOf(a.luminance(), b.luminance()) + .05f)
        for (c in listOf(0xFF5A4B95, 0xFFA78BFA, 0xFFF5E663, 0xFF9A9A9A, 0xFF101010, 0xFFFFFFFF).map { androidx.compose.ui.graphics.Color(it) }) {
            assertTrue(ratio(Palette(true).readable(c), androidx.compose.ui.graphics.Color(0xFFEFEDF6)) >= 4.5f); assertTrue(ratio(Palette(false).readable(c), androidx.compose.ui.graphics.Color(0xFF0D0C13)) >= 4.5f)
            assertTrue(ratio(Palette(true).underWhite(c), androidx.compose.ui.graphics.Color.White) >= 4.5f)
        }
        val violet = androidx.compose.ui.graphics.Color(0xFFA78BFA); assertEquals(violet, Palette(false).readable(violet))
    }
}
