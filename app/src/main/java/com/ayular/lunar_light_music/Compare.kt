package com.ayular.lunar_light_music

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import java.io.IOException

/** Other recordings of one song. `name` is empty when its title names none; `original` is null when it is the song itself or not certain. */
class SameSong(val name: String, val original: Track?, val covers: List<Track>)
typealias SameSongs = suspend (Track) -> SameSong

fun remoteSameSongs(net: Net): SameSongs = { t ->
    val o = net.ask("same_song", "id" to t.id, "title" to t.title, "artist" to t.artist, "duration" to t.known("durationSecs").toDoubleOrNull())
    val a = o.optJSONArray("covers")
    SameSong(o.optString("name"), o.optJSONObject("original")?.let(::trackOf), List(a?.length() ?: 0) { trackOf(a!!.getJSONObject(it)) })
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
        val note = if (error.isNotEmpty()) "読み込みに失敗しました: $error" else if (f == null) "探しています…" else if (f.original == null && f.covers.isEmpty()) "同じ曲と確かめられるものが見つかりませんでした" else ""
        if (note.isNotEmpty()) CssText(note, 13f, pal.sub, Modifier.padding(vertical = 14.dp), maxLines = 4)
        else if (f != null) LazyColumn(Modifier.fillMaxWidth().fillMaxHeight(.7f)) {
            f.original?.let { o -> item { Head("原曲") }; item { CompareRow(m, o, "原曲", touch) } }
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
