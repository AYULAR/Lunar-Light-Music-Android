package com.ayular.lunar_light_music

import android.content.Context
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.util.LruCache
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.PlaybackParameters
import androidx.media3.common.Player
import android.os.Handler
import androidx.media3.exoplayer.Renderer
import androidx.media3.exoplayer.audio.AudioRendererEventListener
import androidx.media3.exoplayer.mediacodec.MediaCodecSelector
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.audio.AudioSink
import androidx.media3.exoplayer.audio.DefaultAudioSink
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.coroutines.withContext
import java.nio.ByteBuffer
import kotlin.math.sin
import kotlin.math.cos
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.pow
import kotlin.math.roundToInt

class Track(val id: String, val title: String, val artist: String, val album: String, val audio: Uri, val art: Picture, val info: org.json.JSONObject? = null) {
    /** From YouTube Music, with all that is known about it in `info`. */
    val remote get() = info != null
    fun known(k: String) = info?.let { if (it.isNull(k)) "" else it.optString(k) }.orEmpty()
    /** One place in the queue; the same song can stand there twice. */
    val uid = nextUid++
    fun again() = Track(id, title, artist, album, audio, art, info)
    private companion object { var nextUid = 0 }
}

class Playlist(val id: String, val title: String, val description: String, val privacy: String, val songs: List<Track>, val face: Picture? = null)

/** Cuts off the black bars around a video's picture (measureArtTrim and findBlackBars). */
fun trimmed(b: Bitmap): Bitmap {
    val w = b.width; val h = b.height; val n = 48
    if (w < 60 || h < 60) return b
    fun bright(x: Int, y: Int) = b.getPixel(x, y).let { (it shr 16 and 255) + (it shr 8 and 255) + (it and 255) > 84 }
    fun share(test: (Int) -> Boolean) = (0 until n).count(test) / n.toFloat()
    fun bars(lines: Int, lit: (Int) -> Float): Int {
        var a = 0; while (a < lines && lit(a) <= .02f) a++
        var z = lines - 1; while (z > a && lit(z) <= .02f) z--
        val after = lines - 1 - z
        if (minOf(a, after) < lines * .02f || lines - a - after < lines * .4f || abs(a - after) > max(2f, lines * .02f)) return 0
        val edge = max(2, (lines * .01f).roundToInt())
        return if ((0..edge).any { lit(a + it) >= .3f } || (0..edge).any { lit(z - it) >= .3f }) minOf(a, after) else 0
    }
    fun rows(y: Int) = share { bright((it * w + w / 2) / n, y) }
    var y = bars(h, ::rows)
    // YouTube pads 16:9 pictures to 4:3 with bars of exactly 1/8.
    val pad = (h / 8f).roundToInt()
    if (y == 0 && abs(w / h.toFloat() - 4 / 3f) < .02f && (0 until pad - 2).all { rows(it) <= .02f && rows(h - 1 - it) <= .02f }) y = pad
    val x = bars(w) { c -> share { bright(c, y + (it * (h - 2 * y) + (h - 2 * y) / 2) / n) } }
    return if (x == 0 && y == 0) b else Bitmap.createBitmap(b, x, y, w - 2 * x, h - 2 * y)
}

/** One cover, ready to draw. `soft` stays readable for the colour and the backdrop. */
class Cover(val soft: Bitmap) {
    private fun gpu(b: Bitmap): ImageBitmap = (b.copy(Bitmap.Config.HARDWARE, false) ?: b).asImageBitmap()
    val aspect = soft.width / soft.height.toFloat()
    val accent = accentOf(soft)
    val big = gpu(soft)
    /** For the notification and the lock screen. */
    val card: Bitmap by lazy { shrink(soft, (512 * minOf(1f, aspect)).roundToInt(), (512 * minOf(1f, 1 / aspect)).roundToInt()) }
    /** As large as the small player shows it, so that it need not be scaled again. */
    val thumb = (44 * android.content.res.Resources.getSystem().displayMetrics.density).let { gpu(shrink(soft, (it * max(1f, aspect)).roundToInt(), (it * max(1f, 1 / aspect)).roundToInt())) }
}

class Covers {
    private val cache = LruCache<String, Cover>(8)
    fun cached(t: Track): Cover? = cache[t.id]
    suspend fun load(t: Track): Cover? = cache[t.id] ?: withContext(Dispatchers.IO) { runCatching { t.art(1200) }.getOrNull() }?.let { src -> withContext(Dispatchers.Default) {
        runCatching {
            src.let {
                ImageDecoder.decodeBitmap(src) { d, info, _ ->
                    d.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                    val over = max(info.size.width, info.size.height) / 1200f
                    if (over > 1) d.setTargetSize((info.size.width / over).roundToInt(), (info.size.height / over).roundToInt())
                }
            }.let { Cover(if (t.remote) trimmed(it) else it) }
        }.getOrNull()
    } }?.also { cache.put(t.id, it) }
}

enum class Repeat { Off, All, One }
class ToastInfo(val title: String, val artist: String, val art: ImageBitmap?, val isTrack: Boolean, val track: Track? = null, val undo: (() -> Unit)? = null)
class NextUp(val title: String, val artist: String, val art: ImageBitmap?, val from: String)
class AbLoop(val a: Double, val b: Double?)

/** The queue as it was when the app was left. */
class LastTime(val track: Track, val at: Double, val queue: List<Track>, val index: Int, val list: String, val shuffle: Boolean, val repeat: Repeat)

/** A playlist or album on screen: the songs it shows, and how to get all of them if there are more. */
class Listed(val songs: List<Track>, val all: (suspend () -> List<Track>)?, /** How it is sorted and what is looked for. */ val view: String = "")

/** What the screen needs from the sound side. */
interface Playback {
    val positionSec: Double
    val durationSec: Double
    fun load(uri: Uri, play: Boolean)
    /** Starts a song over the end of the one that plays. */
    fun blend(uri: Uri, sec: Int) = load(uri, true)
    fun setPlaying(on: Boolean)
    fun seek(sec: Double)
    fun setTuning(speed: Float, semitones: Int, keepVoice: Boolean)
    fun setTone(t: Tone) {}
    fun release()
    var onChange: (playing: Boolean, loading: Boolean, error: String?) -> Unit
    var onEnded: () -> Unit
}

