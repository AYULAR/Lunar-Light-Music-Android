package com.ayular.lunar_light_music

import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.DisposableEffect
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalContext
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Image
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlurEffect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathOperation
import androidx.compose.ui.graphics.asAndroidPath
import androidx.compose.ui.graphics.TileMode
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.changedToUpIgnoreConsumed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.roundToInt

/** Runs `body` with 0..1 over `ms`, once per frame. */
suspend fun animate(ms: Float, body: (Float) -> Unit) {
    val t0 = withFrameNanos { it }
    while (true) {
        val t = withFrameNanos { (it - t0) / 1e6f }
        body((t / ms).coerceAtMost(1f))
        if (t >= ms) return
    }
}
private fun lerp(a: Float, b: Float, t: Float) = a + (b - a) * t
private fun unit(v: Float) = v.coerceIn(0f, 1f)

/** Opening, closing and dragging the player, ported from mobile-gestures.js and renderer.js. Pixels. */
@Stable
class Motion(private val scope: CoroutineScope, private val onShown: (shown: Boolean, closing: Boolean) -> Unit) {
    var expanded by mutableStateOf(false); private set
    var closing by mutableStateOf(false); private set
    var height = 1f
    var miniTop = 1f
    var pageTop = 0f

    var sheetY by mutableFloatStateOf(0f); private set
    var sheetA by mutableFloatStateOf(0f); private set
    var pageA by mutableFloatStateOf(1f); private set
    /** The page is cut off below this line while the sheet slides over it. */
    var pageCut by mutableFloatStateOf(Float.MAX_VALUE); private set
    var miniX by mutableFloatStateOf(0f); private set
    var miniY by mutableFloatStateOf(0f); private set
    var miniA by mutableFloatStateOf(1f); private set
    var tabY by mutableFloatStateOf(0f); private set
    var tabA by mutableFloatStateOf(1f); private set
    var vizA by mutableFloatStateOf(1f); private set
    private var job: Job? = null
    private var skipJob: Job? = null
    /** Jumps to the end of a running settle, as a new touch does. */
    private var land: (() -> Unit)? = null

    private fun rest(open: Boolean) {
        land = null
        expanded = open; closing = false
        sheetY = 0f; sheetA = if (open) 1f else 0f
        val b = if (open) 0f else 1f
        pageA = b; miniA = b; tabA = b
        pageCut = Float.MAX_VALUE; miniY = 0f; tabY = 0f; vizA = 1f
        onShown(open, false)
    }

    fun touched() { land?.let { job?.cancel(); it() } }

    fun open() {
        if (expanded) { job?.cancel(); rest(true); return }
        job?.cancel()
        expanded = true; closing = false; vizA = 1f
        sheetY = height; sheetA = 0f
        onShown(true, false)
        job = scope.launch {
            animate(260f) { t ->
                val e = EaseOut.transform(t); sheetY = height * (1 - e); sheetA = e
                val b = 1 - EaseCss.transform((t * 260 / 180).coerceAtMost(1f)); pageA = b; miniA = b; tabA = b
            }
            rest(true)
        }
    }

    fun close() {
        if (!expanded || closing) return
        job?.cancel()
        closing = true
        onShown(true, true)
        job = scope.launch {
            // The page takes the sheet away after 190 of the 220 ms.
            animate(190f) { t ->
                val ms = t * 190
                val e = EaseStandard.transform(ms / 220); sheetY = height * e; sheetA = 1 - e
                val b = EaseCss.transform(ms / 200); pageA = b; miniA = b; tabA = b
                vizA = 1 - EaseCss.transform((ms / 160).coerceAtMost(1f))
            }
            rest(false)
        }
    }

    // ---- swipe up on the mini player ----
    private fun drawOpen(p: Float) {
        val top = miniTop * (1 - p)
        sheetY = top; sheetA = unit((p - .04f) / .26f)
        miniY = top - miniTop; miniA = 1 - unit((p - .04f) / .2f)
        tabY = unit(p / .3f); tabA = 1 - unit(p / .3f)
        pageCut = top + (height - miniTop) * (1 - unit(p / .15f))
        pageA = 1 - .6f * p
    }
    fun beginOpen() { job?.cancel(); expanded = true; closing = false; vizA = 1f; drawOpen(0f) }
    fun dragOpen(dy: Float) = drawOpen(unit(-dy / max(1f, miniTop)))
    fun endOpen(opened: Boolean) {
        val from = floatArrayOf(sheetY, sheetA, miniY, miniA, tabY, tabA, pageCut, pageA)
        drawOpen(if (opened) 1f else 0f)
        val to = floatArrayOf(sheetY, sheetA, miniY, miniA, tabY, tabA, pageCut, pageA)
        fun set(t: Float) {
            fun v(i: Int) = lerp(from[i], to[i], t)
            sheetY = v(0); sheetA = v(1); miniY = v(2); miniA = v(3); tabY = v(4); tabA = v(5); pageCut = v(6); pageA = v(7)
        }
        set(0f)
        land = { rest(opened) }
        job = scope.launch { animate(300f) { set(EaseOut.transform(it)) }; rest(opened) }
    }

    // ---- swipe down on the player ----
    fun beginDismiss() { job?.cancel(); land = null }
    fun dragDismiss(dy: Float) {
        val p = (dy / (height * .72f)).coerceAtMost(1f)
        sheetY = dy; sheetA = (1 - p * .95f).coerceAtLeast(.05f)
        val b = (p * 1.15f).coerceAtMost(1f); pageA = b; miniA = b; tabA = b
    }
    fun endDismiss(close: Boolean) {
        val y = sheetY; val a = sheetA; val b = pageA
        job = scope.launch {
            animate(if (close) 220f else 240f) { t ->
                val e = EaseOut.transform(t); val f = EaseCss.transform(t)
                sheetY = lerp(y, if (close) height else 0f, e); sheetA = lerp(a, if (close) 0f else 1f, e)
                val v = lerp(b, if (close) 1f else 0f, f); pageA = v; miniA = v; tabA = v
            }
            rest(!close)
        }
    }

    // ---- sideways on the mini player ----
    fun dragSkip(dx: Float) { skipJob?.cancel(); miniX = dx }
    fun endSkip() { val x = miniX; skipJob = scope.launch { animate(220f) { miniX = x * (1 - EaseOut.transform(it)) } } }
}

/** How often glass was painted anew; each time costs a blur. Watched by the tests. */
var glassPaints = 0; private set

