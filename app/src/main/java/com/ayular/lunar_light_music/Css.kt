package com.ayular.lunar_light_music

import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.unit.Density
import android.graphics.BlurMaskFilter
import android.graphics.Path as APath
import android.graphics.RectF
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.CacheDrawScope
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.layout.FirstBaseline
import androidx.compose.ui.layout.layout
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextMotion
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import kotlin.math.floor
import kotlin.math.roundToInt

/* The current app is drawn by CSS. These are its timing curves, colours and box painting,
   so that every value can be carried over as it is. One CSS pixel is one dp. */

val EaseOut = CubicBezierEasing(.22f, 1f, .36f, 1f)
val EaseStandard = CubicBezierEasing(.4f, 0f, .2f, 1f)
val EaseCss = CubicBezierEasing(.25f, .1f, .25f, 1f)

fun rgba(r: Int, g: Int, b: Int, a: Float) = Color(r / 255f, g / 255f, b / 255f, a)
fun white(a: Float) = rgba(255, 255, 255, a)
fun ink(a: Float) = rgba(34, 30, 46, a)

data class Palette(val light: Boolean) {
    val text = if (light) Color(0xFF221E2E) else Color(0xFFF6F3FF)
    val sub = if (light) ink(.62f) else rgba(246, 243, 255, .62f)
    val line = if (light) ink(.14f) else white(.14f)
    val glass = if (light) ink(.05f) else white(.07f)
    val seekTrack = if (light) ink(.16f) else white(.16f)
    /** The same, and windows, in the light mode. */
    val flat = if (light) Color.White else Color(0xFF191827)
    /** Toasts, the more menu and the up-next notice. */
    val floating = if (light) rgba(252, 251, 255, .84f) else rgba(18, 16, 28, .86f)

    /** The cover's color for words: its hue, as bright or dark as needed to read it on the page (4.5 : 1). */
    fun readable(c: Color): Color = shade(c, if (light) Color(0xFFDFDBEA) else Color(0xFF241F33), !light)
    /** The same for a fill that carries white words. */
    fun underWhite(c: Color): Color = shade(c, Color.White, false)

    private fun shade(c: Color, against: Color, up: Boolean): Color {
        fun contrast(a: Color, b: Color): Float { val x = a.luminance() + .05f; val y = b.luminance() + .05f; return if (x > y) x / y else y / x }
        val to = if (up) Color.White else Color.Black; var t = 0f; var out = c.copy(alpha = 1f)
        while (contrast(out, against) < 4.5f && t < 1f) { t += .04f; out = Color(c.red + (to.red - c.red) * t, c.green + (to.green - c.green) * t, c.blue + (to.blue - c.blue) * t) }
        return out
    }
}

val LocalPalette = compositionLocalOf { Palette(false) }
val LocalAccent = compositionLocalOf { Color.White }

class Shadow(val dy: Dp, val blur: Dp, val color: Color)

/** Skia's mask blur takes a radius; CSS blur is twice the sigma. */
private fun maskRadius(sigma: Float) = ((sigma - .5f) / .57735f).coerceAtLeast(.01f)

fun DrawScope.shadowPaint(s: Shadow) = shadowPaint(s.blur.toPx(), s.color)
fun shadowPaint(blurPx: Float, color: Color) = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
    this.color = color.toArgb()
    if (blurPx > 0) maskFilter = BlurMaskFilter(maskRadius(blurPx / 2), BlurMaskFilter.Blur.NORMAL)
}

private fun edgePaint(c: Color) = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply { color = c.toArgb() }

/** background, border, inset 0 1px 0 highlight and outer shadows of one CSS box, in paint order. */
fun Modifier.cssBox(
    radius: Dp, bg: Color, border: Color = Color.Transparent, highlight: Color = Color.Transparent,
    shadows: List<Shadow> = emptyList(), borderWidth: Dp = 1.dp,
) = drawWithCache {
    val paint = cssBoxPainter(radius, bg, border, highlight, shadows, borderWidth)
    onDrawBehind { paint() }
}

