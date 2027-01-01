//! Reads the sync folder of WinPaste, the clipboard manager: same encryption
//! as ours, one sealed snapshot per computer (`devices/<id>.wps`), merged the
//! way WinPaste does, the most recent change winning item by item.
//!
//! The phone is one more device, whose file is an outbox: the texts copied on
//! it, and the changes made there to those of the computers, until a computer
//! has taken them. A change is kept as such ("pinned") and applied to the
//! latest version of the text, so that it never brings an old one back.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const CHECK: &[u8] = b"winpaste-sync-v1";

/// The key of a WinPaste folder, from its `meta.json` and passphrase.
pub fn join(meta_json: &[u8], passphrase: &str) -> Result<[u8; 32], String> {
    crate::join_checked(meta_json, passphrase, CHECK)
}

#[derive(Serialize, Deserialize, Clone)]
struct Item {
    id: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    meta: String,
    #[serde(default)]
    hash: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    html: String,
    #[serde(default)]
    folder_id: Option<String>,
    #[serde(default)]
    pinned: bool,
    #[serde(default)]
    created_at: i64,
    #[serde(default)]
    updated_at: i64,
    #[serde(default)]
    deleted: bool,
    #[serde(default)]
    title: String,
}

#[derive(Deserialize, Clone)]
struct Dir {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    created_at: i64,
    #[serde(default)]
    updated_at: i64,
    #[serde(default)]
    deleted: bool,
    #[serde(default)]
    parent_id: Option<String>,
}

#[derive(Deserialize)]
struct Snapshot {
    #[serde(default)]
    v: u32,
    #[serde(default)]
    items: Vec<Item>,
    #[serde(default)]
    folders: Vec<Dir>,
}

/// A text or an image copied on a computer.
pub struct Clip {
    pub id: String,
    pub title: String,
    pub text: String,
    pub pinned: bool,
    /// With a formatting that only the computers show.
    pub rich: bool,
    /// The name of its file in `blobs`, if it is an image (`text` is then empty).
    pub image: Option<String>,
    /// "1920 × 1080" for an image.
    pub size: String,
    pub created_at: i64,
    folder: Option<String>,
    /// Title and text without capitals or accents, for the search.
    plain: String,
}

impl Clip {
    pub fn filed(&self) -> bool {
        self.folder.is_some()
    }
}

pub struct Folder {
    pub id: String,
    pub name: String,
    parent: Option<String>,
}

/// What to show: everything, the pinned ones, or a folder with those inside it.
pub enum Scope<'a> {
    Recent,
    Pinned,
    Folder(&'a str),
}

#[derive(Default)]
pub struct Clips {
    clips: Vec<Clip>,
    folders: Vec<Folder>,
}

impl Clips {
    /// Opens the sealed snapshots and merges them, with what waits on the
    /// phone (`own`, or empty). Those that cannot be read are left out; `Err`
    /// only when there are some and none can be read.
    pub fn open(key: &[u8; 32], files: &[Vec<u8>], own: &[u8]) -> Result<Self, String> {
        let mut all = All::read(key, files);
        if let (Some(e), true) = (all.error.take(), all.read == 0) {
            return Err(e);
        }
        Waiting::read(key, own).apply(&mut all.items);
        Ok(Self::show(all))
    }

    fn show(all: All) -> Self {
        let mut dirs: Vec<Dir> = all.dirs.into_values().filter(|d| !d.deleted).collect();
        dirs.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
        let folders = dirs.into_iter().map(|d| Folder { id: d.id, name: d.name, parent: d.parent_id }).collect();

        let mut live: Vec<Item> = all.items.into_values().filter(Item::shown).collect();
        live.sort_by(|a, b| (b.created_at, &b.id).cmp(&(a.created_at, &a.id)));
        // The same text copied on two devices, or with and without its formatting: once, unless it was filed.
        let kept: HashSet<String> = live.iter().filter(|i| i.filed()).map(|i| i.content().to_string()).collect();
        let mut seen = HashSet::new();
        live.retain(|i| i.filed() || (!kept.contains(i.content()) && seen.insert(i.content().to_string())));
        let clips = live
            .into_iter()
            .map(|i| Clip {
                plain: plain(&format!("{} {}{}", i.title, i.text, if i.kind == "image" { "image" } else { "" })),
                id: i.id,
                title: i.title,
                text: i.text,
                pinned: i.pinned,
                rich: !i.html.is_empty(),
                size: if i.kind == "image" { i.meta } else { String::new() },
                image: (i.kind == "image").then(|| format!("{}.png.enc", i.hash)),
                created_at: i.created_at,
                folder: i.folder_id,
            })
            .collect();
        Self { clips, folders }
    }

