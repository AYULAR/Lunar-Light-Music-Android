package com.ayular.lunar_light_music

import android.content.Intent
import android.provider.MediaStore
import androidx.compose.animation.Crossfade
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

private const val LOST = "PCにつながりません"

/** Above the title, in place of the plain status: where the music plays. A tap lets one choose. */
@Composable
fun PlaceChip(m: PlayerModel, c: Computer, touch: Touch) {
    val pal = LocalPalette.current; val far = m.far; val accent = pal.readable(m.accent); val lost = far != null && c.missing
    val words = when { lost -> LOST; c.moving -> "切り替えています"; far != null -> if (m.playing) "${far.name}で再生中" else "${far.name}で一時停止中"
        m.playing && m.reallyPlaying -> "このスマホで再生中"; else -> m.status }
    val edge by animateColorAsState(if (far != null && !lost) accent.copy(alpha = .45f) else pal.line, tween(300, easing = EaseCss), label = "edge")
    Row(Modifier.cssTap("place", touch, "$words。どこで聴くかを選ぶ", rememberTap { c.choosing = true })
        .cssBox(99.dp, if (pal.light) white(.5f) else white(.06f), edge).padding(horizontal = 13.dp + hair).height(32.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        // Only this line changes when the music moves, softly.
        Crossfade(words, animationSpec = tween(260, easing = EaseCss), label = "place") { w -> Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(if (w.startsWith("この") || far == null) Icons.phone else Icons.pc, 15.dp, if (lost) pal.sub else accent); CssText(w, 11.5f, if (lost) pal.sub else pal.text, spacing = .04f)
        } }
        if (m.playing && !lost) NowBars(true, accent, 0.dp, 12.dp)
    }
}

/** All that lies over the app because of the computer. */
@Composable
fun ComputerScreens(m: PlayerModel, c: Computer, met: Metrics, behind: GraphicsLayer, touch: Touch) {
    if (c.choosing) WhereSheet(m, c, met, behind, touch)
    if (c.step.isNotEmpty()) MeetWindow(m, c, behind, touch)
    val on by animateFloatAsState(if (c.knob && !c.choosing) 1f else 0f, tween(180, easing = EaseCss), label = "knob")
    if (on > 0f) VolumePill(m, c, met, on)
}

/** The computer's volume, for a moment after the phone's keys changed it. */
@Composable
private fun VolumePill(m: PlayerModel, c: Computer, met: Metrics, shown: Float) {
    val pal = LocalPalette.current; val v by animateFloatAsState(c.volume, tween(120, easing = EaseCss), label = "volume"); val accent = m.accent; val bar = pal.readable(accent)
    Box(Modifier.fillMaxSize().padding(top = met.safeTop + 12.dp), Alignment.TopCenter) {
        Row(Modifier.graphicsLayer { alpha = shown; translationY = (shown - 1) * 10 * density }.cssBox(99.dp, if (pal.light) Color.White else Color(0xFF1E1C2E), pal.line, shadows = listOf(Shadow(8.dp, 24.dp, if (pal.light) ink(.18f) else Color.Black.copy(alpha = .45f)))).padding(horizontal = 18.dp).height(44.dp), Arrangement.spacedBy(11.dp), Alignment.CenterVertically) {
            Icon(Icons.pc, 18.dp, pal.readable(accent))
            Spacer(Modifier.size(132.dp, 5.dp).drawBehind {
                val r = CornerRadius(size.height / 2); drawRoundRect(if (pal.light) ink(.12f) else white(.16f), cornerRadius = r); if (v > 0) drawRoundRect(bar, size = Size(size.width * v, size.height), cornerRadius = r)
            })
            CssText("${(c.volume * 100).roundToInt()}", 13f, pal.text, Modifier.width(26.dp), tabular = true)
        }
    }
}

