package com.ayular.lunar_light_music

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import java.io.IOException
import org.json.JSONObject

/** A version of a song without its singing, and what a card says above it. */
class Backing(val track: Track, val label: String)
/** Other recordings of one song. `name` is empty when its title names none; `original` is null when it is the song itself (`isOriginal`) or not certain. */
class SameSong(val name: String, val original: Track?, val covers: List<Track>, val isOriginal: Boolean = false, val backings: List<Backing> = emptyList())
typealias SameSongs = suspend (Track) -> SameSong

fun remoteSameSongs(net: Net): SameSongs = { t ->
    val o = net.ask("same_song", "id" to t.id, "title" to t.title, "artist" to t.artist, "duration" to t.known("durationSecs").toDoubleOrNull())
    fun <T> list(key: String, f: (JSONObject) -> T) = o.optJSONArray(key).let { a -> List(a?.length() ?: 0) { f(a!!.getJSONObject(it)) } }
    SameSong(o.optString("name"), o.optJSONObject("original")?.let(::trackOf), list("covers", ::trackOf), o.optBoolean("isOriginal"), list("backings") { b ->
        Backing(trackOf(b), if (b.optBoolean("official")) "カラオケ・公式" else if (b.isNull("guide")) "カラオケ" else if (b.getBoolean("guide")) "カラオケ・ガイドあり" else "カラオケ・ガイドなし") })
}

const val COMPARE = "歌ってみたを聴き比べる"
fun PlayerModel.canCompare(t: Track?) = t?.remote == true && sameSongs != null

/** Plays it next to what is there, so that the queue stays. */
private fun PlayerModel.compare(t: Track) { if (queue.isEmpty()) play(t) else select(if (track?.id == t.id) track!! else queue.firstOrNull { it.id == t.id } ?: t) }

/** The wide tile under the player's other ones: the row of the song that plays has no menu. */
@Composable
fun CompareTile(touch: Touch, onTap: () -> Unit) {
    val pal = LocalPalette.current; val hover = touch.hovered == "menu-same"
    Box(Modifier.padding(top = 8.dp).size(244.dp, 44.dp).cssTap("menu-same", touch, COMPARE, rememberTap(onTap)).cssBox(12.dp, if (!hover) pal.glass else if (pal.light) ink(.07f) else white(.14f), pal.line, white(.10f)), Alignment.Center) { CssText(COMPARE, 13.5f, pal.text) }
}

/** The original of a song and others who sing it. Stays open, to go from one to the next. */
@Composable
fun CompareWindow(m: PlayerModel, t: Track, behind: GraphicsLayer, touch: Touch, onSearch: (String) -> Unit, onClose: () -> Unit) {
    val pal = LocalPalette.current
    var found by remember(t) { mutableStateOf<SameSong?>(null) }; var error by remember(t) { mutableStateOf("") }; var tries by remember(t) { mutableIntStateOf(0) }
    LaunchedEffect(t, tries) { error = ""; try { found = m.sameSongs!!(t) } catch (e: IOException) { error = e.message.orEmpty().ifEmpty { "不明なエラー" } } }
    Window("聴き比べ", behind, touch, onClose, scrolls = false) {
        val f = found
        CssText(if (f == null || f.name.isEmpty()) t.title else f.name, 13f, pal.sub, Modifier.padding(bottom = 6.dp))
        val note = if (error.isNotEmpty()) "読み込みに失敗しました: $error" else if (f == null) "探しています…" else if (f.original == null && f.covers.isEmpty() && f.backings.isEmpty()) "同じ曲と確かめられるものが見つかりませんでした" else ""
        if (note.isNotEmpty()) CssText(note, 13f, pal.sub, Modifier.padding(vertical = 14.dp), maxLines = 4)
        else if (f != null) LazyColumn(Modifier.fillMaxWidth().fillMaxHeight(.7f)) {
            if (f.backings.isNotEmpty()) item { Duo(m, t, f, touch) }
            else f.original?.let { o -> item { Head("原曲") }; item { CompareRow(m, o, "原曲", touch) } }
            if (f.covers.isNotEmpty()) { item { Head("ほかの歌ってみた") }; items(f.covers, { it.id }) { CompareRow(m, it, "歌ってみた", touch) } }
        }
        Buttons {
            if (error.isNotEmpty()) ModalButton("再試行", 0, m.accent, touch) { tries++ }
            if (f != null || error.isNotEmpty()) ModalButton("検索を開く", 0, m.accent, touch) { onSearch((f?.name.orEmpty().ifEmpty { t.title }) + " 歌ってみた") }
        }
    }
}

