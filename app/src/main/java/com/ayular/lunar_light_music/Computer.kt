package com.ayular.lunar_light_music

import android.net.Uri
import android.os.SystemClock
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException
import kotlin.math.roundToInt

/**
 * The computer this phone has met. While the app is open the two are connected (crates/lunar-bridge/src/remote.rs), and
 * the player here can steer what plays there. The sound itself never crosses: each side fetches its own.
 */
@Stable
class Computer(private val scope: CoroutineScope, private val net: Net, private val m: PlayerModel, private val me: String) {
    /** Null as long as none was met. */
    var name by mutableStateOf<String?>(null); private set
    var there by mutableStateOf(false); private set
    /** Not reached for so long that it is worth saying. */
    var missing by mutableStateOf(false); private set
    var volume by mutableFloatStateOf(0f); private set
    /** What the computer has: its song, and whether it plays. */
    var song by mutableStateOf(""); private set
    var going by mutableStateOf(false); private set
    /** The music is on its way from one to the other. */
    var moving by mutableStateOf(false); private set
    /** 「どこで聴く？」 is open. */
    var choosing by mutableStateOf(false)
    /** The volume was just changed with the phone's keys. */
    var knob by mutableStateOf(false); private set
    /** The window for meeting: "" closed, "ask", "busy", "done". */
    var step by mutableStateOf(""); private set
    var code by mutableStateOf(""); var trouble by mutableStateOf(""); private set
    /** The code came with a link: whoever made that link could be anyone. */
    var linked by mutableStateOf(false); private set
    /** Steers what the computer was playing anyway, so the phone's own last song is still its own. */
    var guest = false; private set
    /** Asks Android for the way through one's own network. */
    var near: () -> Unit = {}

    val busyScreen get() = choosing || step.isNotEmpty()
    fun back(): Boolean { if (step.isNotEmpty()) close() else if (choosing) choosing = false else return false; return true }

    private val sound = Sound()
    private var ids = emptyList<String>(); private var first = true; private var taken: CompletableDeferred<Boolean>? = null
    private var shown = false; private var loop: Job? = null; private var off: Job? = null; private var gap: Job? = null; private var knobJob: Job? = null; private var meeting: Job? = null
    /** What is said goes out in order. */
    private val out = Channel<Pair<String, JSONObject>>(Channel.UNLIMITED)

    init {
        scope.launch { for ((cmd, a) in out) try { net.call(cmd, a) } catch (_: IOException) { } }
        scope.launch { try { net.ask("pc_status").str("name").ifEmpty { null }?.let { name = it; if (shown) begin() } } catch (_: IOException) { } }
        // A queue that was changed here goes over as a whole; the song that plays there goes on.
        scope.launch { snapshotFlow { if (m.far != null) m.queue.map { it.id } else null }.collectLatest { l ->
            if (l == null) return@collectLatest
            delay(250); if (m.far != null && !moving && there && l != ids) give(sound.positionSec, sound.on)
        } }
    }

    private fun say(cmd: String, vararg a: Pair<String, Any?>) = out.trySend(cmd to JSONObject().apply { for ((k, v) in a) if (v != null) put(k, v) })
    /** As `say`, for what a button asks: without the computer it shows what can be done instead. */
    private fun ask(cmd: String, vararg a: Pair<String, Any?>): Boolean { if (there) say(cmd, *a) else choosing = true; return there }

    // ---- being connected ----
    fun appear() { shown = true; off?.cancel(); if (name != null) begin() }
    /** A short look elsewhere does not cut it. */
    fun vanish() { shown = false; off?.cancel(); if (loop != null) off = scope.launch { delay(20_000); end() } }
    fun network() { if (loop != null) say("pc_network") }

