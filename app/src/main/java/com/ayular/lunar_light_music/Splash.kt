package com.ayular.lunar_light_music

import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.BlurEffect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.res.imageResource
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import kotlin.math.PI
import kotlin.math.cos

private val Out = CubicBezierEasing(.22f, 1f, .36f, 1f)
private val Ease = CubicBezierEasing(.25f, .1f, .25f, 1f)
/** Where an animation of `ms` that starts after `wait` stands at `t`. */
private fun part(t: Float, wait: Float, ms: Float) = ((t - wait) / ms).coerceIn(0f, 1f)

/** The moon out of the mist, as #splash in style.css: 1.55 s, or until it is touched. */
@Composable
fun Splash(light: Boolean, accent: Color, onGone: () -> Unit) {
    var t by remember { mutableFloatStateOf(0f) }; var leaves by remember { mutableFloatStateOf(-1f) }; var skip by remember { mutableStateOf(false) }
    val logo = ImageBitmap.imageResource(R.drawable.logo); val pal = LocalPalette.current
    LaunchedEffect(Unit) {
        val from = withFrameNanos { it }
        while (true) {
            t = withFrameNanos { (it - from) / 1e6f }
            if (leaves < 0 && (skip || t >= 1550f)) leaves = t
            if (leaves >= 0 && t - leaves >= 650f) break
        }
        onGone()
    }
    fun out() = if (leaves < 0) 0f else Ease.transform(part(t, leaves, 650f))
    Box(Modifier.fillMaxSize().graphicsLayer { alpha = 1 - out() }.pointerInput(Unit) { detectTapGestures { skip = true } }.drawBehind {
        drawRect(Brush.linearGradient(if (light) listOf(Color(0xFFF8F6FC), Color(0xFFEFEDF6), Color(0xFFE7E3F0)) else listOf(Color(0xFF17141F), Color(0xFF0D0C13), Color(0xFF090910)), Offset(size.width * .3f, 0f), Offset(size.width * .7f, size.height)))
        drawRect(Brush.radialGradient(0f to accent.copy(alpha = if (light) .18f else .14f), .65f to accent.copy(alpha = 0f), center = Offset(size.width / 2, size.height * .4f), radius = size.height * .45f))
    }, Alignment.Center) {
        Column(Modifier.graphicsLayer { val o = out(); translationY = -10.dp.toPx() * o; scaleX = 1 - .015f * o; scaleY = scaleX }, Arrangement.spacedBy(16.dp), Alignment.CenterHorizontally) {
            Spacer(Modifier.size(124.dp).graphicsLayer {
                val p = Out.transform(part(t, 0f, 950f)); alpha = (p / .55f).coerceAtMost(1f); translationY = 10.dp.toPx() * (1 - p); scaleX = .94f + .06f * p; scaleY = scaleX
                val blur = 8.dp.toPx() * (1 - p); renderEffect = if (blur > .5f) BlurEffect(blur, blur) else null; compositingStrategy = CompositingStrategy.Offscreen
            }.drawBehind {
                val to = IntSize(size.width.toInt(), size.height.toInt())
                drawImage(logo, dstSize = to)
                // The glint runs over the logo only.
                val g = Out.transform(part(t, 1000f, 1150f)); val w = size.width * 2.6f; val x = -(w - size.width) * (2.2f - 3.4f * g)
                drawRect(Brush.linearGradient(.42f to Color.Transparent, .5f to Color.White.copy(alpha = .55f), .58f to Color.Transparent, start = Offset(x, size.height * .1f), end = Offset(x + w, size.height * .9f)), blendMode = BlendMode.SrcAtop)
            })
            Box(Modifier.graphicsLayer { alpha = Ease.transform(part(t, 800f, 800f)) }) { CssText("MUSIC", 11f, pal.sub, Modifier.padding(start = 6.8.dp), spacing = .62f) }
            Spacer(Modifier.size(31.dp, 15.dp).graphicsLayer { alpha = Ease.transform(part(t, 700f, 500f)) }.drawBehind {
                for (i in 0 until 5) {
                    val at = ((t - WAITS[i]).coerceAtLeast(0f) % LASTS[i]) / LASTS[i]
                    val up = if (at < .45f) at / .45f else (1 - at) / .55f; val h = size.height * (.26f + .74f * (1 - cos(PI.toFloat() * up)) / 2)
                    drawRoundRect(Brush.verticalGradient(listOf(accent, accent.copy(alpha = .45f)), size.height - h, size.height), Offset(i * 7.dp.toPx(), size.height - h), Size(3.dp.toPx(), h), CornerRadius(2.dp.toPx()))
                }
            })
        }
    }
}
private val LASTS = floatArrayOf(820f, 1020f, 740f, 950f, 1100f)
private val WAITS = floatArrayOf(0f, 100f, 50f, 160f, 80f)