class ExoPlayback(private val context: Context, val tap: PcmTap, private val streams: Streams? = null) : Playback {
    override var onChange: (Boolean, Boolean, String?) -> Unit = { _, _, _ -> }
    override var onEnded: () -> Unit = {}
    /** Someone has jumped inside the song. */
    var onJump: () -> Unit = {}
    /** Silent only until a call or the like is over. */
    val held get() = exo.playWhenReady && exo.playbackSuppressionReason != Player.PLAYBACK_SUPPRESSION_REASON_NONE
    private val sound = AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).build()

    /** One player with its own effects. A second one is only there once songs are blended. */
    private inner class Deck {
        val voice = VoiceProcessor(); val tone = ToneProcessor(); var fresh = false
        val exo = ExoPlayer.Builder(context, object : DefaultRenderersFactory(context) {
            override fun buildAudioSink(context: Context, enableFloatOutput: Boolean, enableAudioTrackPlaybackParams: Boolean): AudioSink? =
                TappingSink(DefaultAudioSink.Builder(context).setEnableFloatOutput(enableFloatOutput).setEnableAudioTrackPlaybackParams(enableAudioTrackPlaybackParams)
                    .setAudioProcessorChain(DefaultAudioSink.DefaultAudioProcessorChain(voice, tone)).build(), tap) { cur === this@Deck }
            override fun buildAudioRenderers(context: Context, mode: Int, selector: MediaCodecSelector, fallback: Boolean, sink: AudioSink, handler: Handler, listener: AudioRendererEventListener, out: ArrayList<Renderer>) {
                if (Opus.ready) out.add(OpusRenderer(handler, listener, sink)) // The phone's own decoder is a program apart, asked fifty times a second.
                super.buildAudioRenderers(context, mode, selector, fallback, sink, handler, listener, out)
            }
        }).setAudioAttributes(sound, true)
            .experimentalSetDynamicSchedulingEnabled(true) // wakes when the sound needs more, not every 10 ms
            .setHandleAudioBecomingNoisy(true).setWakeMode(C.WAKE_MODE_LOCAL).apply { if (streams != null) {
                setMediaSourceFactory(DefaultMediaSourceFactory(context).setDataSourceFactory(streams.factory))
                // A song is fetched in one go, so that the radio can sleep for the rest of it.
                setLoadControl(DefaultLoadControl.Builder().setBufferDurationsMs(60_000, 900_000, 1000, 2000).build())
            } }.build()

        init {
            exo.addListener(object : Player.Listener {
                override fun onEvents(player: Player, events: Player.Events) {
                    if (cur !== this@Deck) return // The song that fades away has nothing more to say.
                    if (events.contains(Player.EVENT_PLAYBACK_STATE_CHANGED)) {
                        if (exo.playbackState == Player.STATE_READY) fresh = false
                    }
                    // Paused and moved to its end, a song only ends once it is to play.
                    if (exo.playbackState == Player.STATE_ENDED && exo.playWhenReady && events.containsAny(Player.EVENT_PLAYBACK_STATE_CHANGED, Player.EVENT_PLAY_WHEN_READY_CHANGED)) { onEnded(); return }
                    report()
                    if (events.contains(Player.EVENT_POSITION_DISCONTINUITY)) onJump()
                }
            })
        }
    }
    @Volatile private var cur: Deck? = null
    private var other: Deck? = null
    private val deck: Deck
    private val exo get() = cur!!.exo
    init { deck = Deck(); cur = deck }

    private fun report() {
        val err = exo.playerError?.let { e: PlaybackException -> generateSequence<Throwable>(e) { it.cause }.last().let { c -> if (c is java.io.IOException && !c.message.isNullOrEmpty()) c.message else e.errorCodeName } }
        val fresh = cur!!.fresh
        // A seek inside a song does not count as loading it again.
        val going = exo.playWhenReady && err == null && exo.playbackSuppressionReason == Player.PLAYBACK_SUPPRESSION_REASON_NONE
        onChange(going && !fresh && exo.playbackState != Player.STATE_ENDED, going && fresh, err)
    }

    override val positionSec get() = exo.currentPosition / 1000.0
    override val durationSec get() = if (exo.duration == C.TIME_UNSET) 0.0 else exo.duration / 1000.0
    override fun load(uri: Uri, play: Boolean) { cut(); cur!!.let { it.fresh = true; it.tone.fresh = true }; exo.setMediaItem(MediaItem.fromUri(uri)); exo.playWhenReady = play; exo.prepare() }
    override fun setPlaying(on: Boolean) { if (on && exo.playerError != null) { cur!!.fresh = true; exo.prepare() }; exo.playWhenReady = on; report() }
    override fun seek(sec: Double) { cut(); exo.seekTo((sec * 1000).toLong()) }
    override fun setTuning(speed: Float, semitones: Int, keepVoice: Boolean) { cur!!.voice.pitch = if (keepVoice) pitchOf(semitones) else 1f; exo.playbackParameters = PlaybackParameters(speed, pitchOf(semitones)) }
    private var tone = Tone()
    override fun setTone(t: Tone) { tone = t; for (d in listOfNotNull(cur, other)) { d.tone.tone = t; d.exo.skipSilenceEnabled = t.skipSilence } }
    override fun release() { cut(); exo.release(); other?.exo?.release() }

    // ---- one song into the next ----
    private val main = MainScope(); private var fading: Job? = null
    /** Ends a blend at once: only the new song is left. */
    private fun cut() { fading?.cancel(); fading = null; other?.exo?.let { it.stop(); it.clearMediaItems() }; exo.volume = 1f }

    /** The next song comes up while this one goes down, with the same loudness all along. */
    override fun blend(uri: Uri, sec: Int) {
        if (!exo.isPlaying) return load(uri, true)
        cut()
        val old = cur!!; val new = other ?: Deck()
        other = old; cur = new; setTone(tone)
        new.exo.volume = 0f
        // Two players of one app would take the sound away from each other.
        old.exo.setAudioAttributes(sound, false); new.exo.setAudioAttributes(sound, true)
        new.fresh = true; new.tone.fresh = false; new.exo.setMediaItem(MediaItem.fromUri(uri)); new.exo.playWhenReady = true; new.exo.prepare()
        fading = main.launch {
            var t = 0f; var at = System.nanoTime()
            while (t < 1) {
                delay(40)
                val now = System.nanoTime(); val dt = (now - at) / 1e9f; at = now
                // A pause, a call or an unplugged headset holds both.
                old.exo.playWhenReady = new.exo.playWhenReady && new.exo.playbackSuppressionReason == Player.PLAYBACK_SUPPRESSION_REASON_NONE
                if (!new.exo.isPlaying) continue
                t = (t + dt / sec).coerceAtMost(1f)
                val a = t * PI.toFloat() / 2; old.exo.volume = cos(a); new.exo.volume = sin(a)
            }
            old.exo.stop(); old.exo.clearMediaItems()
        }
    }
}

/** As far as lyrics can be moved, in seconds: a video may have a long opening that the song lacks. */
const val LYRIC_SHIFT = 60.0

/** How long the end of a song is blended with the next: at most a third of it, and not for very short ones. */
fun blendSec(wanted: Int, duration: Double) = if (wanted <= 0 || duration < 8) 0 else minOf(wanted, 12, (duration / 3).toInt())

val SPEEDS = floatArrayOf(1f, 1.25f, 1.5f, 2f, .5f, .75f)
fun fmtSpeed(r: Float) = if (r == 1f) "1.0x" else "${(r * 100).roundToInt() / 100f}".removeSuffix(".0") + "x"
fun fmtSemis(v: Int) = if (v > 0) "+$v" else "$v"