    pub fn len(&self) -> usize {
        self.clips.len()
    }

    pub fn is_empty(&self) -> bool {
        self.clips.is_empty()
    }

    /// The folders holding at least one text, in the order of WinPaste.
    pub fn folders(&self) -> Vec<&Folder> {
        self.folders.iter().filter(|f| self.clips.iter().any(|c| self.inside(c, &f.id))).collect()
    }

    fn inside(&self, c: &Clip, folder: &str) -> bool {
        c.folder.as_deref().is_some_and(|f| f == folder || self.folders.iter().any(|d| d.id == f && d.parent.as_deref() == Some(folder)))
    }

    /// The most recent first; every word of the query must be somewhere in the title or the text.
    pub fn list(&self, query: &str, scope: Scope, limit: usize) -> Vec<&Clip> {
        let query = plain(query);
        let words: Vec<&str> = query.split_whitespace().collect();
        self.clips
            .iter()
            .filter(|c| match scope {
                Scope::Recent => true,
                Scope::Pinned => c.pinned,
                Scope::Folder(f) => self.inside(c, f),
            })
            .filter(|c| words.iter().all(|w| c.plain.contains(w)))
            .take(limit)
            .collect()
    }

    pub fn get(&self, id: &str) -> Option<&Clip> {
        self.clips.iter().find(|c| c.id == id)
    }

    /// Every folder, those inside another right after it: (id, name, inside another).
    pub fn all_folders(&self) -> Vec<(&str, &str, bool)> {
        let top = |f: &&Folder| f.parent.as_ref().is_none_or(|p| !self.folders.iter().any(|o| o.id == *p));
        self.folders
            .iter()
            .filter(top)
            .flat_map(|t| [(&*t.id, &*t.name, false)].into_iter().chain(self.folders.iter().filter(|f| f.parent.as_deref() == Some(&t.id)).map(|f| (&*f.id, &*f.name, true))))
            .collect()
    }
}

impl Item {
    /// Files cannot be written in a field.
    fn shown(&self) -> bool {
        !self.deleted
            && match self.kind.as_str() {
                // Its hash is the name of a file to fetch: never a path.
                "image" => !self.hash.is_empty() && self.hash.bytes().all(|b| b.is_ascii_alphanumeric()),
                "files" => false,
                _ => !self.text.trim().is_empty(),
            }
    }

    /// What makes two items the same one.
    fn content(&self) -> &str {
        if self.kind == "image" { &self.hash } else { &self.text }
    }

    fn filed(&self) -> bool {
        self.pinned || self.folder_id.is_some()
    }

    /// As WinPaste does when the text is changed: the formatting is lost.
    fn write(&mut self, text: String) {
        self.meta = text.chars().count().to_string();
        self.hash = sha(&text);
        self.html = String::new();
        self.text = text;
    }
}

/// The snapshots of the computers, merged.
#[derive(Default)]
struct All {
    items: HashMap<String, Item>,
    dirs: HashMap<String, Dir>,
    read: usize,
    error: Option<String>,
}

impl All {
    fn read(key: &[u8; 32], files: &[Vec<u8>]) -> Self {
        let mut all = Self::default();
        for f in files {
            match crate::decrypt(key, f).and_then(|b| serde_json::from_slice::<Snapshot>(&b).map_err(|_| "E:sync_format".to_string())) {
                Ok(s) => {
                    all.read += 1;
                    all.add(s);
                }
                Err(e) => all.error = all.error.or(Some(e)),
            }
        }
        all
    }

