//! Lunar's connection to YouTube Music for the Kotlin app: one entry point that takes a
//! command with JSON arguments and answers in JSON, as Lunar's own commands do.

mod home_feed;
#[cfg(target_os = "android")]
mod jni_api;
mod local;
mod opus_api;
mod lounge;
mod remote;
mod lyrics_cache;
mod state;
mod stats_session;

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::future::join_all;
use llm_api::lastfm::LastfmController;
use llm_core::{
    is_valid_video_id, AppSettings, AudioSourceResolver, RepeatMode, SearchFilter, SearchGroups, StatsRange, StreamQuality,
    Track,
};
use llm_storage::playback_state::MAX_SAVED_QUEUE_ITEMS;
use llm_storage::{
    is_local_list, AppSecrets, AuthProvider, AuthStore, HomeCacheStore, LocalLists,
    PlaybackStateStore, SavedPlaybackState, SqliteStore,
};
use llm_ytm::cookies::{
    bare_playlist_id, fetch_up_next_public, AuthenticatedYtmClient, CookieJar, YtmHistorySyncer,
    YtmPlaylistTrack,
};
use llm_ytm::guest::GuestContinuation;
use llm_ytm::sponsorblock::SponsorBlockClient;
use llm_ytm::{LyricsWanted, RustyPipeResolver, YtmClient};
use serde_json::{json, Value};
use stats_session::{ListenSessionTracker, SessionAction};
use tokio::runtime::Runtime;
use tokio::task::JoinHandle;

use state::*;

const LOGIN_NEEDED: &str = "ログインが必要です";
const SEARCH_KEEP: usize = 48;
const SEARCH_TTL: Duration = Duration::from_secs(300);
const PAGE_TTL: Duration = Duration::from_secs(60);
const HISTORY_PAGES: usize = 2;

#[derive(Default)]
struct Inner {
    client: Option<AuthenticatedYtmClient>,
    account: Option<String>,
    home_next: Option<String>,
    home_guest_next: Option<GuestContinuation>,
    liked: HashSet<String>,
    /// Counts likes given or taken here, so that an older answer doesn't undo one.
    like_edits: u64,
    /// Library and history for a short while.
    pages: HashMap<&'static str, (Instant, Value)>,
    searches: Vec<(String, Instant, Value)>,
    /// The rest of the last search, still being fetched.
    search_rest: Option<(String, JoinHandle<Value>)>,
}

struct Listening {
    stats: ListenSessionTracker,
    account: YtmHistorySyncer,
    skips: SponsorBlockClient,
    lastfm: LastfmController,
    /// Last.fm's keys as last read.
    lastfm_keys: Option<AppSettings>,
    last: Instant,
}

pub struct Lunar {
    rt: Runtime,
    ytm: YtmClient,
    resolver: RustyPipeResolver,
    auth: AuthStore,
    home: HomeCacheStore,
    db: Option<SqliteStore>,
    /// The playlists that are only on this phone.
    own_lists: Option<LocalLists>,
    lyrics: lyrics_cache::LyricsCache,
    playback: PlaybackStateStore,
    lastfm_name: PathBuf,
    listening: Mutex<Listening>,
    remote: remote::Remote,
    lounge: lounge::Lounge,
    inner: Mutex<Inner>,
}

fn fail(e: impl ToString) -> Value {
    json!({ "ok": false, "error": e.to_string() })
}
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn video_ids(a: &Value) -> Vec<String> {
    let all = a["videoIds"].as_array().into_iter().flatten();
    all.filter_map(|v| v.as_str()).filter(|v| is_valid_video_id(v)).map(String::from).collect()
}
fn page(p: Value) -> Value {
    json!({ "ok": true, "page": p })
}
/// The item, marked with the list it belongs to.
fn listed(t: &Track, list: &str) -> Value {
    let mut v = track_to_js_item(t);
    v["playlistId"] = json!(list);
    v
}
fn songs(p: &[Track]) -> Vec<Value> {
    p.iter().map(track_to_js_item).collect()
}
fn playlist_items(tracks: &[YtmPlaylistTrack], bare: &str) -> Vec<Value> {
    let item = |t: &YtmPlaylistTrack| {
        let mut v = listed(&t.track, bare);
        v["setVideoId"] = json!(t.set_video_id);
        v
    };
    tracks.iter().map(item).collect()
}
fn playlist_secs(tracks: &[YtmPlaylistTrack]) -> u64 {
    tracks.iter().filter_map(|t| t.track.duration_secs).sum()
}
fn playlist_subtitle(base: &str, count: usize, secs: u64) -> String {
    let mut parts = Vec::new();
    if !base.is_empty() {
        parts.push(base.to_string());
    }
    parts.push(format!("{count}曲"));
    if secs > 0 {
        parts.push(fmt_duration(Some(secs)));
    }
    parts.join(" • ")
}
fn search_json(g: &SearchGroups) -> Value {
    let videos: Vec<Value> = g
        .videos
        .iter()
        .map(|t| {
            let mut v = track_to_js_item(t);
            v["kind"] = json!("video");
            v
        })
        .collect();
    json!({
        "ok": true,
        "songs": songs(&g.songs),
        "videos": videos,
        "albums": g.albums.iter().map(album_to_js_item).collect::<Vec<_>>(),
        "artists": g.artists.iter().map(artist_to_js_item).collect::<Vec<_>>(),
        "playlists": g.playlists.iter().map(playlist_to_js_item).collect::<Vec<_>>(),
    })
}
fn lyrics_json(d: &llm_core::LyricsData) -> Value {
    if d.synced.is_empty() {
        return json!({ "ok": true, "lines": d.plain, "source": d.source });
    }
    let synced: Vec<Value> = d
        .synced
        .iter()
        .map(|l| json!({ "t": l.time_secs, "text": l.text }))
        .collect();
    json!({ "ok": true, "synced": synced, "source": d.source,
        "lines": d.synced.iter().map(|l| &l.text).collect::<Vec<_>>() })
}

