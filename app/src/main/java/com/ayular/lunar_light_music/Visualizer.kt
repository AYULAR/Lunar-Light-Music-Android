package com.ayular.lunar_light_music

import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Shader
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.random.Random

data class VizSettings(
    val on: Boolean = true, val gaming: Boolean = false, /** Its own colour instead of the accent. */ val color: Int? = null,
    val wave: Boolean = false, val fps: Int = 20, val intensity: Float = .8f, val sensitivity: Float = 1.15f, val response: Float = 65f,
    val contrast: Float = 1.15f, val ceiling: Float = 1f, val barHeight: Float = .26f, val barWidth: Float = .66f, val barCount: Int = 32,
)

/** Port of modules/visualizer.js as it behaves on phones: same physics, same pacing, same shapes. */
/** How many pieces a wave is drawn in; a piece is about as wide as four dp. */
private const val COLUMNS = 120

class Visualizer(private val scope: CoroutineScope, private val tap: PcmTap, private val speed: () -> Float) {
    private var chosen by androidx.compose.runtime.mutableStateOf(VizSettings())
    var settings: VizSettings
        get() = chosen
        set(v) { chosen = v; paletteKey = null; waveKey = null; sync() }
    var onFrame: (Double) -> Unit = {}

    /** Read while drawing only: a new frame never recomposes anything. */
    var frame by mutableIntStateOf(0); private set
    var bass by mutableFloatStateOf(0f); private set
    var glowing by mutableIntStateOf(0); private set

    private class Sample(val bands: FloatArray, val at: Double)
    private var s0: Sample? = null
    private var s1: Sample? = null
    private var playing = false
    private var decaying = false
    private var shown = false
    private var closing = false
    private var loop: Job? = null
    private var feed: Job? = null
    val isRunning get() = loop != null

    private var targetBass = 0f
    private var targetLevel = 0f
    private var curBass = 0f
    private var curLevel = 0f
    private val current = FloatArray(BANDS)
    private val spatial = FloatArray(BANDS)
    private val mem = FloatArray(BANDS)
    private val peak = FloatArray(BANDS)
    private val fall = FloatArray(BANDS)
    private val prevOut = FloatArray(BANDS)
    private var autosens = 1f
    private var sensInit = true
    private var presence = 0f
    private var settledPeak = 0f
    private var lastDrawAt = 0.0
    private var drawnAt = 0.0
    private var blank = true

    private fun now() = System.nanoTime() / 1e6

    fun setPlaying(on: Boolean) {
        if (on == playing) return
        playing = on
        s0 = null; s1 = null
        if (on) { decaying = false; fall.fill(0f) } else decaying = shown
        sync()
    }

    /** `shown`: the player is open and the app is on screen. */
    fun setShown(on: Boolean, isClosing: Boolean = false) { shown = on; closing = isClosing; sync() }

    /** Under an open sheet it stands still, as it was. */
    var covered = false
        set(v) { if (field != v) { field = v; sync() } }

    private fun sync() {
        if (covered && shown) { stop(); return }
        val active = shown && chosen.on && (playing || decaying)
        if (!active) { decaying = false; stop(); clear(); return }
        if (loop == null) loop = scope.launch { run() }
        if (playing && !closing) { if (feed == null) feed = scope.launch(Dispatchers.Default) { listen() } } else { feed?.cancel(); feed = null }
    }

    private fun stop() { loop?.cancel(); loop = null; feed?.cancel(); feed = null }

    private fun clear() {
        for (a in arrayOf(current, spatial, mem, peak, fall, prevOut)) a.fill(0f)
        s0 = null; s1 = null
        targetBass = 0f; targetLevel = 0f; curBass = 0f; curLevel = 0f; presence = 0f
        bass = 0f; glowing = 0; blank = true; frame++
    }

    /** The backend sends levels about 30 times a second. */
    private suspend fun listen() {
        val analyzer = BandAnalyzer()
        val pcm = FloatArray(512)
        while (true) {
            if (tap.window(pcm, speed())) {
                val s = Sample(analyzer.bands(pcm), now())
                scope.launch { if (playing) { s0 = s1; s1 = s } }
            }
            delay(33)
        }
    }

