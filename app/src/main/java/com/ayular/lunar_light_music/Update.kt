package com.ayular.lunar_light_music

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.content.pm.PackageInfo
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

/** A version that was published. `sha256`: of the APK, as GitHub counted it. */
class Release(val version: String, val code: Int, val page: String, val apk: String, val size: Long, val sha256: String) {
    companion object {
        private const val REPO = "https://github.com/AYULAR/Lunar-Light-Music-Android/releases/"
        const val LATEST = REPO + "latest"
        /** As versionCode in build.gradle.kts; 0 for a name that is none. */
        fun codeOf(version: String) = Regex("v?(\\d{1,3})\\.(\\d{1,3})\\.(\\d{1,3})").matchEntire(version)?.groupValues?.drop(1)?.map { it.toInt() }?.let { (a, b, c) -> a * 1_000_000 + b * 1000 + c } ?: 0
        /** From GitHub's answer. `from`: the APK is taken from nowhere else. */
        fun of(o: JSONObject, from: String = BuildConfig.UPDATE_FROM): Release {
            val tag = o.optString("tag_name"); val code = codeOf(tag); if (code == 0) throw IOException("公開された版を読み取れません")
            val a = o.optJSONArray("assets").let { l -> List(l?.length() ?: 0) { l!!.getJSONObject(it) } }.firstOrNull { it.optString("name").endsWith("-android-arm64.apk") && it.optString("browser_download_url").startsWith(from) }
            return Release(tag.removePrefix("v"), code, o.optString("html_url").takeIf { it.startsWith(REPO) } ?: LATEST, a?.optString("browser_download_url").orEmpty(), a?.optLong("size") ?: 0, a?.optString("digest").orEmpty().removePrefix("sha256:").lowercase())
        }
    }
}

fun megas(bytes: Long) = "${Math.round(bytes / 1048576.0)}MB"

/** What an update needs of the phone. */
interface UpdateHost {
    /** This app's own versionCode. */
    val here: Int
    val metered: Boolean
    /** The user lets this app install apps. */
    val allowed: Boolean
    suspend fun latest(): Release
    /** The APK, when it was fetched before. */
    suspend fun have(r: Release): File?
    /** Fetches the APK and answers only with one that is what it should be. */
    suspend fun fetch(r: Release, onProgress: (Float) -> Unit): File
    /** Opens Android's switch for `allowed`. */
    fun askToAllow()
    suspend fun install(apk: File, code: Int)
    /** Installs by itself once the phone rests and the app is not used; or not any more. */
    fun later(on: Boolean)
}

/** Finds a newer version, fetches it and has it installed. */
class Updates(private val scope: CoroutineScope, private val host: UpdateHost, private val set: Settings, private val prefs: SharedPreferences, private val now: () -> Long = System::currentTimeMillis) {
    enum class State { Unknown, Checking, None, Found, Fetching, Ready, Installing, Failed }
    var state by mutableStateOf(State.Unknown); private set
    var release by mutableStateOf<Release?>(null); private set
    var progress by mutableStateOf(0f); private set
    var error by mutableStateOf(""); private set
    /** What the user has to know before it goes on: "allow", "playing" or nothing. */
    var ask by mutableStateOf("")
    var playing: () -> Boolean = { false }
    /** The last moment before this app is ended. */
    var before: () -> Unit = {}
    /** Tells of a newer version. */
    var tell: (Release) -> Unit = {}
    private var apk: File? = null
    /** The user has asked for it, and it goes on by itself after it was fetched. */
    private var wanted = false
    private var checked = 0L

    val newer get() = release?.takeIf { it.code > host.here && it.apk.isNotEmpty() }
    /** It would be fetched on a connection that may cost money. */
    val costs get() = apk == null && host.metered

    /** `byHand`: from the settings. */
    fun check(byHand: Boolean = false) {
        if (state == State.Checking || state == State.Fetching || state == State.Installing) return
        val before = state; checked = now(); state = State.Checking
        scope.launch {
            val r = try { host.latest() } catch (e: IOException) { if (byHand || before == State.Unknown || before == State.Failed) fail(e) else state = before; return@launch }
            release = r; apk = if (newer == null) null else host.have(r)
            if (newer == null) { state = State.None; host.later(false); return@launch }
            state = if (apk != null) State.Ready else State.Found
            if (goOn()) return@launch
            if (apk == null && set.on("autoUpdate") && !host.metered && !fetch(r)) return@launch
            settle()
            // The same version is told of once a day.
            if (!byHand && state != State.Installing && set.on("updateNotify") && !(prefs.getInt("updateTold", 0) == r.code && now() - prefs.getLong("updateToldAt", 0) in 0 until DAY)) { prefs.edit().putInt("updateTold", r.code).putLong("updateToldAt", now()).apply(); tell(r) }
        }
    }

