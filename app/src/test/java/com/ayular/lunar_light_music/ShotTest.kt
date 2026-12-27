package com.ayular.lunar_light_music

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.click
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.activity.enableEdgeToEdge
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

abstract class Shots {
    @get:Rule val rule = createAndroidComposeRule<androidx.activity.ComponentActivity>()
    /** These run on a phone too, for pictures made with its own fonts and graphics. */
    @org.junit.Before fun edges() { if (onPhone) rule.runOnUiThread { rule.activity.enableEdgeToEdge(androidx.activity.SystemBarStyle.dark(0), androidx.activity.SystemBarStyle.dark(0)); rule.activity.window.isNavigationBarContrastEnforced = false } }

    protected fun boxes(tag: String) = rule.onAllNodes(SemanticsMatcher("all") { true }).fetchSemanticsNodes().forEach { n ->
        val d = 2.625f; val b = n.boundsInRoot
        val name = n.config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString() ?: n.config.getOrNull(SemanticsProperties.Text)?.joinToString()
        if (name != null) println("BOX $tag %-14s %.2f %.2f %.2f %.2f".format(name.take(14), b.left / d, b.top / d, b.width / d, b.height / d))
    }

    protected fun tap(label: String) = rule.onNodeWithContentDescription(label).performTouchInput { click() }
}