/** A surface that shows what is behind it blurred (backdrop-filter). `content` is the picture behind. */
@Composable
fun Modifier.glass(content: GraphicsLayer, blur: Dp, radius: Dp, flat: Color, bg: Color, border: Color = Color.Transparent, highlight: Color = Color.Transparent, shadows: List<Shadow> = emptyList(), sheet: Boolean = false, local: Boolean = false, veil: () -> Color = { Color.Transparent }): Modifier {
    val layer = rememberGraphicsLayer(); val look = LocalLook.current; val fill = if (look.low && flat != Color.Unspecified) flat else bg
    var at by remember { mutableStateOf(Offset.Zero) }
    val box = if (sheet) Modifier.sheetEdge(radius, border, shadows) else Modifier.cssBox(radius, Color.Transparent, border, highlight, shadows)
    // `local`: the picture behind belongs to the parent, not to the whole screen.
    return onGloballyPositioned { at = if (local) it.positionInParent() else it.positionInRoot() }.drawBehind {
        if (size.minDimension <= 0) return@drawBehind
        glassPaints++
        val r = radius.toPx().coerceAtMost(size.minDimension / 2)
        val shape = Path().apply { addRoundRect(if (sheet) RoundRect(Rect(Offset.Zero, size), CornerRadius(r), CornerRadius(r)) else RoundRect(0f, 0f, size.width, size.height, CornerRadius(r))) }
        if (look.clear && Build.VERSION.SDK_INT >= 31 && content.size.width > 0) {
            val px = blur.toPx() * look.blur
            layer.alpha = look.opacity
            layer.renderEffect = BlurEffect(blurRadiusFor(px), blurRadiusFor(px), TileMode.Mirror)
            layer.record(size = IntSize(size.width.roundToInt(), size.height.roundToInt())) { translate(-at.x, -at.y) { drawLayer(content) }; val v = veil(); if (v.alpha > 0) drawRect(v) }
            clipPath(shape) { drawLayer(layer) }
        }
        drawPath(shape, fill)
        // What lies on the glass has a layer of its own, so that its changes do not blur again.
    }.then(box).graphicsLayer()
}
/** A bottom sheet's edge: only the top is rounded and lined. */
private fun Modifier.sheetEdge(radius: Dp, border: Color, shadows: List<Shadow>) = drawWithCache {
    val r = CornerRadius(radius.toPx()); val line = kotlin.math.floor(1.dp.toPx()).coerceAtLeast(1f)
    fun top(dy: Float) = Path().apply { addRoundRect(RoundRect(Rect(0f, dy, size.width, size.height + 1), r, r)) }
    val outer = top(0f); val edge = Path().apply { op(outer, top(line), PathOperation.Difference) }
    val paints = shadows.map { it.dy.toPx() to shadowPaint(it.blur.toPx(), it.color) }
    onDrawBehind {
        drawIntoCanvas { c ->
            val n = c.nativeCanvas
            n.save(); n.clipOutPath(outer.asAndroidPath())
            for ((dy, p) in paints) n.drawRoundRect(0f, dy, size.width, size.height + 90.dp.toPx(), r.x, r.y, p)
            n.restore()
        }
        drawPath(edge, border)
    }
}
/** RenderEffect blurs by a radius that Skia turns back into a sigma. */
private fun blurRadiusFor(sigma: Float) = ((sigma - .5f) / .57735f).coerceAtLeast(.01f)