class PlayerModel(val background: CoroutineScope, private val playback: Playback, val tap: PcmTap = PcmTap(), val set: Settings = Settings()) {
    private val scope get() = background
    /** The songs to choose from, and the ones lined up to play. */
    val tracks = mutableStateListOf<Track>()
    val queue = mutableStateListOf<Track>()
    val playlists = mutableStateListOf<Playlist>()
    var onPlaylists: () -> Unit = {}
    /** YouTube Music; without it there are only the phone's songs and the samples. */
    var account: Account? = null
        set(a) { field = a; if (a != null) scope.launch { try { val l = a.likes(); liked.clear(); liked.addAll(l) } catch (_: java.io.IOException) { } } }
    /** Music that stays on the phone; whether there is no connection at all, and whether a song can be heard all the same. */
    var saves: Saves? = null; var offline: () -> Boolean = { false }; var here: (Track) -> Boolean = { true }
    /** Saving has to wait for another connection. */
    var savesLater: () -> Boolean = { false }
    /** A playlist has got or lost songs here. */
    var onListChanged: (String) -> Unit = {}
    fun toldSaving(text: String, t: Track?) = told(if (savesLater()) (if (offline()) "つながったら保存します" else "Wi-Fiにつながったら保存します") else "オフラインに保存しています", text, t)
    /** The next song; without a connection the next one that can be heard, if there is one. */
    private fun onward(): Track? {
        val n = neighbour(1)
        if (n == null || !offline() || here(n)) return n
        if (shuffle) return queue.filter { it !== track && it.uid !in heard && here(it) }.randomOrNull()?.also { picked = it } ?: n
        val i = queue.indexOf(track)
        return (queue.drop(i + 1) + if (repeat == Repeat.All) queue.take(max(0, i)) else emptyList()).firstOrNull(here) ?: n
    }
    /** The playlists that can be added to. */
    val mine get() = account?.let { a -> a.playlists.orEmpty().map { Playlist(it.id, it.title, "", "", emptyList(), it.art) } } ?: playlists
    /** Finds the original of a song and covers of it. */
    var sameSongs: SameSongs? = null
    /** Fetches the beginning of a song that will be wanted soon. */
    var ahead: (Track) -> Unit = {}
    /** Opens a page in the browser. */
    var onOpen: (String) -> Unit = {}
    /** Shares a picture of the song. */
    var onCard: (Track) -> Unit = {}
    var onLogin: () -> Unit = {}; var onLogout: () -> Unit = {}; var syncLogin: () -> Boolean = { false }
    /** What the kept songs take, and how many they are. */
    var kept: () -> Pair<Long, Int> = { 0L to 0 }; var dropKept: () -> Unit = {}
    /** The song just put into the queue: its row lights up. */
    var flash by mutableStateOf<Track?>(null)
    val covers = Covers()
    val viz = Visualizer(scope, tap) { speed }

    var track by mutableStateOf<Track?>(null); private set
    var cover by mutableStateOf<Cover?>(null); private set
    /** Counts the swaps that are animated: only those the user did not ask for. */
    var swaps by mutableIntStateOf(0); private set
    var accent by mutableStateOf(Color(0xFFA78BFA)); private set
    private var accentInt = 0xFFA78BFA.toInt()

    /** The play button's side of things: also on while a song loads. */
    var playing by mutableStateOf(false); private set
    var reallyPlaying by mutableStateOf(false); private set
    var status by mutableStateOf("曲を選んでください"); private set
    var duration by mutableStateOf(0.0); private set
    var curText by mutableStateOf("0:00"); private set
    /** 0..1000, like the page's slider. */
    var seekStep by mutableFloatStateOf(0f); private set
    /** The mini player's progress. Only one of the two moves, since each change repaints the screen. */
    var miniStep by mutableFloatStateOf(0f); private set
    /** In thousandths, whichever of them shows it. */
    var step = 0f; private set(v) { field = v; syncStep() }
    /** Shows the mini player's progress outside the window, if it can. */
    var stripAbove: ((Float) -> Boolean)? = null
    fun syncStep(window: Boolean = false) { if (expanded) seekStep = step else if (window || stripAbove?.invoke(step) != true) miniStep = step }
    var seeking by mutableStateOf(false); private set
    var note by mutableStateOf(""); private set
    private var noteJob: Job? = null

    var shuffle by mutableStateOf(false)
    var repeat by mutableStateOf(Repeat.Off); private set
    val liked = mutableStateListOf<String>()
    var speed by mutableFloatStateOf(set.num("playbackRate")); private set
    var semitones by mutableIntStateOf(set.num("pitchSemitones").roundToInt().coerceIn(-12, 12)); private set
    var keepVoice by mutableStateOf(set.on("pitchPreserveFormant")); private set
    fun switchVoice() { keepVoice = !keepVoice; set.put("pitchPreserveFormant" to keepVoice); playback.setTuning(speed, semitones, keepVoice) }
    var ab by mutableStateOf<AbLoop?>(null); private set
    private var abJob: Job? = null
    var sleepLabel by mutableStateOf<String?>(null); private set
    private var sleepAt = 0L
    private var sleepAtEnd = false
    private var sleepJob: Job? = null

    var toast by mutableStateOf<ToastInfo?>(null); private set
    private var toastJob: Job? = null
    var nextUp by mutableStateOf<NextUp?>(null); private set
    var nextUpShown by mutableStateOf(false); private set
    private var nextUpSig = ""
    private var toasted = ""

    // ---- lyrics and queue ----
    var lyrics: LyricsSource? = null
    /** Set while they are not there: looking, or why not. */
    var lyricsWaiting by mutableStateOf(false); private set
    var lyricsError by mutableStateOf<String?>(null); private set
    var lyricsTimed by mutableStateOf(false); private set
    private var lyricsFor: Track? = null
    private var lyricsJob: Job? = null
    val lyricOffsets = mutableStateMapOf<String, Double>().apply { runCatching { val o = org.json.JSONObject(set.text("lyricsOffsets")); for (k in o.keys()) put(k, o.getDouble(k)) } }
    var lyricIndex by mutableIntStateOf(0); private set
    /** Counts the times the lyrics must jump to their place at once: opening, a tapped line, a new offset. */
    var lyricJump by mutableIntStateOf(0); private set
    var lyricLines by mutableStateOf(emptyList<LyricLine>()); private set
    fun openLyrics(again: Boolean = false) {
        val t = track
        if (t != null && t === lyricsFor && !again && lyricsError == null) { followLyrics(); lyricJump++; return }
        lyricsJob?.cancel()
        lyricsFor = t; lyricLines = emptyList(); lyricsError = null; lyricsTimed = false
        lyricsWaiting = t != null
        if (t != null) lyricsJob = scope.launch {
            try { val l = lyrics?.find(t, lengthOf(t)); lyricsTimed = l?.timed == true; lyricLines = l?.lines.orEmpty(); followLyrics(); lyricJump++ }
            catch (e: java.io.IOException) { lyricsError = "歌詞の取得に失敗しました: ${e.message ?: "不明なエラー"}" }
            lyricsWaiting = false
        }
    }
    /** Which recording's lyrics fit is told by its length. A song that has only just begun does not know it yet. */
    private suspend fun lengthOf(t: Track): Double {
        if (track === t && duration > 0) return duration
        Saves.secondsOf(t.known("duration")).let { if (it > 0) return it.toDouble() }
        return withTimeoutOrNull(8000) { snapshotFlow { if (track === t) duration else 0.0 }.first { it > 0 } } ?: 0.0
    }
    fun pickLyrics(t: Track, l: Lyrics) { lyrics?.pick(t, l); if (track?.id == t.id) openLyrics(true) }
    fun followLyrics(pos: Double = playback.positionSec) {
        val p = pos - (track?.let { lyricOffsets[it.id] } ?: 0.0)
        lyricIndex = if (!lyricsTimed) -1 else lyricLines.indexOfLast { it.at <= p }.coerceAtLeast(0)
    }
    fun nudgeLyrics(by: Double?) {
        val id = track?.id ?: return
        val v = if (by == null) 0.0 else (((lyricOffsets[id] ?: 0.0) + by) * 20).roundToInt() / 20.0
        if (abs(v) < 1e-4) lyricOffsets.remove(id) else lyricOffsets[id] = v.coerceIn(-LYRIC_SHIFT, LYRIC_SHIFT)
        set.put("lyricsOffsets" to org.json.JSONObject(lyricOffsets.toMap()).toString())
        followLyrics(); lyricJump++
    }
    fun seekToLyric(l: LyricLine) { val to = (l.at + (track?.let { lyricOffsets[it.id] } ?: 0.0)).coerceIn(0.0, if (duration > 0) duration else Double.MAX_VALUE); show(to); jump(to); followLyrics(to); lyricJump++ }
    fun move(from: Int, to: Int) { queue.add(to, queue.removeAt(from)) }
    fun clearUpcoming() {
        val before = queue.toList(); val i = queue.indexOf(track); fillJob?.cancel(); aheadJob?.cancel()
        if (i < 0) queue.clear() else queue.removeRange(i + 1, queue.size)
        val gone = before.drop(i + 1); if (gone.isEmpty()) return
        // Put back behind whatever plays by then.
        showToast(ToastInfo("キューの曲を削除しました", "${gone.size}曲", null, false) { dismissToast(); queue.addAll(gone.filter { it !in queue }); prepareNext() })
    }
    private fun told(title: String, text: String, t: Track?) = showToast(ToastInfo(title, text, t?.let { covers.cached(it)?.thumb }, false, t))
    fun playNext(t: Track) { val n = t.again(); putNext(listOf(n)); flash = n; told("次に再生に追加しました", t.title, t) }
    fun enqueue(t: Track) { val n = t.again(); queue.add(n); flash = n; told("キューに追加しました", t.title, t) }
    fun moveFront(t: Track) { val i = queue.indexOf(t); if (i < 0) return; val to = (queue.indexOf(track) + 1).coerceAtMost(queue.size - 1); if (i != to) move(i, to); promise(listOf(t)); flash = t }
    fun removeFromQueue(t: Track) { if (t !== track) queue.remove(t) }