    fn add(&mut self, s: Snapshot) {
        // Versions before 2 know neither titles nor subfolders: their silence erases nothing.
        let modern = s.v >= 2;
        for mut i in s.items {
            match self.items.get_mut(&i.id) {
                Some(old) if i.updated_at > old.updated_at => {
                    if !modern {
                        i.title = std::mem::take(&mut old.title);
                    }
                    *old = i;
                }
                Some(old) => {
                    if modern && old.title.is_empty() && !i.title.is_empty() && i.updated_at == old.updated_at {
                        old.title = i.title;
                    }
                }
                None => {
                    self.items.insert(i.id.clone(), i);
                }
            }
        }
        for mut d in s.folders {
            match self.dirs.get_mut(&d.id) {
                Some(old) if d.updated_at > old.updated_at => {
                    if !modern {
                        d.parent_id = old.parent_id.take();
                    }
                    *old = d;
                }
                Some(_) => {}
                None => {
                    self.dirs.insert(d.id.clone(), d);
                }
            }
        }
    }
}

// --- The outbox of the phone ------------------------------------------------

/// A copy waits this long for a computer. Shorter than the 30 days WinPaste
/// remembers a deletion, so that a deleted text does not come back.
const WAIT_MS: i64 = 20 * 24 * 3600 * 1000;
const MAX_WAITING: usize = 300;

/// What the user does to a text on the phone.
pub enum Action {
    /// Copied again: back to the top.
    Copy,
    Pin(bool),
    File(Option<String>),
    /// The title, and the text if it changed.
    Edit(String, Option<String>),
    Delete,
    Restore,
}

/// What changed on the phone in a text of a computer.
#[derive(Serialize, Deserialize, Default, Clone)]
struct Change {
    at: i64,
    #[serde(default)]
    copied: Option<i64>,
    #[serde(default)]
    pinned: Option<bool>,
    /// An empty name: out of its folder.
    #[serde(default)]
    folder: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    deleted: Option<bool>,
}

impl Change {
    fn add(&mut self, action: Action, now: i64) {
        self.at = now;
        match action {
            Action::Copy => self.copied = Some(now),
            Action::Pin(on) => self.pinned = Some(on),
            Action::File(f) => self.folder = Some(f.unwrap_or_default()),
            Action::Edit(title, text) => {
                self.title = Some(title.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect());
                self.text = text.or(self.text.take());
            }
            Action::Delete => self.deleted = Some(true),
            Action::Restore => self.deleted = Some(false),
        }
    }

    fn apply(&self, i: &mut Item) {
        i.updated_at = self.at;
        if let Some(t) = self.copied {
            i.created_at = i.created_at.max(t);
        }
        if let Some(p) = self.pinned {
            i.pinned = p;
        }
        if let Some(f) = &self.folder {
            i.folder_id = Some(f.clone()).filter(|f| !f.is_empty());
        }
        if let Some(t) = &self.title {
            i.title = t.clone();
        }
        if let Some(t) = self.text.as_ref().filter(|_| i.kind != "image") {
            i.write(t.clone());
        }
        if let Some(d) = self.deleted {
            i.deleted = d;
        }
    }
}

/// What the phone keeps. Its `items` are read as those of a snapshot too.
#[derive(Serialize, Deserialize, Default)]
struct Waiting {
    #[serde(default)]
    items: Vec<Item>,
    #[serde(default)]
    changes: HashMap<String, Change>,
}

