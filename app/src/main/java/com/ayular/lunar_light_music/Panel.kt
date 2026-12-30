package com.ayular.lunar_light_music

import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.geometry.Rect
import androidx.compose.runtime.key
import androidx.compose.runtime.staticCompositionLocalOf
import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Image
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.input.pointer.changedToUpIgnoreConsumed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.boundsInParent
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sqrt

/** The queue and lyrics sheet: which one, and where its opening or closing stands. */
@Stable
class PanelState(private val scope: CoroutineScope, private val onCover: (Boolean) -> Unit) {
    var kind by mutableStateOf(""); private set
    var shown by mutableStateOf(false); private set
    var closing by mutableStateOf(false); private set
    var y by mutableFloatStateOf(0f)
    var alpha by mutableFloatStateOf(1f); private set
    var shade by mutableFloatStateOf(0f); private set
    /** Pixels in a dp. */
    var density = 1f
    private var job: Job? = null

    fun toggle(k: String) { if (kind == k) close() else open(k) }
    fun open(k: String) {
        val fresh = !shown || closing
        kind = k; shown = true
        if (!fresh) return
        closing = false
        onCover(true)
        job?.cancel()
        y = 36 * density; alpha = 0f; shade = 0f
        job = scope.launch { animate(260f) { t -> val e = EaseOut.transform(t); y = 36 * density * (1 - e); alpha = e; shade = EaseCss.transform((t * 260 / 180).coerceAtMost(1f)) } }
    }
    fun close() {
        if (!shown || closing) return
        kind = ""; closing = true
        job?.cancel()
        val from = y; val a = alpha; val s = shade
        job = scope.launch { animate(200f) { t -> val e = EaseStandard.transform(t); y = from + 64 * density * e; alpha = a * (1 - e); shade = s * (1 - EaseCss.transform(t)) }; gone() }
    }
    private fun gone() { kind = ""; shown = false; closing = false; onCover(false) }

    fun drag(dy: Float) { job?.cancel(); alpha = 1f; shade = 1f; y = dy }
    fun release(away: Boolean, height: Float) {
        val from = y
        job = scope.launch { animate(if (away) 200f else 220f) { t -> y = from + ((if (away) height else 0f) - from) * EaseOut.transform(t) }; if (away) gone() }
    }
}

/** How a browser scrolls smoothly by script, measured in Chromium: the time grows with the root of the way. */
private val EaseScroll = CubicBezierEasing(.4f, 0f, .05f, 1f)
private suspend fun ScrollState.glideTo(to: Int, density: Float) { val d = to - value; if (d != 0) animateScrollBy(d.toFloat(), tween((sqrt(abs(d) / density) * 25.9f).roundToInt().coerceAtLeast(16), easing = EaseScroll)) }

