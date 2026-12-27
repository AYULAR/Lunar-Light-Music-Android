package com.ayular.lunar_light_music

import androidx.media3.common.C
import androidx.media3.common.audio.AudioProcessor
import androidx.media3.common.audio.BaseAudioProcessor
import java.nio.ByteBuffer
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.math.sqrt
import kotlin.math.tanh

/** The sound part of the settings. */
data class Tone(
    val eq: Boolean = false, val gains: List<Float> = List(5) { 0f }, val preamp: Float = 0f, val limiter: Boolean = true,
    val loudness: Boolean = false, val skipSilence: Boolean = false, val fadeIn: Float = 0f,
)

/** Port of Lunar's own llm-audio/src/dsp.rs: preamp, five bands, loudness, soft limiter. */
class ToneChain(private val rate: Float) {
    private class Band { var b0 = 1f; var b1 = 0f; var b2 = 0f; var a1 = 0f; var a2 = 0f; val z1 = FloatArray(2); val z2 = FloatArray(2); var flat = true }
    private val bands = Array(5) { Band() }
    private var pre = 1f
    private var rmsSq = .0324f; private var gateSq = 0f; private var gain = 1f
    private fun alpha(sec: Float) = 1 - exp(-1 / (sec * rate))
    private val rmsA = alpha(8f); private val gateA = alpha(.25f); private val attackA = alpha(1.5f); private val releaseA = alpha(8f)
    var tone = Tone(limiter = false); private set

    fun set(t: Tone) {
        if (t == tone) return
        if (!t.loudness) gain = 1f
        tone = t
        pre = if (t.eq) 10f.pow(t.preamp.coerceIn(-12f, 12f) / 20) else 1f
        for (i in 0..4) design(bands[i], i, if (t.eq) t.gains[i].coerceIn(-12f, 12f) else 0f)
    }

    private fun design(b: Band, i: Int, db: Float) {
        b.flat = abs(db) < .01f
        if (b.flat) { b.b0 = 1f; b.b1 = 0f; b.b2 = 0f; b.a1 = 0f; b.a2 = 0f; b.z1.fill(0f); b.z2.fill(0f); return }
        val f = FREQS[i].coerceIn(10f, (rate * .49f).coerceAtLeast(20f)); val w = 2 * PI.toFloat() * f / rate; val s = sin(w); val c = cos(w); val a = 10f.pow(db / 40)
        val b0: Float; val b1: Float; val b2: Float; val a0: Float; val a1: Float; val a2: Float
        if (i in 1..3) {
            val q = s / (2 * .9f)
            b0 = 1 + q * a; b1 = -2 * c; b2 = 1 - q * a; a0 = 1 + q / a; a1 = -2 * c; a2 = 1 - q / a
        } else {
            val slope = s / 2 * sqrt(((a + 1 / a) * (1 / .9f - 1) + 2).coerceAtLeast(0f)); val t = 2 * sqrt(a) * slope
            val k = if (i == 0) 1f else -1f // The high shelf is the low one mirrored.
            b0 = a * ((a + 1) - k * (a - 1) * c + t); b1 = k * 2 * a * ((a - 1) - k * (a + 1) * c); b2 = a * ((a + 1) - k * (a - 1) * c - t)
            a0 = (a + 1) + k * (a - 1) * c + t; a1 = -k * 2 * ((a - 1) + k * (a + 1) * c); a2 = (a + 1) + k * (a - 1) * c - t
        }
        b.b0 = b0 / a0; b.b1 = b1 / a0; b.b2 = b2 / a0; b.a1 = a1 / a0; b.a2 = a2 / a0
    }

