package com.ayular.lunar_light_music

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.io.IOException

/*
 * The screens of Lunar Lounge (Lounge.kt).
 */

private val PAINTS = longArrayOf(0xFFC9A2EA, 0xFFF2C08C, 0xFF8FD0C0, 0xFFF2A0B8, 0xFF9DBDF5, 0xFFC5D98A, 0xFFE8B0E0, 0xFFF0A58A)
private const val MOST = 8
@Composable private fun red() = if (LocalPalette.current.light) Color(0xFFB91C1C) else Color(0xFFF3B0A8)

/** The first letter of someone's name; only an outline while the connection is broken. */
@Composable
fun Face(f: Friend, size: Dp) {
    val pal = LocalPalette.current; val paint = Color(PAINTS[f.n.mod(PAINTS.size)]); val r = size * .3f
    Box(Modifier.size(size).cssBox(r, if (f.here) paint else Color.Transparent, if (f.here) Color.Transparent else pal.sub), Alignment.Center) {
        val letter = f.name.takeIf { it.isNotEmpty() }?.let { String(Character.toChars(it.codePointAt(0))).uppercase() }.orEmpty()
        CssText(letter, size.value * .5f, if (f.here) Color(0xFF241A2E) else pal.sub, weight = 700)
    }
}

/** Above the title: who is there, and whether there is a connection. A tap opens the lounge. */
@Composable
fun LoungeChip(l: Lounge, touch: Touch) {
    val pal = LocalPalette.current; val alone = l.host && l.people.size < 2
    val words = if (l.here) "接続中" else if (alone) "参加待ち" else "切断"
    val shown = if (l.people.size > 4) 3 else 4; val more = l.people.size - shown
    Row(Modifier.cssTap("lounge-chip", touch, "Lunar Lounge、$words", rememberTap { l.showing = true })
        .cssBox(99.dp, if (pal.light) white(.5f) else white(.06f), pal.line).padding(start = 7.dp + hair, end = 13.dp + hair).height(32.dp), Arrangement.spacedBy(9.dp), Alignment.CenterVertically) {
        Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
            for (f in l.people.take(shown)) Face(f, 21.dp)
            if (more > 0) CssText("+$more", 11.5f, pal.text, Modifier.padding(start = 2.dp), weight = 600)
        }
        CssText(words, 11.5f, if (!l.here && !alone) red() else pal.text, weight = 600, spacing = .04f)
    }
}

/** All that lies over the app because of the lounge. */
@Composable
fun LoungeScreens(m: PlayerModel, l: Lounge, met: Metrics, behind: GraphicsLayer, touch: Touch, onSend: (String) -> Unit) {
    if (l.showing && l.on) LoungeSheet(m, l, met, behind, touch, onSend)
    if (l.window && !l.on) LoungeWindow(m, l, behind, touch, onSend)
    if (l.picking) ListsWindow(m, l, behind, touch)
    if (l.asking.isNotEmpty()) AskCard(m, l, met, touch)
}

@Composable
private fun Wide(text: String, kind: Int, touch: Touch, accent: Color, modifier: Modifier = Modifier, icon: List<IconPart>? = null, onTap: () -> Unit) {
    val pal = LocalPalette.current; val key = "wide-$text"; val p by animateFloatAsState(if (touch.active == key) .975f else 1f, tween(130, easing = EaseCss), label = "press")
    val col = when (kind) { 1 -> if (accent.luminance() > .3f) Color(0xFF14101D) else Color.White; 2 -> red(); else -> pal.text }
    Row(modifier.graphicsLayer { scaleX = p; scaleY = p }.height(46.dp).cssTap(key, touch, text, rememberTap(onTap)).cssBox(99.dp, if (kind == 1) accent else if (pal.light) ink(.06f) else white(.07f), if (kind == 1) Color.Transparent else pal.line), Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally), Alignment.CenterVertically) {
        if (icon != null) Icon(icon, 16.dp, col); CssText(text, 14f, col, weight = 700)
    }
}

@Composable
private fun SwitchRow(title: String, note: String, on: Boolean, touch: Touch, accent: Color, onTap: () -> Unit) {
    val pal = LocalPalette.current; val at by animateFloatAsState(if (on) 1f else 0f, tween(220, easing = EaseOut), label = "switch"); val fill by animateColorAsState(if (on) accent else if (pal.light) ink(.18f) else white(.18f), tween(220, easing = EaseCss), label = "fill")
    Row(Modifier.fillMaxWidth().cssTapScroll("switch-$title", touch, rememberTap(onTap)).semantics { contentDescription = title; toggleableState = ToggleableState(on) }.padding(vertical = 9.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
        Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) { CssText(title, 14f, pal.text, weight = 600); if (note.isNotEmpty()) CssText(note, 12f, pal.sub, maxLines = 2, lineHeight = 1.4f) }
        Spacer(Modifier.size(44.dp, 26.dp).drawBehind { drawRoundRect(fill, cornerRadius = CornerRadius(size.height / 2)); drawCircle(Color.White, 10.dp.toPx(), Offset(13.dp.toPx() + 18.dp.toPx() * at, size.height / 2)) })
    }
}