@Composable
fun SidePanel(m: PlayerModel, state: PanelState, met: Metrics, behind: GraphicsLayer, touch: Touch, onMenu: (Track) -> Unit) {
    val pal = LocalPalette.current
    val h = minOf(met.height * .82f, met.height - met.safeTop - 24.dp)
    state.density = LocalDensity.current.density
    // Keeps its page while it slides away.
    var kind by remember { mutableStateOf(state.kind) }
    if (state.kind.isNotEmpty()) kind = state.kind
    // The song whose lyrics are being looked for by hand; the next song does not end that.
    var searching by remember { mutableStateOf<Track?>(null) }
    LaunchedEffect(kind, m.track, searching) { if (kind == "lyrics") { if (searching == null) m.openLyrics() } else searching = null }
    val dark = if (pal.light) rgba(20, 18, 32, .28f) else Color.Black.copy(alpha = .44f)
    Box(Modifier.fillMaxSize()) {
        Spacer(Modifier.fillMaxSize().graphicsLayer { alpha = state.shade }.drawBehind { drawRect(dark) }.cssTap("panel-shade", touch, null, rememberTap { state.close() }))
        Column(Modifier.align(Alignment.BottomCenter).fillMaxWidth().height(h).graphicsLayer { translationY = state.y; alpha = state.alpha }
            .glass(behind, 8.dp, 24.dp, if (pal.light) Color(0xFFF7F5FC) else Color(0xFF151420), if (pal.light) rgba(252, 251, 255, .88f) else rgba(14, 13, 22, .86f), pal.line, shadows = listOf(Shadow((-10).dp, 24.dp, Color.Black.copy(alpha = .46f))), sheet = true, veil = { dark.copy(alpha = dark.alpha * state.shade) })
            .pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume() } }
            .padding(top = hair, bottom = met.safeBottom)) {
            var head by remember { mutableStateOf<androidx.compose.ui.layout.LayoutCoordinates?>(null) }
            Row(Modifier.fillMaxWidth().height(72.dp).onPlaced { head = it }.drawBehind { val w = 38.dp.toPx(); drawRoundRect(if (pal.light) ink(.20f) else white(.24f), Offset((size.width - w) / 2, 7.dp.toPx()), Size(w, 4.dp.toPx()), CornerRadius(2.dp.toPx())) }
                .pointerInput(state) {
                    awaitEachGesture {
                        val d = awaitFirstDown(); d.consume()
                        // Counted on the screen, because the head moves along with the sheet.
                        fun onScreen(p: Offset) = head?.takeIf { it.isAttached }?.localToRoot(p)?.y ?: p.y
                        val start = onScreen(d.position)
                        var y = 0f; var speed = 0f; var at = d.uptimeMillis
                        while (true) {
                            val c = awaitPointerEvent().changes.firstOrNull { it.id == d.id }
                            if (c == null) { state.release(false, size.height.toFloat()); break }
                            if (c.changedToUpIgnoreConsumed()) { if (y > 0f || speed != 0f) state.release(!c.taken && (y > 72.dp.toPx() || (y > 30.dp.toPx() && speed > .42f)), h.toPx()); break }
                            val now = max(0f, onScreen(c.position) - start)
                            speed = (now - y) / density / max(1L, c.uptimeMillis - at); y = now; at = c.uptimeMillis
                            state.drag(y); c.consume()
                        }
                    }
                }.padding(start = 14.dp, end = 14.dp, top = 18.dp, bottom = 10.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
                Row(Modifier.cssBox(99.dp, if (pal.light) ink(.05f) else white(.06f), if (pal.light) ink(.10f) else pal.line).padding(3.dp + hair), Arrangement.spacedBy(2.dp)) {
                    for ((k, name) in listOf("queue" to "キュー", "lyrics" to "歌詞")) {
                        val on = kind == k; val lit = on || touch.hovered == "tab-$k"
                        val bg by animateColorAsState(if (on) m.accent.copy(alpha = if (pal.light) .20f else .22f) else Color.Transparent, tween(160, easing = EaseCss), label = "bg")
                        val col by animateColorAsState(if (lit) pal.text else pal.sub, tween(160, easing = EaseCss), label = "col")
                        Box(Modifier.cssTap("tab-$k", touch, "$name タブ", rememberTap { state.open(k) }).drawBehind { drawRoundRect(bg, cornerRadius = CornerRadius(size.height / 2)) }.padding(horizontal = 14.dp, vertical = 5.dp)) { CssText(name, 12f, col, weight = 600) }
                    }
                }
                Spacer(Modifier.weight(1f))
                m.lounge?.takeIf { it.on && kind == "queue" }?.let { l -> Row(Modifier.cssTap("lounge-lists", touch, "プレイリストを足す", rememberTap { l.picking = true }).cssBox(99.dp, if (pal.light) ink(.05f) else white(.06f), if (pal.light) ink(.10f) else pal.line).padding(start = 10.dp, end = 13.dp).height(32.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) { Icon(Icons.add, 15.dp, pal.text); CssText("プレイリストを足す", 12f, pal.text, weight = 600) } }
                GhostButton("panel-x", "シートを閉じる", Icons.close, 44.dp, 21.dp, touch) { state.close() }
            }
            Box(Modifier.fillMaxWidth().padding(bottom = 10.dp).height(17.dp).padding(horizontal = 16.dp)) {
                if (kind == "lyrics" && searching == null && !m.lyricsWaiting && m.lyricLines.isEmpty()) CssText(if (m.track == null) "曲を再生してください" else m.lyricsError ?: "歌詞が見つかりませんでした", 12.5f, pal.sub)
            }
            val by = searching
            if (kind == "queue") Queue(m, touch, onMenu) else if (kind != "lyrics") {} else if (by != null) LyricsSearch(m, by, touch) { searching = null }
            else if (m.lyricsError != null) Row(Modifier.fillMaxWidth().padding(top = 28.dp), Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally)) {
                SmallButton("再試行", touch, m.accent, big = true) { m.openLyrics(true) }; SmallButton("歌詞を検索", touch, m.accent, big = true) { searching = m.track }
            } else if (m.lyricsWaiting) Bones() else Lyrics(m, met, touch) { searching = m.track }
        }
    }
}

// ---- lyrics ----

private object Between : Arrangement.Horizontal {
    override val spacing = 6.dp
    override fun Density.arrange(totalSize: Int, sizes: IntArray, layoutDirection: LayoutDirection, outPositions: IntArray) = with(Arrangement.SpaceBetween) { arrange(totalSize, sizes, layoutDirection, outPositions) }
}