    private suspend fun run() {
        lastDrawAt = 0.0
        var lastT = 0.0
        while (true) {
            // Sleep through the skipped frames instead of waking up for each one.
            if (lastDrawAt > 0) delay(max(0.0, 1000.0 / settings.fps - 12 - (now() - lastDrawAt)).toLong())
            withFrameNanos { }
            val t = now()
            if (lastDrawAt > 0 && t - lastDrawAt < 1000.0 / settings.fps - 5) continue
            lastDrawAt = t
            val dt = (if (lastT > 0) t - lastT else 16.667).coerceIn(8.0, 120.0)
            lastT = t
            val k = (1 - exp(-dt / 90)).toFloat()
            curBass += (targetBass - curBass) * k
            curLevel += (targetLevel - curLevel) * k
            bass = curBass
            glowing = if (curBass > .001f || curLevel > .001f) 1 else 0
            if (closing) continue
            onFrame(t)
            // Levels always advance in ~60fps steps, so drawing less often changes how smooth
            // the motion is but not how fast the bars rise and fall.
            val steps = max(1, (dt / 16.667).roundToInt())
            for (i in steps - 1 downTo 0) settledPeak = step(dt / steps, t - i * (dt / steps))
            presence += ((if (playing) 1f else 0f) - presence) * (1 - exp(-dt / 260)).toFloat()
            moveParticles(dt / 1000)
            drawnAt = t; blank = false; frame++
            val settled = decaying && settledPeak < .003f && (if (settings.wave) presence < .01f else curLevel < .003f)
            if (settled) { decaying = false; loop = null; clear(); return }
        }
    }

    /** Advances the band levels by dt and returns the highest one. */
    private fun step(dt: Double, now: Double): Float {
        val set = settings
        val fps = (1000 / dt).coerceIn(20.0, 120.0)
        val mod = (66 / fps).coerceIn(.5, 2.2)
        val nr = .77f
        val gravity = (mod.pow(2.5) * 2 / nr * (.6 + 1.2 * set.response / 100)).toFloat()
        val integral = mod.pow(.1).toFloat()
        val clip = (.75f + .35f * set.sensitivity) * set.ceiling
        val b = s1
        val a = s0 ?: b
        val fresh = playing && b != null && now - b.at < 400
        val t = if (b == null || a == null) 1f else ((now - b.at) / max(8.0, b.at - a.at)).coerceIn(0.0, 1.0).toFloat()
        var top = 0f
        if (fresh) for (v in b!!.bands) if (v > top) top = v
        val signal = fresh && top > .0005f
        var over = false
        var bassSum = 0f; var levelSum = 0f; var highest = 0f
        for (i in 0 until BANDS) {
            val raw = if (fresh) max(0f, a!!.bands[i] + (b!!.bands[i] - a.bands[i]) * t) else 0f
            val scaled = raw.pow(set.contrast) * autosens
            var out: Float
            if (scaled < prevOut[i]) {
                out = max(0f, peak[i] * (1 - fall[i] * fall[i] * gravity))
                fall[i] += (.028 * (dt / 16.667)).toFloat()
            } else { peak[i] = scaled; fall[i] = 0f; out = scaled }
            prevOut[i] = out
            out += mem[i] * nr / integral
            mem[i] = out
            if (out > clip) over = true
            val c = min(set.ceiling, out)
            current[i] = c
            if (c > highest) highest = c
            levelSum += c
            if (i < 4) bassSum += c
        }
        if (signal) {
            autosens *= if (over) (1 - .02 * mod).toFloat() else (1 + (if (sensInit) .06 else .001) * mod).toFloat()
            if (over) sensInit = false
        }
        autosens = autosens.coerceIn(.02f, 12f)
        for (i in 0 until BANDS) spatial[i] = .18f * current[max(0, i - 1)] + .64f * current[i] + .18f * current[min(BANDS - 1, i + 1)]
        targetBass = min(1f, bassSum / 4)
        targetLevel = min(1f, levelSum / BANDS)
        return highest
    }