impl Waiting {
    fn read(key: &[u8; 32], own: &[u8]) -> Self {
        crate::decrypt(key, own).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn seal(&self, key: &[u8; 32]) -> Result<Vec<u8>, String> {
        crate::encrypt(key, &serde_json::to_vec(self).map_err(|e| e.to_string())?)
    }

    /// The texts of the computers as the phone left them, with its own.
    fn apply(&self, items: &mut HashMap<String, Item>) {
        for (id, c) in &self.changes {
            if let Some(i) = items.get_mut(id).filter(|i| i.updated_at < c.at) {
                c.apply(i);
            }
        }
        for i in &self.items {
            if items.get(&i.id).is_none_or(|o| o.updated_at < i.updated_at) {
                items.insert(i.id.clone(), i.clone());
            }
        }
    }

    fn act(&mut self, all: &All, id: &str, action: Action, now: i64) {
        if let Some(i) = self.items.iter_mut().find(|i| i.id == id) {
            let mut c = Change::default();
            c.add(action, now.max(i.updated_at + 1));
            c.apply(i);
        } else if let Some(i) = all.items.get(id) {
            // Later than the change before it, even if the clock of that computer is ahead.
            self.changes.entry(id.into()).or_default().add(action, now.max(i.updated_at + 1));
        }
    }

    /// Drops what the computers have taken, or changed since.
    fn settle(&mut self, all: &All, now: i64) {
        self.changes.retain(|id, c| now - c.at < WAIT_MS && all.items.get(id).is_some_and(|o| o.updated_at < c.at));
        self.items.retain(|i| now - i.updated_at < WAIT_MS && all.items.get(&i.id).is_none_or(|o| o.updated_at < i.updated_at));
        // Copied here, and on a computer too before they met.
        for i in std::mem::take(&mut self.items) {
            let simple = !i.deleted && !i.filed() && i.title.is_empty() && !all.items.contains_key(&i.id);
            let same = || all.items.values().filter(|o| o.text == i.text);
            if simple && same().any(|o| o.deleted && o.updated_at > i.created_at) && !same().any(Item::shown) {
                continue;
            }
            match same().filter(|o| o.shown()).max_by_key(|o| (o.filed(), o.created_at)) {
                Some(o) if simple => {
                    if o.created_at < i.created_at {
                        let at = i.created_at.max(o.updated_at + 1);
                        self.changes.entry(o.id.clone()).or_default().add(Action::Copy, at);
                    }
                }
                _ => self.items.push(i),
            }
        }
    }
}

/// What is waiting: all of it, and the part the computers must receive.
pub struct Outbox {
    pub kept: Vec<u8>,
    pub send: Vec<u8>,
    /// Changes with the texts to send (`send` differs each time it is sealed).
    pub mark: String,
    /// Some texts of the computers are changed: read their files again before sending.
    pub changes: bool,
}

fn sha(text: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// A text was copied on the phone: added to what is waiting (`own`, empty the
/// first time), or back to the top if it was there, as on a computer.
pub fn copied(key: &[u8; 32], own: &[u8], files: &[Vec<u8>], text: &str, now: i64) -> Result<Vec<u8>, String> {
    let mut w = Waiting::read(key, own);
    let all = All::read(key, files);
    let mut items = all.items.clone();
    w.apply(&mut items);
    let there = items.values().filter(|i| i.shown() && i.text == text).max_by_key(|i| (i.filed(), i.created_at)).map(|i| i.id.clone());
    if let Some(id) = there {
        w.act(&all, &id, Action::Copy, now);
    } else {
        let t = text.trim();
        let link = (t.starts_with("http://") || t.starts_with("https://")) && !t.contains(char::is_whitespace);
        let mut i = Item {
            id: uuid()?,
            kind: if link { "link" } else { "text" }.into(),
            text: String::new(),
            meta: String::new(),
            hash: String::new(),
            source: "Android".into(),
            html: String::new(),
            folder_id: None,
            pinned: false,
            created_at: now,
            updated_at: now,
            deleted: false,
            title: String::new(),
        };
        i.write(text.into());
        w.items.push(i);
        w.items.sort_by_key(|i| std::cmp::Reverse(i.created_at));
        w.items.truncate(MAX_WAITING);
    }
    w.seal(key)
}

/// Does something to a text, from the phone.
pub fn act(key: &[u8; 32], own: &[u8], files: &[Vec<u8>], id: &str, action: Action, now: i64) -> Result<Vec<u8>, String> {
    let mut w = Waiting::read(key, own);
    w.act(&All::read(key, files), id, action, now);
    w.seal(key)
}

/// Sorts what is waiting, given the files of the computers.
pub fn outbox(key: &[u8; 32], own: &[u8], device: &str, files: &[Vec<u8>], now: i64) -> Result<Outbox, String> {
    let mut w = Waiting::read(key, own);
    let all = All::read(key, files);
    w.settle(&all, now);
    let mut items = w.items.clone();
    for (id, c) in &w.changes {
        if let Some(mut i) = all.items.get(id).cloned() {
            c.apply(&mut i);
            items.push(i);
        }
    }
    items.sort_by(|a, b| a.id.cmp(&b.id));
    let mark = items.iter().map(|i| format!("{}@{}", i.id, i.updated_at)).collect::<Vec<_>>().join(",");
    let snapshot = serde_json::json!({ "v": 2, "device": device, "items": items, "folders": [], "settings": null });
    Ok(Outbox {
        kept: w.seal(key)?,
        send: crate::encrypt(key, snapshot.to_string().as_bytes())?,
        mark: if mark.is_empty() { mark } else { sha(&mark) },
        changes: !w.changes.is_empty(),
    })
}

fn uuid() -> Result<String, String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| e.to_string())?;
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let h: String = b.iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]))
}

