package com.ayular.lunar_light_music

import android.content.Context
import android.graphics.ImageDecoder
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.asAndroidPath
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.json.JSONObject
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.roundToInt
import kotlin.math.sin

class Ranked(val title: String, val sub: String, val plays: Int, val sec: Int, val track: Track?, val art: Picture?, val id: String)
class Stats(val sec: Int, val plays: Int, val songs: Int, val artists: Int, val streak: Int, val peak: Int, val hours: List<Int>, val days: List<Int>, val topSongs: List<Ranked>, val topArtists: List<Ranked>)

fun listened(sec: Int): String { val min = sec / 60; return if (sec < 60) "${sec}秒" else if (min < 60) "${min}分" else if (min % 60 > 0) "${min / 60}時間 ${min % 60}分" else "${min / 60}時間" }

/** Made-up numbers, more of them the longer the time. Resetting empties them until the app starts again. */
open class StatsBook(private val context: Context, private val m: PlayerModel) {
    var range by mutableStateOf("30d")
    /** How often it was emptied. */
    var cleared by mutableIntStateOf(0)
    open suspend fun clear() {}
    open suspend fun read(range: String): Stats? {
        if (cleared > 0) return null
        val o = JSONObject(context.assets.open("demo/stats.json").bufferedReader().use { it.readText() }); val k = when (range) { "7d" -> .27; "365d" -> 5.4; "all" -> 7.9; else -> 1.0 }
        fun JSONObject.many(n: String) = (getInt(n) * k).roundToInt()
        fun ints(n: String) = o.getJSONArray(n).let { a -> List(a.length()) { (a.getInt(it) * k).roundToInt() } }
        fun <T> all(n: String, f: (JSONObject) -> T) = o.getJSONArray(n).let { a -> List(a.length()) { f(a.getJSONObject(it)) } }
        return Stats(o.many("totalSec"), o.many("totalPlays"), o.getInt("uniqueTracks"), o.getInt("uniqueArtists"), o.getInt("streakDays"), o.getInt("peakHour"), ints("hourly"), ints("weekdays"),
            all("topTracks") { s -> val t = m.tracks.firstOrNull { it.id == "demo-" + s.getString("song") }; Ranked(t?.title.orEmpty(), t?.artist.orEmpty(), s.many("plays"), s.many("sec"), t, t?.art, t?.id.orEmpty()) },
            all("topArtists") { a -> val art = a.getString("art"); Ranked(a.getString("name"), "${a.getInt("trackCount")}曲 · ${listened(a.many("sec"))}", a.many("plays"), 0, null, if (art.isEmpty()) null else ({ ImageDecoder.createSource(context.assets, "demo/$art.jpg") }), "demo-$art") })
    }
}

/** What was really listened to, kept on this phone. */
class HeardBook(context: Context, m: PlayerModel, private val account: Account) : StatsBook(context, m) {
    override suspend fun clear() { account.clearStats() }
    override suspend fun read(range: String): Stats? {
        val o = account.stats(range); if (o.getInt("totalPlays") == 0) return null
        fun ints(n: String) = o.getJSONArray(n).let { a -> List(a.length()) { a.getInt(it) } }
        fun <T> all(n: String, f: (JSONObject) -> T) = o.getJSONArray(n).let { a -> List(a.length()) { f(a.getJSONObject(it)) } }
        fun JSONObject.str(k: String) = if (isNull(k)) "" else optString(k)
        return Stats(o.getInt("totalSec"), o.getInt("totalPlays"), o.getInt("uniqueTracks"), o.getInt("uniqueArtists"), o.getInt("streakDays"), o.optInt("peakHour", 0), ints("hourly"), ints("weekdays"),
            all("topTracks") { s -> val t = trackOf(s.put("artistName", s.str("artist"))); Ranked(t.title, t.artist, s.getInt("plays"), s.getInt("sec"), t, Pictures.of(s.str("thumbnail")), t.id) },
            all("topArtists") { a -> Ranked(a.str("name"), "${a.getInt("trackCount")}曲 · ${listened(a.getInt("sec"))}", a.getInt("plays"), 0, null, Pictures.of(a.str("thumbnail")), "artist-" + a.str("name")) })
    }
}

/** A CSS gradient between two see-through colours: mixed with their alpha, unlike Android's. */
private fun cssStops(a: Color, b: Color): List<Color> = List(9) { i -> val t = i / 8f; val al = a.alpha + (b.alpha - a.alpha) * t
    fun c(x: Float, y: Float) = if (al <= 0) 0f else ((x * a.alpha * (1 - t) + y * b.alpha * t) / al).coerceIn(0f, 1f)
    Color(c(a.red, b.red), c(a.green, b.green), c(a.blue, b.blue), al) }