impl Lunar {
    /// Everything is kept below these two folders.
    pub fn open(files: &Path, cache: &Path) -> Result<Arc<Self>, String> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("lunar-net")
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        std::fs::create_dir_all(files).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(cache).map_err(|e| e.to_string())?;
        let ytm = YtmClient::with_storage_dir(cache.join("rustypipe"))?;
        let resolver = RustyPipeResolver::with_client(rt.handle().clone(), ytm.rustypipe());
        ytm.keep_visitor(rt.handle(), cache.join("visitor_id"));
        let auth = AuthStore::with_dir_file_only(files.to_path_buf());
        let db = SqliteStore::with_path(files.join("lunar.db")).ok();
        let mut inner = Inner {
            liked: db.as_ref().map(|d| d.liked_ids()).unwrap_or_default(),
            ..Default::default()
        };
        if let Some(jar) = auth
            .load_netscape_cookies()
            .map(|c| CookieJar::parse_netscape(&c))
            .filter(|j| j.is_authenticated())
        {
            inner.client = Some(AuthenticatedYtmClient::new(jar));
            inner.account = auth.load_meta().and_then(|m| m.account_name);
        }
        Ok(Arc::new(Self {
            ytm,
            resolver,
            auth,
            home: HomeCacheStore::with_path(cache.join("home-cache.json")),
            db,
            own_lists: LocalLists::open(&files.join("playlists.db")).ok(),
            lyrics: lyrics_cache::LyricsCache::new(files.join("lyrics")),
            playback: PlaybackStateStore::with_path(files.join("playback-state.json")),
            lastfm_name: files.join("lastfm-name"),
            listening: Mutex::new(Listening {
                stats: ListenSessionTracker::new(),
                account: YtmHistorySyncer::new(),
                skips: SponsorBlockClient::new(),
                lastfm: LastfmController::new(),
                lastfm_keys: None,
                last: Instant::now(),
            }),
            remote: remote::Remote::new(files.join("computer.json")),
            lounge: lounge::Lounge::new(files.join("lounge.json")),
            inner: Mutex::new(inner),
            rt,
        }))
    }

    fn client(&self) -> Option<AuthenticatedYtmClient> {
        self.inner.lock().unwrap().client.clone()
    }
    fn local_cards(&self, songs: Option<&[String]>) -> Vec<Value> {
        local::cards(self.own_lists.as_ref(), songs)
    }
    fn account(&self) -> String {
        self.inner.lock().unwrap().account.clone().unwrap_or_default()
    }

    /// Runs one command. Blocks until it is done, so never call it on the screen's thread.
    pub fn call(self: &Arc<Self>, cmd: &str, a: &Value) -> Value {
        let id = text(a, "id");
        if let Some(v) = local::call(self.own_lists.as_ref(), cmd, a) {
            if cmd != "playlist" {
                self.inner.lock().unwrap().pages.remove("library");
            }
            return v;
        }
        match cmd {
            c if c.starts_with("lounge_") => self.rt.block_on(self.lounge.call(c, a)),
            c if c.starts_with("pc_") => self.rt.block_on(self.remote.call(c, a)),
            "auth_status" => self.auth_status(),
            "login" => self.login(text(a, "cookies")),
            "logout" => self.logout(),
            "home_cached" => match self.home.load() {
                Some(e) => page(e.page),
                None => json!({ "ok": false }),
            },
            "home" => self.rt.block_on(self.home_page()),
            "home_more" => self.rt.block_on(self.home_more()),
            "search" => self.rt.block_on(self.search(text(a, "q"), text(a, "filter"))),
            "search_rest" => self.rt.block_on(self.search_rest(text(a, "q"), text(a, "filter"))),
            "suggest" => match self.rt.block_on(self.ytm.search_suggestions(text(a, "q"))) {
                Ok((terms, rich)) => json!({ "ok": true, "suggestions": terms,
                    "rich": rich.iter().map(search_item_to_js).collect::<Vec<_>>() }),
                Err(e) => fail(e),
            },
            "queue_save" => self.queue_save(a),
            "queue_load" => self.queue_load(),
            "lastfm_status" => self.lastfm_status(),
            "lastfm_keys" => self.lastfm_keys(text(a, "key"), text(a, "secret")),
            "lastfm_start" => self.lastfm_start(),
            "lastfm_complete" => self.lastfm_complete(),
            "lastfm_disconnect" => self.lastfm_disconnect(),
            "artist" => self.rt.block_on(self.artist(id)),
            "album" => self.rt.block_on(self.album(a)),
            "playlist" => self.rt.block_on(self.playlist(id)),
            "playlist_rest" => self.rt.block_on(self.playlist_rest(a)),
            "library" => self.rt.block_on(self.library(a["fresh"] == true)),
            "history" => self.rt.block_on(self.history(a["fresh"] == true)),
            "same_song" => self.same_song(a),
            "lyrics" => self.rt.block_on(self.find_lyrics(a)),
            "lyrics_search" => {
                let (query, found) = self.rt.block_on(self.ytm.search_lyrics(
                    text(a, "q"),
                    &LyricsWanted {
                        id,
                        title: text(a, "title"),
                        artist: text(a, "artist"),
                        duration_secs: a["duration"].as_f64().filter(|d| *d > 0.0),
                    },
                ));
                match found {
                    Ok(l) => json!({ "ok": true, "query": query,
                        "items": l.iter().map(|m| json!({ "title": m.title, "artist": m.artist,
                            "duration": m.duration_secs, "near": m.near, "lyrics": lyrics_json(&m.data) })).collect::<Vec<_>>() }),
                    Err(e) => json!({ "ok": false, "query": query, "error": e }),
                }
            }
            "lyrics_pick" => done(self.lyrics.pick(id, &a["lyrics"])),
            "up_next" => self.rt.block_on(self.up_next(id, Some(text(a, "list")))),
            "ai_songs" => self.rt.block_on(self.ai_songs(a)),
            "stream" => self.stream(a),
            "warm_up" => {
                self.resolver.warm_up();
                json!({ "ok": true })
            }
            "tick" => self.tick(a),
            "stats" => self.stats(text(a, "range")),
            "stats_clear" => match &self.db {
                Some(db) => done(db.clear_stats()),
                None => json!({ "ok": true }),
            },
            "liked_ids" => json!({ "ok": true, "ids": self.inner.lock().unwrap().liked }),
            "like" => self.like(id, a["liked"] == true),
            "like_load" => self.load_like(id),
            "history_delete" => self.edit(|c| async move {
                match c.delete_history_item(id).await {
                    Ok(true) => Ok(()),
                    Ok(false) => Err("履歴に見つかりませんでした".to_string()),
                    Err(e) => Err(e),
                }
            }),
            "playlists_mine" => match self.client() {
                None => json!({ "ok": true, "items": self.local_cards(None) }),
                Some(c) => match self.rt.block_on(c.fetch_my_playlists()) {
                    Ok(items) => {
                        let all = [self.local_cards(None), items].concat();
                        json!({ "ok": true, "items": all })
                    }
                    Err(e) => fail(e),
                },
            },
            "playlists_for" => {
                let ids = video_ids(a);
                let here = self.local_cards(Some(&ids));
                match self.client().map(|c| self.rt.block_on(c.fetch_playlists_for(&ids))) {
                    None => json!({ "ok": true, "items": here }),
                    // Without any the caller goes by the library, which has those here, too.
                    Some(Ok(items)) if items.is_empty() => json!({ "ok": true, "items": [] }),
                    Some(Ok(items)) => {
                        let all = [here, items].concat();
                        json!({ "ok": true, "items": all })
                    }
                    Some(Err(e)) => fail(e),
                }
            }
            "playlists_here" => json!({ "ok": true, "items": self.local_cards(None) }),
            "playlist_create" => self.create(a),
            "playlist_add" | "playlist_remove" => {
                let ids = video_ids(a);
                if id.is_empty() || ids.is_empty() {
                    return fail("対象が不正です");
                }
                let add = cmd == "playlist_add";
                // Which places in the list, when the page has said it for all of them.
                let entries: Vec<(String, String)> = a["entries"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|e| (text(e, "setVideoId").to_string(), text(e, "id").to_string()))
                    .filter(|(set, _)| !set.is_empty())
                    .collect();
                self.edit(|c| async move {
                    if add {
                        c.add_videos_to_playlist(id, &ids).await
                    } else if entries.len() == ids.len() {
                        c.remove_playlist_entries(id, &entries).await
                    } else {
                        c.remove_videos_from_playlist(id, &ids).await
                    }
                })
            }
            "playlist_move" => {
                let (set, before) = (text(a, "setVideoId"), text(a, "before"));
                if id.is_empty() || set.is_empty() {
                    return fail("対象が不正です");
                }
                let before = Some(before).filter(|b| !b.is_empty());
                self.edit(|c| async move { c.move_playlist_entry(id, set, before).await })
            }
            "playlist_rename" | "playlist_describe" | "playlist_delete" | "playlist_keep" => {
                let title = text(a, "title").trim();
                if id.is_empty() || cmd == "playlist_rename" && title.is_empty() {
                    return fail("対象が不正です");
                }
                self.edit(|c| async move {
                    match cmd {
                        "playlist_rename" => c.rename_playlist(id, title).await,
                        "playlist_describe" => {
                            c.set_playlist_description(id, text(a, "description")).await
                        }
                        "playlist_delete" => c.delete_playlist(id).await,
                        _ => c.set_playlist_library_saved(id, a["keep"] == true).await,
                    }
                })
            }
            _ => fail(format!("unknown command {cmd}")),
        }
    }

    // ---- account ----

    fn auth_status(&self) -> Value {
        // Only the names of the cookies, never what is in them.
        let parts = self
            .auth
            .load_netscape_cookies()
            .map(|c| CookieJar::parse_netscape(&c).diagnostic());
        let g = self.inner.lock().unwrap();
        json!({ "ok": true, "authenticated": g.client.is_some(), "account": g.account,
            "diagnostic": parts })
    }

    /// `header` is what the login page's cookie store holds after the person signed in.
    fn login(&self, header: &str) -> Value {
        let jar = CookieJar::parse_header(header);
        if !jar.is_authenticated() {
            return fail("必須 Cookie (SAPISID) が見つかりませんでした");
        }
        let client = AuthenticatedYtmClient::new(jar.clone());
        let account = self
            .rt
            .block_on(client.verify_account())
            .ok()
            .filter(|a| a.signed_in)
            .and_then(|a| a.account_name);
        if let Err(e) = self.auth.save_netscape_cookies(
            &jar.to_netscape(),
            AuthProvider::WebViewLogin,
            Some("AndroidWebView".to_string()),
            account.clone(),
        ) {
            return fail(e);
        }
        self.home.clear();
        let mut g = self.inner.lock().unwrap();
        g.client = Some(client);
        g.account = account;
        g.pages.clear();
        g.home_next = None;
        g.home_guest_next = None;
        drop(g);
        self.auth_status()
    }

    fn logout(&self) -> Value {
        if let Err(e) = self.auth.clear() {
            return fail(e);
        }
        self.home.clear();
        if let Some(db) = &self.db {
            let _ = db.clear_liked();
        }
        let mut g = self.inner.lock().unwrap();
        let like_edits = g.like_edits + 1;
        *g = Inner {
            like_edits,
            ..Default::default()
        };
        drop(g);
        self.auth_status()
    }

    /// Changes something in the account; the library is then read anew.
    fn edit<F: Future<Output = Result<(), String>>>(
        &self,
        f: impl FnOnce(AuthenticatedYtmClient) -> F,
    ) -> Value {
        let Some(c) = self.client() else {
            return fail(LOGIN_NEEDED);
        };
        let r = self.rt.block_on(f(c));
        self.inner.lock().unwrap().pages.clear();
        done(r)
    }

    fn create(&self, a: &Value) -> Value {
        let title = text(a, "title").trim();
        if title.is_empty() {
            return fail("タイトルを入力してください");
        }
        let ids = video_ids(a);
        let privacy = match text(a, "privacy") {
            p @ ("PUBLIC" | "UNLISTED") => p,
            _ => "PRIVATE",
        };
        let about = Some(text(a, "description").trim()).filter(|s| !s.is_empty());
        let Some(c) = self.client() else {
            return fail(LOGIN_NEEDED);
        };
        let made = self.rt.block_on(c.create_playlist(title, &ids, privacy, about));
        self.inner.lock().unwrap().pages.clear();
        match made {
            Ok(id) => json!({ "ok": true, "id": id }),
            Err(e) => fail(e),
        }
    }

    // ---- home ----

    async fn home_page(&self) -> Value {
        use home_feed::*;
        let client = self.client();
        if let Some(c) = &client {
            if let Ok((sections, next)) = c.fetch_home_feed(None).await {
                if !sections.is_empty() {
                    let more = next.is_some();
                    let account = self.account();
                    self.inner.lock().unwrap().home_next = next;
                    let (picks, sections) =
                        split_quick_picks(with_straplines(sections, &account));
                    let p = json!({ "title": "ホーム", "kind": "home", "quickPicks": picks,
                        "hasMore": more, "sections": sections });
                    let _ = self.home.save(&p, true);
                    return page(p);
                }
            }
        }
        let played = self
            .db
            .as_ref()
            .and_then(|d| d.recent_tracks(60).ok())
            .unwrap_or_default();
        let seeds = pick_seeds(&played);
        let related = |i: usize| {
            let seed = seeds.get(i).cloned();
            async move {
                let seed = seed?;
                let shelves = self.ytm.fetch_related_shelves(&seed.id).await.ok()?;
                Some(RelatedShelves { seed, shelves })
            }
        };
        let (home, explore, r0, r1, r2) = tokio::join!(
            self.ytm.fetch_guest_home(None),
            self.ytm.fetch_guest_explore(),
            related(0),
            related(1),
            related(2)
        );
        let trouble = home.as_ref().err().cloned();
        let (home, next) = home.unwrap_or_default();
        let explore = explore.unwrap_or_default();
        let related: Vec<_> = [r0, r1, r2].into_iter().flatten().collect();
        if home.is_empty() && explore.is_empty() && related.is_empty() {
            return fail(trouble.unwrap_or_else(|| "ホームを取得できませんでした".to_string()));
        }
        let p = build_guest_page(&played, related, home, explore, next.is_some());
        self.inner.lock().unwrap().home_guest_next = next;
        let _ = self.home.save(&p, client.is_some());
        page(p)
    }

    async fn home_more(&self) -> Value {
        let (client, token, guest) = {
            let mut g = self.inner.lock().unwrap();
            let token = g.home_next.take();
            let guest = if token.is_none() { g.home_guest_next.take() } else { None };
            (g.client.clone(), token, guest)
        };
        if let Some(next) = guest {
            return match self.ytm.fetch_guest_home(Some(&next)).await {
                Ok((sections, next)) => {
                    let more = next.is_some();
                    self.inner.lock().unwrap().home_guest_next = next;
                    json!({ "ok": true, "hasMore": more,
                        "sections": home_feed::with_straplines(sections, "") })
                }
                Err(e) => {
                    self.inner.lock().unwrap().home_guest_next = Some(next);
                    fail(e)
                }
            };
        }
        let (Some(c), Some(token)) = (client, token) else {
            return json!({ "ok": true, "sections": [], "hasMore": false });
        };
        match c.fetch_home_feed(Some(&token)).await {
            Ok((sections, next)) => {
                let more = next.is_some();
                self.inner.lock().unwrap().home_next = next;
                json!({ "ok": true, "hasMore": more,
                    "sections": home_feed::with_straplines(sections, &self.account()) })
            }
            Err(e) => {
                // Kept, so that the next try goes on from here.
                self.inner.lock().unwrap().home_next.get_or_insert(token);
                fail(e)
            }
        }
    }

    // ---- search ----

    fn kept_search(&self, key: &str) -> Option<Value> {
        let mut g = self.inner.lock().unwrap();
        g.searches.retain(|(_, at, _)| at.elapsed() < SEARCH_TTL);
        g.searches.iter().find(|(k, _, _)| k == key).map(|s| s.2.clone())
    }
    fn keep_search(&self, key: String, v: Value) {
        let mut g = self.inner.lock().unwrap();
        if g.searches.iter().any(|(k, _, _)| *k == key) {
            return;
        }
        g.searches.push((key, Instant::now(), v));
        if g.searches.len() > SEARCH_KEEP {
            g.searches.remove(0);
        }
    }

    /// The first page of each kind. With `more`, `search_rest` brings everything.
    async fn search(self: &Arc<Self>, q: &str, filter: &str) -> Value {
        let q = q.trim().to_string();
        let key = format!("{filter}:{}", q.to_lowercase());
        if let Some(v) = self.kept_search(&key) {
            return v;
        }
        let f = match filter {
            "song" => SearchFilter::Tracks,
            "video" => SearchFilter::Videos,
            "album" => SearchFilter::Albums,
            "artist" => SearchFilter::Artists,
            "playlist" => SearchFilter::Playlists,
            _ => SearchFilter::All,
        };
        let (mut groups, more) = match self.ytm.search_first(&q, f).await {
            Ok(r) => r,
            Err(e) => return fail(e),
        };
        let mut v = search_json(&groups);
        if more.is_empty() {
            self.keep_search(key, v.clone());
            return v;
        }
        v["more"] = json!(true);
        let me = Arc::clone(self);
        let k = key.clone();
        let task = self.rt.spawn(async move {
            let complete = me.ytm.search_more(&mut groups, more).await;
            let full = search_json(&groups);
            // Searching again gets another chance at what is missing.
            if complete {
                me.keep_search(k, full.clone());
            }
            full
        });
        self.inner.lock().unwrap().search_rest = Some((key, task));
        v
    }

    async fn search_rest(&self, q: &str, filter: &str) -> Value {
        let key = format!("{filter}:{}", q.trim().to_lowercase());
        let task = self.inner.lock().unwrap().search_rest.take_if(|(k, _)| *k == key);
        if let Some((_, task)) = task {
            if let Ok(full) = task.await {
                return full;
            }
        }
        self.kept_search(&key).unwrap_or_else(|| json!({ "ok": false }))
    }

    /// The original of a song and others who cover it.
    fn same_song(&self, a: &Value) -> Value {
        let id = text(a, "id");
        // Without its length, no song could be told to be the same.
        let Some(secs) = a["duration"]
            .as_f64()
            .filter(|d| *d >= 1.0)
            .map(|d| d.round() as u64)
            .or_else(|| self.length_of(id))
        else {
            return fail("曲の長さを確かめられませんでした");
        };
        let this = Track {
            id: id.to_string(),
            title: text(a, "title").to_string(),
            artists: vec![text(a, "artist").to_string()],
            artist_id: None,
            album: None,
            album_id: None,
            duration_secs: Some(secs),
            thumbnail_url: None,
        };
        match self.rt.block_on(self.ytm.same_song(&this)) {
            Ok(s) => json!({ "ok": true, "name": s.name, "covers": songs(&s.covers),
                "isOriginal": s.is_original,
                "backings": s.backings.iter().map(|b| {
                    let mut v = track_to_js_item(&b.track);
                    v["official"] = b.official.into();
                    v["guide"] = b.guide.into();
                    v
                }).collect::<Vec<_>>(),
                "original": s.original.as_ref().map(track_to_js_item) }),
            Err(e) => fail(e),
        }
    }

    /// How long a song is, for those from pages that do not say, such as the home page.
    fn length_of(&self, id: &str) -> Option<u64> {
        if !is_valid_video_id(id) {
            return None;
        }
        let next = self.rt.block_on(fetch_up_next_public(id, None));
        next.ok()
            .and_then(|l| l.into_iter().find(|t| t.id == id)?.duration_secs)
            .or_else(|| {
                let found = self.resolver.resolve(id, false, StreamQuality::High);
                found.ok()?.duration_secs.map(|d| d as u64)
            })
            .filter(|d| *d > 0)
    }

    // ---- pages ----

    async fn artist(&self, id: &str) -> Value {
        let found = match self.ytm.fetch_artist_once(id).await {
            Ok(a) => Ok(a),
            Err(_) => self.ytm.fetch_artist_detail(id).await,
        };
        let a = match found {
            Ok(a) => a,
            Err(e) => return fail(e),
        };
        let mut sections = Vec::new();
        if !a.tracks.is_empty() {
            sections.push(json!({ "title": "人気の曲", "items": songs(&a.tracks) }));
        }
        if !a.albums.is_empty() {
            sections.push(json!({ "title": "アルバム",
                "items": a.albums.iter().map(album_to_js_item).collect::<Vec<_>>() }));
        }
        if !a.playlists.is_empty() {
            sections.push(json!({ "title": "プレイリスト",
                "items": a.playlists.iter().map(playlist_to_js_item).collect::<Vec<_>>() }));
        }
        page(json!({ "title": a.name, "subtitle": a.description, "kind": "artist",
            "thumbnail": a.header_image_url, "sections": sections }))
    }

    /// `given` also says what is known of the album already: title, subtitle, thumbnail.
    async fn album(&self, given: &Value) -> Value {
        let id = text(given, "id");
        let a = match self.ytm.fetch_album_detail(id).await {
            Ok(a) => a,
            Err(e) => {
                // Albums with music videos in them are looked up as a playlist too, and some
                // of those playlists only open in the player.
                let Some(list) = album_list(&e) else { return fail(e) };
                let tracks = fetch_up_next_public("", Some(list)).await.unwrap_or_default();
                if tracks.is_empty() {
                    return fail(e);
                }
                let mut items: Vec<Value> = tracks.iter().map(|t| listed(t, id)).collect();
                for i in &mut items {
                    i["albumId"] = json!(id);
                    i["albumName"] = given["title"].clone();
                    i["thumbnail"] = given["thumbnail"].clone();
                }
                return page(json!({ "title": given["title"], "subtitle": given["subtitle"],
                    "kind": "album", "thumbnail": given["thumbnail"],
                    "sections": [{ "title": "収録曲", "items": items }] }));
            }
        };
        let sub: Vec<String> = [Some(a.artists.join(", ")), a.year.map(|y| y.to_string())]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .collect();
        let items: Vec<Value> = a.tracks.iter().map(|t| listed(t, id)).collect();
        page(json!({ "title": a.name, "subtitle": sub.join(" • "), "kind": "album",
            "thumbnail": a.cover_url, "sections": [{ "title": "収録曲", "items": items }] }))
    }

    async fn playlist(&self, id: &str) -> Value {
        let bare = bare_playlist_id(id);
        if let Some(c) = self.client() {
            if let Ok((p, more)) = c.fetch_playlist_start(id).await {
                let items = playlist_items(&p.tracks, bare);
                let secs = playlist_secs(&p.tracks);
                let subtitle = match more {
                    Some(_) => p.subtitle.clone(),
                    None => playlist_subtitle(&p.subtitle, items.len(), secs),
                };
                let mut v = json!({ "title": p.title, "subtitle": subtitle, "kind": "playlist",
                    "description": p.description, "thumbnail": p.thumbnail, "owned": p.owned,
                    "sections": [{ "title": "収録曲", "items": items }] });
                if let Some(token) = more {
                    v["more"] = json!({ "token": token, "secs": secs, "subtitle": p.subtitle });
                }
                return page(v);
            }
        }
        let p = match self.ytm.fetch_playlist_detail(bare).await {
            Ok(p) => p,
            Err(e) => return fail(e),
        };
        let items: Vec<Value> = p.tracks.iter().map(|t| listed(t, bare)).collect();
        let secs = p.tracks.iter().filter_map(|t| t.duration_secs).sum();
        let author = p.author.unwrap_or_default();
        let subtitle = match p.more {
            Some(_) => author.clone(),
            None => playlist_subtitle(&author, items.len(), secs),
        };
        let mut v = json!({ "title": p.name, "subtitle": subtitle, "kind": "playlist",
            "thumbnail": p.thumbnail_url, "sections": [{ "title": "収録曲", "items": items }] });
        if let Some((token, visitor)) = p.more {
            v["more"] = json!({ "token": token, "visitor": visitor, "public": true,
                "secs": secs, "subtitle": author });
        }
        page(v)
    }

    /// What a long playlist holds after its first page; `more` is what that page said.
    async fn playlist_rest(&self, a: &Value) -> Value {
        let shown = a["shown"].as_u64().unwrap_or(0) as usize;
        let bare = bare_playlist_id(text(a, "id"));
        let more = &a["more"];
        let token = text(more, "token");
        let (items, secs, complete) = if more["public"] == true {
            let visitor = more["visitor"].as_str();
            let (tracks, complete) = self.ytm.fetch_playlist_detail_rest(token, visitor).await;
            let items: Vec<Value> = tracks.iter().map(|t| listed(t, bare)).collect();
            let secs: u64 = tracks.iter().filter_map(|t| t.duration_secs).sum();
            (items, secs, complete)
        } else {
            let Some(c) = self.client() else {
                return fail(LOGIN_NEEDED);
            };
            let mut seen = HashSet::new();
            let (tracks, complete) = c.fetch_playlist_rest(token.to_string(), &mut seen).await;
            (playlist_items(&tracks, bare), playlist_secs(&tracks), complete)
        };
        let subtitle = playlist_subtitle(
            text(more, "subtitle"),
            shown + items.len(),
            more["secs"].as_u64().unwrap_or(0) + secs,
        );
        json!({ "ok": true, "complete": complete, "items": items, "subtitle": subtitle })
    }

    fn kept_page(&self, key: &str, fresh: bool) -> Option<Value> {
        let mut g = self.inner.lock().unwrap();
        g.pages.retain(|_, (at, _)| at.elapsed() < PAGE_TTL);
        g.pages.get(key).filter(|_| !fresh).map(|p| p.1.clone())
    }

    async fn library(&self, fresh: bool) -> Value {
        if let Some(v) = self.kept_page("library", fresh) {
            return v;
        }
        let here = self.local_cards(None);
        let show = |items: Vec<Value>, subtitle: &str| {
            page(json!({ "title": "ライブラリ", "kind": "library", "subtitle": subtitle,
                "sections": [{ "title": "", "items": items }] }))
        };
        let Some(c) = self.client() else {
            if !here.is_empty() {
                return show(here, "");
            }
            let mut v = fail("設定画面の「YouTube Music ログイン」からログインしてください");
            v["needsLogin"] = json!(true);
            return v;
        };
        match c.fetch_library_landing().await {
            Ok((items, account)) => {
                let v = show([here, items].concat(), account.as_deref().unwrap_or("認証済み"));
                let kept = (Instant::now(), v.clone());
                self.inner.lock().unwrap().pages.insert("library", kept);
                v
            }
            Err(e) => fail(e),
        }
    }

    async fn history(&self, fresh: bool) -> Value {
        if let Some(v) = self.kept_page("history", fresh) {
            return v;
        }
        let empty = |subtitle: &str| {
            page(json!({ "title": "履歴", "subtitle": subtitle, "kind": "history", "sections": [] }))
        };
        let Some(c) = self.client() else {
            return empty(LOGIN_NEEDED);
        };
        let items = match c.fetch_history_items(HISTORY_PAGES).await {
            Ok(i) => i,
            Err(e) => return fail(e),
        };
        let v = if items.is_empty() {
            empty("再生履歴がありません")
        } else {
            let items: Vec<Value> = items.iter().map(|i| track_to_js_item(&i.track)).collect();
            page(json!({ "title": "履歴", "subtitle": "", "kind": "history",
                "sections": [{ "title": "最近再生した曲", "items": items }] }))
        };
        let kept = (Instant::now(), v.clone());
        self.inner.lock().unwrap().pages.insert("history", kept);
        v
    }

    async fn find_lyrics(&self, a: &Value) -> Value {
        let id = text(a, "id");
        let secs = a["duration"].as_f64().filter(|d| *d > 0.0).map(|d| d.round() as u64);
        let fetch = async {
            let found = self
                .ytm
                .fetch_lyrics(id, text(a, "title"), text(a, "artist"), secs, true)
                .await;
            match found {
                Ok(d) if !d.synced.is_empty() || !d.plain.is_empty() => lyrics_json(&d),
                Ok(_) => fail("歌詞が見つかりませんでした"),
                Err(e) => fail(e),
            }
        };
        // Without the length they may be another recording's, so they are not kept.
        self.lyrics.get_or_fetch(id, secs.is_some(), fetch).await
    }

    /// Which of these songs were made with AI, as YouTube Music says. The ones it could not
    /// be asked about are left out; with `stored` only what is known already is said.
    async fn ai_songs(&self, a: &Value) -> Value {
        let ids = a["ids"].as_array().into_iter().flatten().filter_map(Value::as_str);
        let one = |id: &str| {
            let id = id.to_string();
            async move {
                if let Some(ai) = self.db.as_ref().and_then(|d| d.ai_song(&id)) {
                    return Some((id, ai));
                }
                if a["stored"] == true || !is_valid_video_id(&id) {
                    return None;
                }
                let ai = self.ytm.is_ai_song(&id).await.ok()?;
                if let Some(d) = &self.db {
                    let _ = d.set_ai_song(&id, ai);
                }
                Some((id, ai))
            }
        };
        let said = join_all(ids.map(one)).await;
        let songs: serde_json::Map<_, _> =
            said.into_iter().flatten().map(|(id, ai)| (id, json!(ai))).collect();
        json!({ "ok": true, "songs": songs })
    }

    // ---- playing ----

    /// The songs that follow: the list's own, or a radio grown from the song.
    async fn up_next(&self, id: &str, list: Option<&str>) -> Value {
        // YouTube Music does not know the playlists of this phone, and is not told of them.
        let list = list.filter(|s| !s.is_empty() && !is_local_list(s));
        let own = match self.client() {
            Some(c) => c.fetch_up_next(id, list).await.unwrap_or_default(),
            None => Vec::new(),
        };
        let found = if own.len() > 1 {
            Ok(own)
        } else {
            match fetch_up_next_public(id, list).await {
                Ok(p) if p.len() > own.len() => Ok(p),
                Err(e) if own.is_empty() => Err(e),
                _ => Ok(own),
            }
        };
        match found {
            Ok(t) => json!({ "ok": true, "items": songs(&t) }),
            Err(e) => fail(e),
        }
    }

    fn stream(&self, a: &Value) -> Value {
        let id = text(a, "id");
        if !is_valid_video_id(id) {
            return fail("不正な曲IDです");
        }
        let aac = a["aac"] == true;
        let quality = if a["saver"] == true {
            StreamQuality::DataSaver
        } else {
            StreamQuality::High
        };
        let r = if a["retry"] == true {
            self.resolver.resolve_for_retry(id, aac, quality)
        } else {
            self.resolver.resolve(id, aac, quality)
        };
        match r {
            Ok(s) => json!({ "ok": true, "url": s.url, "size": s.size, "codec": s.codec_label,
                "seconds": s.duration_secs,
                "headers": s.headers.into_iter().collect::<HashMap<_, _>>() }),
            Err(e) => fail(e),
        }
    }

    /// Called about once a second while a song is there: keeps the statistics and the
    /// account's history, and says where to jump past a part that is no music.
    fn tick(&self, a: &Value) -> Value {
        let track = a.get("track").filter(|t| t.is_object()).map(|t| js_item_to_track(t, ""));
        let playing = a["playing"] == true;
        let at = a["at"].as_f64().unwrap_or(0.0);
        let length = a["length"].as_f64().unwrap_or(0.0);
        let mut l = self.listening.lock().unwrap();
        let dt = l.last.elapsed().as_secs_f64();
        l.last = Instant::now();
        let mut actions = l.stats.tick(track.as_ref(), playing, at, length, dt);
        if a["ended"] == true {
            actions.extend(l.stats.flush());
        }
        if let Some(db) = &self.db {
            for action in actions {
                match action {
                    SessionAction::Insert { track, listened_secs } => {
                        if let Ok(row) = db.record_play(&track, listened_secs) {
                            l.stats.set_row_id(&track.id, row);
                        }
                    }
                    SessionAction::Update { row_id, listened_secs } => {
                        let _ = db.update_play_duration(row_id, listened_secs);
                    }
                }
            }
        }
        l.account.on_tick(
            self.rt.handle(),
            self.client().as_ref(),
            a["record"] == true,
            track.as_ref().map(|t| t.id.as_str()),
            !playing,
            at,
            length,
            1.0,
            false,
        );
        if a["lastfm"] == true {
            let keys = l.lastfm_keys.get_or_insert_with(|| self.lastfm_settings(true)).clone();
            l.lastfm.on_tick(self.rt.handle(), &keys, track.as_ref(), playing, at, length);
        }
        let wanted: Vec<String> = a["skip"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(String::from))
            .collect();
        let jump = match &track {
            Some(t) if playing && !wanted.is_empty() => {
                let skips = &mut l.skips;
                skips.check_skip(self.rt.handle(), &t.id, at, length, &wanted).map(|s| s.1)
            }
            _ => None,
        };
        json!({ "ok": true, "jump": jump })
    }

    // ---- the queue of last time ----

    fn queue_save(&self, a: &Value) -> Value {
        let list = |v: &Value| -> Vec<Track> {
            v.as_array().into_iter().flatten().map(|t| js_item_to_track(t, "")).collect()
        };
        let mut queue = list(&a["queue"]);
        let mut index = a["index"].as_u64().map(|i| i as usize).filter(|i| *i < queue.len());
        let Some(track) = index.map(|i| queue[i].clone()) else {
            return json!({ "ok": true });
        };
        // Of a very long queue, what surrounds the song.
        if queue.len() > MAX_SAVED_QUEUE_ITEMS {
            let i = index.unwrap_or(0);
            let from = i.saturating_sub(50).min(queue.len() - MAX_SAVED_QUEUE_ITEMS);
            queue = queue[from..from + MAX_SAVED_QUEUE_ITEMS].to_vec();
            index = Some(i - from);
        }
        done(self.playback.save(&SavedPlaybackState {
            track,
            position_secs: a["at"].as_f64().unwrap_or(0.0),
            duration_secs: a["length"].as_f64().unwrap_or(0.0),
            queue,
            queue_index: index,
            shuffle: a["shuffle"] == true,
            repeat: match text(a, "repeat") {
                "all" => RepeatMode::All,
                "one" => RepeatMode::One,
                _ => RepeatMode::Off,
            },
            automatic: a["automatic"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(String::from))
                .collect(),
            playlist_id: Some(text(a, "list").to_string()).filter(|l| !l.is_empty()),
            saved_at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64),
        }))
    }

    fn queue_load(&self) -> Value {
        let Some(s) = self.playback.load() else {
            return json!({ "ok": true, "track": null });
        };
        let repeat = match s.repeat {
            RepeatMode::All => "all",
            RepeatMode::One => "one",
            RepeatMode::Off => "off",
        };
        json!({ "ok": true, "track": track_to_js_item(&s.track), "at": s.position_secs,
            "queue": songs(&s.queue), "index": s.queue_index, "shuffle": s.shuffle,
            "repeat": repeat, "list": s.playlist_id, "automatic": s.automatic })
    }

    // ---- Last.fm ----

    /// The settings Last.fm's part reads; the rest does not matter to it.
    fn lastfm_settings(&self, on: bool) -> AppSettings {
        let mut s = AppSettings { lastfm_enabled: on, ..AppSettings::default() };
        self.auth.load_secrets().apply_to(&mut s);
        s
    }

    fn lastfm_status(&self) -> Value {
        let s = self.lastfm_settings(true);
        let st = self.listening.lock().unwrap().lastfm.status();
        json!({ "ok": true, "connected": !s.lastfm_session_key.is_empty(),
            "username": std::fs::read_to_string(&self.lastfm_name).ok(),
            "pendingAuth": st.pending_auth, "lastError": st.last_error,
            "key": s.lastfm_api_key, "secret": s.lastfm_api_secret })
    }

    fn keep_secrets(&self, change: impl FnOnce(&mut AppSecrets)) -> Result<(), String> {
        let mut s = self.auth.load_secrets();
        change(&mut s);
        self.auth.save_secrets(&s)?;
        self.listening.lock().unwrap().lastfm_keys = None;
        Ok(())
    }

    fn lastfm_keys(&self, key: &str, secret: &str) -> Value {
        done(self.keep_secrets(|s| {
            s.lastfm_api_key = key.trim().to_string();
            s.lastfm_api_secret = secret.trim().to_string();
        }))
    }

    /// Answers with the page on which the person allows it.
    fn lastfm_start(&self) -> Value {
        let s = self.lastfm_settings(true);
        let slot = Arc::new(Mutex::new(None));
        self.listening.lock().unwrap().lastfm.start_auth(
            self.rt.handle(), s.lastfm_api_key, s.lastfm_api_secret, Arc::clone(&slot));
        match wait_for(&slot) {
            Ok(url) => json!({ "ok": true, "url": url }),
            Err(e) => fail(e),
        }
    }

    fn lastfm_complete(&self) -> Value {
        let s = self.lastfm_settings(true);
        let slot = Arc::new(Mutex::new(None));
        self.listening.lock().unwrap().lastfm.complete_auth(
            self.rt.handle(), s.lastfm_api_key, s.lastfm_api_secret, Arc::clone(&slot));
        match wait_for(&slot) {
            Ok((session, name)) => {
                let _ = std::fs::write(&self.lastfm_name, &name);
                match self.keep_secrets(|s| s.lastfm_session_key = session) {
                    Ok(()) => json!({ "ok": true, "username": name }),
                    Err(e) => fail(e),
                }
            }
            Err(e) => fail(e),
        }
    }

    fn lastfm_disconnect(&self) -> Value {
        self.listening.lock().unwrap().lastfm.disconnect();
        let _ = std::fs::remove_file(&self.lastfm_name);
        done(self.keep_secrets(|s| s.lastfm_session_key.clear()))
    }

    // ---- likes ----

    fn remember_like(&self, id: &str, liked: bool) {
        {
            let mut g = self.inner.lock().unwrap();
            if liked {
                g.liked.insert(id.to_string());
            } else {
                g.liked.remove(id);
            }
        }
        if let Some(db) = &self.db {
            let _ = db.set_liked(id, liked);
        }
    }

    /// Answers with what holds in the end: the old state when the account refused.
    fn like(&self, id: &str, liked: bool) -> Value {
        let (client, edit) = {
            let mut g = self.inner.lock().unwrap();
            g.like_edits += 1;
            (g.client.clone(), g.like_edits)
        };
        self.remember_like(id, liked);
        if let Some(c) = client {
            if let Err(e) = self.rt.block_on(c.rate_track(id, liked)) {
                if self.inner.lock().unwrap().like_edits == edit {
                    self.remember_like(id, !liked);
                }
                let mut v = fail(e);
                v["liked"] = json!(self.inner.lock().unwrap().liked.contains(id));
                return v;
            }
        }
        json!({ "ok": true, "liked": self.inner.lock().unwrap().liked.contains(id) })
    }

    /// Takes over whether the account likes this song.
    fn load_like(&self, id: &str) -> Value {
        let (client, edits) = {
            let g = self.inner.lock().unwrap();
            (g.client.clone(), g.like_edits)
        };
        if let Some(c) = client {
            if let Ok(Some(liked)) = self.rt.block_on(c.fetch_liked(id)) {
                if self.inner.lock().unwrap().like_edits == edits {
                    self.remember_like(id, liked);
                }
            }
        }
        json!({ "ok": true, "liked": self.inner.lock().unwrap().liked.contains(id) })
    }

    // ---- statistics ----

    fn stats(self: &Arc<Self>, range: &str) -> Value {
        let r = match range {
            "7d" => StatsRange::Days7,
            "365d" => StatsRange::Days365,
            "all" => StatsRange::All,
            _ => StatsRange::Days30,
        };
        let s = self.db.as_ref().and_then(|d| d.query_stats(r).ok()).unwrap_or_default();
        // The pictures that are missing are there the next time.
        for a in &s.top_artists {
            if a.avatar_url.as_deref().is_none_or(str::is_empty) {
                let (me, name, id) = (Arc::clone(self), a.artist_name.clone(), a.artist_id.clone());
                self.rt.spawn(async move {
                    let found = tokio::time::timeout(
                        Duration::from_secs(4),
                        me.ytm.resolve_artist_avatar(&name, id.as_deref()),
                    );
                    if let (Ok(Some((found_id, url))), Some(db)) = (found.await, &me.db) {
                        let _ = db.put_artist_avatar(&name, found_id.or(id).as_deref(), &url);
                    }
                });
            }
        }
        let peak = s
            .hourly_secs
            .iter()
            .enumerate()
            .max_by_key(|(_, v)| *v)
            .filter(|(_, v)| **v > 0)
            .map(|(h, _)| h);
        json!({ "ok": true, "totalPlays": s.total_plays, "totalSec": s.total_secs,
            "uniqueTracks": s.unique_tracks, "uniqueArtists": s.unique_artists,
            "streakDays": s.streak_days, "peakHour": peak,
            "topTracks": s.top_tracks.iter().map(|t| json!({ "id": t.video_id, "title": t.title,
                "artist": t.artist, "thumbnail": t.thumbnail_url, "plays": t.plays,
                "sec": t.total_secs })).collect::<Vec<_>>(),
            "topArtists": s.top_artists.iter().map(|a| json!({ "name": a.artist_name,
                "artistId": a.artist_id, "plays": a.plays, "sec": a.total_secs,
                "thumbnail": a.avatar_url, "trackCount": a.track_count })).collect::<Vec<_>>(),
            "hourly": s.hourly_secs, "weekdays": s.weekday_secs })
    }
}

