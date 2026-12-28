package com.ayular.lunar_light_music

import android.content.SharedPreferences
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import kotlin.math.abs

class LyricLine(val at: Double, val text: String)
/** `timed`: the lines carry their times. */
class Lyrics(val lines: List<LyricLine>, val timed: Boolean)
/** `from`: the place that has them. */
class LyricHit(val title: String, val artist: String, val duration: Double, val lyrics: Lyrics, val from: String = "")
class RankedHit(val hit: LyricHit, val near: Boolean)

interface LyricsSource {
    suspend fun find(t: Track, duration: Double): Lyrics
    /** With no text, the song's own name is searched for; the text used comes back too. The likeliest come first. */
    suspend fun search(text: String, t: Track, duration: Double): Pair<String, List<RankedHit>>
    fun pick(t: Track, l: Lyrics)
}

/** lyrics-search.js: a fitting length with times first, then the closest length; equal lyrics once. */
fun rankLyrics(items: List<LyricHit>, duration: Double): List<RankedHit> {
    class S(val hit: LyricHit, val near: Boolean, val diff: Double)
    val seen = HashSet<String>()
    return items.filter { h -> seen.add("${h.lyrics.timed}\n${h.lyrics.lines.joinToString("\n") { it.text }}") }.map { h ->
        val diff = if (duration > 0 && h.duration > 0) abs(h.duration - duration) else Double.POSITIVE_INFINITY
        S(h, diff <= 5, diff)
    }.sortedWith(compareBy<S> { if (it.near && it.hit.lyrics.timed) 0 else 1 }.thenBy { it.diff }.thenBy { !it.hit.lyrics.timed }).map { RankedHit(it.hit, it.near) }
}

private val STAMP = Regex("""\[(\d+):(\d+(?:[.:]\d+)?)]""")
fun parseLrc(text: String): List<LyricLine> = text.lines().flatMap { line ->
    val words = line.replace(STAMP, "").trim()
    STAMP.findAll(line).map { LyricLine(it.groupValues[1].toInt() * 60 + it.groupValues[2].replace(':', '.').toDouble(), words) }.toList()
}.sortedBy { it.at }

/** Lunar's own way (llm-ytm/song_name.rs) to find a song's name in a video title. */
object SongName {
    private val noise = listOf("歌わせていただきました", "歌ってみました", "歌ってみた", "うたってみた", "歌いました", "弾き語り", "カバー", "official music video", "music video", "official video", "official", "covered by", "covered", "cover by", "cover", "オリジナルmv", "mv")
    private val feat = listOf("feat.", "feat", "ft.")
    private fun key(s: String) = s.filter { it.isLetterOrDigit() }.lowercase()
    private fun latin(c: Char?) = c != null && c.code < 128 && c.isLetterOrDigit()
    private fun find(text: String, word: String): Int {
        var i = text.indexOf(word)
        while (i >= 0) {
            val end = i + word.length
            if (!(latin(word.first()) && latin(text.getOrNull(i - 1))) && !(latin(word.last()) && latin(text.getOrNull(end)))) return i
            i = text.indexOf(word, i + 1)
        }
        return -1
    }
    fun of(title: String, artist: String): List<String> {
        var rest = title
        for (p in listOf("【】", "[]", "［］", "()", "（）", "《》", "〈〉")) rest = rest.replace(Regex("${Regex.escape(p.take(1))}.*?${Regex.escape(p.drop(1))}"), "/")
        val pieces = ArrayList<String>()
        for (p in listOf("「」", "『』")) rest = rest.replace(Regex("${p[0]}(.*?)${p[1]}")) { pieces += it.groupValues[1]; "/" }
        for (sep in listOf("／", "|", "｜", "＿", "_", "--", " - ", " – ", " — ", "\n")) rest = rest.replace(sep, "/")
        fun low(s: String) = s.map { if (it in 'A'..'Z') it + 32 else it }.joinToString("")
        for (w in noise) while (true) { val i = find(low(rest), w); if (i < 0) break; rest = rest.replaceRange(i, i + w.length, "/") }
        for (piece in rest.split('/')) pieces += piece.take(feat.map { find(low(piece), it) }.filter { it >= 0 }.minOrNull() ?: piece.length)
        val singer = key(artist); val seen = HashSet<String>()
        return pieces.map { p -> p.trim { it.isWhitespace() || it in "*＊-:：・~～" } }.filter { val k = key(it); k.isNotEmpty() && k !in singer && seen.add(k) }.take(3)
    }
}

