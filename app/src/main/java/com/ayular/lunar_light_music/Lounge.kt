package com.ayular.lunar_light_music

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException

private const val MARK = "lunar-lounge-"
private const val GOOD_FOR = 3600_000L
/** The message with an invitation. */
/** A code in the message a friend sent. Eight digits alone may be anything. */
private val CODE = Regex("(?<![0-9])[0-9]{4}[ -]?[0-9]{4}(?![0-9])")
private fun invites(text: String) = MARK in text || text.contains("lunar lounge", true) && CODE.containsMatchIn(text)

/** Someone who listens along. 0 is the one who invited. */
data class Friend(val n: Int, val name: String, val here: Boolean, val you: Boolean)

/**
 * Lunar Lounge: friends listen to the same place of the same song, each with their own Lunar and their own sound
 * (crates/lunar-bridge/src/lounge.rs). The one who invites plays as ever and tells the others; those who come follow, and
 * what they press is asked of the one who invited.
 */
@Stable
class Lounge(private val scope: CoroutineScope, private val net: Net, private val m: PlayerModel) {
    /** "", "host" or "guest". */
    var role by mutableStateOf(""); private set
    val on get() = role.isNotEmpty(); val host get() = role == "host"; val guest get() = role == "guest"
    /** What is being waited for: "", "opening" or "joining". */
    var step by mutableStateOf(""); private set
    var trouble by mutableStateOf("")
    /** The nickname the others see; and whether everything goes through the relays, so that nobody learns the IP address. */
    var name by mutableStateOf(""); var hidden by mutableStateOf(false)
    var people by mutableStateOf(emptyList<Friend>()); private set
    /** 「接続中」, or 「切断」. */
    var here by mutableStateOf(false); private set
    /** What those who came may do, and whether the songs go round between those who added them. */
    var play by mutableStateOf(true); private set
    var add by mutableStateOf(true); private set
    var arrange by mutableStateOf(true); private set
    var turns by mutableStateOf(true); private set
    /** Who added each song of the queue. */
    var by by mutableStateOf(emptyList<Int>()); private set
    /** Someone waits to be let in. */
    var asking by mutableStateOf(""); private set
    /** The code friends type to come in. Empty when there is none that is good. */
    var invite by mutableStateOf(""); private set
    var signing by mutableStateOf(false); private set
    /** Headphones came off, or another app plays: only this phone is silent, until play is pressed. */
    var aside by mutableStateOf(false); private set
    /** What is open on the screen: who is there, the window to begin, and the playlists to add. */
    var showing by mutableStateOf(false); var window by mutableStateOf(false); private set
    var picking by mutableStateOf(false)
    /** The invitation someone was sent. */
    var paste by mutableStateOf("")
    val busyScreen get() = showing && on || window && !on || picking
    fun back(): Boolean { if (picking) picking = false else if (showing && on) showing = false else if (window && !on) shut() else return false; return true }
    /** The button beside the search. */
    fun show() { if (on) showing = true else { paste = ""; trouble = ""; window = true } }
    /** The window was closed: whoever has not come in yet stops waiting. */
    fun shut() { window = false; leave() }
    /** A text that may hold an invitation: opens the window with it. */
    fun found(text: String): Boolean {
        if (!invites(text)) return false
        if (on) note("もうLunar Loungeに入っています", "退出してから、もう一度お試しください") else { show(); paste = text.trim() }
        return true
    }
    /** Called before what plays here is replaced. */
    var before: () -> Unit = {}
    /** Tells of the one at the door outside the app too; "" when nobody waits any more. */
    var knock: (String) -> Unit = {}

    /** Counts beginnings and ends, so that late answers are dropped. */
    private var turn = 0; private var loop: Job? = null; private var work: Job? = null
    private var was: LastTime? = null
    private var going = false; private var index = -1
    /** What this phone was last told to do. */
    private var wanted = false
    private val out = Channel<Pair<String, JSONObject>>(Channel.UNLIMITED)