    /** Something in the account; `then` once it is done. */
    private fun change(a: Account, cmd: String, vararg args: Pair<String, Any?>, bad: String, failed: () -> Unit = {}, then: () -> Unit) = a.change(cmd, *args) { why -> if (why == null) { then(); onPlaylists() } else { failed(); told(bad, why, null) } }
    fun addToPlaylist(p: Playlist, t: Track) {
        account?.let { a -> return change(a, "playlist_add", "id" to p.id, "videoIds" to listOf(t.id), bad = "追加できませんでした") { told("プレイリストに追加しました", "${t.title} → ${p.title}", t); onListChanged(p.id) } }
        val i = playlists.indexOf(p); if (i < 0) return
        playlists[i] = Playlist(p.id, p.title, p.description, p.privacy, p.songs + t)
        onPlaylists(); showToast(ToastInfo("プレイリストに追加しました", "${t.title} → ${p.title}", covers.cached(t)?.thumb, false))
    }
    /** Takes songs off the screen or puts them back, and hears when they are really out of the playlist. */
    var veil: (String, List<Track>, Boolean) -> Unit = { _, _, _ -> }; var removed: (String, List<Track>) -> Unit = { _, _ -> }
    /** Playlists on the screen are out of date. */
    var refiled: () -> Unit = {}
    private var taking: (() -> Unit)? = null; private var takingJob: Job? = null; private var takingToast: ToastInfo? = null
    fun removeFromPlaylist(p: Playlist, t: Track) = removeFromPlaylist(p, listOf(t))
    /** The songs leave the screen at once, and the playlist once the notice with the way back is gone. */
    fun removeFromPlaylist(p: Playlist, l: List<Track>) {
        if (l.isEmpty()) return
        finishRemoval(); veil(p.id, l, true); taking = { dropFrom(p, l) }; val t = l[0]
        showToast(ToastInfo("プレイリストから削除しました", if (l.size > 1) "${t.title} ほか${l.size - 1}曲" else t.title, covers.cached(t)?.thumb, false, t) { dismissToast(); takingJob?.cancel(); taking = null; veil(p.id, l, false) }, 6000); takingToast = toast
        takingJob = scope.launch { delay(6000); finishRemoval() }
    }
    fun finishRemoval() { takingJob?.cancel(); taking?.let { taking = null; if (toast === takingToast) dismissToast(); it() } }
    private fun dropFrom(p: Playlist, l: List<Track>) {
        val entries = l.map { org.json.JSONObject().put("setVideoId", it.known("setVideoId")).put("id", it.id) }
        account?.let { a -> return change(a, "playlist_remove", "id" to p.id, "videoIds" to l.map { it.id }, "entries" to entries, bad = "削除できませんでした", failed = { veil(p.id, l, false) }) { removed(p.id, l); onListChanged(p.id) } }
        val out = l.map { it.id }.toSet(); val at = playlists.indexOfFirst { it.id == p.id }
        if (at >= 0) { val now = playlists[at]; playlists[at] = Playlist(now.id, now.title, now.description, now.privacy, now.songs.filter { it.id !in out }); onPlaylists() }
        removed(p.id, l)
    }
    private var moving: Job? = null
    /** Tells YouTube Music about a new place, one after another; `failed` when it does not take it. */
    fun moveInPlaylist(id: String, t: Track, before: Track?, failed: () -> Unit) {
        val a = account
        if (a == null) { val at = playlists.indexOfFirst { it.id == id }; if (at >= 0) { val now = playlists[at]; val s = now.songs - t; val to = if (before == null) s.size else s.indexOf(before); playlists[at] = Playlist(now.id, now.title, now.description, now.privacy, s.take(to) + t + s.drop(to)); onPlaylists() }; return }
        val last = moving
        moving = scope.launch { last?.join(); a.edit("playlist_move", "id" to id, "setVideoId" to t.known("setVideoId"), "before" to before?.known("setVideoId")).let { if (it == null) onListChanged(id) else { told("曲順を変えられませんでした", it, null); failed() } } }
    }
    /** Several songs behind the one that plays, or at the end. */
    fun line(l: List<Track>, next: Boolean) {
        val n = l.map { it.again() }; if (n.isEmpty()) return
        if (next) putNext(n) else queue.addAll(n); flash = n[0]
        told(if (next) "次に再生に追加しました" else "キューに追加しました", if (n.size > 1) "${l[0].title} ほか${n.size - 1}曲" else l[0].title, l[0])
    }
    fun editPlaylist(p: Playlist, title: String, description: String) {
        account?.let { a ->
            if (description != p.description) change(a, "playlist_describe", "id" to p.id, "description" to description, bad = "保存できませんでした") { if (title == p.title) told("保存しました", title, null) }
            if (title != p.title) change(a, "playlist_rename", "id" to p.id, "title" to title, bad = "保存できませんでした") { told("保存しました", title, null) }
            return
        }
        val i = playlists.indexOf(p); if (i < 0 || title == p.title && description == p.description) return
        playlists[i] = Playlist(p.id, title, description, p.privacy, p.songs); onPlaylists(); showToast(ToastInfo("保存しました", title, null, false))
    }
    fun deletePlaylist(p: Playlist) {
        account?.let { a -> return change(a, "playlist_delete", "id" to p.id, bad = "削除できませんでした") { told("プレイリストを削除しました", p.title, null); saves?.let { s -> s.find("playlist", p.id)?.let(s::drop) } } }
        if (playlists.remove(p)) { onPlaylists(); showToast(ToastInfo("プレイリストを削除しました", p.title, null, false)) } }
    /** Into the library, or out of it. */
    fun keepPlaylist(i: Item) { account?.let { a -> val on = !a.owns(i.id); change(a, "playlist_keep", "id" to i.id, "keep" to on, bad = "変更できませんでした") { told(if (on) "ライブラリに追加しました" else "ライブラリから削除しました", i.title, null) } } }
    fun createPlaylist(title: String, description: String, privacy: String, t: Track?, songs: List<Track> = listOfNotNull(t)) {
        account?.let { a -> return change(a, "playlist_create", "title" to title, "description" to description, "privacy" to privacy, "videoIds" to songs.map { it.id }, bad = "作成できませんでした") { told("プレイリストを作成しました", title, t) } }
        playlists.add(Playlist("PL${System.currentTimeMillis()}", title, description, privacy, songs))
        onPlaylists(); showToast(ToastInfo("プレイリストを作成しました", title, t?.let { covers.cached(it)?.thumb }, false))
    }
    fun notYet(what: String) = showToast(ToastInfo("見本では使えません", what, null, false))

