package com.ayular.lunar_light_music

import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** What was not played, below the queue; the settings for it; and the lists that leave songs out. */
@RunWith(AndroidJUnit4::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w411dp-h960dp-420dpi")
class PassShotTest : Shots() {
    private fun go(light: Boolean) { val c = if (light) "light" else "dark"
        val s = Stage(rule, light = light); fun look(n: String) { Thread.sleep(300); s.settle(1200); s.shot("pass-$n-$c") }
        rule.runOnIdle {
            val t = s.m.tracks.toList(); s.m.queue.clear(); s.m.queue.addAll(listOf(s.m.track!!) + t.filter { it !== s.m.track }.take(5)); s.m.queue.forEach { it.alone = true }
            val by = s.m.queue.drop(1).groupBy { firstArtist(it.artist) }.minBy { it.value.size }; assertTrue(by.value.size < 5); s.m.set.put("passedArtists" to listOf(by.key))
        }
        val n = s.m.pass.out.size; assertTrue(n > 0)
        tap("キュー"); s.settle(900); look("closed"); tap("流さなかった曲を見る"); look("open")
        val t = s.m.pass.out[0].track; tap("${t.title} をキューに戻す"); s.settle(900); assertEquals(n - 1, s.m.pass.out.size); assertTrue(t in s.m.queue); look("back")
        rule.onAllNodes(hasContentDescription("曲のメニュー"))[0].performTouchInput { down(center); up() }; look("menu")
    }
    @Test fun dark() = go(false)
    @Test fun light() = go(true)
    @Test fun settingsAndSearch() {
        val s = Stage(rule, expanded = false); s.m.set.put("passedArtists" to listOf("Lunar Demo", "夜更かし楽団"), "keptSongs" to listOf("a", "b"))
        rule.runOnIdle { s.nav.open(Place("settings")) }; s.settle(1500); tap(SETTING_GROUPS[1]); s.settle(600); rule.runOnIdle { s.nav.list("settings:").requestScrollToItem(1) }; s.settle(900); s.shot("pass-settings")
        tap("Lunar Demo　×"); s.settle(600); assertEquals(listOf("夜更かし楽団"), s.m.set.list<String>("passedArtists")); tap("取り消す"); s.settle(600); assertTrue(s.m.set.list<String>("keptSongs").isEmpty())
        rule.runOnIdle { s.nav.search("月") }; s.settle(1500); val all = s.nav.found!!.total; assertTrue(rule.onAllNodes(hasText("${all}件")).fetchSemanticsNodes().isNotEmpty())
        tapChoice(s); s.settle(900); s.shot("pass-search"); val left = all - s.m.pass.shown(s.nav.found!!.songs + s.nav.found!!.videos).size
        assertTrue(rule.onAllNodes(hasContentDescription("隠した曲を見る")).fetchSemanticsNodes().isNotEmpty()); assertTrue(left > 0)
        tap("隠した曲を見る"); s.settle(900); assertTrue(rule.onAllNodes(hasContentDescription("隠した曲を見る")).fetchSemanticsNodes().isEmpty()); s.shot("pass-search-all")
    }
    private fun tapChoice(s: Stage) = rule.runOnIdle { s.m.set.put("aiSongs" to "hide") }
}
