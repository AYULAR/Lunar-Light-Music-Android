package com.ayular.lunar_light_music

import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.keyframes
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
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
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.changedToUpIgnoreConsumed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.coerceIn
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.offset
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.roundToInt

/**
 * What a phone browser keeps for `:hover` and `:active`: the last thing touched stays hovered
 * until something else is touched. The current look depends on it (the play button stays a bit
 * larger after a tap, for one).
 */
class Touch {
    var hovered by mutableStateOf<Any?>(null)
    var active by mutableStateOf<Any?>(null)
    /** Only the one that changes is composed again, not every row that asks. */
    @Composable fun isActive(key: Any): Boolean { val on = remember(this, key) { derivedStateOf { active == key } }; return on.value }
    /** Set while the more menu is open: a tap outside only closes it. Returns true when it did. */
    var intercept: (Any?) -> Boolean = { false }
}

/** The finger is gone because Android took it, for going back from the edge or home. Compose reports that as a finger lifted and already used: it must not count as a tap. */
val PointerInputChange.taken get() = changedToUpIgnoreConsumed() && isConsumed

fun Modifier.cssTap(key: Any, touch: Touch, label: String?, onTap: () -> Unit) = this
    .semantics { if (label != null) contentDescription = label; role = Role.Button; onClick { onTap(); true } }
    .pointerInput(key) {
        awaitEachGesture {
            val d = awaitFirstDown()
            d.consume()
            touch.hovered = key; touch.active = key
            var tap = true
            while (true) {
                val c = awaitPointerEvent().changes.firstOrNull { it.id == d.id } ?: break
                if (c.changedToUpIgnoreConsumed()) { if (tap && !c.taken && !touch.intercept(key)) onTap(); break }
                if ((c.position - d.position).getDistance() > viewConfiguration.touchSlop) { tap = false; touch.active = null }
            }
            touch.active = null
        }
    }

/** A small button that also answers a finger `h` and `v` beside it. It looks and is placed as if it were not there. */
fun Modifier.cssTapNear(h: Dp, v: Dp, key: Any, touch: Touch, label: String?, onTap: () -> Unit) = layout { m, c ->
    val x = h.roundToPx(); val y = v.roundToPx(); val p = m.measure(c.offset(2 * x, 2 * y))
    layout((p.width - 2 * x).coerceAtLeast(0), (p.height - 2 * y).coerceAtLeast(0)) { p.place(-x, -y) }
}.cssTap(key, touch, label, onTap).padding(h, v)

@Composable
fun rememberTap(f: () -> Unit): () -> Unit { val now = rememberUpdatedState(f); return remember { { now.value() } } }

@Composable
fun GhostButton(key: String, label: String, icon: List<IconPart>, size: Dp, iconSize: Dp, touch: Touch, on: Boolean = false, one: Boolean = false, accent: Color = Color.Unspecified, shift: Dp = 0.dp, onTap: () -> Unit) {
    val pal = LocalPalette.current
    val hover = touch.hovered == key; val active = touch.active == key
    val bg by animateColorAsState(if (on) accent.copy(alpha = .18f) else if (hover) white(.12f) else Color.Transparent, tween(250, easing = EaseCss), label = "bg")
    val s by animateFloatAsState(if (active) .94f else 1f, tween(180, easing = EaseOut), label = "scale")
    val y by animateFloatAsState(if (hover && !active) -1f else 0f, tween(180, easing = EaseOut), label = "lift")
    Box(
        Modifier.size(size).cssTap(key, touch, label, rememberTap(onTap)).graphicsLayer { scaleX = s; scaleY = s; translationY = y * density }
            .drawBehind { drawCircle(bg) },
        Alignment.Center,
    ) {
        Icon(icon, iconSize, if (on) accent else pal.text, Modifier.offset(x = shift))
        if (one) Box(
            Modifier.align(Alignment.TopEnd).padding(top = 3.dp, end = 3.dp).size(12.dp)
                .cssBox(6.dp, accent, shadows = listOf(Shadow(1.dp, 4.dp, Color.Black.copy(alpha = .35f)))),
            Alignment.Center,
        ) { CssText("1", 9f, Color(0xFF14101D), weight = 800) }
    }
}

