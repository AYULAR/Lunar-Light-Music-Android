package com.ayular.lunar_light_music

import android.graphics.Bitmap
import android.graphics.ColorSpace
import android.util.Half
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.max
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.math.sqrt

/** The average colour the page samples from a cover (sampleArtworkRgb): 24x24, every fourth pixel. */
fun accentOf(cover: Bitmap): Int? {
    val s = shrink(cover, 24, 24)
    val px = IntArray(24 * 24)
    s.getPixels(px, 0, 24, 0, 0, 24, 24)
    var r = 0; var g = 0; var b = 0; var n = 0
    for (i in px.indices step 4) {
        val c = px[i]; val cr = c shr 16 and 255; val cg = c shr 8 and 255; val cb = c and 255
        val lum = (cr + cg + cb) / 3f
        if (lum > 26 && lum < 228) { r += cr; g += cg; b += cb; n++ }
    }
    if (n == 0) return null
    fun avg(v: Int) = (v / n.toFloat()).roundToInt()
    return (0xFF shl 24) or (avg(r) shl 16) or (avg(g) shl 8) or avg(b)
}

/** Shrinks by halves first, so that no pixel of a big cover is skipped. */
fun shrink(src: Bitmap, w: Int, h: Int): Bitmap {
    var b = if (src.config == Bitmap.Config.HARDWARE) src.copy(Bitmap.Config.ARGB_8888, false) else src
    while (b.width >= w * 2 && b.height >= h * 2) b = Bitmap.createScaledBitmap(b, max(w, b.width / 2), max(h, b.height / 2), true)
    return Bitmap.createScaledBitmap(b, w, h, true)
}

/**
 * The page's backdrop (body gradients, blurred cover, tint) as one small opaque picture.
 * The browser blurs the cover again whenever it draws; here it is worked out once per track,
 * in floating point, and only stretched over the screen after that.
 */
object Backdrop {
    /** The cover in the page's 25vw x 25vh box, blurred by 6px there, with transparent edges. */
    private class Blurred(val w: Int, val h: Int, val pad: Int, val rgba: FloatArray)

    private fun blur(cover: Bitmap, boxW: Int, boxH: Int, light: Boolean, scale0: Float): Blurred {
        // object-fit: cover
        val scale = max(boxW / cover.width.toFloat(), boxH / cover.height.toFloat())
        val cw = (boxW / scale).roundToInt().coerceIn(1, cover.width); val ch = (boxH / scale).roundToInt().coerceIn(1, cover.height)
        val cut = Bitmap.createBitmap(cover, (cover.width - cw) / 2, (cover.height - ch) / 2, cw, ch)
        val small = shrink(cut, boxW, boxH)
        val px = IntArray(boxW * boxH)
        small.getPixels(px, 0, boxW, 0, 0, boxW, boxH)
        val sigma = (6 * scale0).coerceAtLeast(.01f)
        val pad = ceil(sigma * 3).toInt()
        val w = boxW + 2 * pad; val h = boxH + 2 * pad
        var a = FloatArray(w * h * 4); var b = FloatArray(w * h * 4)
        for (y in 0 until boxH) for (x in 0 until boxW) {
            val c = px[y * boxW + x]; val o = ((y + pad) * w + x + pad) * 4
            a[o] = (c shr 16 and 255) / 255f; a[o + 1] = (c shr 8 and 255) / 255f; a[o + 2] = (c and 255) / 255f; a[o + 3] = 1f
        }
        val k = FloatArray(pad + 1) { exp(-it * it / (2 * sigma * sigma)) }
        val sum = k[0] + 2 * k.drop(1).sum()
        for (i in k.indices) k[i] /= sum
        fun pass(src: FloatArray, dst: FloatArray, stepX: Int, stepY: Int) {
            val stride = (stepY * w + stepX) * 4
            for (y in 0 until h) for (x in 0 until w) {
                val o = (y * w + x) * 4
                val at = if (stepX == 1) x else y; val n = if (stepX == 1) w else h
                for (c in 0..3) {
                    var v = src[o + c] * k[0]
                    for (i in 1..pad) {
                        if (at >= i) v += src[o + c - i * stride] * k[i]
                        if (at + i < n) v += src[o + c + i * stride] * k[i]
                    }
                    dst[o + c] = v
                }
            }
        }
        pass(a, b, 1, 0); pass(b, a, 0, 1)
        val sat = if (light) 1.25f else 1.3f; val bright = if (light) 1.14f else .66f
        for (o in a.indices step 4) {
            val al = a[o + 3]
            if (al < 1e-4f) continue
            val r = a[o] / al; val g = a[o + 1] / al; val bl = a[o + 2] / al
            val lum = .213f * r + .715f * g + .072f * bl
            a[o] = ((lum + (r - lum) * sat).coerceIn(0f, 1f) * bright).coerceAtMost(1f) * al
            a[o + 1] = ((lum + (g - lum) * sat).coerceIn(0f, 1f) * bright).coerceAtMost(1f) * al
            a[o + 2] = ((lum + (bl - lum) * sat).coerceIn(0f, 1f) * bright).coerceAtMost(1f) * al
        }
        return Blurred(w, h, pad, a)
    }

    private class Stop(val at: Float, val r: Float, val g: Float, val b: Float, val a: Float)
    private fun stop(at: Float, r: Int, g: Int, b: Int, a: Float = 1f) = Stop(at, r / 255f, g / 255f, b / 255f, a)