@Composable
fun LunarApp(m: PlayerModel, light: Boolean, startExpanded: Boolean = false, insets: PaddingValues? = null, onShare: (title: String, text: String) -> Unit = { _, _ -> }, browse: Browse? = null, barsHost: android.view.ViewGroup? = null, stats: StatsBook? = null, splash: Boolean = false, onSplash: () -> Unit = {}) {
    var misty by remember { mutableStateOf(splash) }
    val pal = remember(light) { Palette(light) }
    val scope = rememberCoroutineScope()
    val motion = remember { Motion(scope) { shown, closing -> m.expanded = shown; m.viz.setShown(shown && m.visible, closing) } }
    val touch = remember { Touch() }
    var menu by remember { mutableStateOf(false) }
    var modal by remember { mutableStateOf("") }
    val asking by remember { derivedStateOf { m.updates?.ask?.isNotEmpty() == true } }
    val panel = remember { PanelState(scope) { m.viz.covered = it; if (!it) m.showProgress(true) } }
    var anchor by remember { mutableStateOf(Rect.Zero) }
    val scroll = rememberScrollState()
    val dens = LocalDensity.current
    val safe = insets ?: WindowInsets.systemBars.union(WindowInsets.displayCutout).asPaddingValues()
    val behind = rememberGraphicsLayer()
    val pageLayer = rememberGraphicsLayer()
    val everything = rememberGraphicsLayer()
    var sheet by remember { mutableStateOf<List<Pair<String, () -> Unit>>?>(null) }
    val app = LocalContext.current.applicationContext
    val nav = browse ?: remember { Browse(scope, DemoCatalog(app, m)) { it ?: emptyList() } }
    val searchFocus = remember { FocusRequester() }; var searching by remember { mutableStateOf(false) }
    val bars = remember { BarsAbove(barsHost, { !m.visible || motion.expanded && motion.pageA <= 0f }, { misty || searching || motion.expanded || menu || asking || modal.isNotEmpty() || sheet != null || (m.computer?.busyScreen == true || m.lounge?.busyScreen == true) || panel.shown || m.toast != null || m.nextUp != null }) { motion.miniTop } }
    // Surfaces above the window only show while nothing is touched or covers the page.
    LaunchedEffect(m.asked) { m.asked?.let { (player, _) -> panel.close(); menu = false; if (player != motion.expanded) { if (player) motion.open() else motion.close() } } }
    LaunchedEffect(Unit) { snapshotFlow { bars.touches }.collectLatest { delay(1500); if (!bars.down) bars.kept = true } }
    LaunchedEffect(Unit) { snapshotFlow { bars.covered() }.collect { if (it) bars.clear() } }
    val focus = LocalFocusManager.current
    val book = stats ?: remember { StatsBook(app, m) }; val groups = remember { mutableStateListOf<Int>() }; var managing by remember { mutableStateOf<Playlist?>(null) }; var coloring by remember { mutableStateOf("") }
    var adding by remember { mutableStateOf(emptyList<Track>()) }
    var comparing by remember { mutableStateOf<Track?>(null) }
    fun share(t: Track) = onShare(t.title, if (t.remote) "https://music.youtube.com/watch?v=${t.id}" else "${t.title} — ${t.artist}")
    /** To the artist and the album, where they are known. */
    fun ways(artist: String, album: String) = buildList<Pair<String, () -> Unit>> {
        fun go(kind: String, id: String) { panel.close(); if (motion.expanded) motion.close(); nav.open(Place(kind, id)) }
        if (artist.isNotEmpty()) add("アーティストへ移動" to { go("artist", artist) }); if (album.isNotEmpty()) add("アルバムへ移動" to { go("album", album) })
    }

    touch.intercept = { key ->
        val menuKey = key is String && (key.startsWith("menu-") || key == "more")
        if (menu && !menuKey) { menu = false; key != null } else false
    }
    LaunchedEffect(Unit) { if (startExpanded) { motion.open() } }
    BackHandler(enabled = (m.computer?.busyScreen == true || m.lounge?.busyScreen == true) || asking || modal.isNotEmpty() || sheet != null || menu || panel.kind.isNotEmpty() || motion.expanded || searching || nav.canBack) {
        if (m.lounge?.back() == true || m.computer?.back() == true) Unit else if (asking) m.updates!!.ask = "" else if (modal.isNotEmpty()) modal = "" else if (sheet != null) sheet = null else if (menu) menu = false else if (panel.kind.isNotEmpty()) panel.close() else if (motion.expanded) motion.close() else if (searching) focus.clearFocus() else if (nav.place.kind == "playlist" && nav.sift().busy) { focus.clearFocus(); nav.sift().leave() } else nav.back()
    }

    CompositionLocalProvider(LocalPalette provides pal, LocalAccent provides m.accent, LocalLook provides m.look) {
        BoxWithConstraints(Modifier.fillMaxSize().pointerInput(Unit) {
            awaitPointerEventScope { while (true) { bars.touched(awaitPointerEvent(PointerEventPass.Initial).changes.any { it.pressed }) } }
        }.pointerInput(Unit) {
            // Seen before anything below: a new touch ends a settling swipe and moves the hover.
            awaitEachGesture {
                val d = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                touch.hovered = null
                motion.touched()
                while (true) {
                    val c = awaitPointerEvent(PointerEventPass.Final).changes.firstOrNull { it.id == d.id } ?: break
                    if ((c.position - d.position).getDistance() > viewConfiguration.touchSlop) break
                    if (c.changedToUpIgnoreConsumed()) { if (touch.hovered == null) touch.intercept(Unit); break }
                }
            }
        }) {
            val met = remember(maxWidth, maxHeight, safe.calculateTopPadding(), safe.calculateBottomPadding()) { Metrics(maxWidth, maxHeight, safe.calculateTopPadding(), safe.calculateBottomPadding()) }
            LaunchedEffect(met, light) { m.setScreen(met.width.value, met.height.value, light) }
            val hPx = with(dens) { met.height.toPx() }
            motion.height = hPx
            val miniTopDp = met.height - met.safeBottom - 128.dp
            motion.miniTop = with(dens) { miniTopDp.toPx() }
            val floating = menu || m.toast != null || m.nextUp != null || panel.shown || searching

            Box(Modifier.fillMaxSize().drawWithContent {
                if (asking || modal.isNotEmpty() || sheet != null || (m.computer?.busyScreen == true || m.lounge?.busyScreen == true)) { everything.record { this@drawWithContent.drawContent() }; drawLayer(everything) } else drawContent()
            }) {
            Box(Modifier.fillMaxSize().drawWithContent {
                if (floating) { behind.record { this@drawWithContent.drawContent() }; drawLayer(behind) } else drawContent()
            }) {
                Box(Modifier.fillMaxSize().drawWithContent {
                    if (motion.miniA > 0) { pageLayer.record { this@drawWithContent.drawContent() }; drawLayer(pageLayer) } else drawContent()
                }) {
                    BackdropView(m, pal)
                    Box(Modifier.fillMaxSize().graphicsLayer { alpha = motion.pageA }.drawWithContent { if (motion.pageCut < size.height) clipRect(bottom = max(0f, motion.pageCut)) { this@drawWithContent.drawContent() } else drawContent() }) {
                        val acts = remember { Actions(
                            { i -> i.track?.let { m.play(it) } ?: nav.open(i) },
                            { i ->
                                val t = i.track
                                val here = nav.place
                                val list = if (here.kind != "playlist") null else if (m.account == null) m.playlists.firstOrNull { it.id == here.id } else if (nav.page?.owned == true) Playlist(here.id, "", "", "", emptyList()) else null
                                sheet = if (t != null) songActions(m, t, false, { adding = listOf(t); modal = "add" }, { share(t) }, saveActions(m, t) + list?.let { p -> listOf("プレイリストから削除" to { m.removeFromPlaylist(p, t) }) }.orEmpty() + ways(t.known("artistId"), t.known("albumId"))
                                    + if (here.kind == "history" && t.remote) listOf("履歴から削除" to { m.account?.change("history_delete", "id" to t.id) { why -> m.showToast(ToastInfo(if (why == null) "履歴から削除しました" else "削除できませんでした", why ?: t.title, null, false)); if (why == null) nav.renew("history") }; Unit }) else emptyList()) { comparing = t; modal = "compare" }
                                else buildList { if (i.kind == "playlist") { add("再生" to { m.withPlaylist(i, "play") }); add("シャッフル再生" to { m.withPlaylist(i, "mix") }); add("次に再生" to { m.withPlaylist(i, "next") }); add("キューに追加" to { m.withPlaylist(i, "queue") }) }
                                    add((when (i.kind) { "artist" -> "アーティストへ移動"; "album" -> "アルバムへ移動"; else -> "プレイリストを開く" }) to { nav.open(i) })
                                    if (i.kind == "artist") addAll(m.pass.action(i.title))
                                    if (m.account != null && i.kind == "playlist" && !isHere(i.id)) add((if (m.account!!.owns(i.id)) "ライブラリから削除" else "ライブラリに追加") to { m.keepPlaylist(i) })
                                    addAll(saveActions(m, nav, i))
                                    if (!isHere(i.id)) add("共有" to { if (i.info == null) m.notYet("共有") else onShare(i.title, "https://music.youtube.com/" + when (i.kind) { "playlist" -> "playlist?list=${bare(i.id)}"; "album" -> "browse/${i.id}"; else -> "channel/${i.id}" }) }) }
                            },
                            { i -> i.track?.let(m::playNext) }, { i -> i.track?.let(m::enqueue) }, { sheet = it }, seen = nav::seen) }
                        CompositionLocalProvider(LocalBars provides bars) { BrowsePage(m, nav, met, touch, acts, { adding = emptyList(); modal = "create" }, {
                            managing = if (m.account != null) nav.page?.let { Playlist(nav.place.id, it.title, it.description, "", emptyList()) } else m.playlists.firstOrNull { it.id == nav.place.id }; if (managing != null) modal = "manage" else m.notYet("見本のプレイリストの管理")
                        }, { groups.clear(); groups.add(0); nav.list("settings:").requestScrollToItem(0); nav.open(Place("settings")) }, { StatsPage(m, book, nav.list("stats:"), touch, { nav.search(it, "artist") }) { modal = "stats" } }, { adding = it; modal = "add" }) { SettingsPage(m, nav.list("settings:"), groups, touch, met.height - met.safeBottom - (if (m.track != null) 132 else 62).dp, { modal = "licenses" }) { coloring = it; modal = "color" } } }
                    }
                }
                val covered = if (motion.expanded) Modifier.clearAndSetSemantics { } else Modifier // Not read out behind the player.
                Toolbar(m, nav, met, touch, searchFocus, searching, { searching = it }, covered.graphicsLayer { alpha = motion.pageA })
                TabBar(m, nav, touch, met, { focus.clearFocus(); if (it == "search") { nav.openSearch(); searchFocus.requestFocus() } else if (nav.place.kind == it) scope.launch { nav.list(nav.place.key).let { l -> if (quick) l.scrollToItem(0) else l.animateScrollToItem(0) } } else nav.open(Place(it)) }, Modifier.align(Alignment.BottomCenter).then(covered).graphicsLayer { alpha = motion.tabA; translationY = motion.tabY * size.height })
                if (m.track != null) MiniPlayer(m, met, motion, touch, pageLayer, bars, Modifier.align(Alignment.TopStart).absoluteOffset(10.dp, miniTopDp))
                // Kept ready while closed (below the screen, out of reach of touches), so that opening does not have to build it first.
                Box(Modifier.fillMaxSize().then(if (motion.expanded) Modifier.dismissSwipe(motion, scroll) else Modifier)) {
                    Box(Modifier.fillMaxSize().graphicsLayer { alpha = if (motion.expanded) motion.sheetA else 0f; translationY = if (motion.expanded) motion.sheetY else size.height }.drawWithContent { if (motion.expanded) drawContent() }) {
                        if (motion.expanded) VizCanvas(m, met, pal, motion)
                        if (motion.expanded || m.track != null) PlayerSheet(m, met, scroll, touch, menu, { menu = !menu }, {
                            if (it == "add") { adding = listOfNotNull(m.track); if (adding.isNotEmpty()) modal = "add" } else panel.toggle(it)
                        }, { k -> m.track?.let { t ->
                            val id = t.known(if (k == "album") "albumId" else "artistId"); motion.close()
                            // Without a page of its own (several singers, covers) the name is looked up.
                            if (id.isNotEmpty()) nav.open(Place(k, id)) else nav.search(t.artist, "artist")
                        } }, { anchor = it })
                    }
                    if (!motion.expanded) Spacer(Modifier.size(0.dp))
                }
            }
            Box(Modifier.fillMaxSize().graphicsLayer { alpha = motion.sheetA; translationY = motion.sheetY }) {
                if (menu && motion.expanded) MoreMenu(m, behind, touch, anchor, { menu = false; comparing = m.track; modal = it }, { menu = false; m.track?.let(m::radio) }, { menu = false; m.track?.let(::share) }) { menu = false; m.track?.let { m.onCard(it) } }
            }
            if (panel.shown) SidePanel(m, panel, met, behind, touch) { t -> sheet = songActions(m, t, true, { adding = listOf(t); modal = "add" }, { share(t) }, saveActions(m, t) + ways(t.known("artistId"), t.known("albumId"))) { comparing = t; modal = "compare" } }
            if (searching && !motion.expanded) Suggestions(m, nav, met, behind, touch, { focus.clearFocus() }) { i -> i.track?.let { m.play(it) } ?: nav.open(i) }
            }
            sheet?.let { ActionSheet(it, met, everything, touch) { sheet = null } }
            m.toast?.let { Toast(it, met, behind, motion.expanded, touch, if (nav.place.kind == "playlist" && nav.sift().chosen.isNotEmpty()) CHOOSE_BAR else 0.dp) { val track = it.isTrack; m.dismissToast(); if (track && !motion.expanded) motion.open() } }
            if (misty) Splash(light, m.accent) { misty = false; onSplash() }
            NextUpView(m, met, behind, motion.expanded)
            m.computer?.let { ComputerScreens(m, it, met, everything, touch) }
            m.lounge?.let { l -> LoungeScreens(m, l, met, everything, touch) { onShare("Lunar Lounge", it) } }
            if (asking) UpdateWindow(m, m.updates!!, everything, touch)
            when (modal) {
                "" -> {}
                "add" -> PlaylistPicker(m, adding, everything, touch, { modal = "create" }) { modal = "" }
                "manage" -> PlaylistManage(m, managing!!, everything, touch, { nav.forget("library"); nav.back() }) { modal = "" }
                "compare" -> CompareWindow(m, comparing!!, everything, touch, { q -> modal = ""; panel.close(); if (motion.expanded) motion.close(); nav.search(q, "video") }) { modal = "" }
                "licenses" -> Licenses(everything, touch) { modal = "" }
                "stats" -> StatsReset(m, book, everything, touch) { modal = "" }
                "color" -> ColorWindow(if (coloring == "accentColor") "アクセントカラー" else "ビジュアライザーの色", m.set.text(coloring).ifEmpty { "#a78bfa" }, m, everything, touch, { if (coloring == "accentColor") m.set.put(coloring to it) else m.set.put(coloring to it, "vizColorMode" to "custom") }) { modal = "" }
                "create" -> PlaylistCreate(m, adding, everything, touch) { modal = "" }
                else -> Modal(m, modal, everything, touch) { modal = "" }
            }
        }
    }
}

