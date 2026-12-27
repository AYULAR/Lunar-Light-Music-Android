package com.ayular.lunar_light_music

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
import androidx.compose.ui.test.captureToImage
import androidx.compose.runtime.Recomposer
import androidx.compose.runtime.snapshots.Snapshot
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w412dp-h915dp-420dpi")
class LightnessTest {
    @get:Rule val rule = createAndroidComposeRule<androidx.activity.ComponentActivity>()
    private val dp = 2.625f
    private fun touch(f: TouchInjectionScope.() -> Unit) = rule.onRoot().performTouchInput(f)
    private fun at(x: Float, y: Float) = Offset(x * dp, y * dp)
    private fun tap(x: Float, y: Float) = touch { down(at(x, y)); advanceEventTime(60); up() }

    private class Work(val glass: Int, val recompositions: Long) { override fun toString() = "glass $glass, recompositions $recompositions" }

    /** Lets two real seconds pass, with the position moving on if it plays, painting as a phone's GPU would, and counts what was redone. */
    private fun Stage.watch(name: String): Work {
        rule.mainClock.autoAdvance = false
        fun pass(sec: Double) {
            val start = System.nanoTime(); var last = start
            while (System.nanoTime() - start < sec * 1e9) {
                Thread.sleep(16); val ms = (System.nanoTime() - last) / 1_000_000
                if (sound.on) sound.pos += ms / 1000.0
                last += ms * 1_000_000
                rule.mainClock.advanceTimeBy(ms, ignoreFrameDuration = true)
                rule.onRoot().captureToImage()
            }
        }
        pass(.4)
        val glass = glassPaints; val changes = Recomposer.runningRecomposers.value.sumOf { it.changeCount }
        pass(2.0)
        val w = Work(glassPaints - glass, Recomposer.runningRecomposers.value.sumOf { it.changeCount } - changes)
        rule.mainClock.autoAdvance = true
        println("WORK $name: $w")
        return w
    }
    private fun Stage.play() { rule.runOnIdle { m.toggle() }; settle(5500) }

    @Test fun closed() { val s = Stage(rule, expanded = false)
        s.watch("closed paused").let { assertEquals(0L, it.recompositions); assertEquals(0, it.glass) }
        s.play(); s.watch("closed playing").let { assertEquals("the moving line must not blur the glass again", 0, it.glass); assertTrue("only the time text", it.recompositions <= 3) } }
    @Test fun open() { val s = Stage(rule)
        s.watch("open paused").let { assertEquals(0L, it.recompositions) }
        s.play(); s.watch("open playing").let { assertTrue("only the time text", it.recompositions <= 3); assertEquals(0, it.glass) } }
    @Test fun sheets() { val s = Stage(rule, track = 1); s.play()
        tap(205f, 813f); s.settle(1500); s.watch("queue playing").let { assertTrue(it.recompositions <= 1); assertEquals(0, it.glass) }
        tap(110f, 205f); s.settle(1500); s.sound.pos = 31.0; s.settle(1500); s.watch("lyrics playing").let { assertTrue(it.recompositions <= 2) } }
    @Test fun browsing() { val s = Stage(rule, expanded = false); s.play()
        rule.runOnIdle { s.nav.open(Item("playlist", "x", "夜に聴く", "")) }; s.settle(1500)
        s.watch("playlist playing").let { assertEquals("the bars must not blur the glass again", 0, it.glass); assertTrue("only the time text", it.recompositions <= 3) } }
}
