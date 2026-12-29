package com.ayular.lunar_light_music

import android.os.Build
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.changedToUpIgnoreConsumed
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.layout.ParentDataModifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import kotlin.math.abs
import kotlin.math.roundToInt

// ---- what is kept ----

/** The names and defaults of the current app's settings. */
class Settings(saved: String? = null) {
    private val v = mutableStateMapOf<String, Any>().apply { putAll(DEFAULTS) }
    var onChange: () -> Unit = {}
    var onSave: (String) -> Unit = {}

    init {
        saved?.let { s -> runCatching { org.json.JSONObject(s) }.getOrNull() }?.let { o ->
            // Before version 2 the song notice was on for everyone, and was saved along with any other choice.
            for ((k, d) in DEFAULTS) if (o.has(k) && !(k == "toastEnabled" && o.optInt("version") < 2)) runCatching { when (d) {
                is Boolean -> o.getBoolean(k); is Float -> o.getDouble(k).toFloat(); is String -> o.getString(k)
                else -> o.getJSONArray(k).let { a -> List(a.length()) { i -> if ((d as List<*>).firstOrNull() is Float) a.getDouble(i).toFloat() else a.getString(i) } }
            } }.onSuccess { v[k] = it }
        }
    }

    fun on(k: String) = v[k] as Boolean
    fun num(k: String) = v[k] as Float
    fun text(k: String) = v[k] as String
    @Suppress("UNCHECKED_CAST") fun <T> list(k: String) = v[k] as List<T>
    fun put(vararg p: Pair<String, Any>) { v.putAll(p); onChange(); onSave(json()) }
    fun json() = org.json.JSONObject().put("version", 2).apply { for ((k, x) in v) put(k, when (x) { is Float -> x.toString().toDouble(); is List<*> -> org.json.JSONArray(x.map { if (it is Float) it.toString().toDouble() else it }); else -> x }) }.toString()

    companion object {
        val DEFAULTS: Map<String, Any> = mapOf(
            "eqEnabled" to false, "eqGains" to List(5) { 0f }, "preampDb" to 0f, "limiter" to true, "loudnessNormalize" to false, "skipSilence" to false, "fadeInSec" to 0f, "crossfadeSec" to 0f,
            "visualizer" to true, "vizPreset" to "standard", "vizColorMode" to "accent", "vizCustomColor" to "#c05f8e", "vizStyle" to "bars", "vizFps" to 20f, "vizIntensity" to .8f, "vizSensitivity" to 1.15f,
            "vizResponse" to 65f, "vizContrast" to 1.15f, "vizCeiling" to 1f, "vizBarHeight" to .26f, "vizBarWidth" to .66f, "vizBarCount" to 32f,
            "toastEnabled" to false, "notifyNextUp" to true, "autoContinue" to true, "startView" to "home", "showSplash" to false, "theme" to "dark", "reduceMotion" to false, "blurStrength" to 100f, "blurOpacity" to 100f, "highRefreshRate" to false,
            "lowPowerMode" to false, "playbackRate" to 1f, "pitchSemitones" to 0f, "pitchPreserveFormant" to false, "preferredCodec" to "auto", "mobileDataSaver" to false, "showUnofficialNote" to true, "showAmbientClock" to true, "lyricsAutoScroll" to true, "lyricsOffsets" to "{}", "lyricsFontSize" to 15f, "accentColor" to "",
            "audioCacheMaxMb" to "512", "saveWifiOnly" to true, "recordYtmHistory" to true, "resumePlayback" to true, "recordSearchHistory" to true, "showRecentPlays" to true,
            "sponsorBlock" to false, "sponsorBlockCategories" to listOf("music_offtopic", "sponsor", "intro", "outro"), "lastfmEnabled" to false, "autoCheckUpdates" to true, "updateNotify" to true, "autoUpdate" to true, "playlistsLately" to "", "newPlaylistHere" to false,
            "aiSongs" to "pass", "passedArtists" to emptyList<String>(), "keptSongs" to emptyList<String>(),
        )
    }
}

/** How much of the blurring is drawn. */
data class Look(val blur: Float = 1f, val opacity: Float = 1f, val low: Boolean = false) { val clear get() = !low && blur > 0 && opacity > 0 }
val LocalLook = compositionLocalOf { Look() }

/** "Reduce motion" and the light mode: every timed change of this app is over at once. */
@Volatile var quick = false
fun <T> tween(durationMillis: Int = 300, delayMillis: Int = 0, easing: androidx.compose.animation.core.Easing = androidx.compose.animation.core.FastOutSlowInEasing) =
    androidx.compose.animation.core.tween<T>(if (quick) 0 else durationMillis, if (quick) 0 else delayMillis, easing)

fun parseHex(s: String): Int? = if (Regex("#[0-9a-fA-F]{6}").matches(s)) s.drop(1).toInt(16) or (0xFF shl 24) else null

// ---- parts ----

/** Rows whose exact height, in fractions of a pixel, is known: they add up like the browser's. */
private class Tall(val h: Float) : ParentDataModifier { override fun Density.modifyParentData(parentData: Any?) = this@Tall }
fun Modifier.tall(h: Float): Modifier = then(Tall(h))

@Composable
fun Rows(modifier: Modifier = Modifier, content: @Composable () -> Unit) = androidx.compose.ui.layout.Layout(content, modifier) { l, c ->
    val p = l.map { it.measure(c.copy(minHeight = 0, maxHeight = Constraints.Infinity)) }
    var y = 0f
    val tops = l.mapIndexed { i, m -> y.also { val h = (m.parentData as? Tall)?.let { it.h * density }; y += if (h != null && abs(h - p[i].height) < 5) h else p[i].height.toFloat() } }
    layout(c.maxWidth, y.roundToInt()) { p.forEachIndexed { i, x -> x.place(0, tops[i].roundToInt()) } }
}