@Composable
private fun WhereSheet(m: PlayerModel, c: Computer, met: Metrics, behind: GraphicsLayer, touch: Touch) {
    val pal = LocalPalette.current; val accent = m.accent; val far = m.far != null; val pc = c.name ?: "PC"
    val p = remember { Animatable(0f) }; val shade = remember { Animatable(0f) }
    // The touch that opened it must not close it again.
    var ready by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { delay(200); ready = true }
    LaunchedEffect(Unit) { launch { shade.animateTo(1f, tween(180, easing = EaseCss)) }; p.animateTo(1f, tween(220, easing = EaseOut)) }
    val dark = if (pal.light) rgba(20, 18, 32, .28f) else Color.Black.copy(alpha = .44f)
    @Composable fun place(key: String, icon: List<IconPart>, name: String, line: String, on: Boolean, able: Boolean, act: () -> Unit) {
        val lit by animateFloatAsState(if (on) 1f else 0f, tween(300, easing = EaseCss), label = "lit"); val col = pal.readable(accent)
        Row(Modifier.fillMaxWidth().height(64.dp).cssTap("place-$key", touch, if (on) "$name、選択中。$line" else "$name。$line", rememberTap { if (able) act() })
            .drawBehind { if (lit > 0) drawRoundRect(accent.copy(alpha = (if (pal.light) .16f else .15f) * lit), cornerRadius = CornerRadius(16.dp.toPx())); if (!on && touch.active == "place-$key" && able) drawRoundRect(if (pal.light) ink(.05f) else white(.07f), cornerRadius = CornerRadius(16.dp.toPx())) }
            .graphicsLayer { alpha = if (able) 1f else .55f }.padding(horizontal = 16.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
            Icon(icon, 23.dp, if (on) col else pal.sub)
            Column(Modifier.weight(1f), Arrangement.spacedBy(3.dp)) { CssText(name, 15f, pal.text, weight = if (on) 700 else 400); if (line.isNotEmpty()) CssText(line, 12f, if (on) col else pal.sub) }
            if (on && m.playing) NowBars(true, col, 0.dp, 16.dp)
        }
    }
    Box(Modifier.fillMaxSize()) {
        Spacer(Modifier.fillMaxSize().graphicsLayer { alpha = shade.value }.drawBehind { drawRect(dark) }.cssTap("where-shade", touch, null, rememberTap { if (ready) c.choosing = false }))
        val shadow = if (pal.light) ink(.22f) else Color.Black.copy(alpha = .6f)
        Column(Modifier.align(Alignment.BottomCenter).padding(start = 8.dp, end = 8.dp, bottom = 8.dp + met.safeBottom).fillMaxWidth()
            .graphicsLayer { translationY = 36 * density * (1 - p.value); alpha = p.value }
            .glass(behind, 12.dp, 24.dp, if (pal.light) Color.White else Color(0xFF1A1929), pal.floating, pal.line, if (pal.light) white(.8f) else white(.10f), listOf(Shadow(24.dp, 60.dp, shadow)), veil = { dark.copy(alpha = dark.alpha * shade.value) })
            .pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume() } }.padding(12.dp + hair)) {
            CssText("どこで聴く？", 17f, pal.text, Modifier.padding(start = 8.dp, top = 8.dp, bottom = 12.dp), weight = 700)
            val state = if (m.playing) "再生中" else "一時停止中"
            place("phone", Icons.phone, "このスマホ", if (c.moving) if (far) "切り替えています" else state else if (!far && m.track != null) state else "", !far, !c.moving) { if (far) c.toPhone() else c.choosing = false }
            Spacer(Modifier.height(4.dp))
            val line = when { c.missing -> LOST; !c.there -> "つないでいます"; c.moving -> if (far) state else "切り替えています"; far -> state; c.song.isNotEmpty() -> (if (c.going) "再生中・" else "") + c.song; else -> "" }
            place("pc", Icons.pc, pc, line, far, !c.moving && (c.there || far)) { if (far) c.choosing = false else c.toComputer() }
            if (c.missing) {
                CssText("PCの電源と、Lunarの設定「スマホとPC」がオンになっているか、確かめてください", 12.5f, pal.sub, Modifier.padding(start = 8.dp, end = 8.dp, top = 12.dp), maxLines = 4, lineHeight = 1.5f)
                Row(Modifier.fillMaxWidth().padding(top = 14.dp, bottom = 4.dp, end = 4.dp), Arrangement.spacedBy(8.dp, Alignment.End)) {
                    ModalButton("もう一度つなぐ", 0, accent, touch) { c.retry() }
                    if (far) ModalButton("このスマホで続きを聴く", 1, accent, touch) { c.stay() }
                }
            } else if (far && c.there) Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 14.dp, bottom = 10.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                CssText("音量", 12.5f, pal.sub); Slider("PCの音量", 0f, 1f, .01f, c.volume, pal.readable(accent), Modifier.weight(1f), slim = true) { c.turn(it) }
                CssText("${(c.volume * 100).roundToInt()}", 12.5f, pal.sub, Modifier.width(24.dp), tabular = true)
            }
        }
    }
}