@Composable
private fun SmallButton(text: String, touch: Touch, accent: Color, modifier: Modifier = Modifier, big: Boolean = false, onTap: () -> Unit) {
    val pal = LocalPalette.current
    val bg by animateColorAsState(if (touch.hovered == "ly-$text") accent.copy(alpha = if (pal.light) .2f else .24f) else if (pal.light) ink(.07f) else white(.08f), tween(150, easing = EaseCss), label = "bg")
    Box(modifier.cssTapNear(3.dp, if (big) 4.dp else 11.dp, "ly-$text", touch, text, rememberTap(onTap)).drawBehind { drawRoundRect(bg, cornerRadius = CornerRadius(size.height / 2)) }.padding(horizontal = if (big) 16.dp else 8.dp, vertical = if (big) 9.dp else 3.dp), Alignment.Center) { CssText(text, if (big) 13f else 11f, pal.text, tabular = modifier != Modifier) }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Lyrics(m: PlayerModel, met: Metrics, touch: Touch, onSearch: () -> Unit) {
    val lines = m.lyricLines; val timed = m.lyricsTimed
    if (lines.isEmpty()) return
    val pal = LocalPalette.current; val accent = m.accent
    val scope = rememberCoroutineScope()
    val scroll = remember(lines) { ScrollState(0) }
    val tops = remember(lines) { IntArray(lines.size) }
    val words = rememberGraphicsLayer(); val look = LocalLook.current
    val hole = remember { android.graphics.Path() }; var bar by remember { mutableStateOf(androidx.compose.ui.geometry.Rect.Zero) }
    val context = LocalContext.current
    var viewport by remember { mutableIntStateOf(0) }
    val density = LocalDensity.current.density
    fun target(i: Int) = if (i < 0) 0 else ((tops[i] + 10 * density).roundToInt() - viewport / 2).coerceIn(0, scroll.maxValue)
    var placed by remember(lines) { mutableStateOf(false) }
    val index = m.lyricIndex
    var jumped by remember(lines) { mutableIntStateOf(-1) }
    // A finger that scrolls keeps its place for four seconds.
    var byHand by remember(lines) { mutableStateOf(-4000L) }
    LaunchedEffect(lines, index, m.lyricJump) {
        val jump = m.lyricJump
        // Counted only once it is done: opening the panel can jump again before that, which starts this over.
        if (jumped != jump) { byHand = -4000L; androidx.compose.runtime.withFrameNanos { }; scroll.scrollTo(target(index)); jumped = jump; placed = true }
        else if (m.set.on("lyricsAutoScroll") && android.os.SystemClock.uptimeMillis() - byHand > 4000) scroll.glideTo(target(index), density)
    }
    LaunchedEffect(scroll) { scroll.interactionSource.interactions.collect { if (it is androidx.compose.foundation.interaction.DragInteraction) byHand = android.os.SystemClock.uptimeMillis() } }
    Box(Modifier.fillMaxSize().clipToBounds().onPlaced { viewport = it.size.height }) {
        Column(Modifier.fillMaxSize().drawWithContent { words.record { this@drawWithContent.drawContent() }
            // The bar shows these words blurred, so the sharp ones must not be under it.
            hole.rewind(); hole.addRoundRect(bar.left, bar.top, bar.right, bar.bottom, 14.dp.toPx(), 14.dp.toPx(), android.graphics.Path.Direction.CW)
            drawIntoCanvas { val n = it.nativeCanvas; n.save(); if (android.os.Build.VERSION.SDK_INT >= 31 && look.clear && look.opacity == 1f) n.clipOutPath(hole); drawLayer(words); n.restore() } }
            .graphicsLayer { alpha = if (placed) 1f else 0f }
            .verticalScroll(scroll, overscrollEffect = null).padding(start = 18.dp, end = 18.dp, top = 10.dp, bottom = if (timed) met.height * .34f else 32.dp)) {
            Spacer(Modifier.height(if (timed) 62.76.dp + met.height * .1f else (33.1f + lineOf(11f)).dp))
            ExactColumn({ h -> val line = m.set.num("lyricsFontSize") * 1.95f * density; val pad = 18 * density; pad + ((h - pad) / line).roundToInt() * line }) { lines.forEachIndexed { i, l ->
                val on = i == index; val hover = timed && touch.hovered == "line-$i"
                val a by animateFloatAsState(if (hover || !timed) .92f else if (on) 1f else .58f, tween(450, easing = EaseCss), label = "alpha")
                val s by animateFloatAsState(if (on) 1.06f else .985f, tween(450, easing = EaseOut), label = "scale")
                val col by animateColorAsState(if (on || !timed) pal.text else pal.sub, tween(450, easing = EaseCss), label = "color")
                val flat by animateColorAsState(if (hover) accent.copy(alpha = .1f) else accent.copy(alpha = 0f), tween(450, easing = EaseCss), label = "bg")
                Box(Modifier.fillMaxWidth().onPlaced { tops[i] = (it.positionInParent().y + it.parentLayoutCoordinates!!.parentLayoutCoordinates!!.localPositionOf(it.parentLayoutCoordinates!!).y).roundToInt() }.graphicsLayer { alpha = a; scaleX = s; scaleY = s }.then(if (timed) Modifier.cssTapScroll("line-$i", touch, rememberTap { m.seekToLyric(l) }) else Modifier)
                    .drawBehind {
                        val r = CornerRadius(14.dp.toPx())
                        drawRoundRect(flat, cornerRadius = r)
                        if (on && !hover) drawRoundRect(Brush.horizontalGradient(listOf(accent.copy(alpha = 0f), accent.copy(alpha = .16f), accent.copy(alpha = 0f))), cornerRadius = r)
                    }.padding(horizontal = 14.dp, vertical = 9.dp)) {
                    // An empty line keeps only its padding.
                    if (l.text.isNotEmpty()) CssText(l.text, m.set.num("lyricsFontSize"), col, Modifier.fillMaxWidth(), weight = if (on) 650 else 400, lineHeight = 1.95f, maxLines = 20, align = TextAlign.Center, glow = accent.copy(alpha = .35f), glowBlur = if (on) 22f else 0f)
                }
            } }
        }
        FlowRow(Modifier.padding(start = 18.dp, end = 18.dp, top = 16.dp).fillMaxWidth().onPlaced { bar = it.boundsInParent() }
            .glass(words, 10.dp, 14.dp, if (pal.light) Color(0xFFF7F5FC) else Color(0xFF151420), if (pal.light) rgba(252, 251, 255, .74f) else rgba(18, 16, 28, .76f), if (pal.light) ink(.12f) else white(.1f), local = true)
            .pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume() } }.padding(horizontal = 10.dp + hair, vertical = 6.dp + hair), Between, Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
            Box(Modifier.drawBehind { drawRoundRect(if (pal.light) ink(.07f) else white(.07f), cornerRadius = CornerRadius(size.height / 2)) }.padding(horizontal = 8.dp, vertical = 2.dp)) { CssText(if (timed) "同期歌詞" else "テキスト歌詞", 11f, if (pal.light) pal.text else pal.sub, spacing = .04f) }
            if (timed) SmallButton("現在位置へ", touch, accent) { byHand = -4000L; scope.launch { scroll.glideTo(target(m.lyricIndex), density) } }
            SmallButton("コピー", touch, accent) {
                context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("歌詞", lines.joinToString("\n") { it.text }))
                m.showToast(ToastInfo("歌詞をコピーしました", m.track?.title.orEmpty(), null, false))
            }
            SmallButton("歌詞を検索", touch, accent) { onSearch() }
            // Large steps outside, fine ones next to the value.
            if (timed) Row(Modifier.fillMaxWidth(), Between, Alignment.CenterVertically) {
                val off = m.track?.let { m.lyricOffsets[it.id] } ?: 0.0
                for ((by, name) in listOf(-5.0 to "−5", -1.0 to "−1", -.25 to "−0.25")) SmallButton(name, touch, accent, Modifier.widthIn(min = 34.dp)) { m.nudgeLyrics(by) }
                SmallButton(if (abs(off) < 1e-4) "±0.00s" else "%+.2fs".format(java.util.Locale.ROOT, off).replace('-', '−'), touch, accent, Modifier.widthIn(min = 64.dp)) { m.nudgeLyrics(null) }
                for ((by, name) in listOf(.25 to "+0.25", 1.0 to "+1", 5.0 to "+5")) SmallButton(name, touch, accent, Modifier.widthIn(min = 34.dp)) { m.nudgeLyrics(by) }
            }
        }
    }
}

