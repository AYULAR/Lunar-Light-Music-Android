package com.ayular.lunar_light_music

import android.graphics.Bitmap
import android.net.Uri
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.ComposeContentTestRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ApplicationProvider
import java.io.File

val onPhone = android.os.Build.FINGERPRINT != "robolectric"

class FakePlayback : Playback {
    var pos = 31.0; var dur = 95.0; var on = false; val log = mutableListOf<String>()
    override val positionSec get() = pos
    override val durationSec get() = dur
    override var onChange: (Boolean, Boolean, String?) -> Unit = { _, _, _ -> }
    override var onEnded: () -> Unit = {}
    override fun load(uri: Uri, play: Boolean) { log += "load ${uri.lastPathSegment} $play"; on = play; pos = 0.0; onChange(play, false, null) }
    override fun blend(uri: Uri, sec: Int) { log += "blend ${uri.schemeSpecificPart} $sec"; pos = 0.0; onChange(true, false, null) }
    override fun setPlaying(on: Boolean) { log += "playing $on"; this.on = on; onChange(on, false, null) }
    override fun seek(sec: Double) { log += "seek %.1f".format(sec); pos = sec }
    override fun setTuning(speed: Float, semitones: Int, keepVoice: Boolean) { log += "tune $speed $semitones" + if (keepVoice) " voice" else "" }
    override val wants get() = on
    override fun nudge(by: Float) { log += "nudge $by" }
    var heard = Tone()
    override fun setTone(t: Tone) { heard = t }
    override fun release() {}
}

class FakeLyrics(private val demo: (Track) -> Lyrics?) : LyricsSource {
    var plain = false; var failing = false; val asked = mutableListOf<String>(); private val picked = HashMap<String, Lyrics>()
    override suspend fun find(t: Track, duration: Double): Lyrics { if (failing) throw java.io.IOException("つながりません"); return picked[t.id] ?: demo(t)!!.let { if (plain) Lyrics(it.lines, false) else it } }
    override suspend fun search(text: String, t: Track, duration: Double): Pair<String, List<RankedHit>> { asked += text; if (text == "ない") return text to emptyList()
        return text.ifEmpty { SongName.of(t.title, t.artist).first() } to rankLyrics(listOf(LyricHit("Harbor Lights (Live)", "Lunar Demo feat. 夜更かし楽団", 140.0, Lyrics(listOf(LyricLine(0.0, "仮の歌詞の一行め")), false), "LRCLIB"), LyricHit("Harbor Lights", "Lunar Demo", 96.0, demo(t)!!, "YouTube Music")), duration) }
    override fun pick(t: Track, l: Lyrics) { picked[t.id] = l }
}

/** The made-up contents, which can be kept waiting or made to fail. */
class FakeCatalog(private val demo: Catalog) : Catalog {
    var hold = ""; var failing = false; var gate = kotlinx.coroutines.CompletableDeferred<Unit>(); val asked = mutableListOf<String>()
    private suspend fun pass(what: String) { asked += what; if (hold.isNotEmpty() && what.startsWith(hold)) gate.await(); if (failing) throw java.io.IOException("つながりません") }
    override suspend fun page(kind: String, id: String): Page { pass("$kind:$id"); return change(demo.page(kind, id)) }
    var change: (Page) -> Page = { it }
    /** As YouTube Music's pages are: for ten minutes. */
    var keeping = false
    override fun keeps(kind: String) = if (keeping && kind in setOf("playlist", "album", "artist")) 600_000L else super.keeps(kind)
    override suspend fun search(q: String, filter: String): Found { pass("search:$q:$filter"); return demo.search(q, filter) }
    override suspend fun suggest(q: String): Pair<List<String>, List<Item>> { pass("suggest:$q"); return demo.suggest(q) }
}

/** The whole app at the reference's size and safe areas, with a silent player behind it. */
class Stage(private val rule: ComposeContentTestRule, light: Boolean = false, track: Int = 0, expanded: Boolean = true, val settings: Settings = Settings().apply { put("lyricsFontSize" to 16.5f) /* as in the pictures of the current app, taken without settings */ }) {
    init { if (!onPhone) Japanese.use(-1160, 288) } // the font of the reference pictures
    val sound = FakePlayback()
    lateinit var m: PlayerModel
    lateinit var nav: Browse
    lateinit var catalog: FakeCatalog
    var recent = listOf("Harbor Lights", "雪どけの朝に", "夜更かし楽団")
    var blur: () -> Unit = {}
    var light by mutableStateOf(light)

    init {
        var scope: kotlinx.coroutines.CoroutineScope? = null
        var ready by mutableStateOf(false)
        rule.setContent {
            scope = rememberCoroutineScope(); val f = androidx.compose.ui.platform.LocalFocusManager.current; blur = { f.clearFocus() }
            if (ready) if (onPhone) LunarApp(m, this.light, expanded, browse = nav) else LunarApp(m, this.light, expanded, PaddingValues(top = 32.dp, bottom = 24.dp), browse = nav)
        }
        rule.runOnIdle {
            m = PlayerModel(scope!!, sound, set = settings); m.tracks.addAll(demoTracks(ApplicationProvider.getApplicationContext()))
            m.visible = true; m.lyrics = FakeLyrics(demoLyrics(ApplicationProvider.getApplicationContext()))
            m.select(m.tracks[track], false); sound.log.clear()
            catalog = FakeCatalog(DemoCatalog(ApplicationProvider.getApplicationContext(), m)); nav = Browse(scope!!, catalog) { l -> if (l != null) recent = l; recent }
            ready = true
        }
        rule.waitUntil(60_000) { m.cover != null && m.backdrop != null } // The first test of a process warms everything up, which takes long on a busy computer.
        rule.runOnIdle { m.showProgress(true) }
        settle()
    }
    init { sound.pos = 31.0; rule.runOnIdle { m.showProgress(true) } }
    fun settle(ms: Long = 900) { rule.mainClock.advanceTimeBy(ms); rule.waitForIdle() }
    fun shot(name: String) {
        val f = File(if (onPhone) ApplicationProvider.getApplicationContext<android.content.Context>().getExternalFilesDir(null)!!.path + "/shots" else System.getProperty("shots")!!, "$name.png"); f.parentFile!!.mkdirs()
        val b = rule.onRoot().captureToImage().asAndroidBitmap()
        f.outputStream().use { b.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }
}
