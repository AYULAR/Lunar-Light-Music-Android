package com.ayular.lunar_light_music

import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.performTouchInput
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w412dp-h915dp-420dpi")
class CompareTest {
    @get:Rule val rule = createAndroidComposeRule<androidx.activity.ComponentActivity>()
    private fun json(id: String, title: String, who: String) = JSONObject().put("id", id).put("title", title).put("artistName", who).put("duration", "3:28").put("durationSecs", 208).put("kind", "song").put("thumbnail", "")
    private val song = trackOf(json("a", "【歌ってみた】夜のしおり / 見本の歌手", "見本の歌手"))
    private val original = trackOf(json("o", "夜のしおり", "仮の作者"))
    private val others = List(12) { trackOf(json("c$it", "夜のしおり / 仮の作者 歌ってみた【歌い手$it】", "歌い手$it")) }
    private fun has(l: String) = rule.onAllNodes(hasContentDescription(l)).fetchSemanticsNodes().isNotEmpty()
    private fun says(l: String) = rule.onAllNodes(hasText(l, substring = true)).fetchSemanticsNodes().isNotEmpty()
    private fun tap(l: String) = rule.onAllNodes(hasContentDescription(l))[0].performTouchInput { click() }

    /** From the menu of the player. */
    private fun open(s: Stage, find: SameSongs) {
        rule.runOnIdle { s.m.sameSongs = find; s.m.queue.clear(); s.m.queue.add(song); s.m.select(song) }; s.settle(1500)
        tap("その他の操作"); s.settle(600); s.shot("compare-menu"); tap("歌ってみたを聴き比べる"); s.settle(900)
    }

    @Test fun goesFromOneToTheNext() { val s = Stage(rule)
        open(s) { SameSong("夜のしおり", original, others) }
        assertTrue(says("ほかの歌ってみた")); s.shot("compare-dark"); rule.runOnIdle { s.light = true }; s.settle(900); s.shot("compare-light")
        tap("原曲 夜のしおり"); s.settle(900); assertEquals("o", s.m.track!!.id); assertTrue("stays open", says("聴き比べ"))
        tap("歌ってみた ${others[1].title}"); s.settle(900); assertEquals("c1", s.m.track!!.id); tap("原曲 夜のしおり"); s.settle(900); assertEquals("o", s.m.track!!.id)
        assertEquals("nothing leaves the queue or comes twice", setOf("a", "o", "c1"), s.m.queue.map { it.id }.toSet()); assertEquals(3, s.m.queue.size)
        tap("閉じる"); s.settle(600); assertFalse(says("ほかの歌ってみた")) }

    /** With a version without singing there are two cards; the others open below and take its place. */
    @Test fun originalBesideItsKaraoke() { val s = Stage(rule)
        val pic: Picture = { px -> val b = android.graphics.Bitmap.createBitmap(px * 2, px * 2, android.graphics.Bitmap.Config.ARGB_8888); val c = android.graphics.Canvas(b); c.drawColor(0xFFE8A0B4.toInt())
            c.drawCircle(px * .7f, px * 1.1f, px * .8f, android.graphics.Paint().apply { color = 0xFF3F8F86.toInt() }); val o = java.io.ByteArrayOutputStream(); b.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, o); android.graphics.ImageDecoder.createSource(java.nio.ByteBuffer.wrap(o.toByteArray())) }
        fun Track.drawn() = Track(id, title, artist, album, audio, pic, info)
        val backs = List(3) { Backing(trackOf(json("k$it", "【カラオケ】夜のしおり / 仮の作者", "カラオケ店$it")).drawn(), if (it == 0) "カラオケ・ガイドなし" else "カラオケ") }
        open(s) { SameSong("夜のしおり", original.drawn(), others, backings = backs) }
        s.settle(1500); s.shot("compare-duo-dark"); assertTrue(says("ほか2件")); assertTrue(says("カラオケ・ガイドなし")); assertFalse(says("カラオケ店1"))
        tap("カラオケ ${backs[0].track.title}"); s.settle(900); assertEquals("k0", s.m.track!!.id); tap("原曲 夜のしおり"); s.settle(900); assertEquals("o", s.m.track!!.id)
        tap("ほかのカラオケ"); s.settle(900); assertTrue(says("カラオケ店1")); rule.onAllNodes(hasText("カラオケ店2"))[0].performTouchInput { click() }; s.settle(900); assertEquals("k2", s.m.track!!.id)
        s.shot("compare-duo-open"); rule.runOnIdle { s.light = true }; s.settle(900); s.shot("compare-duo-light")
        tap("ほかのカラオケ"); s.settle(900); assertTrue("stays on the card", says("カラオケ店2")); assertFalse(says("カラオケ店1")) }

    @Test fun nothingAndFailure() { val s = Stage(rule); var bad = true
        open(s) { if (bad) throw java.io.IOException("つながりません") else SameSong("夜のしおり", null, emptyList()) }
        assertTrue(says("つながりません")); bad = false; tap("再試行"); s.settle(900); assertTrue(says("見つかりませんでした")); assertFalse(says("ほかの歌ってみた"))
        tap("検索を開く"); s.settle(1500); assertEquals("search", s.nav.place.kind); assertEquals("夜のしおり 歌ってみた", s.nav.place.query); assertEquals("video", s.nav.place.filter); assertFalse(s.m.expanded) }

    @Test fun onlyForSongsFromYouTube() { val s = Stage(rule); rule.runOnIdle { s.m.sameSongs = { SameSong("", null, emptyList()) } }
        tap("キュー"); s.settle(600); tap("曲のメニュー"); s.settle(600); assertTrue(has("ラジオを開始")); assertFalse(has("歌ってみたを聴き比べる"))
        tap("ラジオを開始"); s.settle(600); rule.runOnIdle { s.m.queue.clear(); s.m.queue.add(s.m.track!!); s.m.queue.add(song) }; s.settle(900)
        tap("曲のメニュー"); s.settle(600); s.shot("compare-sheet"); tap("歌ってみたを聴き比べる"); s.settle(900); assertTrue(says("見つかりませんでした")); assertEquals("nothing plays by itself", "demo-moonlit", s.m.track!!.id) }

    @Test fun readsTheAnswer() = kotlinx.coroutines.runBlocking {
        val asked = ArrayList<JSONObject>()
        val r = remoteSameSongs { _, a -> asked += a; JSONObject().put("ok", true).put("name", "夜のしおり").put("original", JSONObject.NULL).put("covers", JSONArray(listOf(json("c", "x", "y"))))
            .put("isOriginal", true).put("backings", JSONArray(listOf(json("k", "x", "z").put("official", false).put("guide", false), json("l", "x", "y").put("official", true).put("guide", JSONObject.NULL)))) }(song)
        assertTrue(r.isOriginal); assertEquals(listOf("カラオケ・ガイドなし", "カラオケ・公式"), r.backings.map { it.label })
        assertEquals(208.0, asked[0].getDouble("duration"), 0.0); assertEquals("見本の歌手", asked[0].getString("artist")); assertNull(r.original); assertEquals("y", r.covers.single().artist) }
}