@Composable
private fun Head(text: String) = CssText(text, 12.5f, LocalPalette.current.sub, Modifier.padding(top = 10.dp, bottom = 6.dp), weight = 600)

/** Covers share the title, so there the singer comes first. */
@Composable
private fun CompareRow(m: PlayerModel, t: Track, kind: String, touch: Touch) {
    val pal = LocalPalette.current; val accent = m.accent; val key = "same-${t.id}"
    val current = m.track?.id == t.id; val active = touch.active == key
    Row(Modifier.fillMaxWidth().height(59.52.dp).cssTapScroll(key, touch, rememberTap { m.compare(t) }).semantics { contentDescription = "$kind ${t.title}" }
        .cssBox(13.dp, if (active) (if (pal.light) ink(.08f) else white(.09f)) else if (current) accent.copy(alpha = .16f) else Color.Transparent, if (current && !active) accent.copy(alpha = .45f) else Color.Transparent)
        .padding(horizontal = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        Art(t.id, t.art, 44.dp, 44.dp, 8.dp, bg = white(.08f))
        Column(Modifier.padding(horizontal = 10.dp).weight(1f)) {
            CssText(if (kind == "原曲") t.title else t.artist, 14.5f, if (current) pal.readable(accent) else pal.text, weight = 600)
            CssText(if (kind == "原曲") t.artist else t.title, 12.5f, pal.sub, Modifier.padding(top = 2.dp))
        }
        t.known("duration").let { if (it.isNotEmpty()) CssText(it, 11.5f, pal.sub) }
        Box(Modifier.padding(start = 10.dp).size(14.dp)) { if (current) NowBars(m.playing, accent, 0.dp, 14.dp) }
    }
}

private val NoVoice = icon("M19 11h-1.7c0 .74-.16 1.43-.43 2.05l1.23 1.23c.56-.98.9-2.09.9-3.28zm-4.02.17c0-.06.02-.11.02-.17V5c0-1.66-1.34-3-3-3S9 3.34 9 5v.18l5.98 5.99zM4.27 3L3 4.27l6.01 6.01V11c0 1.66 1.33 3 2.99 3 .22 0 .44-.03.65-.08l1.66 1.66c-.71.33-1.5.52-2.31.52-2.76 0-5.3-2.1-5.3-5.1H5c0 3.41 2.72 6.23 6 6.72V21h2v-3.28c.91-.13 1.77-.45 2.54-.9L19.73 21 21 19.73 4.27 3z")
private val Down = icon("M7.4 8.6 12 13.2l4.6-4.6L18 10l-6 6-6-6z")

/** The song with its singing and without, side by side; what else there is without it opens below. */
@Composable
private fun Duo(m: PlayerModel, t: Track, f: SameSong, touch: Touch) {
    var open by remember(f) { mutableStateOf(false) }
    // The one that plays stands on the card, also after it was picked elsewhere.
    var last by remember(f) { mutableStateOf(f.backings[0]) }
    val back = f.backings.firstOrNull { it.track.id == m.track?.id } ?: last
    LaunchedEffect(back) { last = back }
    Column(Modifier.fillMaxWidth()) {
        BoxWithConstraints(Modifier.fillMaxWidth().padding(top = 4.dp)) { val w = (maxWidth - 10.dp) / 2
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                val left = f.original ?: t; val known = f.original != null || f.isOriginal
                DuoCard(m, left, if (known) "原曲" else "この曲", left.title, false, w, touch)
                Box {
                    DuoCard(m, back.track, back.label, f.name, true, w, touch)
                    if (f.backings.size > 1) More(f.backings.size - 1, open, touch, Modifier.align(Alignment.TopEnd).padding(14.dp)) { open = !open }
                }
            }
        }
        AnimatedVisibility(open, enter = expandVertically(tween(240, easing = EaseOut)) + fadeIn(tween(240)), exit = shrinkVertically(tween(200, easing = EaseOut)) + fadeOut(tween(160))) {
            Column(Modifier.padding(top = 8.dp)) { for (b in f.backings) CompareRow(m, b.track, "カラオケ", touch) }
        }
    }
}

