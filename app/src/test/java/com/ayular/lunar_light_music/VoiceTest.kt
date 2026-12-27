package com.ayular.lunar_light_music

import androidx.media3.common.C
import androidx.media3.common.audio.AudioProcessor
import androidx.media3.common.audio.SonicAudioProcessor
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.ln
import kotlin.math.log10
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.sqrt

/** The whole way the sound goes: the voice keeper, then the player's own key change, on a made-up vowel. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class VoiceTest {
    private val rate = 48000
    /** An open "a": three resonances of a real throat's width, falling off towards the top. */
    private val formants = listOf(700.0 to 90.0, 1220.0 to 110.0, 2600.0 to 160.0)
    private fun outline(f: Double) = formants.fold(1.0) { v, (c, w) -> v * c * c / sqrt((c * c - f * f).pow(2) + (w * f).pow(2)) } / (1 + f / 500)

    private fun vowel(note: Double, sec: Double): ShortArray {
        val n = (rate * sec).toInt(); val x = DoubleArray(n)
        for (h in 1..(8000 / note).toInt()) { val a = outline(h * note); for (i in 0 until n) x[i] += a * sin(2 * PI * h * note * i / rate + h * h * .7) }
        val top = x.maxOf { abs(it) }; return ShortArray(n) { (x[it] / top * 16000).toInt().toShort() }
    }

    private fun run(p: AudioProcessor, x: ShortArray, chunk: Int = 1764): ShortArray {
        p.configure(AudioProcessor.AudioFormat(rate, 2, C.ENCODING_PCM_16BIT)); p.flush(AudioProcessor.StreamMetadata.DEFAULT)
        val out = ArrayList<Short>()
        fun drain() { while (true) { val o = p.output; if (!o.hasRemaining()) break; while (o.hasRemaining()) { out += o.short; o.short } } }
        var i = 0
        while (i < x.size) { val n = minOf(chunk, x.size - i); val b = ByteBuffer.allocateDirect(n * 4).order(ByteOrder.nativeOrder()); repeat(n) { b.putShort(x[i + it]); b.putShort(x[i + it]) }; b.flip()
            while (b.hasRemaining()) { p.queueInput(b); drain() }; i += n }
        p.queueEndOfStream(); drain(); return out.toShortArray()
    }

    /** Loudness of the notes of the voice, and where its three resonances lie. */
    private fun amp(x: ShortArray, f: Double): Double { val a = x.size / 3; val n = rate / 2; var c = 0.0; var s = 0.0
        for (i in 0 until n) { val w = .5 - .5 * kotlin.math.cos(2 * PI * i / n); val v = x[a + i] * w; c += v * kotlin.math.cos(2 * PI * f * i / rate); s += v * sin(2 * PI * f * i / rate) }; return sqrt(c * c + s * s) / n * 4 }
    /** How far the outline is from the given one, moved by `by`, in dB. */
    private fun off(x: ShortArray, note: Double, by: Double): Double {
        val d = (1..(3200 / note).toInt()).map { h -> val f = h * note; f to 20 * log10(amp(x, f).coerceAtLeast(1e-3)) - 20 * log10(outline(f / by)) }
        val mean = d.map { it.second }.average(); return sqrt(d.map { (it.second - mean).pow(2) }.average())
    }

    @Test fun resonancesStay() {
        for (semi in intArrayOf(-5, -3, 3, 5)) for (note in doubleArrayOf(130.0, 220.0, 440.0)) {
            val p = pitchOf(semi).toDouble(); val x = vowel(note, 2.5)
            fun key() = SonicAudioProcessor().apply { setPitch(p.toFloat()) }
            val plain = run(key(), x); val kept = run(key(), run(VoiceProcessor().apply { pitch = p.toFloat() }, x))
            val a = off(plain, note * p, 1.0); val b = off(kept, note * p, 1.0)
            val on = amp(kept, note * p * (700 / (note * p)).toInt()); val old = amp(kept, note * (700 / note).toInt())
            println("VOICE semi=%+d note=%.0f outline error plain %.1f dB kept %.1f dB, rms in %.0f plain %.0f kept %.0f, note %.0f/%.0f".format(semi, note, a, b, rms(x), rms(plain), rms(kept), on, old))
            assertTrue("the voice's resonances stay ($semi, $note): $a -> $b", b < a * if (note < 300) .65 else 1.0)
            assertTrue("the loudness stays", rms(kept) / rms(plain) in .7..1.4)
        }
    }
    private fun rms(x: ShortArray) = sqrt((x.size / 3 until x.size / 3 * 2).map { x[it].toDouble().pow(2) }.average())

    @Test fun offIsUntouched() { val x = vowel(200.0, .5); assertArrayEquals(x, run(VoiceProcessor(), x)) }
    @Test fun lengthStays() { val x = vowel(200.0, 1.0); assertEquals(x.size, run(VoiceProcessor().apply { pitch = 1.2f }, x, 1001).size) }

    /** Switching while playing must not click: no step larger than the sound itself makes. */
    @Test fun switchingIsSmooth() { val x = vowel(200.0, 1.5); val v = VoiceProcessor(); v.configure(AudioProcessor.AudioFormat(rate, 2, C.ENCODING_PCM_16BIT)); v.flush(AudioProcessor.StreamMetadata.DEFAULT)
        val out = ArrayList<Int>(); var i = 0; var k = 0
        while (i + 960 <= x.size) { v.pitch = if (k in 20..50) 1.2f else 1f; k++; val b = ByteBuffer.allocateDirect(3840).order(ByteOrder.nativeOrder()); repeat(960) { b.putShort(x[i + it]); b.putShort(x[i + it]) }; b.flip(); v.queueInput(b); val o = v.output; while (o.hasRemaining()) { out += o.short.toInt(); o.short }; i += 960 }
        val own = (1 until x.size).maxOf { abs(x[it] - x[it - 1]) }; val got = (1 until out.size).maxOf { abs(out[it] - out[it - 1]) }
        println("VOICE largest step own $own switching $got"); assertTrue(got < own * 1.6) }

    @Test fun cost() { val x = vowel(200.0, 10.0); val v = VoiceProcessor().apply { pitch = 1.2f }; run(v, x); val t = System.nanoTime(); run(VoiceProcessor().apply { pitch = 1.2f }, x); println("VOICE cost %.2f%% of one PC core".format((System.nanoTime() - t) / 1e9 / 10 * 100)) }
}
