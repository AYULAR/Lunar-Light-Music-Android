//! Playlists that are only on this device: YouTube Music never hears of them, and they need
//! no login. The songs are kept as the app's own JSON items, with all that a row shows.
use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde_json::{json, Value};

const MARK: &str = "LOCAL_";
/// What the cards and pages of these lists say about where they are.
pub const LOCAL_LABEL: &str = "この端末だけ";

/// Whether a playlist's id is one given here. No id of YouTube Music looks like this.
pub fn is_local_list(id: &str) -> bool {
    id.starts_with(MARK)
}

pub struct LocalLists {
    conn: Mutex<Connection>,
}

type Done<T> = Result<T, String>;

fn told(e: rusqlite::Error) -> String {
    format!("この端末のプレイリストを扱えませんでした: {e}")
}

fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| d.as_micros() as i64)
}

fn length(song: &Value) -> u64 {
    song["durationSecs"].as_u64().unwrap_or(0)
}

/// "12曲 • 48:05"
fn summary(songs: usize, secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    match (h, secs) {
        (_, 0) => format!("{songs}曲"),
        (0, _) => format!("{songs}曲 • {m}:{s:02}"),
        _ => format!("{songs}曲 • {h}:{m:02}:{s:02}"),
    }
}

/// The song as it is kept: without what ties it to the list it was taken from.
fn kept(song: &Value) -> Option<(String, String)> {
    let id = song["id"].as_str().filter(|id| !id.is_empty())?.to_string();
    let mut song = song.clone();
    let o = song.as_object_mut()?;
    o.remove("playlistId");
    o.remove("setVideoId");
    Some((id, song.to_string()))
}

fn put(tx: &Transaction, list: &str, songs: &[Value]) -> Done<usize> {
    let find = "SELECT 1 FROM songs WHERE list = ?1 AND video_id = ?2";
    let last = "SELECT COALESCE(MAX(pos), 0) FROM songs WHERE list = ?1";
    let mut pos: i64 = tx.query_row(last, [list], |r| r.get(0)).map_err(told)?;
    let mut added = 0;
    for (id, item) in songs.iter().filter_map(kept) {
        let there = tx.query_row(find, [list, &id], |_| Ok(())).optional();
        if there.map_err(told)?.is_some() {
            continue;
        }
        pos += 1;
        added += 1;
        let new = "INSERT INTO songs (list, pos, video_id, item) VALUES (?1, ?2, ?3, ?4)";
        tx.execute(new, params![list, pos, id, item])
            .map_err(told)?;
    }
    Ok(added)
}

fn touch(tx: &Transaction, list: &str) -> Done<()> {
    let set = "UPDATE lists SET changed = ?2 WHERE id = ?1";
    match tx.execute(set, params![list, now()]).map_err(told)? {
        0 => Err("プレイリストが見つかりませんでした".into()),
        _ => Ok(()),
    }
}