@Composable
private fun BackdropView(m: PlayerModel, pal: Palette) = Spacer(Modifier.fillMaxSize().drawBehind {
    if (m.look.low) { drawRect(if (pal.light) Color(0xFFF2F0F8) else Color(0xFF100F18)); return@drawBehind }
    val full = IntSize(size.width.roundToInt(), size.height.roundToInt())
    val before = m.backdropBefore
    if (before == null && m.backdrop == null) drawRect(if (pal.light) Color(0xFFEFEDF6) else Color(0xFF0D0C13)) // The picture leaves no gaps.
    if (before != null) drawImage(before, dstSize = full, filterQuality = FilterQuality.Low)
    m.backdrop?.let { drawImage(it, dstSize = full, alpha = if (before != null) m.backdropFade else 1f, filterQuality = FilterQuality.Low) }
    val dim = if (pal.light) .16f else 1f
    for (s in STARS) { val d = s.size.dp.toPx(); drawCircle(Color.White, d / 2, Offset(s.x * size.width + d / 2, s.y * size.height + d / 2), alpha = s.alpha * dim) }
})

@Composable
private fun VizCanvas(m: PlayerModel, met: Metrics, pal: Palette, motion: Motion) {
    // The wave only fills the bottom, so only that part of the screen changes with it.
    val top = if (m.viz.settings.wave) (met.height.value * .72f).roundToInt() - 1 else 0
    Spacer(Modifier.padding(top = top.dp).fillMaxSize().graphicsLayer { alpha = motion.vizA }.drawBehind {
    m.viz.frame // Redraws, and nothing else, with every visualizer frame.
    drawIntoCanvas { val n = it.nativeCanvas; n.save(); n.translate(0f, size.height - met.height.toPx()); m.viz.draw(n, met.width.value, met.height.value, density, m.accent.toArgb(), pal.light); n.restore() }
    })
}

