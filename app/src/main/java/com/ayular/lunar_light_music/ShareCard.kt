package com.ayular.lunar_light_music

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Shader
import android.graphics.Typeface
import android.graphics.text.LineBreakConfig
import android.graphics.text.LineBreaker
import android.os.Build
import android.text.Layout
import android.text.StaticLayout
import android.text.TextPaint
import android.text.TextUtils
import androidx.core.content.FileProvider
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.util.Locale
import kotlin.math.exp
import kotlin.math.max
import kotlin.math.roundToInt

/** One song as a picture to post: its cover and its name on the cover's own blurred colours. */
object ShareCard {
    const val W = 1600; const val H = 900
    private const val EDGE = 96f; private const val GAP = 84f

    /** The rows below "share" of a song. */
    fun ways(m: PlayerModel, t: Track, link: () -> Unit): List<Pair<String, () -> Unit>> = listOf("カードを共有" to { m.onCard(t) }, "リンクを共有" to link)

    /** Makes the picture and hands it to the phone's own share sheet, with the song's link beside it. */
    suspend fun share(app: Context, t: Track, cover: Cover) {
        val uri = withContext(Dispatchers.Default) {
            val card = draw(cover.soft, t.title, t.artist)
            // The name is new every time: some apps keep showing a picture they have seen under the same one.
            val dir = File(app.cacheDir, "cards").apply { mkdirs() }
            dir.listFiles()?.filter { it.lastModified() < System.currentTimeMillis() - 3_600_000 }?.forEach { it.delete() }
            val f = File(dir, "lunar-${System.currentTimeMillis()}.png")
            f.outputStream().use { card.compress(Bitmap.CompressFormat.PNG, 100, it) }; card.recycle()
            FileProvider.getUriForFile(app, app.packageName + ".cards", f)
        }
        val send = Intent(Intent.ACTION_SEND).setType("image/png").putExtra(Intent.EXTRA_STREAM, uri).putExtra(Intent.EXTRA_TITLE, t.title).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        if (t.remote) send.putExtra(Intent.EXTRA_TEXT, "https://music.youtube.com/watch?v=${t.id}")
        send.clipData = ClipData.newRawUri(null, uri) // The share sheet's own preview may read it, too.
        app.startActivity(Intent.createChooser(send, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION))
    }

    fun draw(cover: Bitmap, title: String, artist: String): Bitmap {
        val out = backdrop(cover); val c = Canvas(out)
        val aspect = cover.width / cover.height.toFloat()
        val w = minOf(800f, 652f * aspect); val h = w / aspect; val x = EDGE; val y = (H - h) / 2
        val art = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG or Paint.DITHER_FLAG)
        c.drawRoundRect(x, y + 40, x + w, y + h + 40, 52f, 52f, shadowPaint(120f, android.graphics.Color.argb(120, 0, 0, 0).let { androidx.compose.ui.graphics.Color(it) }))
        val pic = if (cover.width > w * 2) shrink(cover, w.roundToInt(), h.roundToInt()) else cover
        art.shader = BitmapShader(pic, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP).apply { setLocalMatrix(Matrix().apply { setScale(w / pic.width, h / pic.height); postTranslate(x, y) }) }
        c.drawRoundRect(x, y, x + w, y + h, 52f, 52f, art)