    private fun begin() {
        if (loop?.isActive == true) return
        first = true
        loop = scope.launch {
            absent()
            while (true) { try { net.ask("pc_start", "name" to me); break } catch (_: IOException) { delay(8000) } }
            while (true) { val e = try { net.call("pc_next", JSONObject()) } catch (_: IOException) { delay(3000); continue }; hear(e) }
        }
    }
    private fun end() { loop?.cancel(); loop = null; gap?.cancel(); there = false; missing = false; sound.rest(); say("pc_stop") }
    /** The connection is gone, or not there yet: said only when it stays so. */
    private fun absent() { there = false; gap?.cancel(); gap = scope.launch { delay(6000); missing = true; sound.rest() } }
    private fun again(after: Long) { loop?.cancel(); loop = null; scope.launch { net.runCatching { call("pc_stop", JSONObject()) }; delay(after); if (shown && name != null) begin() } }
    fun retry() { missing = false; again(0) }

    private fun hear(e: JSONObject) { when (e.str("ev")) {
        "there" -> { gap?.cancel(); there = true; missing = false; first = true; e.str("name").let { if (it.isNotEmpty()) name = it }
            if (m.far == null && m.playing) say("pc_mine", *mine(m.at, true)) }
        "lost" -> absent()
        "left" -> { absent(); again(15_000) }
        "refused" -> if (e.str("why") == "unknown") { m.showToast(ToastInfo("PCとの接続が解除されました", name.orEmpty(), null, false)); forget() } else { absent(); again(15_000) }
        "state" -> state(e)
        "give" -> scope.launch { receive(e) }
        "fetch" -> hand()
        "taken" -> { val ok = e.optBoolean("ok"); val t = taken
            if (t != null) t.complete(ok)
            // It has let go of the music: the phone has it again, silent.
            else if (!ok && m.far != null) { m.comeBack(); m.showToast(ToastInfo("PCで再生できませんでした", "このスマホで聴けます", null, false)) } }
        "pause" -> { m.pause(); first = true }
    } }

    private fun state(e: JSONObject) {
        if (!there) { gap?.cancel(); there = true; missing = false }
        val t = e.optJSONObject("track"); volume = e.optDouble("volume", 0.0).toFloat(); going = e.optBoolean("playing"); song = t?.str("title").orEmpty()
        val l = if (e.has("queue")) queueOf(e) else null
        if (l != null) known = l; last = e; lastAt = SystemClock.elapsedRealtime()
        // The computer already plays, and nothing plays here: the buttons are for it. Neither side's music changes.
        val join = first && m.far == null && m.lounge?.on != true && !moving && going && !m.playing && t != null; first = false
        if (join) steer(e, 0.0) else if (m.far != null && !moving && t != null) show(e, t, l, 0.0)
    }
    /** What it said last, its queue, and when that was. */
    private var last: JSONObject? = null; private var known = emptyList<Track>(); private var lastAt = 0L
    /** The buttons are for what the computer has. */
    private fun steer(e: JSONObject, ago: Double) { val t = e.optJSONObject("track") ?: return; guest = true; ids = m.queue.map { it.id }; m.goFar(sound); show(e, t, known, ago) }
    private fun show(e: JSONObject, t: JSONObject, l: List<Track>?, ago: Double) {
        // While a change made here is still on its way, the computer's list is the old one.
        val mineNewer = m.queue.map { it.id } != ids
        val list = if (mineNewer) null else l?.ifEmpty { null } ?: if (m.queue.isEmpty()) listOf(trackOf(t)) else null
        if (!mineNewer) { m.mirror(list, e.optInt("index", -1), t.str("id"), e.optBoolean("shuffle"), Repeat.entries.firstOrNull { it.name.lowercase() == e.str("repeat") } ?: Repeat.Off, e.optDouble("speed", 1.0).toFloat()); ids = m.queue.map { it.id } }
        if (m.track?.id == t.str("id")) sound.heard(e.optDouble("at", 0.0) + (if (going) ago else 0.0), e.optDouble("seconds", 0.0).takeIf { it > 0 } ?: Saves.secondsOf(t.str("duration")).toDouble(), going, e.optDouble("speed", 1.0))
    }

