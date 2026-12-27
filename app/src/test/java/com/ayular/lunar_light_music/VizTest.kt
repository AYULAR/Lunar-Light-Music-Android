package com.ayular.lunar_light_music

import androidx.compose.ui.test.junit4.createComposeRule
import androidx.media3.common.C
import androidx.media3.common.Format
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.nio.ByteBuffer
import java.nio.ByteOrder

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w412dp-h915dp-420dpi")
class VizTest {
    @get:Rule val rule = createComposeRule()
    private val json = JSONObject(javaClass.getResource("/levels.json")!!.readText())
    private fun list(k: String) = json.getJSONArray(k).let { a -> FloatArray(a.length()) { a.getDouble(it).toFloat() } }

    @Test fun bandsMatch() {
        val got = BandAnalyzer().bands(list("pcm")); val want = list("bands")
        for (i in want.indices) assertEquals("band $i", want[i], got[i], 1e-3f)
    }

    /** What goes through the sink comes out again at its own time. */
    @Test fun tapFindsTheSoundOfNow() {
        val tap = PcmTap(); tap.configure(Format.Builder().setSampleRate(48000).setChannelCount(2).setPcmEncoding(C.ENCODING_PCM_16BIT).build())
        val base = 1_000_000_000_000L; var n = 0
        repeat(20) { val b = ByteBuffer.allocate(4800 * 4).order(ByteOrder.LITTLE_ENDIAN); repeat(4800) { val v = (n++ / 4).toShort(); b.putShort(v); b.putShort(v) }; b.flip(); val at = base + it * 100_000L; tap.write(b, at); tap.write(b, at) }
        tap.position(base + 1_000_000); val out = FloatArray(512); tap.window(out, 0f)
        assertEquals(48000 / 4f, out.last() * 32768, 1f); assertEquals((48000 - 512) / 4f, out.first() * 32768, 1f)
    }

    private fun shoot(wave: Boolean, light: Boolean, name: String) {
        val s = Stage(rule, light = light); val pcm = list("pcm")
        s.m.tap.configure(Format.Builder().setSampleRate(48000).setChannelCount(1).setPcmEncoding(C.ENCODING_PCM_FLOAT).build())
        s.m.tap.write(ByteBuffer.allocate(2048).order(ByteOrder.LITTLE_ENDIAN).apply { for (v in pcm) putFloat(v); flip() }, 1_000_000); s.m.tap.position(2_000_000)
        rule.mainClock.autoAdvance = false
        rule.runOnUiThread { s.m.viz.settings = VizSettings(wave = wave); s.m.toggle() }
        val t0 = System.nanoTime()
        while (System.nanoTime() - t0 < 2_600_000_000) { rule.mainClock.advanceTimeByFrame(); Thread.sleep(10) }
        rule.runOnUiThread { s.sound.pos = 31.0; s.m.showProgress(true) }; rule.mainClock.advanceTimeByFrame(); s.shot(name)
    }
    @Test fun bars() = shoot(false, false, "viz-bars-dark")
    @Test fun barsLight() = shoot(false, true, "viz-bars-light")
    @Test fun wave() = shoot(true, false, "viz-wave-dark")
}
