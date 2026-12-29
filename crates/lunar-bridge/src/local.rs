//! The commands about playlists when they are for one that is only on this phone.
use llm_storage::{is_local_list, LocalLists};
use serde_json::{json, Value};

use crate::{done, fail, page, text, video_ids};

fn answer(l: &LocalLists, cmd: &str, a: &Value) -> Result<Value, String> {
    let id = text(a, "id");
    let songs = || a["songs"].as_array().cloned().unwrap_or_default();
    let title = text(a, "title").trim();
    Ok(done(match cmd {
        "playlist" => return l.page(id).map(page),
        "playlist_create" if title.is_empty() => Err("タイトルを入力してください".into()),
        "playlist_create" => {
            let id = l.create(title, text(a, "description"), &songs())?;
            return Ok(json!({ "ok": true, "id": id }));
        }
        "playlist_add" => l.add(id, &songs()).map(|_| ()),
        "playlist_remove" => {
            let entries = a["entries"].as_array().into_iter().flatten();
            let mut gone: Vec<(String, String)> = entries
                .map(|e| (text(e, "id").into(), text(e, "setVideoId").into()))
                .collect();
            if gone.is_empty() {
                gone.extend(video_ids(a).into_iter().map(|v| (v, String::new())));
            }
            l.remove(id, &gone)
        }
        "playlist_move" => {
            let before = Some(text(a, "before")).filter(|b| !b.is_empty());
            l.arrange(id, text(a, "setVideoId"), before)
        }
        "playlist_rename" if title.is_empty() => Err("対象が不正です".into()),
        "playlist_rename" => l.describe(id, Some(title), None),
        "playlist_describe" => l.describe(id, None, Some(text(a, "description"))),
        "playlist_delete" => l.delete(id),
        _ => Err("対象が不正です".into()),
    }))
}

/// The answer, unless the command is about something else. YouTube Music is not asked.
pub fn call(l: Option<&LocalLists>, cmd: &str, a: &Value) -> Option<Value> {
    let new = cmd == "playlist_create" && a["local"] == true;
    if !new && !(cmd.starts_with("playlist") && is_local_list(text(a, "id"))) {
        return None;
    }
    let l = l.ok_or("この端末のプレイリストを開けませんでした".to_string());
    Some(l.and_then(|l| answer(l, cmd, a)).unwrap_or_else(fail))
}

/// The cards of all lists here, and for some songs whether each has them all.
pub fn cards(l: Option<&LocalLists>, songs: Option<&[String]>) -> Vec<Value> {
    let Some(l) = l else { return vec![] };
    let mut all = l.all().unwrap_or_default();
    if let Some(having) = songs.and_then(|s| l.having(s).ok()) {
        for v in &mut all {
            v["has"] = having.contains(text(v, "id")).into();
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_for_a_list_here_is_answered() {
        let l = LocalLists::in_memory().unwrap();
        let call = |cmd: &str, a: Value| super::call(Some(&l), cmd, &a);
        assert!(call("playlist", json!({ "id": "VLPLabc" })).is_none());
        assert!(call("playlist_create", json!({ "title": "x" })).is_none());
        assert!(call("search", json!({ "id": "LOCAL_1" })).is_none());

        let song = |id: &str| json!({ "id": id, "title": id, "kind": "song" });
        let (a, b) = ("aaaaaaaaaaa", "bbbbbbbbbbb");
        let made = json!({ "title": "x", "local": true, "songs": [song(a)] });
        let made = call("playlist_create", made).unwrap();
        let id = text(&made, "id");
        let add = json!({ "id": id, "videoIds": [b], "songs": [song(b)] });
        assert_eq!(call("playlist_add", add).unwrap()["ok"], true);
        let items = || {
            let p = call("playlist", json!({ "id": id })).unwrap();
            let items = p["page"]["sections"][0]["items"].as_array().unwrap().clone();
            items
        };
        let [first, second] = &items()[..] else { panic!() };
        let to = json!({ "id": id, "setVideoId": second["setVideoId"], "before": first["setVideoId"] });
        call("playlist_move", to).unwrap();
        assert_eq!(items()[0]["id"], b);
        let have = |s: &str| cards(Some(&l), Some(&[s.to_string()]))[0]["has"].clone();
        assert_eq!((have(a), have("ccccccccccc")), (json!(true), json!(false)));
        let entry = json!({ "id": a, "setVideoId": first["setVideoId"] });
        call("playlist_remove", json!({ "id": id, "videoIds": [a], "entries": [entry] })).unwrap();
        call("playlist_remove", json!({ "id": id, "videoIds": [b] })).unwrap();
        assert!(items().is_empty());
        assert_eq!(call("playlist_keep", json!({ "id": id })).unwrap()["ok"], false);
        call("playlist_delete", json!({ "id": id })).unwrap();
        assert!(cards(Some(&l), None).is_empty());
        assert_eq!(super::call(None, "playlist", &json!({ "id": id })).unwrap()["ok"], false);
    }
}