    // ---- from one to the other ----
    private fun queueOf(e: JSONObject): List<Track> {
        val auto = e.optJSONArray("auto")?.let { a -> (0 until a.length()).mapNotNull { a.optString(it).ifEmpty { null } }.toSet() }.orEmpty()
        return e.optJSONArray("queue").all().map { t -> trackOf(t).also { if (it.id in auto) it.alone = true } }
    }
    private fun mine(at: Double, play: Boolean): Array<Pair<String, Any?>> = arrayOf("queue" to JSONArray(m.queue.map { t -> t.info ?: JSONObject().put("id", t.id).put("title", t.title).put("artistName", t.artist) }),
        "auto" to JSONArray(m.queue.filter { it.alone }.map { it.id }.distinct()),
        "index" to m.queue.indexOf(m.track).coerceAtLeast(0), "at" to at, "playing" to play, "speed" to m.speed.toDouble(), "shuffle" to m.shuffle, "repeat" to m.repeat.name.lowercase())
    private fun give(at: Double, play: Boolean) { ids = m.queue.map { it.id }; guest = false; say("pc_give", *mine(at, play)) }

    /** 「どこで聴く？」: the computer. What plays here goes on there; when nothing does, what the computer has is steered. */
    fun toComputer() {
        choosing = false
        if (moving || m.far != null || together()) return
        if (!there) return
        if (m.track != null && (m.playing || song.isEmpty())) hand() else last?.let { steer(it, (SystemClock.elapsedRealtime() - lastAt) / 1000.0) }
    }
    /** Friends listen along here: the music cannot go elsewhere. */
    private fun together() = (m.lounge?.on == true).also { if (it) m.showToast(ToastInfo("Lunar Loungeの間は切り替えられません", "退出してから、もう一度お試しください", null, false)) }
    /** This phone goes on until the computer is heard. */
    private fun hand() {
        if (together()) { say("pc_taken", "ok" to false); return }
        if (moving || m.far != null || m.track == null) { if (m.track == null) say("pc_taken", "ok" to false); return }
        val play = m.playing; moving = true; val d = CompletableDeferred<Boolean>(); taken = d
        scope.launch {
            give(m.at, play)
            val ok = withTimeoutOrNull(20_000) { d.await() } == true; taken = null
            if (ok) { val at = m.at; val long = m.duration; m.goFar(sound); sound.heard(at, long, play, m.speed.toDouble()) }
            else m.showToast(ToastInfo("PCで再生できませんでした", "このスマホで再生を続けます", null, false))
            moving = false
        }
    }
    /** 「どこで聴く？」: this phone. */
    fun toPhone() {
        choosing = false
        if (m.far == null || moving) return
        if (!there) return stay()
        moving = true; say("pc_fetch"); val d = CompletableDeferred<Boolean>(); fetching = d
        scope.launch { if (withTimeoutOrNull(20_000) { d.await() } == null) { moving = false; m.showToast(ToastInfo("切り替えられませんでした", "もう一度お試しください", null, false)) }; fetching = null }
    }
    private var fetching: CompletableDeferred<Boolean>? = null
    private suspend fun receive(e: JSONObject) {
        fetching?.complete(true); if (together()) { say("pc_taken", "ok" to false); return }; moving = true
        val l = queueOf(e); val i = e.optInt("index", -1); val was = m.far != null; val play = e.optBoolean("playing")
        val ok = m.receive(l, i, e.optDouble("at", 0.0), play, e.optBoolean("shuffle"), Repeat.entries.firstOrNull { it.name.lowercase() == e.str("repeat") } ?: Repeat.Off)
        say("pc_taken", "ok" to ok); guest = false
        // The computer falls silent now, and says no more of it.
        if (ok) { going = false; last?.put("playing", false) }
        if (!ok) { m.pause(); if (was) { ids = m.queue.map { it.id }; m.goFar(sound) }; m.showToast(ToastInfo("このスマホで再生できませんでした", "PCで再生を続けます", null, false)) }
        moving = false
    }
    /** Goes on here from where it was, without asking the computer. */
    fun stay() {
        val t = m.track ?: return m.comeBack(); if (m.far == null) return
        val at = sound.positionSec; val l = m.queue.toList(); guest = false; choosing = false
        scope.launch { m.receive(l, l.indexOf(t), at, true, m.shuffle, m.repeat) }
    }

