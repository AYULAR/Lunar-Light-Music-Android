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
    /** Songs in rows of their own. */
    private fun songs() = stage().also { s -> rule.runOnIdle { s.nav.open(Item("album", "x", "x", "")) }; s.settle(1500) }
    private fun y(l: String) = rule.onNodeWithContentDescription(l).fetchSemanticsNode().boundsInRoot.center.y / 2.625f
    private fun has(l: String) = rule.onAllNodes(hasContentDescription(l)).fetchSemanticsNodes().isNotEmpty()

    @Test fun tabsAndBack() { val s = stage()
        tap("Library"); s.settle(1500); assertEquals("library", s.nav.place.kind)
        rule.runOnIdle { s.nav.list("library:").dispatchRawDelta(500f) }; s.settle()
        val at = s.nav.list("library:").let { it.firstVisibleItemIndex to it.firstVisibleItemScrollOffset }; assertTrue(at != 0 to 0)
        tap("History"); s.settle(1500); s.back(); assertEquals("library", s.nav.place.kind)
        assertEquals("scrolled where it was", at, s.nav.list("library:").let { it.firstVisibleItemIndex to it.firstVisibleItemScrollOffset })
        assertTrue(has("戻る")); s.back(); assertFalse("nowhere to go back to", has("戻る")); assertEquals("home", s.nav.place.kind); assertFalse(s.nav.canBack)
        tap("Stats"); s.settle(1500); tap("Settings"); s.settle(1500); assertEquals("settings", s.nav.place.kind) }

    /** Cards that have been on screen for a moment are asked for, and then open without asking again. */
    @Test fun cardsComeAhead() { val s = stage()
        tap("Library"); s.settle(1500); assertTrue("not on every connection", s.catalog.asked.none { it.startsWith("playlist:") }); tap("Home"); s.settle(1500)
        rule.runOnIdle { s.catalog.keeping = true; s.nav.early = { true } }; tap("Library"); s.settle(1500); val came = s.catalog.asked.filter { it.startsWith("playlist:") }
        assertTrue(came.toString(), came.isNotEmpty()); assertEquals("once each", came.distinct(), came); val id = came.first().substringAfter(':')
        rule.runOnIdle { s.nav.open(Item("playlist", id, "x", "")); assertNotNull("there at once", s.nav.page) }; s.settle(1500)
        assertEquals(1, s.catalog.asked.count { it == "playlist:$id" }); assertEquals("playlist", s.nav.page!!.kind)
        rule.runOnIdle { s.nav.retry() }; s.settle(1500); assertEquals("asked for anew by hand", 2, s.catalog.asked.count { it == "playlist:$id" }) }

    /** Tapped while its page is still on its way: that one is waited for. */
    @Test fun cardOnItsWay() { val s = stage(); rule.runOnIdle { s.catalog.keeping = true; s.nav.early = { true }; s.catalog.hold = "playlist:" }
        tap("Library"); s.settle(1500); val id = s.catalog.asked.first { it.startsWith("playlist:") }.substringAfter(':'); assertTrue("two at a time", s.catalog.asked.count { it.startsWith("playlist:") } <= 2)
        rule.mainClock.autoAdvance = false // What stands in for the page never rests.
        rule.runOnUiThread { s.nav.open(Item("playlist", id, "x", "")) }; rule.mainClock.advanceTimeBy(500); assertNull(s.nav.page)
        s.catalog.gate.complete(Unit); s.settle(1500); rule.mainClock.autoAdvance = true; assertNotNull(s.nav.page); assertEquals(1, s.catalog.asked.count { it == "playlist:$id" }) }

    @Test fun songPlaysAndMenu() { val s = stage()
        tap("クイックピック Neon Tide"); s.settle(1500); assertEquals("demo-neon", s.m.track!!.id); assertTrue(s.sound.on); assertFalse(s.m.expanded); assertEquals("home", s.nav.place.kind)
        val n = s.m.queue.size; rule.onNodeWithContentDescription("クイックピック Neon Tide").performTouchInput { down(center); advanceEventTime(700); up() }; s.settle(); tap("キューに追加"); s.settle(); assertEquals(n + 1, s.m.queue.size)
        rule.onNodeWithContentDescription("クイックピック Neon Tide").performTouchInput { down(center); advanceEventTime(700); up() }; s.settle(); assertTrue("long press opens the menu", has("ラジオを開始")) ; s.back(); assertEquals("home", s.nav.place.kind); assertFalse(has("ラジオを開始")) }

    @Test fun swipeRow() { val s = songs(); val a = y("曲 月明かりのメモ"); val b = y("曲 紙の月"); val n = s.m.queue.size; val t = s.m.track!!.id
        drag(at(120f, a), at(260f, a)); s.settle(); assertEquals("next", n + 1, s.m.queue.size); assertEquals("demo-moonlit", s.m.queue[s.m.queue.indexOf(s.m.track) + 1].id)
        drag(at(300f, b), at(160f, b)); s.settle(); assertEquals("queue", n + 2, s.m.queue.size); assertEquals("demo-paper", s.m.queue.last().id)
        drag(at(120f, a), at(180f, a)); s.settle(); assertEquals("too short", n + 2, s.m.queue.size); assertEquals("never plays", t, s.m.track!!.id)
        drag(at(200f, b), at(205f, b - 200)); s.settle(); assertEquals("scrolling adds nothing", n + 2, s.m.queue.size) }

    @Test fun picksInTwoColumns() { val s = stage(); val n = s.m.queue.size; assertEquals("side by side", y("クイックピック 月明かりのメモ"), rule.onNode(hasContentDescription("クイックピック Harbor", substring = true)).fetchSemanticsNode().boundsInRoot.center.y / 2.625f, .5f)
        val h = y("クイックピック 紙の月"); drag(at(40f, h), at(180f, h)); s.settle(); assertEquals("swiped to be next", n + 1, s.m.queue.size); assertEquals("demo-paper", s.m.queue[s.m.queue.indexOf(s.m.track) + 1].id) }

    /** The tab of the open screen goes to its top, and adds nothing to go back through. */
    @Test fun sameTabGoesUp() { val s = stage(); tap("Library"); s.settle(1500); rule.onNodeWithText("すべて").performTouchInput { click() }; s.settle()
        val l = s.nav.list("library:"); rule.runOnIdle { l.dispatchRawDelta(900f) }; s.settle(); assertTrue(l.canScrollBackward)
        tap("Library"); s.settle(2500); assertFalse(l.canScrollBackward); assertEquals("all", s.nav.chip); tap("Library"); s.settle(1500); s.back(); assertEquals("home", s.nav.place.kind); assertFalse(s.nav.canBack)
        tap("Home"); s.settle(1500); assertFalse(s.nav.canBack) }

    @Test fun libraryOpensWithPlaylists() { val s = stage(); tap("Library"); s.settle(1500); assertEquals("playlist", s.nav.chip); assertTrue(has("カード 夜に聴く")); assertFalse(has("カード Night Drive"))
        rule.onNodeWithText("すべて").performTouchInput { click() }; s.settle(); assertEquals("all", s.nav.chip); tap("History"); s.settle(1500); s.back(); assertEquals("as it was left", "all", s.nav.chip)
        tap("Home"); s.settle(1500); tap("Library"); s.settle(1500); assertEquals("playlist", s.nav.chip) }

    /** A thumb's arc scrolls; Android taking the finger for its back gesture presses nothing. */
    @Test fun slantedAndTaken() { val s = songs(); val n = s.m.queue.size; val b = y("曲 紙の月")
        rule.onRoot().performTouchInput { down(at(300f, b)); for (i in 1..20) { advanceEventTime(16); moveTo(at(300f - 7f * i, b - 4f * i)) }; up() }; s.settle(); assertEquals("slanted", n, s.m.queue.size)
        rule.runOnIdle { s.nav.list("album:x").requestScrollToItem(0) }; s.settle()
        rule.onAllNodes(hasContentDescription("メニュー 紙の月"))[0].performTouchInput { down(center); advanceEventTime(40); moveBy(Offset(-10f, 0f)); advanceEventTime(16); cancel() }; s.settle(); assertFalse("dots", has("ラジオを開始"))
        rule.onNodeWithContentDescription("曲 紙の月").performTouchInput { down(center); for (i in 1..20) { advanceEventTime(16); moveBy(Offset(-20f, 0f)) }; cancel() }; s.settle(); assertEquals("taken", n, s.m.queue.size) }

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

    @Test fun comesBackWithTheConnection() { val s = stage(); s.catalog.failing = true; tap("History"); s.settle(1500); assertNotNull(s.nav.error)
        s.catalog.failing = false; rule.runOnIdle { s.nav.online() }; s.settle(1500); assertNull(s.nav.error); assertNotNull(s.nav.page)
        val n = s.catalog.asked.size; rule.runOnIdle { s.nav.online() }; s.settle(500); assertEquals("nothing is missing", n, s.catalog.asked.size) }
    @Test fun failure() { val s = stage(); s.catalog.failing = true; tap("History"); s.settle(1500); rule.onNodeWithText("読み込みに失敗しました").fetchSemanticsNode()
        s.catalog.failing = false; rule.onNodeWithText("再試行").performTouchInput { click() }; s.settle(1500); assertNotNull(s.nav.page) }
}