@Composable
fun PlayButton(key: String, size: Dp, iconSize: Dp, touch: Touch, playing: Boolean, accent: Color, onTap: () -> Unit) {
    val hover = touch.hovered == key; val active = touch.active == key
    val bg by animateColorAsState(accent.copy(alpha = if (hover) .26f else .16f), tween(250, easing = EaseCss), label = "bg")
    val s by animateFloatAsState(if (active) .95f else if (hover) 1.05f else 1f, tween(180, easing = EaseOut), label = "scale")
    Box(
        Modifier.size(size).cssTap(key, touch, "再生 / 一時停止", rememberTap(onTap)).graphicsLayer { scaleX = s; scaleY = s }
            .cssBox(size / 2, bg, accent.copy(alpha = .38f)),
        Alignment.Center,
    ) { Icon(if (playing) Icons.pause else Icons.play, iconSize, LocalPalette.current.text) }
}

@Composable
private fun ActionButton(key: String, label: String, icon: List<IconPart>, iconSize: Dp, touch: Touch, accent: Color, modifier: Modifier, color: Color, onTap: () -> Unit) {
    val hover = touch.hovered == key; val active = touch.active == key
    val bg by animateColorAsState(if (active) accent.copy(alpha = .2f) else Color.Transparent, tween(250, easing = EaseCss), label = "bg")
    val s by animateFloatAsState(if (active) .97f else 1f, tween(180, easing = EaseOut), label = "scale")
    val y by animateFloatAsState(if (hover && !active) -1f else 0f, tween(180, easing = EaseOut), label = "lift")
    Box(
        modifier.height(44.dp).cssTap(key, touch, label, rememberTap(onTap)).graphicsLayer { scaleX = s; scaleY = s; translationY = y * density }
            .drawBehind { drawRoundRect(bg, cornerRadius = CornerRadius(22.dp.toPx())) },
        Alignment.Center,
    ) { Icon(icon, iconSize, color) }
}

/** Where things sit on this screen. vw and vh are the page's units: a hundredth of the screen. */
class Metrics(val width: Dp, val height: Dp, val safeTop: Dp, val safeBottom: Dp) {
    val vh = height / 100
    fun clampVh(lo: Int, k: Float, hi: Int) = (vh * k).coerceIn(lo.dp, hi.dp)
    val artH = min(width * .86f, vh * 37)
    val artTop = clampVh(20, 3.8f, 40)
    val infoTop = clampVh(20, 3.5f, 36)
    val rowTop = clampVh(20, 3.2f, 34)
    val actionsTop = clampVh(24, 3.8f, 40)
    val bottom = clampVh(24, 4f, 40) + safeBottom
}

