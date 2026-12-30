package com.ayular.lunar_light_music

import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Matrix
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.unit.Dp

/** The app's own 24x24 SVG shapes. */
class IconPart(val d: String, val stroke: Boolean = false, val evenOdd: Boolean = false, val tx: Float = 0f, val ty: Float = 0f, val scale: Float = 1f)

private fun circle(cx: Float, cy: Float, r: Float) = "M${cx - r} ${cy}a$r $r 0 1 0 ${2 * r} 0a$r $r 0 1 0 ${-2 * r} 0Z"
fun icon(d: String) = listOf(IconPart(d))

object Icons {
    val shuffle = icon("M10.59 9.17 5.41 4 4 5.41l5.17 5.17 1.42-1.41ZM14.5 4l2.04 2.04L4 18.59 5.41 20 17.96 7.46 20 9.5V4h-5.5Zm.33 9.41-1.41 1.41 3.13 3.13L14.5 20H20v-5.5l-2.04 2.04-3.13-3.13Z")
    val prev = icon("M6 5h2v14H6zM20 5v14L9.5 12z")
    val play = icon("M8 5v14l11-7z")
    val pause = icon("M7 5h3.5v14H7zM13.5 5H17v14h-3.5z")
    val next = icon("M16 5h2v14h-2zM4 5v14l10.5-7z")
    val repeat = icon("M7 7h10v3l4-4-4-4v3H5v6h2V7Zm10 10H7v-3l-4 4 4 4v-3h12v-6h-2v4Z")
    val like = icon("M12 21.35l-1.45-1.32C5.4 15.36 2 12.28 2 8.5 2 5.42 4.42 3 7.5 3c1.74 0 3.41.81 4.5 2.09C13.09 3.81 14.76 3 16.5 3 19.58 3 22 5.42 22 8.5c0 3.78-3.4 6.86-8.55 11.54L12 21.35z")
    val add = icon("M3 5h10v2H3V5Zm0 5h10v2H3v-2Zm0 5h6v2H3v-2Zm13.4-3.5h2.2v2.9h2.9v2.2h-2.9v2.9h-2.2v-2.9h-2.9v-2.2h2.9v-2.9Z")
    val queue = icon("M3 6h10v2H3V6Zm0 5h10v2H3v-2Zm0 5h6v2H3v-2Zm11.5-3.5v8l7-4-7-4Z")
    val lyrics = icon("M4 4h16a1 1 0 0 1 1 1v11a1 1 0 0 1-1 1H5l-3 3V5a1 1 0 0 1 1-1h1Zm2 4v2h12V8H6Zm0 4v2h8v-2H6Z")
    val more = icon(circle(5f, 12f, 2f) + circle(12f, 12f, 2f) + circle(19f, 12f, 2f))
    val pitch = listOf(
        IconPart("M12 3v10.55c-.59-.34-1.27-.55-2-.55-2.21 0-4 1.79-4 4s1.79 4 4 4 4-1.79 4-4V7h4V3h-6z", tx = -3f, ty = .5f, scale = .92f),
        IconPart("M18.2 2.2l2.3 2.9h-4.6zM18.2 12.6l2.3-2.9h-4.6zM17.5 5.1h1.4v4.7h-1.4z"),
    )
    val abLoop = listOf(
        IconPart("M6 8h11M14.5 5l3 3-3 3M18 16H7M9.5 13l-3 3 3 3", stroke = true),
        IconPart(circle(4f, 8f, 1.7f) + circle(20f, 16f, 1.7f)),
    )
    val sleep = icon("M12 2C6.5 2 2 6.5 2 12s4.5 10 10 10 10-4.5 10-10S17.5 2 12 2Zm4.2 14.2L11 13V7h1.5v5.2l4.5 2.7-.8 1.3Z")
    val share = icon("M18 16.08c-.76 0-1.45.31-1.96.82L8.91 12.7c.05-.23.09-.46.09-.7s-.04-.47-.09-.7l7.05-4.11c.54.5 1.24.81 2.04.81 1.66 0 3-1.34 3-3s-1.34-3-3-3-3 1.34-3 3c0 .24.04.47.09.7L8.04 9.81C7.5 9.31 6.8 9 6 9c-1.66 0-3 1.34-3 3s1.34 3 3 3c.8 0 1.5-.31 2.04-.81l7.12 4.16c-.05.21-.08.43-.08.65 0 1.61 1.34 2.92 3 2.92s3-1.31 3-3-1.34-3-3-3z")
    val card = listOf(IconPart("M4 6a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6ZM20 15l-4.5-4.5L7 19", stroke = true), IconPart(circle(8.5f, 9.5f, 1.5f)))
    val radio = listOf(IconPart("M8.1 15.9a5.5 5.5 0 0 1 0-7.8M15.9 8.1a5.5 5.5 0 0 1 0 7.8M5 19A9.9 9.9 0 0 1 5 5M19 5a9.9 9.9 0 0 1 0 14", stroke = true), IconPart(circle(12f, 12f, 2.1f)))
    val people = listOf(IconPart("M12.4 8.2a3.4 3.4 0 1 1-6.8 0a3.4 3.4 0 1 1 6.8 0M2.8 19.4c.3-3.6 2.8-5.6 6.2-5.6s5.9 2 6.2 5.6M15.7 5.2a3.2 3.2 0 0 1 0 6M17.7 14.4c2 .7 3.3 2.4 3.5 5", stroke = true))
    val close = icon("M6.4 5 12 10.6 17.6 5 19 6.4 13.4 12l5.6 5.6-1.4 1.4L12 13.4 6.4 19 5 17.6 10.6 12 5 6.4 6.4 5Z")
    val seekBack = icon("M11 18V6l-8.5 6 8.5 6Zm.5-6 8.5 6V6l-8.5 6Z")
    val seekAhead = icon("M4 18l8.5-6L4 6v12Zm9-12v12l8.5-6L13 6Z")
    val dots = icon(circle(12f, 5f, 2f) + circle(12f, 12f, 2f) + circle(12f, 19f, 2f))
    val device = listOf(IconPart("M8.2 2.8h7.6a2 2 0 0 1 2 2v14.4a2 2 0 0 1-2 2H8.2a2 2 0 0 1-2-2V4.8a2 2 0 0 1 2-2ZM10.6 18h2.8", stroke = true))
    val cloud = listOf(IconPart("M7 18.5a4.3 4.3 0 0 1-.6-8.55 5.8 5.8 0 0 1 11.2 1.1A3.75 3.75 0 0 1 17.2 18.5z", stroke = true))
    val handle = icon("M4 7h16v2H4V7Zm0 4h16v2H4v-2Zm0 4h16v2H4v-2Z")
    val home = icon("M12 3 2 12h3v8h6v-6h2v6h6v-8h3L12 3Z")
    val search = icon("M10.5 3a7.5 7.5 0 1 0 4.6 13.5l4.2 4.2 1.7-1.7-4.2-4.2A7.5 7.5 0 0 0 10.5 3Zm0 2.5a5 5 0 1 1 0 10 5 5 0 0 1 0-10Z")
    val library = listOf(IconPart("M3 5h5v15H3zM9.5 3h5v17h-5zM15.5 7h5v13h-5zM2 20.5h20V22H2zM3 8h5v1.6H3zM9.5 6h5v1.6h-5zM15.5 10h5v1.6h-5z", evenOdd = true))
    val history = icon("M13 3c-4.97 0-9 4.03-9 9H1l3.89 3.89.07.14L9 12H6c0-3.87 3.13-7 7-7s7 3.13 7 7-3.13 7-7 7c-1.93 0-3.68-.79-4.94-2.06l-1.42 1.42C8.27 19.99 10.51 21 13 21c4.97 0 9-4.03 9-9s-4.03-9-9-9zm-1 5v5l4.28 2.54.72-1.21-3.5-2.08V8H12z")
    val stats = icon("M5 19h3V11H5v8zm5.5 0h3V5h-3v14zM16 19h3v-5h-3v5z")
    val settings = icon("M19.14 12.94a7.5 7.5 0 0 0 0-1.88l2.03-1.58-1.93-3.34-2.4.96a7.5 7.5 0 0 0-1.63-.94L14.85 3.5H9.15l-.36 2.66a7.5 7.5 0 0 0-1.63.94l-2.4-.96L2.83 9.48l2.03 1.58a7.5 7.5 0 0 0 0 1.88l-2.03 1.58 1.93 3.34 2.4-.96c.49.4 1.04.73 1.63.94l.36 2.66h5.7l.36-2.66a7.5 7.5 0 0 0 1.63-.94l2.4.96 1.93-3.34-2.03-1.58ZM12 15.5A3.5 3.5 0 1 1 15.5 12 3.5 3.5 0 0 1 12 15.5Z")
    val phone = icon("M8 2h8a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2Zm0 3v12h8V5H8Zm3 13.6v1.4h2v-1.4h-2Z")
    val pc = icon("M4 4h16a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-6v2h3v2H7v-2h3v-2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2Zm0 2v9h16V6H4Z")
    val back = icon("M14.5 4.5 8 12l6.5 7.5v-15Z")
}

@Composable
fun Icon(parts: List<IconPart>, size: Dp, color: Color, modifier: Modifier = Modifier) = Spacer(
    modifier.size(size).drawWithCache {
        val s = this.size.width / 24f
        val shapes = parts.map { p ->
            val path = PathParser().parsePathString(p.d).toPath(Path())
            path.fillType = if (p.evenOdd) PathFillType.EvenOdd else PathFillType.NonZero
            path.transform(Matrix().apply { scale(s, s); translate(p.tx, p.ty); scale(p.scale, p.scale) })
            path to p.stroke
        }
        val stroke = Stroke(2f * s, cap = StrokeCap.Round, join = StrokeJoin.Round)
        onDrawBehind { for ((path, stroked) in shapes) if (stroked) drawPath(path, color, style = stroke) else drawPath(path, color) }
    }
)
