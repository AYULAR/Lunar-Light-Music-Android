package com.ayular.lunar_light_music

import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.platform.LocalView
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Image
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.snapping.SnapPosition
import androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.changedToUpIgnoreConsumed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sign

/** What a row or card can do. */
class Actions(val open: (Item) -> Unit, val menu: (Item) -> Unit, val next: (Item) -> Unit, val queue: (Item) -> Unit, val sheet: (List<Pair<String, () -> Unit>>) -> Unit = {}, /** Where several songs can be chosen. */ val choice: Choice? = null, /** This has been on screen for a moment. */ val seen: suspend (Item) -> Unit = {})

@Composable
private fun Actions.Watch(i: Item) { if (!i.playable) LaunchedEffect(i.kind, i.id) { delay(500); seen(i) } }

/** The way a screen's parts come in one after another (rowIn). Read while drawing only. */
private class Entrance(val clock: State<Float>, val fade: Boolean)
private fun Modifier.enter(e: Entrance, delay: Int) = graphicsLayer {
    val t = e.clock.value
    if (e.fade) alpha = EaseFade.transform((t / 180).coerceIn(0f, 1f))
    else { val p = EaseOut.transform(((t - delay) / 220).coerceIn(0f, 1f)); alpha = p; translationY = (1 - p) * 8 * density }
}
private val EaseFade = CubicBezierEasing(0f, 0f, .58f, 1f)
private val EaseInOut = CubicBezierEasing(.42f, 0f, .58f, 1f)

/** Height of row `i` of a list whose rows are `pitch` high: whole pixels that add up as fractions do. */
@Composable
private fun slot(i: Int, pitch: Dp): Dp = with(LocalDensity.current) { val p = pitch.toPx(); (((i + 1) * p).roundToInt() - (i * p).roundToInt()).toDp() }

private const val PRESS_MS = 100L

/** A tap in a list, or a long press; the finger may still scroll. */
fun Modifier.cssPress(key: String, touch: Touch, onLong: () -> Unit, onTap: () -> Unit, hold: Long = 0) = semantics { role = Role.Button; onClick { onTap(); true } }.pointerInput(key) {
    awaitEachGesture {
        val d = awaitFirstDown()
        var tapped = false; var pressed = false
        fun press() { pressed = true; touch.hovered = key; touch.active = key }
        // Like a browser, lit only once the finger has rested or tapped: a finger that starts to scroll changes nothing.
        val follow: suspend AwaitPointerEventScope.() -> Boolean = {
            while (true) {
                val c = awaitPointerEvent().changes.firstOrNull { it.id == d.id } ?: break
                if (c.isConsumed || (c.position - d.position).getDistance() > viewConfiguration.touchSlop) { if (pressed && touch.hovered == key) touch.hovered = null; break }
                if (c.changedToUpIgnoreConsumed()) { c.consume(); tapped = true; break }
            }
            true
        }
        val rest = PRESS_MS
        var ended = withTimeoutOrNull(rest, follow)
        if (ended == null) { press(); ended = withTimeoutOrNull(maxOf(hold, viewConfiguration.longPressTimeoutMillis) - rest, follow) }
        if (tapped && !pressed) press()
        touch.active = null
        if (tapped) onTap() else if (ended == null) {
            onLong()
            while (true) { val e = awaitPointerEvent(); e.changes.forEach { it.consume() }; if (e.changes.all { !it.pressed }) break }
        }
    }
}

@Composable
fun Art(id: String, art: Picture?, width: Dp, height: Dp, radius: Dp, modifier: Modifier = Modifier, border: Boolean = false, shadows: List<Shadow> = emptyList(), bg: Color = Color.Transparent) {
    val pal = LocalPalette.current
    val px = with(LocalDensity.current) { max(width.toPx(), height.toPx()).roundToInt() }
    var img by remember(id, px) { mutableStateOf(Thumbs.cached(id, px)) }
    LaunchedEffect(id, px, Online.back) { if (art != null) for (wait in longArrayOf(0, 2000, 8000)) { if (img != null) break; delay(wait); img = Thumbs.load(id, px, art) } }
    val h = if (border) hair else 0.dp
    Box(modifier.size(width, height).cssBox(radius, bg, if (border) pal.line else Color.Transparent, shadows = shadows).padding(h).clip(RoundedCornerShape(max(0f, (radius - h).value).dp))) {
        img?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop, filterQuality = FilterQuality.Low) }
    }
}

/** The three dots of a row or card. */
@Composable
private fun Dots(i: Item, key: String, touch: Touch, size: Dp, height: Dp, a: Actions, modifier: Modifier = Modifier, card: Boolean = false) {
    val pal = LocalPalette.current
    Box(modifier.size(size, height).cssTapNear(if (card) 6.dp else 2.dp, if (card) 6.dp else 11.dp, "dots-$key", touch, "メニュー ${i.title}", rememberTap { a.menu(i) }).graphicsLayer { alpha = if (card) .88f else .72f }
        .drawBehind { if (card) drawCircle(rgba(10, 9, 16, .55f)) }, Alignment.Center) { Icon(Icons.dots, 18.dp, pal.sub) }
}

// ---- swiping a song row (row-swipe.js) ----

private val HintNext = icon("M4 6l9 6-9 6V6Zm11 0h3v12h-3V6Z")
private val HintQueue = icon("M4 6h12v2H4V6Zm0 5h12v2H4v-2Zm0 5h8v2H4v-2Zm13-1v-3h2v3h3v2h-3v3h-2v-3h-3v-2h3Z")