/// The album's playlist, from the message that says it could not be opened.
fn album_list(e: &str) -> Option<&str> {
    let from = e.find("OLAK5uy_")?;
    let rest = &e[from..];
    let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'));
    Some(&rest[..end.unwrap_or(rest.len())])
}

/// Waits for what Last.fm's part leaves in the slot.
fn wait_for<T>(slot: &Mutex<Option<Result<T, String>>>) -> Result<T, String> {
    let from = Instant::now();
    while from.elapsed() < Duration::from_secs(20) {
        if let Some(r) = slot.lock().unwrap().take() {
            return r;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err("応答がありませんでした".to_string())
}

fn done(r: Result<(), String>) -> Value {
    match r {
        Ok(()) => json!({ "ok": true }),
        Err(e) => fail(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_of_unknown_length_is_not_said_to_have_no_covers() {
        let dir = std::env::temp_dir().join(format!("lunar-length-{}", std::process::id()));
        let l = Lunar::open(&dir.join("files"), &dir.join("cache")).unwrap();
        let v = l.call(
            "same_song",
            &json!({ "id": "x", "title": "夜のしおり", "artist": "作者A", "duration": null }),
        );
        drop(l);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(v["ok"], false);
        assert!(v["error"].as_str().is_some_and(|e| e.contains("長さ")));
    }
}
