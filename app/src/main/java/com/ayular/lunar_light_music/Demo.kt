package com.ayular.lunar_light_music

import android.content.Context
import android.graphics.ImageDecoder
import android.net.Uri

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
