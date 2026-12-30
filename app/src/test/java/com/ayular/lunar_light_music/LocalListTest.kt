package com.ayular.lunar_light_music

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Playlists that are only on this phone, as the Rust side would hand them out. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w412dp-h915dp-420dpi")
class LocalListTest {
    @get:Rule val rule = createAndroidComposeRule<androidx.activity.ComponentActivity>()
    private fun tap(l: String) = rule.onAllNodesWithContentDescription(l)[0].performTouchInput { click() }
    private fun has(l: String) = rule.onAllNodes(hasContentDescription(l)).fetchSemanticsNodes().isNotEmpty()
    private fun says(t: String) = rule.onAllNodes(hasText(t, substring = true)).fetchSemanticsNodes().isNotEmpty()
    private fun Stage.look(n: String) { Thread.sleep(300); settle(1100); shot(n) }
    private val asked = mutableListOf<Pair<String, JSONObject>>()
    private fun last(cmd: String) = asked.last { it.first == cmd }.second

    private fun stage(signedIn: Boolean, light: Boolean = false): Stage {
        val s = Stage(rule, light = light, expanded = false); s.settle(1500)
        val cards = listOf("LOCAL_1" to "夜にひとりで聴く", "LOCAL_2" to "作業用", "PL1" to "通学の朝", "PL2" to "雨の日").filter { signedIn || isHere(it.first) }
        fun sub(id: String, n: Int) = if (isHere(id)) "$HERE • ${n}曲" else "プレイリスト • ${n}曲"
        val net = Net { cmd, a -> asked += cmd to a; val o = JSONObject().put("ok", true)
            when (cmd) {
                "auth_status" -> o.put("authenticated", signedIn)
                "playlists_mine", "playlists_for" -> o.put("items", JSONArray(cards.mapIndexed { i, c -> JSONObject().put("kind", "playlist").put("id", c.first).put("title", c.second).put("subtitle", sub(c.first, 5 + i)).put("has", c.first == "LOCAL_2") }))
                "liked_ids" -> o.put("ids", JSONArray())
                else -> o
            } }
        val arts = s.m.tracks.map { it.art }
        s.catalog.change = { p -> if (p.kind != "library") p else Page("library", "ライブラリ", sections = listOf(Section("", cards.mapIndexed { i, c -> Item("playlist", c.first, c.second, sub(c.first, 5 + i), art = arts[(i + 1) % arts.size]) }))) }
        rule.runOnIdle { val a = Account(s.m.background, net); s.m.account = a; a.start() }; s.settle(1500); return s }

    private fun make(signedIn: Boolean, light: Boolean) { val s = stage(signedIn, light); val c = (if (signedIn) "in" else "out") + if (light) "-light" else "-dark"
        tap("Library"); s.settle(1500); s.look("here-library-$c")
        rule.onNodeWithText("＋ 新規プレイリスト").performScrollTo().performTouchInput { click() }; s.settle(1500)
        assertEquals("YouTube Music at first, if there is an account", signedIn, says("公開設定"))
        tap(HERE); s.settle(); assertFalse(says("公開設定")); rule.onNodeWithContentDescription("プレイリスト名").performTextInput("朝の支度"); s.look("here-new-$c")
        tap("作成"); s.settle(1500); last("playlist_create").let { assertTrue(it.getBoolean("local")); assertEquals("朝の支度", it.getString("title")) }
        assertEquals("the next one starts the same way", signedIn, s.settings.on("newPlaylistHere")) }
    @Test fun makeDark() = make(true, false)
    @Test fun makeLight() = make(true, true)
    @Test fun makeWithoutLogin() = make(false, false)

    /** The first one takes the place of the card that asks for a login. */
    @Test fun firstWithoutLogin() { val s = stage(false); val full = s.catalog.change; s.catalog.change = { p -> if (p.kind == "library") throw LoginNeeded("x") else p }
        tap("Library"); s.settle(1500); assertTrue(says("ログインしていません")); s.catalog.change = full
        rule.runOnIdle { s.nav.renew("library") }; s.settle(1500); assertFalse(says("ログインしていません")); assertTrue(has("カード 作業用")) }

    @Test fun songsGoInAsAWhole() { val s = stage(true); val info = JSONObject().put("id", "abcdefghijk").put("title", "紙の月").put("kind", "song").put("artistName", "Lunar Demo")
        val t = trackOf(info); val picks = kotlinx.coroutines.runBlocking { s.m.picksFor(listOf(t)) }
        rule.runOnIdle { s.m.refile(listOf(t), picks.filter { it.id == "LOCAL_1" }, picks.filter { it.id == "LOCAL_2" }) }; s.settle(1500)
        last("playlist_add").let { assertEquals("LOCAL_1", it.getString("id")); assertEquals("Lunar Demo", it.getJSONArray("songs").getJSONObject(0).getString("artistName")) }
        assertEquals("LOCAL_2", last("playlist_remove").getString("id")) }

    @Test fun picker() { val s = stage(true); tap("Library"); s.settle(1500); rule.runOnIdle { s.nav.open(Item("album", "x", "x", "")) }; s.settle(1500)
        tap("メニュー 紙の月"); s.settle(); rule.onAllNodesWithContentDescription("プレイリストに追加").onLast().performTouchInput { click() }; s.settle(1500)
        assertTrue(says("$HERE • 追加済み")); s.look("here-pick-dark") }

    /** Nobody else could open it, and it is in the library already. */
    @Test fun menuOfTheCard() { val s = stage(true); tap("Library"); s.settle(1500); tap("メニュー 作業用"); s.settle(); assertTrue(has("プレイリストを開く")); assertFalse(has("共有")); assertFalse(has("ライブラリに追加") || has("ライブラリから削除")); s.look("here-menu-dark") }
}
