package com.ayular.lunar_light_music

import androidx.media3.common.C
import androidx.media3.common.Format
import androidx.media3.exoplayer.audio.AudioSink
import androidx.media3.exoplayer.audio.ForwardingAudioSink
import java.nio.ByteBuffer
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.floor
import kotlin.math.hypot
import kotlin.math.ln
import kotlin.math.pow
import kotlin.math.sin

const val BANDS = 48
private const val FFT = 512

/** The same 48 log-spaced bands as the Rust analyzer (llm-audio/visualizer.rs). */
class BandAnalyzer {
    private val hann = FloatArray(FFT) { (.5 * (1 - cos(2 * PI * it / FFT))).toFloat() }
    private val cosT = FloatArray(FFT / 2) { cos(2 * PI * it / FFT).toFloat() }
    private val sinT = FloatArray(FFT / 2) { -sin(2 * PI * it / FFT).toFloat() }
    private val rev = IntArray(FFT) { Integer.reverse(it) ushr (32 - 9) }
    private val re = FloatArray(FFT)
    private val im = FloatArray(FFT)
    private val lo = IntArray(BANDS)
    private val hi = IntArray(BANDS)
    private val eq = FloatArray(BANDS)

    init {
        val top = FFT / 2.0
        val raw = DoubleArray(BANDS)
        for (i in 0 until BANDS) {
            lo[i] = floor(top.pow(i / BANDS.toDouble())).toInt().coerceAtLeast(1)
            hi[i] = floor(top.pow((i + 1) / BANDS.toDouble())).toInt().coerceAtLeast(lo[i] + 1)
            raw[i] = (50 * 200.0.pow((i + 1) / BANDS.toDouble())).pow(.85) / (hi[i] - lo[i])
        }
        val geo = exp(raw.sumOf { ln(it) } / BANDS)
        for (i in 0 until BANDS) eq[i] = (raw[i] / geo).toFloat()
    }

    fun bands(samples: FloatArray): FloatArray {
        for (i in 0 until FFT) { val j = rev[i]; re[j] = samples[i] * hann[i]; im[j] = 0f }
        var len = 2
        while (len <= FFT) {
            val half = len / 2
            val step = FFT / len
            var i = 0
            while (i < FFT) {
                for (k in 0 until half) {
                    val a = i + k; val b = a + half; val c = cosT[k * step]; val s = sinT[k * step]
                    val xr = re[b] * c - im[b] * s; val xi = re[b] * s + im[b] * c
                    re[b] = re[a] - xr; im[b] = im[a] - xi; re[a] += xr; im[a] += xi
                }
                i += len
            }
            len *= 2
        }
        return FloatArray(BANDS) { b ->
            var sum = 0f
            for (i in lo[b] until hi[b].coerceAtMost(FFT / 2)) sum += hypot(re[i], im[i]) * 2f / FFT
            (sum * eq[b]).coerceAtMost(3f)
        }
    }
}

/** Keeps the last seconds of decoded sound by its media time, to analyze what is being heard now. */
class PcmTap {
    private val ring = FloatArray(1 shl 18)
    private val mask = ring.size - 1
    private var all = ShortArray(0)
    private var rate = 48000
    private var channels = 2
    private var float = false
    private var writtenTo = Long.MIN_VALUE
    private var lastPts = Long.MIN_VALUE
    private var posUs = 0L
    private var posAt = 0L

    @Synchronized fun configure(f: Format) {
        rate = f.sampleRate; channels = f.channelCount.coerceAtLeast(1); float = f.pcmEncoding == C.ENCODING_PCM_FLOAT
        reset()
    }

    @Synchronized fun reset() { writtenTo = Long.MIN_VALUE; lastPts = Long.MIN_VALUE; ring.fill(0f) }

    /** A buffer the sink has not finished comes again with the same time; it is only stored once. */
    @Synchronized fun write(buffer: ByteBuffer, ptsUs: Long) {
        if (ptsUs == lastPts) return
        lastPts = ptsUs
        val b = buffer.duplicate().order(buffer.order())
        var at = ptsUs * rate / 1_000_000
        val frames = b.remaining() / (channels * if (float) 4 else 2)
        val n = frames * channels
        if (!float) { if (all.size < n) all = ShortArray(n); b.asShortBuffer().get(all, 0, n) }
        var i = 0
        repeat(frames) {
            var sum = 0f
            repeat(channels) { sum += if (float) b.getFloat() else all[i++] / 32768f }
            ring[(at++ and mask.toLong()).toInt()] = sum / channels
        }
        writtenTo = at
    }

    @Synchronized fun position(us: Long) { posUs = us; posAt = System.nanoTime() }

    /** The 512 samples leading up to the sound at this moment, or null when there are none. */
    @Synchronized fun window(out: FloatArray, speed: Float): Boolean {
        if (writtenTo == Long.MIN_VALUE) return false
        val ahead = ((System.nanoTime() - posAt) / 1000).coerceIn(0, 200_000)
        val end = ((posUs + (ahead * speed).toLong()) * rate / 1_000_000).coerceAtMost(writtenTo)
        for (i in out.indices) out[i] = ring[((end - out.size + i) and mask.toLong()).toInt()]
        return true
    }
}

class TappingSink(sink: AudioSink, private val tap: PcmTap, private val live: () -> Boolean = { true }) : ForwardingAudioSink(sink) {
    override fun configure(config: AudioSink.AudioSinkConfig) {
        if (live()) tap.configure(config.format)
        super.configure(config)
    }

    override fun handleBuffer(buffer: ByteBuffer, presentationTimeUs: Long, encodedAccessUnitCount: Int): Boolean {
        if (live()) tap.write(buffer, presentationTimeUs)
        return super.handleBuffer(buffer, presentationTimeUs, encodedAccessUnitCount)
    }

    override fun getCurrentPositionUs(sourceEnded: Boolean): Long {
        val us = super.getCurrentPositionUs(sourceEnded)
        if (us != AudioSink.CURRENT_POSITION_NOT_SET && live()) tap.position(us)
        return us
    }

    override fun flush() { if (live()) tap.reset(); super.flush() }
}
