//! What is on the shelf, and where it lives on disk.
//!
//! Every item is a private copy at `Items/<id>/<original name>`, listed in
//! `index.json`, so the shelf survives restarts and does not depend on the
//! original staying where it was.
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

/// Add new kinds here (for example `App`) as the shelf learns to hold them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Screenshot,
    #[serde(other)]
    File,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub kind: Kind,
    pub name: String,
}

#[derive(Serialize, Deserialize)]
struct Index {
    version: u32,
    items: Vec<Item>,
}

pub struct Store {
    root: PathBuf,
    /// Newest first.
    items: Vec<Item>,
}

/// Copies `src` into the shelf folder. Safe to call off the main thread; the
/// result only appears on the shelf once it is passed to [`Store::insert`].
pub fn import(root: &Path, src: &Path, kind: Kind) -> io::Result<Item> {
    static SEQ: AtomicU32 = AtomicU32::new(0);
    if !fs::metadata(src)?.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "folders and apps are not supported yet"));
    }
    let name = src
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "unusable file name"))?
        .to_owned();
    let millis = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    let id = format!("{millis:013}-{}-{:04}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed));
    let dir = root.join("Items").join(&id);
    fs::create_dir_all(&dir)?;
    if let Err(e) = fs::copy(src, dir.join(&name)) {
        let _ = fs::remove_dir_all(&dir);
        return Err(e);
    }
    Ok(Item { id, kind, name })
}

impl Store {
    pub fn open(root: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(root.join("Items"))?;
        let index = root.join("index.json");
        let mut store = Store { root, items: Vec::new() };
        match fs::read(&index) {
            Ok(bytes) => match serde_json::from_slice::<Index>(&bytes) {
                Ok(i) => store.items = i.items,
                Err(_) => {
                    fs::rename(&index, store.root.join("index.damaged.json"))?;
                    store.items = store.scan()?;
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => store.items = store.scan()?,
            Err(e) => return Err(e),
        }
        let root = store.root.clone();
        store.items.retain(|i| item_path(&root, i).is_file());
        Ok(store)
    }

    /// Rebuilds the list from the files themselves if the index is lost.
    fn scan(&self) -> io::Result<Vec<Item>> {
        let mut out = Vec::new();
        for dir in fs::read_dir(self.root.join("Items"))?.flatten() {
            let Ok(id) = dir.file_name().into_string() else { continue };
            let Ok(files) = fs::read_dir(dir.path()) else { continue };
            for f in files.flatten() {
                if let Ok(name) = f.file_name().into_string() {
                    if name != ".DS_Store" {
                        out.push(Item { id: id.clone(), kind: Kind::File, name });
                        break;
                    }
                }
            }
        }
        out.sort_by(|a, b| b.id.cmp(&a.id));
        Ok(out)
    }

    fn save(&self) -> io::Result<()> {
        let tmp = self.root.join("index.json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(&Index { version: 1, items: self.items.clone() })?)?;
        fs::rename(tmp, self.root.join("index.json"))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn items(&self) -> &[Item] {
        &self.items
    }
    pub fn path(&self, item: &Item) -> PathBuf {
        item_path(&self.root, item)
    }

    pub fn insert(&mut self, item: Item) -> io::Result<()> {
        self.items.insert(0, item);
        self.save()
    }

    /// Takes an item off the list and returns its file, for the caller to
    /// move to the Trash.
    pub fn remove(&mut self, id: &str) -> io::Result<Option<PathBuf>> {
        let Some(n) = self.items.iter().position(|i| i.id == id) else { return Ok(None) };
        let item = self.items.remove(n);
        let path = self.path(&item);
        self.save()?;
        Ok(Some(path))
    }
}

fn item_path(root: &Path, item: &Item) -> PathBuf {
    root.join("Items").join(&item.id).join(&item.name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir;

    #[test]
    fn survives_restart_and_original_being_deleted() {
        let d = testdir("restart");
        let src = d.join("Snímek obrazovky 1.png");
        fs::write(&src, b"abc").unwrap();
        let root = d.join("shelf");
        let mut s = Store::open(root.clone()).unwrap();
        let a = import(&root, &src, Kind::Screenshot).unwrap();
        let b = import(&root, &src, Kind::File).unwrap();
        s.insert(a.clone()).unwrap();
        s.insert(b.clone()).unwrap();
        fs::remove_file(&src).unwrap();
        let s = Store::open(root).unwrap();
        assert_eq!(s.items(), [b, a.clone()]);
        assert_eq!(fs::read(s.path(&a)).unwrap(), b"abc");
    }

    #[test]
    fn remove_persists_and_missing_files_are_dropped() {
        let d = testdir("remove");
        let src = d.join("a.png");
        fs::write(&src, b"abc").unwrap();
        let mut s = Store::open(d.clone()).unwrap();
        let ids: Vec<_> = (0..3).map(|_| import(&d, &src, Kind::File).unwrap()).collect();
        for i in &ids {
            s.insert(i.clone()).unwrap();
        }
        assert!(s.remove(&ids[0].id).unwrap().unwrap().is_file());
        assert!(s.remove("nope").unwrap().is_none());
        fs::remove_file(s.path(&ids[1])).unwrap();
        assert_eq!(Store::open(d).unwrap().items(), [ids[2].clone()]);
    }

    #[test]
    fn damaged_index_is_rebuilt_and_kept_aside() {
        let d = testdir("damaged");
        let src = d.join("a.png");
        fs::write(&src, b"abc").unwrap();
        let mut s = Store::open(d.clone()).unwrap();
        s.insert(import(&d, &src, Kind::Screenshot).unwrap()).unwrap();
        fs::write(d.join("index.json"), b"{oops").unwrap();
        assert_eq!(Store::open(d.clone()).unwrap().items().len(), 1);
        assert!(d.join("index.damaged.json").exists());
    }

    #[test]
    fn folders_are_refused_and_future_kinds_load() {
        let d = testdir("folders");
        assert!(import(&d, &d, Kind::File).is_err());
        let i: Item = serde_json::from_str(r#"{"id":"1","kind":"app","name":"x"}"#).unwrap();
        assert_eq!(i.kind, Kind::File);
    }
}
