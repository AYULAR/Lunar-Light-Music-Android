package com.ayular.lunar_light_music

import android.content.Context
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File
import java.io.IOException

private const val FROM = "https://github.com/AYULAR/Lunar-Light-Music-Android/releases/download/"
private fun answer(tag: String = "v9.9.9", url: String = FROM + "v9.9.9/L-android-arm64.apk") = JSONObject("""{"tag_name":"$tag","html_url":"https://github.com/AYULAR/Lunar-Light-Music-Android/releases/tag/$tag","assets":[{"name":"notes.txt","browser_download_url":"$url"},{"name":"L-android-arm64.apk","size":15611177,"digest":"sha256:AB12","browser_download_url":"$url"}]}""")

private class FakeHost(var newest: Release) : UpdateHost {
    override var here = 4002; override var metered = false; override var allowed = true
    var kept: File? = null; var offline = false; var gate: CompletableDeferred<Unit>? = null; val log = mutableListOf<String>()
    override suspend fun latest(): Release { log += "latest"; if (offline) throw IOException("通信できませんでした"); return newest }
    override suspend fun have(r: Release) = kept
    override suspend fun fetch(r: Release, onProgress: (Float) -> Unit): File { log += "fetch"; onProgress(.42f); gate?.await(); if (offline) throw IOException("通信できませんでした"); return File("x").also { kept = it } }
    override fun askToAllow() { log += "ask" }
    override suspend fun install(apk: File, code: Int) { log += "install $code" }
    override fun later(on: Boolean) { log += "later $on" }
    fun did(what: String) = log.count { it.startsWith(what) }
}

