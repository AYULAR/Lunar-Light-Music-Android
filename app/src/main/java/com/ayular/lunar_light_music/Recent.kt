package com.ayular.lunar_light_music

import android.content.Context
import android.content.pm.PackageManager
import android.media.MediaDescription
import android.media.browse.MediaBrowser
import android.os.Bundle
import android.service.media.MediaBrowserService
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Tells Android which song was heard last, so that its media controls can go on with it after the app was closed or the
 * phone was restarted. Android asks for this without anybody using the app, so the player is not started here.
 */
class Recent : MediaBrowserService() {
    private val scope = MainScope()
    override fun onCreate() { super.onCreate(); sessionToken = NowPlaying.session(applicationContext).sessionToken }
    override fun onDestroy() { scope.cancel(); super.onDestroy() }

    /** Only Android itself is answered: what was heard is nobody else's business. */
    override fun onGetRoot(client: String, uid: Int, hints: Bundle?): BrowserRoot? {
        if (hints?.getBoolean(BrowserRoot.EXTRA_RECENT) != true || client != SYSTEM || packageManager.getPackagesForUid(uid)?.contains(client) != true) return null
        if (packageManager.checkSignatures("android", client) != PackageManager.SIGNATURE_MATCH || last(this) == null) return null
        return BrowserRoot(ROOT, Bundle().apply { putBoolean(BrowserRoot.EXTRA_RECENT, true) })
    }
    override fun onLoadChildren(parent: String, result: Result<List<MediaBrowser.MediaItem>>) {
        val t = if (parent == ROOT) last(this) else null
        if (t == null) { result.sendResult(emptyList()); return }
        result.detach()
        scope.launch {
            val pic = withTimeoutOrNull(4000) { if (Pictures.closed) Pictures.open(cacheDir); Covers().load(t)?.card }
            result.sendResult(listOf(MediaBrowser.MediaItem(MediaDescription.Builder().setMediaId(t.id).setTitle(t.title).setSubtitle(t.artist.ifEmpty { getString(R.string.app_name) }).setIconBitmap(pic?.let { shrink(it, 320, 320 * it.height / it.width) }).build(), MediaBrowser.MediaItem.FLAG_PLAYABLE)))
        }
    }

    companion object {
        private const val ROOT = "recent"; private const val SYSTEM = "com.android.systemui"
        /** The song the app would open with; none when it is set not to. */
        fun last(c: Context): Track? {
            val p = c.getSharedPreferences("lunar", Context.MODE_PRIVATE)
            if (!Settings(p.getString("settings", null)).on("resumePlayback")) return null
            return p.getString("lastInfo", null)?.let { runCatching { trackOf(org.json.JSONObject(it)) }.getOrNull() }?.takeIf { it.id.isNotEmpty() && it.title.isNotEmpty() }
        }
    }
}