    init {
        scope.launch { for ((cmd, a) in out) try { net.call(cmd, a) } catch (_: IOException) { } }
        scope.launch { try { net.ask("lounge_status").let { if (name.isEmpty()) name = it.str("name"); hidden = it.optBoolean("hidden") } } catch (_: IOException) { } }
    }
    private fun json(vararg a: Pair<String, Any?>) = JSONObject().apply { for ((k, v) in a) if (v != null) put(k, v) }
    private fun say(cmd: String, vararg a: Pair<String, Any?>) { out.trySend(cmd to json(*a)) }
    private fun songs(l: List<Track>) = JSONArray(l.map { t -> t.info ?: JSONObject().put("kind", "song").put("id", t.id).put("title", t.title).put("artistName", t.artist) })
    private fun note(title: String, text: String = "") = m.showToast(ToastInfo(title, text, null, false))

    // ---- beginning ----
    fun open(then: (String) -> Unit = {}) = begin("opening", "lounge_open") { role = "host"; window = false; m.loungeChanged(); lead(); given(it, then) }
    /** `text`: the whole message with the invitation in it. */
    fun join(text: String) = begin("looking", "lounge_join", "invite" to text) { step = "joining" }
    private fun begin(what: String, cmd: String, vararg a: Pair<String, Any?>, then: (JSONObject) -> Unit) {
        if (on || step.isNotEmpty()) return
        if (m.far != null) { trouble = "PCで再生中です。このスマホに戻してからお試しください"; return }
        if (name.isBlank()) { trouble = "名前を入れてください"; return }
        trouble = ""; step = what; val now = ++turn
        scope.launch {
            // The last words of the lounge before have to be out of the way.
            loop?.join(); if (turn != now) return@launch
            val o = try { net.ask(cmd, "name" to name.trim(), "hidden" to hidden, *a) } catch (e: IOException) { if (turn == now) { step = ""; trouble = e.message.orEmpty() }; return@launch }
            if (turn != now) return@launch
            if (what == "opening") step = ""
            then(o); listen(now)
        }
    }
    private fun listen(now: Int) { loop = scope.launch {
        while (true) {
            val e = try { net.call("lounge_next", JSONObject()) } catch (_: IOException) { delay(1000); if (turn != now) break; continue }
            if (e.str("ev") == "closed") break
            if (turn == now) hear(e)
        }
    } }

    /** Leaves, or ends it for everyone. */
    fun leave() { if (!on && step.isEmpty()) return; say("lounge_close"); over() }
    private fun over() {
        turn++; work?.cancel(); work = null; val came = guest
        role = ""; step = ""; showing = false; picking = false; people = emptyList(); by = emptyList(); here = false; asking = ""; knock(""); invite = ""; signing = false; aside = false; told = null
        play = true; add = true; arrange = true; turns = true; index = -1; wanted = false
        if (came) m.stepBack(was) else m.loungeChanged()
        was = null
    }
    fun network() { if (on || step.isNotEmpty()) say("lounge_network") }

    private fun hear(e: JSONObject) { when (e.str("ev")) {
        "room" -> room(e)
        "asks" -> { asking = e.str("name"); knock(asking) }
        "came" -> note("${e.str("name")}が参加しました", "Lunar Lounge")
        "went" -> note("${e.str("name")}が退出しました", "Lunar Lounge")
        "tell" -> tell()
        "do" -> carryOut(e.optInt("from"), e.getJSONObject("what"))
        "in" -> comeIn()
        "queue" -> if (guest) m.line(e.optJSONArray("queue").all().map(::trackOf))
        "state" -> if (guest) state(e)
        "lost" -> { here = false; m.ownNudge(1f); note("切断されました", "つながり直しています。曲はそのまま流れます") }
        "ended" -> { over(); note("Lunar Loungeが終わりました", "前に聴いていた曲に戻しました") }
        "failed" -> { val inside = guest; over(); if (inside) note("切断されました", "前に聴いていた曲に戻しました") else trouble = e.str("why") }
    } }
    private fun room(e: JSONObject) {
        val you = e.optInt("you"); here = e.optBoolean("here")
        people = e.optJSONArray("people").all().map { Friend(it.optInt("n"), it.str("name"), it.optBoolean("here") && (here || host), it.optInt("n") == you) }
        play = e.optBoolean("play"); add = e.optBoolean("add"); arrange = e.optBoolean("arrange"); turns = e.optBoolean("turns")
        by = e.optJSONArray("by").let { a -> List(a?.length() ?: 0) { a!!.getInt(it) } }
    }

