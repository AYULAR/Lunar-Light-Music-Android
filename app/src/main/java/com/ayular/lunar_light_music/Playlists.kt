package com.ayular.lunar_light_music

import kotlinx.coroutines.coroutineScope
import androidx.compose.animation.core.tween
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import kotlinx.coroutines.launch
import java.text.Collator
import java.text.Normalizer
import java.util.Locale

// ---- looking for songs in a playlist ----

enum class Order(val label: String) { Own("元の順"), Title("曲名順"), Singer("歌手順"), Length("短い順") }

/** The same for wide and narrow, large and small letters, and both kinds of kana. */
fun plain(s: String) = Normalizer.normalize(s, Normalizer.Form.NFKC).lowercase().map { if (it in 'ァ'..'ヶ') it - 0x60 else it }.joinToString("")
private fun seconds(d: String) = d.split(":").fold(0) { a, x -> a * 60 + (x.toIntOrNull() ?: 0) }.let { if (it == 0) Int.MAX_VALUE else it }

/** What is looked for in one playlist, and the order it is shown in. Nothing of it reaches YouTube Music. */
@Stable
class Sift {
    var query by mutableStateOf(""); var order by mutableStateOf(Order.Own); var focused by mutableStateOf(false)
    val open get() = focused || query.isNotEmpty()
    val sign get() = if (query.isBlank() && order == Order.Own) "" else "$order|${query.trim()}"
    fun close() { query = ""; focused = false }
    /** The songs chosen by a long press, by their places. */
    var chosen by mutableStateOf(emptySet<String>()); var arranging by mutableStateOf(false)
    val busy get() = open || chosen.isNotEmpty() || arranging
    fun settle() { chosen = emptySet(); arranging = false }
    /** One step back. */
    fun leave() { if (chosen.isNotEmpty() || arranging) settle() else close() }

    private var sortedOf: List<Item>? = null; private var sortedBy = Order.Own; private var sorted = emptyList<Item>()
    private val texts = java.util.IdentityHashMap<Item, String>()
    private fun arranged(l: List<Item>, by: Order): List<Item> {
        if (by == Order.Own) return l
        if (sortedOf == l && sortedBy == by) return sorted
        val c = Collator.getInstance(Locale.JAPANESE)
        sorted = when (by) {
            Order.Length -> l.sortedBy { seconds(it.duration) }
            else -> l.map { it to c.getCollationKey(if (by == Order.Title) it.title else it.track?.artist ?: it.subtitle) }.sortedWith { a, b -> a.second.compareTo(b.second) }.map { it.first }
        }
        sortedOf = l; sortedBy = by; return sorted
    }
    fun view(l: List<Item>, query: String, order: Order): List<Item> {
        val words = plain(query).split(' ').filter { it.isNotEmpty() }
        val all = arranged(l, order); if (words.isEmpty()) return all
        return all.filter { i -> val t = texts.getOrPut(i) { plain("${i.title} ${i.track?.artist ?: i.subtitle}") }; words.all { it in t } }
    }
}

/** What a row needs for choosing several songs. The first one is chosen by a long press, the others by a tap; without any left it is over. */
class Choice(private val s: Sift, private val spot: (Track) -> String, private val buzz: () -> Unit) {
    val on get() = s.chosen.isNotEmpty()
    fun has(i: Item) = i.track?.let { spot(it) in s.chosen } == true
    fun toggle(i: Item) { val k = spot(i.track ?: return); if (!on) buzz(); s.chosen = if (k in s.chosen) s.chosen - k else s.chosen + k }
}

private const val ARRANGE = "曲順を変更"