fun CacheDrawScope.cssBoxPainter(
    radius: Dp, bg: Color, border: Color, highlight: Color, shadows: List<Shadow>, borderWidth: Dp = 1.dp,
): DrawScope.() -> Unit {
    val r = radius.toPx().coerceAtMost(size.minDimension / 2)
    val bw = if (border.alpha > 0) floor(borderWidth.toPx()).coerceAtLeast(1f) else 0f
    val innerR = (r - bw).coerceAtLeast(0f)
    // Between two rounded boxes: the graphics chip fills that by itself, a cut path is worked out by the processor in every picture.
    val whole = RectF(0f, 0f, size.width, size.height); val inside = RectF(bw, bw, size.width - bw, size.height - bw)
    val ring = if (bw > 0 && inside.width() > 0 && inside.height() > 0) edgePaint(border) else null
    // The highlight is only seen along the top, so below the corners both boxes may end alike.
    val under = RectF(bw, bw + 1.dp.toPx(), size.width - bw, size.height - bw); val tops = floatArrayOf(innerR, innerR, innerR, innerR, 0f, 0f, 0f, 0f)
    val shine = if (highlight.alpha > 0 && under.height() > innerR && under.width() > 0) edgePaint(highlight) else null
    // Listed first is painted on top, so go backwards.
    val outs = shadows.reversed().map { it.dy.toPx() to shadowPaint(it.blur.toPx(), it.color) }
    val clip = APath().apply { addRoundRect(0f, 0f, size.width, size.height, r, r, APath.Direction.CW) }
    return {
        if (outs.isNotEmpty()) drawIntoCanvas { c ->
            val n = c.nativeCanvas
            n.save()
            n.clipOutPath(clip)
            for ((dy, p) in outs) n.drawRoundRect(0f, dy, size.width, size.height + dy, r, r, p)
            n.restore()
        }
        if (bg.alpha > 0) drawRoundRect(bg, cornerRadius = CornerRadius(r))
        if (shine != null || ring != null) drawIntoCanvas { c ->
            if (shine != null) c.nativeCanvas.drawDoubleRoundRect(inside, tops, under, tops, shine)
            if (ring != null) c.nativeCanvas.drawDoubleRoundRect(whole, r, r, inside, innerR, innerR, ring)
        }
    }
}

/** A 1px CSS border: browsers cut it down to whole screen pixels. */
val hair: Dp @Composable get() = with(LocalDensity.current) { floor(1.dp.toPx()).coerceAtLeast(1f).toDp() }

/** CSS font pixels grow with the phone's text size, linearly, as in a WebView. */
/** Android thickens letters of a regular font from 600 on, a browser only above it; 599 still picks the same Latin font. */
fun cssWeight(w: Int) = if (w == 600) 599 else w
@Composable
fun cssSp(px: Float): TextUnit = with(LocalDensity.current) { (px * fontScale).dp.toSp() }

/** A browser still sets a last letter that is a fraction of a pixel too wide. */
private fun androidx.compose.ui.unit.Constraints.wider() = if (hasBoundedWidth) copy(minHeight = 0, maxWidth = maxWidth + 1) else copy(minHeight = 0)
private val roomy = Modifier.layout { m, c -> val p = m.measure(c.wider()); layout(p.width.coerceAtMost(c.maxWidth), p.height) { p.place(0, 0) } }

/** Height of a line that holds Japanese letters, from this phone's own fonts (Sony's differ from Noto's), as a browser counts it. */
object Japanese {
    private val m = android.graphics.Paint.FontMetricsInt().also { o ->
        val p = android.graphics.Paint().apply { textSize = 1000f; textLocale = java.util.Locale.JAPANESE }; p.getFontMetricsInt(o)
        if (android.os.Build.VERSION.SDK_INT >= 33) { val t = "\u3042\u6F22"; val j = android.graphics.Paint.FontMetricsInt(); p.getFontMetricsInt(t, 0, t.length, 0, t.length, false, j); o.ascent = minOf(o.ascent, j.ascent); o.descent = maxOf(o.descent, j.descent) }
        else { o.ascent = -1160; o.descent = 288 }
    }
    /** For tests, whose reference pictures were made with another font. */
    fun use(ascent: Int, descent: Int) { m.ascent = ascent; m.descent = descent }
    fun up(px: Float) = (px * -m.ascent / 1000f).roundToInt()
    fun down(px: Float) = (px * m.descent / 1000f).roundToInt()
    override fun toString() = "${m.ascent} ${m.descent}"
}

private val latin = android.graphics.Paint().apply { textSize = 1f }.fontMetrics
/** Height in dp of a line with `line-height: normal`; `like` tells which letters it holds. */
@Composable
fun lineOf(size: Float, like: String = "\u3042"): Float { val d = LocalDensity.current; val em = size * d.fontScale * d.density
    return (if (like.any { it >= '\u3000' }) Japanese.up(em) + Japanese.down(em) else (em * -latin.ascent).roundToInt() + (em * latin.descent).roundToInt()) / d.density }