/// Small letters, without the accents of French and its neighbours.
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' => out.push('a'),
            'ç' | 'č' | 'ć' => out.push('c'),
            'é' | 'è' | 'ê' | 'ë' | 'ę' | 'ě' => out.push('e'),
            'î' | 'ï' | 'í' | 'ì' => out.push('i'),
            'ñ' | 'ń' => out.push('n'),
            'ô' | 'ö' | 'ó' | 'ò' | 'õ' | 'ø' => out.push('o'),
            'ù' | 'û' | 'ü' | 'ú' => out.push('u'),
            'ÿ' | 'ý' => out.push('y'),
            'œ' => out.push_str("oe"),
            'æ' => out.push_str("ae"),
            '’' => out.push('\''),
            '\u{300}'..='\u{36f}' => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn item(id: &str, text: &str, at: i64) -> Value {
        json!({"id": id, "kind": "text", "text": text, "meta": "", "hash": format!("h-{text}"), "source": "Code.exe", "folder_id": null,
               "pinned": false, "created_at": at, "updated_at": at, "deleted": false, "html": "", "title": ""})
    }

    fn with(mut v: Value, changes: Value) -> Value {
        for (k, x) in changes.as_object().unwrap() {
            v[k] = x.clone();
        }
        v
    }

    fn open(snapshots: &[Value]) -> Clips {
        let key = [7u8; 32];
        let files: Vec<Vec<u8>> = snapshots.iter().map(|s| crate::encrypt(&key, &serde_json::to_vec(s).unwrap()).unwrap()).collect();
        Clips::open(&key, &files, &[]).unwrap()
    }

    fn snap(v: u32, items: Vec<Value>, folders: Vec<Value>) -> Value {
        json!({"v": v, "device": "pc", "items": items, "folders": folders, "settings": {"layout": "bottom"}})
    }

    fn texts(c: &Clips, q: &str, s: Scope) -> Vec<String> {
        c.list(q, s, 100).iter().map(|c| c.text.clone()).collect()
    }

    #[test]
    fn the_most_recent_change_wins() {
        let a = snap(2, vec![item("1", "un", 10), item("2", "deux", 20), item("3", "trois", 30)], vec![]);
        let b = snap(2, vec![with(item("1", "un", 10), json!({"pinned": true, "updated_at": 50})), with(item("2", "deux", 20), json!({"deleted": true, "updated_at": 60}))], vec![]);
        for c in [open(&[a.clone(), b.clone()]), open(&[b, a])] {
            assert_eq!(texts(&c, "", Scope::Recent), ["trois", "un"]);
            assert_eq!(texts(&c, "", Scope::Pinned), ["un"]);
        }
    }

    #[test]
    fn same_text_once() {
        let a = snap(2, vec![item("1", "pareil", 10), with(item("9", "C:\\\\a.pdf", 99), json!({"kind": "files"}))], vec![]);
        let b = snap(2, vec![item("2", "pareil", 20), with(item("3", "pareil", 5), json!({"pinned": true}))], vec![]);
        let c = open(&[a, b]);
        assert_eq!(c.len(), 1);
        assert!(c.list("", Scope::Recent, 9)[0].pinned);
    }

    #[test]
    fn images_are_listed_and_can_be_changed() {
        let image = |id: &str, hash: &str, at: i64| with(item(id, "", at), json!({"kind": "image", "hash": hash, "meta": "640 × 480"}));
        let pc = snap(2, vec![image("1", "aa11", 10), image("2", "aa11", 20), image("3", "bb22", 15), image("4", "../x", 30)], vec![]);
        let c = open(std::slice::from_ref(&pc));
        let found = c.list("image", Scope::Recent, 9);
        assert_eq!(found.iter().map(|c| c.image.clone().unwrap()).collect::<Vec<_>>(), ["aa11.png.enc", "bb22.png.enc"]);
        assert_eq!(found[0].size, "640 × 480");
        // A title, and never a text in place of the image.
        let own = act(&KEY, &[], &[sealed(&pc)], "3", Action::Edit("Plan".into(), Some("x".into())), 100).unwrap();
        let own = act(&KEY, &own, &[sealed(&pc)], "3", Action::Pin(true), 101).unwrap();
        let i = &sent(&outbox(&KEY, &own, "tel", &[sealed(&pc)], 110).unwrap())[0];
        assert_eq!((i.kind.as_str(), i.hash.as_str(), i.meta.as_str(), i.title.as_str(), i.pinned), ("image", "bb22", "640 × 480", "Plan", true));
    }

    #[test]
    fn folders_show_their_subfolders() {
        let dir = |id: &str, parent: Value, at: i64| json!({"id": id, "name": id, "color": "", "created_at": at, "updated_at": at, "deleted": false, "parent_id": parent});
        let a = snap(
            2,
            vec![with(item("1", "dans p", 1), json!({"folder_id": "p"})), with(item("2", "dans c", 2), json!({"folder_id": "c"})), item("3", "ailleurs", 3)],
            vec![dir("p", Value::Null, 1), dir("c", json!("p"), 2), dir("vide", Value::Null, 3)],
        );
        let c = open(&[a]);
        assert_eq!(c.folders().iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["p", "c"]);
        assert_eq!(texts(&c, "", Scope::Folder("p")), ["dans c", "dans p"]);
        assert_eq!(texts(&c, "", Scope::Folder("c")), ["dans c"]);
    }

    #[test]
    fn an_old_version_erases_no_title() {
        let new = snap(2, vec![with(item("1", "iban", 1), json!({"title": "Banque"}))], vec![]);
        let mut old_item = with(item("1", "iban", 1), json!({"pinned": true, "updated_at": 9}));
        old_item.as_object_mut().unwrap().remove("title");
        let c = open(&[new, snap(1, vec![old_item], vec![])]);
        let found = c.list("banque", Scope::Pinned, 9);
        assert_eq!(found[0].title, "Banque");
    }

    #[test]
    fn search_ignores_accents_and_order() {
        let c = open(&[snap(2, vec![item("1", "Réunion à l’école", 1), item("2", "Facture", 2)], vec![])]);
        assert_eq!(texts(&c, "ecole REUNION", Scope::Recent).len(), 1);
        assert_eq!(texts(&c, "l'école", Scope::Recent).len(), 1);
        assert!(texts(&c, "absent", Scope::Recent).is_empty());
        assert_eq!(c.get("2").unwrap().text, "Facture");
    }

    #[test]
    fn a_damaged_file_does_not_hide_the_others() {
        let key = [7u8; 32];
        let good = crate::encrypt(&key, &serde_json::to_vec(&snap(2, vec![item("1", "ok", 1)], vec![])).unwrap()).unwrap();
        assert_eq!(Clips::open(&key, &[vec![0; 60], good.clone()], &[]).unwrap().len(), 1);
        assert_eq!(Clips::open(&[0; 32], &[good], &[]).err().unwrap(), "E:decrypt");
        assert!(Clips::open(&key, &[], &[]).unwrap().is_empty());
    }

    const KEY: [u8; 32] = [7; 32];
    const DAY: i64 = 24 * 3600 * 1000;

    fn sealed(s: &Value) -> Vec<u8> {
        crate::encrypt(&KEY, &serde_json::to_vec(s).unwrap()).unwrap()
    }

    /// What the computers receive.
    fn sent(o: &Outbox) -> Vec<Item> {
        serde_json::from_slice::<Snapshot>(&crate::decrypt(&KEY, &o.send).unwrap()).unwrap().items
    }

    fn sent_texts(o: &Outbox) -> Vec<String> {
        let mut t: Vec<_> = sent(o).into_iter().map(|i| i.text).collect();
        t.sort();
        t
    }

    fn seen(pc: &Value, own: &[u8]) -> Vec<String> {
        texts(&Clips::open(&KEY, &[sealed(pc)], own).unwrap(), "", Scope::Recent)
    }

    #[test]
    fn a_copy_waits_until_a_computer_takes_it() {
        let pc = snap(2, vec![item("1", "du PC", 50)], vec![]);
        let files = [sealed(&pc)];
        let own = copied(&KEY, &[], &files, "du téléphone", 100).unwrap();
        let own = copied(&KEY, &own, &files, "https://a.fr", 200).unwrap();
        assert_eq!(seen(&pc, &own), ["https://a.fr", "du téléphone", "du PC"]);

        let o = outbox(&KEY, &own, "tel", &files, 300).unwrap();
        assert_eq!(sent_texts(&o), ["du téléphone", "https://a.fr"]);
        assert!(!o.changes);
        assert_eq!(outbox(&KEY, &o.kept, "tel", &files, 400).unwrap().mark, o.mark);

        // The computer has taken one, and even deleted it since: it is not sent again.
        let taken = sent(&o).into_iter().find(|i| i.text == "du téléphone").unwrap();
        let pc = snap(2, vec![with(item(&taken.id, "du téléphone", 100), json!({"deleted": true, "updated_at": 350}))], vec![]);
        assert_eq!(sent_texts(&outbox(&KEY, &own, "tel", &[sealed(&pc)], 400).unwrap()), ["https://a.fr"]);
    }

    #[test]
    fn copied_twice_is_there_once() {
        let mut own = vec![];
        for (at, t) in [(1, "a"), (2, "b"), (3, "a")] {
            own = copied(&KEY, &own, &[], t, at).unwrap();
        }
        assert_eq!(texts(&Clips::open(&KEY, &[], &own).unwrap(), "", Scope::Recent), ["a", "b"]);
    }

    #[test]
    fn a_text_of_a_computer_copied_again_comes_back_to_the_top() {
        let pc = snap(2, vec![with(item("1", "connu", 10), json!({"pinned": true, "html": "<b>connu</b>", "title": "T"})), item("2", "autre", 20)], vec![]);
        let own = copied(&KEY, &[], &[sealed(&pc)], "connu", 30).unwrap();
        assert_eq!(seen(&pc, &own), ["connu", "autre"]);
        let o = outbox(&KEY, &own, "tel", &[sealed(&pc)], 40).unwrap();
        let i = &sent(&o)[0];
        assert!(o.changes);
        // Nothing of it is lost.
        assert_eq!((i.id.as_str(), i.created_at, i.updated_at, i.pinned, i.html.as_str(), i.title.as_str(), i.source.as_str()), ("1", 30, 30, true, "<b>connu</b>", "T", "Code.exe"));
        // Deleted on the computer afterwards: gone from the phone too.
        let pc = snap(2, vec![with(item("1", "connu", 10), json!({"deleted": true, "updated_at": 50}))], vec![]);
        let o = outbox(&KEY, &o.kept, "tel", &[sealed(&pc)], 60).unwrap();
        assert!(sent(&o).is_empty() && seen(&pc, &o.kept).is_empty());
        // Copied again after that deletion: a new text.
        let own = copied(&KEY, &o.kept, &[sealed(&pc)], "connu", 70).unwrap();
        assert_eq!(sent_texts(&outbox(&KEY, &own, "tel", &[sealed(&pc)], 80).unwrap()), ["connu"]);
    }

    #[test]
    fn copied_on_both_sides_is_one_text() {
        let own = copied(&KEY, &[], &[], "pareil", 30).unwrap();
        let pc = snap(2, vec![item("1", "pareil", 10)], vec![]);
        let o = outbox(&KEY, &own, "tel", &[sealed(&pc)], 40).unwrap();
        let s = sent(&o);
        assert_eq!((s.len(), s[0].id.as_str(), s[0].created_at), (1, "1", 30));
    }

    #[test]
    fn a_change_applies_to_the_latest_version() {
        let pc = snap(2, vec![item("1", "ancien", 10), item("2", "b", 5)], vec![]);
        let own = act(&KEY, &[], &[sealed(&pc)], "1", Action::Pin(true), 100).unwrap();
        // The text was changed on the computer meanwhile, before the pin.
        let pc = snap(2, vec![with(item("1", "nouveau", 10), json!({"updated_at": 90, "title": "T"}))], vec![]);
        let o = outbox(&KEY, &own, "tel", &[sealed(&pc)], 110).unwrap();
        let i = &sent(&o)[0];
        assert_eq!((i.text.as_str(), i.title.as_str(), i.pinned, i.updated_at), ("nouveau", "T", true, 100));
        // Taken by the computer, or changed there since: no longer sent.
        for at in [100, 120] {
            let pc = snap(2, vec![with(item("1", "nouveau", 10), json!({"updated_at": at}))], vec![]);
            assert!(sent(&outbox(&KEY, &o.kept, "tel", &[sealed(&pc)], 130).unwrap()).is_empty());
        }
    }

    #[test]
    fn every_action_shows_at_once() {
        let dir = json!({"id": "d", "name": "D", "color": "", "created_at": 1, "updated_at": 1, "deleted": false, "parent_id": null});
        let pc = snap(2, vec![with(item("1", "texte", 10), json!({"html": "<i>texte</i>"})), item("2", "b", 20)], vec![dir]);
        let files = [sealed(&pc)];
        let mut own = vec![];
        let mut at = 100;
        let mut go = |a: Action| {
            at += 1;
            own = act(&KEY, &own, &files, "1", a, at).unwrap();
            Clips::open(&KEY, &files, &own).unwrap()
        };
        assert!(go(Action::Pin(true)).get("1").unwrap().pinned);
        assert_eq!(texts(&go(Action::File(Some("d".into()))), "", Scope::Folder("d")), ["texte"]);
        let c = go(Action::Edit("  Mon \n titre ".into(), None));
        assert!(c.get("1").unwrap().rich && c.get("1").unwrap().title == "Mon titre");
        let c = go(Action::Edit("Mon titre".into(), Some("corrigé".into())));
        assert!(!c.get("1").unwrap().rich && c.get("1").unwrap().text == "corrigé");
        assert_eq!(texts(&go(Action::File(None)), "", Scope::Folder("d")).len(), 0);
        assert!(go(Action::Delete).get("1").is_none());
        let c = go(Action::Restore);
        assert!(c.get("1").unwrap().pinned && c.get("1").unwrap().text == "corrigé");
        assert_eq!(texts(&go(Action::Copy), "", Scope::Recent), ["corrigé", "b"]);
    }

    #[test]
    fn a_text_of_the_phone_can_be_changed_too() {
        let own = copied(&KEY, &[], &[], "à moi", 10).unwrap();
        let id = Clips::open(&KEY, &[], &own).unwrap().list("", Scope::Recent, 1)[0].id.clone();
        let own = act(&KEY, &own, &[], &id, Action::Pin(true), 20).unwrap();
        assert!(sent(&outbox(&KEY, &own, "tel", &[], 30).unwrap())[0].pinned);
        // A computer may have taken it meanwhile: the deletion is sent.
        let own = act(&KEY, &own, &[], &id, Action::Delete, 40).unwrap();
        assert!(sent(&outbox(&KEY, &own, "tel", &[], 50).unwrap())[0].deleted);
    }

    #[test]
    fn an_old_copy_does_not_wait_forever() {
        let own = copied(&KEY, &[], &[], "vieux", 0).unwrap();
        assert_eq!(sent(&outbox(&KEY, &own, "tel", &[], 19 * DAY).unwrap()).len(), 1);
        assert!(sent(&outbox(&KEY, &own, "tel", &[], 21 * DAY).unwrap()).is_empty());
    }

    #[test]
    fn what_an_earlier_version_kept_is_read() {
        let old = json!({"v": 2, "device": "tel", "items": [item("9", "gardé", 5)], "folders": [], "settings": null});
        assert_eq!(texts(&Clips::open(&KEY, &[], &sealed(&old)).unwrap(), "", Scope::Recent), ["gardé"]);
    }

    #[test]
    fn our_folder_is_not_taken_for_a_winpaste_one() {
        let (ours, _) = crate::create("phrase secrete").unwrap();
        assert_eq!(join(&ours, "phrase secrete").unwrap_err(), "E:pass_wrong");
    }
}