    // ---- the one who invited ----
    fun answer(yes: Boolean) { if (!yes) invite = ""; asking = ""; knock(""); say("lounge_answer", "yes" to yes) }
    /** "play", "add", "arrange" or "turns". */
    fun switch(what: String, to: Boolean) { if (!host) return; say("lounge_switch", "what" to what, "on" to to); if (what == "turns" && to) { turns = true; came(0) } }
    fun sendAway(f: Friend) { if (host) say("lounge_send_away", "n" to f.n) }
    /** Hands out the code that is good, or a new one. */
    fun renew(then: (String) -> Unit) { if (signing) return; val now = turn; signing = true; scope.launch {
        try { val o = net.ask("lounge_invite"); if (turn == now) given(o, then) } catch (e: IOException) { if (turn == now) note("コードを作れませんでした", "もう一度お試しください") } finally { if (turn == now) signing = false }
    } }
    private fun given(o: JSONObject, then: (String) -> Unit) {
        val new = o.str("invite"); val now = turn
        // It is not shown any longer than it is good.
        if (new != invite) { invite = new; scope.launch { delay(GOOD_FOR); if (turn == now && invite == new) invite = "" } }
        then(o.str("text"))
    }

    private class Told(val queue: List<Track>?, val from: Int?)
    /** The songs of the queue as they were last told. */
    private var told: List<String>? = null
    private var words = Channel<Told>(Channel.UNLIMITED)
    private fun lead() {
        words = Channel(Channel.UNLIMITED); told = null; val mine = words
        work = scope.launch {
            launch { for (w in mine) tellNow(w) }
            launch { snapshotFlow { listOf(m.queue.map { it.id }, m.track?.uid, m.reallyPlaying, m.speed, m.shuffle, m.repeat) }.collect { tell() } }
            // A song drifts, and a loading one has no sign of its own; what the others know already is not said again.
            while (true) { delay(1000); if (people.size > 1) tell() }
        }
    }
    fun tell() { if (host) queueTold(null) }
    /** The queue has got songs from this one. */
    fun came(from: Int) { if (host) queueTold(from) }
    private fun queueTold(from: Int?) {
        val ids = m.queue.map { it.id }; val q = if (from != null || ids != told) m.queue.toList() else null
        told = ids; words.trySend(Told(q, from))
    }
    private suspend fun tellNow(w: Told) {
        val (_, ready, at) = m.ownState; val list = w.queue ?: m.queue
        val o = try { net.call("lounge_tell", json("queue" to w.queue?.let(::songs), "from" to w.from, "index" to list.indexOf(m.track).takeIf { it >= 0 }, "at" to at, "seconds" to m.duration.takeIf { it > 0 },
            "playing" to (m.reallyPlaying && ready), "speed" to m.speed.toDouble(), "shuffle" to m.shuffle, "repeat" to m.repeat.name.lowercase())) } catch (_: IOException) { return }
        val order = o.optJSONArray("order") ?: return
        // It has changed since: then it stays as it is.
        if (w.queue != null && w.queue.size == m.queue.size && w.queue.indices.all { w.queue[it] === m.queue[it] }) m.arrange(List(order.length()) { order.getInt(it) })
        told = null; tell()
    }
    /** What one of the others asks for. The Rust side has seen to it that they may. */
    private fun carryOut(from: Int, o: JSONObject) {
        // A place in the queue is only good for the queue it was seen in.
        val same = m.queue.map { it.id } == told; val t = if (same) m.queue.getOrNull(o.optInt("index", -1)) else null
        when (o.str("do")) {
            "play" -> if (!m.playing) m.toggle(); "pause" -> if (m.playing) m.toggle()
            "next" -> m.next(); "back" -> m.prev(); "seek" -> m.seekTo(o.optDouble("at", 0.0))
            "speed" -> m.chooseSpeed(o.optDouble("to", 1.0).toFloat())
            "shuffle" -> if (m.shuffle != o.optBoolean("on")) m.toggleShuffle()
            "repeat" -> for (i in 0..1) if (m.repeat.name.lowercase() != o.str("mode")) m.cycleRepeat()
            "jump" -> if (t != null) { if (t === m.track) m.seekTo(0.0) else m.select(t) }
            "move" -> if (t != null && o.optInt("to", -1) in m.queue.indices) m.move(o.optInt("index"), o.optInt("to"))
            "remove" -> if (t != null) m.removeFromQueue(t)
            "add" -> {
                val l = o.optJSONArray("queue").all().map(::trackOf); tell(); val none = m.track == null; val over = m.over
                m.put(l, o.optBoolean("next"), from)
                if (none) m.queue.firstOrNull()?.let { m.select(it) } else if (over) m.next()
            }
        }
        tell()
    }