@Composable
private fun Swipe(i: Item, a: Actions, modifier: Modifier, swipes: Boolean = true, content: @Composable () -> Unit) {
    if (!swipes || !i.playable || a.choice?.on == true) { Box(modifier) { content() }; return }
    val m = i; val accent = LocalAccent.current; val pal = LocalPalette.current
    var dx by remember { mutableFloatStateOf(0f) }; var shown by remember { mutableStateOf(0) } // -1 queue, 1 next
    var ready by remember { mutableStateOf(false) }
    val back = remember { Animatable(0f) }; val fade = remember { Animatable(1f) }
    val scope = rememberCoroutineScope(); val now = rememberUpdatedState(a)
    fun offset(w: Float, need: Float): Float { val over = abs(dx) - need; return if (over <= 0) dx else sign(dx) * (need + over * .35f) }
    val view = LocalView.current; val at = remember { arrayOfNulls<LayoutCoordinates>(1) }
    Box(modifier.onPlaced { at[0] = it }.pointerInput(m.id) {
        awaitEachGesture {
            val d = awaitFirstDown(requireUnconsumed = false)
            val need = (size.width * .24f).coerceIn(56.dp.toPx(), 96.dp.toPx())
            var locked = false; var from = 0f
            // At the sides of the screen the finger wants to go back.
            @Suppress("DEPRECATION") val edges = view.rootWindowInsets?.systemGestureInsets
            val x0 = d.position.x + (at[0]?.takeIf { it.isAttached }?.positionInWindow()?.x ?: 0f)
            if (edges != null && (x0 < edges.left || x0 > view.width - edges.right)) return@awaitEachGesture
            while (true) {
                val e = awaitPointerEvent(); val c = e.changes.firstOrNull { it.id == d.id }
                if (c == null || e.changes.size > 1 || c.changedToUpIgnoreConsumed()) {
                    if (locked) {
                        val act = if (c == null || c.taken || e.changes.size > 1) 0 else if (dx >= need) 1 else if (dx <= -need) -1 else 0
                        val x = offset(size.width.toFloat(), need); c?.consume()
                        scope.launch { back.snapTo(x); dx = 0f; launch { fade.animateTo(0f, tween(200, easing = EaseCss)) }; back.animateTo(0f, tween(220, easing = EaseOut)); shown = 0 }
                        if (act > 0) now.value.next(m) else if (act < 0) now.value.queue(m)
                    }
                    break
                }
                val p = c.position - d.position
                if (!locked) {
                    // A thumb scrolls in an arc: only a finger that goes clearly sideways moves the row.
                    if (c.isConsumed || abs(p.y) > 8.dp.toPx() && abs(p.x) < abs(p.y) * 2.5f) break
                    if (abs(p.x) < 20.dp.toPx()) continue
                    if (abs(p.x) < abs(p.y) * 2.5f) break
                    locked = true; from = c.position.x; dx = 0f; shown = if (p.x > 0) 1 else -1; scope.launch { back.snapTo(0f); fade.snapTo(1f) }
                } else dx = c.position.x - from
                // It turned into scrolling after all.
                if (abs(p.y) > 24.dp.toPx() && abs(p.y) > abs(p.x) * .7f) { c.consume(); scope.launch { back.snapTo(offset(size.width.toFloat(), need)); dx = 0f; launch { fade.animateTo(0f, tween(200, easing = EaseCss)) }; back.animateTo(0f, tween(220, easing = EaseOut)); shown = 0 }; break }
                if (dx != 0f) shown = if (dx > 0) 1 else -1
                ready = abs(dx) >= need
                c.consume()
            }
        }
    }) {
        if (shown != 0) {
            val next = shown > 0; val col = if (ready) accent else pal.sub
            Row(Modifier.matchParentSize().graphicsLayer { alpha = fade.value }.drawWithContent {
                val need = (size.width * .24f).coerceIn(56.dp.toPx(), 96.dp.toPx()); val x = abs(if (dx != 0f) offset(size.width, need) else back.value)
                clipRect(if (next) 0f else size.width - x, right = if (next) x else size.width) { drawRoundRect(accent.copy(alpha = if (ready) .24f else .12f), cornerRadius = CornerRadius(15.dp.toPx())); this@drawWithContent.drawContent() }
            }.padding(horizontal = 12.dp), Arrangement.spacedBy(6.dp, if (next) Alignment.Start else Alignment.End), Alignment.CenterVertically) {
                if (next) Icon(HintNext, 20.dp, col)
                CssText(if (next) "次に再生" else "キューへ", 12f, col, weight = 600)
                if (!next) Icon(HintQueue, 20.dp, col)
            }
        }
        Box(Modifier.fillMaxSize().graphicsLayer { val need = (size.width * .24f).coerceIn(56.dp.toPx(), 96.dp.toPx()); translationX = if (dx != 0f) offset(size.width, need) else back.value }) { content() }
    }
}

// ---- rows, tiles and cards ----

private val KIND = mapOf("artist" to "アーティスト", "album" to "アルバム", "playlist" to "プレイリスト")

/** A video's picture is lower than its two lines where the letters are tall. */
private val videoHeight: Dp @Composable get() = max(55.52f, 17.53f + lineOf(15f) + lineOf(12.5f)).dp

@Composable
private fun SongRow(m: PlayerModel, i: Item, key: String, touch: Touch, a: Actions, modifier: Modifier, swipes: Boolean = true) {
    val pal = LocalPalette.current; val accent = m.accent
    val video = i.kind == "video"; val choice = a.choice; val choosing = choice?.on == true; val chosen = choosing && choice!!.has(i); val current = if (choosing) chosen else m.track?.id == i.id
    val active = touch.isActive(key); val s = animateFloatAsState(if (active) .985f else 1f, tween(100, easing = EaseCss), label = "press")
    a.Watch(i)
    Swipe(i, a, modifier.height(if (video) videoHeight else 59.52.dp), swipes) {
        Row(Modifier.fillMaxSize().graphicsLayer { scaleX = s.value; scaleY = s.value }
            .cssBox(13.dp, if (active) (if (pal.light) ink(.08f) else white(.09f)) else if (current) accent.copy(alpha = .16f) else Color.Transparent, if (current && !active) accent.copy(alpha = .45f) else Color.Transparent)
            .semantics { contentDescription = "曲 ${i.title}" }.cssPress(key, touch, rememberTap { if (choice == null) a.menu(i) else if (!choosing) choice.toggle(i) }, rememberTap { if (choosing) choice!!.toggle(i) else a.open(i) }, if (choice == null) 0 else 650).padding(horizontal = 4.dp + hair), verticalAlignment = Alignment.CenterVertically) {
            if (i.art != null) Art(i.id, i.art, if (video) 64.dp else 44.dp, if (video) 40.dp else 44.dp, if (i.kind == "artist") 22.dp else 8.dp)
            Column(Modifier.padding(horizontal = 8.dp).weight(1f)) {
                CssText(i.title, 15f, if (current && !choosing) pal.readable(accent) else pal.text, weight = 600)
                CssText(i.subtitle.ifEmpty { i.kind }, 12.5f, pal.sub, Modifier.padding(top = 2.dp))
            }
            if (!i.playable) Box(Modifier.height((9.52f + lineOf(10f)).dp).cssBox(99.dp, accent.copy(alpha = .14f), accent.copy(alpha = .5f)).padding(horizontal = 8.dp + hair), Alignment.Center) { CssText(KIND[i.kind] ?: i.kind, 10f, pal.readable(accent), spacing = .12f) }
            else SavedMark(m, i, Modifier.padding(start = 2.dp, end = 4.dp))
            if (i.playable && i.duration.isNotEmpty()) CssText(i.duration, 11.5f, pal.sub.copy(alpha = pal.sub.alpha * .78f), Modifier.padding(start = 2.dp))
            if (current && !choosing) Box(Modifier.padding(start = 10.dp).size(14.dp)) { NowBars(m.playing, accent, 0.dp, 14.dp) }
            if (choosing) Box(Modifier.padding(start = 12.dp).size(32.dp, 34.dp), Alignment.Center) { Tick(chosen, accent) } else Dots(i, key, touch, 32.dp, 34.dp, a, Modifier.padding(start = 6.dp))
        }
    }
}