    fun turn(to: Float) { volume = to.coerceIn(0f, 1f); say("pc_volume", "to" to volume.toDouble()) }
    fun nudge(by: Int) { if (!there) return; turn(((volume * 20).roundToInt() + by) / 20f); knob = true; knobJob?.cancel(); knobJob = scope.launch { delay(1500); knob = false } }

    // ---- meeting ----
    fun meet(link: String = "") { choosing = false; trouble = ""; linked = link.isNotEmpty(); code = link.substringAfter("pair/").filter { it.isLetterOrDigit() }.take(8); step = "ask" }
    fun close() { meeting?.cancel(); step = ""; code = ""; trouble = ""; if (shown && name != null) begin() }
    fun join() {
        if (step == "busy") return
        step = "busy"; trouble = ""; near(); loop?.cancel(); loop = null
        meeting = scope.launch {
            // Started anew afterwards: a connection that just goes on would not say that it is there.
            net.runCatching { call("pc_stop", JSONObject()) }
            try { name = net.ask("pc_pair", "code" to code, "name" to me).str("name").ifEmpty { "PC" }; step = "done"; begin() }
            catch (e: IOException) { trouble = e.message.orEmpty(); step = "ask"; if (name != null) begin() }
        }
    }
    /** From now on the computer is a stranger again. */
    fun forget() { m.comeBack(); loop?.cancel(); loop = null; gap?.cancel(); there = false; missing = false; name = null; choosing = false; guest = false; say("pc_forget") }

    /** What plays there. Where it is, is reckoned from what the computer said last. */
    private inner class Sound : Elsewhere {
        private var base = 0.0; private var since = 0L; private var rate = 1.0; private var long = 0.0; var on = false; private set
        override val name get() = this@Computer.name ?: "PC"
        override var onChange: (Boolean, Boolean, String?) -> Unit = { _, _, _ -> }; override var onEnded: () -> Unit = {}
        override val durationSec get() = long
        override val positionSec: Double get() { val p = if (on) base + (SystemClock.elapsedRealtime() - since) / 1000.0 * rate else base; return if (long > 0) p.coerceIn(0.0, long) else p }
        private fun set(at: Double, play: Boolean) { base = at; since = SystemClock.elapsedRealtime(); on = play }
        fun heard(at: Double, seconds: Double, play: Boolean, speed: Double) { long = seconds; rate = speed; set(at, play); onChange(play, false, null) }
        fun rest() { if (on) { set(positionSec, false); onChange(false, false, null) } }
        override fun setPlaying(on: Boolean) { val go = ask(if (on) "pc_play" else "pc_pause"); set(positionSec, on && go); onChange(on && go, false, null) }
        override fun seek(sec: Double) { if (ask("pc_seek", "at" to sec)) set(sec, on) }
        /** A song was chosen here. */
        override fun load(uri: Uri, play: Boolean) {
            if (!there) { choosing = true; return }
            long = Saves.secondsOf(m.track?.known("duration").orEmpty()).toDouble(); set(0.0, play)
            if (play && m.queue.map { it.id } == ids) { guest = false; say("pc_jump", "index" to m.queue.indexOf(m.track)) } else give(0.0, play)
            onChange(play, false, null)
        }
        override fun step(forward: Boolean) { ask(if (forward) "pc_skip" else "pc_back") }
        override fun modes(shuffle: Boolean, repeat: Repeat) { ask("pc_shuffle", "on" to shuffle); if (there) say("pc_repeat", "mode" to repeat.name.lowercase()) }
        override fun tempo(speed: Float) { if (ask("pc_speed", "to" to speed.toDouble())) { val p = positionSec; rate = speed.toDouble(); set(p, on) } }
        override fun setTuning(speed: Float, semitones: Int, keepVoice: Boolean) {}
        override val wants get() = on
        override fun release() {}
    }
}
