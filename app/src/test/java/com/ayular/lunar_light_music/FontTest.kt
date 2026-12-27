package com.ayular.lunar_light_music
import org.junit.Test
import org.junit.runner.RunWith
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
@RunWith(AndroidJUnit4::class) @GraphicsMode(GraphicsMode.Mode.NATIVE) @Config(sdk = [35])
class FontTest { @Test fun lines() { val p = android.graphics.Paint().apply { textSize = 1000f }; val r = p.fontMetricsInt
    println("FONT $Japanese latin ${r.ascent} ${r.descent}")
    for (t in listOf("あ", "漢", "ア", "A")) { val j = android.graphics.Paint.FontMetricsInt(); p.getFontMetricsInt(t, 0, 1, 0, 1, false, j); println("FONT $t ${j.ascent} ${j.descent}") } } }
