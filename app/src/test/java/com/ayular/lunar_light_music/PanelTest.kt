package com.ayular.lunar_light_music

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.TouchInjectionScope
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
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
class PanelTest {
    @get:Rule val rule = createAndroidComposeRule<androidx.activity.ComponentActivity>()
    private val dp = 2.625f
    private fun touch(f: TouchInjectionScope.() -> Unit) = rule.onRoot().performTouchInput(f)
    private fun at(x: Float, y: Float) = Offset(x * dp, y * dp)
    /** Raw positions in dp, as a finger would go. */
    private fun drag(from: Offset, to: Offset, steps: Int = 10, stepMs: Long = 16, hold: Long = 0) = touch {
        down(from); for (i in 1..steps) moveTo(from + (to - from) * (i / steps.toFloat()), stepMs); if (hold > 0) { advanceEventTime(hold); move() }; up()
    }
    private fun tap(x: Float, y: Float) = touch { down(at(x, y)); advanceEventTime(60); up() }
    private fun Stage.title() = m.track!!.id

    private fun Stage.order() = m.queue.map { it.id.drop(5) }
    private fun shown(text: String) = rule.onAllNodes(hasContentDescription(text)).fetchSemanticsNodes().isNotEmpty()
    private fun back() = rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }

    @Test fun opensAndCloses() { val s = Stage(rule)
        tap(205f, 813f); s.settle(400); assertTrue(shown("シートを閉じる"))
        back(); s.settle(400); assertFalse(shown("シートを閉じる")); assertTrue("the player stays", s.m.expanded)
        tap(275f, 813f); s.settle(400); assertTrue(shown("シートを閉じる")); tap(200f, 100f); s.settle(400); assertFalse("outside closes", shown("シートを閉じる")); assertTrue(s.m.expanded)
        tap(275f, 813f); s.settle(400); tap(375f, 205f); s.settle(400); assertFalse(shown("シートを閉じる")); assertTrue(s.sound.log.isEmpty()) }

    @Test fun headSwipe() { val s = Stage(rule); tap(205f, 813f); s.settle(400)
        drag(at(250f, 200f), at(250f, 260f), 10, 40, hold = 100); s.settle(400); assertTrue("60 slow stays", shown("シートを閉じる"))
        drag(at(250f, 200f), at(250f, 245f), 4, 16); s.settle(400); assertFalse("a flick closes", shown("シートを閉じる"))
        tap(205f, 813f); s.settle(400); drag(at(250f, 200f), at(250f, 290f), 10, 40, hold = 100); s.settle(400); assertFalse("past 72 closes", shown("シートを閉じる")); assertTrue(s.m.expanded) }

    @Test fun queueTap() { val s = Stage(rule, track = 1); tap(205f, 813f); s.settle(600)
        tap(200f, 530f); s.settle(600); assertEquals("demo-neon", s.title())
        tap(200f, 530f); s.settle(400); assertTrue("the current one stops and starts", s.sound.log.last().startsWith("playing")); assertEquals("demo-neon", s.title()) }

    @Test fun queueHandleDrag() { val s = Stage(rule, track = 1); tap(205f, 813f); s.settle(600)
        touch { down(at(377f, 333f)); for (i in 1..10) moveTo(at(377f, 333f + 14 * i), 30) }; s.settle(100); s.shot("queue-drag"); touch { up() }; s.settle(600)
        assertEquals(listOf("harbor", "paper", "moonlit", "neon", "snow"), s.order()); assertEquals("demo-harbor", s.title()); assertTrue(s.sound.log.isEmpty())
        drag(at(377f, 596f), at(377f, 320f), 10, 30); s.settle(600); assertEquals("snow", s.order()[0]) }

    @Test fun queueLongPress() { val s = Stage(rule, track = 1); tap(205f, 813f); s.settle(600)
        touch { down(at(200f, 333f)); advanceEventTime(400); move() }; s.settle(400); touch { for (i in 1..10) moveTo(at(200f, 333f + 7 * i), 30); up() }; s.settle(600)
        assertEquals(listOf("harbor", "moonlit", "paper", "neon", "snow"), s.order())
        drag(at(200f, 333f), at(200f, 420f), 5, 20); s.settle(600); assertEquals("a quick move only scrolls", "harbor", s.order()[0]) }

    @Test fun lyrics() { val s = Stage(rule, track = 1); tap(275f, 813f); s.settle(1500); assertEquals(6, s.m.lyricIndex)
        tap(206f, 654f); s.settle(1500); assertEquals(listOf("seek 35.0"), s.sound.log); assertEquals(7, s.m.lyricIndex)
        press("+0.25"); s.settle(400); assertEquals(.25, s.m.lyricOffsets["demo-harbor"]!!, 1e-9); assertEquals("a later offset brings the line back", 6, s.m.lyricIndex)
        press("+5"); press("+1"); press("−0.25"); s.settle(400); assertEquals(6.0, s.m.lyricOffsets["demo-harbor"]!!, 1e-9); assertTrue(shown("+6.00s"))
        repeat(14) { press("+5"); s.settle(60) }; assertEquals(60.0, s.m.lyricOffsets["demo-harbor"]!!, 1e-9); s.shot("lyrics-shift")
        press("+60.00s"); s.settle(400); assertTrue(s.m.lyricOffsets.isEmpty())
        repeat(14) { press("−5"); s.settle(60) }; press("−1"); s.settle(400); assertEquals(-60.0, s.m.lyricOffsets["demo-harbor"]!!, 1e-9); press("−60.00s"); s.settle(400)
        press("コピー"); s.settle(300); assertEquals("歌詞をコピーしました", s.m.toast!!.let { it.toString() + "歌詞をコピーしました" }.takeLast(10)) }

    private fun press(label: String, n: Int = 0) = rule.onAllNodes(hasContentDescription(label))[n].performTouchInput { down(center); advanceEventTime(60); up() }

    @Test fun songMenu() { val s = Stage(rule, track = 1); tap(205f, 813f); s.settle(600)
        press("曲のメニュー", 1); s.settle(600); assertTrue(shown("先頭に移動")); press("次に再生"); s.settle(600)
        assertFalse("choosing closes it", shown("先頭に移動")); assertEquals(6, s.m.queue.size); assertEquals(s.m.queue[2].id, s.m.queue.drop(3).first { it.id == s.m.queue[2].id }.id); assertEquals("次に再生に追加しました", s.m.toast!!.title)
        press("曲のメニュー", 3); s.settle(600); val last = s.m.queue.toList(); back(); s.settle(400); assertFalse(shown("ラジオを開始")); assertTrue("only the menu closes", shown("シートを閉じる")); assertEquals(last, s.m.queue.toList())
        press("曲のメニュー", 1); s.settle(600); press("キューから削除"); s.settle(600); assertEquals(5, s.m.queue.size)
        press("曲のメニュー", 1); s.settle(600); tap(200f, 100f); s.settle(400); assertFalse("outside closes the menu only", shown("ラジオを開始")); assertTrue(shown("シートを閉じる"))
        press("すべて削除"); s.settle(600); assertEquals("only what is to come goes", listOf("moonlit", "harbor"), s.order()); assertTrue(s.sound.log.isEmpty())
        s.shot("undo"); press("元に戻す"); s.settle(600); assertEquals(5, s.m.queue.size); assertNull(s.m.toast); assertTrue(s.sound.log.isEmpty()) }

    /** How far beside a small button a finger still counts. */
    @Test fun smallButtonsReachOut() { val s = Stage(rule, track = 1); tap(275f, 813f); s.settle(1500)
        fun near(label: String, dy: Float) = rule.onAllNodes(hasContentDescription(label))[0].performTouchInput { down(Offset(center.x, center.y + dy * dp)); advanceEventTime(60); up() }
        near("+0.25", 19f); s.settle(400); assertEquals(.25, s.m.lyricOffsets["demo-harbor"] ?: 0.0, 1e-9); near("−0.25", -15f); s.settle(400); assertTrue(s.m.lyricOffsets.isEmpty()); assertTrue(s.sound.log.isEmpty()) }

    @Test fun moveFrontAndPast() { val s = Stage(rule, track = 2); tap(205f, 813f); s.settle(600)
        rule.runOnIdle { s.m.moveFront(s.m.queue[4]) }; assertEquals(listOf("moonlit", "harbor", "paper", "snow", "neon"), s.order())
        rule.runOnIdle { s.m.removeFromQueue(s.m.track!!) }; assertEquals("the current song stays", 5, s.m.queue.size) }

    @Test fun playlists() { val s = Stage(rule, track = 1); var saved = 0; s.m.onPlaylists = { saved++ }
        press("プレイリストに追加"); s.settle(600); press("＋ 新規"); s.settle(600)
        press("作成"); s.settle(300); assertTrue("needs a name", s.m.playlists.isEmpty()); assertTrue(shown("公開設定"))
        rule.onNode(hasContentDescription("プレイリスト名")).performTextInput(" 夜 "); press("公開設定"); s.settle(300); press("限定公開"); s.settle(300); press("作成"); s.settle(600)
        s.m.playlists.single().let { assertEquals("夜", it.title); assertEquals("UNLISTED", it.privacy); assertEquals(listOf("demo-harbor"), it.songs.map { t -> t.id }) }
        assertEquals("プレイリストを作成しました", s.m.toast!!.title); assertFalse(shown("公開設定"))
        press("プレイリストに追加"); s.settle(600); press("夜"); s.settle(300); press("保存"); s.settle(600); assertEquals("it was in there already", 0, s.m.playlists.single().songs.size)
        rule.runOnIdle { s.m.select(s.m.tracks[2], false); s.sound.log.clear() }; s.settle(600); press("プレイリストに追加"); s.settle(600); press("夜"); s.settle(300); press("保存"); s.settle(600); assertEquals(1, s.m.playlists.single().songs.size); assertEquals("プレイリストに追加しました", s.m.toast!!.title); assertEquals(3, saved); assertTrue(s.sound.log.isEmpty()) }

    /** Fetched before the panel opens, or opened a second time: the lines are there, too. */
    @Test fun lyricsThatWereThereBefore() { val s = Stage(rule, track = 1); rule.runOnIdle { s.m.openLyrics() }; s.settle(300); s.sound.pos = 52.0; tap(275f, 813f); s.settle(1500)
        fun bright(): Int { val b = rule.onRoot().captureToImage().asAndroidBitmap(); var n = 0; for (y in (400 * dp).toInt() until (860 * dp).toInt() step 2) for (x in (60 * dp).toInt() until (350 * dp).toInt() step 2) if (android.graphics.Color.luminance(b.getPixel(x, y)) > .3f) n++; return n }
        assertTrue("lines are drawn", bright() > 500) }
    @Test fun lyricsSearch() { val s = Stage(rule, track = 1); val f = s.m.lyrics as FakeLyrics; f.plain = true; tap(275f, 813f); s.settle(1500)
        assertFalse(s.m.lyricsTimed); assertEquals(-1, s.m.lyricIndex)
        press("歌詞を検索"); s.settle(600); assertEquals(listOf(""), f.asked); assertTrue(shown("歌詞の候補 Harbor Lights (Live)"))
        rule.onNode(hasContentDescription("曲名、歌手名")).performTextReplacement("ない"); rule.onNode(hasContentDescription("曲名、歌手名")).performImeAction(); s.settle(600); assertFalse(shown("歌詞の候補 Harbor Lights")); assertEquals("ない", f.asked.last())
        press("戻る"); s.settle(600); assertFalse(s.m.lyricsTimed)
        press("歌詞を検索"); s.settle(600); press("歌詞の候補 Harbor Lights"); s.settle(900); assertTrue("the chosen lyrics are used", s.m.lyricsTimed); assertEquals(6, s.m.lyricIndex) }

    @Test fun lyricsFail() { val s = Stage(rule, track = 1); val f = s.m.lyrics as FakeLyrics; f.failing = true; tap(275f, 813f); s.settle(900)
        assertEquals("歌詞の取得に失敗しました: つながりません", s.m.lyricsError); f.failing = false; press("再試行"); s.settle(900); assertTrue(s.m.lyricsTimed) }

    @Test fun names() {
        assertEquals("プロポーズ", SongName.of("【歌ってみた】プロポーズ / なとり Covered by someone", "someone").first())
        assertEquals("Harbor Lights", SongName.of("Harbor Lights (Extended Mix) feat. X", "Lunar").first())
        val l = parseLrc("[00:12.50][01:02.00]a\n[ti:x]\n[00:05]b"); assertEquals(listOf(5.0, 12.5, 62.0), l.map { it.at }); assertEquals(listOf("b", "a", "a"), l.map { it.text })
        fun hit(t: String, d: Double, timed: Boolean) = LyricHit(t, "", d, Lyrics(listOf(LyricLine(0.0, t)), timed))
        assertEquals(listOf("near timed", "near plain", "far"), rankLyrics(listOf(hit("far", 200.0, true), hit("near plain", 100.0, false), hit("near timed", 103.0, true), hit("far", 200.0, true)), 100.0).map { it.hit.title }) }
}