/** A quick pick, half as wide as the screen. Its menu opens with a long press. */
@Composable
private fun Tile(i: Item, key: String, touch: Touch, a: Actions, modifier: Modifier) {
    val pal = LocalPalette.current
    val active = touch.isActive(key); val s = animateFloatAsState(if (active) .985f else 1f, tween(100, easing = EaseCss), label = "press")
    Swipe(i, a, modifier.height(54.dp)) {
        Row(Modifier.fillMaxSize().graphicsLayer { scaleX = s.value; scaleY = s.value }.cssBox(12.dp, if (active) (if (pal.light) ink(.08f) else white(.09f)) else pal.glass, pal.line, white(.08f))
            .semantics { contentDescription = "クイックピック ${i.title}" }.cssPress(key, touch, rememberTap { a.menu(i) }, rememberTap { a.open(i) }).padding(horizontal = 5.dp + hair), verticalAlignment = Alignment.CenterVertically) {
            Art(i.id, i.art, 44.dp, 44.dp, 8.dp, bg = if (pal.light) ink(.06f) else white(.06f))
            Column(Modifier.padding(start = 9.dp, end = 4.dp).weight(1f)) {
                CssText(i.title, 13f, pal.text, weight = 600, lineHeight = 1.35f)
                CssText(i.subtitle, 11f, pal.sub, Modifier.padding(top = 1.dp), lineHeight = 1.35f)
            }
        }
    }
}

@Composable
private fun Card(m: PlayerModel, i: Item, key: String, width: Dp, touch: Touch, a: Actions, modifier: Modifier = Modifier) {
    val pal = LocalPalette.current; val accent = m.accent
    val s = animateFloatAsState(if (touch.isActive(key)) .985f else 1f, tween(100, easing = EaseCss), label = "press")
    a.Watch(i)
    Box(modifier.width(width).graphicsLayer { scaleX = s.value; scaleY = s.value }.semantics { contentDescription = "カード ${i.title}" }.cssPress(key, touch, rememberTap { a.menu(i) }, rememberTap { a.open(i) })) {
        Column {
            if (i.art != null) Art(i.id + "|" + i.title, i.art, width, width, if (i.kind == "artist") width / 2 else 16.dp, border = true, shadows = listOf(Shadow(4.dp, 10.dp, Color.Black.copy(alpha = .28f))), bg = white(.06f))
            else Box(Modifier.size(width).cssBox(16.dp, accent.copy(alpha = .18f), pal.line), Alignment.Center) { CssText(i.title.take(1).ifEmpty { "♪" }, 34f, pal.readable(accent)) }
            CssText(i.title, 14f, if (m.track?.id == i.id) pal.readable(accent) else pal.text, Modifier.padding(top = 8.dp), weight = 600, lineHeight = 1.35f, maxLines = 2)
            CssText(i.subtitle.ifEmpty { i.kind }, 12f, pal.sub, Modifier.padding(top = 8.dp))
        }
        Dots(i, key, touch, 34.dp, 34.dp, a, Modifier.align(Alignment.TopEnd).padding(top = 8.dp, end = 8.dp), card = true)
    }
}

@Composable
fun SectionTitle(text: String, accent: Color, modifier: Modifier = Modifier) = Row(modifier.padding(bottom = 9.dp).height(lineOf(16f, text).dp), verticalAlignment = Alignment.CenterVertically) {
    // The line's middle is 4.5 above the baseline.
    Spacer(Modifier.padding(end = 10.dp).size(18.dp, 3.dp).graphicsLayer { translationY = 1.2f * density }.cssBox(99.dp, accent, shadows = listOf(Shadow(0.dp, 10.dp, accent.copy(alpha = .8f)))))
    CssText(text, 16f, LocalPalette.current.text, weight = 700, spacing = .04f)
}

private fun LazyListScope.section(m: PlayerModel, s: Section, id: String, grid: Boolean, cards: Boolean, width: Dp, gapAfter: Dp, touch: Touch, a: Actions, e: Entrance, sideways: Boolean = false) {
    if (s.items.isEmpty()) return
    val cardItems = if (cards) s.items.filter { !it.playable } else emptyList()
    val rows = if (cards) s.items.filter { it.playable } else s.items
    if (s.title.isNotEmpty()) item("$id-title", "title") { SectionTitle(s.title, m.accent) }
    if (sideways) {
        if (cardItems.isNotEmpty()) item("$id-row", "carousel") { Carousel(m, cardItems, id, touch, a, e, Modifier.padding(bottom = 16.dp)) }
        if (rows.isNotEmpty()) item("$id-paged", "paged") { Paged(rows, width, Modifier.padding(bottom = 16.dp)) { i, item, mod, alone -> SongRow(m, item, "$id-song-$i", touch, a, mod.enter(e, min(i * 35, 400)), alone) } }
        return
    }
    if (cardItems.isNotEmpty() && grid) {
        val cols = max(1, ((width.value + 12) / (140 + 12)).toInt().coerceAtMost(if (width < 500.dp) 2 else 99))
        val w = (width - 12.dp * (cols - 1)) / cols
        val lines = cardItems.chunked(cols)
        itemsIndexed(lines, { i, _ -> "$id-card-$i" }, { _, _ -> "cards" }) { i, line ->
            Row(Modifier.padding(bottom = if (i < lines.lastIndex) 12.dp else if (rows.isEmpty()) 6.dp + gapAfter else 6.dp), Arrangement.spacedBy(12.dp)) {
                line.forEachIndexed { k, item -> Card(m, item, "$id-card-$i-$k", w, touch, a, Modifier.enter(e, min((i * cols + k) * 40, 480))) }
            }
        }
    } else if (cardItems.isNotEmpty()) item("$id-row", "carousel") { Carousel(m, cardItems, id, touch, a, e, Modifier.padding(bottom = 6.dp + if (rows.isEmpty()) gapAfter else 0.dp)) }
    itemsIndexed(rows, { i, _ -> "$id-song-$i" }, { _, _ -> "song" }) { i, item ->
        Box(Modifier.height(if (item.kind == "video") videoHeight + (if (i < rows.lastIndex) 4.dp else gapAfter) else if (i < rows.lastIndex) slot(i, 63.52.dp) else 59.52.dp + gapAfter)) { SongRow(m, item, "$id-song-$i", touch, a, Modifier.fillMaxWidth().enter(e, min(i * 35, 400))) }
    }
}

@Composable
private fun Carousel(m: PlayerModel, items: List<Item>, id: String, touch: Touch, a: Actions, e: Entrance, modifier: Modifier) {
    val st = rememberLazyListState()
    LazyRow(modifier.fillMaxWidth(), st, horizontalArrangement = Arrangement.spacedBy(12.dp), flingBehavior = rememberSnapFlingBehavior(st, SnapPosition.Start), overscrollEffect = null) {
        itemsIndexed(items, { i, _ -> i }, { _, _ -> "card" }) { i, item -> Card(m, item, "$id-car-$i", 144.dp, touch, a, Modifier.enter(e, min(i * 40, 480))) }
    }
}

