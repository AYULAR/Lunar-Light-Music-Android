package com.ayular.lunar_light_music

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.media3.common.C
import androidx.media3.common.audio.AudioProcessor
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.log10
import kotlin.math.sin

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w412dp-h915dp-420dpi")
class SettingsTest {
    @get:Rule val rule = createAndroidComposeRule<androidx.activity.ComponentActivity>()
    private fun tap(l: String) = rule.onAllNodesWithContentDescription(l)[0].performTouchInput { click() }
    private fun has(l: String) = rule.onAllNodes(hasContentDescription(l)).fetchSemanticsNodes().isNotEmpty()
    private fun Stage.group(i: Int, down: Float = 0f) { rule.runOnIdle { nav.list("settings:").requestScrollToItem(i) }; settle(); if (!has(SETTING_GROUPS[i])) fail(); tap(SETTING_GROUPS[i]); settle(); rule.runOnIdle { nav.list("settings:").requestScrollToItem(i) }; settle(); down(down) }
    private fun Stage.down(y: Float) { rule.runOnIdle { nav.list("settings:").dispatchRawDelta(y * 2.625f) }; settle() }
    private fun stage(s: Settings = Settings()) = Stage(rule, expanded = false, settings = s).also { it.settle(1500); tap("Settings"); it.settle(1500) }

    @Test fun kept() { var out = ""; val a = Settings(); a.onSave = { out = it }
        a.put("eqGains" to listOf(1f, 2f, -3f, 0f, .5f), "theme" to "light", "vizIntensity" to .85f, "limiter" to false, "sponsorBlockCategories" to listOf("intro"))
        val b = Settings(out); for (k in Settings.DEFAULTS.keys) assertEquals(k, a.json().let { org.json.JSONObject(it).get(k).toString() }, b.json().let { org.json.JSONObject(it).get(k).toString() })
        assertEquals(listOf(1f, 2f, -3f, 0f, .5f), b.list<Float>("eqGains")); assertEquals(.85f, b.num("vizIntensity")); assertEquals("broken data falls back", "dark", Settings("{oops").text("theme"))
        assertTrue(Settings("""{"limiter":"no idea","theme":"light"}""").let { it.on("limiter") && it.text("theme") == "light" }) }

    @Test fun sound() { val s = stage(); s.group(2, 200f)
        tap("低音ブースト"); s.settle(); assertEquals(Tone(eq = true, gains = listOf(6f, 4f, 1f, -1f, -2f)), s.sound.heard); assertTrue(has("イコライザー 有効"))
        tap("イコライザー 有効"); s.settle(); assertFalse(s.sound.heard.eq)
        rule.onNodeWithContentDescription("60 Hz").performTouchInput { swipe(center, Offset(width - 1f, center.y + 6), 200) }; s.settle(); assertEquals(12f, s.sound.heard.gains[0])
        rule.onNodeWithContentDescription("230 Hz").performTouchInput { click(Offset(1f, center.y)) }; s.settle(); assertEquals(-12f, s.sound.heard.gains[1])
        val before = s.sound.heard; val at = s.nav.list("settings:").firstVisibleItemScrollOffset
        rule.onNodeWithContentDescription("910 Hz").performTouchInput { swipe(center, center - Offset(0f, 300f), 200) }; s.settle(); assertEquals("scrolling sets nothing", before, s.sound.heard); assertTrue(s.nav.list("settings:").firstVisibleItemScrollOffset > at) }

    @Test fun visualizer() { val s = stage(); s.group(5)
        tap("激しい"); s.settle(); assertEquals(2.2f, s.m.viz.settings.sensitivity); assertEquals("intense", s.settings.text("vizPreset")); tap("波"); tap("ゲーミング"); s.settle(); assertTrue(s.m.viz.settings.wave && s.m.viz.settings.gaming)
        rule.onNodeWithContentDescription("描画回数").performTouchInput { click(Offset(width - 1f, center.y)) }; s.settle(); assertEquals(30, s.m.viz.settings.fps)
        tap("ビジュアライザーの色"); s.settle(); rule.onNodeWithContentDescription("鮮やかさ").performTouchInput { click(Offset(1f, center.y)) }; s.settle(); tap("決定"); s.settle()
        assertEquals("custom", s.settings.text("vizColorMode")); val c = Color(s.m.viz.settings.color!!); assertEquals(c.red, c.green, .02f)
        tap("ビジュアライザー 有効"); s.settle(); assertFalse(s.m.viz.settings.on) }

