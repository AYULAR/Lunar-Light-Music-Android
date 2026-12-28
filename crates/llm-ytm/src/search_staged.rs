//! Search in two steps: the first page of each category, then the rest, so the
//! first results can be shown without waiting for all of them.

use std::fmt::Display;
use std::future::Future;
use std::time::Duration;

use llm_core::{SearchFilter, SearchGroups};
use rustypipe::model::paginator::{ContinuationEndpoint, Paginator};
use rustypipe::model::traits::FromYtItem;
use rustypipe::model::{AlbumItem, ArtistItem, MusicPlaylistItem, TrackItem};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::{
    convert_album, convert_artist, convert_playlist, convert_track, YtmClient, SEARCH_PAGES,
};

struct Next {
    ctoken: String,
    endpoint: ContinuationEndpoint,
    visitor_data: Option<String>,
}

/// Categories that take longer than this after the first one arrived are shown later.
const GRACE: Duration = Duration::from_millis(1200);

type Page<T> = Result<Paginator<T>, String>;
type Task<T> = JoinHandle<Page<T>>;

/// Where a category goes on after [`YtmClient::search_first`].
enum Rest<T> {
    Done,
    Next(Next),
    /// Its first page is still on the way.
    Late(Task<T>),
    Failed,
}

impl<T> Rest<T> {
    fn is_done(&self) -> bool {
        matches!(self, Rest::Done)
    }
}

/// What [`YtmClient::search_first`] left out.
pub struct SearchMore {
    query: String,
    songs: Rest<TrackItem>,
    videos: Rest<TrackItem>,
    albums: Rest<AlbumItem>,
    artists: Rest<ArtistItem>,
    playlists: Rest<MusicPlaylistItem>,
}

impl SearchMore {
    pub fn is_empty(&self) -> bool {
        self.songs.is_done()
            && self.videos.is_done()
            && self.albums.is_done()
            && self.artists.is_done()
            && self.playlists.is_done()
    }
}

fn take_page<T, U>(page: Paginator<T>, convert: fn(T) -> U) -> (Vec<U>, Option<Next>) {
    let next = page.ctoken.map(|ctoken| Next {
        ctoken,
        endpoint: page.endpoint,
        visitor_data: page.visitor_data,
    });
    (page.items.into_iter().map(convert).collect(), next)
}

fn push_new<U>(out: &mut Vec<U>, items: impl IntoIterator<Item = U>, id: fn(&U) -> &str) {
    for item in items {
        if !out.iter().any(|x| id(x) == id(&item)) {
            out.push(item);
        }
    }
}

fn failed(e: impl Display) -> String {
    format!("YouTube Music search failed: {e}")
}

/// Waits for `task` unless it is none, leaving it in place at the deadline.
async fn arrived<T>(task: &mut Option<Task<T>>) -> Option<Page<T>> {
    let res = task.as_mut()?.await;
    *task = None;
    Some(res.unwrap_or_else(|e| Err(failed(e))))
}

impl YtmClient {
    async fn first_songs(self, query: String) -> Page<TrackItem> {
        let res = self.query().music_search_tracks(query).await;
        res.map(|r| r.items).map_err(failed)
    }

    async fn first_videos(self, query: String) -> Page<TrackItem> {
        let res = self.query().music_search_videos(query).await;
        res.map(|r| r.items).map_err(failed)
    }

    async fn first_albums(self, query: String) -> Page<AlbumItem> {
        let res = self.query().music_search_albums(query).await;
        res.map(|r| r.items).map_err(failed)
    }

    async fn first_artists(self, query: String) -> Page<ArtistItem> {
        let res = self.query().music_search_artists(query).await;
        res.map(|r| r.items).map_err(failed)
    }

    async fn first_playlists(self, query: String) -> Page<MusicPlaylistItem> {
        let res = self.query().music_search_playlists(query, true).await;
        res.map(|r| r.items).map_err(failed)
    }

    /// The first page of every category, or of the one that `filter` names. A category
    /// that fails or is much slower than the others is left to [`Self::search_more`];
    /// it is an error only when all of them fail.
    pub async fn search_first(
        &self,
        query: &str,
        filter: SearchFilter,
    ) -> Result<(SearchGroups, SearchMore), String> {
        let query = query.trim().to_string();
        let mut groups = SearchGroups::default();
        let mut more = SearchMore {
            query: query.clone(),
            songs: Rest::Done,
            videos: Rest::Done,
            albums: Rest::Done,
            artists: Rest::Done,
            playlists: Rest::Done,
        };
        if query.is_empty() {
            return Ok((groups, more));
        }
        macro_rules! start {
            ($filter:ident, $first:ident) => {
                (filter == SearchFilter::All || filter == SearchFilter::$filter)
                    .then(|| tokio::spawn(self.clone().$first(query.clone())))
            };
        }
        let mut songs = start!(Tracks, first_songs);
        let mut videos = start!(Videos, first_videos);
        let mut albums = start!(Albums, first_albums);
        let mut artists = start!(Artists, first_artists);
        let mut playlists = start!(Playlists, first_playlists);

        let mut any_ok = false;
        let mut error = None;
        let deadline = tokio::time::sleep(Duration::MAX);
        tokio::pin!(deadline);
        macro_rules! take {
            ($res:expr, $group:ident, $convert:expr) => {
                match $res {
                    Ok(page) => {
                        let (items, next) = take_page(page, $convert);
                        if !any_ok && !items.is_empty() {
                            any_ok = true;
                            deadline.as_mut().reset(Instant::now() + GRACE);
                        }
                        push_new(&mut groups.$group, items, |x| &x.id);
                        more.$group = next.map_or(Rest::Done, Rest::Next);
                    }
                    Err(e) => {
                        more.$group = Rest::Failed;
                        error = Some(e);
                    }
                }
            };
        }
        let mut answers = 0;
        // The deadline alone would keep the loop going after the last answer.
        while songs.is_some()
            || videos.is_some()
            || albums.is_some()
            || artists.is_some()
            || playlists.is_some()
        {
            tokio::select! {
                Some(res) = arrived(&mut songs) => take!(res, songs, convert_track),
                Some(res) = arrived(&mut videos) => take!(res, videos, convert_track),
                Some(res) = arrived(&mut albums) => take!(res, albums, convert_album),
                Some(res) = arrived(&mut artists) => take!(res, artists, convert_artist),
                Some(res) = arrived(&mut playlists) => take!(res, playlists, convert_playlist),
                () = &mut deadline => break,
                else => break,
            }
            answers += 1;
        }
        more.artists = match more.artists {
            // One page of artists is enough.
            Rest::Next(_) => Rest::Done,
            rest => rest,
        };
        macro_rules! late {
            ($($group:ident)*) => {
                $(if let Some(task) = $group {
                    more.$group = Rest::Late(task);
                })*
            };
        }
        late!(songs videos albums artists playlists);
        let failures = [
            matches!(more.songs, Rest::Failed),
            matches!(more.videos, Rest::Failed),
            matches!(more.albums, Rest::Failed),
            matches!(more.artists, Rest::Failed),
            matches!(more.playlists, Rest::Failed),
        ];
        match error {
            Some(e) if failures.iter().filter(|f| **f).count() == answers => Err(e),
            _ => Ok((groups, more)),
        }
    }

