package com.ayular.lunar_light_music

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.view.View
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.TextView
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File

@RunWith(org.robolectric.RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w412dp-h915dp-420dpi")
class ShareWidgetTest {
    private val c: Context = ApplicationProvider.getApplicationContext()
    private fun art(n: String): Bitmap = c.assets.open("demo/$n.jpg").use { BitmapFactory.decodeStream(it) }
    private fun save(b: Bitmap, n: String) { val f = File(System.getProperty("shots")!!, "$n.png"); f.parentFile!!.mkdirs(); f.outputStream().use { b.compress(Bitmap.CompressFormat.PNG, 100, it) } }

    @Test fun cards() {
        val long = "Harbor Lights — 港の灯りが消えるまでの長い長い夜の話 (Extended Mix)"
        for ((n, a, t) in listOf(Triple("wide", "neon", "Neon Tide"), Triple("wide-cover", "harbor", "mosi mosi? (楽音) ／ダズビー COVER"), Triple("wide-long", "harbor", "$long $long"), Triple("square", "snow", "雪どけの朝に"), Triple("square-long", "paper", long))) {
            val b = ShareCard.draw(art(a), t, if (n == "wide-long") "Lunar Demo feat. 夜更かし楽団" else "夜更かし楽団")
            assertEquals(ShareCard.W, b.width); assertEquals(ShareCard.H, b.height); save(b, "card-$n")
        }
        // Covers of any shape and size.
        for ((w, h) in listOf(1 to 1, 60 to 400, 900 to 100)) ShareCard.draw(Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888), "", "")
    }

    private fun shown(f: PlayerWidget.Face, w: Float, h: Float, name: String): View {
        val v = PlayerWidget.views(c, f, w, h).apply(c, FrameLayout(c)); val d = c.resources.displayMetrics.density; val pw = (w * d).toInt(); val ph = (h * d).toInt()
        v.measure(View.MeasureSpec.makeMeasureSpec(pw, View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(ph, View.MeasureSpec.EXACTLY)); v.layout(0, 0, pw, ph)
        val b = Bitmap.createBitmap(pw, ph, Bitmap.Config.ARGB_8888); v.draw(Canvas(b)); save(b, "widget-$name"); return v
    }

    @Test fun widget() {
        val f = PlayerWidget.Face("mosi mosi? (楽音) ／ダズビー COVER", "ダズビー", true, PlayerWidget.fitted(art("harbor")))
        val v = shown(f, 344f, 158f, "tall"); assertEquals("一時停止", v.findViewById<View>(R.id.toggle).contentDescription); assertEquals(View.VISIBLE, v.findViewById<View>(R.id.next).visibility)
        assertTrue("buttons take touches", listOf(R.id.prev, R.id.toggle, R.id.next).all { v.findViewById<View>(it).hasOnClickListeners() })
        shown(f.copy(going = false, art = PlayerWidget.fitted(art("snow")), title = "雪どけの朝に"), 344f, 158f, "tall-square"); shown(f, 344f, 74f, "flat")
        assertEquals(View.GONE, shown(f, 160f, 158f, "narrow").findViewById<View>(R.id.next).visibility); shown(f, 160f, 74f, "tiny"); shown(f, 344f, 250f, "high")
        val e = shown(PlayerWidget.Face("", "", false, null), 344f, 158f, "empty"); assertEquals("Lunar Light Music", e.findViewById<TextView>(R.id.title).text); assertNotNull(e.findViewById<ImageView>(R.id.art).drawable)
    }

    @Test fun fits() { for ((w, h) in listOf(1280 to 720, 1200 to 1200, 100 to 900, 1600 to 400)) { val b = PlayerWidget.fitted(Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)); assertTrue(b.width <= 960 && b.height <= b.width * 9 / 16 + 1) } }
}