    @Test fun general() { val s = stage(); s.group(3); val own = s.m.accent
        tap("ライト"); s.settle(); assertEquals("light", s.settings.text("theme"))
        rule.onNodeWithContentDescription("ぼかしの強さ").performTouchInput { click(Offset(1f, center.y)) }; s.settle(); assertEquals(0f, s.m.look.blur); assertFalse(s.m.look.clear); s.shot("extra-noblur")
        s.group(3); s.group(6); tap("軽量モード（省電力向け） 無効"); s.settle(); assertTrue(s.m.look.low && quick && !s.m.viz.settings.on); s.shot("extra-low")
        tap("軽量モード（省電力向け） 有効"); s.settle(); assertTrue(!quick && s.m.viz.settings.on)
        s.group(6); s.group(1); tap("1.5x"); s.settle(); assertEquals(1.5f, s.m.speed); assertTrue("tune 1.5 0" in s.sound.log)
        s.group(1); s.group(2); tap("優先コーデック"); s.settle(); s.shot("extra-select"); tap("AAC 優先"); s.settle(); assertEquals("aac", s.settings.text("preferredCodec"))
        s.group(2); s.group(3); tap("アクセントカラー"); s.settle(); s.shot("extra-color"); tap("決定"); s.settle(); assertNotEquals(own, s.m.accent); tap("自動に戻す"); s.settle(); assertEquals(own, s.m.accent) }

    /** Every setting is still somewhere, and in one place only. */
    @Test fun everyPartOpens() { val s = stage(); val seen = mutableListOf<String>()
        for (i in SETTING_GROUPS.indices) { s.group(i); assertTrue(SETTING_GROUPS[i], has(SETTING_GROUPS[i])); s.shot("part-$i"); tap(SETTING_GROUPS[i]); s.settle(); seen += SETTING_GROUPS[i] }
        assertEquals(11, seen.toSet().size) }

    @Test fun low() { val s = Stage(rule, settings = Settings().apply { put("lowPowerMode" to true) }); rule.runOnIdle { s.m.toggle() }; s.settle(2000); assertFalse(s.m.viz.isRunning); s.shot("extra-low-player"); tap("歌詞"); s.settle(1500); s.shot("extra-low-lyrics"); assertTrue(s.m.lyricLines.isNotEmpty()) }

    @Test fun loginComesFirst() { val s = stage(); s.group(0); assertTrue(has("ログイン")); assertFalse("for developers only", has("適用")); s.shot("login"); tap("詳しい情報"); s.settle(); assertTrue(has("適用") && has("Cookie を同期")); s.shot("login-more") }

    @Test fun songNoticeStartsOff() {
        assertFalse(Settings().on("toastEnabled")); assertTrue(Settings().on("updateNotify"))
        val old = Settings("""{"toastEnabled":true,"theme":"light"}"""); assertFalse("saved only because it was the default", old.on("toastEnabled")); assertEquals("light", old.text("theme"))
        old.put("toastEnabled" to true); assertTrue("chosen since then", Settings(old.json()).on("toastEnabled")) }

    @Test fun notices() { val set = Settings().apply { put("toastEnabled" to false, "notifyNextUp" to false) }; val s = Stage(rule, settings = set)
        rule.runOnIdle { s.m.toggle() }; s.settle(); rule.runOnIdle { s.m.next() }; s.settle(); assertNull(s.m.toast); rule.runOnIdle { s.sound.pos = 92.0; s.m.showProgress(true) }; s.settle(); assertNull(s.m.nextUp)
        rule.runOnIdle { set.put("toastEnabled" to true, "notifyNextUp" to true); s.m.showProgress(true); s.m.next() }; s.settle(); assertNotNull(s.m.toast) }

    @Test fun searches() { val s = stage(); rule.runOnIdle { s.nav.keepSearches = { false }; s.nav.showLately = { false }; val was = s.recent; s.nav.search("月"); assertEquals(was, s.recent); s.nav.suggest("", false) }; s.settle(); assertTrue(s.nav.lately.isEmpty()) }

    @Test fun stats() { val s = stage(); tap("Stats"); s.settle(1500)
        rule.onNodeWithText("118 回").fetchSemanticsNode(); tap("今週"); s.settle(); rule.onNodeWithText("32 回").fetchSemanticsNode()
        rule.runOnIdle { s.nav.list("stats:").dispatchRawDelta(560 * 2.625f) }; s.settle(); tap("1位 Neon Tide"); s.settle(); assertEquals("demo-neon", s.m.track!!.id)
        rule.runOnIdle { s.nav.list("stats:").dispatchRawDelta(9999f) }; s.settle(); tap("統計をリセット"); s.settle(); tap("キャンセル"); s.settle(); assertTrue(has("統計をリセット"))
        tap("1位 Lunar Demo"); s.settle(1500); assertEquals("search", s.nav.place.kind); assertEquals("artist", s.nav.place.filter); assertEquals("Lunar Demo", s.nav.place.query) }

