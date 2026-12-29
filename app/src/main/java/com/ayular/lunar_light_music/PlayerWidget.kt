package com.ayular.lunar_light_music

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.os.Build
import android.os.Bundle
import android.util.SizeF
import android.view.View
import android.widget.RemoteViews
import androidx.compose.runtime.snapshotFlow
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import java.io.File
import kotlin.math.roundToInt

/**
 * The song on the home screen. It is only drawn when the song changes or starts and stops; there is no clock behind it,
 * and nothing at all is done while no widget has been placed.
 */
class PlayerWidget : AppWidgetProvider() {
    override fun onUpdate(c: Context, mgr: AppWidgetManager, ids: IntArray) {
        val now = one
        if (now != null) { now.placed = true; now.again(); return }
        // The app is not running: the song of last time.
        val late = goAsync(); val app = c.applicationContext
        CoroutineScope(Dispatchers.Default).launch { try { push(app, last(app)) } finally { late.finish() } }
    }
    override fun onAppWidgetOptionsChanged(c: Context, mgr: AppWidgetManager, id: Int, o: Bundle) { if (Build.VERSION.SDK_INT < 31) onUpdate(c, mgr, intArrayOf(id)) }
    override fun onDisabled(c: Context) { one?.placed = false; art(c).delete() }

    data class Face(val title: String, val artist: String, val going: Boolean, val art: Bitmap?)

    /** Follows the player as long as the app runs. */
    class Follower(private val app: Context, private val core: Core) {
        private val m = core.model
        var placed = AppWidgetManager.getInstance(app).getAppWidgetIds(ComponentName(app, PlayerWidget::class.java)).isNotEmpty()
        private data class Seen(val track: Track?, val going: Boolean, val cover: Cover?)
        private var kept: Cover? = null; private var picture: Bitmap? = null
        private fun seen() = Seen(m.track, m.far == null && (m.playing || m.reallyPlaying), m.cover)
        init { one = this; core.scope.launch { snapshotFlow { seen() }.collectLatest { if (placed) { delay(120); draw(it) } } } }
        fun again() { core.scope.launch { draw(seen()) } }
        private suspend fun draw(s: Seen) {
            val t = s.track ?: return push(app, last(app))
            if (s.cover !== kept || picture == null && s.cover != null) {
                val p = withContext(Dispatchers.Default) { s.cover?.soft?.let(::fitted) }
                kept = s.cover; picture = p
                withContext(Dispatchers.IO) { if (p == null) art(app).delete() else save(app, p) }
            }
            push(app, Face(t.title, t.artist, s.going, picture))
        }
    }

    companion object {
        @Volatile var one: Follower? = null; private set
        private fun art(c: Context) = File(c.filesDir, "widget.jpg")
        private fun save(c: Context, p: Bitmap) { runCatching { val part = File(c.filesDir, "widget.part"); part.outputStream().use { p.compress(Bitmap.CompressFormat.JPEG, 90, it) }; part.renameTo(art(c)) } }

        /** As large as a widget gets, and no higher than 16:9: from a higher cover rather the upper part, where faces are. */
        fun fitted(b: Bitmap): Bitmap {
            val h = minOf(b.height, (b.width * 9 / 16f).roundToInt()); val cut = Bitmap.createBitmap(b, 0, ((b.height - h) * .35f).roundToInt(), b.width, h)
            val w = minOf(960, b.width); val out = shrink(cut, w, (h * w / b.width.toFloat()).roundToInt().coerceAtLeast(1))
            return if (out.config == Bitmap.Config.ARGB_8888 || out.config == null) out else out.copy(Bitmap.Config.ARGB_8888, false)
        }

        private suspend fun last(c: Context): Face {
            val t = c.getSharedPreferences("lunar", Context.MODE_PRIVATE).getString("lastInfo", null)?.let { runCatching { trackOf(org.json.JSONObject(it)) }.getOrNull() } ?: return Face("", "", false, null)
            val pic = withContext(Dispatchers.IO) { art(c).takeIf { it.exists() }?.let { BitmapFactory.decodeFile(it.path) } }
                ?: withTimeoutOrNull(7000) { Pictures.open(c.cacheDir); Covers().load(t)?.soft?.let(::fitted)?.also { save(c, it) } }
            return Face(t.title, t.artist, false, pic)
        }

        private fun push(c: Context, f: Face) {
            val mgr = AppWidgetManager.getInstance(c); val ids = mgr.getAppWidgetIds(ComponentName(c, PlayerWidget::class.java))
            if (ids.isEmpty()) return
            if (Build.VERSION.SDK_INT >= 31) mgr.updateAppWidget(ids, RemoteViews(SIZES.associate { (w, h) -> SizeF(w, h) to views(c, f, w, h) }))
            else for (id in ids) { val o = mgr.getAppWidgetOptions(id); mgr.updateAppWidget(id, views(c, f, o.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, 250).toFloat(), o.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, 110).toFloat())) }
        }

        /** The home screen itself takes the largest of these that fits. */
        private val SIZES = listOf(100f to 40f, 240f to 40f, 100f to 104f, 240f to 104f)

        fun views(c: Context, f: Face, w: Float, h: Float) = RemoteViews(c.packageName, if (h >= 104) R.layout.widget_tall else R.layout.widget_flat).apply {
            setTextViewText(R.id.title, f.title.ifEmpty { c.getString(R.string.app_name) }); setTextViewText(R.id.artist, f.artist)
            setViewVisibility(R.id.artist, if (f.artist.isEmpty()) View.GONE else View.VISIBLE)
            if (f.art != null) setImageViewBitmap(R.id.art, f.art) else setImageViewResource(R.id.art, R.drawable.widget_empty)
            setImageViewResource(R.id.toggle, if (f.going) R.drawable.widget_pause else R.drawable.widget_play)
            setContentDescription(R.id.toggle, if (f.going) "一時停止" else "再生")
            val wide = if (w >= 240) View.VISIBLE else View.GONE; setViewVisibility(R.id.prev, wide); setViewVisibility(R.id.next, wide)
            fun act(id: Int, what: String, code: Int) = setOnClickPendingIntent(id, PendingIntent.getForegroundService(c, code, Intent(c, PlayService::class.java).setAction(what).putExtra(PlayService.WIDGET, true), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE))
            act(R.id.prev, NowPlaying.PREV, 11); act(R.id.toggle, NowPlaying.TOGGLE, 12); act(R.id.next, NowPlaying.NEXT, 13)
            setOnClickPendingIntent(android.R.id.background, PendingIntent.getActivity(c, 10, Intent(c, MainActivity::class.java).setFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE))
        }
    }
}