/** Four rows at a time, the next four beside them. Only rows without any beside them (`alone`) can be swiped themselves. */
@Composable
private fun Paged(items: List<Item>, width: Dp, modifier: Modifier, row: @Composable (Int, Item, Modifier, Boolean) -> Unit) {
    val st = rememberLazyListState(); val pages = items.chunked(4)
    LazyRow(modifier.fillMaxWidth(), st, horizontalArrangement = Arrangement.spacedBy(10.dp), flingBehavior = rememberSnapFlingBehavior(st, SnapPosition.Start), overscrollEffect = null) {
        itemsIndexed(pages) { p, l -> Column(Modifier.width(if (pages.size > 1) width - 38.dp else width), Arrangement.spacedBy(5.dp)) { l.forEachIndexed { k, i -> row(p * 4 + k, i, Modifier.fillMaxWidth(), pages.size == 1) } } }
    }
}

@Composable
private fun Chips(items: List<Pair<String, String>>, on: String, accent: Color, touch: Touch, modifier: Modifier, extra: (@Composable () -> Unit)? = null, pick: (String) -> Unit) {
    Row(modifier.horizontalScroll(rememberScrollState(), overscrollEffect = null), Arrangement.spacedBy(7.dp)) {
        for ((k, label) in items) Chip(label, on == k, accent, touch) { pick(k) }
        extra?.invoke()
    }
}

/** Grey shapes while a page is on its way. */
@Composable
private fun Bones(count: Int) {
    val pal = LocalPalette.current
    val x = remember { Animatable(0f) }
    LaunchedEffect(Unit) { while (!quick) { x.snapTo(0f); x.animateTo(1f, tween(1500, easing = EaseInOut)) } }
    val w = intArrayOf(88, 62, 74, 50, 81, 66, 58, 77)
    fun Modifier.bone(low: Color, high: Color, r: Dp) = drawBehind {
        val from = -size.width * (1.2f - 2.4f * x.value)
        drawRoundRect(if (low == high) SolidColor(low) else Brush.linearGradient(.4f to low, .5f to high, .6f to low, start = Offset(from, 0f), end = Offset(from + 2 * size.width, 0f)), cornerRadius = CornerRadius(r.toPx()))
    }
    Column { repeat(count) { i ->
        Row(Modifier.height(66.dp).padding(horizontal = 10.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
            Spacer(Modifier.size(48.dp).bone(if (pal.light) ink(.05f) else white(.06f), if (pal.light) ink(.12f) else white(.16f), 10.dp))
            Column(Modifier.weight(1f), Arrangement.spacedBy(9.dp)) {
                val a = if (pal.light) ink(.08f) else white(.07f); val b = if (pal.light) a else white(.17f)
                Spacer(Modifier.fillMaxWidth(w[i % 8] / 100f).height(12.dp).bone(a, b, 6.dp)); Spacer(Modifier.fillMaxWidth(max(34, w[(i + 3) % 8] - 18) / 100f).height(10.dp).bone(a, b, 6.dp))
            }
        }
    } }
}

@Composable
private fun EmptyCard(title: String, sub: String, accent: Color, touch: Touch, label: String = "再試行", second: Pair<String, () -> Unit>? = null, retry: (() -> Unit)? = null) {
    val pal = LocalPalette.current
    Column(Modifier.padding(vertical = 12.dp).fillMaxWidth().cssBox(18.dp, pal.glass, pal.line).padding(horizontal = 20.dp, vertical = 24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        CssText(title, 16f, pal.text, weight = 600); CssText(sub, 13f, pal.sub, Modifier.padding(top = 6.dp), maxLines = 5, align = TextAlign.Center, lineHeight = 1.5f)
        if (retry != null) Chip(label, true, accent, touch, Modifier.padding(top = 14.dp), onTap = retry)
        second?.let { Chip(it.first, false, accent, touch, Modifier.padding(top = 10.dp), onTap = it.second) }
    }
}

// ---- the top of a playlist, album or artist ----

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Hero(m: PlayerModel, kind: String, title: String, page: Page?, preview: Item?, width: Dp, touch: Touch, onManage: () -> Unit, id: String, save: @Composable () -> Unit = {}) {
    val pal = LocalPalette.current; val accent = m.accent
    val art = page?.art ?: preview
    val beside = kind != "artist" // The picture beside the words leaves more room for songs.
    Column(Modifier.fillMaxWidth().padding(bottom = 15.7.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        val glow = listOf(Shadow(18.dp, 44.dp, accent.copy(alpha = .32f)), Shadow(14.dp, 36.dp, Color.Black.copy(alpha = .5f)))
        if (beside) Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
            if (art?.art != null) Art("hero-${art.id}", art.art, 124.dp, 124.dp, 14.dp, Modifier, true, glow, white(.06f))
            Column(Modifier.weight(1f)) {
                CssText(title, 21f, pal.text, weight = 700, lineHeight = 1.25f, maxLines = 2, glow = if (pal.light) white(.55f) else Color.Black.copy(alpha = .45f), glowBlur = if (pal.light) 18f else 24f)
                page?.subtitle?.ifEmpty { null }?.let { CssText(it, 13f, pal.sub, Modifier.padding(top = 5.dp)) }
                page?.description?.ifEmpty { null }?.let { CssText(it, 12.5f, pal.sub, Modifier.padding(top = 7.dp), lineHeight = 1.45f, maxLines = 2) }
            }
        }
        else if (art?.art != null) Art("hero-${art.id}", art.art, width, 190.dp, 20.dp, Modifier, true, glow, white(.06f))
        if (!beside) CssText(title, 22f, pal.text, Modifier.padding(top = 12.dp), weight = 700, lineHeight = 1.2f, glow = if (pal.light) white(.55f) else Color.Black.copy(alpha = .45f), glowBlur = if (pal.light) 18f else 24f)
        val sub = page?.subtitle.orEmpty(); val about = page?.description.orEmpty()
        if (sub.isNotEmpty() && !beside) CssText(sub, 13.5f, pal.sub, Modifier.padding(top = 5.2.dp))
        if (about.isNotEmpty() && !beside) CssText(about, 13.5f, pal.sub, Modifier.padding(top = 12.dp), lineHeight = 1.55f, maxLines = 2, align = TextAlign.Center)
        val songs = page?.sections.orEmpty().flatMap { it.items }.mapNotNull { it.track }
        val list = if (kind == "playlist" && m.account != null) bare(id) else ""; val saves = kind == "playlist" && page != null && !page.owned && m.account != null
        val saved = saves && m.account?.owns(id) == true
        if (songs.isNotEmpty() || saves || page?.owned == true) FlowRow(Modifier.padding(top = 12.dp), Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally), Arrangement.spacedBy(8.dp), itemVerticalAlignment = Alignment.CenterVertically) {
            val press = @Composable { k: String -> val s by animateFloatAsState(if (touch.active == k) .97f else 1f, tween(180, easing = EaseOut), label = "press"); Modifier.graphicsLayer { scaleX = s; scaleY = s } }
            if (songs.isNotEmpty()) Row(press("play-all").height(36.dp).cssTap("play-all", touch, "すべて再生", rememberTap { m.playAll(songs, false, list) }).drawBehind { drawRoundRect(Brush.linearGradient(pal.underWhite(accent).let { listOf(it.copy(alpha = if (pal.light) 1f else .78f), it.copy(alpha = if (pal.light) .94f else .48f)) }), cornerRadius = CornerRadius(size.height / 2)) }
                .cssBox(99.dp, Color.Transparent, accent.copy(alpha = .55f), white(.22f), listOf(Shadow(6.dp, 18.dp, accent.copy(alpha = .28f)))).padding(start = 14.dp + hair, end = 18.dp + hair), Arrangement.spacedBy(7.dp), Alignment.CenterVertically) {
                Icon(PlaySoft, 15.dp, Color.White); CssText("Play", 13f, Color.White, weight = 600, spacing = .02f)
            }
            if (songs.isNotEmpty()) Row(press("shuffle-all").height(36.dp).cssTap("shuffle-all", touch, "シャッフル再生", rememberTap { m.playAll(songs, true, list) }).cssBox(99.dp, pal.glass, pal.line, white(.10f)).padding(start = 13.dp + hair, end = 16.dp + hair), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) { Icon(Icons.shuffle, 15.dp, pal.text); CssText("Shuffle", 12.5f, pal.text) }
            if (songs.isNotEmpty() && kind != "artist") save()
            if (page?.owned == true) Box(press("manage").height(32.dp).cssTap("manage", touch, "管理", rememberTap(onManage)).cssBox(99.dp, pal.glass, pal.line, white(.10f)).padding(horizontal = 12.dp + hair), Alignment.Center) { CssText("管理", 12.5f, pal.text) }
            // As wide as its longest label, so that changing it moves nothing.
            if (saves) Box(press("save").widthIn(min = 176.dp).height(32.dp).cssTap("save", touch, if (saved) "ライブラリに追加済み" else "ライブラリに追加", rememberTap { m.keepPlaylist(Item("playlist", id, title, "")) }).cssBox(99.dp, pal.glass, pal.line, white(.10f)).padding(horizontal = 12.dp + hair), Alignment.Center) { CssText(if (saved) "✓ ライブラリに追加済み" else "＋ ライブラリに追加", 12.5f, pal.text) }
        }
    }
}
private val PlaySoft = icon("M8 5.5v13a1 1 0 0 0 1.5.86l10.2-6.5a1 1 0 0 0 0-1.72L9.5 4.64A1 1 0 0 0 8 5.5Z")

// ---- pulling down (pull-refresh.js) ----

@Stable
private class Pull(private val scope: kotlinx.coroutines.CoroutineScope, private val density: Float, private val refresh: suspend () -> Unit) : NestedScrollConnection {
    var offset by mutableFloatStateOf(0f); private set
    var busy by mutableStateOf(false); private set
    var time by mutableFloatStateOf(0f); private set
    private var raw = 0f; private var job: kotlinx.coroutines.Job? = null
    var enabled = true
    private fun follow() { offset = if (raw <= 0) 0f else 104 * (1 - exp(-raw / density * .62f / 104)) }
    override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
        if (raw <= 0 || busy || available.y >= 0 || source != NestedScrollSource.UserInput) return Offset.Zero
        val take = max(available.y, -raw); raw += take; follow(); return Offset(0f, take)
    }
    override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
        if (!enabled || busy || available.y <= 0 || source != NestedScrollSource.UserInput) return Offset.Zero
        job?.cancel(); raw += available.y; follow(); return Offset(0f, available.y)
    }
    override suspend fun onPreFling(available: Velocity): Velocity {
        if (raw <= 0) return Velocity.Zero
        raw = 0f; val go = offset >= 64
        job = scope.launch {
            if (go) {
                busy = true; settle(56f)
                val t0 = withFrameNanos { it }; val play = launch { while (true) withFrameNanos { time = (it - t0) / 1e6f } }
                try { refresh(); while (time < 840) withFrameNanos { } } finally { play.cancel(); busy = false; time = 0f }
            }
            settle(0f)
        }
        return available
    }
    private suspend fun settle(to: Float) { val from = offset; animate(280f) { offset = from + (to - from) * EaseOut.transform(it) } }
}