        val left = x + w + GAP; val room = (W - EDGE - left).toInt()
        // Long names get smaller letters before they are cut.
        var size = 84f; var name = text(title, size, true, room, 9)
        while (size > 52 && (name.lineCount > (if (size > 68) 2 else if (size > 58) 3 else 4) || brokenWord(name))) { size -= 4; name = text(title, size, true, room, 9) }
        if (name.lineCount > 5) name = text(title, size, true, room, 5)
        val by = if (artist.isEmpty()) null else text(artist, 46f, false, room, 2)
        val gap = if (by == null) 0 else 30
        var top = (H - name.height - gap - (by?.height ?: 0)) / 2f
        for (l in listOfNotNull(name, by)) { c.save(); c.translate(left, top); l.draw(c); c.restore(); top += l.height + gap }
        return out
    }

    /** A Latin word that had to be split because the line is too narrow for it. */
    private fun brokenWord(l: StaticLayout): Boolean = (1 until l.lineCount).any { val i = l.getLineStart(it); val t = l.text; i in 1 until t.length && t[i - 1].code in 0x30..0x24f && t[i].code in 0x30..0x24f }

    private fun text(s: String, size: Float, bold: Boolean, width: Int, lines: Int): StaticLayout {
        val p = TextPaint(Paint.ANTI_ALIAS_FLAG or Paint.SUBPIXEL_TEXT_FLAG).apply { textSize = size; typeface = if (bold) Typeface.DEFAULT_BOLD else Typeface.DEFAULT; color = if (bold) 0xFFF6F3FF.toInt() else 0xC4F6F3FF.toInt(); textLocale = Locale.JAPANESE }
        return StaticLayout.Builder.obtain(s, 0, s.length, p, width).setAlignment(Layout.Alignment.ALIGN_NORMAL).setIncludePad(false).setLineSpacing(0f, 1.08f)
            .setMaxLines(lines).setEllipsize(TextUtils.TruncateAt.END).setBreakStrategy(LineBreaker.BREAK_STRATEGY_BALANCED).setHyphenationFrequency(Layout.HYPHENATION_FREQUENCY_NONE)
            .apply { if (Build.VERSION.SDK_INT >= 33) setLineBreakConfig(LineBreakConfig.Builder().setLineBreakStyle(LineBreakConfig.LINE_BREAK_STYLE_STRICT).setLineBreakWordStyle(LineBreakConfig.LINE_BREAK_WORD_STYLE_PHRASE).build()) }.build()
    }

    /** The cover out of focus, richer and darker than it is. Worked out in fractions and dithered, so that dark colours show no steps. */
    private fun backdrop(cover: Bitmap): Bitmap {
        val gw = 160; val gh = 90; val zoom = 1.36f
        val scale = max(gw * zoom / cover.width, gh * zoom / cover.height)
        val cw = (gw * zoom / scale).roundToInt().coerceIn(1, cover.width); val ch = (gh * zoom / scale).roundToInt().coerceIn(1, cover.height)
        val iw = (gw * zoom).roundToInt(); val ih = (gh * zoom).roundToInt()
        val px = IntArray(iw * ih); shrink(Bitmap.createBitmap(cover, (cover.width - cw) / 2, (cover.height - ch) / 2, cw, ch), iw, ih).getPixels(px, 0, iw, 0, 0, iw, ih)
        var a = FloatArray(iw * ih * 3) { val p = px[it / 3]; (p shr (16 - it % 3 * 8) and 255).toFloat() }
        val r = 28; val k = FloatArray(r + 1) { exp(-it * it / (2 * 9.5f * 9.5f)) }; val sum = k[0] + 2 * k.drop(1).sum(); for (i in k.indices) k[i] /= sum
        for (across in listOf(true, false)) { val b = FloatArray(a.size)
            for (y in 0 until ih) for (x in 0 until iw) for (ch3 in 0..2) { var v = 0f
                for (d in -r..r) { val sx = if (across) (x + d).coerceIn(0, iw - 1) else x; val sy = if (across) y else (y + d).coerceIn(0, ih - 1); v += a[(sy * iw + sx) * 3 + ch3] * k[if (d < 0) -d else d] }
                b[(y * iw + x) * 3 + ch3] = v }
            a = b }
        for (i in a.indices step 3) { val lum = .213f * a[i] + .715f * a[i + 1] + .072f * a[i + 2]; for (j in i..i + 2) a[j] = (lum + (a[j] - lum) * 1.9f).coerceIn(0f, 255f) * .8f }
        val ox = (iw - gw) / 2f; val oy = (ih - gh) / 2f; val line = IntArray(W); val out = Bitmap.createBitmap(W, H, Bitmap.Config.ARGB_8888)
        var seed = 1
        for (y in 0 until H) {
            val fy = oy + (y + .5f) / H * gh - .5f; val y0 = fy.toInt(); val ty = fy - y0
            for (x in 0 until W) {
                val fx = ox + (x + .5f) / W * gw - .5f; val x0 = fx.toInt(); val tx = fx - x0; val o = (y0 * iw + x0) * 3; val d = iw * 3
                val t = (y / H.toFloat() * .9f + x / W.toFloat() * .1f); val shade = if (t < .6f) .18f + t / .6f * .28f else .46f + (t - .6f) / .4f * .18f
                seed = seed * 1664525 + 1013904223; val noise = (seed ushr 16 and 255) / 256f
                var p = 0xFF
                for (q in 0..2) { val v = (a[o + q] * (1 - tx) + a[o + 3 + q] * tx) * (1 - ty) + (a[o + d + q] * (1 - tx) + a[o + d + 3 + q] * tx) * ty
                    p = p shl 8 or (v * (1 - shade) + (if (q == 2) 15 else 9) * shade + noise).toInt().coerceIn(0, 255) }
                line[x] = p
            }
            out.setPixels(line, 0, W, 0, y, W, 1)
        }
        return out
    }
}
