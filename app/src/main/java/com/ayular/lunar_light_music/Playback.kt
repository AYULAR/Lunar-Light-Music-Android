package com.ayular.lunar_light_music

import android.content.Context
import android.net.Uri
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
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.MainScope
import kotlin.math.sin
import kotlin.math.cos
import kotlin.math.PI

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
    /** On top of the speed: a hair faster or slower, to come to where others are in the song. */
    fun nudge(by: Float) {}
    /** Meant to play, also while it loads or a call keeps it silent. */
    val wants: Boolean
    /** Sound comes out, or would without the pause. */
    val ready: Boolean get() = true
    fun release()
    var onChange: (playing: Boolean, loading: Boolean, error: String?) -> Unit
    var onEnded: () -> Unit
}

/** A player on another device: it has the queue as well, and goes through it by itself. */
interface Elsewhere : Playback {
    val name: String
    fun step(forward: Boolean)
    fun modes(shuffle: Boolean, repeat: Repeat)
    fun tempo(speed: Float)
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
    override fun setTuning(speed: Float, semitones: Int, keepVoice: Boolean) { pace = speed; pitch = pitchOf(semitones); cur!!.voice.pitch = if (keepVoice) pitch else 1f; exo.playbackParameters = PlaybackParameters(speed * hair, pitch) }
    private var pace = 1f; private var pitch = 1f; private var hair = 1f
    override fun nudge(by: Float) { if (by == hair) return; hair = by; exo.playbackParameters = PlaybackParameters(pace * by, pitch) }
    override val wants get() = exo.playWhenReady
    override val ready get() = exo.playbackState == Player.STATE_READY || exo.playbackState == Player.STATE_ENDED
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