    /** Premultiplied, as CSS mixes gradient colours. */
    private fun mix(stops: List<Stop>, t: Float, out: FloatArray) {
        var i = 0
        while (i < stops.size - 2 && t > stops[i + 1].at) i++
        val p = stops[i]; val q = stops[i + 1]
        val f = ((t - p.at) / (q.at - p.at)).coerceIn(0f, 1f)
        out[3] = p.a + (q.a - p.a) * f
        out[0] = p.r * p.a + (q.r * q.a - p.r * p.a) * f
        out[1] = p.g * p.a + (q.g * q.a - p.g * p.a) * f
        out[2] = p.b * p.a + (q.b * q.a - p.b * p.a) * f
    }

    fun bake(cover: Bitmap?, accent: Int, vw: Float, vh: Float, light: Boolean, look: Look = Look()): Bitmap {
        val w = ceil(vw / 3).toInt(); val h = ceil(vh / 3).toInt()
        val boxW = (vw / 4).roundToInt(); val boxH = (vh / 4).roundToInt()
        val art = if (look.opacity == 0f) null else cover?.let { blur(it, boxW, boxH, light, look.blur) }
        val zoom = 4.4f * (1.06f + .24f * (look.blur - 1).coerceAtLeast(0f))
        val ar = (accent shr 16 and 255) / 255f; val ag = (accent shr 8 and 255) / 255f; val ab = (accent and 255) / 255f
        val base = if (light) listOf(stop(0f, 248, 246, 252), stop(.55f, 239, 237, 246), stop(1f, 231, 227, 240))
        else listOf(stop(0f, 23, 20, 31), stop(.55f, 13, 12, 19), stop(1f, 9, 9, 16))
        val tint = if (light) listOf(stop(0f, 255, 255, 255, .22f), stop(.68f, 255, 255, 255, .45f), stop(1f, 247, 245, 252, .78f))
        else listOf(stop(0f, 10, 9, 15, .40f), stop(.68f, 10, 9, 15, .64f), stop(1f, 9, 9, 14, .84f))
        val g1 = if (light) .22f else .20f; val g2 = if (light) .14f else .12f
        val groupAlpha = (if (light) .5f else .85f) * look.opacity
        val angle = 160 * PI / 180
        val dx = sin(angle).toFloat(); val dy = -cos(angle).toFloat()
        val len = abs(vw * dx) + abs(vh * dy)
        val out = ByteBuffer.allocateDirect(w * h * 8).order(ByteOrder.nativeOrder())
        val c = FloatArray(4); val t4 = FloatArray(4); val px = FloatArray(4)
        for (yi in 0 until h) {
            val y = (yi + .5f) / h * vh
            for (xi in 0 until w) {
                val x = (xi + .5f) / w * vw
                mix(base, ((x - vw / 2) * dx + (y - vh / 2) * dy) / len + .5f, c)
                fun glow(cx: Float, cy: Float, rx: Float, ry: Float, end: Float, alpha: Float) {
                    val ex = (x - cx * vw) / (rx * vw); val ey = (y - cy * vh) / (ry * vh)
                    val a = alpha * (1 - sqrt(ex * ex + ey * ey) / end).coerceAtLeast(0f)
                    c[0] += (ar - c[0]) * a; c[1] += (ag - c[1]) * a; c[2] += (ab - c[2]) * a
                }
                glow(.12f, .88f, .55f, .60f, .70f, g2)
                glow(.78f, .08f, .60f, .45f, .65f, g1)
                if (art != null) {
                    // The box is enlarged 4.4x around the middle of the screen, the picture in it 1.06x more.
                    sample(art, boxW / 2f + (x - vw / 2) / zoom * (boxW / (vw / 4)), boxH / 2f + (y - vh / 2) / zoom * (boxH / (vh / 4)), px)
                    mix(tint, .5f + (y - vh / 2) / (1.1f * vh), t4)
                    val keep = 1 - t4[3]
                    for (i in 0..2) px[i] = t4[i] + px[i] * keep
                    val ga = (t4[3] + px[3] * keep) * groupAlpha
                    for (i in 0..2) c[i] = px[i] * groupAlpha + c[i] * (1 - ga)
                }
                // #sky::after, above the cover: a wider box, a fifth larger on every side.
                glow(.892f, -.032f, .532f, .42f, .70f, .17f)
                out.putShort(Half.toHalf(c[0])); out.putShort(Half.toHalf(c[1])); out.putShort(Half.toHalf(c[2])); out.putShort(Half.toHalf(1f))
            }
        }
        out.rewind()
        return Bitmap.createBitmap(w, h, Bitmap.Config.RGBA_F16, false, ColorSpace.get(ColorSpace.Named.EXTENDED_SRGB)).apply { copyPixelsFromBuffer(out) }
    }

    private fun sample(b: Blurred, x: Float, y: Float, out: FloatArray) {
        val fx = (x + b.pad - .5f).coerceIn(0f, b.w - 1.001f); val fy = (y + b.pad - .5f).coerceIn(0f, b.h - 1.001f)
        val x0 = fx.toInt(); val y0 = fy.toInt(); val tx = fx - x0; val ty = fy - y0
        val o = (y0 * b.w + x0) * 4; val d = b.w * 4
        for (i in 0..3) {
            val top = b.rgba[o + i] * (1 - tx) + b.rgba[o + 4 + i] * tx
            val bot = b.rgba[o + d + i] * (1 - tx) + b.rgba[o + d + 4 + i] * tx
            out[i] = top * (1 - ty) + bot * ty
        }
    }
}

/** makeStars(20): the same generator, so the same sky. x, y in 0..1, size in dp, alpha. */
class Star(val x: Float, val y: Float, val size: Float, val alpha: Float)
val STARS: List<Star> = run {
    var seed = 42L
    fun rand(): Double { seed = (seed * 1664525 + 1013904223) % 4294967296; return seed / 4294967296.0 }
    List(20) {
        val size = if (rand() < .85) 1.5f else 2.6f
        Star(rand().toFloat(), rand().toFloat(), size, (.12 + rand() * .45).toFloat())
    }
}