    @Test fun managing() { val s = stage(); rule.runOnIdle { s.m.createPlaylist("まえ", "", "PRIVATE", s.m.tracks[0]); val p = s.m.playlists.last(); s.nav.open(Item("playlist", p.id, p.title, "")) }; s.settle(1500)
        tap("管理"); s.settle(); rule.onNodeWithContentDescription("プレイリスト名").performTextReplacement(" "); tap("保存"); s.settle(); rule.onNodeWithText("名前を入力してください").fetchSemanticsNode()
        rule.onNodeWithContentDescription("プレイリスト名").performTextReplacement("あと"); tap("保存"); s.settle(1500); assertEquals("あと", s.m.playlists.last().title); assertEquals(1, s.m.playlists.last().songs.size); assertTrue(rule.onAllNodes(androidx.compose.ui.test.hasText("あと")).fetchSemanticsNodes().isNotEmpty())
        tap("管理"); s.settle(); tap("このプレイリストを削除"); s.settle(); assertEquals("asks once more", 1, s.m.playlists.size); tap("本当に削除しますか？（もう一度クリック）"); s.settle(1500); assertTrue(s.m.playlists.isEmpty()); assertEquals("settings", s.nav.place.kind) }

    // ---- the sound itself ----
    private fun level(t: Tone, hz: Double, amp: Float = .1f, sec: Double = 1.0): Double { val c = ToneChain(48000f); c.set(t); val x = FloatArray(1); var top = 0f; val n = (48000 * sec).toInt()
        for (i in 0 until n) { x[0] = amp * sin(2 * PI * hz * i / 48000).toFloat(); c.run(x, 1); if (i > n * 3 / 4) top = maxOf(top, abs(x[0])) }; return 20 * log10(top / amp.toDouble()) }
    @Test fun bands() { val hz = doubleArrayOf(60.0, 230.0, 910.0, 3400.0, 10000.0)
        for (i in 0..4) { val t = Tone(eq = true, gains = List(5) { if (it == i) 9f else 0f }, limiter = false); val at = if (i == 0) 15.0 else if (i == 4) 21000.0 else hz[i]
            assertEquals("band $i", 9.0, level(t, at), .6); assertEquals("far from band $i", 0.0, level(t, if (i < 2) 15000.0 else 20.0), .3) }
        assertEquals(-6.0, level(Tone(eq = true, preamp = -6f), 1000.0), .05); assertEquals("off is off", 0.0, level(Tone(gains = List(5) { 9f }, preamp = 6f), 60.0), .01)
        assertTrue("limited", 0.98 >= Math.pow(10.0, level(Tone(eq = true, preamp = 12f), 500.0, .9f) / 20) * .9f - 1e-4); assertTrue("quiet songs come up", level(Tone(loudness = true), 500.0, .06f, 30.0) > 3) }

    /** What stopped every song on the phone: an empty buffer that is both source and target. */
    @Test fun nothingYet() { for (p in listOf(ToneProcessor(), VoiceProcessor())) for (t in listOf(Tone(), Tone(limiter = false))) { (p as? ToneProcessor)?.tone = t
        p.configure(AudioProcessor.AudioFormat(48000, 2, C.ENCODING_PCM_16BIT)); p.flush(AudioProcessor.StreamMetadata.DEFAULT); p.queueInput(AudioProcessor.EMPTY_BUFFER); assertEquals(0, p.output.remaining()) } }

    @Test fun fading() { val p = ToneProcessor(); p.tone = Tone(fadeIn = .5f); p.fresh = true; p.configure(AudioProcessor.AudioFormat(48000, 2, C.ENCODING_PCM_16BIT)); p.flush(AudioProcessor.StreamMetadata.DEFAULT)
        val b = ByteBuffer.allocateDirect(48000 * 4).order(ByteOrder.nativeOrder()); repeat(96000) { b.putShort(10000) }; b.flip(); p.queueInput(b); val o = p.output; assertEquals((48000 * 4), o.remaining())
        fun at(i: Int) = o.getShort(i * 4).toInt()
        assertEquals(0, at(0)); near(5000, at(12000), 5); assertEquals(10000, at(24000)); assertEquals(10000, at(47999)) }
    private fun near(a: Int, b: Int, d: Int) = assertTrue("$b is not $a", abs(a - b) <= d)
}