    /** The app is on screen again. */
    fun back() {
        if (state == State.Installing) state = State.Ready // Android's question was left without an answer.
        if (goOn()) return
        if (set.on("autoCheckUpdates") && checked != 0L && now() - checked !in 0 until DAY / 2) check()
    }

    /** The user wants it now. `sure`: also when that stops the music. */
    fun update(sure: Boolean = false) {
        val r = newer ?: return; ask = ""
        when {
            state == State.Fetching -> wanted = true
            state != State.Found && state != State.Ready && state != State.Failed -> return
            !host.allowed -> ask = "allow"
            apk == null -> { wanted = true; scope.launch { fetch(r) } }
            playing() && !sure -> ask = "playing"
            else -> { state = State.Installing; before(); host.later(false); scope.launch { try { host.install(apk!!, r.code) } catch (e: IOException) { apk = null; fail(e) } } }
        }
    }

    /** To Android's switch. Turning it on may end this app, so what was wanted is written down. */
    fun allow() { ask = ""; prefs.edit().putInt("updateAsked", newer?.code ?: return).putLong("updateAskedAt", now()).commit(); host.askToAllow() }

    /** Back from Android's switch: on with what was wanted. */
    private fun goOn(): Boolean {
        if (!prefs.contains("updateAsked") || state != State.Found && state != State.Ready) return false
        if (prefs.getInt("updateAsked", 0) != newer?.code || now() - prefs.getLong("updateAskedAt", 0) !in 0 until 600_000L) { prefs.edit().remove("updateAsked").apply(); return false }
        if (!host.allowed) return false
        prefs.edit().remove("updateAsked").apply(); update(); return true
    }

    private suspend fun fetch(r: Release): Boolean {
        state = State.Fetching; progress = 0f
        try { apk = host.fetch(r) { progress = it } } catch (e: IOException) { wanted = false; fail(e); return false }
        state = State.Ready
        if (wanted) { wanted = false; update() }
        return true
    }
    private fun fail(e: IOException) { error = e.message.orEmpty(); state = State.Failed }
    /** Whether it may be installed by itself can have changed. */
    fun settle() = host.later(set.on("autoUpdate") && state == State.Ready && host.allowed)
    /** Android has not installed it. `why`: nothing when the user said no. */
    fun ended(why: String?) { if (why == null) { state = State.Ready; settle() } else { apk = null; fail(IOException(why)) } }

    companion object { const val DAY = 86_400_000L }
}

/** The phone itself. */
class PhoneUpdates(private val app: Context) : UpdateHost {
    private val prefs = app.getSharedPreferences("lunar", Context.MODE_PRIVATE)
    override val here = BuildConfig.VERSION_CODE
    override val metered get() = metered(app)
    override val allowed get() = app.packageManager.canRequestPackageInstalls()

    private fun open(url: String) = (URL(url).openConnection() as HttpURLConnection).apply {
        connectTimeout = 15_000; readTimeout = 20_000; setRequestProperty("User-Agent", "Lunar-Light-Music")
        if (responseCode != 200) { val code = responseCode; disconnect(); throw IOException("GitHubにつながりません（$code）") }
    }
    /** Whatever goes wrong is told in the app's own words. */
    private suspend fun <T> online(f: suspend CoroutineScope.() -> T): T = withContext(Dispatchers.IO) { try { f() } catch (e: Said) { throw e } catch (e: IOException) { android.util.Log.w(TAG, e); throw Said("通信できませんでした") } catch (e: org.json.JSONException) { throw Said("公開された版を読み取れません") } }

    override suspend fun latest() = online {
        val c = open(BuildConfig.UPDATE_FEED)
        try { Release.of(JSONObject(c.inputStream.use { it.readBytes() }.decodeToString())) } finally { c.disconnect() }
    }

    override suspend fun have(r: Release) = withContext(Dispatchers.IO) { file(app, r.code).takeIf { it.exists() && fault(app, it, r.code) == null } }

