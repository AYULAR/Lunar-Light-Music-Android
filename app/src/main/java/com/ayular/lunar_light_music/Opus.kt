package com.ayular.lunar_light_music

import android.os.Handler
import androidx.media3.common.C
import androidx.media3.common.Format
import androidx.media3.common.MimeTypes
import androidx.media3.decoder.CryptoConfig
import androidx.media3.decoder.Decoder
import androidx.media3.decoder.DecoderException
import androidx.media3.decoder.DecoderInputBuffer
import androidx.media3.decoder.SimpleDecoderOutputBuffer
import androidx.media3.exoplayer.RendererCapabilities
import androidx.media3.exoplayer.audio.AudioRendererEventListener
import androidx.media3.exoplayer.audio.AudioSink
import androidx.media3.exoplayer.audio.DecoderAudioRenderer
import androidx.media3.exoplayer.source.MediaSource
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** The library's Opus decoder, for direct buffers only. */
object Opus {
    @JvmStatic external fun open(channels: Int): Long
    @JvmStatic external fun decode(held: Long, packet: ByteBuffer, size: Int, out: ByteBuffer, at: Int): Int
    @JvmStatic external fun reset(held: Long)
    @JvmStatic external fun close(held: Long)
    val ready by lazy { runCatching { System.loadLibrary("lunar") }.isSuccess }
}

/** What a decoder has to know: turning a packet into sound. Apart, so that it can be tested on a computer. */
interface Packets { fun decode(packet: ByteBuffer, size: Int, out: ByteBuffer, at: Int): Int; fun reset(); fun close() }
private class OpusPackets(channels: Int) : Packets {
    private val held = Opus.open(channels).also { if (it == 0L) throw DecoderException("Opus") }
    override fun decode(packet: ByteBuffer, size: Int, out: ByteBuffer, at: Int) = Opus.decode(held, packet, size, out, at)
    override fun reset() = Opus.reset(held)
    override fun close() = Opus.close(held)
}

/** Decodes on the player's own thread, several packets into one buffer, so that it need not wake for each. */
class OpusDecoder(private val packets: Packets, val channels: Int, private val preSkip: Int, private val offsetUs: () -> Long) : Decoder<DecoderInputBuffer, SimpleDecoderOutputBuffer, DecoderException> {
    private val input = DecoderInputBuffer(DecoderInputBuffer.BUFFER_REPLACEMENT_MODE_DIRECT)
    private val free = ArrayDeque<SimpleDecoderOutputBuffer>().apply { repeat(2) { add(SimpleDecoderOutputBuffer(::giveBack)) } }
    private val frame = 2 * channels
    private var filling: SimpleDecoderOutputBuffer? = null; private var filled = 0; private var count = 0
    private var ending = false; private var startUs = Long.MIN_VALUE; private var skip = 0

    private fun giveBack(b: SimpleDecoderOutputBuffer) { b.clear(); free.add(b) }
    override fun getName() = "libopus"
    override fun setOutputStartTimeUs(us: Long) { startUs = us }
    override fun dequeueInputBuffer(): DecoderInputBuffer? = if (ending || count >= TOGETHER || (filling == null && free.isEmpty())) null else input.also { it.clear() }

    override fun queueInputBuffer(b: DecoderInputBuffer) {
        if (b.isEndOfStream) { ending = true; return }
        val packet = b.data ?: return
        // After a jump only the last moment before the goal matters: the decoder settles on it.
        if (startUs != Long.MIN_VALUE && b.timeUs < startUs - SETTLE_US) return
        if (b.timeUs - offsetUs() in 0 until 1000) { packets.reset(); skip = preSkip }
        val out = filling ?: free.removeFirst().also { it.init(b.timeUs, MOST * frame * TOGETHER).order(ByteOrder.nativeOrder()); filling = it; filled = 0 }
        var n = packets.decode(packet, packet.limit(), out.data!!, filled)
        if (n > 0 && skip > 0) {
            val drop = minOf(skip * frame, n); skip -= drop / frame; n -= drop
            val d = out.data!!; for (i in 0 until n) d.put(filled + i, d.get(filled + drop + i))
        }
        if (n <= 0 || (startUs != Long.MIN_VALUE && b.timeUs < startUs)) { if (filled == 0) { filling = null; giveBack(out) }; return }
        if (filled == 0) out.timeUs = b.timeUs
        filled += n; count++
    }

    override fun dequeueOutputBuffer(): SimpleDecoderOutputBuffer? {
        val out = filling
        if (out != null && (count >= TOGETHER || ending)) { filling = null; count = 0; out.data!!.position(0); out.data!!.limit(filled); return out }
        if (out == null && ending && !ended && free.isNotEmpty()) { ended = true; return free.removeFirst().also { it.addFlag(C.BUFFER_FLAG_END_OF_STREAM) } }
        return null
    }
    private var ended = false

    override fun flush() { filling?.let(::giveBack); filling = null; count = 0; filled = 0; ending = false; ended = false; skip = 0; packets.reset() }
    override fun release() = packets.close()

    companion object { const val TOGETHER = 5; const val MOST = 5760; const val SETTLE_US = 80_000L }
}

class OpusRenderer(handler: Handler, listener: AudioRendererEventListener, sink: AudioSink) : DecoderAudioRenderer<OpusDecoder>(handler, listener, sink) {
    private var offset = 0L
    override fun getName() = "OpusRenderer"
    private fun pcm(channels: Int) = Format.Builder().setSampleMimeType(MimeTypes.AUDIO_RAW).setChannelCount(channels).setSampleRate(48000).setPcmEncoding(C.ENCODING_PCM_16BIT).build()
    override fun supportsFormatInternal(f: Format) = when {
        f.sampleMimeType != MimeTypes.AUDIO_OPUS -> C.FORMAT_UNSUPPORTED_TYPE
        f.channelCount !in 1..2 || f.cryptoType != C.CRYPTO_TYPE_NONE || !sinkSupportsFormat(pcm(f.channelCount)) -> C.FORMAT_UNSUPPORTED_SUBTYPE
        else -> C.FORMAT_HANDLED
    }
    override fun onStreamChanged(formats: Array<Format>, startPositionUs: Long, offsetUs: Long, id: MediaSource.MediaPeriodId) { offset = offsetUs; super.onStreamChanged(formats, startPositionUs, offsetUs, id) }
    override fun createDecoder(f: Format, crypto: CryptoConfig?) = OpusDecoder(OpusPackets(f.channelCount), f.channelCount, preSkipOf(f.initializationData.firstOrNull())) { offset }
    override fun getOutputFormat(d: OpusDecoder) = pcm(d.channels)
    /** Bytes 10 and 11 of the Opus header: the silence at the very beginning. */
    private fun preSkipOf(head: ByteArray?) = if (head == null || head.size < 12) 0 else (head[10].toInt() and 255) or ((head[11].toInt() and 255) shl 8)
}