    // ---- backdrop ----
    var backdrop by mutableStateOf<ImageBitmap?>(null); private set
    var backdropBefore by mutableStateOf<ImageBitmap?>(null); private set
    var backdropFade by mutableFloatStateOf(1f); private set
    private var shownCover: Cover? = null
    private var bakeJob: Job? = null
    private var vw = 0f
    private var vh = 0f
    var light by mutableStateOf(false); private set

    var visible = false
        set(v) { field = v; if (v) { showProgress(true); tick(); if (stale) { stale = false; bake(fade = false) } } else { tickJob?.cancel(); finishRemoval() } }
    /** The backdrop is only painted when someone can see it. */
    private var stale = false
    private var tickJob: Job? = null
    /** The player is open, so its picture belongs on screen. */
    var expanded = false
        set(v) { if (field == v) return; field = v; syncStep(true); if (v) showProgress(true) }
    private var lastProgressAt = 0L
    private var seekWasPlaying = false

    var look by mutableStateOf(Look()); private set
    private var tone: Tone? = null
    private var manual: Int? = null

    init {
        playback.onChange = { p, loading, error ->
            val wanted = playing
            reallyPlaying = p
            if (p) { passed = 0; tries = 0; ended = false }
            playing = p || loading
            viz.setPlaying(p)
            status = when { error != null -> "エラー: $error"; track == null -> "曲を選んでください"; p -> "再生中"; loading -> "読み込み中"; else -> "一時停止中" }
            if (playback.durationSec > 0) duration = playback.durationSec
            if (!loading) track?.let { t -> if (toasted.isEmpty()) toasted = t.id else if (toasted != t.id) { toasted = t.id; if (set.on("toastEnabled")) showToast(ToastInfo(t.title, t.artist, cover?.thumb, true)) } }
            showProgress(true)
            tick(); listen(); watchEnd()
            if (p) prepareNext()
            if (error != null && wanted) trouble(error)
        }
        playback.onEnded = {
            ended = true; heardNow(false)
            when {
                sleepAtEnd -> { clearSleep(); playback.seek(0.0); playback.setPlaying(false) }
                repeat == Repeat.One -> { playback.seek(0.0); playback.setPlaying(true) }
                // The last song: it stays at its end.
                else -> onward().let { if (it != null) select(it, true, asked = false) else {
                    playback.setPlaying(false); val t = track
                    aheadJob?.cancel(); aheadJob = scope.launch { if (goOn() && track === t && ended && !playing) onward()?.let { n -> select(n, true, asked = false) } }
                } }
            }
        }
        set.onChange = { applySettings(); watchEnd() }; applySettings()
        viz.onFrame = { if (System.nanoTime() - lastProgressAt >= 240_000_000) showProgress() }
    }

    /** Songs passed over in a row, and tries for one song without a sound. */
    private var passed = 0; private var tries = 0
    /** Goes on to the next song when YouTube refuses this one. Trouble with the network would hit the next song as well: that is waited out. */
    private fun trouble(error: String) {
        val t = track ?: return
        fun still() = track === t && !reallyPlaying && !playing
        if ("unplayable" in error) {
            if (repeat == Repeat.One || passed >= 5) return
            passed++; showToast(ToastInfo("再生できない曲をとばします", t.title, null, false))
            retryJob?.cancel(); retryJob = scope.launch { delay(1200); if (still()) neighbour(1)?.let { if (it !== t) select(it, true, asked = false) } }
        } else if (offline() && !here(t) && repeat != Repeat.One && onward()?.let { it !== t && here(it) } == true) {
            showToast(ToastInfo("通信がないため、聴ける曲へ進みます", t.title, null, false))
            retryJob?.cancel(); retryJob = scope.launch { delay(1200); if (still()) onward()?.let { if (it !== t) select(it, true, asked = false) } }
        } else if (tries < 12) {
            if (tries++ == 0) showToast(ToastInfo("通信が戻るのを待っています", t.title, null, false))
            val wait = minOf(20_000L, 2000L * tries)
            retryJob?.cancel(); retryJob = scope.launch { delay(wait); if (still()) playback.setPlaying(true) }
        }
    }
    private var retryJob: Job? = null

    // ---- settings ----
    private fun applySettings() {
        val low = set.on("lowPowerMode"); val still = low || set.on("reduceMotion")
        quick = still
        val v = VizSettings(set.on("visualizer") && !still, set.text("vizColorMode") == "gaming", if (set.text("vizColorMode") == "custom") parseHex(set.text("vizCustomColor")) else null, set.text("vizStyle") == "wave", set.num("vizFps").toInt(),
            set.num("vizIntensity"), set.num("vizSensitivity"), set.num("vizResponse"), set.num("vizContrast"), set.num("vizCeiling"), set.num("vizBarHeight"), set.num("vizBarWidth"), set.num("vizBarCount").roundToInt())
        if (v != viz.settings) viz.settings = v
        val t = Tone(set.on("eqEnabled"), set.list("eqGains"), set.num("preampDb"), set.on("limiter"), set.on("loudnessNormalize"), set.on("skipSilence"), set.num("fadeInSec"))
        if (t != tone) { tone = t; playback.setTone(t) }
        val l = Look(set.num("blurStrength") / 100, set.num("blurOpacity") / 100, low); val hand = parseHex(set.text("accentColor"))
        val redraw = l.blur != look.blur || l.opacity != look.opacity || hand != manual
        look = l
        if (hand != manual) { manual = hand; (hand ?: cover?.accent)?.let { accentInt = it; accent = Color(it) } }
        if (redraw) bake(fade = false)
    }

    private fun neighbour(step: Int): Track? {
        val i = queue.indexOf(track)
        if (queue.isEmpty()) return null
        if (shuffle && queue.size > 1) return if (step > 0) mixedNext() else back.lastOrNull { it in queue } ?: track
        val to = i + step
        return if (to in queue.indices) queue[to] else if (repeat == Repeat.All) queue[(to + queue.size) % queue.size] else if (step < 0) queue[0] else null
    }

