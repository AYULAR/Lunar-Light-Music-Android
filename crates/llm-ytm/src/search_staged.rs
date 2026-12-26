//! Search in two steps: the first page of each category, then the rest, so the
//! first results can be shown without waiting for all of them.

use std::fmt::Display;

use llm_core::{SearchFilter, SearchGroups};
use rustypipe::model::paginator::{ContinuationEndpoint, Paginator};
use rustypipe::model::traits::FromYtItem;
use rustypipe::model::{AlbumItem, MusicPlaylistItem, TrackItem};

use crate::{
    convert_album, convert_artist, convert_playlist, convert_track, YtmClient, SEARCH_PAGES,
};

struct Next {
    ctoken: String,
    endpoint: ContinuationEndpoint,
    visitor_data: Option<String>,
}

/// Where each category goes on after [`YtmClient::search_first`].
#[derive(Default)]
pub struct SearchMore {
    songs: Option<Next>,
    videos: Option<Next>,
    albums: Option<Next>,
    playlists: Option<Next>,
}

impl SearchMore {
    pub fn is_empty(&self) -> bool {
        self.songs.is_none()
            && self.videos.is_none()
            && self.albums.is_none()
            && self.playlists.is_none()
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

impl YtmClient {
    /// The first page of every category, or of the one that `filter` names. A category
    /// that fails is left empty; it is an error only when all of them do.
    pub async fn search_first(
        &self,
        query: &str,
        filter: SearchFilter,
    ) -> Result<(SearchGroups, SearchMore), String> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Default::default());
        }
        let wants = |f: SearchFilter| filter == SearchFilter::All || filter == f;
        let q = self.query();
        let songs = async {
            if !wants(SearchFilter::Tracks) {
                return None;
            }
            Some(q.music_search_tracks(query).await.map_err(failed))
        };
        let videos = async {
            if !wants(SearchFilter::Videos) {
                return None;
            }
            Some(q.music_search_videos(query).await.map_err(failed))
        };
        let albums = async {
            if !wants(SearchFilter::Albums) {
                return None;
            }
            Some(q.music_search_albums(query).await.map_err(failed))
        };
        let artists = async {
            if !wants(SearchFilter::Artists) {
                return None;
            }
            Some(q.music_search_artists(query).await.map_err(failed))
        };
        let playlists = async {
            if !wants(SearchFilter::Playlists) {
                return None;
            }
            Some(q.music_search_playlists(query, true).await.map_err(failed))
        };
        let (songs, videos, albums, artists, playlists) =
            tokio::join!(songs, videos, albums, artists, playlists);

        let mut groups = SearchGroups::default();
        let mut more = SearchMore::default();
        let mut any_ok = false;
        let mut error = None;
        macro_rules! collect {
            ($res:expr, $convert:expr, $group:ident, $next:expr) => {
                match $res {
                    Some(Ok(res)) => {
                        any_ok = true;
                        let (items, next) = take_page(res.items, $convert);
                        push_new(&mut groups.$group, items, |x| &x.id);
                        $next(next);
                    }
                    Some(Err(e)) => error = Some(e),
                    None => {}
                }
            };
        }
        collect!(songs, convert_track, songs, |n| more.songs = n);
        collect!(videos, convert_track, videos, |n| more.videos = n);
        collect!(albums, convert_album, albums, |n| more.albums = n);
        collect!(artists, convert_artist, artists, |_| ());
        collect!(playlists, convert_playlist, playlists, |n| more.playlists =
            n);
        match error {
            Some(e) if !any_ok => Err(e),
            _ => Ok((groups, more)),
        }
    }

    /// Adds the later pages to `groups`. What fails is simply missing.
    pub async fn search_more(&self, groups: &mut SearchGroups, more: SearchMore) {
        let (songs, videos, albums, playlists) = tokio::join!(
            self.pages_after::<TrackItem, _>(more.songs, SEARCH_PAGES - 1, convert_track),
            self.pages_after::<TrackItem, _>(more.videos, 1, convert_track),
            self.pages_after::<AlbumItem, _>(more.albums, 1, convert_album),
            self.pages_after::<MusicPlaylistItem, _>(more.playlists, 1, convert_playlist),
        );
        push_new(&mut groups.songs, songs, |x| &x.id);
        push_new(&mut groups.videos, videos, |x| &x.id);
        push_new(&mut groups.albums, albums, |x| &x.id);
        push_new(&mut groups.playlists, playlists, |x| &x.id);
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
            y.search_more(&mut g, more).await;
            println!("{q}: all {:?} songs {}", t.elapsed(), g.songs.len());
            assert!(g.songs.len() > first);
        }
        let (g, _) = y.search_first("ado", SearchFilter::Albums).await.unwrap();
        assert!(g.songs.is_empty() && !g.albums.is_empty());
    }
}
