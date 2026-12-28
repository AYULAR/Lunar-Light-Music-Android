package com.ayular.lunar_light_music

import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.util.LruCache
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.roundToInt

/** Cuts off the black bars around a video's picture (measureArtTrim and findBlackBars). */
fun trimmed(b: Bitmap): Bitmap {
    val w = b.width; val h = b.height; val n = 48
    if (w < 60 || h < 60) return b
    fun bright(x: Int, y: Int) = b.getPixel(x, y).let { (it shr 16 and 255) + (it shr 8 and 255) + (it and 255) > 84 }
    fun share(test: (Int) -> Boolean) = (0 until n).count(test) / n.toFloat()
    fun bars(lines: Int, lit: (Int) -> Float): Int {
        var a = 0; while (a < lines && lit(a) <= .02f) a++
        var z = lines - 1; while (z > a && lit(z) <= .02f) z--
        val after = lines - 1 - z
        if (minOf(a, after) < lines * .02f || lines - a - after < lines * .4f || abs(a - after) > max(2f, lines * .02f)) return 0
        val edge = max(2, (lines * .01f).roundToInt())
        return if ((0..edge).any { lit(a + it) >= .3f } || (0..edge).any { lit(z - it) >= .3f }) minOf(a, after) else 0
    }
    fun rows(y: Int) = share { bright((it * w + w / 2) / n, y) }
    var y = bars(h, ::rows)
    // YouTube pads 16:9 pictures to 4:3 with bars of exactly 1/8.
    val pad = (h / 8f).roundToInt()
    if (y == 0 && abs(w / h.toFloat() - 4 / 3f) < .02f && (0 until pad - 2).all { rows(it) <= .02f && rows(h - 1 - it) <= .02f }) y = pad
    val x = bars(w) { c -> share { bright(c, y + (it * (h - 2 * y) + (h - 2 * y) / 2) / n) } }
    return if (x == 0 && y == 0) b else Bitmap.createBitmap(b, x, y, w - 2 * x, h - 2 * y)
}

/** One cover, ready to draw. `soft` stays readable for the colour and the backdrop. */
class Cover(val soft: Bitmap) {
    private fun gpu(b: Bitmap): ImageBitmap = (b.copy(Bitmap.Config.HARDWARE, false) ?: b).asImageBitmap()
    val aspect = soft.width / soft.height.toFloat()
    val accent = accentOf(soft)
    val big = gpu(soft)
    /** For the notification and the lock screen. */
    val card: Bitmap by lazy { shrink(soft, (512 * minOf(1f, aspect)).roundToInt(), (512 * minOf(1f, 1 / aspect)).roundToInt()) }
    /** As large as the small player shows it, so that it need not be scaled again. */
    val thumb = (44 * android.content.res.Resources.getSystem().displayMetrics.density).let { gpu(shrink(soft, (it * max(1f, aspect)).roundToInt(), (it * max(1f, 1 / aspect)).roundToInt())) }
}

class Covers {
    private val cache = LruCache<String, Cover>(8)
    fun cached(t: Track): Cover? = cache[t.id]
    suspend fun load(t: Track): Cover? = cache[t.id] ?: withContext(Dispatchers.IO) { runCatching { t.art(1200) }.getOrNull() }?.let { src -> withContext(Dispatchers.Default) {
        runCatching {
            src.let {
                ImageDecoder.decodeBitmap(src) { d, info, _ ->
                    d.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                    val over = max(info.size.width, info.size.height) / 1200f
                    if (over > 1) d.setTargetSize((info.size.width / over).roundToInt(), (info.size.height / over).roundToInt())
                }
            }.let { Cover(if (t.remote) trimmed(it) else it) }
        }.getOrNull()
    } }?.also { cache.put(t.id, it) }
}