class SelectState { var id by mutableStateOf(""); var box by mutableStateOf(Rect.Zero); var options: List<String> = emptyList(); var on = 0; var pick: (Int) -> Unit = {} }

/** The glass drop-down of custom-select.js: the closed box ... */
@Composable
fun SelectBox(id: String, label: String, options: List<String>, on: Int, state: SelectState, touch: Touch, accent: Color, pick: (Int) -> Unit) {
    val pal = LocalPalette.current; val open = state.id == id; val hover = touch.hovered == "select-$id"; var box by remember { mutableStateOf(Rect.Zero) }
    Row(Modifier.width(320.dp).height(34.dp).onGloballyPositioned { box = it.boundsInRoot(); if (state.id == id) state.box = box }
        .cssTapScroll("select-$id", touch, rememberTap { if (open) state.id = "" else { state.box = box; state.options = options; state.on = on; state.pick = pick; state.id = id } }).semantics { contentDescription = label }
        .cssBox(10.dp, if (open && !pal.light) accent.copy(alpha = .14f) else if (hover) (if (pal.light) ink(.09f) else white(.13f)) else if (pal.light) ink(.05f) else white(.08f),
            if (open) accent.copy(alpha = .7f) else if (hover) accent.copy(alpha = .45f) else pal.line).padding(horizontal = 12.dp + hair), Arrangement.SpaceBetween, Alignment.CenterVertically) {
        CssText(options[on], 13f, pal.text, Modifier.weight(1f, false))
        Spacer(Modifier.size(15.dp).graphicsLayer { alpha = .75f; rotationZ = if (open) 180f else 0f }.drawBehind {
            val u = size.width / 24; val w = 2 * u
            drawLine(pal.text, Offset(7 * u, 10 * u), Offset(12 * u, 15 * u), w, StrokeCap.Round); drawLine(pal.text, Offset(12 * u, 15 * u), Offset(17 * u, 10 * u), w, StrokeCap.Round)
        })
    }
}

/** ... and its list, laid over everything in the parent. `bottom`: where the room ends; the list opens upwards when it would not fit. */
@Composable
fun SelectMenu(state: SelectState, touch: Touch, accent: Color, bottom: Dp = 9999.dp) {
    if (state.id.isEmpty()) return
    val pal = LocalPalette.current; var at by remember { mutableStateOf(Offset.Zero) }; var height by remember { mutableStateOf(0) }
    Box(Modifier.fillMaxSize().onGloballyPositioned { at = it.positionInRoot() }) {
        Spacer(Modifier.fillMaxSize().pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume(); state.id = "" } })
        val p = remember(state.id) { Animatable(0f) }
        LaunchedEffect(state.id) { p.animateTo(1f, tween(150, easing = EaseOut)) }
        Column(Modifier.absoluteOffset { val gap = 6.dp.toPx(); val b = state.box; IntOffset((b.left - at.x).roundToInt(), ((if (b.bottom + gap + height > bottom.toPx()) b.top - gap - height else b.bottom + gap) - at.y).roundToInt()) }
            .width(with(LocalDensity.current) { state.box.width.toDp() }).onGloballyPositioned { height = it.size.height }
            .graphicsLayer { alpha = p.value; translationY = (1 - p.value) * 8 * density }
            .cssBox(14.dp, if (pal.light) white(.94f) else rgba(18, 16, 28, .94f), pal.line, if (pal.light) white(.8f) else white(.10f), listOf(if (pal.light) Shadow(18.dp, 46.dp, ink(.18f)) else Shadow(20.dp, 54.dp, Color.Black.copy(alpha = .6f)))).padding(5.dp + hair)) {
            state.options.forEachIndexed { i, label ->
                val on = i == state.on; val hover = touch.hovered == "opt-$i"
                Box(Modifier.fillMaxWidth().cssTap("opt-$i", touch, label, rememberTap { state.id = ""; state.pick(i) })
                    .drawBehind { val c = if (on) accent.copy(alpha = if (pal.light) .18f else .24f) else if (hover) (if (pal.light) ink(.07f) else white(.10f)) else Color.Transparent; drawRoundRect(c, cornerRadius = CornerRadius(9.dp.toPx())) }
                    .padding(horizontal = 11.dp, vertical = 8.dp)) { CssText(label, 13f, if (on) (if (pal.light) Color(0xFF5B2FC4) else pal.readable(accent)) else pal.text, weight = if (on) 600 else 400) }
            }
        }
    }
}

