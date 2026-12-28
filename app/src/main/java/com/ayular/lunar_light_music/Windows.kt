package com.ayular.lunar_light_music

import kotlinx.coroutines.withContext
import kotlinx.coroutines.Dispatchers
import androidx.compose.ui.platform.LocalContext
import androidx.compose.runtime.produceState
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.input.pointer.changedToUpIgnoreConsumed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/** What can be done with a song, in the order of context-menu.js. */
fun songActions(m: PlayerModel, t: Track, inQueue: Boolean, onAdd: () -> Unit, onShare: () -> Unit, more: List<Pair<String, () -> Unit>> = emptyList(), onCompare: () -> Unit): List<Pair<String, () -> Unit>> = buildList {
    add("再生" to { if (inQueue) m.select(t) else m.play(t) })
    add("ラジオを開始" to { m.radio(t) })
    add("次に再生" to { m.playNext(t) })
    add("キューに追加" to { m.enqueue(t) })
    add("プレイリストに追加" to onAdd)
    if (inQueue && m.queue.indexOf(t) > m.queue.indexOf(m.track)) { add("先頭に移動" to { m.moveFront(t) }); add("キューから削除" to { m.removeFromQueue(t) }) }
    addAll(more)
    if (m.canCompare(t)) add(COMPARE to onCompare)
    add("共有" to onShare); add("カードを共有" to { m.onCard(t) })
}

/** The sheet of actions for one song or card. */
@Composable
fun ActionSheet(rows: List<Pair<String, () -> Unit>>, met: Metrics, behind: GraphicsLayer, touch: Touch, onClose: () -> Unit) {
    val pal = LocalPalette.current
    val p = remember { Animatable(0f) }; val shade = remember { Animatable(0f) }
    // The touch that opened it must not close it again.
    var ready by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { delay(200); ready = true }
    LaunchedEffect(Unit) { launch { shade.animateTo(1f, tween(180, easing = EaseCss)) }; p.animateTo(1f, tween(200, easing = EaseOut)) }
    val dark = if (pal.light) rgba(20, 18, 32, .28f) else Color.Black.copy(alpha = .44f)
    Box(Modifier.fillMaxSize()) {
        Spacer(Modifier.fillMaxSize().graphicsLayer { alpha = shade.value }.drawBehind { drawRect(dark) }.cssTap("song-shade", touch, null, rememberTap { if (ready) onClose() }))
        val shadow = if (pal.light) ink(.22f) else Color.Black.copy(alpha = .6f)
        Column(Modifier.align(Alignment.BottomCenter).padding(start = 8.dp, end = 8.dp, bottom = 8.dp + met.safeBottom).fillMaxWidth().heightIn(max = met.height * .7f)
            .graphicsLayer { translationY = 36 * density * (1 - p.value); alpha = p.value }
            .glass(behind, 12.dp, 20.dp, if (pal.light) Color.White else Color(0xFF1A1929), pal.floating, pal.line, if (pal.light) white(.8f) else white(.10f), listOf(Shadow(24.dp, 60.dp, shadow)), veil = { dark.copy(alpha = dark.alpha * shade.value) })
            .pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume() } }.verticalScroll(rememberScrollState()).padding(10.dp + hair)) {
            val row = @Composable { label: String, f: () -> Unit ->
                val hover = touch.hovered == "song-$label"
                Box(Modifier.fillMaxWidth().height(46.dp).cssTapScroll("song-$label", touch, rememberTap { onClose(); f() }).semantics { contentDescription = label }
                    .drawBehind { if (hover) drawRoundRect(if (pal.light) ink(.07f) else white(.12f), cornerRadius = CornerRadius(12.dp.toPx())) }.padding(horizontal = 11.dp), Alignment.CenterStart) { CssText(label, 14.5f, pal.text) }
            }
            ExactColumn({ 46 * density }) {
            for ((label, f) in rows) row(label, f)
            }
        }
    }
}

// ---- windows ----