private val BARS = floatArrayOf(.5f, .82f, 1f, .7f, .44f)
@Composable
private fun PullMeter(p: Pull, accent: Color, modifier: Modifier) = Spacer(modifier.size(40.dp, 24.dp).graphicsLayer { translationY = (p.offset / 2 - 12) * density; alpha = (p.offset / 64 * 2.5f).coerceIn(0f, 1f) }.drawBehind {
    if (p.offset <= 0) return@drawBehind
    val progress = if (p.busy) 1f else (p.offset / 64).coerceIn(0f, 1f); val u = 1.dp.toPx()
    for (i in 0..4) {
        val side = i - 2f; val spread = 1 - (1 - min(1f, progress / .55f)).pow(3); val from = .3f + abs(side) * .12f
        val t = ((progress - from) / (1 - from)).coerceIn(0f, 1f); val rise = if (t > 0) 1 + 2.4f * (t - 1).pow(3) + 1.4f * (t - 1).pow(2) else 0f
        var h = .15f + (BARS[i] - .15f) * rise
        val late = p.time - abs(side) * 100
        if (p.busy && late > 0) { val c = (late % 840) / 840; h += (.24f - h) * EasePlay.transform(if (c < .5f) c * 2 else 2 - c * 2) }
        val x = size.width / 2 + (side * 8 * spread - 2) * u
        scale(1f, h, Offset(x, size.height / 2)) { drawRoundRect(Brush.verticalGradient(listOf(accent, accent.copy(alpha = .5f))), Offset(x, 0f), Size(4 * u, size.height), CornerRadius(2 * u), alpha = if (progress >= 1) 1f else .6f) }
    }
})
private val EasePlay = CubicBezierEasing(.45f, 0f, .55f, 1f)

// ---- the screens ----

private fun nameOf(kind: String) = when (kind) { "library" -> "ライブラリ"; "history" -> "履歴"; "stats" -> "統計"; "settings" -> "設定"; "home" -> greeting(); else -> "" }

