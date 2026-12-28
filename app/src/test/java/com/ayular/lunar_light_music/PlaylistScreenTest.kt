package com.ayular.lunar_light_music

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** A playlist of one's own on the screen: looking for songs, choosing several, moving and removing them. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w412dp-h915dp-420dpi")
class PlaylistScreenTest {
    @get:Rule val rule = createAndroidComposeRule<androidx.activity.ComponentActivity>()
    private fun node(l: String) = rule.onAllNodesWithContentDescription(l)[0]
    private fun tap(l: String) = node(l).performTouchInput { click() }
    private fun has(l: String) = rule.onAllNodes(hasContentDescription(l)).fetchSemanticsNodes().isNotEmpty()
    private fun Stage.back() { rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }; settle(1500) }
    private fun Stage.look(n: String) { Thread.sleep(200); settle(1100); shot(n) }
    private fun hold(l: String, ms: Long, dy: Float = 0f) = node(l).performTouchInput { down(center); if (dy != 0f) { advanceEventTime(100); moveBy(Offset(0f, dy)) }; advanceEventTime(ms); up() }
    /** Five songs in a playlist of one's own. */
    private fun stage(light: Boolean = false): Stage { val s = Stage(rule, light = light, expanded = false); s.settle(1500)
        rule.runOnIdle { s.m.veil = s.nav::veil; s.m.removed = s.nav::removed; s.m.refiled = { s.nav.renew("playlist") }; s.m.songsOf = s.nav::songsOf; s.m.listed = s.nav::listed
            s.m.playlists.add(Playlist("P1", "夜に聴く", "眠る前に小さな音で流すための曲を集めました。", "PRIVATE", s.m.tracks.toList())); s.m.playlists.add(Playlist("P2", "おきにいり", "", "PRIVATE", listOf(s.m.tracks[1])))
            s.nav.open(Item("playlist", "P1", "夜に聴く", "")) }
        s.settle(1500); return s }
    private fun Stage.titles() = nav.shown(nav.page!!)[0].items.map { it.id.removePrefix("demo-") }

    private fun find(light: Boolean) { val c = if (light) "light" else "dark"; val s = stage(light); s.look("pl-top-$c")
        tap("並び順 元の順"); s.settle(); assertTrue(has("曲順を変更")); s.look("pl-order-$c"); tap("曲名順"); s.settle(); assertNotEquals("moonlit", s.titles()[0]); assertEquals(5, s.titles().size)
        node("このプレイリストの中を探す").performTouchInput { click() }; s.settle(); node("このプレイリストの中を探す").performTextInput("lunar"); s.settle(1500); assertEquals(4, s.titles().size); s.look("pl-find-$c")
        s.back(); assertEquals("back ends the search first", "playlist", s.nav.place.kind); assertEquals(5, s.titles().size); s.back(); assertEquals("home", s.nav.place.kind) }
    @Test fun findDark() = find(false)
    @Test fun findLight() = find(true)

    private fun choose(light: Boolean) { val c = if (light) "light" else "dark"; val s = stage(light); val sift = s.nav.sift(); val was = s.m.track
        hold("曲 紙の月", 450); s.settle(); assertTrue("too short", sift.chosen.isEmpty()); rule.runOnIdle { if (s.m.track !== was) s.m.select(was!!, false) }; s.settle()
        hold("曲 紙の月", 900, 60f); s.settle(); assertTrue("scrolling", sift.chosen.isEmpty())
        rule.runOnIdle { s.nav.list(s.nav.place.key).requestScrollToItem(0) }; s.settle()
        hold("曲 紙の月", 900); s.settle(); assertEquals("letting go keeps it", 1, sift.chosen.size); tap("曲 紙の月"); s.settle(); assertTrue("without any left it is over", sift.chosen.isEmpty())
        hold("曲 紙の月", 900); s.settle(); tap("曲 月明かりのメモ"); s.settle(); assertEquals(2, sift.chosen.size); assertSame("nothing plays", was, s.m.track); s.look("pl-choose-$c")
        s.back(); assertTrue(sift.chosen.isEmpty()); assertEquals("playlist", s.nav.place.kind)
        hold("曲 紙の月", 900); s.settle(); tap("曲 月明かりのメモ"); s.settle(); val n = s.m.queue.size; tap("選んだ曲を次に再生"); s.settle(); assertEquals(n + 2, s.m.queue.size); assertEquals("in the list's order", listOf("demo-moonlit", "demo-paper"), s.m.queue.drop(s.m.queue.indexOf(s.m.track) + 1).take(2).map { it.id }); assertNotNull("its notice is still there and must not cover the buttons", s.m.toast)
        hold("曲 紙の月", 900); s.settle(); tap("曲 月明かりのメモ"); s.settle(); s.look("pl-toast-$c"); tap("選んだ曲を外す"); s.settle(600); assertEquals(3, s.titles().size); s.look("pl-undo-$c"); tap("元に戻す"); s.settle(8000); assertEquals(5, s.titles().size); assertEquals(5, s.m.playlists[0].songs.size)
        hold("曲 紙の月", 900); s.settle(); tap("選んだ曲を外す"); s.settle(8000); assertEquals(4, s.m.playlists[0].songs.size); assertEquals(4, s.titles().size)
        rule.runOnIdle { s.m.addToPlaylist(s.m.playlists[0], s.m.tracks[2]); s.nav.renew("playlist") }; s.settle(1500); assertEquals("it may come back", 5, s.titles().size) }
    @Test fun chooseDark() = choose(false)
    @Test fun chooseLight() = choose(true)

    private fun file(light: Boolean) { val c = if (light) "light" else "dark"; val s = stage(light)
        tap("メニュー ${s.m.tracks[1].title}"); s.settle(); rule.onAllNodesWithContentDescription("プレイリストに追加").onLast().performTouchInput { click() } /* the first one is in the hidden player */; s.settle(1500); s.look("pl-file-$c")
        tap("おきにいり"); s.settle(); tap("夜に聴く"); s.settle(); tap("保存"); s.settle(1500); assertEquals(0, s.m.playlists[1].songs.size); assertEquals(4, s.m.playlists[0].songs.size)
        hold("曲 紙の月", 900); s.settle(); tap("すべて選ぶ"); s.settle(); tap("選んだ曲をリストへ"); s.settle(1500); tap("おきにいり"); s.settle(); tap("保存"); s.settle(1500); assertEquals(4, s.m.playlists[1].songs.size) }
    @Test fun fileDark() = file(false)
    @Test fun fileLight() = file(true)

    private fun arrange(light: Boolean) { val c = if (light) "light" else "dark"; val s = stage(light); tap("並び順 元の順"); s.settle(); tap("曲順を変更"); s.settle()
        val a = node("並べ替え 月明かりのメモ").fetchSemanticsNode().boundsInRoot; val step = node("並べ替え 紙の月").fetchSemanticsNode().boundsInRoot.top - node("並べ替え ${s.m.tracks[1].title}").fetchSemanticsNode().boundsInRoot.top
        val from = Offset(a.right - 60f, a.center.y)
        rule.onRoot().performTouchInput { down(from); for (i in 1..20) { advanceEventTime(16); moveTo(from + Offset(0f, step * 2.2f * i / 20)) } }; s.settle(200); s.look("pl-arrange-$c"); rule.onRoot().performTouchInput { up() }; s.settle(1500)
        assertEquals(listOf("harbor", "paper", "moonlit", "neon", "snow"), s.titles()); assertEquals(s.titles(), s.m.playlists[0].songs.map { it.id.removePrefix("demo-") })
        s.back(); assertFalse(s.nav.sift().arranging); assertEquals("playlist", s.nav.place.kind) }
    @Test fun arrangeDark() = arrange(false)
    @Test fun arrangeLight() = arrange(true)

    @Test fun menuPlaysIt() { val s = stage(); s.back(); tap("Library"); s.settle(1500); rule.runOnIdle { s.nav.chip = "playlist" }; s.settle(); node("メニュー おきにいり").performScrollTo(); tap("メニュー おきにいり"); s.settle(); assertTrue(has("シャッフル再生")); s.look("pl-menu-dark"); tap("再生"); s.settle(1500); assertEquals(listOf("demo-harbor"), s.m.queue.map { it.id }); assertEquals("library", s.nav.place.kind) }
}