    override suspend fun fetch(r: Release, onProgress: (Float) -> Unit): File = online {
        if (r.size !in 1..MOST) throw Said("公開されたファイルを確かめられません")
        val f = file(app, r.code); f.parentFile!!.let { it.deleteRecursively(); it.mkdirs() }
        if (f.parentFile!!.usableSpace < r.size * 4) throw Said("スマホの空き容量が足りません")
        val part = File(f.path + ".part"); val sum = MessageDigest.getInstance("SHA-256"); var got = 0L
        val c = open(r.apk)
        try { c.inputStream.use { i -> part.outputStream().use { o ->
            val b = ByteArray(1 shl 16); var told = 0
            while (true) { ensureActive(); val n = i.read(b); if (n < 0) break; got += n; if (got > r.size) break; o.write(b, 0, n); sum.update(b, 0, n); (got * 100 / r.size).toInt().let { if (it != told) { told = it; onProgress(it / 100f) } } }
        } } } finally { c.disconnect() }
        val hash = sum.digest().joinToString("") { "%02x".format(it) }
        val why = if (got != r.size || r.sha256.isNotEmpty() && hash != r.sha256) "ダウンロードしたファイルが壊れています" else fault(app, part, r.code)
        if (why != null || !part.renameTo(f)) { part.delete(); throw Said(why ?: "保存できませんでした") }
        f
    }