    // ---- drawing, in the page's half-size units ----

    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val floorPaint = Paint()
    private val dust = Paint(Paint.ANTI_ALIAS_FLAG)
    private var paletteKey: Any? = null
    private var waveKey: Any? = null
    private var waveTints = IntArray(3)
    private val wavePaint = Paint()
    private var mesh = FloatArray(0)
    private var tint = IntArray(0)
    private val meshOrder = ShortArray(COLUMNS * 4 * 6).also { o ->
        var p = 0
        for (k in 0 until COLUMNS) for (j in 0 until 4) { val a = k * 5 + j; for (z in intArrayOf(a, a + 1, a + 5, a + 1, a + 6, a + 5)) o[p++] = z.toShort() }
    }
    /** The gradient of a wave from top to bottom: 1, .7 and .25 at 0, .7 and 1. */
    private fun fade(at: Float) = if (at <= .7f) 1 - at / .7f * .3f else .7f - (at - .7f) / .3f * .45f

    private class Dust(var fx: Float, var y: Float, val r: Float, val s: Float, val ph: Float)
    private var particles = emptyList<Dust>()
    private var unitH = 0

    private fun moveParticles(sec: Double) {
        if (settings.wave) return
        val boost = 1 + curBass * 1.4f
        for (p in particles) {
            if (playing || curLevel > .02f) p.y -= (p.s * boost * sec).toFloat()
            if (p.y < -4) { p.y = unitH + 4f; p.fx = Random.nextFloat() }
        }
    }

    /** Paints the whole screen area; cssW and cssH are its size in dp. */
    fun draw(canvas: Canvas, cssW: Float, cssH: Float, density: Float, accent: Int, light: Boolean) {
        if (blank) return
        // The rainbow takes a new colour every 120 ms.
        val rgb = if (settings.gaming) hslToRgb((floor(drawnAt / 120) * 120 * .045 % 360).toFloat(), .85f, .6f) else settings.color ?: accent
        canvas.save()
        if (settings.wave) {
            val top = (cssH * .72f).roundToInt()
            val h = cssH.roundToInt() - top
            val uw = (cssW * .5f).roundToInt(); val uh = (h * .5f).roundToInt()
            canvas.translate(0f, top * density)
            canvas.scale(cssW * density / uw, h * density / uh)
            canvas.clipRect(0f, 0f, uw.toFloat(), uh.toFloat())
            drawWave(canvas, uw.toFloat(), uh.toFloat(), rgb, 1.15f * settings.intensity, h * density / uh)
        } else {
            val uw = (cssW * .5f).roundToInt(); val uh = (cssH * .5f).roundToInt()
            unitH = uh
            canvas.scale(cssW * density / uw, cssH * density / uh)
            drawBars(canvas, uw.toFloat(), uh.toFloat(), rgb, light, (if (light) .46f else .34f) * settings.intensity)
        }
        canvas.restore()
    }