@Composable
private fun Rule() { val pal = LocalPalette.current; Spacer(Modifier.padding(vertical = 8.dp).fillMaxWidth().height(hair).drawBehind { drawRect(pal.line) }) }

/** Who is there and what they may do. */
@Composable
private fun LoungeSheet(m: PlayerModel, l: Lounge, met: Metrics, behind: GraphicsLayer, touch: Touch, onSend: (String) -> Unit) {
    val pal = LocalPalette.current; val accent = m.accent
    val p = remember { Animatable(0f) }; val shade = remember { Animatable(0f) }
    // The touch that opened it must not close it again.
    var ready by remember { mutableStateOf(false) }; var sending by remember { mutableStateOf<Friend?>(null) }
    LaunchedEffect(Unit) { delay(200); ready = true }
    LaunchedEffect(Unit) { launch { shade.animateTo(1f, tween(180, easing = EaseCss)) }; p.animateTo(1f, tween(220, easing = EaseOut)) }
    val dark = if (pal.light) rgba(20, 18, 32, .28f) else Color.Black.copy(alpha = .44f)
    Box(Modifier.fillMaxSize()) {
        Spacer(Modifier.fillMaxSize().graphicsLayer { alpha = shade.value }.drawBehind { drawRect(dark) }.cssTap("lounge-shade", touch, null, rememberTap { if (ready) l.showing = false }))
        val shadow = if (pal.light) ink(.22f) else Color.Black.copy(alpha = .6f)
        Column(Modifier.align(Alignment.BottomCenter).padding(start = 8.dp, end = 8.dp, bottom = 8.dp + met.safeBottom).fillMaxWidth().heightIn(max = met.height * .86f)
            .graphicsLayer { translationY = 36 * density * (1 - p.value); alpha = p.value }
            .glass(behind, 12.dp, 24.dp, if (pal.light) Color.White else Color(0xFF1A1929), pal.floating, pal.line, if (pal.light) white(.8f) else white(.10f), listOf(Shadow(24.dp, 60.dp, shadow)), veil = { dark.copy(alpha = dark.alpha * shade.value) })
            .pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume() } }.verticalScroll(rememberScrollState()).padding(horizontal = 18.dp + hair, vertical = 16.dp + hair)) {
            Row(Modifier.fillMaxWidth().padding(top = 4.dp, bottom = 10.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) { CssText("Lunar Lounge", 17f, pal.text, weight = 700); CssText("${l.people.size}人 / ${MOST}人まで", 12.5f, pal.sub) }
            for (f in l.people) {
                val others = l.host && !f.you
                Row(Modifier.fillMaxWidth().height(48.dp).then(if (others) Modifier.cssTapScroll("friend-${f.n}", touch, rememberTap { sending = if (sending?.n == f.n) null else f }).semantics { contentDescription = "${f.name}、退出させるには押す" } else Modifier), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                    Face(f, 34.dp); CssText(f.name, 15f, pal.text, Modifier.weight(1f), weight = 600)
                    if (others && sending?.n == f.n) Box(Modifier.cssTap("away-${f.n}", touch, "${f.name}を退出させる", rememberTap { sending = null; l.sendAway(f) }).cssBox(99.dp, if (pal.light) rgba(220, 38, 38, .10f) else rgba(255, 84, 84, .16f), Color.Transparent).padding(horizontal = 14.dp, vertical = 8.dp)) { CssText("退出させる", 12.5f, red(), weight = 600) }
                    else CssText(if (f.you) "自分" else if (f.here) "接続中" else "切断", 12.5f, if (f.here || f.you) pal.sub else red())
                }
            }
            if (l.host) {
                Row(Modifier.fillMaxWidth().padding(top = 10.dp).height(30.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
                    CssText("招待コード", 12.5f, pal.sub, weight = 600)
                    if (l.invite.isNotEmpty()) CssText(l.invite, 21f, pal.text, weight = 700) else CssText(if (l.signing) "準備しています…" else "なし", 12.5f, pal.sub)
                }
                Wide(if (l.invite.isNotEmpty()) "コードを送る" else "新しいコードを送る", 1, touch, accent, Modifier.padding(top = 10.dp).fillMaxWidth(), Icons.share) { l.renew(onSend) }
                CssText("コードは1時間使えます", 12f, pal.sub, Modifier.padding(top = 8.dp).fillMaxWidth(), align = TextAlign.Center)
                Rule()
                CssText("参加者ができること", 12.5f, pal.sub, Modifier.padding(top = 6.dp, bottom = 2.dp), weight = 600)
                SwitchRow("再生の操作", "再生、停止、曲送り、位置", l.play, touch, accent) { l.switch("play", !l.play) }
                SwitchRow("曲を足す", "", l.add, touch, accent) { l.switch("add", !l.add) }
                SwitchRow("並べ替えと削除", "", l.arrange, touch, accent) { l.switch("arrange", !l.arrange) }
                Rule()
                SwitchRow("足した人の順番に回す", "1人の曲が続かないように並べます", l.turns, touch, accent) { l.switch("turns", !l.turns) }
            } else if (l.turns) CssText("曲は、足した人の順番に回ります", 12.5f, pal.sub, Modifier.padding(top = 10.dp))
            Wide(if (l.host) "Lunar Loungeを終わる" else "退出する", 2, touch, accent, Modifier.padding(top = 14.dp).fillMaxWidth()) { l.showing = false; l.leave() }
        }
    }
}