/** The dimmed, blurred screen with one box in the middle (modal.js). */
@Composable
fun Window(title: String, behind: GraphicsLayer, touch: Touch, onClose: () -> Unit, scrolls: Boolean = true, content: @Composable () -> Unit) {
    val pal = LocalPalette.current
    val p = remember { Animatable(0f) }
    LaunchedEffect(Unit) { p.animateTo(1f, tween(220, easing = EaseOut)) }
    Box(Modifier.fillMaxSize().glass(behind, 6.dp, 0.dp, Color.Unspecified, rgba(5, 4, 10, .55f)).pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume(); val u = awaitPointerEvent().changes.first(); if (u.changedToUpIgnoreConsumed()) onClose() } }.imePadding(), Alignment.Center) {
        Column(Modifier.graphicsLayer { alpha = p.value; translationY = (1 - p.value) * 8 * density }.padding(horizontal = 12.dp).fillMaxWidth()
            .cssBox(22.dp, if (LocalLook.current.low) pal.flat else if (pal.light) white(.97f) else rgba(20, 18, 32, .96f), pal.line, if (pal.light) white(.8f) else white(.10f), listOf(Shadow(30.dp, 80.dp, if (pal.light) ink(.28f) else Color.Black.copy(alpha = .65f))))
            .pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume() } }.then(if (scrolls) Modifier.verticalScroll(rememberScrollState()) else Modifier).padding(18.dp + hair)) {
            Row(Modifier.fillMaxWidth().padding(bottom = 8.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
                CssText(title, 17f, pal.text, weight = 700)
                GhostButton("modal-x", "閉じる", Icons.close, 44.dp, 21.dp, touch, onTap = onClose)
            }
            content()
        }
    }
}

/** The texts of assets/licenses.txt, which scripts/licenses.py writes. */
@Composable
fun Licenses(behind: GraphicsLayer, touch: Touch, onClose: () -> Unit) {
    val pal = LocalPalette.current; val app = LocalContext.current.applicationContext
    val parts by produceState(emptyList<String>()) { value = withContext(Dispatchers.IO) { app.assets.open("licenses.txt").bufferedReader().use { it.readText() }.trim().split("\n\n") } }
    Window("ライセンス", behind, touch, onClose, scrolls = false) {
        LazyColumn(Modifier.fillMaxWidth().fillMaxHeight(.75f), verticalArrangement = Arrangement.spacedBy(10.dp)) { items(parts) { CssText(it, 12f, pal.sub, maxLines = Int.MAX_VALUE, lineHeight = 1.5f) } }
    }
}

@Composable
fun ModalButton(text: String, kind: Int, accent: Color, touch: Touch, onTap: () -> Unit) {
    val pal = LocalPalette.current
    // On light, the plain button's colour wins over the accent in the current app too.
    val bg = when (kind) { 1 -> if (pal.light) ink(.07f) else accent; 2 -> if (pal.light) rgba(220, 38, 38, .10f) else rgba(255, 84, 84, .16f); else -> if (pal.light) ink(.07f) else white(.10f) }
    val border = when (kind) { 1 -> Color.Transparent; 2 -> if (pal.light) rgba(220, 38, 38, .35f) else rgba(255, 84, 84, .45f); else -> pal.line }
    val col = when (kind) { 1 -> Color(0xFF14101D); 2 -> if (pal.light) Color(0xFFB91C1C) else Color(0xFFFF9A9A); else -> pal.text }
    Box(Modifier.cssTap("modal-$text", touch, text, rememberTap(onTap)).cssBox(99.dp, bg, border).padding(horizontal = 16.dp + hair, vertical = 9.dp + hair)) { CssText(text, 13.5f, col, weight = if (kind == 1) 700 else 400) }
}

@Composable
fun Buttons(content: @Composable () -> Unit) = Row(Modifier.fillMaxWidth().padding(top = 16.dp), Arrangement.spacedBy(8.dp, Alignment.End)) { content() }