    // ---- the one who came ----
    private fun comeIn() {
        before(); was = m.stepAside(); step = ""; role = "guest"; window = false; aside = false; going = false; m.loungeChanged()
        note("Lunar Loungeに参加しました", "音量はこのスマホだけで変わります")
        work = scope.launch { while (true) delay(if (look()) 500 else 2000) }
    }
    private fun state(e: JSONObject) {
        going = e.optBoolean("playing"); index = e.optInt("index", -1)
        m.modes(e.optBoolean("shuffle"), Repeat.entries.firstOrNull { it.name.lowercase() == e.str("repeat") } ?: Repeat.Off, e.optDouble("speed", 1.0).toFloat())
        scope.launch { look() }
    }
    private var looking = false; private var again = false; private var hair = 1f
    /** Goes to where the others are. True while there is something to be made up. */
    private suspend fun look(): Boolean {
        if (looking) { again = true; return true }
        looking = true; var busy = false; val now = turn
        try { do {
            again = false; if (!guest || turn != now) return false
            if (m.seeking) return true
            val (wants, ready, at) = m.ownState
            // Nobody here asked for silence: Android did, as for headphones that came off.
            if (wanted && !wants && !m.unplayable) aside = true
            val o = net.call("lounge_look", json("id" to m.track?.id, "playing" to wants, "ready" to ready, "failed" to m.unplayable, "at" to at, "aside" to aside))
            if (!guest || turn != now) return false
            val steps = o.optJSONArray("steps").all(); for (s in steps) act(s)
            busy = steps.isNotEmpty() || hair != 1f || !ready
        } while (again) } catch (_: IOException) { } finally { looking = false }
        return busy
    }
    private fun act(s: JSONObject) { when (s.str("do")) {
        "start" -> { wanted = s.optBoolean("playing"); m.begin(trackOf(s.getJSONObject("track")), index, s.optDouble("at", 0.0), wanted) }
        "pause" -> { wanted = false; m.ownPlay(false) }
        "play" -> { wanted = true; m.ownPlay(true) }
        "seek" -> m.ownSeek(s.optDouble("at", 0.0))
        "speed" -> m.ownPace(s.optDouble("to", 1.0).toFloat())
        "nudge" -> { hair = s.optDouble("to", 1.0).toFloat(); m.ownNudge(hair) }
    } }
    /** Only this phone falls silent. */
    fun rest() { if (guest) { aside = true; wanted = false } }
    /** The play button of one who came. False for everyone else. */
    fun toggled(): Boolean {
        if (!guest) return false
        if (aside) { aside = false; wanted = false; if (going) { scope.launch { look() }; return true } }
        return asks(if (going) "pause" else "play")
    }

    /** Whether the one who invited lets everyone do this, and can be asked. */
    fun may(what: String) = !guest || here && allowed(what)
    private fun allowed(what: String) = when (what) { "add" -> add; "move", "remove", "shuffle", "repeat" -> arrange; else -> play }
    /** For one who came: hands what was pressed on. False for everyone else, who does it himself. */
    fun asks(what: String, vararg a: Pair<String, Any?>): Boolean {
        if (!guest) return false
        if (!allowed(what)) note("この操作はできません", "招待した人の設定で止められています")
        else if (!here) note("切断されています", "つながり直すのを待っています")
        else say("lounge_ask", "do" to what, *a.map { (k, v) -> k to if (v is List<*>) songs(v.filterIsInstance<Track>()) else v }.toTypedArray())
        return true
    }
    /** Songs were chosen to be played now. The queue is everyone's and is not thrown away: they come next. False when they are to be played as ever. */
    fun starts(songs: List<Track>): Boolean {
        val l = songs.take(500).map { it.again() }; if (l.isEmpty()) return false
        if (guest) { if (m.put(l, true)) m.showToast(ToastInfo("次に再生します", if (l.size == 1) l[0].title else "${l.size}曲", m.covers.cached(l[0])?.thumb, false)); return true }
        if (!host || people.size < 2 || m.queue.isEmpty()) return false
        tell(); m.put(l, true); m.select(l[0]); came(0); return true
    }
}