@RunWith(AndroidJUnit4::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w412dp-h915dp-420dpi")
class PlayerShotTest : Shots() {
    @Test fun squareDark() { val s = Stage(rule); s.shot("square-dark"); boxes("square") }
    @Test fun squareLight() { Stage(rule, light = true).shot("square-light") }
    @Test fun wideDark() { val s = Stage(rule, track = 1); s.shot("wide-dark"); boxes("wide") }
    @Test fun mini() { val s = Stage(rule, expanded = false); s.shot("mini-dark") }
    @Test fun miniLight() { val s = Stage(rule, light = true, expanded = false); s.shot("mini-light") }
}

@RunWith(AndroidJUnit4::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w412dp-h915dp-420dpi")
class OverlayShotTest : Shots() {
    @Test fun queue() { val s = Stage(rule, track = 1); tap("キュー"); s.settle(); s.shot("queue-dark"); boxes("queue"); tap("歌詞 タブ"); s.settle(1500); s.shot("lyrics-dark"); boxes("lyrics") }
    @Test fun queueLight() { val s = Stage(rule, light = true, track = 1); tap("キュー"); s.settle(); s.shot("queue-light"); tap("歌詞 タブ"); s.settle(1500); s.shot("lyrics-light") }
    @Test fun menuDark() { val s = Stage(rule); tap("その他の操作"); s.settle(); s.shot("menu-off-dark"); boxes("menu"); tap("A-Bリピート"); tap("再生速度"); rule.runOnIdle { s.m.sleepIn(15) }; s.settle(); s.shot("menu-on-dark"); boxes("menuon") }
    @Test fun menuLight() { val s = Stage(rule, light = true); tap("その他の操作"); s.settle(); tap("A-Bリピート"); tap("再生速度"); rule.runOnIdle { s.m.sleepIn(15) }; s.settle(); s.shot("menu-on-light") }
    @Test fun sleep() { val s = Stage(rule); tap("その他の操作"); s.settle(); tap("スリープタイマー"); s.settle(); s.shot("modal-sleep-dark"); boxes("sleep") }
    @Test fun pitch() { val s = Stage(rule); tap("その他の操作"); s.settle(); tap("音程（キー変更）"); s.settle(); s.shot("modal-pitch-dark"); boxes("pitch") }
    @Test fun toast() { val s = Stage(rule); rule.runOnIdle { val t = s.m.queue[1]; s.m.select(t, true) }; s.settle(700); s.shot("toast-toast-dark"); boxes("toast") }

    private fun extras(light: Boolean) { val c = if (light) "light" else "dark"; val s = Stage(rule, light = light, track = 1)
        rule.runOnIdle { val t = s.m.tracks; s.m.playlists.addAll(listOf(Playlist("1", "夜に聴く", "", "PRIVATE", listOf(t[3])), Playlist("2", "おきにいり", "", "PRIVATE", listOf(t[4])), Playlist("3", "New playlist", "", "PRIVATE", emptyList()))) }
        tap("プレイリストに追加"); s.settle(1500); s.shot("picker-$c"); boxes("picker")
        tap("新しいプレイリストを作成"); s.settle(); rule.onNodeWithContentDescription("プレイリスト名").fetchSemanticsNode(); rule.runOnIdle { s.blur() }; s.settle(100); s.shot("create-$c"); boxes("create"); tap("公開設定"); s.settle(); s.shot("select-$c"); boxes("select") }
    @Test fun pickerDark() = extras(false)
    @Test fun pickerLight() = extras(true)
    private fun sheets(light: Boolean) { val c = if (light) "light" else "dark"; val s = Stage(rule, light = light, track = 1)
        tap("キュー"); s.settle(); rule.onAllNodes(androidx.compose.ui.test.hasContentDescription("曲のメニュー"))[1].performTouchInput { click() }; s.settle(); s.shot("song-$c"); boxes("song")
        tap("共有"); s.settle(); (s.m.lyrics as FakeLyrics).plain = true; tap("歌詞 タブ"); s.settle(1500); s.shot("plain-$c"); boxes("plain")
        tap("歌詞を検索"); s.settle(1500); s.shot("find-$c"); boxes("find") }
    @Test fun sheetsDark() = sheets(false)
    @Test fun sheetsLight() = sheets(true)
}

/** The browsing screens, in the order of tools/reference/pages.mjs. */
@RunWith(AndroidJUnit4::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w412dp-h915dp-420dpi")
class PageShotTest : Shots() {
    private fun Stage.scroll(key: String, y: Float) { rule.runOnIdle { nav.list(key).dispatchRawDelta(y * 2.625f) }; settle(600) }
    private fun Stage.open(kind: String, title: String) { rule.runOnIdle { nav.open(Item(kind, "x", title, "")) }; settle(1500) }
    private fun Stage.look(name: String, c: String) { Thread.sleep(250); settle(1100); shot("$name-$c"); if (c == "dark") boxes(name) }
    private fun tour(light: Boolean) { val c = if (light) "light" else "dark"; val s = Stage(rule, light = light, expanded = false); s.settle(1500)
        s.look("home", c); s.scroll("home:", 700f); s.look("home2", c)
        tap("Library"); s.settle(1500); s.look("library", c); s.scroll("library:", 600f); s.look("library2", c)
        s.catalog.hold = "history"; rule.mainClock.autoAdvance = false; tap("History"); s.look("loading", c); s.catalog.hold = ""; s.catalog.gate.complete(Unit); s.settle(); rule.mainClock.autoAdvance = true
        s.open("playlist", "夜に聴く"); s.look("playlist", c); s.scroll("playlist:x", 260f); s.look("playlist2", c)
        s.open("album", "x"); s.look("album", c); s.open("artist", "x"); s.look("artist", c) }
    @Test fun dark() = tour(false)
    @Test fun light() = tour(true)
    private fun look(light: Boolean) { val c = if (light) "light" else "dark"; val s = Stage(rule, light = light, expanded = false); s.open("artist", "x")
        rule.onNodeWithContentDescription("検索欄").performTouchInput { click() }; s.settle(1500); s.look("recent", c)
        rule.runOnIdle { s.nav.typed = "月"; s.nav.suggest("月", true) }; s.settle(1500); s.look("suggest", c)
        rule.runOnIdle { s.blur(); s.nav.search("月") }; s.settle(1500); s.look("search", c); s.scroll("search", 700f); s.look("search2", c) }
    @Test fun searchDark() = look(false)
    @Test fun searchLight() = look(true)
}

@RunWith(AndroidJUnit4::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w412dp-h915dp-420dpi")
class MoreShotTest : Shots() {
    private fun go(light: Boolean) { val c = if (light) "light" else "dark"; val s = Stage(rule, light = light, expanded = false); s.settle(1500)
        fun look(n: String) { Thread.sleep(200); s.settle(1100); s.shot("$n-$c"); if (!light) boxes(n) }
        fun by(k: String, y: Float) { rule.runOnIdle { s.nav.list(k).dispatchRawDelta(y * 2.625f) }; s.settle(400) }
        tap("Stats"); s.settle(1500); look("stats"); by("stats:", 560f); look("stats2"); by("stats:", 5000f); look("stats3")
        tap("統計をリセット"); s.settle(); look("statsreset"); tap("削除する"); s.settle(); tap("完全に削除する"); s.settle(6000); by("stats:", -5000f); look("statsempty")
        tap("Settings"); s.settle(1500); look("settings")
        for (i in 0..7) {
            rule.runOnIdle { s.nav.list("settings:").requestScrollToItem(maxOf(0, i - 1)) }; s.settle(400); if (i > 0) tap(SETTING_GROUPS[i - 1]); s.settle(400); tap(SETTING_GROUPS[i]); s.settle(400)
            rule.runOnIdle { s.nav.list("settings:").requestScrollToItem(i) }; s.settle(400); if (i > 5) { val at = rule.runOnIdle { s.nav.list("settings:").layoutInfo.visibleItemsInfo.first { it.index == i }.offset } / 2.625f; by("settings:", at - if (i == 6) 195.4f else 198.3f) }
            look("set$i"); if (i == 2) { by("settings:", 640f); look("set2b") } }
        rule.runOnIdle { s.m.createPlaylist("夜に聴く", "眠る前に小さな音で流すための曲を集めました。", "PRIVATE", s.m.tracks[0]); s.m.dismissToast(); val p = s.m.playlists.last(); s.nav.open(Item("playlist", p.id, p.title, "")) }; s.settle(1500)
        tap("管理"); s.settle(); look("manage"); tap("このプレイリストを削除"); s.settle(); look("manage2") }
    @Test fun dark() = go(false)
    @Test fun light() = go(true)
}