    // Shuffle plays every song once, in random order, and finds its way back.
    private val heard = HashSet<Int>(); private val back = ArrayList<Track>(); private var picked: Track? = null
    /** What was put next by hand: in a mix, too, it comes before the others. */
    private val promised = ArrayList<Track>()
    private fun promise(l: List<Track>) { if (!shuffle) return; promised.removeAll(l); promised.addAll(0, l); for (t in l) heard -= t.uid }
    private fun putNext(l: List<Track>) { queue.addAll(queue.indexOf(track) + 1, l); promise(l) }
    private fun mixedNext(): Track? {
        promised.firstOrNull { it !== track && it in queue }?.let { return it }
        picked?.let { if (it !== track && it in queue) return it }
        var open = queue.filter { it !== track && it.uid !in heard }
        if (open.isEmpty() && repeat == Repeat.All) { heard.clear(); track?.let { heard += it.uid }; open = queue.filter { it !== track } }
        return open.randomOrNull().also { picked = it }
    }
    private fun remixed() { heard.clear(); back.clear(); promised.clear(); picked = null; track?.let { heard += it.uid } }
    fun toggleShuffle() { shuffle = !shuffle; remixed(); prepareNext() }

    private var aheadOf: Track? = null; private var aheadJob: Job? = null
    /** A little into a song, the start of the next one is fetched. */
    private fun prepareNext() {
        if (account == null) return
        aheadJob?.cancel(); aheadJob = scope.launch { delay(4000); if (repeat != Repeat.One && neighbour(1) == null) goOn(); if (repeat != Repeat.One) neighbour(1)?.let { if (it !== track && it !== aheadOf) { aheadOf = it; ahead(it) } } }
    }

    /** Behind the last song come songs like it. True when some were found. */
    private suspend fun goOn(): Boolean {
        val t = track ?: return false; val a = account ?: return false
        if (!t.remote || !set.on("autoContinue") || repeat != Repeat.Off || offline() || fillJob?.isActive == true) return false
        val l = try { a.upNext(t.id, "RDAMVM${t.id}") } catch (_: java.io.IOException) { return false }
        if (track !== t || neighbour(1) != null) return false
        val known = queue.mapTo(HashSet()) { it.id }
        return queue.addAll(l.filter { known.add(it.id) }.take(25))
    }

    /** Which list the queue was made from. */
    var queueList = ""; private set
    private var queueView = ""
    private var fillJob: Job? = null
    /** Plays one song and lines up what YouTube Music puts after it. */
    fun start(t: Track, list: String, play: Boolean = true) {
        fillJob?.cancel(); queue.clear(); queueList = list; queueView = ""; remixed()
        val now = t.again(); queue.add(now); select(now, play)
        if (account != null) fillJob = scope.launch { fill(now, list) }
    }
    private suspend fun fill(now: Track, list: String) {
        val l = try { if (offline()) emptyList() else account?.upNext(now.id, list) ?: return } catch (_: java.io.IOException) { emptyList() }.ifEmpty { saves?.tracks(list).orEmpty().takeIf { s -> s.any { it.id == now.id } } ?: return }
        if (queue.size > 1 || track !== now) return
        val i = l.indexOfFirst { it.id == now.id }
        if (i < 0) queue.addAll(l) else { queue.addAll(0, l.take(i)); queue.addAll(l.drop(i + 1)) }
        prepareNext()
    }
    /** The place a link asks for: the player, or a page. */
    var asked by mutableStateOf<Pair<Boolean, Int>?>(null); private set
    fun showAs(player: Boolean) { asked = player to (asked?.second ?: 0) + 1 }
    /** Plays the song of a link. */
    fun openLink(id: String, list: String) {
        if (track?.id == id) { if (!playing) toggle(); return showAs(true) }
        scope.launch {
            val l = try { account?.upNext(id, "").orEmpty() } catch (_: java.io.IOException) { emptyList() }
            val t = l.firstOrNull { it.id == id } ?: l.firstOrNull()
            if (t == null) showToast(ToastInfo("リンクの曲を開けませんでした", "通信を確かめて、もう一度お試しください", null, false)) else { start(t, list); showAs(true) }
        }
    }
    fun radio(t: Track) = if (t.remote && account != null) start(t, "RDAMVM${t.id}") else notYet("ラジオを開始")

    /** The list on screen. YouTube Music itself only lines up the 50 songs around the one that was tapped. */
    var listed: (String) -> Listed? = { null }
    /** The songs of a playlist that is not open. */
    var songsOf: suspend (Item) -> Listed = { Listed(emptyList(), null) }

    /** A whole list takes the queue's place. */
    fun playAll(l: List<Track>, mixed: Boolean, list: String = "", from: Listed? = if (list.isEmpty()) null else listed(list)) {
        if (l.isEmpty()) return
        shuffle = mixed; line(l, list, from); heard.clear(); back.clear(); promised.clear(); picked = null
        select(if (mixed) queue.random() else queue[0])
    }
    /** A song of the list on screen, with all the others around it. */
    private fun playIn(l: Listed, t: Track, list: String) {
        val at = l.songs.indexOf(t).let { i -> if (i >= 0) i else l.songs.indexOfFirst { it.id == t.id } }
        if (at < 0) return start(t, list)
        line(l.songs, list, l); remixed(); select(queue[at])
    }
    /** Fills the queue; what a long list still lacks takes its place in it once it has come. */
    private fun line(l: List<Track>, list: String, from: Listed?) {
        fillJob?.cancel(); val made = java.util.IdentityHashMap<Track, Track>(); val q = l.map { t -> t.again().also { made[t] = it } }
        queue.clear(); queue.addAll(q); queueList = list; queueView = from?.view.orEmpty()
        val all = from?.all ?: return
        fillJob = scope.launch {
            val whole = try { all() } catch (_: java.io.IOException) { return@launch }
            // Sorted, the later songs belong between the others; a queue that was changed meanwhile keeps its order.
            if (queue.size == q.size && queue.indices.all { queue[it] === q[it] }) { val n = whole.map { made[it] ?: it.again() }; queue.clear(); queue.addAll(n) }
            else queue.addAll(whole.filter { it !in made }.map { it.again() })
            prepareNext()
        }
    }
    /** What a playlist's menu does without opening it: "play", "mix", "next" or "queue". */
    fun withPlaylist(i: Item, what: String) { scope.launch {
        try {
            val l = songsOf(i)
            if (l.songs.isEmpty()) return@launch told("曲がありません", i.title, null)
            if (what == "play" || what == "mix") return@launch playAll(l.songs, what == "mix", if (account == null) "" else bare(i.id), l)
            val n = (l.all?.invoke() ?: l.songs).map { it.again() }
            if (what == "next") putNext(n) else queue.addAll(n)
            told(if (what == "next") "次に再生に追加しました" else "キューに追加しました", "${i.title}・${n.size}曲", null)
        } catch (e: java.io.IOException) { told("読み込めませんでした", e.message.orEmpty(), null) }
    } }

    /** A song from a list: it joins the queue if it is not in it. */
    fun play(t: Track) {
        if (t.id == track?.id) return toggle()
        if (t.remote) {
            val list = t.known("playlistId")
            val there = if ((list.isEmpty() || list == queueList) && queue.size > 1) queue.firstOrNull { it.id == t.id } else null
            val l = if (list.isEmpty()) null else listed(list)
            if (there != null && (l == null || l.view == queueView)) return select(there)
            return if (l != null) playIn(l, t, list) else start(t, list)
        }
        select(queue.firstOrNull { it.id == t.id } ?: t)
    }