/** While the lyrics are being fetched; shown only when that takes a moment. */
@Composable
private fun Bones() {
    val pal = LocalPalette.current
    var late by remember { mutableStateOf(false) }
    val x = remember { Animatable(0f) }
    LaunchedEffect(Unit) { delay(120); late = true; if (!pal.light) while (!quick) { x.snapTo(0f); x.animateTo(1f, tween(1500, easing = CubicBezierEasing(.42f, 0f, .58f, 1f))) } }
    if (late) Column(Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 10.dp)) {
        for (w in intArrayOf(82, 64, 75, 48, 70, 58, 85, 52, 68, 44, 76, 60)) Spacer(Modifier.padding(bottom = 18.dp).fillMaxWidth(w / 100f).height(14.dp).drawBehind {
            val r = CornerRadius(6.dp.toPx())
            if (pal.light) drawRoundRect(ink(.08f), cornerRadius = r) else {
                val from = -size.width * (1.2f - 2.4f * x.value)
                drawRoundRect(Brush.linearGradient(.4f to white(.07f), .5f to white(.17f), .6f to white(.07f), start = Offset(from, 0f), end = Offset(from + 2 * size.width, 0f)), cornerRadius = r)
            }
        })
    }
}

/** A tap inside something that scrolls: moving hands the finger over to the scrolling. */
fun Modifier.cssTapScroll(key: String, touch: Touch, onTap: () -> Unit) = pointerInput(key) {
    awaitEachGesture {
        val d = awaitFirstDown()
        touch.hovered = key; touch.active = key
        while (true) {
            val c = awaitPointerEvent().changes.firstOrNull { it.id == d.id } ?: break
            if (c.isConsumed || (c.position - d.position).getDistance() > viewConfiguration.touchSlop) { if (touch.hovered == key) touch.hovered = null; break }
            if (c.changedToUpIgnoreConsumed()) { c.consume(); onTap(); break }
        }
        touch.active = null
    }
}