impl LocalLists {
    pub fn open(path: &Path) -> Done<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        Self::with(Connection::open(path).map_err(told)?)
    }

    /// Gone when the program ends; for tests and fixed contents.
    pub fn in_memory() -> Done<Self> {
        Self::with(Connection::open_in_memory().map_err(told)?)
    }

    fn with(conn: Connection) -> Done<Self> {
        conn.execute_batch(
            "
            PRAGMA busy_timeout = 5000;
            PRAGMA journal_mode = WAL;
            PRAGMA temp_store = MEMORY;
            CREATE TABLE IF NOT EXISTS lists (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                about TEXT NOT NULL,
                made INTEGER NOT NULL,
                changed INTEGER NOT NULL
            );
            -- `entry` tells two of the same song apart, as YouTube Music's setVideoId does.
            CREATE TABLE IF NOT EXISTS songs (
                entry INTEGER PRIMARY KEY AUTOINCREMENT,
                list TEXT NOT NULL,
                pos INTEGER NOT NULL,
                video_id TEXT NOT NULL,
                item TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS songs_of_list ON songs(list, pos);
            ",
        )
        .map_err(told)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn change<T>(&self, f: impl FnOnce(&Transaction) -> Done<T>) -> Done<T> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(told)?;
        let done = f(&tx)?;
        tx.commit().map_err(told)?;
        Ok(done)
    }

    /// The lists as cards, the one changed last first.
    pub fn all(&self) -> Done<Vec<Value>> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let ask = "SELECT id, title,
                (SELECT COUNT(*) FROM songs WHERE list = lists.id),
                (SELECT item FROM songs WHERE list = lists.id ORDER BY pos LIMIT 1)
            FROM lists ORDER BY changed DESC, id DESC";
        let mut ask = conn.prepare_cached(ask).map_err(told)?;
        let card = |r: &rusqlite::Row| {
            let (id, title, songs): (String, String, i64) = (r.get(0)?, r.get(1)?, r.get(2)?);
            let first: Option<String> = r.get(3)?;
            let first: Value = first
                .and_then(|f| serde_json::from_str(&f).ok())
                .unwrap_or_default();
            Ok(
                json!({ "kind": "playlist", "id": id, "title": title, "local": true,
                "subtitle": format!("{LOCAL_LABEL} • {songs}曲"),
                "thumbnail": first["thumbnail"].as_str().unwrap_or("") }),
            )
        };
        let rows = ask.query_map([], card).map_err(told)?;
        rows.collect::<Result<_, _>>().map_err(told)
    }

    /// The list as a page.
    pub fn page(&self, id: &str) -> Done<Value> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let head = "SELECT title, about FROM lists WHERE id = ?1";
        let head = conn.query_row(head, [id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        });
        let (title, about) = head
            .optional()
            .map_err(told)?
            .ok_or("プレイリストが見つかりませんでした")?;
        let ask = "SELECT entry, item FROM songs WHERE list = ?1 ORDER BY pos";
        let mut ask = conn.prepare_cached(ask).map_err(told)?;
        let row = |r: &rusqlite::Row| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?));
        let rows = ask.query_map([id], row).map_err(told)?;
        let mut items = vec![];
        for row in rows {
            let (entry, item) = row.map_err(told)?;
            let mut item: Value = serde_json::from_str(&item).map_err(|e| e.to_string())?;
            item["playlistId"] = id.into();
            item["setVideoId"] = entry.to_string().into();
            items.push(item);
        }
        let count = summary(items.len(), items.iter().map(length).sum());
        Ok(
            json!({ "kind": "playlist", "title": title, "description": about, "owned": true,
            "local": true, "subtitle": format!("{LOCAL_LABEL} • {count}"),
            "thumbnail": items.first().map_or("", |v| v["thumbnail"].as_str().unwrap_or("")),
            "playAll": items.first(), "sections": [{ "title": "収録曲", "items": items }] }),
        )
    }

    /// The lists that have all of these songs.
    pub fn having(&self, songs: &[String]) -> Done<HashSet<String>> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut ask = conn
            .prepare_cached("SELECT DISTINCT list FROM songs WHERE video_id = ?1")
            .map_err(told)?;
        let mut all: Option<HashSet<String>> = None;
        for song in songs {
            let rows = ask.query_map([song], |r| r.get(0)).map_err(told)?;
            let these = rows.collect::<Result<HashSet<String>, _>>().map_err(told)?;
            all = Some(match all {
                Some(a) => &a & &these,
                None => these,
            });
        }
        Ok(all.unwrap_or_default())
    }

    /// The new list's id. A song that is there twice is only taken once.
    pub fn create(&self, title: &str, about: &str, songs: &[Value]) -> Done<String> {
        self.change(|tx| {
            let mut at = now();
            loop {
                let id = format!("{MARK}{at:x}");
                let new = "INSERT OR IGNORE INTO lists VALUES (?1, ?2, ?3, ?4, ?4)";
                let made = tx.execute(new, params![id, title.trim(), about.trim(), at]);
                if made.map_err(told)? == 1 {
                    put(tx, &id, songs)?;
                    return Ok(id);
                }
                at += 1;
            }
        })
    }

    /// Puts songs at the end, but for those the list has already; how many that were.
    pub fn add(&self, id: &str, songs: &[Value]) -> Done<usize> {
        self.change(|tx| {
            touch(tx, id)?;
            put(tx, id, songs)
        })
    }

    /// Takes out songs by their places, or wherever they are when the place is empty.
    pub fn remove(&self, id: &str, songs: &[(String, String)]) -> Done<()> {
        self.change(|tx| {
            touch(tx, id)?;
            for (song, place) in songs {
                let gone = if place.is_empty() {
                    tx.execute(
                        "DELETE FROM songs WHERE list = ?1 AND video_id = ?2",
                        [id, song],
                    )
                } else {
                    tx.execute(
                        "DELETE FROM songs WHERE list = ?1 AND entry = CAST(?2 AS INTEGER)",
                        [id, place],
                    )
                };
                gone.map_err(told)?;
            }
            Ok(())
        })
    }

    /// Puts an entry before another one, or at the end.
    pub fn arrange(&self, id: &str, place: &str, before: Option<&str>) -> Done<()> {
        const GONE: &str = "曲が見つかりませんでした";
        let number = |p: &str| p.parse::<i64>().map_err(|_| GONE.to_string());
        let (place, before) = (number(place)?, before.map(number).transpose()?);
        if before == Some(place) {
            return Ok(());
        }
        self.change(|tx| {
            touch(tx, id)?;
            let mut order: Vec<i64> = {
                let ask = "SELECT entry FROM songs WHERE list = ?1 ORDER BY pos";
                let mut ask = tx.prepare(ask).map_err(told)?;
                let rows = ask.query_map([id], |r| r.get(0)).map_err(told)?;
                rows.collect::<Result<_, _>>().map_err(told)?
            };
            let from = order.iter().position(|e| *e == place).ok_or(GONE)?;
            order.remove(from);
            let to = match before {
                Some(b) => order.iter().position(|e| *e == b).ok_or(GONE)?,
                None => order.len(),
            };
            order.insert(to, place);
            let mut set = tx
                .prepare("UPDATE songs SET pos = ?2 WHERE entry = ?1")
                .map_err(told)?;
            for (i, entry) in order.iter().enumerate() {
                set.execute(params![entry, i as i64 + 1]).map_err(told)?;
            }
            Ok(())
        })
    }

    pub fn describe(&self, id: &str, title: Option<&str>, about: Option<&str>) -> Done<()> {
        self.change(|tx| {
            touch(tx, id)?;
            let set = "UPDATE lists SET title = COALESCE(?2, title), about = COALESCE(?3, about)
                WHERE id = ?1";
            tx.execute(set, params![id, title.map(str::trim), about.map(str::trim)])
                .map_err(told)?;
            Ok(())
        })
    }

    pub fn delete(&self, id: &str) -> Done<()> {
        self.change(|tx| {
            touch(tx, id)?;
            tx.execute("DELETE FROM songs WHERE list = ?1", [id])
                .map_err(told)?;
            tx.execute("DELETE FROM lists WHERE id = ?1", [id])
                .map_err(told)?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> Value {
        json!({ "id": id, "title": id.to_uppercase(), "kind": "song", "durationSecs": 61,
            "thumbnail": format!("{id}.jpg"), "playlistId": "PLold", "setVideoId": "old" })
    }
    fn songs(ids: &str) -> Vec<Value> {
        ids.chars().map(|c| song(&c.to_string())).collect()
    }
    fn items(l: &LocalLists, id: &str) -> Vec<Value> {
        let page = l.page(id).unwrap();
        page["sections"][0]["items"].as_array().unwrap().clone()
    }
    fn order(l: &LocalLists, id: &str) -> String {
        let all = items(l, id);
        all.iter().map(|v| v["id"].as_str().unwrap()).collect()
    }
    fn place(l: &LocalLists, id: &str, song: &str) -> String {
        let all = items(l, id);
        let v = all.iter().find(|v| v["id"] == song).unwrap();
        v["setVideoId"].as_str().unwrap().into()
    }

    #[test]
    fn a_list_is_made_filled_and_emptied() {
        let l = LocalLists::in_memory().unwrap();
        let id = l.create(" 夜 ", "", &songs("aba")).unwrap();
        assert!(is_local_list(&id) && !is_local_list("PLabc") && !is_local_list("VLPLabc"));
        assert_eq!(order(&l, &id), "ab");
        assert_eq!(l.add(&id, &songs("bcd")), Ok(2));
        assert_eq!(order(&l, &id), "abcd");
        let page = l.page(&id).unwrap();
        assert_eq!(page["title"], "夜");
        assert_eq!(page["subtitle"], "この端末だけ • 4曲 • 4:04");
        assert_eq!(page["thumbnail"], "a.jpg");
        let first = &page["sections"][0]["items"][0];
        assert_eq!(first["playlistId"], id.as_str());
        assert_ne!(first["setVideoId"], "old");
        l.remove(&id, &[("a".into(), place(&l, &id, "a"))]).unwrap();
        l.remove(&id, &[("c".into(), String::new())]).unwrap();
        assert_eq!(order(&l, &id), "bd");
        l.delete(&id).unwrap();
        assert!(l.page(&id).is_err() && l.add(&id, &songs("a")).is_err());
        assert!(l.all().unwrap().is_empty());
    }

    #[test]
    fn songs_change_places() {
        let l = LocalLists::in_memory().unwrap();
        let id = l.create("x", "", &songs("abcde")).unwrap();
        let at = |s: &str| place(&l, &id, s);
        l.arrange(&id, &at("b"), Some(&at("e"))).unwrap();
        assert_eq!(order(&l, &id), "acdbe");
        l.arrange(&id, &at("a"), None).unwrap();
        assert_eq!(order(&l, &id), "cdbea");
        l.arrange(&id, &at("a"), Some(&at("c"))).unwrap();
        assert_eq!(order(&l, &id), "acdbe");
        // Nothing changes when one of them is gone.
        assert!(l.arrange(&id, &at("a"), Some("999")).is_err());
        assert_eq!(order(&l, &id), "acdbe");
        // A new song still goes to the end.
        l.add(&id, &songs("f")).unwrap();
        assert_eq!(order(&l, &id), "acdbef");
    }

    #[test]
    fn the_cards_say_which_was_changed_last_and_what_is_inside() {
        let l = LocalLists::in_memory().unwrap();
        let a = l.create("a", "", &songs("xy")).unwrap();
        let b = l.create("b", "", &songs("y")).unwrap();
        l.describe(&a, Some("A"), None).unwrap();
        let all = l.all().unwrap();
        assert_eq!(all[0]["title"], "A");
        assert_eq!(all[0]["subtitle"], "この端末だけ • 2曲");
        let having = |ids: &str| {
            let ids: Vec<String> = ids.chars().map(String::from).collect();
            l.having(&ids).unwrap()
        };
        assert_eq!(having("y"), HashSet::from([a.clone(), b]));
        assert_eq!(having("xy"), HashSet::from([a]));
        assert!(having("xz").is_empty() && having("").is_empty());
    }

    #[test]
    fn lists_are_there_again_the_next_time() {
        let dir = std::env::temp_dir().join(format!("lunar-lists-{}", now()));
        let path = dir.join("playlists.db");
        let id = {
            let l = LocalLists::open(&path).unwrap();
            l.create("x", "y", &songs("ab")).unwrap()
        };
        let l = LocalLists::open(&path).unwrap();
        assert_eq!(order(&l, &id), "ab");
        assert_eq!(l.page(&id).unwrap()["description"], "y");
        drop(l);
        let _ = std::fs::remove_dir_all(dir);
    }
}