@Composable
private fun Modifier.card(): Modifier {
    val pal = LocalPalette.current; val low = LocalLook.current.low
    val colors = remember(pal, low) { if (pal.light && !low) cssStops(white(.82f), rgba(242, 239, 252, .86f)) else if (low) cssStops(white(.06f), rgba(18, 16, 28, .86f)) else cssStops(white(.09f), rgba(18, 16, 28, .78f)) }
    return drawWithCache {
        val a = 155 * PI / 180; val dx = sin(a).toFloat(); val dy = -cos(a).toFloat(); val l = (abs(size.width * dx) + abs(size.height * dy)) / 2; val c = Offset(size.width / 2, size.height / 2)
        val b = Brush.linearGradient(colors, c - Offset(dx * l, dy * l), c + Offset(dx * l, dy * l)); val r = CornerRadius(20.dp.toPx())
        onDrawBehind { drawRoundRect(b, cornerRadius = r) }
    }.cssBox(20.dp, Color.Transparent, pal.line, if (pal.light) white(.9f) else white(.12f), listOf(if (pal.light) Shadow(4.dp, 12.dp, rgba(20, 14, 40, .06f)) else Shadow(6.dp, 18.dp, Color.Black.copy(alpha = .24f))))
}

@Composable
fun StatsPage(m: PlayerModel, book: StatsBook, list: LazyListState, touch: Touch, onArtist: (String) -> Unit, onReset: () -> Unit) {
    val pal = LocalPalette.current; val accent = m.accent; var got by remember { mutableStateOf<Pair<Stats?, Boolean>>(null to false) }; val s = got.first
    LaunchedEffect(book.range, book.cleared) { got = try { book.read(book.range) to true } catch (_: java.io.IOException) { null to true } }
    LazyColumn(Modifier.fillMaxSize().clipToBounds(), list, PaddingValues(12.dp, 0.dp, 16.dp, 113.6.dp), flingBehavior = rememberGlide(), overscrollEffect = null) {
        item("ranges") { Row(Modifier.padding(bottom = 16.dp).height((15.53f + lineOf(12.5f)).dp), Arrangement.spacedBy(8.dp)) {
            for ((k, l) in listOf("7d" to "今週", "30d" to "今月", "365d" to "今年", "all" to "全期間")) Chip(l, book.range == k, accent, touch, scrolls = true) { book.range = k }
        } }
        if (!got.second) return@LazyColumn
        if (s == null) item("empty") { Column(Modifier.padding(bottom = 16.dp).fillMaxWidth().card().padding(horizontal = 24.dp + hair, vertical = 36.dp + hair), horizontalAlignment = Alignment.CenterHorizontally) {
            CssText("まだリスニングデータがありません", 16f, pal.text, weight = 600)
            CssText("10秒以上再生した曲はこの端末内だけに自動記録され、外部には送信されません。", 13f, pal.sub, Modifier.padding(top = 6.dp), maxLines = 4, align = TextAlign.Center, lineHeight = ratioOf(13f))
        } } else {
            item("kpi") { Column(Modifier.padding(bottom = 16.dp).fillMaxWidth(), Arrangement.spacedBy(8.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { Kpi("合計再生時間", listened(s.sec), "ピーク時間帯 ${s.peak}時台"); Kpi("再生回数", "${s.plays} 回", "${s.songs} 曲を再生") }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { Kpi("聴いたアーティスト", "${s.artists} 組", s.topArtists.firstOrNull()?.let { "1位: ${it.title}" } ?: "集計中"); Kpi("連続再生日数", "${s.streak} 日", if (s.streak > 1) "毎日リスニング継続中" else "今日からスタート") }
            } }
            item("hours") { Chart("時間帯リズム", "よく聴く時間: ${s.peak}時台", s.hours, List(24) { if (it % 6 == 0 || it == 23) "$it" else "" }, s.peak, 4.dp, 14.dp, accent, 14.dp) }
            item("days") {
                val names = listOf("月", "火", "水", "木", "金", "土", "日"); val v = List(7) { s.days[(it + 1) % 7] }; val top = v.indices.maxBy { v[it] }
                Chart("曜日バランス", "よく聴く曜日: ${names[top]}曜日", v, names, top, 10.dp, 24.dp, accent, 16.dp)
            }
            item("songs") { Ranks("よく聴いた曲 TOP 10", "クリックで再生", s.topSongs, false, accent, touch, 14.dp) { r -> r.track?.let(m::play) } }
            item("artists") { Ranks("よく聴いたアーティスト TOP 8", "クリックで検索", s.topArtists, true, accent, touch, 16.dp) { onArtist(it.title) } }
        }
        item("reset") { Box(Modifier.padding(top = 20.dp).fillMaxWidth(), Alignment.Center) {
            Box(Modifier.height(32.dp).graphicsLayer { alpha = if (s == null) .42f else 1f }.then(if (s != null) Modifier.cssTapScroll("stats-reset", touch, rememberTap(onReset)) else Modifier).semantics { contentDescription = "統計をリセット" }
                .cssBox(99.dp, rgba(255, 84, 84, .06f), rgba(248, 113, 113, .28f), if (pal.light) Color.Transparent else white(.10f)).padding(horizontal = 12.dp + hair), Alignment.Center) { CssText("統計をリセット", 12.5f, rgba(248, 113, 113, .88f)) }
        } }
    }
}

@Composable
private fun RowScope.Kpi(label: String, value: String, sub: String) {
    val pal = LocalPalette.current
    Column(Modifier.weight(1f).height((45.53f + 2 * lineOf(12f) + lineOf(22f)).dp).card().padding(horizontal = 18.dp + hair, vertical = 16.dp + hair)) {
        CssText(label, 12f, pal.sub); CssText(value, 22f, pal.text, Modifier.padding(top = 6.dp), weight = 700, spacing = -.01f); CssText(sub, 12f, pal.sub, Modifier.padding(top = 6.dp))
    }
}

@Composable
private fun Chart(title: String, meta: String, values: List<Int>, ticks: List<String>, peak: Int, gap: Dp, widest: Dp, accent: Color, after: Dp) {
    val pal = LocalPalette.current
    Column(Modifier.padding(bottom = after).fillMaxWidth().height((177.52f + lineOf(16f)).dp).card().padding(horizontal = 18.dp + hair, vertical = 16.dp + hair)) {
        Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween, Alignment.CenterVertically) { SectionTitle(title, accent); CssText(meta, 12f, pal.sub, Modifier.padding(bottom = 9.dp)) }
        Spacer(Modifier.height(3.dp))
        BoxWithConstraints(Modifier.fillMaxWidth().height(132.dp)) {
            val n = values.size; val col = (maxWidth - gap * (n - 1)) / n
            Spacer(Modifier.fillMaxWidth().height(112.dp).drawWithCache {
                val top = max(1, values.max()); val w = minOf(col, widest).toPx(); val step = (col + gap).toPx(); val big = CornerRadius(6.dp.toPx()); val small = CornerRadius(3.dp.toPx())
                class Bar(val path: Path, val brush: Brush)
                val none = 2.dp.toPx()
                val bars = values.mapIndexed { i, v -> val x = i * step + (col.toPx() - w) / 2
                    if (v <= 0) null else { val h = max(6, (v * 100f / top).roundToInt()) / 100f * size.height
                        Bar(Path().apply { addRoundRect(RoundRect(Rect(x, size.height - h, x + w, size.height), big, big, small, small)) }, Brush.verticalGradient(if (i == peak) listOf(accent, accent.copy(alpha = .65f)) else listOf(accent.copy(alpha = .92f), accent.copy(alpha = .42f)), size.height - h, size.height)) } }
                val glow = shadowPaint(12.dp.toPx(), accent.copy(alpha = .38f))
                onDrawBehind { bars.forEachIndexed { i, b ->
                    if (b == null) drawRoundRect(pal.line.copy(alpha = pal.line.alpha * .55f), Offset(i * step + (col.toPx() - w) / 2, size.height - none), Size(w, none), CornerRadius(none))
                    else { if (i == peak) drawIntoCanvas { val c = it.nativeCanvas; val p = b.path.asAndroidPath(); c.save(); c.clipOutPath(p); c.drawPath(p, glow); c.restore() }; drawPath(b.path, b.brush) }
                } }
            })
            ticks.forEachIndexed { i, t -> if (t.isNotEmpty()) Box(Modifier.offset((col + gap) * i, 118.dp).size(col, 14.dp).wrapContentWidth(unbounded = true), Alignment.Center) { CssText(t, 10.5f, if (i == peak) pal.text else pal.sub, weight = if (i == peak) 600 else 400) } }
        }
    }
}