    /// Adds what was left out to `groups`. Returns whether nothing is missing now.
    pub async fn search_more(&self, groups: &mut SearchGroups, more: SearchMore) -> bool {
        let q = &more.query;
        let again = || (self.clone(), q.clone());
        let (songs, videos, albums, artists, playlists) = tokio::join!(
            self.rest(more.songs, SEARCH_PAGES - 1, convert_track, || {
                let (y, q) = again();
                y.first_songs(q)
            }),
            self.rest(more.videos, 1, convert_track, || {
                let (y, q) = again();
                y.first_videos(q)
            }),
            self.rest(more.albums, 1, convert_album, || {
                let (y, q) = again();
                y.first_albums(q)
            }),
            self.rest(more.artists, 0, convert_artist, || {
                let (y, q) = again();
                y.first_artists(q)
            }),
            self.rest(more.playlists, 1, convert_playlist, || {
                let (y, q) = again();
                y.first_playlists(q)
            }),
        );
        let complete = songs.1 && videos.1 && albums.1 && artists.1 && playlists.1;
        push_new(&mut groups.songs, songs.0, |x| &x.id);
        push_new(&mut groups.videos, videos.0, |x| &x.id);
        push_new(&mut groups.albums, albums.0, |x| &x.id);
        push_new(&mut groups.artists, artists.0, |x| &x.id);
        push_new(&mut groups.playlists, playlists.0, |x| &x.id);
        complete
    }

    /// The rest of one category, asking again for a first page that failed. The flag is
    /// false when the category is still missing.
    async fn rest<T: FromYtItem, U, F: Future<Output = Page<T>>>(
        &self,
        rest: Rest<T>,
        max_pages: usize,
        convert: fn(T) -> U,
        again: impl FnOnce() -> F,
    ) -> (Vec<U>, bool) {
        let first = match rest {
            Rest::Done => return (Vec::new(), true),
            Rest::Next(next) => {
                return (self.pages_after(Some(next), max_pages, convert).await, true)
            }
            Rest::Late(task) => task.await.unwrap_or_else(|e| Err(failed(e))),
            Rest::Failed => again().await,
        };
        let Ok(page) = first else {
            return (Vec::new(), false);
        };
        let (mut items, next) = take_page(page, convert);
        items.extend(self.pages_after(next, max_pages, convert).await);
        (items, true)
    }

    async fn pages_after<T: FromYtItem, U>(
        &self,
        mut next: Option<Next>,
        max_pages: usize,
        convert: fn(T) -> U,
    ) -> Vec<U> {
        let q = self.query();
        let mut out = Vec::new();
        for _ in 0..max_pages {
            let Some(n) = next.take() else { break };
            let Ok(page) = q
                .continuation::<T, _>(&n.ctoken, n.endpoint, n.visitor_data.as_deref())
                .await
            else {
                break;
            };
            next = page.ctoken.map(|ctoken| Next { ctoken, ..n });
            out.extend(page.items.into_iter().map(convert));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn later_pages_do_not_repeat_what_is_there() {
        let mut out = vec!["a".to_string(), "b".to_string()];
        push_new(&mut out, ["b".to_string(), "c".to_string()], |x| x);
        assert_eq!(out, ["a", "b", "c"]);
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn live_search_in_two_steps() {
        let y = YtmClient::new().unwrap();
        for q in ["yoasobi", "初音ミク"] {
            let t = Instant::now();
            let (mut g, more) = y.search_first(q, SearchFilter::All).await.unwrap();
            println!("{q}: first {:?} songs {}", t.elapsed(), g.songs.len());
            assert!(g.songs.len() >= 10 && !g.artists.is_empty() && !more.is_empty());
            let first = g.songs.len();
            assert!(y.search_more(&mut g, more).await);
            println!("{q}: all {:?} songs {}", t.elapsed(), g.songs.len());
            assert!(g.songs.len() > first);
        }
        let (g, _) = y.search_first("ado", SearchFilter::Albums).await.unwrap();
        assert!(g.songs.is_empty() && !g.albums.is_empty());
    }
}
