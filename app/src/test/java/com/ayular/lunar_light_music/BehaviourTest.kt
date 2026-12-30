package com.ayular.lunar_light_music

import androidx.compose.ui.test.click
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.TouchInjectionScope
import androidx.compose.ui.test.onRoot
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
class BehaviourTest {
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

    @Test fun miniTapOpensAndBackCloses() { val s = Stage(rule, expanded = false)
        assertFalse(s.m.expanded); tap(150f, 793f); s.settle(400); assertTrue(s.m.expanded)
        rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }; s.settle(400); assertFalse(s.m.expanded) }

    @Test fun miniSwipeUp() { val s = Stage(rule, expanded = false)
        drag(at(150f, 793f), at(150f, 700f), 8, 30, hold = 200); s.settle(500); assertFalse("a short slow pull falls back", s.m.expanded)
        drag(at(150f, 793f), at(150f, 700f), 4); s.settle(500); assertTrue("a flick opens", s.m.expanded) }

    @Test fun miniSkip() { val s = Stage(rule, expanded = false)
        drag(at(200f, 793f), at(140f, 793f)); s.settle(400); assertEquals("demo-harbor", s.title())
        s.sound.pos = 1.0; drag(at(100f, 793f), at(170f, 793f)); s.settle(400); assertEquals("demo-moonlit", s.title())
        drag(at(200f, 793f), at(160f, 793f)); s.settle(400); assertEquals("too short", "demo-moonlit", s.title()); assertFalse(s.m.expanded) }

    @Test fun dismissDrag() { val s = Stage(rule)
        drag(at(200f, 480f), at(200f, 560f), 10, 40, hold = 100); s.settle(400); assertTrue("80 slow stays", s.m.expanded)
        drag(at(200f, 480f), at(200f, 720f), 10, 40); s.settle(400); assertFalse("past 22% closes", s.m.expanded) }
    @Test fun dismissFlick() { val s = Stage(rule); drag(at(200f, 480f), at(200f, 540f), 4, 16); s.settle(400); assertFalse(s.m.expanded) }
    @Test fun dismissNotFromButtons() { val s = Stage(rule); drag(at(206f, 735f), at(206f, 900f)); s.settle(400); assertTrue(s.m.expanded); assertTrue(s.sound.log.isEmpty()) }

    @Test fun artSwipeAndDoubleTap() { val s = Stage(rule)
        drag(at(250f, 250f), at(180f, 250f)); s.settle(400); assertEquals("demo-harbor", s.title())
        s.sound.log.clear(); s.sound.pos = 31.0
        tap(330f, 250f); assertTrue(s.sound.log.isEmpty()); s.settle(600)
        rule.mainClock.autoAdvance = false
        touch { for (i in 0..2) { down(at(330f, 250f)); advanceEventTime(60); up(); advanceEventTime(100) } }
        assertEquals(listOf("seek 36.0", "seek 41.0"), s.sound.log); rule.mainClock.advanceTimeBy(150); s.shot("flash"); rule.mainClock.autoAdvance = true; s.settle(800)
        touch { for (i in 0..1) { down(at(200f, 250f)); advanceEventTime(60); up(); advanceEventTime(100) } }; assertEquals("the middle does nothing", 2, s.sound.log.size) }

    @Test fun seekSlider() { val s = Stage(rule); rule.runOnIdle { s.m.toggle() }; s.sound.log.clear()
        touch { down(at(200f, 650f)); moveTo(at(203f, 650f)) }; assertEquals("31 s until it moves", "0:31", s.m.curText); assertEquals(listOf("playing false"), s.sound.log)
        touch { moveTo(at(59f + 7.5f + (294 - 15) * .5f, 650f)); up() }
        assertEquals(listOf("playing false", "seek 47.5", "playing true"), s.sound.log); assertEquals("0:47", s.m.curText)
        s.sound.log.clear(); tap(59f + 7.5f + (294 - 15) * .8f, 650f); assertEquals(75.8, s.sound.log[1].drop(5).toDouble(), .3) }

    @Test fun menuSwallowsOutsideTap() { val s = Stage(rule)
        tap(346f, 837f); s.settle(300); rule.onNode(hasContentDescription("再生速度")).assertExists()
        tap(206f, 480f); s.settle(300); rule.onNode(hasContentDescription("再生速度")).assertDoesNotExist()
        tap(346f, 837f); s.settle(300); tap(48f, 733f); s.settle(300); assertFalse("shuffle untouched", s.m.shuffle); rule.onNode(hasContentDescription("再生速度")).assertDoesNotExist()
        tap(48f, 733f); s.settle(300); assertTrue(s.m.shuffle)
        tap(346f, 837f); s.settle(300); rule.onNode(hasContentDescription("スリープタイマー")).performTouchInput { click() }; s.settle(500); assertEquals(2, rule.onAllNodes(hasContentDescription("閉じる")).fetchSemanticsNodes().size)
        // Unlike the current app, where the menu stays open under the window and swallows its first tap.
        rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }; s.settle(400); assertTrue("back closes the window", s.m.expanded); rule.onNode(hasContentDescription("再生速度")).assertDoesNotExist()
        tap(346f, 837f); s.settle(300); rule.onNode(hasContentDescription("スリープタイマー")).performTouchInput { click() }; s.settle(500); rule.onNode(hasContentDescription("15分")).performTouchInput { click() }; s.settle(400); assertNotNull("the first tap counts", s.m.sleepLabel)
        rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }; s.settle(400); assertFalse(s.m.expanded) }

    @Test fun controls() { val s = Stage(rule)
        tap(364f, 733f); assertEquals(Repeat.All, s.m.repeat); tap(364f, 733f); assertEquals(Repeat.One, s.m.repeat); s.settle(400); s.shot("repeat-one"); tap(364f, 733f); assertEquals(Repeat.Off, s.m.repeat)
        tap(66f, 832f); assertTrue(s.title() in s.m.liked)
        tap(119f, 733f); assertEquals("prev past 3 s restarts", listOf("seek 0.0"), s.sound.log)
        s.sound.pos = 1.0; tap(119f, 733f); assertEquals("the first song starts over, as in the current app", "demo-moonlit", s.title())
        rule.runOnIdle { s.m.cycleRepeat() }; s.sound.pos = 1.0; tap(119f, 733f); assertEquals("round to the last when all repeat", "demo-snow", s.title()); s.settle(300); assertTrue(s.m.playing)
        tap(206f, 733f); assertFalse(s.m.playing) }

    @Test fun abLoopAndSpeed() { val s = Stage(rule); val m = s.m
        rule.runOnIdle { m.tapAb() }; s.sound.pos = 32.0; rule.runOnIdle { m.tapAb() }; assertNull("under 2 s cancels", m.ab)
        rule.runOnIdle { m.tapAb() }; s.sound.pos = 40.0; rule.runOnIdle { m.tapAb() }; assertNotNull(m.ab?.b)
        s.sound.log.clear(); s.sound.pos = 40.1; s.settle(100); assertEquals("seek 32.0", s.sound.log.first())
        rule.runOnIdle { m.seekBy(-20.0) }; assertNull(m.ab); assertEquals("シークしたためA-Bリピートを解除しました", m.note)
        val seen = List(6) { rule.runOnIdle { m.cycleSpeed() }; m.speed }; assertEquals(listOf(1.25f, 1.5f, 2f, .5f, .75f, 1f), seen) }

    @Test fun endOfTrack() { val s = Stage(rule); s.settings.put("toastEnabled" to true)
        rule.runOnIdle { s.m.toggle() }; s.sound.pos = 91.0; rule.runOnIdle { s.m.showProgress(true) }; s.settle(700); assertTrue(s.m.nextUpShown); s.shot("toast-next"); val swaps = s.m.swaps
        rule.runOnIdle { s.sound.onEnded() }; s.settle(700); assertEquals("demo-harbor", s.title()); assertFalse(s.m.nextUpShown); assertEquals(swaps + 1, s.m.swaps); assertNotNull(s.m.toast)
        s.settle(5000); assertNull(s.m.toast) }

    @Test fun sleepAtEnd() { val s = Stage(rule); rule.runOnIdle { s.m.toggle(); s.m.sleepAtTrackEnd() }; rule.runOnIdle { s.sound.onEnded() }; s.settle(200); assertFalse(s.m.playing); assertEquals("demo-moonlit", s.title()) }
}