/** A range input: a tap or a sideways drag sets it, an up or down drag scrolls the page. */
@Composable
fun Slider(label: String, from: Float, to: Float, step: Float, value: Float, accent: Color, modifier: Modifier, slim: Boolean = false, onValue: (Float) -> Unit) {
    val pal = LocalPalette.current; val now by rememberUpdatedState(value); val set by rememberUpdatedState(onValue)
    fun snap(v: Float) = (from + ((v - from) / step).roundToInt() * step).coerceIn(from, to).let { (it * 1000).roundToInt() / 1000f }
    Spacer(modifier.height(if (pal.light) 24.dp else 16.dp).semantics { contentDescription = label; progressBarRangeInfo = ProgressBarRangeInfo(value, from..to); setProgress { set(snap(it)); true } }
        .pointerInput(from, to, step) {
            val knob = 16.dp.toPx()
            fun at(x: Float) { val v = snap(from + ((x - knob / 2) / (size.width - knob)).coerceIn(0f, 1f) * (to - from)); if (v != now) set(v) }
            awaitEachGesture {
                val d = awaitFirstDown(); var dragging = false
                while (true) {
                    val c = awaitPointerEvent().changes.firstOrNull { it.id == d.id } ?: break
                    if (!dragging && c.isConsumed) break
                    if (c.taken) break
                    if (c.changedToUpIgnoreConsumed()) { at(c.position.x); c.consume(); break }
                    val p = c.position - d.position
                    if (!dragging && p.getDistance() > viewConfiguration.touchSlop) { if (abs(p.y) > abs(p.x)) break; dragging = true }
                    if (dragging) { at(c.position.x); c.consume() }
                }
            }
        }.drawWithCache {
            val knob = 16.dp.toPx(); val x = knob / 2 + (value - from) / (to - from) * (size.width - knob); val mid = size.height / 2
            if (pal.light || slim) {
                val h = 4.dp.toPx(); val ring = 2.dp.toPx(); val shade = shadowPaint(6.dp.toPx(), ink(.22f)); val dy = 2.dp.toPx()
                onDrawBehind {
                    drawRoundRect(if (pal.light) ink(.16f) else Color.White.copy(.2f), Offset(0f, mid - h / 2), Size(size.width, h), CornerRadius(h / 2))
                    if (slim) drawRoundRect(accent, Offset(0f, mid - h / 2), Size(x, h), CornerRadius(h / 2))
                    drawIntoCanvas { it.nativeCanvas.drawCircle(x, mid + dy, knob / 2, shade) }
                    drawCircle(Color.White, knob / 2, Offset(x, mid)); drawCircle(accent, knob / 2 - ring, Offset(x, mid))
                }
            } else {
                // The browser's own look: the current app does not style it on dark.
                val h = 8.4f.dp.toPx(); val r = CornerRadius(h / 2); val e = 1.2f
                onDrawBehind {
                    fun part(a: Float, b: Float, c: Color) = clipRect(a, 0f, b, size.height) {
                        drawRoundRect(Color(0xFF949494), Offset(0f, mid - h / 2), Size(size.width, h), r)
                        drawRoundRect(c, Offset(e, mid - h / 2 + e), Size(size.width - 2 * e, h - 2 * e), CornerRadius(h / 2 - e))
                    }
                    part(x, size.width, Color(0xFFEFEFEF)); part(0f, x, accent)
                    drawCircle(accent, knob / 2, Offset(x, mid))
                }
            }
        })
}

@Composable
private fun ColorBox(id: String, label: String, hex: String, touch: Touch, onTap: () -> Unit) {
    val pal = LocalPalette.current; val c = Color(parseHex(hex) ?: 0)
    Box(Modifier.size(52.dp, 34.dp).cssTapScroll(id, touch, rememberTap(onTap)).semantics { contentDescription = label }.cssBox(10.dp, if (pal.light) ink(.05f) else white(.08f), pal.line)
        .padding(horizontal = 4.dp + hair, vertical = 6.dp + hair).drawBehind { drawRect(Color(0xFF777777)); val l = 1.dp.toPx(); drawRect(c, Offset(l, l), Size(size.width - 2 * l, size.height - 2 * l)) }.fillMaxSize())
}