private fun Modifier.dismissSwipe(motion: Motion, scroll: androidx.compose.foundation.ScrollState) = pointerInput(motion) {
    awaitEachGesture {
        val d = awaitFirstDown() // Buttons and the slider take theirs first.
        if (scroll.value > 4.dp.toPx() || motion.closing) return@awaitEachGesture
        var on: Boolean? = null
        var y = 0f; var lastY = 0f; var lastAt = d.uptimeMillis; var speed = 0f
        while (true) {
            val e = awaitPointerEvent()
            val c = e.changes.firstOrNull { it.id == d.id }
            if (c == null || c.taken) { if (on == true) motion.endDismiss(false); break }
            if (c.changedToUpIgnoreConsumed()) {
                if (on == true) motion.endDismiss(y > max(88.dp.toPx(), size.height * .22f) || (y > 36.dp.toPx() && speed > .42f))
                break
            }
            val p = c.position - d.position
            if (on == null && p.getDistance() > viewConfiguration.touchSlop && (abs(p.x) >= 8.dp.toPx() || abs(p.y) >= 8.dp.toPx())) {
                on = p.y > 0 && p.y > abs(p.x) * 1.2f && scroll.value <= 0
                if (on) motion.beginDismiss()
            }
            if (on == true) {
                c.consume()
                y = max(0f, p.y)
                // dp per millisecond, over the last move only.
                speed = (y - lastY) / density / max(1L, c.uptimeMillis - lastAt)
                lastY = y; lastAt = c.uptimeMillis
                motion.dragDismiss(y)
            }
        }
    }
}

@Composable
private fun MiniPlayer(m: PlayerModel, met: Metrics, motion: Motion, touch: Touch, page: GraphicsLayer, bars: BarsAbove, modifier: Modifier) {
    val pal = LocalPalette.current
    val accent = m.accent
    val strip = remember { arrayOfNulls<LayoutCoordinates>(1) }; val color by rememberUpdatedState(accent); val dens = LocalDensity.current
    DisposableEffect(m, bars) {
        val surface = bars.add { on -> if (!on) m.syncStep(true) }; val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG); val round = android.graphics.Path()
        if (surface != null) m.stripAbove = { step ->
            val c = strip[0]
            if (!bars.kept || bars.unseen() || bars.covered() || c == null || !c.isAttached) { surface.away(); false } else {
                val at = c.positionInWindow(); val w = c.size.width.toFloat(); val h = c.size.height.toFloat(); val r = with(dens) { 17.dp.toPx() }
                surface.place(android.graphics.Rect(at.x.roundToInt(), at.y.roundToInt(), (at.x + w).roundToInt(), (at.y + h).roundToInt()))
                fun line() = surface.paint { round.rewind(); round.addRoundRect(at.x, at.y, at.x + w, at.y + 4 * r, r, r, android.graphics.Path.Direction.CW); clipRect(at.x, at.y, at.x + w * step / 1000f, at.y + h); paint.color = color.toArgb(); drawPath(round, paint) }
                if (surface.shown) { bars.withBars { if (surface.shown) line() }; true } else line()
            }
        }
        onDispose { m.stripAbove = null; surface?.let(bars::remove) }
    }
    val w = met.width - 20.dp
    Box(modifier.size(w, 60.dp).then(if (motion.expanded && !motion.closing && motion.miniA == 0f) Modifier else Modifier.pointerInput(motion) {
        awaitEachGesture {
            val d = awaitFirstDown()
            if (motion.expanded) return@awaitEachGesture
            var mode = 0 // 1 open, 2 skip, 3 ignore
            var startY = d.position.y; var dy = 0f; var dx = 0f; var lastDy = 0f; var lastAt = d.uptimeMillis; var speed = 0f
            while (true) {
                val c = awaitPointerEvent().changes.firstOrNull { it.id == d.id }
                if (c == null || c.taken) { if (mode == 1) motion.endOpen(false) else if (mode == 2) motion.endSkip(); break }
                if (c.changedToUpIgnoreConsumed()) {
                    when (mode) {
                        0 -> if (d.position.x < size.width - 140.dp.toPx()) motion.open()
                        // A flick decides by direction; a slow release goes to the nearer side.
                        1 -> { val v = if (c.uptimeMillis - lastAt > 80) 0f else speed; motion.endOpen(if (abs(v) > .3f) v > 0 else -dy > motion.miniTop * .35f) }
                        2 -> { motion.endSkip(); if (dx <= -48.dp.toPx()) m.next() else if (dx >= 48.dp.toPx()) m.prev() }
                    }
                    break
                }
                val p = c.position - d.position
                val slop = 8.dp.toPx()
                if (mode == 0 && p.getDistance() > viewConfiguration.touchSlop && (abs(p.x) >= slop || abs(p.y) >= slop)) {
                    if (p.y < -slop && abs(p.y) > abs(p.x) * 1.15f) { mode = 1; startY = c.position.y; lastAt = c.uptimeMillis; motion.beginOpen(); c.consume(); continue }
                    mode = if (abs(p.x) > 12.dp.toPx() && abs(p.x) > abs(p.y) * 1.3f) 2 else 3
                }
                if (mode == 1) {
                    dy = c.position.y - startY
                    speed = speed * .4f + (lastDy - dy) / density / max(1L, c.uptimeMillis - lastAt) * .6f
                    lastDy = dy; lastAt = c.uptimeMillis
                    motion.dragOpen(dy); c.consume()
                } else if (mode == 2) { dx = p.x; motion.dragSkip((dx * .45f).coerceIn(-72.dp.toPx(), 72.dp.toPx())); c.consume() }
            }
        }
    })) {
        Box(Modifier.fillMaxSize().graphicsLayer { translationX = motion.miniX; translationY = motion.miniY; alpha = motion.miniA }) {
            Box(Modifier.fillMaxSize().glass(page, 10.dp, 18.dp, if (pal.light) Color(0xFFF3F1FA) else Color(0xFF161522), if (pal.light) white(.76f) else rgba(16, 14, 26, .76f), if (pal.light) ink(.12f) else white(.14f), if (pal.light) white(.80f) else white(.14f),
                if (pal.light) listOf(Shadow(12.dp, 28.dp, ink(.16f)), Shadow(2.dp, 8.dp, ink(.08f))) else listOf(Shadow(12.dp, 32.dp, Color.Black.copy(alpha = .48f)), Shadow(2.dp, 8.dp, Color.Black.copy(alpha = .28f)))))
            Box(Modifier.fillMaxSize().graphicsLayer().padding(hair).clip(RoundedCornerShape(17.dp))) {
                Box(Modifier.fillMaxWidth().height(2.5.dp).onGloballyPositioned { strip[0] = it }.graphicsLayer { clip = true }.drawBehind { drawRect(if (pal.light) ink(.12f) else white(.08f)) }) {
                    Spacer(Modifier.fillMaxSize().graphicsLayer { translationX = size.width * (m.miniStep / 1000f - 1) }.drawBehind { drawRect(accent) }) // Only moved, see ThreeBars.
                }
                Row(Modifier.fillMaxSize().padding(start = 9.dp, end = 8.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                    Row(Modifier.weight(1f), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
                        Thumb(m.cover?.thumb, 44.dp, 10.dp)
                        Column {
                            CssText(m.track?.title ?: "—", 13.5f, pal.text, weight = 600)
                            val far = m.far
                            if (far == null) CssText(m.track?.artist.orEmpty(), 11.5f, pal.sub)
                            else Row(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalAlignment = Alignment.CenterVertically) { Icon(Icons.pc, 12.dp, accent); CssText(far.name, 11.5f, pal.sub) }
                        }
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(2.dp), verticalAlignment = Alignment.CenterVertically) {
                        // Sits at the left of its button in the current app (its style loses the centring there).
                        GhostButton("mini-prev", "前へ", Icons.prev, 40.dp, 21.dp, touch, shift = (-9.5).dp) { m.prev() }
                        PlayButton("mini-play", 42.dp, 21.dp, touch, m.playing, accent) { m.toggle() }
                        GhostButton("mini-next", "次へ", Icons.next, 40.dp, 21.dp, touch) { m.next() }
                    }
                }
            }
        }
    }
}