@Composable
fun PlayerSheet(m: PlayerModel, met: Metrics, scroll: ScrollState, touch: Touch, menuOpen: Boolean, onMenu: () -> Unit, onOther: (String) -> Unit, onName: (String) -> Unit, onAnchor: (Rect) -> Unit) {
    val pal = LocalPalette.current
    var sheet by remember { mutableStateOf<LayoutCoordinates?>(null) }
    Box(Modifier.fillMaxSize().onGloballyPositioned { sheet = it }) {
        Column(
            Modifier.fillMaxSize().verticalScroll(scroll, overscrollEffect = null, enabled = scroll.maxValue > 0)
                .padding(start = 24.dp, end = 24.dp, top = 10.dp + met.safeTop, bottom = met.bottom),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Spacer(Modifier.padding(vertical = 2.dp).size(38.dp, 4.dp).drawBehind { drawRoundRect(if (pal.light) ink(.24f) else white(.28f), cornerRadius = CornerRadius(2.dp.toPx())) })
            Spacer(Modifier.height(met.artTop))
            ArtStage(m, met)
            // Kept as one picture, so that the moving things behind it do not have the words and icons painted anew each time.
            Column(Modifier.fillMaxWidth().graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }, horizontalAlignment = Alignment.CenterHorizontally) {
            Spacer(Modifier.height(met.infoTop))
            Info(m, touch, onName)
            Spacer(Modifier.height(met.rowTop))
            SeekRow(m, touch)
            Spacer(Modifier.height(met.rowTop))
            val accent = m.accent
            Row(Modifier.fillMaxWidth().height(74.dp).padding(horizontal = 2.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
                GhostButton("shuffle", "シャッフル", Icons.shuffle, 44.dp, 21.dp, touch, on = m.shuffle, accent = accent) { m.toggleShuffle() }
                GhostButton("prev", "前へ", Icons.prev, 50.dp, 24.dp, touch) { m.prev() }
                PlayButton("play", 74.dp, 32.dp, touch, m.playing, accent) { m.toggle() }
                GhostButton("next", "次へ", Icons.next, 50.dp, 24.dp, touch) { m.next() }
                GhostButton("repeat", "リピート", Icons.repeat, 44.dp, 21.dp, touch, on = m.repeat != Repeat.Off, one = m.repeat == Repeat.One, accent = accent) { m.cycleRepeat() }
            }
            Spacer(Modifier.height(met.actionsTop))
            Row(
                Modifier.fillMaxWidth().height(54.dp).cssBox(27.dp, if (pal.light) white(.5f) else pal.glass, pal.line).padding(horizontal = 6.dp + hair, vertical = 4.dp + hair),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                val w = Modifier.weight(1f)
                val liked = m.track?.id in m.liked
                ActionButton("like", "いいね", Icons.like, 21.dp, touch, accent, w, if (liked) Color(0xFFFF6B9D) else pal.text) { m.toggleLike() }
                ActionButton("add", "プレイリストに追加", Icons.add, 21.dp, touch, accent, w, pal.text) { onOther("add") }
                ActionButton("queue", "キュー", Icons.queue, 20.dp, touch, accent, w, pal.text) { onOther("queue") }
                ActionButton("lyrics", "歌詞", Icons.lyrics, 20.dp, touch, accent, w, pal.text) { onOther("lyrics") }
                ActionButton("more", "その他の操作", Icons.more, 21.dp, touch, accent, w.onGloballyPositioned { c ->
                    sheet?.let { s -> if (s.isAttached) onAnchor(s.localBoundingBoxOf(c, clipBounds = false)) }
                }, pal.text) { onMenu() }
            }
            if (m.note.isNotEmpty()) CssText(m.note, 12f, if (pal.light) Color(0xFF1E7A3C) else Color(0xFFA7E3B5), Modifier.padding(top = 10.dp).fillMaxWidth().heightIn(min = 14.dp), maxLines = 3, align = TextAlign.Center)
            }
        }
    }
}

@Composable
private fun Info(m: PlayerModel, touch: Touch, onName: (String) -> Unit) {
    val pal = LocalPalette.current
    val t = m.track
    val on = m.playing
    val dot by animateColorAsState(if (on) m.accent else Color(0xFF6F6A80), tween(400, easing = EaseCss), label = "dot")
    val glow by animateFloatAsState(if (on) .9f else 0f, tween(400, easing = EaseCss), label = "glow")
    val accent = m.accent; val comp = m.computer?.takeIf { it.name != null }; val lounge = m.lounge?.takeIf { it.on }
    val showChip = comp != null && (m.far != null || comp.moving)
    if (lounge != null) Box(Modifier.fillMaxWidth().height(36.dp), Alignment.Center) { LoungeChip(lounge, touch) }
    else if (showChip) Box(Modifier.fillMaxWidth().height(36.dp), Alignment.Center) { PlaceChip(m, comp, touch) }
    else Row(Modifier.fillMaxWidth().height(36.dp), Arrangement.spacedBy(9.dp, Alignment.CenterHorizontally), Alignment.CenterVertically) {
        Spacer(Modifier.size(7.dp).drawWithCache {
            val p = if (glow > 0f) shadowPaint(12.dp.toPx() * (glow / .9f), accent.copy(alpha = glow)) else null
            onDrawBehind {
                if (p != null) drawIntoCanvas { it.nativeCanvas.drawCircle(size.width / 2, size.height / 2, size.width / 2, p) }
                drawCircle(dot)
            }
        })
        CssText(m.status, 11f, pal.sub, spacing = .12f)
        if (comp != null && comp.there) {
            Box(Modifier.size(26.dp).cssTap("place", touch, "どこで聴くかを選ぶ", rememberTap { comp.choosing = true })
                .cssBox(99.dp, if (pal.light) white(.45f) else white(.07f), pal.line), Alignment.Center) {
                Icon(Icons.phone, 13.dp, pal.sub)
            }
        }
    }
    Spacer(Modifier.height(10.dp))
    val fs = androidx.compose.ui.platform.LocalDensity.current.fontScale
    CssText(t?.title ?: "選曲待ち", 22f, pal.text, Modifier.fillMaxWidth().heightIn(min = (22 * 2.56f * fs).dp), weight = 700, spacing = .01f, lineHeight = 1.28f, maxLines = 2, align = TextAlign.Center)
    Spacer(Modifier.height(6.dp))
    // Names lead to their pages, looking as before.
    @Composable fun name(key: String, label: String, text: String, size: Float, modifier: Modifier) = Box(modifier.fillMaxWidth(), Alignment.TopCenter) {
        val a by animateFloatAsState(if (touch.active == key) .55f else 1f, tween(150, easing = EaseCss), label = "press")
        CssText(text, size, pal.sub, Modifier.cssTap(key, touch, "$label $text", rememberTap { onName(key) }).graphicsLayer { alpha = a }, align = TextAlign.Center)
    }
    val artist = t?.artist.orEmpty()
    if (artist.isEmpty() || t?.remote != true) CssText(artist, 14.5f, pal.sub, Modifier.fillMaxWidth().heightIn(min = (14.5f * 1.35f * fs).dp), align = TextAlign.Center)
    else name("artist", "アーティスト", artist, 14.5f, Modifier.heightIn(min = (14.5f * 1.35f * fs).dp))
    if (t != null && t.album.isNotEmpty()) { if (t.known("albumId").isEmpty()) CssText(t.album, 12.5f, pal.sub, Modifier.padding(top = 3.dp).fillMaxWidth().heightIn(min = 16.dp), align = TextAlign.Center)
        else name("album", "アルバム", t.album, 12.5f, Modifier.padding(top = 3.dp).heightIn(min = 16.dp)) }
}