    /** The song of last time, silent, where it was left; the queue follows from what `saved` finds. */
    fun resume(t: Track, at: Double, saved: (suspend () -> LastTime?)? = null) {
        if (!t.remote) { select(t, false); playback.seek(at); return }
        if (saved == null) { start(t, t.known("playlistId"), false); playback.seek(at); return }
        fillJob?.cancel(); queue.clear(); queueList = t.known("playlistId"); remixed()
        val now = t.again(); queue.add(now); select(now, false); playback.seek(at)
        fillJob = scope.launch {
            val l = saved()
            if (queue.size > 1 || track !== now) return@launch
            val i = l?.index ?: -1
            if (l != null && l.queue.size > 1 && l.queue.getOrNull(i)?.id == t.id) {
                queue.addAll(0, l.queue.take(i)); queue.addAll(l.queue.drop(i + 1)); queueList = l.list; shuffle = l.shuffle; repeat = l.repeat; remixed()
            } else fill(now, queueList)
        }
    }

    fun select(t: Track, play: Boolean = true, asked: Boolean = true, blend: Int = 0) {
        if (t === track) { if (asked) toggle() else { playback.seek(0.0); playback.setPlaying(true) }; return }
        if (t !in queue) { if (queue.isEmpty()) { queue.addAll(tracks); if (t !in queue) queue.add(t) } else queue.add(queue.indexOf(track) + 1, t) }
        heardNow(false)
        if (back.lastOrNull() === t) { back.removeAt(back.lastIndex); track?.let { heard -= it.uid; picked = it } } else track?.let { if (it in queue) { back += it; if (back.size > 500) back.removeAt(0) } }
        if (picked === t) picked = null
        promised.remove(t)
        heard += t.uid
        track = t; ended = false; tries = 0; retryJob?.cancel()
        clearAb(null)
        hideNextUp()
        seeking = false
        step = 0f; seekStep = 0f; miniStep = 0f; curText = "0:00"; duration = 0.0
        if (play) { playing = true; status = "読み込み中" }
        val ready = covers.cached(t)
        if (ready != null) applyCover(ready, !asked) else scope.launch { val c = covers.load(t); if (track === t) applyCover(c, !asked) }
        if (blend > 0) playback.blend(t.audio, blend) else playback.load(t.audio, play)
        playback.setTuning(speed, semitones, keepVoice)
        // The neighbours' covers are there before they are needed.
        val i = queue.indexOf(t); val n = queue.size
        if (t.remote) account?.let { a -> scope.launch { a.liked(t.id)?.let { on -> if (track === t) likes(t.id, on) } } }
        val near = if (i < 0) emptyList() else listOf(queue[(i + 1) % n], queue[(i - 1 + n) % n])
        scope.launch { for (o in near) covers.load(o) }
    }

    private fun applyCover(c: Cover?, animate: Boolean) {
        cover = c
        if (animate) swaps++
        (manual ?: c?.accent)?.let { accentInt = it; accent = Color(it) }
        bake(fade = true)
    }

    fun setScreen(widthDp: Float, heightDp: Float, isLight: Boolean) {
        if (widthDp == vw && heightDp == vh && isLight == light && backdrop != null) return
        vw = widthDp; vh = heightDp; light = isLight
        bake(fade = false)
    }

    private fun bake(fade: Boolean) {
        if (vw <= 0) return
        if (!visible && backdrop != null) { stale = true; return }
        val now = cover; val before = shownCover; val a = accentInt; val l = light; val lk = look
        bakeJob?.cancel()
        bakeJob = scope.launch {
            val (next, prev) = withContext(Dispatchers.Default) {
                Backdrop.bake(now?.soft, a, vw, vh, l, lk).asImageBitmap() to
                    if (fade && before != null && before !== now) Backdrop.bake(before.soft, a, vw, vh, l, lk).asImageBitmap() else null
            }
            shownCover = now
            backdropBefore = prev; backdropFade = if (prev != null) 0f else 1f; backdrop = next
            if (prev == null) return@launch
            val t0 = withFrameNanos { it }
            while (backdropFade < 1f) withFrameNanos {
                val t = ((it - t0) / 650e6f).coerceIn(0f, 1f)
                backdropFade = if (t < .5f) 2 * t * t else 1 - (2 - 2 * t).pow(2) / 2
            }
            backdropBefore = null
        }
    }

    // ---- transport ----
    private var ended = false
    fun toggle() { retryJob?.cancel(); tries = 0; if (ended && !playing) { ended = false; playback.seek(0.0) }; if (track == null) tracks.firstOrNull()?.let { select(it) } else { val on = !playing; playing = on; playback.setPlaying(on) } }
    private fun again() { playback.seek(0.0); playback.setPlaying(true); showProgress(true) }
    fun next() { if (repeat == Repeat.One && track != null) again() else { val n = onward(); if (n != null) select(n) else { val t = track; aheadJob?.cancel(); aheadJob = scope.launch { if (goOn() && track === t) onward()?.let { select(it) } } } } }
    fun prev() { if (playback.positionSec > 3) { playback.seek(0.0); showProgress(true) } else neighbour(-1)?.let { if (it === track || repeat == Repeat.One) again() else select(it) } }
    fun cycleRepeat() { repeat = Repeat.entries[(repeat.ordinal + 1) % 3] }
    private fun likes(id: String, on: Boolean) { if (!on) liked.remove(id) else if (id !in liked) liked.add(id) }
    fun toggleLike() { track?.let { t -> val on = t.id !in liked; likes(t.id, on); if (t.remote) account?.like(t.id, on) { likes(t.id, it) } } }
    fun cycleSpeed() = chooseSpeed(SPEEDS[(SPEEDS.indexOfFirst { abs(it - speed) < .001f } + 1) % SPEEDS.size])
    fun chooseSpeed(v: Float) { speed = v; set.put("playbackRate" to v); playback.setTuning(speed, semitones, keepVoice) }
    fun changePitch(v: Int) { semitones = v.coerceIn(-12, 12); set.put("pitchSemitones" to semitones.toFloat()); playback.setTuning(speed, semitones, keepVoice) }

    private fun show(sec: Double) {
        if (expanded) curText = fmtTime(sec) // Nobody sees it on the closed player.
        if (duration > 0) step = (sec / duration * 1000).roundToInt().coerceIn(0, 1000).toFloat()
        if (lyricsTimed && lyricsFor === track) followLyrics(sec)
    }

    /** To a place the person chose; a song that was over goes on from there. */
    private fun jump(to: Double) { leaveAb(to); ended = false; playback.seek(to) }
    fun seekBy(delta: Double) {
        val to = (playback.positionSec + delta).coerceIn(0.0, max(0.0, duration))
        show(to); jump(to)
    }

    fun seekTo(sec: Double) = seekBy(sec - playback.positionSec)

    fun seekDown() { seeking = true; seekWasPlaying = reallyPlaying; if (seekWasPlaying) playback.setPlaying(false) }
    fun seekDrag(step: Float) { if (!seeking) return; this.step = step; seekStep = step; curText = fmtTime(step / 1000.0 * duration) }
    fun seekUp(changed: Boolean) {
        if (!seeking) return
        seeking = false
        if (changed) jump(seekStep / 1000.0 * duration)
        if (seekWasPlaying) playback.setPlaying(true)
    }