@Composable
fun Thumb(art: ImageBitmap?, size: Dp, radius: Dp, bg: Float = .06f) = Box(Modifier.size(size).clip(RoundedCornerShape(radius)).drawBehind { drawRect(white(bg)) }) {
    if (art != null) Image(art, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop, filterQuality = FilterQuality.High)
}

/** The backdrop without its stars, as the blur of the bars leaves it. */
fun DrawScope.drawPlainBackdrop(m: PlayerModel, pal: Palette, met: Metrics, dy: Float = 0f) {
    val full = IntSize(met.width.toPx().roundToInt(), met.height.toPx().roundToInt()); val at = IntOffset(0, dy.roundToInt())
    clipRect {
        val before = m.backdropBefore
        if (before == null && m.backdrop == null) drawRect(if (pal.light) Color(0xFFEFEDF6) else Color(0xFF0D0C13))
        if (before != null) drawImage(before, dstOffset = at, dstSize = full, filterQuality = FilterQuality.Low)
        m.backdrop?.let { drawImage(it, dstOffset = at, dstSize = full, alpha = if (before != null) m.backdropFade else 1f, filterQuality = FilterQuality.Low) }
    }
}

@Composable
private fun TabBar(m: PlayerModel, nav: Browse, touch: Touch, met: Metrics, onOpen: (String) -> Unit, modifier: Modifier) {
    val pal = LocalPalette.current; val accent = m.accent; val line = hair
    Row(modifier.fillMaxWidth().height(58.dp + met.safeBottom).drawBehind { if (m.look.low) drawRect(if (pal.light) Color(0xFFF6F4FB) else Color(0xFF14131E)) else { drawPlainBackdrop(m, pal, met, size.height - met.height.toPx()); drawRect(if (pal.light) rgba(246, 244, 251, .78f) else rgba(10, 9, 16, .72f)) }; drawRect(if (pal.light) ink(.12f) else pal.line, size = Size(size.width, line.toPx())) }
        .pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume() } }.padding(start = 6.dp, end = 6.dp, top = 4.4.dp, bottom = met.safeBottom), Arrangement.SpaceAround, Alignment.CenterVertically) {
        for ((label, icon) in listOf("Home" to Icons.home, "Search" to Icons.search, "Library" to Icons.library, "History" to Icons.history, "Stats" to Icons.stats, "Settings" to Icons.settings)) {
            val kind = label.lowercase(); val on = nav.place.kind == kind; val col = if (on) pal.text else pal.sub
            val s by animateFloatAsState(if (touch.active == "tab-$kind") .985f else 1f, tween(100, easing = EaseCss), label = "press")
            Column(Modifier.graphicsLayer { scaleX = s; scaleY = s }.height(48.dp).defaultMinSize(minWidth = 48.dp).cssTap("tab-$kind", touch, label, rememberTap { onOpen(kind) })
                .then(if (on) Modifier.drawBehind { drawRoundRect(androidx.compose.ui.graphics.Brush.linearGradient(listOf(accent.copy(alpha = .26f), accent.copy(alpha = .10f)), Offset(size.width * .15f, 0f), Offset(size.width * .85f, size.height)), cornerRadius = CornerRadius(12.dp.toPx())) }.cssBox(12.dp, Color.Transparent, accent.copy(alpha = .36f), white(.12f)) else Modifier)
                .padding(horizontal = 8.dp + hair), Arrangement.spacedBy(3.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
                Icon(icon, 20.dp, col); CssText(label, 10f, col, weight = 600, spacing = .01f, lineHeight = 1f)
            }
        }
    }
}