@Composable
fun PlaylistPicker(m: PlayerModel, t: Track, behind: GraphicsLayer, touch: Touch, onCreate: () -> Unit, onClose: () -> Unit) {
    val pal = LocalPalette.current
    Window("プレイリストに追加", behind, touch, onClose) {
        LaunchedEffect(Unit) { m.account?.loadPlaylists() }
        if (m.mine.isEmpty()) CssText(m.account?.let { a -> if (a.playlistsError.isNotEmpty()) "読み込みに失敗しました: ${a.playlistsError}" else if (a.playlists == null) "読み込み中…" else null } ?: "プレイリストがありません", 12.5f, pal.sub, Modifier.padding(vertical = 12.5.dp).defaultMinSize(minHeight = 18.dp))
        for (p in m.mine) {
            val hover = touch.hovered == "pick-${p.id}"
            val first = p.songs.firstOrNull()
            var art by remember(p) { mutableStateOf(first?.let { m.covers.cached(it)?.thumb }) }
            LaunchedEffect(p) { art = first?.let { m.covers.load(it)?.thumb } }
            Row(Modifier.fillMaxWidth().cssTap("pick-${p.id}", touch, p.title, rememberTap { onClose(); m.addToPlaylist(p, t) })
                .drawBehind { if (hover) drawRoundRect(if (pal.light) ink(.07f) else white(.10f), cornerRadius = CornerRadius(12.dp.toPx())) }.padding(horizontal = 10.dp, vertical = 8.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                if (p.face != null) Art("list-${p.id}", p.face, 44.dp, 44.dp, 8.dp, bg = white(.08f)) else if (first != null) Thumb(art, 44.dp, 8.dp, .08f)
                CssText(p.title, 14f, pal.text)
            }
        }
        Buttons { ModalButton("新しいプレイリストを作成", 0, m.accent, touch, onCreate); ModalButton("キャンセル", 0, m.accent, touch, onClose) }
    }
}

private val PRIVACY = listOf("PRIVATE" to "非公開", "UNLISTED" to "限定公開", "PUBLIC" to "公開")

@Composable
fun PlaylistCreate(m: PlayerModel, t: Track?, behind: GraphicsLayer, touch: Touch, onClose: () -> Unit) {
    val pal = LocalPalette.current; val accent = m.accent
    var name by remember { mutableStateOf("") }; var about by remember { mutableStateOf("") }; var privacy by remember { mutableIntStateOf(0) }
    var error by remember { mutableStateOf("") }
    val select = remember { SelectState() }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { delay(30); runCatching { focus.requestFocus() } }
    fun create() { val n = name.trim(); if (n.isEmpty()) error = "名前を入力してください" else { onClose(); m.createPlaylist(n, about.trim(), PRIVACY[privacy].first, t) } }
    Box(Modifier.fillMaxSize()) {
        Window("新しいプレイリスト", behind, touch, onClose) {
            CssText("名前", 12.5f, pal.sub, Modifier.padding(bottom = 5.dp))
            Field(name, { name = it }, "プレイリスト名", accent, Modifier.fillMaxWidth().height(37.9.dp).focusRequester(focus), action = ImeAction.Done) { create() }
            CssText("説明", 12.5f, pal.sub, Modifier.padding(top = 10.dp, bottom = 5.dp))
            Field(about, { about = it }, "説明（任意・プレイリストページに表示されます）", accent, Modifier.fillMaxWidth().height(64.dp), lines = 20)
            CssText("公開設定", 12.5f, pal.sub, Modifier.padding(top = 13.8.dp, bottom = 5.dp))
            SelectBox("privacy", "公開設定", PRIVACY.map { it.second }, privacy, select, touch, accent) { privacy = it }
            Box(Modifier.padding(vertical = 0.dp).padding(top = 22.5.dp, bottom = 12.5.dp).height(18.dp)) { CssText(error, 12.5f, if (pal.light) Color(0xFFB91C1C) else Color(0xFFFF9A9A)) }
            Buttons { ModalButton("キャンセル", 0, accent, touch, onClose); ModalButton("作成", 1, accent, touch) { create() } }
        }
        SelectMenu(select, touch, accent)
    }
}

/** Name, description and the end of a playlist of one's own. */
@Composable
fun PlaylistManage(m: PlayerModel, p: Playlist, behind: GraphicsLayer, touch: Touch, onGone: () -> Unit, onClose: () -> Unit) {
    val pal = LocalPalette.current; val accent = m.accent
    var name by remember { mutableStateOf(p.title) }; var about by remember { mutableStateOf(p.description) }; var error by remember { mutableStateOf("") }; var sure by remember { mutableStateOf(false) }
    fun save() { val n = name.trim(); if (n.isEmpty()) error = "名前を入力してください" else { onClose(); m.editPlaylist(p, n, about.trim()) } }
    Window("プレイリストを管理", behind, touch, onClose) {
        CssText("名前", 12.5f, pal.sub, Modifier.padding(bottom = 5.dp))
        Field(name, { name = it }, "プレイリスト名", accent, Modifier.fillMaxWidth().height(37.9.dp), action = ImeAction.Done) { save() }
        CssText("説明", 12.5f, pal.sub, Modifier.padding(top = 10.dp, bottom = 5.dp))
        Field(about, { about = it }, "説明（任意・プレイリストページに表示されます）", accent, Modifier.fillMaxWidth().height(64.dp), lines = 20)
        Box(Modifier.padding(top = 26.3.dp, bottom = 12.5.dp).height(18.dp)) { CssText(error, 12.5f, if (pal.light) Color(0xFFB91C1C) else Color(0xFFFF9A9A)) }
        Buttons { ModalButton("閉じる", 0, accent, touch, onClose); ModalButton("保存", 1, accent, touch) { save() } }
        Buttons { ModalButton(if (sure) "本当に削除しますか？（もう一度クリック）" else "このプレイリストを削除", 2, accent, touch) { if (!sure) sure = true else { onClose(); m.deletePlaylist(p); onGone() } } }
    }
}

/** A text box; `round` is the search box of the lyrics, whose border lights up instead of an outline around it. */
@Composable
fun Field(value: String, onValue: (String) -> Unit, hint: String, accent: Color, modifier: Modifier, round: Boolean = false, lines: Int = 1, font: Float = if (round) 15f else 14f, action: ImeAction = ImeAction.Default, hidden: Boolean = false, onDone: () -> Unit = {}) {
    val pal = LocalPalette.current
    var on by remember { mutableStateOf(false) }
    val size = font; val r = if (round) 99.dp else 12.dp
    BasicTextField(value, onValue, modifier.onFocusChanged { on = it.isFocused }.semantics { contentDescription = hint }
        .drawBehind { if (on && !round) { val w = 2.dp.toPx(); val o = 3.dp.toPx(); drawRoundRect(accent.copy(alpha = .75f), Offset(-o, -o), Size(this.size.width + 2 * o, this.size.height + 2 * o), CornerRadius(r.toPx() + o), Stroke(w)) } }
        .cssBox(r, if (pal.light) ink(.05f) else white(if (round) .07f else .08f), if (on && round) accent.copy(alpha = .7f) else pal.line)
        .padding(horizontal = (if (round) 16.dp else 12.dp) + hair, vertical = if (lines > 1) 10.dp + hair else 0.dp),
        textStyle = TextStyle(color = pal.text, fontSize = cssSp(size), platformStyle = PlatformTextStyle(includeFontPadding = false)), singleLine = lines == 1, maxLines = lines, visualTransformation = if (hidden) androidx.compose.ui.text.input.PasswordVisualTransformation() else androidx.compose.ui.text.input.VisualTransformation.None,
        keyboardOptions = KeyboardOptions(imeAction = action), keyboardActions = KeyboardActions(onAny = { onDone() }), cursorBrush = SolidColor(pal.text),
        decorationBox = { inner -> Box(Modifier.fillMaxSize(), if (lines > 1) Alignment.TopStart else Alignment.CenterStart) { // In a one-line box the browser lets the taller Japanese text hang upwards.
            if (value.isEmpty()) CssText(hint, size, Color(0xFF757575), if (lines > 1) Modifier else Modifier.absoluteOffset(y = (-1.5).dp)); inner() } })
}

// ---- lyrics search ----

@Composable
fun LyricsSearch(m: PlayerModel, t: Track, touch: Touch, onBack: () -> Unit) {
    val pal = LocalPalette.current
    val scope = rememberCoroutineScope(); val focus = LocalFocusManager.current
    var text by remember { mutableStateOf("") }
    var note by remember { mutableStateOf("検索しています…") }
    var hits by remember { mutableStateOf(emptyList<RankedHit>()) }
    var job by remember { mutableStateOf<Job?>(null) }
    val length = remember { m.duration }
    fun run(q: String) {
        job?.cancel(); hits = emptyList(); note = "検索しています…"
        job = scope.launch {
            try {
                val (used, found) = m.lyrics!!.search(q, t)
                if (q.isEmpty() && text.isEmpty()) text = used
                hits = rankLyrics(found, length); note = if (hits.isEmpty()) "見つかりませんでした。言葉を変えて試してください" else ""
            } catch (e: java.io.IOException) { note = e.message.orEmpty() }
        }
    }
    LaunchedEffect(Unit) { run("") }
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState(), overscrollEffect = null).imePadding().padding(start = 18.dp, end = 18.dp, top = 10.dp, bottom = 32.dp)) {
        Row(Modifier.fillMaxWidth().padding(top = 4.dp, bottom = 12.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            val hover = touch.hovered == "ly-back"
            Box(Modifier.height(42.dp).cssTap("ly-back", touch, "戻る", rememberTap(onBack)).cssBox(99.dp, if (hover) m.accent.copy(alpha = if (pal.light) .2f else .24f) else if (pal.light) ink(.07f) else white(.08f)).padding(horizontal = 14.dp), Alignment.Center) { CssText("戻る", 13f, pal.text) }
            Field(text, { text = it }, "曲名、歌手名", m.accent, Modifier.weight(1f).height(42.dp), round = true, action = ImeAction.Search) { focus.clearFocus(); if (text.isNotBlank()) run(text.trim()) }
        }
        if (note.isNotEmpty()) CssText(note, 13f, pal.sub, Modifier.padding(horizontal = 4.dp, vertical = 14.dp), maxLines = 4)
        hits.forEachIndexed { i, h ->
            val key = "hit-$i"; val l = h.hit.lyrics
            Column(Modifier.padding(bottom = 8.dp).fillMaxWidth().cssTapScroll(key, touch, rememberTap { m.pickLyrics(t, l); onBack() }).semantics { contentDescription = "歌詞の候補 ${h.hit.title}" }
                .cssBox(16.dp, if (touch.active == key) m.accent.copy(alpha = .2f) else if (pal.light) ink(.05f) else white(.05f), pal.line).padding(horizontal = 14.dp + hair, vertical = 11.dp + hair)) {
                CssText(h.hit.title, 14.5f, pal.text, weight = 600)
                CssText(h.hit.artist, 12.5f, pal.sub, Modifier.padding(top = 2.dp))
                CssText(listOfNotNull(if (h.hit.duration > 0) fmtTime(h.hit.duration) else null, if (l.timed) "同期歌詞" else "テキスト歌詞", if (h.near) "長さが同じくらい" else null).joinToString(" • "), 12.5f, if (h.near) pal.text else pal.sub, Modifier.padding(top = 2.dp))
                CssText(l.lines.firstOrNull { it.text.isNotEmpty() && it.text != "♪" }?.text.orEmpty(), 12.5f, pal.sub, Modifier.padding(top = 2.dp))
            }
        }
    }
}
