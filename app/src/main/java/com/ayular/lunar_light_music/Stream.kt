package com.ayular.lunar_light_music

import android.content.Context
import android.net.Uri
import androidx.media3.common.C
import androidx.media3.database.StandaloneDatabaseProvider
import androidx.media3.datasource.BaseDataSource
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.TransferListener
import androidx.media3.datasource.cache.CacheDataSource
import androidx.media3.datasource.cache.CacheWriter
import androidx.media3.datasource.cache.CacheEvictor
import androidx.media3.datasource.cache.CacheSpan
import androidx.media3.datasource.cache.ContentMetadata
import androidx.media3.datasource.cache.SimpleCache
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.util.TreeSet
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import kotlin.math.min

/** How songs are fetched: set from the settings. */
class StreamWish(val aac: Boolean = false, val saver: Boolean = false)

/** Songs from YouTube Music, looked up when they are first read and kept on the phone. */
class Streams private constructor(private val app: Context, set: Settings) {
    @Volatile var wish = wishOf(set)
    /** Songs that were asked to stay; they need neither cache nor network. */
    @Volatile var saved: (String) -> File? = { null }
    private val evictor = Oldest(set.text("audioCacheMaxMb").toLong() shl 20) // from the start: the cache is trimmed while it is read in
    val cache = SimpleCache(File(app.cacheDir, "audio"), evictor, StandaloneDatabaseProvider(app))
    /** Each kept song goes on in the format it was begun with. */
    private val formats = app.getSharedPreferences("streams", Context.MODE_PRIVATE)
    private class Found(val url: String, val size: Long, val headers: Map<String, String>, val at: Long)
    private val found = ConcurrentHashMap<String, Found>()

    fun limit(mb: Long) { evictor.limit(cache, mb shl 20) }
    val bytes get() = cache.cacheSpace
    val songs get() = cache.keys.size
    fun clear() { for (k in cache.keys.toList()) runCatching { cache.removeResource(k) }; formats.edit().clear().apply() }

    private val asking = ConcurrentHashMap<String, Any>()
    /** One question for a song at a time: whoever comes later takes the same answer. */
    private fun look(id: String, fresh: Boolean): Found = synchronized(asking.getOrPut(id) { Any() }) { ask(id, fresh) }
    private fun ask(id: String, fresh: Boolean): Found {
        if (fresh) found.remove(id)
        found[id]?.let { if (System.currentTimeMillis() - it.at < 3 * 3600_000L) return it }
        if (offline(app)) throw IOException("通信がありません")
        val begun = cache.getCachedSpans(id).isNotEmpty()
        val how = formats.getString(id, null)?.takeIf { begun } ?: ((if (wish.aac) "a" else "") + if (wish.saver && metered(app)) "s" else "")
        val o = RustNet.now(app, "stream", JSONObject().put("id", id).put("aac", 'a' in how).put("saver", 's' in how).put("retry", fresh))
        if (!o.optBoolean("ok")) throw IOException(o.optString("error"))
        val h = o.optJSONObject("headers"); val size = if (o.isNull("size")) 0L else o.optLong("size")
        val before = if (begun) ContentMetadata.getContentLength(cache.getContentMetadata(id)) else -1L
        if (before > 0 && size > 0 && before != size) { cache.removeResource(id); throw IOException("曲の形式が変わりました。もう一度再生してください") }
        if (!begun) formats.edit().apply { if (formats.all.size > 3000) clear() }.putString(id, how).apply()
        return Found(o.getString("url"), size, h?.keys()?.asSequence()?.associateWith { h.getString(it) }.orEmpty(), System.currentTimeMillis()).also { found[id] = it }
    }

    /** Reads a song in pieces: YouTube slows down or refuses longer ones. */
    private inner class Pieces : BaseDataSource(true) {
        private var spec: DataSpec? = null; private var id = ""; private var at = 0L; private var end = 0L
        private var c: HttpURLConnection? = null; private var body: InputStream? = null; private var left = 0L; private var begun = false
        override fun getUri(): Uri? = spec?.uri
        override fun open(s: DataSpec): Long {
            transferInitializing(s); spec = s; id = s.uri.schemeSpecificPart; at = s.position; left = 0
            var f = look(id, false)
            if (f.size <= 0) f = Found(f.url, sizeOf(f), f.headers, f.at).also { found[id] = it }
            end = if (s.length == C.LENGTH_UNSET.toLong()) f.size else min(f.size, at + s.length)
            begun = true; transferStarted(s)
            return end - at
        }
        private fun connect(f: Found, range: String) = (URL(f.url).openConnection() as HttpURLConnection).apply { connectTimeout = 8_000; readTimeout = 10_000; for ((k, v) in f.headers) setRequestProperty(k, v); setRequestProperty("Range", range); setRequestProperty("Accept-Encoding", "identity") }
        private fun sizeOf(f: Found): Long { val h = connect(f, "bytes=0-1"); return try { h.getHeaderField("Content-Range")?.substringAfter('/')?.toLongOrNull() ?: throw IOException("曲の長さがわかりません") } finally { h.disconnect() } }
        private fun piece() {
            var tries = 0
            while (true) {
                val f = look(id, tries > 0); val to = min(at + PIECE, end)
                val h = connect(f, "bytes=$at-${to - 1}")
                val code = h.responseCode
                if (code == 206 || code == 200 && at == 0L) { c = h; body = h.inputStream; left = to - at; return }
                h.disconnect()
                // The address has run out: once more with a new one.
                if (++tries > 2) throw IOException("HTTP $code")
            }
        }
        override fun read(b: ByteArray, off: Int, n: Int): Int {
            if (n == 0) return 0
            if (at >= end) return C.RESULT_END_OF_INPUT
            if (left == 0L) piece()
            val r = body!!.read(b, off, min(n.toLong(), left).toInt())
            if (r < 0) throw IOException("途中で切れました")
            at += r; left -= r; if (left == 0L) body?.close() // read to its end, so the connection is used again
            bytesTransferred(r); return r
        }
        override fun close() { if (left > 0) c?.disconnect(); c = null; body = null; left = 0; if (begun) { begun = false; transferEnded() } }
    }

