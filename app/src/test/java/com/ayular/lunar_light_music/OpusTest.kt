package com.ayular.lunar_light_music

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.annotation.Config
import org.robolectric.RobolectricTestRunner
import java.nio.ByteBuffer
import java.nio.ByteOrder

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class OpusTest {
    /** Every packet is 960 samples, each telling its place in the song. */
    private class Counting : Packets {
        var resets = 0
        override fun decode(packet: ByteBuffer, size: Int, out: ByteBuffer, at: Int): Int {
            val n = packet.get(0); if (n < 0) return -1
            for (i in 0 until 960) out.putShort(at + i * 2, (n * 960 + i).toShort())
            return 1920
        }
        override fun reset() { resets++ }
        override fun close() {}
    }
    private val base = 1_000_000_000_000L
    private fun OpusDecoder.feed(n: Int, bad: Boolean = false) = dequeueInputBuffer()?.let { it.ensureSpaceForWrite(1); it.data!!.put(if (bad) -1 else n.toByte()); it.flip(); it.timeUs = base + n * 20_000L; queueInputBuffer(it); true } ?: false
    private fun ByteBuffer.at(i: Int) = order(ByteOrder.nativeOrder()).getShort(i * 2).toInt()

    @Test fun packetsComeOutTogetherWithoutTheLeadIn() {
        val d = OpusDecoder(Counting(), 1, 312) { base }; d.setOutputStartTimeUs(base)
        for (n in 0 until 5) { assertNull(d.dequeueOutputBuffer()); assertTrue(d.feed(n)) }
        assertNull(d.dequeueInputBuffer())
        val o = d.dequeueOutputBuffer()!!
        assertEquals(base, o.timeUs); assertEquals((5 * 960 - 312) * 2, o.data!!.remaining())
        for (i in 0 until 5 * 960 - 312) assertEquals(312 + i, o.data!!.at(i))
        o.release()
        assertTrue(d.feed(5)); assertTrue(d.feed(6, bad = true)); d.queueInputBuffer(d.dequeueInputBuffer()!!.also { it.addFlag(androidx.media3.common.C.BUFFER_FLAG_END_OF_STREAM) })
        val last = d.dequeueOutputBuffer()!!
        assertEquals(1920, last.data!!.remaining()); assertEquals(5 * 960, last.data!!.at(0)); last.release()
        val end = d.dequeueOutputBuffer()!!; assertTrue(end.isEndOfStream); end.release()
        assertNull(d.dequeueOutputBuffer()); assertNull(d.dequeueInputBuffer())
    }

    @Test fun aJumpStartsAtItsGoal() {
        val p = Counting(); val d = OpusDecoder(p, 1, 312) { base }
        for (n in 0 until 3) d.feed(n)
        d.flush(); d.setOutputStartTimeUs(base + 20 * 20_000L)
        for (n in 10 until 25) d.feed(n)
        val o = d.dequeueOutputBuffer()!!
        assertEquals(base + 20 * 20_000L, o.timeUs); assertEquals(20 * 960, o.data!!.at(0)); assertEquals(5 * 1920, o.data!!.remaining())
        o.release(); d.flush(); d.setOutputStartTimeUs(base); d.feed(0); repeat(4) { d.feed(it + 1) }
        assertEquals(312, d.dequeueOutputBuffer()!!.data!!.at(0))
    }
}