@Composable
private fun ArtStage(m: PlayerModel, met: Metrics) {
    val pal = LocalPalette.current
    val scope = rememberCoroutineScope()
    var shift by remember { mutableFloatStateOf(0f) }
    var back by remember { mutableStateOf<Job?>(null) }
    // Double tap: side (-1, 1), seconds so far, and a counter that restarts the flash.
    var side by remember { mutableIntStateOf(0) }
    var total by remember { mutableIntStateOf(0) }
    var flash by remember { mutableIntStateOf(0) }
    val stageW = met.width - 48.dp
    val aspect = m.cover?.aspect ?: 1f
    val frameW = min(stageW, met.artH * aspect)
    val frameH = frameW / aspect
    Box(
        Modifier.size(stageW, met.artH).pointerInput(stageW, frameW, frameH) {
            var lastSide = 0
            var lastAt = 0L
            val fw = frameW.toPx(); val fh = frameH.toPx()
            awaitEachGesture {
                val d = awaitFirstDown(requireUnconsumed = false)
                back?.cancel()
                var swipe: Boolean? = null
                var dx = 0f
                var moved = false
                while (true) {
                    val e = awaitPointerEvent()
                    val c = e.changes.firstOrNull { it.id == d.id } ?: break
                    val p = c.position - d.position
                    if (e.changes.size > 1) moved = true
                    if (c.changedToUpIgnoreConsumed()) {
                        if (swipe == true) {
                            back = scope.launch { val from = shift; animate(200f) { t -> shift = from * (1 - EaseOut.transform(t)) } }
                            if (c.taken) Unit else if (dx <= -56.dp.toPx()) m.next() else if (dx >= 56.dp.toPx()) m.prev()
                        } else if (!moved && !c.taken && c.uptimeMillis - d.uptimeMillis <= 280) {
                            val x = (c.position.x - (size.width - fw) / 2) / fw
                            val inside = x in 0f..1f && abs(c.position.y - size.height / 2f) <= fh / 2
                            val at = if (!inside) 0 else if (x < .42f) -1 else if (x > .58f) 1 else 0
                            if (at != 0) {
                                val chain = side == at && total != 0
                                if (chain || (lastSide == at && c.uptimeMillis - lastAt <= 320)) {
                                    total = if (chain) total + at * 5 else at * 5
                                    side = at; flash++
                                    m.seekBy(at * 5.0)
                                }
                                lastAt = c.uptimeMillis
                            }
                            if (inside) lastSide = at
                        }
                        break
                    }
                    if (abs(p.x) > 12.dp.toPx() || abs(p.y) > 12.dp.toPx()) moved = true
                    if (swipe == null && p.getDistance() > viewConfiguration.touchSlop && (abs(p.x) >= 10.dp.toPx() || abs(p.y) >= 10.dp.toPx())) swipe = abs(p.x) > abs(p.y) * 1.3f
                    if (swipe == true) { dx = p.x; shift = (p.x * .55f).coerceIn(-96.dp.toPx(), 96.dp.toPx()) }
                }
            }
        },
    ) {
        Box(Modifier.fillMaxSize().graphicsLayer { translationX = shift }, Alignment.Center) {
            val accent = m.accent
            // Drawn larger instead of being a layer that grows: Compose tells screen readers about every layer that moves.
            if (!m.look.low) Spacer(Modifier.fillMaxSize().drawWithCache {
                val r = size.width / 2
                val brush = Brush.radialGradient(0f to accent.copy(alpha = .42f), .55f to accent.copy(alpha = .14f), .78f to accent.copy(alpha = 0f), center = Offset(r, r), radius = r)
                onDrawBehind {
                    val b = m.viz.bass; val on = m.viz.glowing == 1; val k = if (on) 1 + b * .14f else 1f
                    scale(k, k * size.height / size.width, Offset(size.width / 2, size.height / 2)) {
                        translate(0f, (size.height - size.width) / 2) { drawRect(brush, size = Size(size.width, size.width), alpha = if (on) .72f + (b * .35f).coerceAtMost(.28f) else .82f) }
                    }
                }
            })
            val pop = remember { Animatable(1f) }
            LaunchedEffect(m.swaps) { if (m.swaps > 0) { pop.snapTo(0f); pop.animateTo(1f, tween(280, easing = EaseOut)) } }
            Box(Modifier.size(frameW, frameH).graphicsLayer { val p = pop.value; alpha = .82f + .18f * p; scaleX = .985f + .015f * p; scaleY = scaleX }
                .cssBox(22.dp, if (pal.light) white(.58f) else white(.12f), if (pal.light) ink(.14f) else white(.22f), white(.18f), listOf(
                    Shadow(24.dp, 60.dp, Color.Black.copy(alpha = .55f)), Shadow(0.dp, 42.dp, accent.copy(alpha = .20f))))) {
                val c = m.cover
                if (c != null) Canvas(Modifier.fillMaxSize().padding(6.dp + hair).clip(RoundedCornerShape(16.dp))) {
                    // object-fit: cover
                    val k = minOf(c.big.width / size.width, c.big.height / size.height); val w = (size.width * k).roundToInt(); val h = (size.height * k).roundToInt()
                    drawImage(c.big, IntOffset((c.big.width - w) / 2, (c.big.height - h) / 2), IntSize(w, h), dstSize = IntSize(size.width.roundToInt(), size.height.roundToInt()), filterQuality = FilterQuality.High)
                }
                Box(Modifier.fillMaxSize().padding(hair).clip(RoundedCornerShape(21.dp))) {
                    if (side != 0) SeekFlash(side, total, flash, Modifier.align(if (side < 0) Alignment.CenterStart else Alignment.CenterEnd).width((frameW - hair * 2) * .46f).fillMaxHeight()) { side = 0; total = 0 }
                }
            }
        }
    }
}