@Composable
fun BrowsePage(m: PlayerModel, b: Browse, met: Metrics, touch: Touch, a: Actions, onNew: () -> Unit, onManage: () -> Unit, onLogin: () -> Unit, stats: @Composable () -> Unit, onFile: (List<Track>) -> Unit = {}, extra: @Composable () -> Unit) {
    val pal = LocalPalette.current; val accent = m.accent
    val place = b.place; val page = b.page
    val width = met.width - 28.dp; val top = met.safeTop + 52.dp
    val dens = LocalDensity.current.density
    key(b.entrance) {
        val clock = remember { Animatable(0f) }; val view = remember { Animatable(0f) }
        LaunchedEffect(page != null || b.found != null) { if (page != null || b.found != null) clock.animateTo(1000f, tween(1000, easing = LinearEasing)) }
        LaunchedEffect(Unit) { view.animateTo(1f, tween(450, easing = EaseOut)) }
        val inline = place.kind == "playlist" || place.kind == "album" || place.kind == "artist"
        val e = remember(inline) { Entrance(clock.asState(), inline) }
        val scope = rememberCoroutineScope()
        val pull = remember { Pull(scope, dens) { b.refresh() } }
        val select = remember { SelectState() }
        pull.enabled = place.kind == "home" || place.kind == "library"
        Box(Modifier.fillMaxSize().padding(top = top, bottom = met.safeBottom + 68.dp)) {
            if (pull.enabled) PullMeter(pull, accent, Modifier.align(Alignment.TopCenter))
            Box(Modifier.fillMaxSize().graphicsLayer { translationY = (1 - view.value) * 10 * density + pull.offset * density; alpha = view.value }.nestedScroll(pull)) {
                val bottom = PaddingValues(bottom = 84.dp)
                when {
                    place.kind == "search" -> SearchPage(m, b, width, touch, a, e)
                    b.error != null -> Column(Modifier.padding(start = 12.dp, end = 16.dp, top = 51.dp)) { CssText(place.item?.title ?: nameOf(place.kind), 22f, pal.text, weight = 700); if (b.needsLogin) EmptyCard("YouTube Music にログインしていません", "ライブラリや個人用プレイリストを表示するには、設定の一番上からログインしてください。", accent, touch, "設定でログイン", if (place.kind == "library") "この端末だけのプレイリストを作る" to onNew else null, onLogin)
                        else EmptyCard("読み込みに失敗しました", b.error!!, accent, touch) { b.retry() } }
                    place.kind == "home" && page != null -> { val l = b.list(place.key)
                    // The next shelves are fetched some 800 before the end.
                    LaunchedEffect(l) { snapshotFlow { l.layoutInfo.let { i -> b.page.takeIf { i.totalItemsCount - (i.visibleItemsInfo.lastOrNull()?.index ?: 0) < 8 } } }.collect { while (it?.more != null && b.page === it) { b.more(); delay(1000) } } }
                    if (m.pass.hides) LaunchedEffect(page) { m.pass.ask((page.picks + page.sections.flatMap { it.items }).mapNotNull { it.track }) }
                    val picks = m.pass.shown(page.picks)
                    LazyColumn(Modifier.fillMaxSize().clipToBounds(), l, PaddingValues(12.dp, 14.dp, 16.dp, 84.dp), flingBehavior = rememberGlide(), overscrollEffect = null) {
                        item("hero", "hero") { CssText(page.title, 22f, pal.text, Modifier.padding(bottom = 6.dp), weight = 700, lineHeight = 1.2f, glow = if (pal.light) white(.55f) else Color.Black.copy(alpha = .45f), glowBlur = if (pal.light) 18f else 24f) }
                        if (picks.isNotEmpty()) item("picks", "title") { SectionTitle("クイックピック", accent) }
                        val pairs = picks.chunked(2)
                        itemsIndexed(pairs, { i, _ -> "pick-$i" }, { _, _ -> "tiles" }) { i, two -> Row(Modifier.padding(bottom = if (i < pairs.lastIndex) 7.dp else 16.dp), Arrangement.spacedBy(8.dp)) {
                            two.forEachIndexed { k, item -> Tile(item, "pick-${i * 2 + k}", touch, a, Modifier.weight(1f).enter(e, min((i * 2 + k) * 45, 400))) }
                            if (two.size == 1) Spacer(Modifier.weight(1f))
                        } }
                        page.sections.forEachIndexed { i, s -> val l = m.pass.shown(s.items); if (l.isNotEmpty() || s.items.isEmpty()) section(m, if (l.size == s.items.size) s else Section(s.title, l), "s$i", true, true, width, 20.dp, touch, a, e, true) }
                    } }
                    inline -> { val sift = b.sift(place.key); val list = place.kind == "playlist"
                    // Found songs start at the top, where the keyboard leaves them in sight.
                    val open = list && sift.open; val keys = if (open) WindowInsets.ime.asPaddingValues().calculateBottomPadding() else 0.dp
                    val seen = if (!list || page == null) page else remember(page, b.gone, sift.sign) { page.with(b.shown(page, place), page.more) }
                    val a = if (!list) a else { val buzz = LocalHapticFeedback.current; remember(a, sift) { Actions(a.open, a.menu, a.next, a.queue, a.sheet, Choice(sift, { b.spot(place.id, it) }) { buzz.performHapticFeedback(HapticFeedbackType.LongPress) }, a.seen) } }
                    if (list) DisposableEffect(sift) { onDispose { sift.settle() } }
                    if (list && sift.arranging && page != null) ArrangeList(m, b, sift, seen!!, touch)
                    else LazyColumn(Modifier.fillMaxSize().clipToBounds(), b.list(place.key), PaddingValues(12.dp, if (place.kind == "artist") 53.dp else 14.dp, 16.dp, 84.dp + keys + if (sift.chosen.isEmpty()) 0.dp else CHOOSE_BAR), flingBehavior = rememberGlide(), overscrollEffect = null) {
                        if (!open) item("hero", "hero") { Hero(m, place.kind, page?.title ?: place.item?.title ?: "", seen, place.item, width, touch, onManage, place.id) { SaveButton(m, place.kind, place.id, page, touch, a.sheet, b) } }
                        if (list && page != null && page.sections.sumOf { it.items.size } > 1) item("sift", "sift") { SiftBar(m, sift, page.title, seen!!, if (m.account != null) bare(place.id) else "", select, touch) { b.list(place.key).requestScrollToItem(0) } }
                        if (page == null) item("bones") { Bones(6) }
                        seen?.sections?.forEachIndexed { i, s -> section(m, s, "s$i", false, place.kind == "artist", width, 20.dp, touch, a, e) }
                    } }
                    else -> Column(Modifier.fillMaxSize().padding(top = 51.dp)) {
                        CssText(nameOf(place.kind), 22f, pal.text, Modifier.padding(start = 12.dp, bottom = 6.dp), weight = 700, lineHeight = 1.2f, glow = if (pal.light) white(.55f) else Color.Black.copy(alpha = .45f), glowBlur = if (pal.light) 18f else 24f)
                        if (place.kind == "library" && page != null) Chips(listOf("all" to "すべて", "playlist" to "プレイリスト", "album" to "アルバム", "artist" to "アーティスト", "song" to "曲").let { l -> if (m.saves?.all.isNullOrEmpty()) l else l.take(1) + ("saved" to "保存済み") + l.drop(1) }, b.chip, accent, touch, Modifier.padding(start = 12.dp, end = 12.dp, bottom = 12.dp).fillMaxWidth(), { Chip("＋ 新規プレイリスト", false, accent, touch, onTap = onNew) }) { b.chip = it; b.list(place.key).requestScrollToItem(0) }
                        if (place.kind == "settings") extra() else if (page == null) Box(Modifier.padding(start = 12.dp, end = 16.dp)) { Bones(6) }
                        else if (place.kind == "stats") stats() else {
                            val saved = if (b.chip == "saved") m.saves?.all else null
                            val secs = remember(page, b.chip, saved) { if (place.kind == "library" && saved != null) listOf(Section("", saved.map { it.item })) else if (place.kind == "library") page.sections.map { s -> Section(s.title, s.items.filter { b.chip == "all" || it.kind == b.chip || b.chip == "song" && it.playable }) } else page.sections }
                            LazyColumn(Modifier.fillMaxSize().clipToBounds(), b.list(place.key), PaddingValues(12.dp, 0.dp, 16.dp, 84.dp), flingBehavior = rememberGlide(), overscrollEffect = null) {
                                if (secs.all { it.items.isEmpty() }) item { if (place.kind == "history" && page.subtitle.isNotEmpty()) CssText(page.subtitle, 13.5f, pal.sub, Modifier.padding(top = 5.2.dp)) else EmptyCard("アイテムがありません", "このカテゴリにはまだ項目がありません。検索やホームから追加できます。", accent, touch) }
                                secs.forEachIndexed { i, s -> section(m, s, "s$i", place.kind == "library", place.kind == "library", width, 20.dp, touch, a, e) }
                            }
                        }
                    }
                }
            }
            if (place.kind == "playlist" && page != null) ChooseBars(m, b, b.sift(place.key), page, touch, onFile)
            SelectMenu(select, touch, accent)
        }
    }
}