/** Someone waits at the door. */
@Composable
private fun AskCard(m: PlayerModel, l: Lounge, met: Metrics, touch: Touch) {
    val pal = LocalPalette.current; val p = remember { Animatable(0f) }; LaunchedEffect(Unit) { p.animateTo(1f, tween(260, easing = EaseOut)) }
    Box(Modifier.fillMaxSize().padding(top = met.safeTop + 10.dp, start = 12.dp, end = 12.dp), Alignment.TopCenter) {
        Column(Modifier.graphicsLayer { alpha = p.value; translationY = (p.value - 1) * 14 * density }.fillMaxWidth().cssBox(22.dp, if (pal.light) Color.White else Color(0xFF1C1A2B), pal.line, if (pal.light) white(.8f) else white(.10f), listOf(Shadow(16.dp, 44.dp, if (pal.light) ink(.24f) else Color.Black.copy(alpha = .6f))))
            .pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume() } }.padding(18.dp), Arrangement.spacedBy(6.dp), Alignment.CenterHorizontally) {
            CssText("${l.asking}が参加を待っています", 15.5f, pal.text, weight = 700, maxLines = 2, align = TextAlign.Center, lineHeight = 1.35f)
            CssText("心当たりがなければ断ってください。\n断ると、今の招待コードは使えなくなります。", 12.5f, pal.sub, maxLines = 3, lineHeight = 1.5f, align = TextAlign.Center)
            Row(Modifier.fillMaxWidth().padding(top = 8.dp), Arrangement.spacedBy(10.dp)) {
                Wide("断る", 0, touch, m.accent, Modifier.weight(1f)) { l.answer(false) }; Wide("参加を許す", 1, touch, m.accent, Modifier.weight(1f)) { l.answer(true) }
            }
        }
    }
}

/** Opening one, or coming to one. */
@Composable
private fun LoungeWindow(m: PlayerModel, l: Lounge, behind: GraphicsLayer, touch: Touch, onSend: (String) -> Unit) {
    val pal = LocalPalette.current; val accent = m.accent; val came = l.paste.isNotBlank()
    @Composable fun ColumnScope.head(text: String) = CssText(text, 12.5f, pal.sub, Modifier.padding(top = 14.dp, bottom = 6.dp))
    Window("Lunar Lounge", behind, touch, { l.shut() }) { Column(Modifier.fillMaxWidth()) {
        if (l.step.isNotEmpty()) {
            CssText(if (l.step == "opening") "準備しています…" else if (l.step == "looking") "相手を探しています…" else "相手が参加を許すのを待っています…", 15f, pal.text, Modifier.padding(top = 18.dp).fillMaxWidth(), weight = 600, align = TextAlign.Center)
            if (l.step == "joining") CssText("参加すると、今の曲は止まり、相手と同じ曲に切り替わります", 12.5f, pal.sub, Modifier.padding(top = 8.dp).fillMaxWidth(), maxLines = 2, lineHeight = 1.5f, align = TextAlign.Center)
            Wide("やめる", 0, touch, accent, Modifier.padding(top = 22.dp).fillMaxWidth()) { l.leave() }
            return@Column
        }
        CssText("離れた友人と、同じ曲を同じ場所で聴けます。\n音はそれぞれのLunarから鳴ります。", 13f, pal.sub, maxLines = 4, lineHeight = 1.55f)
        head("ほかの人に見せる名前")
        Field(l.name, { l.name = it.take(24) }, "ニックネーム", accent, Modifier.fillMaxWidth().height(46.dp), font = 15f, action = ImeAction.Done)
        Spacer(Modifier.height(6.dp))
        SwitchRow("IPアドレスを相手に見せない", "中継だけを通ります。つながらない日もあります", l.hidden, touch, accent) { l.hidden = !l.hidden }
        if (!came) Wide("始めて、招待コードを送る", 1, touch, accent, Modifier.padding(top = 8.dp).fillMaxWidth(), Icons.share) { l.open(onSend) }
        Spacer(Modifier.height(10.dp)); if (!came) Rule()
        head("招待コードを受け取ったとき")
        Field(l.paste, { l.paste = it }, "8けたの数字", accent, Modifier.fillMaxWidth().height(46.dp), action = ImeAction.Done, digits = true) { if (came) l.join(l.paste) }
        if (l.trouble.isNotEmpty()) CssText(l.trouble, 12.5f, red(), Modifier.padding(top = 10.dp), maxLines = 3, lineHeight = 1.45f)
        if (came) Wide("参加する", 1, touch, accent, Modifier.padding(top = 14.dp).fillMaxWidth()) { l.join(l.paste) }
    } }
}