@Composable
private fun Ranks(title: String, meta: String, rows: List<Ranked>, round: Boolean, accent: Color, touch: Touch, after: Dp, onTap: (Ranked) -> Unit) {
    val pal = LocalPalette.current
    Rows(Modifier.padding(bottom = after).fillMaxWidth().card().padding(horizontal = 18.dp + hair, vertical = 16.dp + hair)) {
        if (!round) Row(Modifier.tall(12 + lineOf(16f)).fillMaxWidth(), Arrangement.SpaceBetween, Alignment.CenterVertically) { SectionTitle(title, accent, Modifier.padding(bottom = 3.dp)); CssText(meta, 12f, pal.sub, Modifier.padding(bottom = 12.dp)) }
        // Too long for one line: the dash stays with the first words.
        else Row(Modifier.tall(12 + lineOf(16f) + lineOf(16f, "8")).fillMaxWidth().height((12 + lineOf(16f) + lineOf(16f, "8")).dp).padding(bottom = 12.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
            Box(Modifier.width(254.73.dp).fillMaxHeight()) {
                SectionTitle(title.substringBeforeLast(' '), accent); CssText(title.substringAfterLast(' '), 16f, pal.text, Modifier.offset(y = lineOf(16f).dp), weight = 700, spacing = .04f)
            }
            Column(Modifier.width(81.93.dp)) { CssText(meta.dropLast(1), 12f, pal.sub); CssText(meta.takeLast(1), 12f, pal.sub) }
        }
        val most = max(1, rows.maxOfOrNull { it.plays } ?: 1)
        rows.forEachIndexed { i, r ->
            val h = 16 + max(42f, 11 + lineOf(13.5f, r.title) + lineOf(12f, r.sub)); val key = "rank-$round-$i"; val hover = touch.hovered == key; val last = i == rows.lastIndex
            Row(Modifier.tall(if (last) h else h + 6).padding(bottom = if (last) 0.dp else 6.dp).fillMaxWidth().height(h.dp).cssTapScroll(key, touch, rememberTap { onTap(r) }).semantics { contentDescription = "${i + 1}位 ${r.title}" }
                .drawBehind { if (hover) drawRoundRect(if (pal.light) ink(.06f) else white(.08f), cornerRadius = CornerRadius(12.dp.toPx())) }.padding(8.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
                Box(Modifier.width(22.dp), Alignment.Center) { CssText("${i + 1}", 12.5f, if (i < 3) pal.readable(accent) else pal.sub, weight = if (i < 3) 700 else 600) }
                if (r.art != null) Art(r.id, r.art, 42.dp, 42.dp, if (round) 21.dp else 10.dp)
                else Box(Modifier.size(42.dp).cssBox(if (round) 21.dp else 10.dp, if (pal.light) ink(.07f) else white(.08f)), Alignment.Center) { CssText(r.title.take(1), 15f, pal.sub, weight = 600) }
                Column(Modifier.weight(1f)) {
                    CssText(r.title, 13.5f, pal.text, weight = 600); CssText(r.sub, 12f, pal.sub, Modifier.padding(top = 3.dp))
                    Spacer(Modifier.padding(top = 5.dp).fillMaxWidth().height(3.dp).drawBehind { val c = CornerRadius(size.height / 2); drawRoundRect(pal.seekTrack, cornerRadius = c); drawRoundRect(accent.copy(alpha = .78f), size = Size(size.width * max(8, (r.plays * 100f / most).roundToInt()) / 100f, size.height), cornerRadius = c) })
                }
                Column(horizontalAlignment = Alignment.End) { CssText("${r.plays}回", 13f, pal.text, weight = 600); if (r.sec > 0) CssText(listened(r.sec), 11f, pal.sub, Modifier.padding(top = 2.dp)) }
            }
        }
    }
}

@Composable
fun StatsReset(m: PlayerModel, book: StatsBook, behind: GraphicsLayer, touch: Touch, onClose: () -> Unit) {
    val pal = LocalPalette.current; var sure by remember { mutableStateOf(false) }; val scope = m.background
    Window("統計をリセット", behind, touch, onClose) {
        CssText(if (sure) "本当に削除しますか？この操作は取り消せません。" else "端末内に保存されている再生統計をすべて削除しますか？", 12.5f, if (!sure) pal.sub else if (pal.light) Color(0xFFB91C1C) else Color(0xFFFF9A9A), Modifier.padding(vertical = 12.5.dp).defaultMinSize(minHeight = 18.dp))
        Buttons { ModalButton("キャンセル", 0, m.accent, touch, onClose); ModalButton(if (sure) "完全に削除する" else "削除する", 2, m.accent, touch) { if (!sure) sure = true else { onClose(); scope.launch { m.showToast(try { book.clear(); book.cleared++; ToastInfo("再生統計をリセットしました", "新しい再生から再び記録されます", null, false) } catch (e: java.io.IOException) { ToastInfo("リセットできませんでした", e.message.orEmpty(), null, false) }) } } } }
    }
}
