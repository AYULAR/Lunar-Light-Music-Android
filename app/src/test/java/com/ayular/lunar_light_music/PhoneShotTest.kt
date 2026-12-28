package com.ayular.lunar_light_music

import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.click
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The screens with as much in them as they really have, on a screen as long as the Xperia 10 IV's. */
@RunWith(AndroidJUnit4::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w411dp-h960dp-420dpi")
class PhoneShotTest : Shots() {
    private fun Item.plain(t: String = title, s: String = subtitle.removeSuffix(" • 1:35").removeSuffix(" • シングル")) = Item(kind, id, t, s, duration, track, art, info)
    /** As much as a real home has: eight picks, shelves of six. */
    private fun fill(p: Page): Page {
        if (p.kind != "home") return Page(p.kind, p.title, p.subtitle, p.description, p.art, p.owned, p.picks, p.sections.map { Section(it.title, it.items.map { i -> i.plain() }) }, p.more, p.local)
        val q = p.picks.map { it.plain() }
        val picks = q + listOf(q[3].plain("夜を渡る", "夜更かし楽団 • Night Drive"), q[4].plain("白い息", "Lunar Demo"), q[2].plain("夕凪", "Lunar Demo"))
        val c = p.sections[0].items; val al = p.sections.last().items
        return Page("home", p.title, picks = picks, sections = listOf(Section("もう一度聴く", c + al), Section("静かな夜に", picks.reversed().take(7)), Section("おすすめのアルバム", al + c.filter { it.kind != "artist" }), Section("あなたへのプレイリスト", c.filter { it.kind == "playlist" } + al)))
    }
    private fun go(light: Boolean) { val c = if (light) "light" else "dark"
        val s = Stage(rule, light = light, expanded = false); s.catalog.change = ::fill; rule.runOnIdle { s.nav.retry() }; s.settle(1500)
        fun look(n: String) { Thread.sleep(300); s.settle(1200); s.shot("phone-$n-$c") }
        look("home"); rule.runOnIdle { s.nav.list("home:").dispatchRawDelta(560 * 2.625f) }; look("home2")
        tap("Library"); s.settle(1500); look("library"); tap("Settings"); s.settle(1500); look("settings")
        for (i in 1..4) { tap(SETTING_GROUPS[i]); s.settle(500); rule.runOnIdle { s.nav.list("settings:").requestScrollToItem(i) }; look("settings-$i"); tap(SETTING_GROUPS[i]); s.settle(400); rule.runOnIdle { s.nav.list("settings:").requestScrollToItem(0) }; s.settle(400) }
        for (k in listOf("playlist", "album", "artist")) { rule.runOnIdle { s.nav.open(Item(k, "x", "x", "")) }; s.settle(1500); look(k) }
        rule.onNodeWithContentDescription("検索欄").performTouchInput { click() }; s.settle(1500); look("suggest")
    }
    @Test fun dark() = go(false)
    @Test fun light() = go(true)
}