/** Picks a colour by hue, saturation and lightness, in place of the browser's own dialog. */
@Composable
fun ColorWindow(title: String, start: String, m: PlayerModel, behind: GraphicsLayer, touch: Touch, onPick: (String) -> Unit, onClose: () -> Unit) {
    val pal = LocalPalette.current
    val (h0, s0, l0) = remember { rgbToHsl(parseHex(start) ?: 0xA78BFA) }
    var h by remember { mutableStateOf(h0) }; var s by remember { mutableStateOf(s0 * 100) }; var l by remember { mutableStateOf(l0 * 100) }
    val rgb = hslToRgb(h, s / 100, l / 100); val hex = "#%06x".format(rgb and 0xFFFFFF)
    Window(title, behind, touch, onClose) {
        Row(Modifier.fillMaxWidth().padding(vertical = 8.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
            Spacer(Modifier.size(52.dp, 34.dp).cssBox(10.dp, Color(rgb or (0xFF shl 24)), pal.line)); CssText(hex, 14f, pal.text)
        }
        @Composable fun line(name: String, to: Float, v: Float, f: (Float) -> Unit) {
            CssText(name, 12.5f, pal.sub, Modifier.padding(top = 8.dp, bottom = 6.dp)); Slider(name, 0f, to, 1f, v.roundToInt().toFloat(), Color(rgb or (0xFF shl 24)), Modifier.fillMaxWidth(), onValue = f)
        }
        line("色合い", 360f, h) { h = it }; line("鮮やかさ", 100f, s) { s = it }; line("明るさ", 100f, l) { l = it }
        Buttons { ModalButton("キャンセル", 0, m.accent, touch, onClose); ModalButton("決定", 1, m.accent, touch) { onClose(); onPick(hex) } }
    }
}

// ---- the page ----

private class SettingsUi(val m: PlayerModel, val touch: Touch, val select: SelectState, val color: (String) -> Unit) {
    val s get() = m.set

    @Composable fun label(text: String, modifier: Modifier = Modifier) = CssText(text, 12.5f, LocalPalette.current.sub, modifier)
    @Composable fun chip(text: String, on: Boolean, f: () -> Unit) = Chip(text, on, m.accent, touch, scrolls = true, onTap = f)
    /** For what is only shown here: the choice is kept, and a notice says that it has no effect in this trial. */
    @Composable fun toggle(text: String, k: String, idle: Boolean = false, f: (Boolean) -> Unit = {}) {
        val on = s.on(k)
        Row(Modifier.tall(16 + maxOf(chipHeight, if (text.length > 28) 2 * lineOf(12.5f) else 0f)).fillMaxWidth().padding(vertical = 8.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
            CssText(text, 12.5f, LocalPalette.current.sub, Modifier.weight(1f), maxLines = 2, lineHeight = if (text.length > 28) ratioOf(12.5f) else 0f)
            Chip(if (on) "有効" else "無効", on, m.accent, touch, Modifier, "$text ${if (on) "有効" else "無効"}", true) { s.put(k to !on); if (idle) m.notYet(text); f(!on) }
        }
    }
    val chipHeight @Composable get() = 15.53f + lineOf(12.5f)
    /** `high`: the height of what stands below the label. */
    @Composable fun row(text: String, high: Float, content: @Composable () -> Unit) = Column(Modifier.tall(24 + lineOf(12.5f, text) + high).fillMaxWidth().padding(vertical = 8.dp)) { label(text, Modifier.padding(bottom = 8.dp)); content() }
    @OptIn(ExperimentalLayoutApi::class)
    @Composable fun chips(text: String, high: Float = chipHeight, gap: Dp = 8.dp, content: @Composable () -> Unit) = row(text, high) { FlowRow(Modifier.layout { m, c -> val p = m.measure(c.copy(maxWidth = c.maxWidth + 6 /* the browser does not round every chip up */)); layout(minOf(p.width, c.maxWidth), p.height) { p.place(0, 0) } }, horizontalArrangement = Arrangement.spacedBy(gap), verticalArrangement = Arrangement.spacedBy(gap), itemVerticalAlignment = Alignment.CenterVertically) { content() } }
    @Composable fun pick(text: String, k: String, options: List<Pair<String, String>>, high: Float = chipHeight) = chips(text, high) { for ((v, l) in options) chip(l, s.text(k) == v) { s.put(k to v) } }
    @Composable fun slider(text: String, k: String, from: Float, to: Float, step: Float, idle: Boolean = false, value: Float = s.num(k), put: (Float) -> Unit = { s.put(k to it) }, fmt: (Float) -> String) {
        val h = 20f + if (LocalPalette.current.light) 8 else 0
        row(text, h) { Row(verticalAlignment = Alignment.CenterVertically) {
            Slider(text, from, to, step, value, m.accent, Modifier.padding(start = 2.dp, end = 10.dp, top = 2.dp, bottom = 2.dp).width(276.67.dp)) { put(it); if (idle) m.notYet(text) }
            label(fmt(value))
        } }
    }
    @Composable fun select(text: String, k: String, options: List<Pair<String, String>>) = row(text, 34f) {
        SelectBox(k, text, options.map { it.second }, options.indexOfFirst { it.first == s.text(k) }.coerceAtLeast(0), select, touch, m.accent) { s.put(k to options[it].first); if (m.account == null) m.notYet(text) }
    }
    /** Over the settings of a part that belong together. */
    @Composable fun head(text: String) = CssText(text, 12.5f, LocalPalette.current.readable(m.accent), Modifier.tall(22 + lineOf(12.5f, text)).fillMaxWidth().padding(top = 16.dp, bottom = 6.dp), weight = 700, spacing = .04f)
    @Composable fun note(text: String, lines: Int) = CssText(text, 12.5f, LocalPalette.current.sub, Modifier.tall(25 + lines * lineOf(12.5f)).fillMaxWidth().padding(vertical = 12.5.dp), maxLines = 5, lineHeight = ratioOf(12.5f))
    @Composable fun input(hint: String, modifier: Modifier, radius: Dp, size: Float) {
        val pal = LocalPalette.current
        Box(modifier.cssTapScroll("in-$hint", touch, rememberTap { m.notYet("入力") }).semantics { contentDescription = "入力欄 $hint" }.cssBox(radius, if (pal.light) ink(.05f) else white(.08f), pal.line).padding(horizontal = (if (radius > 20.dp) 14.dp else 10.dp) + hair), Alignment.CenterStart) { CssText(hint, size, Color(0xFF757575), cut = true) }
    }
    @Composable fun small(text: String, f: () -> Unit) {
        val pal = LocalPalette.current
        Box(Modifier.height(32.dp).cssTapScroll("btn-$text", touch, rememberTap(f)).semantics { contentDescription = text }.cssBox(99.dp, pal.glass, pal.line, white(.10f)).padding(horizontal = 12.dp + hair), Alignment.Center) { CssText(text, 12.5f, pal.text) }
    }
}

private val EQ = listOf("フラット" to listOf(0f, 0f, 0f, 0f, 0f), "低音ブースト" to listOf(6f, 4f, 1f, -1f, -2f), "ボーカル" to listOf(-2f, 1f, 4f, 3f, 1f), "高音ブースト" to listOf(-2f, -1f, 1f, 4f, 6f))
private val VIZ = listOf(Triple("subtle", "控えめ", floatArrayOf(.85f, 25f, 1.05f, .85f)), Triple("standard", "標準", floatArrayOf(1.15f, 65f, 1.15f, 1f)), Triple("intense", "激しい", floatArrayOf(2.2f, 92f, 1.05f, 1.35f)))
private fun pct(v: Float) = "${(v * 100).roundToInt()}%"
private fun plain(v: Float) = if (v == v.roundToInt().toFloat()) "${v.roundToInt()}" else "$v"

/** The parts of the settings, each with what is in it. */
private val PARTS = listOf("YouTube Music ログイン" to "ライブラリ、高評価、おすすめ", "再生" to "続けて再生、曲のつなぎ、速度、通知", "音質・イコライザー" to "コーデック、音量、イコライザー", "見た目" to "テーマ、色、ぼかし、起動画面", "再生画面・歌詞" to "歌詞の大きさ、時計、表記", "ビジュアライザー" to "形、色、動き",
    "電池・通信量" to "軽量モード、画面の書き換え、通信の節約", "オフライン保存・キャッシュ" to "保存した曲、使っている容量", "履歴・プライバシー" to "再生と検索の記録", "外部連携（オプトイン）" to "SponsorBlock、Last.fm", "スマホとPC" to "PC版をスマホで操作", "このアプリについて" to "バージョン、更新、ライセンス")
val SETTING_GROUPS = PARTS.map { it.first }

@Composable
fun SettingsPage(m: PlayerModel, list: LazyListState, open: SnapshotStateList<Int>, touch: Touch, bottom: Dp, onLicenses: () -> Unit, onColor: (String) -> Unit) {
    val pal = LocalPalette.current; val select = remember { SelectState() }; val ui = remember(m, touch) { SettingsUi(m, touch, select, onColor) }
    LaunchedEffect(list.isScrollInProgress) { if (list.isScrollInProgress) select.id = "" }
    Box(Modifier.fillMaxSize()) {
        LazyColumn(Modifier.fillMaxSize().clipToBounds(), list, PaddingValues(12.dp, 0.dp, 16.dp, 84.dp), flingBehavior = rememberGlide(), overscrollEffect = null) {
            SETTING_GROUPS.forEachIndexed { i, title -> item(title) {
                val on = i in open
                val edge = hair; val gap = with(LocalDensity.current) { (((i + 1) * 93.52f).dp.toPx().roundToInt() - (i * 93.52f).dp.toPx().roundToInt() - 48.dp.roundToPx() - 2 * (14.dp + edge).roundToPx()).toDp() }
                Rows(Modifier.padding(bottom = gap).fillMaxWidth().cssBox(14.dp, if (pal.light) white(.62f) else white(.04f), if (pal.light) ink(.08f) else white(.07f), white(.10f)).padding(14.dp + hair)) {
                    Row(Modifier.fillMaxWidth().cssTapScroll("group-$i", touch, rememberTap { if (on) open.remove(i) else open.add(i) }).semantics { contentDescription = title }.height(48.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
                        Column(Modifier.weight(1f).padding(end = 12.dp)) { CssText(title, 16f, pal.text, weight = 700, spacing = .04f); CssText(PARTS[i].second, 12f, pal.sub, Modifier.padding(top = 3.dp)) }
                        Chevron(on, 10.dp)
                    }
                    if (on) { Spacer(Modifier.tall(8f).height(8.dp)); Group(ui, i, onLicenses) }
                }
            } }
        }
        SelectMenu(select, touch, m.accent, bottom)
    }
}

@Composable
private fun Chevron(open: Boolean, size: Dp) {
    val pal = LocalPalette.current; val turn by animateFloatAsState(if (open) 45f else -45f, tween(180, easing = EaseCss), label = "chevron")
    Spacer(Modifier.size(size).graphicsLayer { rotationZ = turn }.drawBehind { val w = 2.dp.toPx(); drawRect(pal.sub, Offset(this.size.width - w, 0f), Size(w, this.size.height)); drawRect(pal.sub, Offset(0f, this.size.height - w), Size(this.size.width - w, w)) })
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Group(ui: SettingsUi, i: Int, onLicenses: () -> Unit) = with(ui) { when (i) {
    0 -> {
        val a = m.account; val sub = LocalPalette.current.sub
        if (a == null || a.signedIn != true && a.note.isEmpty()) row("ログイン状態", 18.75f) { CssText(if (a != null && a.signedIn == null) "確認中..." else "未ログイン", 12.5f, sub, lineHeight = 1.5f) }
        else Column(Modifier.fillMaxWidth().padding(vertical = 8.dp)) {
            label("ログイン状態", Modifier.padding(bottom = 8.dp))
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                CssText(a.note.ifEmpty { "ログイン済み" + (if (a.name.isEmpty()) "" else " (${a.name})") }, 12.5f, sub, Modifier.weight(1f), lineHeight = 1.5f, maxLines = 4)
                if (a.signedIn == true) small("ログアウト") { a.logout(m.onLogout) }
            }
        }
        if (a?.signedIn != true) chips("YouTube Musicのライブラリや高評価を使えます", 34f) { chip("ログイン", true) { if (a == null) m.notYet("YouTube Music ログイン") else m.onLogin() } }
        var more by remember { mutableStateOf(false) }
        Row(Modifier.tall(44f).fillMaxWidth().height(44.dp).cssTapScroll("login-more", touch, rememberTap { more = !more }).semantics { contentDescription = "詳しい情報" }, Arrangement.SpaceBetween, Alignment.CenterVertically) { label("詳しい情報"); Chevron(more, 8.dp) }
        if (more) {
            val d = a?.parts
            if (d == null) row("Cookie 診断 (値は非表示)", 18.75f) { CssText("Cookie なし", 12.5f, sub, lineHeight = 1.5f) }
            else Column(Modifier.fillMaxWidth().padding(vertical = 8.dp), Arrangement.spacedBy(6.dp)) {
                fun names(k: String) = d.optJSONArray(k).let { l -> List(l?.length() ?: 0) { l!!.getString(it) } }
                label("Cookie 診断 (値は非表示)", Modifier.padding(bottom = 2.dp))
                CssText("合計: ${d.optInt("totalYoutubeCookies")} 件 (HttpOnly: ${d.optInt("httpOnlyCount")} 件)", 12.5f, sub, lineHeight = 1.5f)
                CssText("検出キー: ${names("presentKeys").joinToString("  ").ifEmpty { "なし" }}", 12.5f, sub, lineHeight = 1.5f, maxLines = 8)
                if (names("missingKeys").isNotEmpty()) CssText("不足キー: ${names("missingKeys").joinToString(", ")}", 12.5f, sub, lineHeight = 1.5f, maxLines = 8)
            }
            var pasted by remember { mutableStateOf("") }
            chips("Cookie ヘッダー貼付（手動）") {
                if (a == null) input("SAPISID=...; __Secure-1PSID=...", Modifier.size(200.dp, 30.dp), 99.dp, 12.5f) else Field(pasted, { pasted = it }, "SAPISID=...; __Secure-1PSID=...", m.accent, Modifier.size(200.dp, 30.dp), round = true, font = 12.5f)
                chip("適用", false) { if (a == null) m.notYet("YouTube Music ログイン") else if (pasted.isNotBlank()) { a.login(pasted.trim()); pasted = "" } }
            }
            chips("アプリ内のログイン画面") { chip("ログイン画面を開く", false) { if (a == null) m.notYet("YouTube Music ログイン") else m.onLogin() }; chip("Cookie を同期", false) { if (a == null) m.notYet("YouTube Music ログイン") else if (!m.syncLogin()) m.showToast(ToastInfo("同期できませんでした", "先にログイン画面でログインしてください", null, false)) } }
        }
    }
    1 -> {
        head("続きと速さ")
        toggle("キューの最後で似た曲を続けて再生", "autoContinue", idle = m.account == null)
        toggle("前回の再生状況を復元", "resumePlayback")
        chips("再生速度（既定）", 30f) { for (v in floatArrayOf(.5f, .75f, 1f, 1.25f, 1.5f, 2f)) chip("${plain(v)}x", m.speed == v) { m.chooseSpeed(v) } }
        head("流さない曲")
        pick("AI生成の曲", "aiSongs", listOf("pass" to "自動では流さない", "hide" to "隠す", "play" to "何もしない"))
        note(when (s.text("aiSongs")) { "hide" -> "ラジオや続きの曲から外し、ホームと検索の一覧にも出しません。"; "play" -> "AI生成の曲も、ほかの曲と同じように流れます。"; else -> "ラジオと、キューの最後に続く曲から外します。自分で選んだ曲はそのまま流れます。" }, 2)
        val out = s.list<String>("passedArtists")
        Column(Modifier.fillMaxWidth().padding(vertical = 8.dp)) {
            label("流さないアーティスト", Modifier.padding(bottom = 8.dp))
            if (out.isEmpty()) CssText("曲の「…」メニューから選べます", 12.5f, LocalPalette.current.sub, Modifier.graphicsLayer { alpha = .8f })
            else FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) { for (a in out) small("${if (a.length > 18) a.take(17) + "…" else a}　×") { m.pass.artist(a) } }
        }
        val back = s.list<String>("keptSongs")
        if (back.isNotEmpty()) Row(Modifier.fillMaxWidth().padding(vertical = 8.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) { label("キューに戻した${back.size}曲は、いつも流します", Modifier.weight(1f)); small("取り消す") { s.put("keptSongs" to emptyList<String>()) } }
        head("曲のつなぎ")
        slider("クロスフェード", "crossfadeSec", 0f, 12f, 1f) { if (it > 0) "${plain(it)}秒" else "オフ" }
        slider("フェードイン", "fadeInSec", 0f, 3f, .5f) { "${plain(it)}秒" }
        toggle("無音をスキップ", "skipSilence")
        head("通知")
        toggle("曲切り替え通知", "toastEnabled"); toggle("次の曲を通知", "notifyNextUp")
    }
    2 -> {
        head("音質と音量")
        select("優先コーデック", "preferredCodec", listOf("auto" to "自動（Opus 優先・AAC フォールバック）", "opus" to "Opus 優先", "aac" to "AAC 優先"))
        toggle("音量を均一化（ラウドネス正規化）", "loudnessNormalize")
        toggle("リミッター", "limiter")
        head("イコライザー")
        toggle("イコライザー", "eqEnabled")
        val gains = s.list<Float>("eqGains")
        chips("プリセット", 2 * chipHeight + 8) { for ((l, g) in EQ) chip(l, false) { s.put("eqGains" to g, "eqEnabled" to true) } }
        listOf("60 Hz", "230 Hz", "910 Hz", "3.4 kHz", "10 kHz").forEachIndexed { n, l -> slider(l, "", -12f, 12f, 1f, value = gains[n], put = { v -> s.put("eqGains" to gains.mapIndexed { k, g -> if (k == n) v else g }) }) { "${plain(it)} dB" } }
        slider("プリエンプ", "preampDb", -12f, 12f, 1f) { "${plain(it)} dB" }
    }
    3 -> {
        head("色")
        pick("テーマ", "theme", listOf("dark" to "ダーク", "light" to "ライト", "system" to "自動（OS連動）"))
        chips("アクセントカラー（手動）", 34f) { ColorBox("accent-color", "アクセントカラー", s.text("accentColor").ifEmpty { "#a78bfa" }, touch) { color("accentColor") }; chip("自動に戻す", false) { s.put("accentColor" to "") } }
        head("ぼかしと動き")
        slider("ぼかしの強さ", "blurStrength", 0f, 200f, 10f) { if (it == 0f) "なし" else "${plain(it)}%" }
        slider("ぼかしの不透明度", "blurOpacity", 0f, 100f, 10f) { if (it == 0f) "透明" else "${plain(it)}%" }
        toggle("視差を減らす", "reduceMotion")
        head("起動")
        pick("起動時の画面", "startView", listOf("home" to "ホーム", "player" to "プレイヤー"))
        toggle("スプラッシュアニメーションを表示", "showSplash")
    }
    4 -> {
        head("歌詞")
        slider("歌詞のフォントサイズ", "lyricsFontSize", 12f, 22f, 1f) { "${plain(it)}px" }
        toggle("歌詞を自動で追従スクロール", "lyricsAutoScroll")
        head("再生画面")
        toggle("時計表示（拡大プレイヤー）", "showAmbientClock")
        toggle("「Unofficial client」表記", "showUnofficialNote")
    }
    5 -> {
        toggle("ビジュアライザー", "visualizer")
        chips("プリセット") { for ((k, l, p) in VIZ) chip(l, s.text("vizPreset") == k) { s.put("vizPreset" to k, "vizSensitivity" to p[0], "vizResponse" to p[1], "vizContrast" to p[2], "vizCeiling" to p[3]) } }
        chips("カラー", 34f) {
            for ((k, l) in listOf("accent" to "アクセント", "gaming" to "ゲーミング", "custom" to "カスタム")) chip(l, s.text("vizColorMode") == k) { s.put("vizColorMode" to k) }
            ColorBox("viz-color", "ビジュアライザーの色", s.text("vizCustomColor"), touch) { color("vizCustomColor") }
        }
        pick("表示方式", "vizStyle", listOf("bars" to "バー", "wave" to "波"))
        slider("描画回数", "vizFps", 10f, 30f, 5f) { "${plain(it)}fps" }
        @Composable fun own(l: String, k: String, a: Float, b: Float, st: Float, f: (Float) -> String = ::pct) = slider(l, k, a, b, st, put = { s.put(k to it, "vizPreset" to "custom") }, fmt = f)
        own("強さ", "vizIntensity", .2f, 1.4f, .05f); own("感度", "vizSensitivity", .5f, 2.5f, .05f); own("応答スピード", "vizResponse", 0f, 100f, 1f) { "${plain(it)}%" }
        own("コントラスト", "vizContrast", .8f, 1.8f, .05f); own("上限", "vizCeiling", .5f, 3f, .05f); own("バーの高さ", "vizBarHeight", .1f, .45f, .01f); own("バーの太さ", "vizBarWidth", .3f, 1f, .02f)
        own("バンド数", "vizBarCount", 8f, 32f, 1f) { "${plain(it)}本" }
    }
    6 -> {
        toggle("軽量モード（省電力向け）", "lowPowerMode"); note("ぼかし効果・背景演出・ビジュアライザーをオフにして描画負荷やバッテリー消費を抑えます。", 2)
        toggle("高リフレッシュレート", "highRefreshRate"); note("画面の書き換えを端末の最大回数にするよう求めます。電池の減りは早くなります。", 2)
        toggle("モバイル通信時は音質を下げる", "mobileDataSaver", idle = m.account == null); note("モバイル通信のあいだに読み込む曲を約60kbpsにして、通信量をおよそ半分に抑えます。保存済みの曲はそのままの音質で再生します。", 3)
    }
    7 -> {
        if (m.saves != null) head("オフライン保存")
        m.saves?.let { SavedRows(m, it, { t, h, c -> row(t, h, c) }, { t, k -> toggle(t, k) }) { t, f -> small(t, f) } }
        head("音声キャッシュ")
        var cleared by remember { mutableStateOf(0) }
        row("キャッシュ使用量", lineOf(16f)) { val (used, songs) = remember(cleared) { m.kept() }; CssText("${(used / 1048576.0).roundToInt()} MB / ${s.text("audioCacheMaxMb")} MB（$songs 曲）", 16f, LocalPalette.current.text) }
        select("キャッシュ上限", "audioCacheMaxMb", listOf("64", "128", "256", "512", "1024", "2048", "4096").map { it to if (it.length < 4) "$it MB" else "${it.toInt() / 1024} GB" })
        row("音声キャッシュ", 32f) { small("キャッシュをクリア") { if (m.account == null) m.notYet("音声キャッシュ") else { m.dropKept(); cleared++; m.showToast(ToastInfo("音声キャッシュを削除しました", "", null, false)) } } }
    }
    8 -> {
        toggle("再生をYouTube Music履歴に記録", "recordYtmHistory", idle = m.account == null)
        toggle("検索履歴を保存", "recordSearchHistory")
        toggle("検索候補に最近再生した曲を表示", "showRecentPlays")
    }
    9 -> {
        CssText("各機能を有効にした場合のみ外部サーバーと通信します（初期値はすべてオフ）。", 16f, LocalPalette.current.text, Modifier.tall(24 + 2 * lineOf(16f)).fillMaxWidth().padding(top = 8.dp, bottom = 16.dp), maxLines = 4, lineHeight = ratioOf(16f))
        toggle("SponsorBlock（非音楽・スポンサー区間を自動スキップ）", "sponsorBlock", idle = m.account == null)
        chips("スキップ対象カテゴリ", 2 * chipHeight, 0.dp) {
            val on = s.list<String>("sponsorBlockCategories")
            for ((k, l) in listOf("music_offtopic" to "非音楽パート", "sponsor" to "スポンサー", "intro" to "イントロ", "outro" to "アウトロ", "selfpromo" to "自己宣伝", "interaction" to "登録依頼")) chip(l, k in on) { s.put("sponsorBlockCategories" to if (k in on) on - k else on + k); if (m.account == null) m.notYet("SponsorBlock") }
        }
        toggle("Last.fm Scrobbler（再生履歴をLast.fmへ送信）", "lastfmEnabled", idle = m.account == null)
        val a = m.account; val fm = a?.lastfm
        if (a != null) LaunchedEffect(a) { a.lastfm() }
        var key by remember(fm == null) { mutableStateOf(fm?.optString("key").orEmpty()) }; var secret by remember(fm == null) { mutableStateOf(fm?.optString("secret").orEmpty()) }
        fun keep() { if (fm != null && (key.trim() != fm.optString("key") || secret.trim() != fm.optString("secret"))) a.lastfm("keys", "key" to key, "secret" to secret) }
        for ((n, l) in listOf("Last.fm API Key", "Last.fm Shared Secret").withIndex()) row(l, 34f) {
            val hint = l.removePrefix(if (n == 1) "Last.fm " else ""); val box = Modifier.fillMaxWidth().height(34.dp)
            if (a == null) input(hint, box, 10.dp, 13f)
            else Field(if (n == 0) key else secret, { if (n == 0) key = it else secret = it }, hint, m.accent, box.onFocusChanged { if (!it.isFocused) keep() }, font = 13f, hidden = n == 1) { keep() }
        }
        val on = fm?.optBoolean("connected") == true; val asked = fm?.optBoolean("pendingAuth") == true; val name = fm?.let { if (it.isNull("username")) "" else it.optString("username") }.orEmpty()
        val said = when { a?.lastfmNote?.isNotEmpty() == true -> a.lastfmNote; on -> if (name.isEmpty()) "接続済み" else "接続済み: $name"; asked -> "ブラウザで承認後「認証を完了」を押してください"; else -> "未接続" }
        if (said.length > 6) row("Last.fm アカウント連携", 2 * lineOf(12.5f)) { CssText(said, 12.5f, LocalPalette.current.sub, maxLines = 2, lineHeight = ratioOf(12.5f)) }
        chips(if (said.length > 6) "操作" else "Last.fm アカウント連携") {
            if (said.length <= 6) label(said, Modifier.width(66.dp))
            if (on) chip("切断", false) { a!!.lastfm("disconnect") }
            else {
                chip("認証を開始", false) { if (a == null) m.notYet("Last.fm アカウント連携") else { keep(); a.lastfm("start") { m.onOpen(it.optString("url")) } } }
                if (asked) chip("認証を完了", true) { a!!.lastfm("complete") }
            }
        }
    }
    10 -> ComputerRows(m, { t, h, c -> row(t, h, c) }, { t, n -> note(t, n) }) { t, f -> small(t, f) }
    else -> {
        row("現在のバージョン", lineOf(12.5f, "v")) { label("v${BuildConfig.VERSION_NAME}") }
        val u = m.updates; val r = u?.newer
        toggle("更新を自動確認", "autoCheckUpdates", idle = u == null); toggle("アップデート通知", "updateNotify", idle = u == null)
        toggle("自動で更新", "autoUpdate", idle = u == null)
        note(if (Build.VERSION.SDK_INT >= 31) "Wi-Fiの時に裏でダウンロードし、スマホを使っていない間に入れます。再生中は入れません。" else "Wi-Fiの時に裏でダウンロードします。入れる時は確認が出ます。", 2)
        val said = when (u?.state) { null, Updates.State.Unknown -> "未確認"; Updates.State.Checking -> "確認中..."; Updates.State.None -> "最新です"
            Updates.State.Found -> "v${u.release!!.version} に更新できます（${megas(u.release!!.size)}）"; Updates.State.Fetching -> "v${u.release!!.version} をダウンロード中 ${pct(u.progress)}"; Updates.State.Ready -> "v${u.release!!.version} に更新できます（ダウンロード済み）"
            Updates.State.Installing -> "v${u.release!!.version} に更新しています。終わるとアプリが閉じます。"; Updates.State.Failed -> "エラー: ${u.error}" }
        if (said.length > 6) row("アップデート確認", 2 * lineOf(12.5f)) { CssText(said, 12.5f, LocalPalette.current.sub, maxLines = 2, lineHeight = ratioOf(12.5f)) }
        chips(if (said.length > 6) "操作" else "アップデート確認") {
            if (said.length <= 6) label(said, Modifier.width(66.dp))
            if (r != null && u.state in setOf(Updates.State.Found, Updates.State.Ready, Updates.State.Failed)) chip("更新", true) { u.update() }
            chip("今すぐ確認", false) { if (u == null) m.notYet("アップデート確認") else u.check(true) }
            if (r != null) chip("変更点を見る", false) { m.onOpen(r.page) } else if (u?.state == Updates.State.Failed) chip("GitHub Releases を開く", false) { m.onOpen(Release.LATEST) }
        }
        note("YouTube Musicの非公式クライアントです。GoogleおよびYouTubeとは関係ありません。アプリ（APK）はGPL-3.0、AYULARが書いたソースコードはMITライセンスで公開しています。", 4)
        chips("ソースコードとライセンス") { chip("GitHubを開く", false) { m.onOpen("https://github.com/AYULAR/Lunar-Light-Music-Android") }; chip("ライセンスを表示", false, onLicenses) }
    }
} }