// ---- queue ----

/** now-bars.js: each bar glides through its own loop of heights, fifteen steps a second. */
private fun glide(vararg moves: Pair<Int, Float>): FloatArray {
    var from = moves.last().second
    return moves.flatMap { (n, to) -> val f = from; from = to; (1..n).map { f + (to - f) * (1 - cos(PI * it / n).toFloat()) / 2 } }.toFloatArray()
}
private val BARS = arrayOf(
    glide(3 to .82f, 5 to .34f, 4 to .6f, 5 to .26f, 3 to .94f, 6 to .42f, 3 to .7f, 5 to .3f, 4 to .86f, 4 to .5f, 3 to .66f, 6 to .22f, 4 to .76f, 6 to .38f, 3 to .58f, 5 to .28f),
    glide(4 to .7f, 4 to .46f, 3 to 1f, 6 to .36f, 4 to .78f, 5 to .52f, 3 to .88f, 7 to .3f, 4 to .64f, 4 to .44f, 4 to .96f, 6 to .4f, 3 to .72f, 5 to .24f, 4 to .84f, 5 to .48f),
    glide(3 to .56f, 4 to .24f, 3 to .74f, 5 to .4f, 3 to .62f, 4 to .2f, 4 to .88f, 5 to .32f, 3 to .5f, 4 to .28f, 3 to .8f, 6 to .18f, 3 to .6f, 4 to .36f, 4 to .7f, 5 to .26f, 3 to .46f, 4 to .22f, 4 to .66f, 5 to .3f),
)

val LocalBars = staticCompositionLocalOf<BarsAbove?> { null }

/** Each bar is painted once and then only moved: painting anything anew repaints the whole window. */
@Composable
private fun ThreeBars(accent: Color, lead: Dp, width: Dp, high: (Int) -> Float) = Box(Modifier.size(width, 14.dp).graphicsLayer { clip = true }) {
    for (i in 0..2) Spacer(Modifier.absoluteOffset(lead + 5.5.dp * i).size(3.dp, 14.dp).graphicsLayer { translationY = (1 - high(i)) * size.height }
        .drawBehind { drawRoundRect(Brush.verticalGradient(listOf(accent, accent.copy(alpha = .6f)), 0f, size.height), cornerRadius = CornerRadius(2.dp.toPx())) })
}

@Composable
fun NowBars(playing: Boolean, accent: Color, lead: Dp = 8.dp, width: Dp = 24.dp) {
    var step by remember { mutableIntStateOf(-1) }
    val lie = remember { Animatable(1f) }
    val from = remember { FloatArray(3) { .36f } }
    val above = LocalBars.current; val dens = LocalDensity.current; val color by rememberUpdatedState(accent)
    val here = remember { arrayOfNulls<LayoutCoordinates>(1) }
    var aside by remember { mutableStateOf(false) } // Shown by a surface above the window.
    LaunchedEffect(playing, above) {
        if (playing && !quick) {
            lie.snapTo(0f); var last = Offset.Unspecified; var rests = 0; var surface: BarsSurface? = null
            try {
                while (true) {
                    if (above?.unseen?.invoke() != true) {
                        for (i in 0..2) from[i] = BARS[i][(step + 1) % BARS[i].size]
                        step++
                        val c = here[0]
                        if (above?.host != null && c != null && c.isAttached) {
                            val at = c.positionInWindow(); val seen = c.boundsInWindow()
                            rests = if (at == last && !above.down && !above.covered()) rests + 1 else 0; last = at
                            if (rests < 6) surface?.away() else {
                                if (surface == null) surface = above.add { aside = it }
                                surface?.place(android.graphics.Rect(seen.left.roundToInt(), seen.top.roundToInt(), seen.right.roundToInt(), minOf(seen.bottom, above.bottom()).roundToInt()))
                                with(dens) { surface?.step(at.x, at.y, lead.toPx(), 14.dp.toPx(), 1.dp.toPx(), color.toArgb(), from) }
                                if (surface?.shown == true) above.stepped()
                            }
                        }
                    } else { rests = 0; surface?.away() }
                    delay(1000 / 15)
                }
            } finally { surface?.let { above?.remove(it) }; aside = false }
        } else if (step >= 0) lie.animateTo(1f, tween(400, easing = CubicBezierEasing(0f, 0f, .58f, 1f)))
    }
    Box(Modifier.size(width, 14.dp).onGloballyPositioned { here[0] = it }) {
        if (!aside) ThreeBars(accent, lead, width) { i -> step; from[i] + (.36f - from[i]) * lie.value }
    }
}