    private fun drawBars(c: Canvas, w: Float, h: Float, rgb: Int, light: Boolean, alpha: Float) {
        val maxH = h * settings.barHeight
        val floorH = (h * .18f).roundToInt().toFloat()
        val key = listOf(w, h, rgb, light)
        if (paletteKey != key) {
            paletteKey = key
            val (hue, sat, lum) = rgbToHsl(rgb)
            val game = settings.gaming
            val bot = if (game) hslToRgb(hue, 1f, .5f) else hslToRgb(hue, (sat * 1.25f).coerceIn(.48f, 1f), if (light) max(.32f, lum * .52f) else lum * .55f)
            val mid = if (game) hslToRgb(hue + 45, 1f, .55f) else hslToRgb(hue, (sat * 1.15f).coerceIn(.42f, 1f), if (light) min(.62f, lum * .95f) else min(.72f, lum * 1.05f))
            val top = if (game) hslToRgb(hue + 90, 1f, .68f) else hslToRgb(hue + 38, sat.coerceIn(.4f, 1f), if (light) min(.76f, lum + .14f) else min(.84f, lum + .24f))
            fill.shader = LinearGradient(0f, h, 0f, h - maxH,
                intArrayOf(argb(bot, if (game) .95f else if (light) .82f else .90f), argb(mid, if (game) .78f else if (light) .58f else .62f), argb(top, if (game) .58f else if (light) .42f else .46f)),
                floatArrayOf(0f, .55f, 1f), Shader.TileMode.CLAMP)
            floorPaint.shader = LinearGradient(0f, h, 0f, h - floorH,
                intArrayOf(argb(rgb, if (light) .26f else .30f), argb(rgb, if (light) .09f else .11f), argb(rgb, 0f)),
                floatArrayOf(0f, .55f, 1f), Shader.TileMode.CLAMP)
            dust.color = rgb or (0xFF shl 24)
        }
        val fade = if (decaying) min(1f, settledPeak * 4) else 1f
        floorPaint.alpha = (255 * alpha * min(.65f, fade * (.16f + curBass * .45f))).roundToInt()
        c.drawRect(0f, h - floorH, w, h, floorPaint)

        fill.alpha = (255 * alpha).roundToInt()
        val bars = settings.barCount
        val slot = w / bars
        val bw = max(2f, slot * settings.barWidth)
        val radius = min(bw * .16f, 2f)
        val idle = 1 - curLevel
        for (i in 0 until bars) {
            val breathe = if (playing) .016f + .011f * sin(drawnAt * .0011 + i * .42).toFloat() else 0f
            val pos = i / max(1f, bars - 1f) * (BANDS - 1)
            val lo = pos.toInt()
            val v = min(settings.ceiling, max(0f, spatial[lo] + (spatial[min(BANDS - 1, lo + 1)] - spatial[lo]) * (pos - lo)) + breathe * idle)
            val bh = if (decaying) v * maxH else max(2f, v * maxH)
            if (bh < .5f) continue
            val x = i * slot + (slot - bw) / 2
            c.drawRoundRect(x, h - bh, x + bw, h + bw, radius, radius, fill)
        }

        if (particles.isEmpty()) particles = List(24) { Dust(Random.nextFloat(), Random.nextFloat() * h, .7f + Random.nextFloat() * 1.3f, 5 + Random.nextFloat() * 13, Random.nextFloat() * 2 * PI.toFloat()) }
        if (fade <= .02f) return
        val sec = drawnAt / 1000
        for (p in particles) {
            val tw = .35f + .65f * (.5f + .5f * sin(sec * .9 + p.ph).toFloat())
            dust.alpha = (255 * alpha * .22f * tw * fade).roundToInt()
            c.drawCircle(p.fx * w + sin(sec * .4 + p.ph).toFloat() * 6, p.y, p.r, dust)
        }
    }

    private class Layer(val lo: Int, val hi: Int, val base: Float, val amp: Float, val alpha: Float, val hue: Float, val speed: Double)
    private val layers = arrayOf(
        Layer(26, 47, .31f, .46f, .20f, 34f, .00042),
        Layer(9, 25, .24f, .42f, .30f, 17f, -.00055),
        Layer(0, 8, .16f, .38f, .46f, 0f, .0007),
    )
    private val waveY = FloatArray(13)
    private val waveV = FloatArray(13)

