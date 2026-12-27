package com.ayular.lunar_light_music

import androidx.media3.common.C
import androidx.media3.common.audio.AudioProcessor
import androidx.media3.common.audio.BaseAudioProcessor
import java.nio.ByteBuffer
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.ln
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.math.sqrt

/** In-place complex FFT of a power-of-two size. */
class Fft(private val n: Int) {
    private val bits = Integer.numberOfTrailingZeros(n)
    private val c = FloatArray(n / 2) { cos(2 * PI * it / n).toFloat() }
    private val s = FloatArray(n / 2) { -sin(2 * PI * it / n).toFloat() }
    fun run(re: FloatArray, im: FloatArray) {
        for (i in 0 until n) { val j = Integer.reverse(i) ushr (32 - bits); if (j > i) { var t = re[i]; re[i] = re[j]; re[j] = t; t = im[i]; im[i] = im[j]; im[j] = t } }
        var len = 2
        while (len <= n) {
            val half = len / 2; val step = n / len; var i = 0
            while (i < n) {
                for (k in 0 until half) {
                    val a = i + k; val b = a + half; val cr = c[k * step]; val ci = s[k * step]
                    val xr = re[b] * cr - im[b] * ci; val xi = re[b] * ci + im[b] * cr
                    re[b] = re[a] - xr; im[b] = im[a] - xi; re[a] += xr; im[a] += xi
                }
                i += len
            }
            len *= 2
        }
    }
}

/**
 * Keeps a voice sounding like itself when the key is changed. The key change that follows moves
 * the whole sound, its resonances (formants) included; this moves the resonances the other way
 * first. As many frames come out as go in, late by one window.
 */
class FormantKeeper(rate: Int) {
    val size = if (rate >= 32000) 2048 else 1024
    private val hop = size / 4
    private val fft = Fft(size)
    private val window = FloatArray(size) { (.5 * (1 - cos(2 * PI * it / size))).toFloat() }
    /** Slower ripples of the spectrum than this are resonances, faster ones the voice's own notes. */
    private val keep = (rate * .0025).roundToInt()
    private val inL = FloatArray(size); private val inR = FloatArray(size)
    private val outL = FloatArray(size); private val outR = FloatArray(size)
    private val re = FloatArray(size); private val im = FloatArray(size)
    private val power = FloatArray(size / 2 + 1)
    private val cr = FloatArray(size); private val ci = FloatArray(size)
    private val logs = FloatArray(size / 2 + 1); private val env = FloatArray(size / 2 + 1)
    private val gain = FloatArray(size / 2 + 1)
    private var at = 0; private var untilHop = hop

    /** Replaces the frame (l[i], r[i]) by the finished one from a window ago. */
    fun process(l: FloatArray, r: FloatArray, count: Int, pitch: Float) {
        for (i in 0 until count) {
            inL[at] = l[i]; inR[at] = r[i]
            l[i] = outL[at]; r[i] = outR[at]; outL[at] = 0f; outR[at] = 0f
            at = (at + 1) % size
            if (--untilHop == 0) { untilHop = hop; frame(pitch) }
        }
    }