/** `seen`: the page with only the songs that are shown. */
@Composable
fun SiftBar(m: PlayerModel, s: Sift, title: String, seen: Page, list: String, select: SelectState, touch: Touch, toTop: () -> Unit) {
    val pal = LocalPalette.current; val focus = LocalFocusManager.current; var box by remember { mutableStateOf(Rect.Zero) }
    DisposableEffect(s) { onDispose { s.focused = false } }
    Column(Modifier.padding(bottom = 10.dp)) {
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            Box(Modifier.weight(1f), Alignment.CenterEnd) {
                Field(s.query, { s.query = it; toTop() }, "このプレイリストの中を探す", m.accent, Modifier.fillMaxWidth().height(36.dp).onFocusChanged { if (it.isFocused != s.focused) { s.focused = it.isFocused; if (it.isFocused) toTop() } }, round = true, font = 13.5f, action = ImeAction.Search) { focus.clearFocus() }
                if (s.open) Box(Modifier.size(36.dp).cssTap("sift-clear", touch, "プレイリスト内の検索をやめる", rememberTap { focus.clearFocus(); s.close() }), Alignment.Center) { CssText("×", 16f, pal.sub) }
            }
            val on = s.order != Order.Own
            Row(Modifier.width(116.dp).height(36.dp).onGloballyPositioned { box = it.boundsInRoot() }.cssTap("sift-order", touch, "並び順 ${s.order.label}", rememberTap { focus.clearFocus(); select.box = box; select.options = Order.entries.map { it.label } + if (seen.owned && !seen.local && seen.sections.flatMap { it.items }.mapNotNull { it.track }.let { l -> l.distinctBy { it.known("setVideoId").ifEmpty { it.id } }.size == l.size }) listOf(ARRANGE) else emptyList(); select.on = s.order.ordinal; select.pick = { n -> if (n < Order.entries.size) { s.order = Order.entries[n]; toTop() } else if (seen.more != null) m.showToast(ToastInfo("残りの曲を読み込んでいます", "少し待ってから、もう一度お試しください", null, false)) else { s.close(); s.order = Order.Own; s.settle(); s.arranging = true } }; select.id = "sift" })
                .cssBox(99.dp, if (on) m.accent.copy(alpha = .18f) else pal.glass, if (on) m.accent.copy(alpha = .5f) else pal.line, white(.10f)).padding(horizontal = 13.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) { CssText(s.order.label, 12.5f, pal.text); CssText("▾", 12f, pal.sub) }
        }
        if (s.open) Row(Modifier.fillMaxWidth().padding(top = 10.dp, start = 4.dp).height(36.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            val songs = seen.sections.flatMap { it.items }.mapNotNull { it.track }
            CssText(if (songs.isEmpty()) "見つかりませんでした" else "$title・${songs.size}曲", 13f, pal.sub, Modifier.weight(1f))
            if (songs.isNotEmpty()) Chip("▶ Play", true, m.accent, touch, label = "見つかった曲を再生") { focus.clearFocus(); m.playAll(songs, false, list) }
        }
    }
}

// ---- several songs at once ----

/** The room that the buttons for the chosen songs take. */
val CHOOSE_BAR = 66.dp

/** Over the list while songs are chosen: how many, and what can be done with them. */
@Composable
fun BoxScope.ChooseBars(m: PlayerModel, b: Browse, s: Sift, page: Page, touch: Touch, onFile: (List<Track>) -> Unit) {
    if (s.chosen.isEmpty()) return
    val pal = LocalPalette.current; val list = b.place.id
    val bg = if (pal.light) Color(0xFFF6F4FB) else Color(0xFF1D1829); val shadow = listOf(Shadow(10.dp, 30.dp, Color.Black.copy(alpha = if (pal.light) .16f else .5f)))
    fun songs(p: List<Section>) = p.flatMap { it.items }.mapNotNull { it.track }
    /** In the order of the screen; what is not in sight just now comes after. */
    fun chosen(): List<Track> { val seen = songs(b.shown(page)); return (seen + songs(page.sections).let { l -> val there = seen.toHashSet(); l.filter { it !in there } }).filter { b.spot(list, it) in s.chosen } }
    Row(Modifier.align(Alignment.TopCenter).padding(start = 8.dp, end = 8.dp, top = 6.dp).fillMaxWidth().height(46.dp).cssBox(16.dp, bg, pal.line, shadows = shadow).block().padding(start = 4.dp, end = 8.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
        GhostButton("choose-x", "選択をやめる", Icons.close, 40.dp, 19.dp, touch) { s.settle() }
        CssText("${s.chosen.size}曲を選択中", 14f, pal.text, Modifier.weight(1f), weight = 600)
        Chip("すべて選ぶ", false, m.accent, touch) { s.chosen = s.chosen + songs(b.shown(page)).map { b.spot(list, it) } }
    }
    Row(Modifier.align(Alignment.BottomCenter).padding(start = 10.dp, end = 10.dp, bottom = if (m.track != null) 68.dp else 8.dp).fillMaxWidth().height(58.dp).cssBox(18.dp, bg, pal.line, shadows = shadow).block().padding(horizontal = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        val act = @Composable { label: String, icon: List<IconPart>, red: Boolean, f: (List<Track>) -> Unit ->
            val col = if (!red) pal.text else if (pal.light) Color(0xFFB91C1C) else Color(0xFFFF9A9A)
            Column(Modifier.weight(1f).fillMaxHeight().cssTap("choose-$label", touch, "選んだ曲を$label", rememberTap { val l = chosen(); s.settle(); f(l) }), Arrangement.spacedBy(3.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) { Icon(icon, 19.dp, col); CssText(label, 11f, col) }
        }
        act("次に再生", Icons.next, false) { m.line(it, true) }
        act("キューへ", Icons.queue, false) { m.line(it, false) }
        act("リストへ", Icons.add, false, onFile)
        if (page.owned) act("外す", Icons.close, true) { m.removeFromPlaylist(Playlist(list, "", "", "", emptyList()), it) }
    }
}
private fun Modifier.block() = pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume() } }

// ---- a playlist's own order ----

/** The songs with handles. Each song that is let go of is told to YouTube Music at once. */
@Composable
fun ArrangeList(m: PlayerModel, b: Browse, s: Sift, seen: Page, touch: Touch) {
    val pal = LocalPalette.current; val place = b.place; val d = LocalDensity.current.density
    val source = seen.sections.flatMap { it.items }.filter { it.track != null }
    val l = remember(source) { mutableStateListOf<Item>().apply { addAll(source) } }
    val st = rememberLazyListState(); val buzz = LocalHapticFeedback.current
    var held by remember { mutableStateOf<Item?>(null) }; var y by remember { mutableFloatStateOf(0f) }; var grab by remember { mutableFloatStateOf(0f) }
    val now = rememberUpdatedState(l)
    /** Changes places with the row the held one lies over. */
    fun settle() {
        val h = held ?: return; val list = now.value; val from = list.indexOf(h); val rows = st.layoutInfo.visibleItemsInfo; if (from < 0 || rows.isEmpty()) return
        val mid = y - grab + rows[0].size / 2
        val to = (rows.firstOrNull { mid >= it.offset && mid < it.offset + it.size } ?: if (mid < rows[0].offset) rows[0] else return).index
        if (to == from) return
        // The list would follow its first row to its new place.
        if (from == st.firstVisibleItemIndex || to == st.firstVisibleItemIndex) st.requestScrollToItem(st.firstVisibleItemIndex, st.firstVisibleItemScrollOffset)
        list.add(to, list.removeAt(from))
    }
    /** How far to go on with each frame, near the upper and the lower end. */
    fun drift(): Float { val edge = 90 * d; val end = st.layoutInfo.viewportEndOffset - 70 * d
        return if (held == null) 0f else if (y < edge && st.canScrollBackward) -(edge - y) / edge * 14 * d else if (y > end - edge && st.canScrollForward) ((y - end + edge) / edge).coerceAtMost(1.5f) * 14 * d else 0f }
    val drifts by remember { derivedStateOf { drift() != 0f } }
    LaunchedEffect(drifts) { while (drifts) { withFrameNanos { }; if (st.scrollBy(drift()) != 0f) settle() } }
    Column(Modifier.fillMaxSize().padding(top = 12.dp)) {
        Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, bottom = 10.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) { CssText("曲順を変更", 17f, pal.text, weight = 700); CssText("右のつまみを動かします", 12f, pal.sub, Modifier.padding(top = 2.dp)) }
            Chip("完了", true, m.accent, touch) { s.settle() }
        }
        LazyColumn(Modifier.fillMaxSize().clipToBounds().pointerInput(source) { awaitEachGesture {
            val f = awaitFirstDown(false, PointerEventPass.Initial); if (f.position.x < size.width - 60 * density) return@awaitEachGesture
            val row = st.layoutInfo.visibleItemsInfo.firstOrNull { f.position.y >= it.offset && f.position.y < it.offset + it.size } ?: return@awaitEachGesture
            val i = now.value.getOrNull(row.index) ?: return@awaitEachGesture
            f.consume(); grab = f.position.y - row.offset; y = f.position.y; held = i; buzz.performHapticFeedback(HapticFeedbackType.LongPress)
            while (true) { val e = awaitPointerEvent(PointerEventPass.Initial); val c = e.changes.firstOrNull { it.id == f.id }; e.changes.forEach { it.consume() }; if (c == null || !c.pressed) break; y = c.position.y; settle() }
            held = null
            val list = now.value; val at = list.indexOf(i)
            if (at != row.index) { val before = list.getOrNull(at + 1); b.moved(i, before); m.moveInPlaylist(place.id, i.track!!, before?.track) { b.renew("playlist") } }
        } }, st, PaddingValues(12.dp, 0.dp, 12.dp, 84.dp), overscrollEffect = null) {
            items(l, { b.spot(place.id, it.track!!) }) { i ->
                val up = held === i
                Row((if (up) Modifier.zIndex(1f) else Modifier.animateItem(fadeInSpec = null, placementSpec = tween(160), fadeOutSpec = null)).fillMaxWidth().height(62.dp).graphicsLayer { if (up) st.layoutInfo.visibleItemsInfo.firstOrNull { it.key == b.spot(place.id, i.track!!) }?.let { translationY = y - grab - it.offset } }
                    .padding(vertical = 1.5.dp).cssBox(13.dp, if (up) (if (pal.light) Color(0xFFECE7F6) else Color(0xFF342A42)) else Color.Transparent, if (up) m.accent.copy(alpha = .5f) else Color.Transparent).semantics { contentDescription = "並べ替え ${i.title}" }.padding(horizontal = 5.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                    Art(i.id, i.art, 44.dp, 44.dp, 8.dp)
                    Column(Modifier.weight(1f)) { CssText(i.title, 15f, pal.text, weight = 600); CssText(i.track?.artist ?: i.subtitle, 12.5f, pal.sub, Modifier.padding(top = 2.dp)) }
                    Box(Modifier.size(40.dp), Alignment.Center) { Icon(Icons.handle, 20.dp, pal.sub) }
                }
            }
        }
    }
}

// ---- the playlists a song goes into ----

/** `has`: the song is in it already; null: not known. */
class Pick(val id: String, val title: String, val sub: String, val face: Picture?, val has: Boolean?)

private const val LATELY = "playlistsLately"
/** The ones used last come first. */
private fun PlayerModel.ordered(l: List<Pick>): List<Pick> { val late = set.text(LATELY).split(" "); return l.sortedBy { p -> late.indexOf(bare(p.id)).let { if (it < 0) Int.MAX_VALUE else it } } }

suspend fun PlayerModel.picksFor(songs: List<Track>): List<Pick> = ordered(account?.let { a -> a.playlistsFor(songs.map { it.id }).map { i -> Pick(i.id, i.title, i.subtitle, i.art, i.info?.let { if (it.has("has") && !it.isNull("has")) it.getBoolean("has") else null }) } }
    ?: playlists.map { p -> Pick(p.id, p.title, "${p.songs.size}曲", p.songs.firstOrNull()?.art, songs.all { t -> p.songs.any { it.id == t.id } }) })

/** YouTube Music may keep quiet about which lists have the songs: then the lists themselves are read, a few at a time. */
suspend fun PlayerModel.lookInside(songs: List<Track>, picks: List<Pick>, found: (Pick) -> Unit) { val a = account ?: return
    for (some in picks.filter { it.has == null }.take(40).chunked(4)) coroutineScope { for (p in some) launch { a.inside(p.id, p.sub)?.let { ids -> found(Pick(p.id, p.title, p.sub, p.face, songs.all { it.id in ids })) } } }
}

/** Puts the songs into `into` and takes them out of `out`. */
fun PlayerModel.refile(songs: List<Track>, into: List<Pick>, out: List<Pick>) { background.launch {
    val t = songs.firstOrNull() ?: return@launch; val ids = songs.map { it.id }; val what = if (songs.size > 1) "${songs.size}曲" else t.title
    var why: String? = null; val done = ArrayList<Pick>(); val left = ArrayList<Pick>()
    for (p in into + out) {
        val add = p in into; val a = account
        val bad = if (a != null) a.edit(if (add) "playlist_add" else "playlist_remove", "id" to p.id, "videoIds" to ids, "songs" to songs.mapNotNull { it.info }) else {
            val i = playlists.indexOfFirst { it.id == p.id }
            if (i >= 0) playlists[i] = playlists[i].let { Playlist(it.id, it.title, it.description, it.privacy, if (add) it.songs + songs.filter { t -> it.songs.none { s -> s.id == t.id } } else it.songs.filter { s -> s.id !in ids }) }
            null }
        if (bad != null) why = "${p.title}: $bad" else { (if (add) done else left).add(p); if (a != null) onListChanged(p.id) }
    }
    if (done.isNotEmpty()) set.put(LATELY to (done.map { bare(it.id) } + set.text(LATELY).split(" ")).filter { it.isNotEmpty() }.distinct().take(30).joinToString(" "))
    fun names(l: List<Pick>) = l.joinToString("、") { it.title }
    showToast(when {
        why != null -> ToastInfo("一部を変更できませんでした", why, null, false)
        left.isEmpty() -> ToastInfo("プレイリストに追加しました", "$what → ${names(done)}", covers.cached(t)?.thumb, false, t)
        done.isEmpty() -> ToastInfo("プレイリストから削除しました", "$what ← ${names(left)}", covers.cached(t)?.thumb, false, t)
        else -> ToastInfo("プレイリストを変更しました", "追加: ${names(done)}　削除: ${names(left)}", covers.cached(t)?.thumb, false, t)
    })
    if (done.isNotEmpty() || left.isNotEmpty()) { onPlaylists(); refiled() }
} }

/** Ticks where the songs are and where they shall be. */
@Composable
fun PlaylistPicker(m: PlayerModel, songs: List<Track>, behind: GraphicsLayer, touch: Touch, onCreate: () -> Unit, onClose: () -> Unit) {
    val pal = LocalPalette.current; val accent = m.accent
    var all by remember { mutableStateOf<List<Pick>?>(null) }; val want = remember { mutableStateMapOf<String, Boolean>() }; var q by remember { mutableStateOf("") }
    LaunchedEffect(songs) { val l = m.picksFor(songs); all = l; m.lookInside(songs, l) { p -> all = all?.map { if (it.id == p.id) p else it } } }
    fun on(p: Pick) = want[p.id] ?: (p.has == true)
    fun save() { val l = all.orEmpty().filter { on(it) != (it.has == true) }; if (l.isNotEmpty()) m.refile(songs, l.filter(::on), l.filter { !on(it) }) }
    Window(if (songs.size > 1) "${songs.size}曲をプレイリストに追加" else "プレイリストに追加", behind, touch, onClose, scrolls = false) {
        val l = all
        if (l == null || l.isEmpty()) CssText(if (l == null) "読み込み中…" else m.account?.playlistsError?.takeIf { it.isNotEmpty() }?.let { "読み込みに失敗しました: $it" } ?: "プレイリストがありません", 12.5f, pal.sub, Modifier.padding(vertical = 12.5.dp).defaultMinSize(minHeight = 18.dp))
        else {
            if (l.size > 6) Field(q, { q = it }, "プレイリストを探す", accent, Modifier.padding(bottom = 8.dp).fillMaxWidth().height(38.dp), round = true, font = 13.5f, action = ImeAction.Search)
            val words = plain(q).trim()
            LazyColumn(Modifier.fillMaxWidth().heightIn(max = (androidx.compose.ui.platform.LocalConfiguration.current.screenHeightDp * .45f).dp)) { items(l.filter { words in plain(it.title) }, { it.id }) { p ->
                val hover = touch.hovered == "pick-${p.id}"; val ticked = on(p)
                Row(Modifier.fillMaxWidth().cssTapScroll("pick-${p.id}", touch, rememberTap { want[p.id] = !on(p) }).semantics { contentDescription = p.title; selected = ticked }
                    .drawBehind { if (hover) drawRoundRect(if (pal.light) ink(.07f) else white(.10f), cornerRadius = CornerRadius(12.dp.toPx())) }.padding(horizontal = 10.dp, vertical = 8.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                    Art("list-${p.id}", p.face, 44.dp, 44.dp, 8.dp, bg = white(.08f))
                    Column(Modifier.weight(1f)) { CssText(p.title, 14f, pal.text); val sub = if (p.has != true) p.sub else if (isHere(p.id)) "$HERE • 追加済み" else "追加済み"; if (sub.isNotEmpty()) CssText(sub, 12f, pal.sub, Modifier.padding(top = 2.dp)) }
                    Tick(ticked, accent)
                }
            } }
        }
        Buttons { ModalButton("＋ 新規", 0, accent, touch) { save(); onCreate() }; ModalButton("キャンセル", 0, accent, touch, onClose); ModalButton("保存", 1, accent, touch) { save(); onClose() } }
    }
}

@Composable
fun Tick(on: Boolean, accent: Color) { val pal = LocalPalette.current; val fill = pal.readable(accent)
    Box(Modifier.size(22.dp).cssBox(99.dp, if (on) fill else Color.Transparent, if (on) fill else pal.sub), Alignment.Center) { if (on) CssText("✓", 13f, if (pal.light) Color.White else Color(0xFF14101D), weight = 700) } }
