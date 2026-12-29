package com.ayular.lunar_light_music

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.layout.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import java.io.IOException

/*
 * Songs made with AI and artists someone does not want to hear. They are passed over where songs come up by
 * themselves; what was chosen by hand plays as ever. Whether a song was made with AI is only what YouTube Music
 * says of it, and nothing waits for that answer.
 */

/** Whether the songs of this list come from YouTube Music and not from someone's choice: what follows a single song, a radio or a mix. Its editors' playlists begin alike. */
fun automatic(list: String) = bare(list).let { it.isEmpty() || it.startsWith("RD") && !it.startsWith("RDCLAK") }

/** Whether this artist is one of those named in "A, B". */
fun isBy(names: String, artist: String) = ", ${names.trim()}, ".contains(", ${artist.trim()}, ", true)

/** The first of the artists named in "A, B". */
fun firstArtist(names: String) = names.substringBefore(", ").trim()

/** A song taken out of the queue, and the one it stood behind. */
class Passed(val track: Track, val after: Track?)

class Pass(private val m: PlayerModel) {
    /** What YouTube Music said, as far as it was asked. */
    private val ai = mutableStateMapOf<String, Boolean>()
    private val asking = HashSet<String>()
    val out = mutableStateListOf<Passed>()

    private val how get() = m.set.text("aiSongs")
    fun over(t: Track) = t.id !in m.set.list<String>("keptSongs") && (how != "play" && ai[t.id] == true || m.set.list<String>("passedArtists").any { isBy(t.artist, it) })
    /** Whether home and the search leave songs out. */
    val hides get() = how == "hide"
    fun shown(l: List<Item>) = if (!hides) l else l.filter { it.track.let { t -> t == null || !over(t) } }

    /** Takes out what is to be passed over and asks about the songs ahead. True when the queue is another one now. */
    fun settle(): Boolean {
        val q = m.queue; var changed = false
        // First what may come back, as after a change of the settings.
        for (p in out.filter { !over(it.track) }) { putBack(p); changed = true }
        val now = q.indexOf(m.track); val round = m.shuffle || m.repeat == Repeat.All
        for (i in q.indices.reversed()) { val t = q[i]
            if (i == now || !round && i < now || !t.alone || !over(t)) continue
            out.add(0, Passed(t, q.getOrNull(i - 1))); q.removeAt(i); changed = true
        }
        if (how != "play") ask(m.upcoming(AHEAD).filter { it.alone })
        return changed
    }
    /** Behind the song it followed, but never before what plays. */
    private fun putBack(p: Passed) {
        val q = m.queue; val now = q.indexOf(m.track) + 1
        // That song may have been taken out as well.
        var a = p.after; while (a != null && a !in q) a = out.firstOrNull { it.track === a }?.after
        q.add(maxOf(now, if (a == null) 0 else q.indexOf(a) + 1), p.track); out.remove(p)
    }
    /** Back into the queue, and from now on never passed over. */
    fun takeBack(p: Passed) { m.set.put("keptSongs" to m.set.list<String>("keptSongs") + p.track.id); m.flash = p.track }

    /** Finds out about songs, from what is stored or a few at a time from YouTube Music. */
    fun ask(l: List<Track>) {
        val a = m.account ?: return
        val ids = l.map { it.id }.distinct().filter { it !in ai && it !in asking }; if (ids.isEmpty()) return
        asking += ids
        m.background.launch {
            try {
                val stored = a.aiSongs(ids, true); heard(stored)
                if (m.offline()) return@launch
                for (some in ids.filter { it !in stored }.chunked(AT_ONCE)) {
                    val said = coroutineScope { some.map { async { a.aiSongs(listOf(it), false) } }.awaitAll() }.fold(emptyMap<String, Boolean>()) { x, y -> x + y }
                    heard(said)
                    if (said.size < some.size) break // Not over a poor connection; the next song asks again.
                }
            } catch (_: IOException) { } finally { asking -= ids.toSet() }
        }
    }
    private fun heard(l: Map<String, Boolean>) { if (l.isNotEmpty()) { ai.putAll(l); m.settleQueue() } }

    fun isPassed(artist: String) = m.set.list<String>("passedArtists").any { it.trim().equals(artist.trim(), true) }
    /** The artist is passed over from now on, or no longer. */
    fun artist(name: String) {
        val on = !isPassed(name); val rest = m.set.list<String>("passedArtists").filterNot { it.trim().equals(name.trim(), true) }
        m.set.put("passedArtists" to if (on) rest + name.trim() else rest)
        m.showToast(ToastInfo(if (on) "ラジオや続きの曲で流しません" else "また流れるようにしました", name, null, false) { m.dismissToast(); if (isPassed(name) == on) { m.set.put("passedArtists" to if (on) rest else rest + name.trim()) } })
    }
    /** For the menu of a song or an artist. */
    fun action(artist: String): List<Pair<String, () -> Unit>> = if (artist.isBlank()) emptyList() else listOf((if (isPassed(artist)) "このアーティストを流す" else "このアーティストを流さない") to { artist(artist) })

    companion object { const val AHEAD = 6; const val AT_ONCE = 4 }
}

/** Songs that would have come up by themselves, and the way back for each; below the queue. */
@Composable
fun PassedCard(m: PlayerModel, touch: Touch) {
    val pal = LocalPalette.current; var open by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth().cssBox(16.dp, if (pal.light) pal.glass else white(.03f), pal.line).animateContentSize(tween(220))) {
        Row(Modifier.fillMaxWidth().cssTapScroll("passed", touch, rememberTap { open = !open }).semantics { contentDescription = if (open) "流さなかった曲をたたむ" else "流さなかった曲を見る" }.padding(horizontal = 14.dp, vertical = 10.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) { CssText("流さなかった曲 (${m.pass.out.size}曲)", 13.5f, pal.text, weight = 600); CssText("AI生成か、流さないアーティストの曲", 11.5f, pal.sub, Modifier.padding(top = 2.dp)) }
            CssText(if (open) "たたむ" else "見る", 12.5f, pal.text, Modifier.graphicsLayer { alpha = .8f }, weight = 600)
        }
        if (open) Column(Modifier.padding(bottom = 6.dp)) { for (p in m.pass.out) key(p.track.uid) { PassedRow(m, p, touch) } }
    }
}
@Composable
private fun PassedRow(m: PlayerModel, p: Passed, touch: Touch) {
    val pal = LocalPalette.current; val t = p.track
    Row(Modifier.fillMaxWidth().padding(start = 14.dp, end = 12.dp, top = 7.dp, bottom = 7.dp), Arrangement.spacedBy(11.dp), Alignment.CenterVertically) {
        Box(Modifier.graphicsLayer { alpha = .55f }) { Art(t.id, t.art, 44.dp, 44.dp, 12.dp, bg = white(.07f)) }
        Column(Modifier.weight(1f)) { CssText(t.title, 14f, pal.text, Modifier.graphicsLayer { alpha = .8f }, weight = 600); CssText(t.artist, 12f, pal.sub, Modifier.padding(top = 2.dp)) }
        Box(Modifier.cssTapNear(4.dp, 8.dp, "back-${t.uid}", touch, "${t.title} をキューに戻す", rememberTap { m.pass.takeBack(p) }).cssBox(99.dp, pal.glass, pal.line, white(.10f)).padding(horizontal = 13.dp, vertical = 7.dp)) { CssText("戻す", 12.5f, pal.text) }
    }
}