/** A row being carried: `from` is where it was, `to` where it would land among the others. */
private class Carry(val track: Track, val from: Int, val to: Int, val top: Float, val height: Float)

@Composable
private fun Queue(m: PlayerModel, touch: Touch, onMenu: (Track) -> Unit) {
    val pal = LocalPalette.current; val accent = m.accent
    val scope = rememberCoroutineScope()
    val context = LocalDensity.current
    val current = m.queue.indexOf(m.track)
    val list = rememberLazyListState(if (current >= 0) current + 1 else 0, with(context) { if (current >= 0) -90.dp.roundToPx() else 0 }.coerceAtLeast(0))
    LaunchedEffect(m.track) { if (current >= 0) list.scrollToItem(current + 1, with(context) { -(90 - 6).dp.roundToPx() }) }
    var carry by remember { mutableStateOf<Carry?>(null) }
    var carryY by remember { mutableFloatStateOf(0f) }
    val now = rememberUpdatedState(m.queue.toList())
    val heights = remember { HashMap<Any, Int>() }

    Box(Modifier.fillMaxSize().clipToBounds().pointerInput(Unit) {
        val gap = 8.dp.toPx(); val pad = 12.dp.toPx()
        awaitEachGesture {
            val d = awaitFirstDown(requireUnconsumed = false)
            val hit = list.layoutInfo.visibleItemsInfo.firstOrNull { it.index > 0 && d.position.y - list.layoutInfo.beforeContentPadding in it.offset.toFloat()..(it.offset + it.size).toFloat() } ?: return@awaitEachGesture
            val from = hit.index - 1
            val t = now.value.getOrNull(from) ?: return@awaitEachGesture
            val x = d.position.x
            val handle = t !== m.track && x > size.width - pad - 40.dp.toPx()
            if (!handle) {
                if (t !== m.track && x > size.width - pad - 80.dp.toPx()) return@awaitEachGesture // The row's menu button.
                val early = withTimeoutOrNull(320) {
                    while (true) { val c = awaitPointerEvent().changes.firstOrNull { it.id == d.id } ?: break; if (c.changedToUpIgnoreConsumed() || c.isConsumed || (c.position - d.position).getDistance() > 8.dp.toPx()) break }
                    true
                }
                if (early != null) return@awaitEachGesture
            } else d.consume()
            // Where the middle of every other row is, counted from the first row's top.
            for (v in list.layoutInfo.visibleItemsInfo) heights[v.key] = v.size
            val hs = now.value.map { (heights[it.uid] ?: hit.size) + 0f }
            var top = 0f; val mids = ArrayList<Float>(); var own = 0f
            for (i in hs.indices) { if (i == from) own = top else mids += top + (hs[i] - gap) / 2; top += hs[i] }
            val lead = list.layoutInfo.beforeContentPadding
            val start = hit.offset + lead - own // Screen position of the first row's top.
            touch.active = null; touch.hovered = null
            carryY = 0f; carry = Carry(t, from, from, (hit.offset + lead).toFloat(), hit.size - gap)
            var finger = d.position.y; var rolled = 0f
            fun place() {
                carryY = finger - d.position.y
                val y = finger + rolled - start; val up = carryY < 0
                val to = mids.indexOfFirst { if (up) y <= it else y < it }.let { if (it < 0) mids.size else it }
                carry?.let { c -> if (c.to != to) carry = Carry(c.track, c.from, to, c.top, c.height) }
            }
            // Rolls only while the finger is near an edge, so a still hand asks for no frames.
            val edge = 48.dp.toPx()
            fun step() = if (finger < edge) -max(4.dp.toPx(), (edge - finger) * .35f) else if (finger > size.height - edge) max(4.dp.toPx(), (finger - size.height + edge) * .35f) else 0f
            var roll: Job? = null
            fun edgeRoll() { if (step() != 0f && roll?.isActive != true) roll = scope.launch {
                while (true) { androidx.compose.runtime.withFrameNanos { }; val by = step(); if (by == 0f) break; val went = list.scrollBy(by); if (went == 0f) break; rolled += went; place() }
            } }
            var ok = false
            while (true) {
                val c = awaitPointerEvent(androidx.compose.ui.input.pointer.PointerEventPass.Initial).changes.firstOrNull { it.id == d.id } ?: break
                if (c.taken) break
                c.consume()
                if (c.changedToUpIgnoreConsumed()) { ok = true; break }
                finger = c.position.y; place(); edgeRoll()
            }
            roll?.cancel()
            val c = carry; carry = null
            if (ok && c != null && c.to != c.from && m.queue.getOrNull(c.from) === c.track && c.to < m.queue.size) { // The queue can have changed under the finger.
                m.move(c.from, c.to); m.flash = c.track }
        }
    }) {
        val c = carry
        // While one is carried, its place is held by a dashed gap at the landing spot.
        val rows: List<Track?> = if (c == null || m.queue.getOrNull(c.from) !== c.track || c.to >= m.queue.size) m.queue else m.queue.toMutableList<Track?>().also { it.removeAt(c.from); it.add(c.to, null) }
        LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(12.dp, 6.dp, 12.dp, 16.dp), flingBehavior = rememberGlide(), userScrollEnabled = c == null, overscrollEffect = null) {
            item(key = "head") {
                Row(Modifier.fillMaxWidth().padding(bottom = 9.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Spacer(Modifier.absoluteOffset(y = 1.5.dp).size(18.dp, 3.dp).drawWithCache { val p = shadowPaint(10.dp.toPx(), accent.copy(alpha = .8f)); onDrawBehind { drawIntoCanvas { it.nativeCanvas.drawRoundRect(0f, 0f, size.width, size.height, size.height, size.height, p) }; drawRoundRect(accent, cornerRadius = CornerRadius(size.height / 2)) } })
                        CssText("キュー (${m.queue.size}曲)", 16f, pal.text, Modifier.padding(start = 10.6.dp), weight = 700, spacing = .04f)
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        val lounge = m.lounge?.takeIf { it.on }
                        for (name in listOfNotNull("現在位置へ", if (lounge?.guest == true) null else "すべて削除")) {
                            val on = touch.hovered == "q-$name"
                            Box(Modifier.cssTapNear(3.dp, 9.dp, "q-$name", touch, name, rememberTap { if (name == "現在位置へ") scope.launch { list.animateScrollToItem(m.queue.indexOf(m.track) + 1, with(context) { -(90 - 6).dp.roundToPx() }) } else m.clearUpcoming() })
                                .drawBehind { if (on) drawRoundRect(white(.10f), cornerRadius = CornerRadius(8.dp.toPx())) }.padding(horizontal = 8.dp, vertical = 4.dp)) { CssText(name, 11f, if (on) pal.text else pal.sub) }
                        }
                    }
                }
            }
            itemsIndexed(rows, key = { _, t -> t?.uid ?: "gap" }) { i, t ->
                if (t == null) Spacer(Modifier.padding(bottom = 8.dp).fillMaxWidth().height(with(context) { c!!.height.toDp() }).drawBehind {
                    val w = 1.5.dp.toPx(); val r = CornerRadius(12.dp.toPx())
                    drawRoundRect(accent.copy(alpha = .10f), cornerRadius = r)
                    drawRoundRect(accent.copy(alpha = .8f), Offset(w / 2, w / 2), Size(size.width - w, size.height - w), r, Stroke(w, pathEffect = PathEffect.dashPathEffect(floatArrayOf(2 * w, 2 * w))))
                }) else {
                    val number = if (c == null) i else if (i > c.to || i < c.to) m.queue.indexOf(t) else i
                    Box(Modifier.padding(bottom = 8.dp)) { QueueRow(m, t, number, touch, null, m.flash === t, onMenu) }
                }
            }
            if (m.pass.out.isNotEmpty()) item("passed") { PassedCard(m, touch) }
        }
        if (c != null) Box(Modifier.absoluteOffset { IntOffset(0, (c.top + carryY).roundToInt()) }.padding(horizontal = 12.dp).fillMaxWidth()
            // Outside the row's own see-through layer, which would cut it off.
            .cssBox(12.dp, Color.Transparent, shadows = listOf(Shadow(8.dp, 20.dp, Color.Black.copy(alpha = .42f))))) { QueueRow(m, c.track, c.from, touch, c, false, onMenu) }
    }
    LaunchedEffect(m.flash) { if (m.flash != null) { delay(3200); m.flash = null } }
}