@Composable
private fun SeekFlash(side: Int, total: Int, flash: Int, modifier: Modifier, onDone: () -> Unit) {
    val a = remember { Animatable(0f) }; val s = remember { Animatable(.88f) }
    LaunchedEffect(flash, side) {
        a.snapTo(0f); s.snapTo(.88f)
        launch { a.animateTo(0f, keyframes { durationMillis = 620; 0f at 0 using EaseOut; 1f at 112 using EaseOut; .92f at 403 using EaseOut }) }
        launch { s.animateTo(1.04f, keyframes { durationMillis = 620; .88f at 0 using EaseOut; 1.02f at 112 using EaseOut; 1f at 403 using EaseOut }) }
        delay(650); onDone()
    }
    Column(modifier.graphicsLayer { alpha = a.value; scaleX = s.value; scaleY = s.value }.drawWithCache {
        val c = Offset(size.width * if (side < 0) .2f else .8f, size.height / 2)
        // A CSS circle reaches the farthest corner.
        val r = Offset(size.width * .8f, size.height / 2).getDistance()
        val b = Brush.radialGradient(0f to Color.Black.copy(alpha = .56f), .76f to Color.Transparent, center = c, radius = r)
        onDrawBehind { drawRect(b) }
    }, Arrangement.spacedBy(4.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
        Icon(if (side < 0) Icons.seekBack else Icons.seekAhead, 30.dp, Color.White)
        CssText("${if (total > 0) "+" else ""}${total}秒", 13f, Color.White, weight = 700, spacing = .02f)
    }
}

@Composable
private fun SeekRow(m: PlayerModel, touch: Touch) {
    val pal = LocalPalette.current
    Row(Modifier.fillMaxWidth().height(34.dp).graphicsLayer(), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
        CssText(m.curText, 12f, pal.sub, tabular = true)
        val near = touch.hovered == "seek" || touch.active == "seek"
        val grow by animateFloatAsState(if (near) 1.25f else 1f, tween(180, easing = EaseOut), label = "thumb")
        val accent = m.accent
        Spacer(Modifier.weight(1f).padding(2.dp).height(30.dp).semantics { contentDescription = "シーク" }.pointerInput(Unit) {
            val knob = 15.dp.toPx()
            fun at(x: Float) = ((x - knob / 2) / (size.width - knob) * 1000).roundToInt().coerceIn(0, 1000).toFloat()
            awaitEachGesture {
                val d = awaitFirstDown(); d.consume()
                touch.hovered = "seek"; touch.active = "seek"
                m.seekDown()
                val before = m.seekStep
                var dragging = false
                while (true) {
                    val c = awaitPointerEvent().changes.firstOrNull { it.id == d.id }
                    if (c == null || c.taken) { m.seekUp(false); break }
                    if (c.changedToUpIgnoreConsumed()) {
                        if (!dragging) { m.seekDrag(at(c.position.x)); touch.intercept(null) }
                        m.seekUp(m.seekStep != before); break
                    }
                    if (!dragging && (c.position - d.position).getDistance() > viewConfiguration.touchSlop) dragging = true
                    if (dragging) m.seekDrag(at(c.position.x))
                    c.consume()
                }
                touch.active = null
            }
        }.drawWithCache {
            val h = 4.dp.toPx(); val top = (size.height - h) / 2; val round = CornerRadius(h / 2); val knob = 15.dp.toPx() / 2
            val shadows = if (pal.light) listOf(shadowPaint(4.dp.toPx(), ink(.28f)) to 1.dp.toPx())
            else listOf(shadowPaint(4.dp.toPx(), Color.Black.copy(alpha = .5f)) to 1.dp.toPx(), shadowPaint(10.dp.toPx(), accent.copy(alpha = .85f)) to 0f)
            onDrawBehind {
                val pct = m.seekStep / 1000f
                fun part(from: Float, to: Float, c: Color) { if (to > from) clipRect(from * size.width, 0f, to * size.width, size.height) { drawRoundRect(c, Offset(0f, top), Size(size.width, h), round) } }
                part(0f, pct, accent)
                val l = m.ab
                if (l != null && m.duration > 0) {
                    val a = (l.a / m.duration).toFloat().coerceIn(0f, 1f); val b = l.b?.let { (it / m.duration).toFloat().coerceIn(0f, 1f) } ?: 1f
                    part(pct, maxOf(pct, a), pal.seekTrack)
                    part(maxOf(pct, a), maxOf(pct, b), accent.copy(alpha = if (pal.light) .65f else .45f))
                    part(maxOf(pct, b), 1f, pal.seekTrack)
                } else part(pct, 1f, pal.seekTrack)
                val c = Offset(knob + pct * (size.width - 2 * knob), size.height / 2)
                scale(grow, grow, c) {
                    drawIntoCanvas { for ((p, dy) in shadows) it.nativeCanvas.drawCircle(c.x, c.y + dy, knob, p) }
                    if (pal.light) drawCircle(ink(.12f), knob + 1.dp.toPx(), c)
                    drawCircle(Color.White, knob, c)
                }
            }
        })
        CssText(fmtTime(m.duration), 12f, pal.sub, tabular = true)
    }
}