    fun showProgress(force: Boolean = false) {
        if (seeking || duration <= 0 || (!force && !reallyPlaying) || !visible) return
        lastProgressAt = System.nanoTime()
        val pos = playback.positionSec
        // Under a sheet only the lyrics follow; the player below is blurred and need not be drawn again.
        if (viz.covered && !force) { if (lyricsTimed && lyricsFor === track) followLyrics(pos) } else show(pos)
        val left = duration - pos
        val t = track ?: return
        if (left > 5 || left <= 0) { nextUpSig = ""; if (left > 5 && nextUpShown) hideNextUp() }
        else if (reallyPlaying && !shuffle && repeat != Repeat.One && nextUpSig != t.id) onward()?.takeIf { it !== t }?.let { n ->
            nextUpSig = t.id
            if (!set.on("notifyNextUp")) return
            nextUpGone?.cancel(); nextUp = NextUp(n.title, n.artist, covers.cached(n)?.thumb, t.id); nextUpShown = true
        }
    }
    private var nextUpGone: Job? = null
    /** It fades out first; as long as it is there, what lies behind it is kept for its glass. */
    private fun hideNextUp() { if (!nextUpShown) return; nextUpShown = false; nextUpGone?.cancel(); nextUpGone = scope.launch { delay(600); nextUp = null } }

    /** Off the visualizer's frames the position is shown four times a second; with it, along with them. */
    private fun tick() {
        tickJob?.cancel()
        if (visible && reallyPlaying) tickJob = scope.launch { while (true) { delay(250); if (!viz.isRunning || System.nanoTime() - lastProgressAt > 500_000_000) showProgress() } }
    }

    // ---- crossfade ----
    private var endJob: Job? = null
    /** Shortly before a song ends, the next one is laid over it. */
    private fun watchEnd() {
        val want = reallyPlaying && set.num("crossfadeSec") >= 1
        if (want == (endJob?.isActive == true)) return
        endJob?.cancel(); if (!want) return
        endJob = scope.launch { while (true) {
            val at = playback.positionSec; val left = (duration - at) / speed.coerceAtLeast(.1f); val sec = blendSec(set.num("crossfadeSec").roundToInt(), duration)
            if (sec > 0 && at >= 1 && duration - at <= sec && ab == null && !sleepAtEnd && !seeking && repeat != Repeat.One) onward()?.let { n ->
                if (n !== track && n.id != track?.id) { ended = true; heardNow(false); select(n, true, asked = false, blend = left.roundToInt().coerceIn(1, 12)) }
            }
            delay((((duration - playback.positionSec - sec) / speed) * 1000 * .9).toLong().coerceIn(200, 5000))
        } }
    }

    // ---- listening: statistics, the account's history, parts to skip ----
    private var listenJob: Job? = null
    private fun heardNow(on: Boolean, then: (Double) -> Unit = {}) {
        val a = account ?: return; val t = track?.takeIf { it.remote } ?: return
        val at = playback.positionSec; val long = duration; val over = ended
        val skip = if (set.on("sponsorBlock")) set.list<String>("sponsorBlockCategories") else emptyList()
        scope.launch { a.tick(t, on, over, at, long, set.on("recordYtmHistory"), skip, set.on("lastfmEnabled"))?.let { if (track === t) then(it) } }
    }
    private fun listen() {
        if (reallyPlaying == (listenJob?.isActive == true)) return
        listenJob?.cancel()
        if (!reallyPlaying) { heardNow(false); return }
        if (account != null) listenJob = scope.launch { while (true) { heardNow(true) { playback.seek(it); showProgress(true) }; delay(if (visible || set.on("sponsorBlock")) 1000 else 2000) } }
    }

    // ---- notes, toast ----
    fun say(text: String, clear: Boolean = true) {
        noteJob?.cancel(); note = text
        if (clear) noteJob = scope.launch { delay(5000); note = "" }
    }
    fun showToast(t: ToastInfo, ms: Long = if (t.undo != null) 8000 else 4500) { toast = t; toastJob?.cancel(); toastJob = scope.launch { delay(ms); toast = null } }
    fun dismissToast() { toastJob?.cancel(); toast = null }

    // ---- A-B repeat ----
    fun tapAb() {
        if (track == null) { say("曲を選んでください", false); return }
        val now = playback.positionSec
        val cur = ab
        when {
            cur == null -> { ab = AbLoop(now, null); say("Aを設定しました: ${fmtTime(now)}（もう一度押してBを設定）") }
            cur.b == null && now > cur.a + 2 -> {
                ab = AbLoop(cur.a, now); say("A-Bリピート: ${fmtTime(cur.a)}–${fmtTime(now)}")
                abJob = scope.launch { while (true) { if (!seeking && playback.positionSec >= now) { playback.seek(cur.a); showProgress(true) }; delay(((now - playback.positionSec) / speed * 1000).toLong().coerceIn(20, 100)) } }
            }
            else -> clearAb("A-Bリピートを解除しました")
        }
    }
    private fun leaveAb(to: Double) { ab?.let { l -> if (l.b != null && (to < l.a || to > l.b)) clearAb("シークしたためA-Bリピートを解除しました") } }
    private fun clearAb(why: String?) { if (ab == null) return; abJob?.cancel(); ab = null; if (why != null) say(why) }

    // ---- sleep timer ----
    fun sleepIn(minutes: Int) {
        clearSleep(); sleepAt = System.currentTimeMillis() + minutes * 60_000L
        sleepJob = scope.launch {
            while (true) {
                val left = ((sleepAt - System.currentTimeMillis() + 999) / 1000).toInt()
                if (left <= 0) break
                sleepLabel = "${left / 60}:${(left % 60).toString().padStart(2, '0')}"
                delay(500)
            }
            sleepLabel = null; pause()
        }
    }
    fun sleepAtTrackEnd() { clearSleep(); sleepAtEnd = true; sleepLabel = "曲の終わりまで" }
    fun clearSleep() { sleepJob?.cancel(); sleepAtEnd = false; sleepLabel = null }

    /** Also ends the waiting for the network, which would start the song again. */
    fun pause() { retryJob?.cancel(); playback.setPlaying(false) }
    fun release() = playback.release()
}

val DEMO = listOf(
    listOf("moonlit", "月明かりのメモ", "Lunar Demo", "試作のための五曲"),
    listOf("harbor", "Harbor Lights — 港の灯りが消えるまでの長い長い夜の話 (Extended Mix)", "Lunar Demo feat. 夜更かし楽団", ""),
    listOf("paper", "紙の月", "Lunar Demo", "試作のための五曲"),
    listOf("neon", "Neon Tide", "夜更かし楽団", "Night Drive"),
    listOf("snow", "雪どけの朝に", "Lunar Demo", "試作のための五曲"),
)

fun demoTracks(context: Context) = DEMO.map { (id, title, artist, album) ->
    Track("demo-$id", title, artist, album, Uri.parse("asset:///demo/$id.m4a"), { ImageDecoder.createSource(context.assets, "demo/$id.jpg") })
}

/** Stand-in lyrics the same for every demo song. */
fun demoLyrics(context: Context): (Track) -> Lyrics? {
    val lines by lazy {
        val a = org.json.JSONObject(context.assets.open("demo/panel.json").bufferedReader().use { it.readText() }).getJSONArray("lyrics")
        Lyrics(List(a.length()) { LyricLine(it * 5.0, a.getString(it)) }, true)
    }
    return { if (it.id.startsWith("demo-")) lines else null }
}