@Composable
private fun More(n: Int, open: Boolean, touch: Touch, modifier: Modifier, onTap: () -> Unit) {
    val turn by animateFloatAsState(if (open) 180f else 0f, tween(200), label = "more")
    Row(modifier.cssTapNear(8.dp, 10.dp, "duo-more", touch, "ほかのカラオケ", rememberTap(onTap)).cssBox(99.dp, rgba(10, 8, 18, .66f), white(.18f)).padding(start = 10.dp, end = 6.dp, top = 4.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        CssText("ほか${n}件", 11f, Color.White); Icon(Down, 14.dp, Color.White, Modifier.graphicsLayer { rotationZ = turn })
    }
}

@Composable
private fun DuoCard(m: PlayerModel, t: Track, label: String, title: String, voiceless: Boolean, width: Dp, touch: Touch) {
    val pal = LocalPalette.current; val accent = m.accent; val key = "duo-${t.id}"; val current = m.track?.id == t.id; val active = touch.active == key
    Box(Modifier.size(width, width * .8f + 78.dp).cssTapScroll(key, touch, rememberTap { m.compare(t) }).semantics { contentDescription = "${if (voiceless) "カラオケ" else label} ${t.title}" }) {
        Soft(t, Modifier.matchParentSize().clip(RoundedCornerShape(18.dp)), if (pal.light) white(if (active) .62f else .74f) else rgba(10, 9, 16, if (active) .54f else .66f))
        Column(Modifier.matchParentSize().cssBox(18.dp, Color.Transparent, if (current) pal.readable(accent).copy(alpha = .85f) else pal.line).padding(10.dp)) {
            Art(t.id, t.art, width - 20.dp, (width - 20.dp) * .84f, 12.dp, bg = white(.08f))
            Row(Modifier.padding(top = 8.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
                if (voiceless) Icon(NoVoice, 12.dp, pal.sub)
                CssText(label, 11.5f, pal.sub, Modifier.weight(1f)); if (current) NowBars(m.playing, pal.readable(accent), 0.dp, 14.dp)
            }
            // The accent is one of the colours behind it and would not stand out as letters.
            CssText(title, 14.5f, pal.text, Modifier.padding(top = 2.dp), weight = 600)
            CssText(t.artist, 12f, pal.sub, Modifier.padding(top = 1.dp))
        }
    }
}

/** The song's own colours, out of focus, under a veil that keeps words readable. */
@Composable
private fun Soft(t: Track, modifier: Modifier, veil: Color) {
    val pal = LocalPalette.current; val low = LocalLook.current.low
    var img by remember(t.id) { mutableStateOf<ImageBitmap?>(null) }
    LaunchedEffect(t.id, low) { if (!low) img = Thumbs.load(t.id, 24, t.art)?.let { soften(it) } }
    Box(modifier.drawWithContent { drawRect(pal.glass); drawContent(); if (img != null) drawRect(veil) }) { img?.let { Image(it, null, Modifier.matchParentSize(), contentScale = ContentScale.Crop) } }
}

/** So few points that three passes over their neighbours are nothing; stretched, they show no edges. */
internal fun soften(img: ImageBitmap): ImageBitmap {
    val b = img.asAndroidBitmap().copy(android.graphics.Bitmap.Config.ARGB_8888, true); val w = b.width; val h = b.height; val r = 4
    var a = IntArray(w * h).also { b.getPixels(it, 0, w, 0, 0, w, h) }
    repeat(3) { for (across in listOf(true, false)) { val from = a
        a = IntArray(w * h) { i -> val x = i % w; val y = i / w; var p = 0xFF
            for (shift in intArrayOf(16, 8, 0)) { var sum = 0
                for (d in -r..r) sum += from[if (across) y * w + (x + d).coerceIn(0, w - 1) else (y + d).coerceIn(0, h - 1) * w + x] shr shift and 255
                p = p shl 8 or sum / (2 * r + 1) }
            p } } }
    b.setPixels(a, 0, w, 0, 0, w, h); return b.asImageBitmap()
}
