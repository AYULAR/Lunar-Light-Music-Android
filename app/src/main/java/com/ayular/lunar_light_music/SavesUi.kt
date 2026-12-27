package com.ayular.lunar_light_music

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

/** An arrow down to a line, and a tick over the same line. */
private val Down = icon("M11 4h2v8.2l3.1-3.1 1.4 1.4L12 16l-5.5-5.5 1.4-1.4 3.1 3.1V4ZM5 18h14v2H5v-2Z")
private val Here = icon("M9.8 15.4 4.9 10.5l1.4-1.4 3.5 3.5 7.9-7.9 1.4 1.4-9.3 9.3ZM5 18h14v2H5v-2Z")

/** What the sheet of a card offers; a list on the phone's own or an artist cannot be saved. */
fun saveActions(m: PlayerModel, nav: Browse, i: Item): List<Pair<String, () -> Unit>> {
    val s = m.saves ?: return emptyList()
    if (i.kind != "playlist" && i.kind != "album") return emptyList()
    s.find(i.kind, i.id)?.let { return savedActions(m, nav, it) }
    return listOf("オフラインに保存" to { m.toldSaving(i.title, null); nav.whole(i) { p -> if (p == null || p.sections.all { it.items.isEmpty() }) m.showToast(ToastInfo("保存できませんでした", i.title, null, false)) else s.keep(p, i.id, p.whole) } })
}
private fun savedActions(m: PlayerModel, nav: Browse, l: Saved): List<Pair<String, () -> Unit>> { val s = m.saves!!
    return buildList {
        if (l.ids.any { it in s.failed }) add("保存できなかった曲をもう一度" to { nav.whole(l.item) { p -> if (p?.local == false) s.keep(p, l.id, p.whole) }; Unit })
        add((if (s.got(l) < l.ids.size) "保存をやめる" else "オフライン保存を削除") to { s.drop(l); m.showToast(ToastInfo("オフライン保存を削除しました", l.item.title, null, false)) })
    }
}
/** The same for a song. One that is there because of its list goes with the list. */
fun saveActions(m: PlayerModel, t: Track): List<Pair<String, () -> Unit>> {
    val s = m.saves ?: return emptyList(); if (!t.remote) return emptyList()
    val own = s.find("song", t.id)
    return if (own != null) listOf("オフライン保存を削除" to { s.drop(own); m.showToast(ToastInfo("オフライン保存を削除しました", t.title, null, false)) })
        else if (s.inList(t.id)) emptyList() else listOf("オフラインに保存" to { s.keep(t); m.toldSaving(t.title, t) })
}

/** Beside "Shuffle" at the top of an album or playlist. It fills up while the songs come in. */
@Composable
fun SaveButton(m: PlayerModel, kind: String, id: String, page: Page?, touch: Touch, onSheet: (List<Pair<String, () -> Unit>>) -> Unit, nav: Browse) {
    val s = m.saves ?: return; val pal = LocalPalette.current; val accent = m.accent
    val l = s.find(kind, id); val all = l?.ids?.size ?: 0; val got = l?.let(s::got) ?: 0; val whole = l != null && got >= all
    val p by animateFloatAsState(if (touch.active == "save-list") .97f else 1f, tween(180, easing = EaseOut), label = "press")
    val share by animateFloatAsState(if (all == 0 || whole) 0f else got / all.toFloat(), tween(300, easing = EaseOut), label = "share")
    val text = if (l == null) "保存" else if (whole) "保存済み" else "$got / $all"
    // As wide as its longest label, so that nothing moves while it counts.
    Row(Modifier.graphicsLayer { scaleX = p; scaleY = p }.widthIn(min = 98.dp).height(36.dp).cssTap("save-list", touch, if (l == null) "オフラインに保存" else if (whole) "オフラインに保存済み" else "オフラインに保存中 $text", rememberTap {
        if (l != null) onSheet(savedActions(m, nav, l))
        else if (page != null) { s.keep(page, id, page.whole); m.toldSaving(page.title, null) }
    }).cssBox(99.dp, if (whole) accent.copy(alpha = .16f) else pal.glass, if (whole) accent.copy(alpha = .5f) else pal.line, white(.10f))
        .drawBehind { if (share > 0) clipRect(right = size.width * share) { drawRoundRect(accent.copy(alpha = .26f), cornerRadius = CornerRadius(size.height / 2), size = Size(size.width, size.height)) } }
        .padding(start = 12.dp + hair, end = 15.dp + hair), Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally), Alignment.CenterVertically) {
        Icon(if (whole) Here else Down, 15.dp, if (whole) pal.readable(accent) else pal.text); CssText(text, 12.5f, pal.text, tabular = l != null && !whole)
    }
}

/** A small tick in the row of a song that is there. */
@Composable
fun SavedMark(m: PlayerModel, i: Item, modifier: Modifier) { val s = m.saves ?: return; if (i.id in s.done) Icon(Here, 13.dp, LocalPalette.current.readable(m.accent), modifier.semantics { contentDescription = "保存済み ${i.title}" }) }

/** In the settings, below the cache. */
@Composable
fun SavedRows(m: PlayerModel, s: Saves, row: @Composable (String, Float, @Composable () -> Unit) -> Unit, toggle: @Composable (String, String) -> Unit, button: @Composable (String, () -> Unit) -> Unit) {
    val used by produceState(-1L, s.done, s.all) { value = withContext(Dispatchers.IO) { s.bytes() } }; var sure by remember { mutableStateOf(false) }
    row("オフライン保存", lineOf(16f)) { CssText((if (used < 0) "…" else "${(used / 1048576.0).roundToInt()} MB") + "（${s.done.size} 曲）" + if (s.trouble.isNotEmpty()) "　${s.trouble}" else "", 16f, LocalPalette.current.text) }
    toggle("Wi-Fiのときだけ保存する", "saveWifiOnly")
    if (s.all.isNotEmpty()) row("保存した曲", 32f) { button(if (sure) "本当に削除しますか？（もう一度タップ）" else "すべて削除") { if (!sure) sure = true else { sure = false; s.dropAll(); m.showToast(ToastInfo("オフライン保存をすべて削除しました", "", null, false)) } } }
}