@Composable
private fun SearchPage(m: PlayerModel, b: Browse, width: Dp, touch: Touch, a: Actions, e: Entrance) {
    val pal = LocalPalette.current; val accent = m.accent; val q = b.place.query; val all = b.found
    var reveal by remember(b.place) { mutableStateOf(false) }
    if (m.pass.hides) LaunchedEffect(all) { m.pass.ask((all?.songs.orEmpty() + all?.videos.orEmpty()).mapNotNull { it.track }) }
    val f = if (all == null || !m.pass.hides || reveal) all else all.copy(songs = m.pass.shown(all.songs), videos = m.pass.shown(all.videos)); val hidden = if (all == null) 0 else all.total - f!!.total
    Column(Modifier.fillMaxSize().padding(top = 13.6.dp)) {
        CssText(if (q.isEmpty()) "検索" else "「$q」の検索結果", 20f, pal.text, Modifier.padding(start = 12.dp, bottom = 8.dp), weight = 700, spacing = .01f)
        Chips(listOf("all" to "すべて", "song" to "曲", "video" to "ビデオ", "album" to "アルバム", "artist" to "アーティスト", "playlist" to "プレイリスト"), b.place.filter, accent, touch, Modifier.padding(start = 12.dp, end = 12.dp, bottom = 12.dp).fillMaxWidth()) { b.filter(it) }
        CssText(if (q.isEmpty()) "曲名・アーティスト・アルバムを検索できます" else if (f == null) "" else if (f.total == 0) "結果が見つかりませんでした" else "${f.total}件", 12.5f, pal.sub, Modifier.padding(start = 12.dp, bottom = 10.dp).height(max(17f, lineOf(12.5f)).dp))
        if (hidden > 0) Row(Modifier.padding(start = 12.dp, end = 16.dp, bottom = 10.dp).fillMaxWidth(), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
            CssText("流さない曲を${hidden}曲隠しています", 12.5f, pal.sub)
            Box(Modifier.cssTapNear(6.dp, 10.dp, "reveal", touch, "隠した曲を見る", rememberTap { reveal = true })) { CssText("見る", 12.5f, pal.text, weight = 600) }
        }
        if (b.error != null) Box(Modifier.padding(horizontal = 12.dp)) { EmptyCard("検索に失敗しました", b.error!!, accent, touch) { b.retry() } }
        else if (f == null) { if (q.isNotEmpty()) Box(Modifier.padding(start = 12.dp, end = 16.dp)) { Bones(8) } }
        else LazyColumn(Modifier.fillMaxSize().clipToBounds(), b.list("search"), PaddingValues(12.dp, 0.dp, 16.dp, 84.dp), flingBehavior = rememberGlide(), overscrollEffect = null) {
            listOf("曲" to f.songs, "ビデオ" to f.videos, "アルバム" to f.albums, "アーティスト" to f.artists, "プレイリスト" to f.playlists).forEachIndexed { i, (t, items) ->
                section(m, Section(t, items), "g$i", false, t == "アルバム" || t == "プレイリスト", width, 25.dp, touch, a, e)
            }
        }
    }
}

// ---- the bar at the top ----