@RunWith(AndroidJUnit4::class)
@Config(sdk = [35])
class UpdateTest {
    private val app get() = ApplicationProvider.getApplicationContext<Context>()
    private val prefs get() = app.getSharedPreferences("updates-test", 0)
    private class Set(val u: Updates, val h: FakeHost, val told: MutableList<String>)
    private var clock = 1_000_000_000_000L
    /** Everything happens at once here, as nothing in it waits. */
    private fun make(set: Settings = Settings(), h: FakeHost = FakeHost(Release.of(answer(), FROM))): Set { val told = mutableListOf<String>()
        return Set(Updates(kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Dispatchers.Unconfined), h, set, prefs) { clock }.also { it.tell = { r -> told += r.version } }, h, told) }

    @Test fun readsTheRelease() {
        val r = Release.of(answer(), FROM); assertEquals("9.9.9", r.version); assertEquals(9_009_009, r.code); assertEquals(15611177, r.size); assertEquals("ab12", r.sha256)
        assertEquals(BuildConfig.VERSION_CODE, Release.codeOf(BuildConfig.VERSION_NAME)); assertEquals(0, Release.codeOf("nightly")); assertEquals(0, Release.codeOf("v1.2.3-beta"))
        assertEquals("from elsewhere", "", Release.of(answer(url = "https://example.com/L-android-arm64.apk"), FROM).apk)
        assertThrows(IOException::class.java) { Release.of(JSONObject("{}"), FROM) }
    }
    @Test fun fetchedThenInstalledByOneTap() { val s = make(); s.u.check(); assertEquals(Updates.State.Ready, s.u.state); assertEquals(1, s.h.did("fetch")); assertEquals("later true", s.h.log.last()); assertEquals(listOf("9.9.9"), s.told)
        s.u.update(); assertEquals(1, s.h.did("install 9009009")); assertEquals(Updates.State.Installing, s.u.state); s.u.ended(null); assertEquals("said no", Updates.State.Ready, s.u.state)
        s.u.check(); assertEquals("told of once a day", 1, s.told.size); clock += Updates.DAY; s.u.check(); assertEquals(2, s.told.size); assertEquals(1, s.h.did("fetch")) }
    @Test fun nothingNewer() { val s = make(h = FakeHost(Release.of(answer("v0.4.2"), FROM))); s.u.check(); assertEquals(Updates.State.None, s.u.state); assertNull(s.u.newer); assertEquals(0, s.h.did("fetch")); s.u.update(); assertEquals(0, s.h.did("install")); assertTrue(s.told.isEmpty()) }
    @Test fun mobileDataWaitsForTheTap() { val s = make(); s.h.metered = true; s.u.check(); assertEquals(Updates.State.Found, s.u.state); assertEquals(0, s.h.did("fetch")); assertTrue(s.u.costs); assertEquals(1, s.told.size)
        s.u.update(); assertEquals(1, s.h.did("fetch")); assertEquals(1, s.h.did("install")) }
    @Test fun switchedOff() { val s = make(Settings().apply { put("autoUpdate" to false, "updateNotify" to false) }); s.u.check(); assertEquals(Updates.State.Found, s.u.state); assertEquals(0, s.h.did("fetch")); assertEquals("later false", s.h.log.last()); assertTrue(s.told.isEmpty()) }
    @Test fun musicIsNotStoppedUnasked() { val s = make(); var kept = 0; s.u.before = { kept++; assertEquals("before it is handed over", 0, s.h.did("install")) }; s.u.playing = { true }; s.u.check(); s.u.update(); assertEquals("playing", s.u.ask); assertEquals(0, s.h.did("install")); assertEquals(0, kept); s.u.update(true); assertEquals("", s.u.ask); assertEquals(1, s.h.did("install")); assertEquals(1, kept) }
    @Test fun tapWhileItIsFetched() { val s = make(); val g = CompletableDeferred<Unit>(); s.h.gate = g; s.u.check(); assertEquals(Updates.State.Fetching, s.u.state); assertEquals(.42f, s.u.progress); s.u.update(); assertEquals(0, s.h.did("install")); g.complete(Unit); assertEquals(1, s.h.did("install")) }
    /** Android ends the app when its switch is turned on. */
    @Test fun goesOnAfterTheSwitch() { val a = make(); a.h.allowed = false; a.u.check(); assertEquals("later false", a.h.log.last()); a.u.update(); assertEquals("allow", a.u.ask); a.u.allow(); assertEquals("ask", a.h.log.last()); a.u.back(); assertEquals("still not allowed", 0, a.h.did("install"))
        val b = make(); b.h.kept = File("x"); b.u.check(); assertEquals(1, b.h.did("install")); assertTrue(b.told.isEmpty()); val c = make(); c.u.check(); assertEquals("only once", 0, c.h.did("install"))
        a.h.allowed = true; a.u.update(); a.u.ended(null); a.h.allowed = false; a.u.update(); a.u.allow(); clock += 3_600_000; a.h.allowed = true; a.u.back(); assertEquals("not an hour later", 1, a.h.did("install")) }
    @Test fun failures() { val s = make(); s.h.offline = true; s.u.check(); assertEquals(Updates.State.Failed, s.u.state); assertEquals("通信できませんでした", s.u.error); s.h.offline = false; s.u.check(true); assertEquals(Updates.State.Ready, s.u.state)
        s.h.offline = true; s.u.check(); assertEquals("what is there stays", Updates.State.Ready, s.u.state); s.h.offline = false
        s.u.update(); s.u.ended("入れられませんでした"); assertEquals(Updates.State.Failed, s.u.state); s.h.kept = null; s.u.update(); assertEquals("fetched anew", 2, s.h.did("fetch")); assertEquals(2, s.h.did("install")) }
    @Test fun looksAgainLater() { val s = make(); s.u.back(); assertEquals(0, s.h.did("latest")); s.u.check(); s.u.back(); assertEquals(1, s.h.did("latest")); clock += Updates.DAY; s.u.back(); assertEquals(2, s.h.did("latest")) }

    /** A real download from this computer: cut short, changed, or no app at all. */
    @Test fun onlyTheRightFile() {
        val body = ByteArray(300_000) { (it * 7).toByte() }; val sum = java.security.MessageDigest.getInstance("SHA-256").digest(body).joinToString("") { "%02x".format(it) }
        val door = java.net.ServerSocket(0, 5, java.net.InetAddress.getByName("127.0.0.1"))
        Thread { runCatching { while (true) door.accept().use { c -> val r = c.getInputStream().bufferedReader(); while (r.readLine().isNotEmpty()) {}; c.getOutputStream().run { write("HTTP/1.1 200 OK\r\nContent-Length: ${body.size}\r\nConnection: close\r\n\r\n".toByteArray()); write(body); flush() } } } }.apply { isDaemon = true; start() }
        val host = PhoneUpdates(app); val url = "http://127.0.0.1:${door.localPort}/a.apk"
        fun why(size: Long, sha: String) = runBlocking { runCatching { host.fetch(Release("9.9.9", 9_009_009, "", url, size, sha)) {} }.exceptionOrNull()!!.message!! }
        assertTrue(why(body.size.toLong(), "00") .contains("壊れています")); assertTrue(why(body.size + 5L, sum).contains("壊れています")); assertTrue(why(1000, sum).contains("壊れています")); assertTrue("no app", why(body.size.toLong(), sum).isNotEmpty()); assertTrue(why(0, sum).contains("確かめられません"))
        assertTrue("nothing is left", PhoneUpdates.dir(app).listFiles().orEmpty().isEmpty()); door.close()
    }
}

