package com.ayular.lunar_light_music

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w412dp-h915dp-420dpi")
class BrowseTest {
    @get:Rule val rule = createAndroidComposeRule<androidx.activity.ComponentActivity>()
    private fun at(x: Float, y: Float) = Offset(x * 2.625f, y * 2.625f)
    private fun tap(l: String) = rule.onAllNodesWithContentDescription(l)[0].performTouchInput { click() }
    private fun drag(a: Offset, b: Offset, steps: Int = 8, hold: Long = 0) = rule.onRoot().performTouchInput { down(a); for (i in 1..steps) { advanceEventTime(16); moveTo(a + (b - a) * (i / steps.toFloat())) }; if (hold > 0) { advanceEventTime(hold); moveBy(Offset(0f, .1f)) }; up() }
    private fun stage() = Stage(rule, expanded = false).also { it.settle(1500) }
    private fun Stage.back() { rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }; settle(1500) }
    private fun has(l: String) = rule.onAllNodes(hasContentDescription(l)).fetchSemanticsNodes().isNotEmpty()

    @Test fun tabsAndBack() { val s = stage()
        tap("Library"); s.settle(1500); assertEquals("library", s.nav.place.kind)
        rule.runOnIdle { s.nav.list("library:").dispatchRawDelta(500f) }; s.settle()
        val at = s.nav.list("library:").let { it.firstVisibleItemIndex to it.firstVisibleItemScrollOffset }; assertTrue(at != 0 to 0)
        tap("History"); s.settle(1500); s.back(); assertEquals("library", s.nav.place.kind)
        assertEquals("scrolled where it was", at, s.nav.list("library:").let { it.firstVisibleItemIndex to it.firstVisibleItemScrollOffset })
        tap("進む"); s.settle(1500); assertEquals("history", s.nav.place.kind); s.back(); s.back(); assertEquals("home", s.nav.place.kind); assertFalse(s.nav.canBack)
        tap("Stats"); s.settle(1500); tap("Settings"); s.settle(1500); assertEquals("settings", s.nav.place.kind) }

    @Test fun songPlaysAndMenu() { val s = stage()
        tap("クイックピック Neon Tide"); s.settle(1500); assertEquals("demo-neon", s.m.track!!.id); assertTrue(s.sound.on); assertFalse(s.m.expanded); assertEquals("home", s.nav.place.kind)
        val n = s.m.queue.size; tap("メニュー Neon Tide"); s.settle(); tap("キューに追加"); s.settle(); assertEquals(n + 1, s.m.queue.size)
        rule.onNodeWithContentDescription("クイックピック Neon Tide").performTouchInput { down(center); advanceEventTime(700); up() }; s.settle(); assertTrue("long press opens the menu", has("ラジオを開始")) ; s.back(); assertEquals("home", s.nav.place.kind); assertFalse(has("ラジオを開始")) }

    @Test fun swipeRow() { val s = stage(); val n = s.m.queue.size; val t = s.m.track!!.id
        drag(at(120f, 230f), at(260f, 230f)); s.settle(); assertEquals("next", n + 1, s.m.queue.size); assertEquals("demo-moonlit", s.m.queue[s.m.queue.indexOf(s.m.track) + 1].id)
        drag(at(300f, 300f), at(160f, 300f)); s.settle(); assertEquals("queue", n + 2, s.m.queue.size); assertEquals("demo-harbor", s.m.queue.last().id)
        drag(at(120f, 230f), at(180f, 230f)); s.settle(); assertEquals("too short", n + 2, s.m.queue.size); assertEquals("never plays", t, s.m.track!!.id)
        drag(at(200f, 500f), at(205f, 300f)); s.settle(); assertEquals("scrolling adds nothing", n + 2, s.m.queue.size); assertTrue(s.nav.list("home:").firstVisibleItemIndex > 0) }

    /** A thumb's arc scrolls; Android taking the finger for its back gesture presses nothing. */
    @Test fun slantedAndTaken() { val s = stage(); val n = s.m.queue.size
        rule.onRoot().performTouchInput { down(at(300f, 500f)); for (i in 1..20) { advanceEventTime(16); moveTo(at(300f - 7f * i, 500f - 4f * i)) }; up() }; s.settle(); assertEquals("slanted", n, s.m.queue.size)
        rule.runOnIdle { s.nav.list("home:").requestScrollToItem(0) }; s.settle()
        rule.onAllNodes(hasContentDescription("メニュー Neon Tide"))[0].performTouchInput { down(center); advanceEventTime(40); moveBy(Offset(-10f, 0f)); advanceEventTime(16); cancel() }; s.settle(); assertFalse("dots", has("ラジオを開始"))
        rule.onNodeWithContentDescription("クイックピック Neon Tide").performTouchInput { down(center); for (i in 1..20) { advanceEventTime(16); moveBy(Offset(-20f, 0f)) }; cancel() }; s.settle(); assertEquals("taken", n, s.m.queue.size) }

    @Test fun pullRefreshes() { val s = stage(); val n = s.catalog.asked.count { it == "home:" }
        drag(at(200f, 200f), at(200f, 260f), hold = 200); s.settle(2500); assertEquals("a short pull does nothing", n, s.catalog.asked.count { it == "home:" })
        drag(at(200f, 200f), at(200f, 480f), hold = 200); s.settle(2500); assertEquals(n + 1, s.catalog.asked.count { it == "home:" }); assertEquals("home", s.nav.place.kind) }

    @Test fun search() { val s = stage()
        val f = rule.onNodeWithContentDescription("検索欄"); f.performTouchInput { click() }; s.settle(); assertTrue(has("検索 Harbor Lights"))
        tap("履歴から削除 Harbor Lights"); s.settle(); assertFalse(has("検索 Harbor Lights")); assertFalse("Harbor Lights" in s.recent)
        f.performTextInput("月"); s.settle(); assertTrue(has("検索 月明かりのメモ")); assertEquals("only once typing rests", 1, s.catalog.asked.count { it == "suggest:月" })
        f.performImeAction(); s.settle(1500); assertEquals("search", s.nav.place.kind); assertEquals("月", s.recent[0]); assertFalse("the panel is gone", has("検索 月明かりのメモ")); rule.onNodeWithText("10件").fetchSemanticsNode()
        rule.runOnIdle { s.nav.filter("song") }; s.settle(1500); rule.onNodeWithText("3件").fetchSemanticsNode()
        s.back(); assertEquals("home", s.nav.place.kind) }

    @Test fun libraryChipsAndPlaylist() { val s = stage(); tap("Library"); s.settle(1500)
        rule.onNodeWithText("曲").performScrollTo().performTouchInput { click() }; s.settle(); assertTrue(rule.onAllNodes(hasContentDescription("カード", substring = true)).fetchSemanticsNodes().isEmpty())
        rule.runOnIdle { s.m.createPlaylist("てすと", "", "PRIVATE", s.m.tracks[2]) }; rule.runOnIdle { s.nav.forget("library") }; s.settle(1500)
        val p = s.m.playlists.last(); rule.runOnIdle { s.nav.open(Item("playlist", p.id, p.title, "")) }; s.settle(1500)
        tap("すべて再生"); s.settle(1500); assertEquals(1, s.m.queue.size); assertEquals(p.songs[0].id, s.m.track!!.id)
        tap("メニュー ${p.songs[0].title}"); s.settle(); tap("プレイリストから削除"); s.settle(1500); rule.runOnIdle { s.m.finishRemoval() }; assertEquals(0, s.m.playlists.last().songs.size) }

    @Test fun failure() { val s = stage(); s.catalog.failing = true; tap("History"); s.settle(1500); rule.onNodeWithText("読み込みに失敗しました").fetchSemanticsNode()
        s.catalog.failing = false; rule.onNodeWithText("再試行").performTouchInput { click() }; s.settle(1500); assertNotNull(s.nav.page) }
}