/** Meeting a computer: once, with the code on its screen. */
@Composable
private fun MeetWindow(m: PlayerModel, c: Computer, behind: GraphicsLayer, touch: Touch) {
    val pal = LocalPalette.current; val accent = m.accent; val app = LocalContext.current.applicationContext
    Window(if (c.step == "done") "つながりました" else "PCとつなぐ", behind, touch, { c.close() }) {
        if (c.step == "done") {
            Column(Modifier.fillMaxWidth().padding(vertical = 14.dp), Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally) {
                Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
                    val grow = remember { Animatable(0f) }; LaunchedEffect(Unit) { grow.animateTo(1f, tween(600, easing = EaseOut)) }; val col = pal.readable(accent)
                    Icon(Icons.phone, 34.dp, col); Spacer(Modifier.size(54.dp, 2.dp).drawBehind { drawRoundRect(col.copy(alpha = .7f), size = Size(size.width * grow.value, size.height), cornerRadius = CornerRadius(size.height / 2)) }); Icon(Icons.pc, 38.dp, col, Modifier.graphicsLayer { alpha = .3f + .7f * grow.value })
                }
                CssText(c.name.orEmpty(), 16f, pal.text, weight = 700)
                CssText("次からは、アプリを開くと自動でつながります。どちらで聴くかは、再生画面の曲名の上で選べます。", 13f, pal.sub, maxLines = 4, lineHeight = 1.6f)
            }
            Buttons { ModalButton("閉じる", 1, accent, touch) { c.close() } }
        } else {
            val busy = c.step == "busy"
            CssText(if (c.linked) "このコードのPCとつなぎますか？ 自分のPCの画面に出ているコードと同じか、確かめてください。" else "PC版の設定「スマホとPC」で「QRコードを表示」を押すと、QRコードと8文字が出ます。QRコードはスマホのカメラで写せます。", 13f, pal.sub, Modifier.padding(bottom = 14.dp), maxLines = 5, lineHeight = 1.6f)
            CssText("PCに出ている8文字", 12.5f, pal.sub, Modifier.padding(bottom = 5.dp))
            Field(c.code.uppercase(), { v -> if (!busy) c.code = v.filter { it.isLetterOrDigit() }.take(8) }, "例: K7MWPR4T", accent, Modifier.fillMaxWidth().height(46.dp), font = 18f, action = ImeAction.Done) { if (c.code.length == 8) c.join() }
            Box(Modifier.padding(top = 10.dp).height(36.dp)) { CssText(if (busy) "PCを探しています" else c.trouble, 12.5f, if (busy) pal.sub else if (pal.light) Color(0xFFB91C1C) else Color(0xFFFF9A9A), maxLines = 2, lineHeight = 1.4f) }
            Buttons {
                if (busy || c.linked) ModalButton("キャンセル", 0, accent, touch) { c.close() }
                else ModalButton("カメラを開く", 0, accent, touch) { runCatching { app.startActivity(Intent(MediaStore.INTENT_ACTION_STILL_IMAGE_CAMERA).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }.onFailure { m.showToast(ToastInfo("カメラを開けませんでした", "8文字の入力でもつながります", null, false)) } }
                if (!busy) ModalButton("つなぐ", 1, accent, touch) { if (c.code.length == 8) c.join() }
            }
        }
    }
}

/** The part of the settings. */
@Composable
fun ComputerRows(m: PlayerModel, row: @Composable (String, Float, @Composable () -> Unit) -> Unit, note: @Composable (String, Int) -> Unit, small: @Composable (String, () -> Unit) -> Unit) {
    val c = m.computer; val name = c?.name; val sub = LocalPalette.current.sub
    if (name == null) {
        row("PC版の再生を、このスマホで操作できます", 32f) { small("PCとつなぐ") { if (c == null) m.notYet("PCとつなぐ") else c.meet() } }
        note("やり取りするのは操作、曲名、再生位置だけです。つなぐのは、このアプリを開いている間だけです。", 2)
    } else {
        row("つないだPC", 18.75f) { CssText("$name（${if (c.there) "接続中" else if (c.missing) "つながっていません" else "つないでいます"}）", 12.5f, sub, lineHeight = 1.5f, maxLines = 2) }
        row("接続", 32f) { Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { small("登録を解除") { c.forget() }; small("別のPCとつなぐ") { c.meet() } } }
    }
}
