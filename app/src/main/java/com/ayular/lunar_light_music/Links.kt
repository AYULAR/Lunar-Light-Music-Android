package com.ayular.lunar_light_music

/** What a link to YouTube or YouTube Music leads to: a "song", "playlist", "album" or "artist". */
data class Link(val kind: String, val id: String, val list: String = "") {
    companion object {
        private val url = Regex("""https?://(?:[a-z]+\.)?(youtube\.com|youtu\.be)/([^\s"'<>]*)""", RegexOption.IGNORE_CASE)
        private val video = Regex("[A-Za-z0-9_-]{11}"); private val other = Regex("[A-Za-z0-9_-]{2,128}")

        /** The first such link in a shared text. */
        fun find(text: String): Link? = url.findAll(text).firstNotNullOfOrNull { m ->
            val rest = m.groupValues[2].substringBefore('#'); val path = rest.substringBefore('?').trim('/').split('/')
            val asks = rest.substringAfter('?', "").split('&').associate { it.substringBefore('=') to it.substringAfter('=', "") }
            val list = asks["list"].orEmpty().takeIf(other::matches).orEmpty()
            val id = when { m.groupValues[1].equals("youtu.be", true) -> path[0]; path[0] == "watch" -> asks["v"].orEmpty(); path[0] in setOf("shorts", "live", "embed", "v") -> path.getOrElse(1) { "" }; else -> "" }
            val page = if (path[0] == "browse" || path[0] == "channel") path.getOrElse(1) { "" }.takeIf(other::matches).orEmpty() else ""
            when {
                video.matches(id) -> Link("song", id, list)
                path[0] == "playlist" && list.isNotEmpty() -> Link("playlist", list)
                page.startsWith("UC") -> Link("artist", page)
                page.startsWith("MPRE") -> Link("album", page)
                page.startsWith("VL") -> Link("playlist", page)
                else -> null
            }
        }
    }
}