@Composable
private fun QueueRow(m: PlayerModel, t: Track, i: Int, touch: Touch, carried: Carry?, flash: Boolean, onMenu: (Track) -> Unit) {
    val pal = LocalPalette.current; val accent = m.accent
    val cur = t === m.track; val key = "queue-${t.uid}"
    val hover = touch.hovered == key && carried == null
    // The full cover would be far too much for a long queue.
    val px = with(LocalDensity.current) { 44.dp.toPx().roundToInt() }
    var pic by remember(t) { mutableStateOf(if (t.remote) Thumbs.cached(t.id, px) else m.covers.cached(t)?.thumb) }
    LaunchedEffect(t, Online.back) { if (pic == null) pic = if (t.remote) Thumbs.load(t.id, px, t.art) else m.covers.load(t)?.thumb }
    val come = remember { Animatable(if (carried != null || flash) 1f else 0f) }
    LaunchedEffect(Unit) { come.animateTo(1f, tween(220, easing = EaseOut)) }
    val press by animateFloatAsState(if (touch.active == key) .985f else 1f, tween(100, easing = EaseCss), label = "press")
    val bg by animateColorAsState(if (hover && !cur) ink(.08f) else ink(0f), tween(220, easing = EaseCss), label = "bg")
    val ring = remember { Animatable(1f) }
    LaunchedEffect(flash) { if (flash) repeat(2) { ring.snapTo(0f); ring.animateTo(1f, tween(1500, easing = CubicBezierEasing(0f, 0f, .58f, 1f))) } }
    val r = if (carried != null || flash) 12.dp else 16.dp
    Row(Modifier.fillMaxWidth().graphicsLayer {
        if (carried != null) { scaleX = 1.01f; scaleY = 1.01f; alpha = .96f } else { alpha = come.value; translationY = (1 - come.value) * 8 * density; scaleX = press; scaleY = press }
    }.then(if (!cur) Modifier else Modifier.drawBehind { if (carried != null) drawRoundRect(if (pal.light) Color.White else Color(0xFF1D1B2C), cornerRadius = CornerRadius(r.toPx())); drawRoundRect(Brush.horizontalGradient(listOf(accent.copy(alpha = .22f), accent.copy(alpha = .07f))), cornerRadius = CornerRadius(r.toPx())) })
        .drawBehind { val f = ring.value; if (f < 1f) { val w = 2.dp.toPx() * (1 - f); drawRoundRect(accent.copy(alpha = .95f * (1 - f)), Offset(-w / 2, -w / 2), Size(size.width + w, size.height + w), CornerRadius(r.toPx() + w / 2), Stroke(w)) } }
        .cssBox(r, if (carried != null && !cur) (if (pal.light) Color.White else Color(0xFF1D1B2C)) else bg,
            if (cur) accent.copy(alpha = .4f) else if (carried != null) accent.copy(alpha = if (pal.light) .4f else .35f) else if (hover) pal.line else Color.Transparent,
            if (cur) white(.08f) else if (hover) white(.10f) else Color.Transparent,
            emptyList())
        .cssTapScroll(key, touch, rememberTap { m.select(t) }).semantics { contentDescription = "キューの曲 ${t.title}" }
        .padding(horizontal = 6.dp + hair, vertical = 7.dp + hair), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        if (cur) NowBars(m.reallyPlaying, accent)
        else CssText("${i + 1}".padStart(2, '0'), 11f, pal.sub, Modifier.width(20.dp).graphicsLayer { alpha = .7f }, align = TextAlign.End, tabular = true)
        val wide = pic?.let { it.width / it.height.toFloat() > 1.3f } == true
        Box(Modifier.size(if (wide) 64.dp else 44.dp, if (wide) 40.dp else 44.dp).clip(RoundedCornerShape(12.dp)).drawWithContent {
            drawRect(white(.06f)); drawContent(); val w = kotlin.math.floor(1.dp.toPx()).coerceAtLeast(1f)
            drawRoundRect(if (pal.light) rgba(24, 20, 40, .08f) else white(.08f), Offset(w / 2, w / 2), Size(size.width - w, size.height - w), CornerRadius(12.dp.toPx() - w / 2), Stroke(w))
        }) { pic?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop, filterQuality = FilterQuality.High) } }
        Column(Modifier.weight(1f)) { CssText(t.title, 15f, if (cur) pal.readable(accent) else pal.text, weight = 600); CssText(t.artist, 12.5f, pal.sub, Modifier.padding(top = 2.dp)) }
        // Who added it.
        m.lounge?.let { l -> l.by.getOrNull(i)?.let { n -> l.people.firstOrNull { it.n == n } } }?.let { Face(it.copy(here = true), 20.dp) }
        if (!cur) {
            Box(Modifier.size(32.dp, 36.dp).cssTapNear(4.dp, 8.dp, "dots-${t.uid}", touch, "曲のメニュー", rememberTap { onMenu(t) }).graphicsLayer { alpha = .72f }, Alignment.Center) { Icon(Icons.dots, 18.dp, pal.sub) }
            Box(Modifier.size(32.dp, 36.dp).semantics { contentDescription = "ドラッグで並べ替え" }.graphicsLayer { alpha = .72f }, Alignment.Center) { Icon(Icons.handle, 18.dp, pal.sub) }
        }
    }
}