    override fun askToAllow() { runCatching { app.startActivity(Intent(ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${app.packageName}")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) } }

    override suspend fun install(apk: File, code: Int) = withContext(Dispatchers.IO) { try { install(app, apk, code, false) } catch (e: Said) { throw e } catch (e: IOException) { android.util.Log.w(TAG, e); throw Said("入れられませんでした") } }

    override fun later(on: Boolean) {
        val jobs = app.getSystemService(JobScheduler::class.java)
        // Before Android 12 every update is asked about. The same when Android has once asked about this one.
        if (!on || Build.VERSION.SDK_INT < 31 || prefs.getInt("updateLoud", 0).let { it != 0 && file(app, it).exists() }) jobs.cancel(UpdateJob.JOB)
        else if (jobs.getPendingJob(UpdateJob.JOB) == null) jobs.schedule(JobInfo.Builder(UpdateJob.JOB, ComponentName(app, UpdateJob::class.java)).setRequiresDeviceIdle(true).build())
    }

    private class Said(why: String) : IOException(why)

    companion object {
        const val TAG = "update"; private const val MOST = 200L shl 20
        fun dir(c: Context) = File(c.cacheDir, "update")
        fun file(c: Context, code: Int) = File(dir(c), "$code.apk")

        private fun signers(p: PackageInfo?): Set<String> = p?.signingInfo?.let { s -> if (s.hasMultipleSigners()) s.apkContentsSigners else s.apkContentsSigners?.take(1)?.toTypedArray() }.orEmpty().mapTo(HashSet()) { it.toCharsString() }
        /** Why this APK is not the version that was asked for of this very app, from the same hands. Android looks at the signature once more. */
        fun fault(c: Context, apk: File, code: Int): String? {
            val pm = c.packageManager
            val p = pm.getPackageArchiveInfo(apk.path, PackageManager.GET_SIGNING_CERTIFICATES) ?: return "ダウンロードしたファイルが壊れています"
            if (p.packageName != c.packageName) return "別のアプリのファイルです"
            if (p.longVersionCode != code.toLong() || code <= BuildConfig.VERSION_CODE) return "ファイルの版が違います"
            val own = signers(pm.getPackageInfo(c.packageName, PackageManager.GET_SIGNING_CERTIFICATES))
            return if (own.isEmpty() || signers(p) != own) "署名がこのアプリと違うため、使いません" else null
        }

        /** Hands the APK to Android, which ends this app when it is done. `quiet`: nobody is there to answer a question. */
        fun install(c: Context, apk: File, code: Int, quiet: Boolean) {
            fault(c, apk, code)?.let { throw Said(it) }
            val all = c.packageManager.packageInstaller
            all.mySessions.forEach { runCatching { all.abandonSession(it.sessionId) } }
            val id = all.createSession(PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
                setAppPackageName(c.packageName); setSize(apk.length())
                if (Build.VERSION.SDK_INT >= 31) setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
            })
            try { all.openSession(id).use { s ->
                s.openWrite("lunar", 0, apk.length()).use { o -> apk.inputStream().use { it.copyTo(o) }; s.fsync(o) }
                c.getSharedPreferences("lunar", Context.MODE_PRIVATE).edit().putInt("updateGoing", code).commit()
                val answer = Intent(c, UpdateAnswer::class.java).setAction(UpdateAnswer.ANSWER).putExtra("quiet", quiet).putExtra("code", code)
                s.commit(PendingIntent.getBroadcast(c, id, answer, PendingIntent.FLAG_UPDATE_CURRENT or if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0).intentSender)
            } } catch (e: Exception) { runCatching { all.abandonSession(id) }; throw e as? IOException ?: IOException(e) }
        }
    }
}

/** What Android says to an update, and the first moment of the new version. */
class UpdateAnswer : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        val prefs = c.getSharedPreferences("lunar", Context.MODE_PRIVATE)
        if (i.action == Intent.ACTION_MY_PACKAGE_REPLACED) {
            PhoneUpdates.dir(c).deleteRecursively()
            val ours = prefs.getInt("updateGoing", 0) == BuildConfig.VERSION_CODE; prefs.edit().remove("updateGoing").remove("updateLoud").apply()
            if (ours && Settings(prefs.getString("settings", null)).on("updateNotify")) tell(c)
            return
        }
        if (i.action != ANSWER) return
        val quiet = i.getBooleanExtra("quiet", false); val updates = Core.now?.model?.updates
        when (val s = i.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_SUCCESS -> {}
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                @Suppress("DEPRECATION") val question = i.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)
                if (!quiet && question != null && runCatching { c.startActivity(question.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }.isSuccess) return
                // Not now: it waits for the user to ask for it.
                prefs.edit().putInt("updateLoud", i.getIntExtra("code", 0)).apply()
                runCatching { c.packageManager.packageInstaller.abandonSession(i.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1)) }
                updates?.ended(null)
            }
            else -> {
                android.util.Log.w(PhoneUpdates.TAG, "status $s: ${i.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)}")
                // The same failure is not run into every night.
                if (quiet) prefs.edit().putInt("updateLoud", i.getIntExtra("code", 0)).apply()
                updates?.ended(when (s) {
                    PackageInstaller.STATUS_FAILURE_ABORTED -> null
                    PackageInstaller.STATUS_FAILURE_STORAGE -> "スマホの空き容量が足りません"
                    PackageInstaller.STATUS_FAILURE_BLOCKED -> "スマホの設定で止められました"
                    PackageInstaller.STATUS_FAILURE_CONFLICT, PackageInstaller.STATUS_FAILURE_INCOMPATIBLE -> "このスマホには入れられません"
                    else -> "入れられませんでした"
                })
            }
        }
    }

    private fun tell(c: Context) {
        val notes = c.getSystemService(NotificationManager::class.java)
        notes.createNotificationChannel(NotificationChannel(CHANNEL, "アプリの更新", NotificationManager.IMPORTANCE_LOW).apply { setShowBadge(false) })
        notes.notify(NOTE, Notification.Builder(c, CHANNEL).setSmallIcon(R.drawable.ic_stat_lunar).setContentTitle("v${BuildConfig.VERSION_NAME} に更新しました").setContentText("押すと開きます").setAutoCancel(true)
            .setContentIntent(PendingIntent.getActivity(c, 0, Intent(c, MainActivity::class.java).setFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)).build())
    }
    companion object { const val ANSWER = "com.ayular.lunar_light_music.UPDATE"; private const val CHANNEL = "updates"; const val NOTE = 4104 }
}

/** Installs what was fetched while the phone rests, unless music plays or the app is in use. */
class UpdateJob : JobService() {
    override fun onStartJob(p: JobParameters): Boolean {
        val core = Core.now
        if (core != null && (core.model.visible || core.model.playing || core.model.saves?.running == true)) { jobFinished(p, true); return true }
        val f = PhoneUpdates.dir(this).listFiles()?.filter { it.extension == "apk" }?.maxByOrNull { it.nameWithoutExtension.toIntOrNull() ?: 0 }; val code = f?.nameWithoutExtension?.toIntOrNull()
        if (code == null || !packageManager.canRequestPackageInstalls() || !Settings(getSharedPreferences("lunar", MODE_PRIVATE).getString("settings", null)).on("autoUpdate")) return false
        core?.remember()
        Thread({ runCatching { PhoneUpdates.install(this, f, code, true) }.onFailure { android.util.Log.w(PhoneUpdates.TAG, it) }; jobFinished(p, false) }, "update").start()
        return true
    }
    override fun onStopJob(p: JobParameters) = false
    companion object { const val JOB = 4103 }
}
