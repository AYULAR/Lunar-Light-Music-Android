package com.ayular.lunar_light_music

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.PixelFormat
import android.graphics.PorterDuff
import android.graphics.Rect
import android.graphics.Shader
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue

/**
 * Shows what moves on a page at rest (the bars at the playing song, the mini player's progress) on small surfaces of
 * its own above the window. Drawn in the window, each step would make Android repaint all of the screen.
 */
@Stable
class BarsAbove(val host: ViewGroup?, val unseen: () -> Boolean, val covered: () -> Boolean, val bottom: () -> Float) {
    var down = false
    var touches by mutableIntStateOf(0)
    /** The page has not been touched for a while. */
    var kept = false
    private val all = mutableSetOf<BarsSurface>()

    private var stepped = 0L; private var waiting: (() -> Unit)? = null
    /** The bars have moved: what waited for them is painted now, so that the screen is put together once for both. */
    fun stepped() { stepped = System.nanoTime(); waiting?.let { waiting = null; it() } }
    /** Runs `f` with the next step of the bars if they are moving, else now. */
    fun withBars(f: () -> Unit) { if (System.nanoTime() - stepped < 100_000_000L) waiting = f else { waiting = null; f() } }

    fun touched(pressed: Boolean) { down = pressed; touches++; if (pressed) { kept = false; clear() } }
    fun clear() { waiting = null; all.forEach { it.away() } }
    fun add(onShown: (Boolean) -> Unit): BarsSurface? = host?.let { h -> BarsSurface(h.context, onShown).also { all.add(it); it.visibility = View.GONE; h.addView(it, ViewGroup.LayoutParams(1, 1)) } }
    fun remove(s: BarsSurface) { all.remove(s); s.away(); host?.removeView(s) }
}

class BarsSurface(context: Context, private val onShown: (Boolean) -> Unit) : SurfaceView(context), SurfaceHolder.Callback {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private var ready = false
    var shown = false; private set
    private val seen = Rect()
    private var tint = 0

    init { setZOrderOnTop(true); holder.setFormat(PixelFormat.TRANSLUCENT); holder.addCallback(this); importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO }
    override fun surfaceCreated(h: SurfaceHolder) {}
    override fun surfaceChanged(h: SurfaceHolder, format: Int, w: Int, hh: Int) { ready = w == seen.width() && hh == seen.height() }
    override fun surfaceDestroyed(h: SurfaceHolder) { ready = false; tell(false) }
    private fun tell(on: Boolean) { if (shown != on) { shown = on; onShown(on) } }

    fun away() { if (visibility != View.GONE) { visibility = View.GONE; ready = false }; tell(false) }

    /** Puts the surface over `area` of the window, in pixels. */
    fun place(area: Rect) {
        if (visibility == View.VISIBLE && seen == area) return
        if (area.isEmpty) { away(); return }
        val same = seen.width() == area.width() && seen.height() == area.height()
        seen.set(area); if (!same) ready = false
        layoutParams = layoutParams.apply { width = area.width(); height = area.height() }
        translationX = area.left.toFloat(); translationY = area.top.toFloat()
        visibility = View.VISIBLE
    }

    /** Paints the surface with the window's coordinates. False while it cannot be painted yet. */
    fun paint(draw: Canvas.() -> Unit): Boolean {
        if (!ready) return false
        val c: Canvas = try { holder.lockCanvas() } catch (_: IllegalStateException) { null } ?: return false
        try { c.drawColor(Color.TRANSPARENT, PorterDuff.Mode.CLEAR); c.translate(-seen.left.toFloat(), -seen.top.toFloat()); c.draw() } finally { holder.unlockCanvasAndPost(c) }
        tell(true); return true
    }

    /** Draws three bars of 3 dp, the first `lead` pixels from `left`, `high` parts of `tall` pixels high. */
    fun step(left: Float, top: Float, lead: Float, tall: Float, dp: Float, color: Int, high: FloatArray) = paint {
        if (tint != color || paint.shader == null) { tint = color; paint.shader = LinearGradient(0f, 0f, 0f, tall, color, Color.argb((Color.alpha(color) * .6f).toInt(), Color.red(color), Color.green(color), Color.blue(color)), Shader.TileMode.CLAMP) }
        translate(left, top); clipRect(0f, 0f, lead + 14 * dp, tall)
        for (i in 0..2) { save(); translate(lead + 5.5f * i * dp, (1 - high[i]) * tall); drawRoundRect(0f, 0f, 3 * dp, tall, 2 * dp, 2 * dp, paint); restore() }
    }
}