    private fun frame(pitch: Float) {
        // Both channels at once: one as the real part, one as the imaginary part.
        for (i in 0 until size) { val j = (at + i) % size; re[i] = inL[j] * window[i]; im[i] = inR[j] * window[i] }
        fft.run(re, im)
        val half = size / 2
        var before = 0f
        for (k in 0..half) { val m = (size - k) % size; power[k] = re[k] * re[k] + im[k] * im[k] + re[m] * re[m] + im[m] * im[m]; before += power[k] }
        if (before > 1e-7f) {
            val floor = before / half * 1e-5f + 1e-12f
            for (k in 0..half) { logs[k] = .5f * ln(power[k] + floor); env[k] = -1e9f }
            // Each round lifts the outline to the tops of the notes, which is where the resonances show.
            repeat(3) {
                for (k in 0..half) { val v = maxOf(logs[k], env[k]); cr[k] = v; if (k in 1 until half) cr[size - k] = v }
                ci.fill(0f); fft.run(cr, ci)
                for (q in 0 until size) { val d = minOf(q, size - q).toFloat() / keep; val w = if (d >= 1f) 0f else if (d <= .5f) 1f else .5f + .5f * cos(PI * (2 * d - 1)).toFloat(); cr[q] = cr[q] * w / size; ci[q] = 0f }
                fft.run(cr, ci)
                for (k in 0..half) env[k] = cr[k]
            }
            var after = 0f
            for (k in 0..half) {
                val p = k * pitch; val i = p.toInt()
                val there = if (i >= half) cr[half] else cr[i] + (cr[i + 1] - cr[i]) * (p - i)
                gain[k] = exp((there - cr[k]).coerceIn(-2.3f, 2.3f)); after += power[k] * gain[k] * gain[k]
            }
            val level = sqrt(before / after.coerceAtLeast(1e-9f)).coerceIn(.4f, 2.5f)
            for (k in 0 until size) { val g = gain[minOf(k, size - k)] * level; re[k] *= g; im[k] *= g }
        }
        // Back again: the same transform with the parts swapped.
        fft.run(im, re)
        val scale = 1f / (1.5f * size)
        for (i in 0 until size) { val j = (at + i) % size; outL[j] += re[i] * window[i] * scale; outR[j] += im[i] * window[i] * scale }
    }
}

/** Puts [FormantKeeper] in front of the player's key change, and out of the way when it is not wanted. */
class VoiceProcessor : BaseAudioProcessor() {
    /** 1 when the voice needs no keeping: then sound passes through untouched. */
    @Volatile var pitch = 1f
    private var keeper: FormantKeeper? = null
    private var warm = 0
    private var wet = 0f
    private var l = FloatArray(0); private var r = FloatArray(0)
    private var rate = 48000; private var channels = 2; private var float = false

    override fun onConfigure(f: AudioProcessor.AudioFormat): AudioProcessor.AudioFormat {
        if (f.encoding != C.ENCODING_PCM_16BIT && f.encoding != C.ENCODING_PCM_FLOAT || f.channelCount > 2) return AudioProcessor.AudioFormat.NOT_SET
        return f
    }

    override fun queueInput(input: ByteBuffer) {
        if (!input.hasRemaining()) return // before the first sound the player passes the shared empty buffer
        val out = replaceOutputBuffer(input.remaining())
        val p = pitch
        if (p == 1f && keeper == null) { out.put(input); out.flip(); return }
        rate = inputAudioFormat.sampleRate; channels = inputAudioFormat.channelCount; float = inputAudioFormat.encoding == C.ENCODING_PCM_FLOAT
        val k = keeper ?: FormantKeeper(rate).also { keeper = it; warm = 0; wet = 0f }
        val n = input.remaining() / (channels * if (float) 4 else 2)
        if (l.size < n) { l = FloatArray(n); r = FloatArray(n) }
        val start = input.position()
        fun read() = if (float) input.getFloat() else input.getShort() / 32768f
        for (i in 0 until n) { l[i] = read(); r[i] = if (channels == 2) read() else l[i] }
        k.process(l, r, n, p)
        input.position(start)
        for (i in 0 until n) {
            // Fades over from the plain sound once a whole window has gone through, and back when switched off.
            wet = if (p != 1f) { if (warm < k.size) { warm++; 0f } else (wet + 1 / 512f).coerceAtMost(1f) } else (wet - 1 / 512f).coerceAtLeast(0f)
            for (c in 0 until channels) {
                val dry = read(); val v = dry + ((if (c == 0) l[i] else r[i]) - dry) * wet
                if (float) out.putFloat(v) else out.putShort((v * 32768f).roundToInt().coerceIn(-32768, 32767).toShort())
            }
        }
        if (p == 1f && wet == 0f) keeper = null
        out.flip()
    }

    override fun onReset() { keeper = null }
}

fun pitchOf(semitones: Int) = 2f.pow(semitones / 12f)