/** The notices of an update and its settings. */
@RunWith(AndroidJUnit4::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w411dp-h960dp-420dpi")
class UpdateShotTest : Shots() {
    private val prefs = ApplicationProvider.getApplicationContext<Context>().getSharedPreferences("updates-test", 0); private val clock = 1_000_000_000_000L
    private fun has(t: String) = rule.onAllNodes(hasText(t, substring = true)).fetchSemanticsNodes().isNotEmpty() || rule.onAllNodes(hasContentDescription(t)).fetchSemanticsNodes().isNotEmpty()
    private fun look(light: Boolean) { val c = if (light) "light" else "dark"; val s = Stage(rule, light = light, expanded = false); val h = FakeHost(Release("0.4.4", 4004, Release.LATEST, FROM, 15611177, "")).also { it.here = BuildConfig.VERSION_CODE.coerceAtMost(4003) }
        lateinit var u: Updates; val g = CompletableDeferred<Unit>()
        rule.runOnIdle { u = Updates(kotlinx.coroutines.MainScope(), h, s.settings, prefs) { clock }; s.m.updates = u; h.kept = File("x"); u.tell = { r -> s.m.showToast(ToastInfo("v${r.version} に更新できます", "設定からも更新できます", null, false, act = "更新") { s.m.dismissToast(); u.update() }) }; u.check() }
        s.settle(1200); assertTrue(has("v0.4.4 に更新できます")); s.shot("update-toast-$c")
        rule.runOnIdle { u.playing = { true } }; tap("更新"); s.settle(); assertTrue(has("更新すると再生が止まります")); s.shot("update-playing-$c"); tap("あとで"); s.settle(); assertEquals("", u.ask)
        rule.runOnIdle { h.allowed = false; u.update() }; s.settle(); s.shot("update-allow-$c"); tap("設定を開く"); s.settle(); assertEquals("ask", h.log.last())
        rule.runOnIdle { h.allowed = true; prefs.edit().clear().commit(); s.nav.open(Place("settings")) }; s.settle(1500); val i = SETTING_GROUPS.lastIndex
        rule.runOnIdle { s.nav.list("settings:").requestScrollToItem(i) }; s.settle(); tap(SETTING_GROUPS[i]); s.settle(600); rule.runOnIdle { s.nav.list("settings:").requestScrollToItem(i) }; s.settle(); assertTrue(has("ダウンロード済み")); s.shot("update-settings-$c")
        rule.runOnIdle { h.kept = null; h.gate = g; u.check(true) }; s.settle(); assertTrue(has("ダウンロード中 42%")); s.shot("update-fetching-$c"); rule.runOnIdle { g.complete(Unit) }; s.settle() }
    @Test fun seenDark() = look(false)
    @Test fun seenLight() = look(true)
}