    private val songsOnly: CacheDataSource.Factory = CacheDataSource.Factory().setCache(cache).setUpstreamDataSourceFactory { Pieces() }.setCacheKeyFactory { it.uri.schemeSpecificPart }.setFlags(CacheDataSource.FLAG_IGNORE_CACHE_ON_ERROR)
    /** For a song that is to stay: what the cache has of it, and the rest from YouTube, without pushing other songs out of the cache. */
    fun forKeeping(): DataSource = CacheDataSource.Factory().setCache(cache).setUpstreamDataSourceFactory { Pieces() }.setCacheKeyFactory { it.uri.schemeSpecificPart }.setCacheWriteDataSinkFactory(null).createDataSource()
    /** The whole song can be heard without a connection. */
    fun here(id: String) = saved(id) != null || ContentMetadata.getContentLength(cache.getContentMetadata(id)).let { it > 0 && cache.isCached(id, 0, it) }
    /** Songs through the cache; files and samples as before. */
    val factory = DataSource.Factory { object : DataSource {
        private var now: DataSource? = null; private val listeners = ArrayList<TransferListener>()
        override fun addTransferListener(l: TransferListener) { listeners += l }
        override fun open(spec: DataSpec): Long { val own = if (spec.uri.scheme == SONG) saved(spec.uri.schemeSpecificPart) else null; val s = if (own == null) spec else spec.buildUpon().setUri(Uri.fromFile(own)).build()
            val d = if (s.uri.scheme == SONG) songsOnly.createDataSource() else DefaultDataSource.Factory(app).createDataSource(); listeners.forEach(d::addTransferListener); now = d; return d.open(s) }
        override fun read(b: ByteArray, off: Int, n: Int) = now!!.read(b, off, n)
        override fun getUri() = now?.uri
        override fun close() { now?.close(); now = null }
    } }

    private val ahead = Executors.newSingleThreadExecutor { Thread(it, "ahead").apply { priority = Thread.MIN_PRIORITY } }
    @Volatile private var writer: CacheWriter? = null
    /** Fetches the beginning of the song that comes next, so that it starts at once. */
    fun prepare(uri: Uri) {
        if (uri.scheme != SONG || here(uri.schemeSpecificPart)) return
        writer?.cancel()
        ahead.execute { runCatching { CacheWriter(songsOnly.createDataSource(), DataSpec(uri, 0, PIECE), null, null).also { writer = it }.cache() } }
    }

    companion object {
        private const val PIECE = 512L * 1024
        fun wishOf(s: Settings) = StreamWish(s.text("preferredCodec") == "aac", s.on("mobileDataSaver"))
        private var one: Streams? = null
        /** One for the whole app: two would fight over the same folder. */
        @Synchronized fun of(c: Context) = one ?: Streams(c.applicationContext, Settings(c.getSharedPreferences("lunar", Context.MODE_PRIVATE).getString("settings", null))).also { one = it }
    }
}

/** Drops what was not played for the longest time; its size can change while it is in use. */
private class Oldest(@Volatile private var max: Long) : CacheEvictor {
    private val spans = TreeSet<CacheSpan> { a, b -> a.lastTouchTimestamp.compareTo(b.lastTouchTimestamp).takeIf { it != 0 } ?: a.compareTo(b) }
    private var size = 0L
    @Synchronized private fun trim(c: androidx.media3.datasource.cache.Cache, more: Long) { while (size + more > max && spans.isNotEmpty()) c.removeSpan(spans.first()) }
    fun limit(c: androidx.media3.datasource.cache.Cache, bytes: Long) { max = bytes; synchronized(c) { trim(c, 0) } } // The cache locks itself first, then this: the other way round both could wait for each other.
    override fun requiresCacheSpanTouches() = true
    override fun onCacheInitialized() {}
    override fun onStartFile(cache: androidx.media3.datasource.cache.Cache, key: String, position: Long, length: Long) { if (length != C.LENGTH_UNSET.toLong()) trim(cache, length) }
    @Synchronized override fun onSpanAdded(cache: androidx.media3.datasource.cache.Cache, span: CacheSpan) { spans.add(span); size += span.length; trim(cache, 0) }
    @Synchronized override fun onSpanRemoved(cache: androidx.media3.datasource.cache.Cache, span: CacheSpan) { if (spans.remove(span)) size -= span.length }
    override fun onSpanTouched(cache: androidx.media3.datasource.cache.Cache, old: CacheSpan, new: CacheSpan) { onSpanRemoved(cache, old); onSpanAdded(cache, new) }
}