/** Height in dp of a line with a sign that only some fallback font has. */
@Composable
fun signLine(size: Float, sign: String): Float { val d = LocalDensity.current; if (android.os.Build.VERSION.SDK_INT < 33) return lineOf(size, sign)
    return remember(size, sign, d) { val em = size * d.fontScale * d.density; val o = android.graphics.Paint.FontMetricsInt()
        android.graphics.Paint().apply { textSize = 1000f }.getFontMetricsInt(sign, 0, sign.length, 0, sign.length, false, o)
        (maxOf(em * -latin.ascent, em * -o.ascent / 1000f).roundToInt() + maxOf(em * latin.descent, em * o.descent / 1000f).roundToInt()) / d.density } }
/** The same as a CSS line-height, for texts of several lines. */
@Composable
fun ratioOf(size: Float) = lineOf(size) / (size * LocalDensity.current.fontScale)

@Composable
fun CssText(
    text: String, size: Float, color: Color, modifier: Modifier = Modifier, weight: Int = 400,
    spacing: Float = 0f, lineHeight: Float = 0f, maxLines: Int = 1, align: TextAlign = TextAlign.Unspecified,
    tabular: Boolean = false, glow: Color = Color.Unspecified, glowBlur: Float = 0f, cut: Boolean = false,
) {
    var lines = 1
    val roboto = remember { android.graphics.Paint().apply { textSize = 1f }.fontMetrics }
    val fs = LocalDensity.current.fontScale
    // Compose adds room around lines that hold Japanese glyphs; a CSS line-height does not.
    val asian = remember(text) { text.any { it >= '\u3000' } }
    val fixed = if (lineHeight <= 0) { if (maxLines > 1) roomy else if (!asian) Modifier else Modifier.layout { m, c ->
        // A browser rounds the height above and below the baseline; Compose rounds both up and adds one.
        val p = m.measure(c.copy(minHeight = 0)); val em = size * fs * density
        val up = Japanese.up(em); val h = up + Japanese.down(em)
        layout(p.width, h.coerceIn(c.minHeight, c.maxHeight).coerceAtLeast(if (lines > 1) p.height else 0)) { p.place(0, up - p[FirstBaseline]) }
    } } else Modifier.layout { m, c ->
        val p = m.measure(if (maxLines > 1) c.wider() else c.copy(minHeight = 0))
        val em = size * fs * density; val lh = em * lineHeight
        val h = (lh * lines).roundToInt().coerceIn(c.minHeight, c.maxHeight)
        val a = (em * -roboto.ascent).roundToInt(); val base = floor((lh - a - (em * roboto.descent).roundToInt()) / 2) + a
        layout(p.width.coerceAtMost(c.maxWidth), h) { p.place(0, (base - p[FirstBaseline]).roundToInt()) }
    }
    BasicText(
        text, modifier.then(fixed), onTextLayout = { lines = it.lineCount },
        style = TextStyle(
            color = color, fontSize = cssSp(size), fontWeight = FontWeight(cssWeight(weight)),
            letterSpacing = if (spacing != 0f) spacing.em else 0.em,
            lineHeight = if (lineHeight > 0) cssSp(size * lineHeight) else TextUnit.Unspecified,
            textAlign = align,
            shadow = if (glowBlur > 0) androidx.compose.ui.graphics.Shadow(glow, blurRadius = maskRadius(glowBlur / 2 * LocalDensity.current.density)) else null,
            fontFeatureSettings = if (tabular) "tnum" else null,
            // Letters at fractions of a pixel, as in a browser; the default rounds their widths.
            textMotion = TextMotion.Animated,
            platformStyle = PlatformTextStyle(includeFontPadding = false),
            lineHeightStyle = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None),
        ),
        maxLines = maxLines, softWrap = maxLines > 1, overflow = if (cut) TextOverflow.Clip else TextOverflow.Ellipsis,
    )
}

fun fmtTime(sec: Double): String {
    val s = if (sec.isFinite() && sec > 0) sec.toInt() else 0
    return "${s / 60}:${(s % 60).toString().padStart(2, '0')}"
}

/** Rows one under another like the browser's: fractions of a pixel add up instead of being rounded in every row. */
@Composable
fun ExactColumn(exact: Density.(measured: Int) -> Float, modifier: Modifier = Modifier, content: @Composable () -> Unit) =
    androidx.compose.ui.layout.Layout(content, modifier) { rows, c ->
        val placed = rows.map { it.measure(c.copy(minHeight = 0, maxHeight = androidx.compose.ui.unit.Constraints.Infinity)) }
        var y = 0f; val tops = FloatArray(placed.size) { i -> y.also { y += exact(placed[i].height) } }
        layout(c.maxWidth, kotlin.math.ceil(y - .01f).toInt()) { placed.forEachIndexed { i, p -> p.place(0, tops[i].roundToInt()) } }
    }