@Composable
fun Toolbar(m: PlayerModel, b: Browse, met: Metrics, touch: Touch, focus: FocusRequester, focused: Boolean, onFocus: (Boolean) -> Unit, modifier: Modifier) {
    val pal = LocalPalette.current; val accent = m.accent; val fm = LocalFocusManager.current
    val line = hair
    Row(modifier.fillMaxWidth().height(met.safeTop + 52.dp).drawBehind {
        if (m.look.low) drawRect(if (pal.light) Color(0xFFF6F4FB) else Color(0xFF14131E))
        else { drawPlainBackdrop(m, pal, met); drawRect(if (pal.light) rgba(246, 244, 251, .72f) else rgba(13, 12, 20, .64f)) }
        drawRect(white(.04f), Offset(0f, size.height - line.toPx() - 1.dp.toPx()), Size(size.width, 1.dp.toPx())); drawRect(pal.line, Offset(0f, size.height - line.toPx()), Size(size.width, line.toPx()))
    }.pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume() } }.padding(start = 12.dp, end = 12.dp, top = met.safeTop, bottom = line), verticalAlignment = Alignment.CenterVertically) {
        if (b.canBack) Box(Modifier.padding(end = 6.dp)) { GhostButton("nav-back", "戻る", Icons.back, 34.dp, 19.dp, touch) { b.back() } }
        var v by remember { mutableStateOf(TextFieldValue(b.typed)) }
        if (v.text != b.typed) v = TextFieldValue(b.typed, TextRange(b.typed.length))
        Row(Modifier.weight(1f).height(36.dp).cssBox(99.dp, if (focused) (if (pal.light) ink(.07f) else white(.11f)) else pal.glass, if (focused) accent.copy(alpha = .65f) else pal.line, white(.10f)).padding(horizontal = 12.dp + hair), verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.search, 15.dp, pal.sub)
            BasicTextField(v, { v = it; if (it.text != b.typed) { b.typed = it.text; b.suggest(it.text.trim(), true) } }, Modifier.padding(start = 10.dp).weight(1f).fillMaxHeight().focusRequester(focus).onFocusChanged { if (it.isFocused != focused) { onFocus(it.isFocused); if (it.isFocused) b.suggest(b.typed.trim(), false) } }.onPreviewKeyEvent { if (it.key != Key.Enter) false else { if (it.type == KeyEventType.KeyDown) { fm.clearFocus(); b.search(b.typed.trim()) }; true } }.semantics { contentDescription = "検索欄" },
                singleLine = true, textStyle = TextStyle(color = pal.text, fontSize = cssSp(14f), platformStyle = PlatformTextStyle(includeFontPadding = false)), cursorBrush = SolidColor(pal.text),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search), keyboardActions = KeyboardActions(onAny = { fm.clearFocus(); b.search(b.typed.trim()) }),
                decorationBox = { inner -> Box(Modifier.fillMaxSize(), Alignment.CenterStart) { if (v.text.isEmpty()) CssText("曲・アーティスト・アルバムを検索", 14f, pal.sub, Modifier.offset(y = ((lineOf(14f, "a") - lineOf(14f)) * .45f).dp)); inner() } })
            if (v.text.isNotEmpty()) Box(Modifier.padding(start = 8.dp).size(22.dp).cssTapNear(10.dp, 11.dp, "search-clear", touch, "検索をクリア", rememberTap { fm.clearFocus(); b.typed = "" }), Alignment.Center) { CssText("×", 16f, pal.sub) }
        }
        m.lounge?.let { l -> Box(Modifier.padding(start = 6.dp)) { GhostButton("lounge", if (l.on) "Lunar Lounge、参加中" else "Lunar Lounge", Icons.people, 36.dp, 20.dp, touch, on = l.on, accent = pal.readable(accent)) { fm.clearFocus(); l.show() } } }
    }
}

/** What to look for: earlier searches, or what fits the typed letters. */
@Composable
fun Suggestions(m: PlayerModel, b: Browse, met: Metrics, behind: GraphicsLayer, touch: Touch, onDone: () -> Unit, onOpen: (Item) -> Unit) {
    val pal = LocalPalette.current
    val s = b.suggested; val blank = b.typed.isBlank()
    if (if (blank) b.recents.isEmpty() && b.lately.isEmpty() else s == null || s.first.isEmpty() && s.second.isEmpty()) return
    val p = remember { Animatable(0f) }
    LaunchedEffect(Unit) { p.animateTo(1f, tween(250, easing = EaseOut)) }
    Column(Modifier.padding(start = 12.dp + hair, end = 12.dp + hair, top = met.safeTop + 52.9.dp).fillMaxWidth().heightIn(max = met.height * .5f).graphicsLayer { alpha = p.value; translationY = (1 - p.value) * 8 * density }
        .glass(behind, 12.dp, 18.dp, if (pal.light) Color.White else Color(0xFF181726), if (pal.light) rgba(252, 251, 255, .96f) else rgba(18, 16, 28, .94f), pal.line, if (pal.light) white(.7f) else white(.10f), listOf(Shadow(26.dp, 60.dp, if (pal.light) ink(.18f) else Color.Black.copy(alpha = .55f))))
        .pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume() } }.verticalScroll(rememberScrollState()).padding(8.dp + hair)) {
        fun Modifier.row(k: String, f: () -> Unit) = fillMaxWidth().cssTapScroll(k, touch, f).drawBehind { if (touch.active == k) drawRoundRect(if (pal.light) ink(.07f) else white(.11f), cornerRadius = CornerRadius(11.dp.toPx())) }
        val term = @Composable { k: String, sign: String, text: String, h: Dp, drop: (() -> Unit)? ->
            Row(Modifier.row(k, rememberTap { onDone(); b.search(text) }).semantics { contentDescription = "検索 $text" }.height(h).padding(horizontal = 10.dp), Arrangement.spacedBy(11.dp), Alignment.CenterVertically) {
                Box(Modifier.width(18.dp), Alignment.Center) { CssText(sign, 15f, pal.sub) }
                CssText(text, 13.5f, pal.text, Modifier.weight(1f), weight = 600, lineHeight = 1.35f)
                if (drop != null) Box(Modifier.size(28.dp).cssTapNear(9.dp, 8.dp, "$k-x", touch, "履歴から削除 $text", rememberTap(drop)), Alignment.Center) { CssText("×", 16f, pal.sub) }
            }
        }
        val song = @Composable { k: String, i: Item ->
            Row(Modifier.row(k, rememberTap { onDone(); onOpen(i) }).semantics { contentDescription = "候補 ${i.title}" }.height(52.42.dp).padding(horizontal = 10.dp), Arrangement.spacedBy(11.dp), Alignment.CenterVertically) {
                Art(i.id, i.art, 36.dp, 36.dp, 8.dp)
                Column(Modifier.weight(1f)) { CssText(i.title, 13.5f, pal.text, weight = 600, lineHeight = 1.35f); CssText(i.subtitle, 12f, pal.sub, Modifier.padding(top = 2.dp), lineHeight = 1.35f) }
            }
        }
        if (blank) {
            if (b.recents.isNotEmpty()) Row(Modifier.fillMaxWidth().height(35.62.dp).padding(start = 10.dp, end = 10.dp, top = 8.dp, bottom = 4.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
                CssText("検索履歴", 10.5f, pal.sub, spacing = .16f)
                Box(Modifier.cssTapNear(8.dp, 6.dp, "recent-clear", touch, "検索履歴をすべて削除", rememberTap { b.remember(emptyList()) }).padding(horizontal = 8.dp, vertical = 4.dp)) { CssText("すべて削除", 11f, pal.sub) }
            }
            b.recents.forEach { t -> term("recent-$t", "◷", t, 44.dp) { b.remember(b.recents - t) } }
            if (b.lately.isNotEmpty()) CssText("最近再生した曲", 10.5f, pal.sub, Modifier.padding(start = 10.dp, end = 10.dp, top = 8.dp, bottom = 4.dp), spacing = .16f)
            b.lately.forEachIndexed { i, x -> song("lately-$i", x) }
        } else if (s != null) {
            val h = (16 + signLine(15f, "⌕")).dp
            s.first.forEach { term("sug-$it", "⌕", it, h, null) }
            s.second.forEachIndexed { i, x -> song("rich-$i", x) }
        }
    }
}