/** Whole playlists into the queue of everyone. */
@Composable
private fun ListsWindow(m: PlayerModel, l: Lounge, behind: GraphicsLayer, touch: Touch) {
    val pal = LocalPalette.current; val accent = m.accent; val scope = rememberCoroutineScope()
    val all = m.account?.playlists?.map { Playlist(it.id, it.title, "", "", emptyList(), it.art) to it } ?: m.playlists.map { it to Item("playlist", it.id, it.title, "", art = it.face) }
    val on = remember { mutableStateListOf<String>() }; var skip by remember { mutableStateOf(true) }; var busy by remember { mutableStateOf(false) }; var note by remember { mutableStateOf("") }
    fun add() { if (busy || on.isEmpty()) return; busy = true; note = ""; scope.launch {
        try {
            val songs = ArrayList<Track>()
            // One after the other, so that they stay in order.
            for (id in on.toList()) { val i = all.first { it.first.id == id }.second; val got = m.songsOf(i); songs += got.all?.invoke() ?: got.songs }
            val there = if (skip) m.queue.mapTo(HashSet()) { it.id } else null
            val n = songs.filter { there == null || there.add(it.id) }.map { it.again() }.take((3000 - m.queue.size).coerceAtLeast(0))
            if (n.isEmpty()) note = "新しく足せる曲がありません" else { l.picking = false; if (m.put(n, false)) m.showToast(ToastInfo("キューに追加しました", "${n.size}曲", null, false)) }
        } catch (e: IOException) { note = "読み込めませんでした: ${e.message}" }
        busy = false
    } }
    Window("プレイリストを足す", behind, touch, { l.picking = false }, scrolls = false) {
        CssText("選んだ曲が、みんなのキューに入ります。", 13f, pal.sub, Modifier.padding(bottom = 10.dp))
        if (all.isEmpty()) CssText("プレイリストがありません", 13f, pal.sub, Modifier.padding(vertical = 14.dp))
        LazyColumn(Modifier.fillMaxWidth().heightIn(max = (androidx.compose.ui.platform.LocalConfiguration.current.screenHeightDp * .42f).dp)) { items(all, { it.first.id }) { (p, _) ->
            val ticked = p.id in on
            Row(Modifier.fillMaxWidth().cssTapScroll("lists-${p.id}", touch, rememberTap { if (!on.remove(p.id)) on += p.id }).semantics { contentDescription = p.title; selected = ticked }.padding(horizontal = 4.dp, vertical = 8.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                Art("list-${p.id}", p.face, 44.dp, 44.dp, 8.dp, bg = white(.08f)); CssText(p.title, 14f, pal.text, Modifier.weight(1f)); Tick(ticked, accent)
            }
        } }
        SwitchRow("もう入っている曲は飛ばす", "", skip, touch, accent) { skip = !skip }
        if (busy || note.isNotEmpty()) CssText(if (busy) "読み込み中…" else note, 12.5f, if (busy) pal.sub else red(), Modifier.padding(top = 4.dp), maxLines = 2)
        Buttons { ModalButton("キャンセル", 0, accent, touch) { l.picking = false }; ModalButton(if (on.isEmpty()) "足す" else "${on.size}件を足す", 1, accent, touch) { add() } }
    }
}