/** LRCLIB, the current app's first source. What the user picks is kept on the phone. */
class LrcLib(private val kept: SharedPreferences, private val demo: (Track) -> Lyrics?) : LyricsSource {
    private val found = HashMap<String, Lyrics>()

    private fun get(path: String, vararg q: Pair<String, String>): Pair<Int, String> {
        val url = URL("https://lrclib.net/api/$path?" + q.joinToString("&") { (k, v) -> "$k=${URLEncoder.encode(v, "UTF-8")}" })
        val c = url.openConnection() as HttpURLConnection
        c.connectTimeout = 10_000; c.readTimeout = 10_000
        c.setRequestProperty("User-Agent", "lyrics-client/1.0") // Not the phone's model, which would go out otherwise.
        return try { val code = c.responseCode; code to if (code == 200) c.inputStream.bufferedReader().use { it.readText() } else "" } finally { c.disconnect() }
    }
    private fun lyrics(o: JSONObject): Lyrics? {
        val timed = if (o.isNull("syncedLyrics")) emptyList() else parseLrc(o.getString("syncedLyrics"))
        if (timed.isNotEmpty()) return Lyrics(timed, true)
        val plain = if (o.isNull("plainLyrics")) emptyList() else o.getString("plainLyrics").lines().map { it.trim() }.filter { it.isNotEmpty() }
        return if (plain.isEmpty()) null else Lyrics(plain.map { LyricLine(0.0, it) }, false)
    }

    override suspend fun find(t: Track, duration: Double): Lyrics {
        found[t.id]?.let { return it }
        kept.getString("lyrics:${t.id}", null)?.let { return read(it).also { l -> found[t.id] = l } }
        demo(t)?.let { return it }
        return withContext(Dispatchers.IO) {
            var best: Lyrics? = null
            val exact = listOfNotNull("track_name" to t.title, if (t.artist.isBlank()) null else "artist_name" to t.artist, if (duration > 0) "duration" to duration.toInt().toString() else null)
            val (code, body) = get("get", *exact.toTypedArray())
            if (code == 200) best = lyrics(JSONObject(body))
            if (best?.timed != true) {
                val (c2, list) = get("search", "q" to "${t.title} ${t.artist}".trim())
                // The one closest in length: another recording has other times.
                if (c2 == 200) JSONArray(list).let { a -> (0 until a.length()).map { a.getJSONObject(it) } }.sortedBy { abs(it.optDouble("duration", 0.0) - duration) }
                    .firstNotNullOfOrNull { o -> lyrics(o)?.takeIf { l -> l.timed && (duration <= 0 || abs(o.optDouble("duration", 0.0) - duration) <= LYRIC_SHIFT) } }?.let { best = it }
            }
            best ?: Lyrics(emptyList(), false)
        }.also { found[t.id] = it }
    }

    override suspend fun search(text: String, t: Track, duration: Double): Pair<String, List<RankedHit>> {
        val q = text.ifEmpty { SongName.of(t.title, t.artist).firstOrNull() ?: t.title.trim() }
        if (q.isEmpty()) return q to emptyList()
        return q to withContext(Dispatchers.IO) {
            val (code, body) = try { get("search", "q" to q) } catch (e: IOException) { throw IOException("歌詞の検索に接続できませんでした") }
            if (code == 429) throw IOException("検索が混み合っています。少し待ってからお試しください")
            if (code != 200) throw IOException("歌詞の検索に失敗しました: $code")
            val a = JSONArray(body)
            rankLyrics((0 until a.length()).mapNotNull { i -> val o = a.getJSONObject(i); lyrics(o)?.let { LyricHit(o.optString("trackName"), o.optString("artistName"), o.optDouble("duration", 0.0), it, "LRCLIB") } }, duration)
        }
    }

    override fun pick(t: Track, l: Lyrics) { found[t.id] = l; kept.edit().putString("lyrics:${t.id}", write(l)).apply() }

    private fun write(l: Lyrics) = JSONObject().put("timed", l.timed).put("lines", JSONArray(l.lines.map { JSONArray(listOf(it.at, it.text)) })).toString()
    private fun read(s: String) = JSONObject(s).let { o -> val a = o.getJSONArray("lines"); Lyrics(List(a.length()) { a.getJSONArray(it).let { p -> LyricLine(p.getDouble(0), p.getString(1)) } }, o.getBoolean("timed")) }
}