    /** One moment of sound, one or two channels, in place. */
    fun run(x: FloatArray, channels: Int) {
        val t = tone
        if (t.eq) for (c in 0 until channels) {
            var v = x[c] * pre
            for (b in bands) if (!b.flat) { val o = b.b0 * v + b.z1[c]; b.z1[c] = b.b1 * v - b.a1 * o + b.z2[c]; b.z2[c] = b.b2 * v - b.a2 * o; v = o }
            x[c] = v
        }
        if (t.loudness) {
            var e = 0f; for (c in 0 until channels) e += x[c] * x[c]; e /= channels
            gateSq += gateA * (e - gateSq)
            // Quiet breaks do not count.
            if (gateSq > .000225f) {
                rmsSq += rmsA * (e - rmsSq)
                val to = (.18f / sqrt(rmsSq).coerceAtLeast(.015f)).coerceIn(.35f, 1.8f)
                gain += (if (to < gain) attackA else releaseA) * (to - gain)
            }
            for (c in 0 until channels) x[c] *= gain
        }
        if (t.limiter) for (c in 0 until channels) { val v = x[c]; val h = abs(v); if (h > .88f) { val o = (.88f + .1f * tanh((h - .88f) / .1f)).coerceAtMost(.98f); x[c] = if (v < 0) -o else o } }
    }

    companion object { val FREQS = floatArrayOf(60f, 230f, 910f, 3400f, 10000f) }
}

/** The limiter leaves everything below .88 alone. */
private const val QUIET = 28835

class ToneProcessor : BaseAudioProcessor() {
    private var all = ShortArray(0)
    @Volatile var tone = Tone()
    /** Set when a new song is loaded: it fades in. */
    @Volatile var fresh = false
    private var chain: ToneChain? = null; private var fadeAt = 0; private var fadeEnd = 0
    private val x = FloatArray(2)

    override fun onConfigure(f: AudioProcessor.AudioFormat): AudioProcessor.AudioFormat =
        if (f.encoding != C.ENCODING_PCM_16BIT && f.encoding != C.ENCODING_PCM_FLOAT || f.channelCount > 2) AudioProcessor.AudioFormat.NOT_SET else f

    override fun queueInput(input: ByteBuffer) {
        if (!input.hasRemaining()) return // before the first sound the player passes the shared empty buffer
        val out = replaceOutputBuffer(input.remaining()); val t = tone; val ch = inputAudioFormat.channelCount; val float = inputAudioFormat.encoding == C.ENCODING_PCM_FLOAT
        if (fresh) { fresh = false; fadeAt = 0; fadeEnd = (t.fadeIn * inputAudioFormat.sampleRate).roundToInt() }
        if (!t.eq && !t.loudness && !t.limiter && fadeAt >= fadeEnd) { out.put(input); out.flip(); return }
        val c = chain ?: ToneChain(inputAudioFormat.sampleRate.toFloat()).also { chain = it }
        c.set(t)
        if (!float) {
            // All at once: reading a buffer sample by sample costs more than the sums themselves.
            val n = input.remaining() / 2; if (all.size < n) all = ShortArray(n)
            input.asShortBuffer().get(all, 0, n); input.position(input.position() + n * 2)
            var loud = t.eq || t.loudness || fadeAt < fadeEnd
            if (!loud) for (i in 0 until n) if (all[i] > QUIET || all[i] < -QUIET) { loud = true; break }
            if (loud) { var at = 0; while (at + ch <= n) {
                for (i in 0 until ch) x[i] = all[at + i] / 32768f
                c.run(x, ch)
                if (fadeAt < fadeEnd) { val g = fadeAt++ / fadeEnd.toFloat(); for (i in 0 until ch) x[i] *= g }
                for (i in 0 until ch) all[at + i] = (x[i] * 32768f).roundToInt().coerceIn(-32768, 32767).toShort()
                at += ch
            } }
            out.asShortBuffer().put(all, 0, n); out.position(n * 2); out.flip(); return
        }
        while (input.hasRemaining()) {
            for (i in 0 until ch) x[i] = input.getFloat()
            c.run(x, ch)
            if (fadeAt < fadeEnd) { val g = fadeAt++ / fadeEnd.toFloat(); for (i in 0 until ch) x[i] *= g }
            for (i in 0 until ch) out.putFloat(x[i])
        }
        out.flip()
    }

    override fun onFlush(streamMetadata: AudioProcessor.StreamMetadata) { chain = null }
    override fun onReset() { chain = null }
}