    private fun drawWave(c: Canvas, w: Float, h: Float, rgb: Int, alpha: Float, perUnit: Float) {
        val key = listOf(w, h, rgb)
        if (waveKey != key) {
            waveKey = key
            val (hue, sat, lum) = rgbToHsl(rgb)
            waveTints = IntArray(3) { i -> if (layers[i].hue != 0f) hslToRgb(hue + layers[i].hue, sat, lum) else rgb }
        }
        val scale = min(1.5f, settings.barHeight / .26f)
        val n = waveY.size
        val step = w / (n - 1)
        for (l in layers.indices) {
            val layer = layers[l]
            for (i in 0 until n) {
                val pos = layer.lo + abs(i / (n - 1f) - .5f) * 2 * (layer.hi - layer.lo)
                val lo = floor(pos).toInt()
                waveV[i] = spatial[lo] + (spatial[min(BANDS - 1, lo + 1)] - spatial[lo]) * (pos - lo)
            }
            for (i in 0 until n) {
                val d = abs(i / (n - 1f) - .5f) * 2
                val v = .5f * waveV[i] + .25f * (waveV[max(0, i - 1)] + waveV[min(n - 1, i + 1)])
                val swell = .045f * sin(drawnAt * layer.speed + i * .85 + l * 2.1).toFloat()
                val lift = layer.base + swell + layer.amp * min(1f, v) * (.4f + .6f * cos(d * PI / 2).toFloat()) * scale
                waveY[i] = h - min(.97f, lift * presence) * h
            }
            // Triangles instead of a path: a path is painted by the processor and sent to the graphics chip again for every frame.
            if (mesh.size != (COLUMNS + 1) * 10) { mesh = FloatArray((COLUMNS + 1) * 10); tint = IntArray((COLUMNS + 1) * 5) }
            var v = 0; var q = 0
            val shades = waveTints[l]; val edge = .5f / perUnit
            val op = min(1f, alpha)
            for (k in 0..COLUMNS) {
                val i = min(n - 2, k * (n - 1) / COLUMNS); val t = k * (n - 1f) / COLUMNS - i
                val before = waveY[max(0, i - 1)]; val y0 = waveY[i]; val y3 = waveY[i + 1]; val after = waveY[min(n - 1, i + 2)]
                val y1 = y0 + (y3 - before) / 6; val y2 = y3 - (after - y0) / 6; val u = 1 - t
                val y = u * u * u * y0 + 3 * u * u * t * y1 + 3 * u * t * t * y2 + t * t * t * y3
                val slope = 3 * (u * u * (y1 - y0) + 2 * u * t * (y2 - y1) + t * t * (y3 - y2)) / step
                val e = edge * kotlin.math.sqrt(1 + slope * slope)
                val x = w * k / COLUMNS; val seven = max(y + e, h * .7f)
                // From the soft edge down: clear, full, the two stops of the gradient, the bottom.
                for (j in 0 until 5) {
                    val yy = when (j) { 0 -> y - e; 1 -> y + e; 2 -> (y + e + seven) / 2; 3 -> seven; else -> h }
                    mesh[v++] = x; mesh[v++] = yy
                    tint[q++] = if (j == 0) shades and 0xFFFFFF else argb(shades and 0xFFFFFF, op * layer.alpha * fade(yy / h))
                }
            }
            wavePaint.shader = null
            c.drawVertices(Canvas.VertexMode.TRIANGLES, mesh.size, mesh, 0, null, 0, tint, 0, meshOrder, 0, meshOrder.size, wavePaint)
        }
    }
}

private fun argb(rgb: Int, a: Float) = ((a * 255).roundToInt() shl 24) or (rgb and 0xFFFFFF)

fun rgbToHsl(rgb: Int): Triple<Float, Float, Float> {
    val r = (rgb shr 16 and 255) / 255f; val g = (rgb shr 8 and 255) / 255f; val b = (rgb and 255) / 255f
    val hi = max(r, max(g, b)); val lo = min(r, min(g, b)); val d = hi - lo; val l = (hi + lo) / 2
    if (d == 0f) return Triple(0f, 0f, l)
    val h = when (hi) { r -> (g - b) / d + (if (g < b) 6 else 0); g -> (b - r) / d + 2; else -> (r - g) / d + 4 }
    return Triple(h * 60, if (l > .5f) d / (2 - hi - lo) else d / (hi + lo), l)
}

fun hslToRgb(hue: Float, s: Float, l: Float): Int {
    val h = ((hue % 360 + 360) % 360) / 360
    val q = if (l < .5f) l * (1 + s) else l + s - l * s
    val p = 2 * l - q
    fun f(x: Float): Int {
        val t = if (x < 0) x + 1 else if (x > 1) x - 1 else x
        val v = when { t < 1 / 6f -> p + (q - p) * 6 * t; t < .5f -> q; t < 2 / 3f -> p + (q - p) * (2 / 3f - t) * 6; else -> p }
        return (v * 255).roundToInt().coerceIn(0, 255)
    }
    return (f(h + 1 / 3f) shl 16) or (f(h) shl 8) or f(h - 1 / 3f)
}