/** Not a copy of a screen: something to swipe the player over, and the switches for comparing. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun Chip(text: String, on: Boolean, accent: Color, touch: Touch, modifier: Modifier = Modifier, label: String = text, scrolls: Boolean = false, onTap: () -> Unit) {
    val pal = LocalPalette.current
    val key = "chip-$label"; val tap = rememberTap(onTap)
    Box(modifier.then(if (scrolls) Modifier.cssTapScroll(key, touch, tap).semantics { contentDescription = label; role = androidx.compose.ui.semantics.Role.Button; onClick { tap(); true } } else Modifier.cssTap(key, touch, label, tap)).cssBox(99.dp, if (pal.light) ink(.06f) else if (on) accent.copy(alpha = .28f) else pal.glass, if (on) accent.copy(alpha = .7f) else pal.line, white(.08f)).padding(horizontal = 14.dp + hair, vertical = 7.dp + hair), Alignment.Center) {
        CssText(text, 12.5f, if (on) pal.text else pal.sub)
    }
}

@Composable
private fun MoreMenu(m: PlayerModel, behind: GraphicsLayer, touch: Touch, anchor: Rect, onModal: (String) -> Unit, onRadio: () -> Unit, onShare: () -> Unit, onCard: () -> Unit) {
    val pal = LocalPalette.current
    var size by remember { mutableStateOf(IntSize.Zero) }
    val gap = with(LocalDensity.current) { 10.dp.toPx() }
    // Three columns, each as wide as its widest button.
    Column(Modifier.absoluteOffset { IntOffset((anchor.right - size.width).roundToInt(), (anchor.top - gap - size.height).roundToInt()) }.onSizeChanged { size = it }
        .graphicsLayer { alpha = if (size == IntSize.Zero) 0f else 1f }
        .glass(behind, 12.dp, 18.dp, pal.flat, pal.floating, pal.line, white(.12f), listOf(Shadow(20.dp, 50.dp, Color.Black.copy(alpha = .55f)))).pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume(); touch.hovered = "menu-box" } }.padding(10.dp + hair)) {
        val ab = m.ab
        val abText = ab?.let { if (it.b == null) "A ${fmtTime(it.a)}" else "${fmtTime(it.a)}–${fmtTime(it.b)}" }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            MenuButton("menu-pitch", "音程（キー変更）", "音程", Icons.pitch, if (m.semitones != 0) fmtSemis(m.semitones) else null, true, m.accent, touch) { onModal("pitch") }
            MenuButton("menu-ab", "A-Bリピート", "A-Bリピート", Icons.abLoop, abText, true, m.accent, touch) { m.tapAb() }
            MenuButton("menu-speed", "再生速度", "再生速度", null, fmtSpeed(m.speed), false, m.accent, touch) { m.cycleSpeed() }
        }
        Spacer(Modifier.height(8.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            MenuButton("menu-sleep", "スリープタイマー", "タイマー", Icons.sleep, m.sleepLabel, true, m.accent, touch) { onModal("sleep") }
            MenuButton("menu-share", "共有", "共有", Icons.share, null, false, m.accent, touch) { onShare() }
            MenuButton("menu-card", "カードを共有", "カード", Icons.card, null, false, m.accent, touch) { onCard() }
        }
        Spacer(Modifier.height(8.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            MenuButton("menu-radio", "ラジオを開始", "ラジオ", Icons.radio, null, false, m.accent, touch) { onRadio() }
        }
        if (m.canCompare(m.track)) CompareTile(touch) { onModal("compare") }
    }
}

@Composable
private fun MenuButton(key: String, label: String, name: String, icon: List<IconPart>?, text: String?, tinted: Boolean, accent: Color, touch: Touch, onTap: () -> Unit) {
    val pal = LocalPalette.current
    val on = tinted && text != null
    val hover = touch.hovered == key; val active = touch.active == key
    val bg by animateColorAsState(if (!hover) pal.glass else if (pal.light) ink(.07f) else white(.14f), tween(250, easing = EaseCss), label = "bg")
    val s by animateFloatAsState(if (active) .97f else 1f, tween(180, easing = EaseOut), label = "scale")
    val tint = if (pal.light) Color(0xFF6D3FD4) else accent
    Box(Modifier.size(76.dp, 58.dp).cssTap(key, touch, label, rememberTap(onTap)).graphicsLayer { scaleX = s; scaleY = s }
        .cssBox(12.dp, bg, if (on) (if (pal.light) rgba(109, 63, 212, .55f) else accent.copy(alpha = .6f)) else pal.line, white(.10f)), Alignment.TopCenter) {
        Box(Modifier.padding(top = 7.dp).height(28.dp), Alignment.Center) {
        // Every tile keeps its width: a label squeezes the icon out (its gap stays) and may run over the edge.
        if (text != null) CssText(text, 13.5f, if (on) pal.readable(tint) else pal.text, Modifier.wrapContentWidth(unbounded = true).padding(start = if (on) 6.dp else 0.dp), tabular = !on)
        else if (icon != null) Icon(icon, 20.dp, pal.text)
        }
        CssText(name, 10.5f, pal.sub, Modifier.align(Alignment.BottomCenter).padding(bottom = 6.dp))
    }
}

@Composable
private fun Toast(t: ToastInfo, met: Metrics, behind: GraphicsLayer, expanded: Boolean, touch: Touch, lift: Dp, onTap: () -> Unit) {
    val pal = LocalPalette.current
    val p = remember(t) { Animatable(0f) }
    LaunchedEffect(t) { p.animateTo(1f, tween(if (expanded) 300 else 350, easing = EaseOut)) }
    Box(Modifier.fillMaxSize().padding(start = 12.dp, end = 12.dp, top = met.safeTop + 56.dp, bottom = 140.dp + met.safeBottom + lift), if (expanded) Alignment.TopStart else Alignment.BottomStart) {
        Row(Modifier.graphicsLayer { alpha = p.value; translationY = (1 - p.value) * (if (expanded) -12 else 14) * density }.fillMaxWidth()
            .glass(behind, 12.dp, 16.dp, pal.flat, pal.floating, pal.line, white(.12f), listOf(Shadow(22.dp, 54.dp, Color.Black.copy(alpha = .5f))))
            .cssTap("toast", touch, null, rememberTap(onTap)).padding(start = 8.dp + hair, top = 8.dp + hair, bottom = 8.dp + hair, end = 14.dp + hair), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
            if (t.art != null) Thumb(t.art, 38.dp, 10.dp, .07f) else if (t.track?.remote == true) Art(t.track.id, t.track.art, 38.dp, 38.dp, 10.dp, bg = white(.07f))
            Column(Modifier.weight(1f)) { CssText(t.title, 14f, pal.text, weight = 600); CssText(t.artist, 12f, pal.sub) }
            t.undo?.let { f -> Box(Modifier.cssTapNear(6.dp, 8.dp, "toast-undo", touch, t.act, rememberTap(f)).cssBox(99.dp, pal.glass, pal.line, white(.10f)).padding(horizontal = 13.dp, vertical = 7.dp)) { CssText(t.act, 12.5f, pal.readable(LocalAccent.current), weight = 600) } }
        }
    }
}

@Composable
private fun NextUpView(m: PlayerModel, met: Metrics, behind: GraphicsLayer, expanded: Boolean) {
    val n = m.nextUp ?: return
    val pal = LocalPalette.current
    val a = remember { Animatable(0f) }; val y = remember { Animatable(1f) }
    LaunchedEffect(m.nextUpShown) { val to = if (m.nextUpShown) 1f else 0f; launch { a.animateTo(to, tween(500, easing = EaseCss)) }; y.animateTo(1 - to, tween(500, easing = EaseOut)) }
    if (a.value == 0f && !m.nextUpShown) return
    Box(Modifier.fillMaxSize().padding(top = met.safeTop + 56.dp, bottom = 140.dp + met.safeBottom), if (expanded) Alignment.TopCenter else Alignment.BottomCenter) {
        Row(Modifier.graphicsLayer { alpha = a.value; translationY = y.value * (if (expanded) -12 else 12) * density }.width(minOf(met.width - 24.dp, 380.dp))
            .glass(behind, 12.dp, 99.dp, Color.Unspecified, pal.floating, pal.line, if (pal.light) white(.7f) else white(.10f), listOf(Shadow(18.dp, 44.dp, if (pal.light) ink(.18f) else Color.Black.copy(alpha = .45f))))
            .padding(start = 8.dp + hair, top = 8.dp + hair, bottom = 8.dp + hair, end = 14.dp + hair), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
            if (n.art != null) Image(n.art, null, Modifier.size(36.dp).clip(CircleShape), contentScale = ContentScale.Crop) else Spacer(Modifier.size(36.dp))
            Column {
                CssText("NEXT", 9f, pal.readable(m.accent), weight = 700, spacing = .34f)
                CssText(n.title, 13.5f, pal.text, weight = 600); CssText(n.artist, 11.5f, pal.sub)
            }
        }
    }
}

@Composable
private fun Modal(m: PlayerModel, kind: String, behind: GraphicsLayer, touch: Touch, onClose: () -> Unit) {
    val pal = LocalPalette.current
    Window(if (kind == "sleep") "スリープタイマー" else "音程（キー変更）", behind, touch, onClose) {
            if (kind == "sleep") {
                val row = @Composable { label: String, f: () -> Unit ->
                    val hover = touch.hovered == "sleep-$label"
                    Box(Modifier.padding(bottom = 10.dp).fillMaxWidth().cssTap("sleep-$label", touch, label, rememberTap { f(); onClose() }).drawBehind { if (hover) drawRoundRect(if (pal.light) ink(.07f) else white(.10f), cornerRadius = CornerRadius(12.dp.toPx())) }.padding(horizontal = 10.dp, vertical = 8.dp)) { CssText(label, 14f, pal.text) }
                }
                for (min in intArrayOf(15, 30, 45, 60, 90)) row("${min}分") { m.sleepIn(min) }
                row("この曲の終わりまで") { m.sleepAtTrackEnd() }
                Row(Modifier.fillMaxWidth().padding(top = 6.dp), Arrangement.spacedBy(8.dp, Alignment.End)) {
                    if (m.sleepLabel != null) ModalButton("タイマーを解除", 2, m.accent, touch) { m.clearSleep(); onClose() }
                    ModalButton("閉じる", 0, m.accent, touch, onClose)
                }
            } else {
                var said by remember { mutableStateOf("") }
                fun pick(v: Int) { m.changePitch(v); said = if (v == 0) "原曲に戻しました" else "音程を ${fmtSemis(v)}半音に設定しました" }
                CssText(said, 12.5f, pal.sub, Modifier.padding(vertical = 12.5.dp).fillMaxWidth().defaultMinSize(minHeight = 18.dp))
                CssText(if (m.semitones == 0) "±0（原曲）" else "${fmtSemis(m.semitones)}半音", 24f, pal.text, Modifier.padding(top = 14.dp, bottom = 12.dp).fillMaxWidth(), weight = 700, align = TextAlign.Center, tabular = true)
                CssText("音程（半音）", 12.5f, pal.sub, Modifier.padding(bottom = 15.dp))
                val accent = m.accent
                Spacer(Modifier.fillMaxWidth().height(16.dp).pointerInput(Unit) {
                    fun at(x: Float) = ((x - 8.dp.toPx()) / (size.width - 16.dp.toPx()) * 24 - 12).roundToInt().coerceIn(-12, 12)
                    awaitEachGesture { val d = awaitFirstDown(); d.consume(); m.changePitch(at(d.position.x)); while (true) { val c = awaitPointerEvent().changes.first(); if (c.changedToUpIgnoreConsumed()) { pick(m.semitones); break }; m.changePitch(at(c.position.x)); c.consume() } }
                }.drawBehind {
                    val x = 8.dp.toPx() + (m.semitones + 12) / 24f * (size.width - 16.dp.toPx()); val h = 8.dp.toPx(); val y = (size.height - h) / 2
                    drawRoundRect(if (pal.light) Color(0xFFEFEFEF) else Color.White, Offset(0f, y), Size(size.width, h), CornerRadius(h / 2))
                    clipRect(right = x) { drawRoundRect(accent, Offset(0f, y), Size(size.width, h), CornerRadius(h / 2)) }
                    drawCircle(accent, 8.dp.toPx(), Offset(x, size.height / 2))
                })
                Row(Modifier.fillMaxWidth().padding(top = 23.8.dp).height(IntrinsicSize.Max), Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally)) {
                    for (v in intArrayOf(-2, -1, 0, 1, 2)) Chip(if (v == 0) "原曲" else fmtSemis(v), false, accent, touch, Modifier.fillMaxHeight()) { pick(v) }
                }
                Row(Modifier.padding(top = 26.dp).fillMaxWidth().cssTap("formant", touch, "声質を保つ（フォルマント補正）", rememberTap {
                    m.switchVoice(); said = if (m.keepVoice) "フォルマント補正を有効にしました" else "フォルマント補正を無効にしました"
                }).heightIn(min = 22.dp).padding(start = 1.5.dp), Arrangement.spacedBy(11.dp, Alignment.CenterHorizontally), Alignment.CenterVertically) {
                    val on = m.keepVoice
                    Spacer(Modifier.size(16.dp).drawBehind {
                        val r = CornerRadius(2.5.dp.toPx())
                        if (!on) { drawRoundRect(Color(0xFF767676), cornerRadius = r); val e = 1.dp.toPx(); drawRoundRect(Color.White, Offset(e, e), Size(size.width - 2 * e, size.height - 2 * e), CornerRadius(1.5.dp.toPx())) }
                        else {
                            drawRoundRect(accent, cornerRadius = r)
                            val u = size.width / 13
                            drawPath(Path().apply { moveTo(3f * u, 6.6f * u); lineTo(5.6f * u, 9.2f * u); lineTo(10.2f * u, 3.9f * u) }, Color.White, style = androidx.compose.ui.graphics.drawscope.Stroke(1.8f * u))
                        }
                    })
                    CssText("声質を保つ（フォルマント補正）", 13f, pal.text)
                }
                CssText("音質を保ちながらリアルタイムでキーを変更します。ボーカルの声質変化を抑えたい場合はフォルマント補正をオンにしてください。", 12.5f, pal.sub, Modifier.padding(vertical = 28.5.dp).fillMaxWidth(), maxLines = 9)
                Row(Modifier.fillMaxWidth(), Arrangement.End) { ModalButton("閉じる", 1, accent, touch, onClose) }
            }
    }
}
