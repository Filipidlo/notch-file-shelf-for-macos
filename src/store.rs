//! What is on the shelf, and where it lives on disk.
//!
//! Every item is a private copy at `Items/<id>/<original name>`, listed in
//! `index.json`, so the shelf survives restarts and does not depend on the
//! original staying where it was.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read},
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
    #[serde(default)]
    used: Vec<Used>,
}

/// Dragged out, so no longer shown. The file stays for a while because the
/// receiving app may still be reading it.
#[derive(Clone, Serialize, Deserialize)]
struct Used {
    item: Item,
    at: u64,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

pub struct Store {
    root: PathBuf,
    /// Newest first.
    items: Vec<Item>,
    used: Vec<Used>,
}

/// Compares in pieces, because dropped files can be larger than memory.
fn same_contents(a: &Path, b: &Path) -> io::Result<bool> {
    let (mut a, mut b) = (fs::File::open(a)?, fs::File::open(b)?);
    if a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    let (mut x, mut y) = (vec![0; 1 << 20], vec![0; 1 << 20]);
    loop {
        let n = a.read(&mut x)?;
        if n == 0 {
            return Ok(b.read(&mut y[..1])? == 0);
        }
        match b.read_exact(&mut y[..n]) {
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(false),
            r => r?,
        }
        if x[..n] != y[..n] {
            return Ok(false);
        }
    }
}

/// Deletes an original once the shelf has it, unless the two no longer hold
/// the same thing.
pub fn remove_original(original: &Path, copy: &Path) -> io::Result<()> {
    if !same_contents(original, copy)? {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "changed since it was copied"));
    }
    fs::remove_file(original)
}

/// Whether `new` is a copy of something the shelf holds or has just handed
/// out, such as a screenshot dragged back to the Desktop. Finder names such a
/// copy the same, or with something added ("... 2.png").
pub fn is_own_copy(root: &Path, new: &Path) -> bool {
    let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let (new_stem, Ok(meta)) = (stem(new), fs::metadata(new)) else { return false };
    let Ok(dirs) = fs::read_dir(root.join("Items")) else { return false };
    dirs.flatten()
        .filter_map(|d| fs::read_dir(d.path()).ok())
        .flat_map(|files| files.flatten())
        .map(|f| f.path())
        .filter(|p| new_stem.starts_with(&stem(p)))
        .filter(|p| fs::metadata(p).is_ok_and(|m| m.len() == meta.len()))
        .any(|p| same_contents(&p, new).unwrap_or(false))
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
        let mut store = Store { root, items: Vec::new(), used: Vec::new() };
        match fs::read(&index) {
            Ok(bytes) => match serde_json::from_slice::<Index>(&bytes) {
                Ok(i) => (store.items, store.used) = (i.items, i.used),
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
        fs::write(&tmp, serde_json::to_vec_pretty(&Index { version: 1, items: self.items.clone(), used: self.used.clone() })?)?;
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

    /// Takes an item off the shelf after it was dragged somewhere.
    pub fn mark_used(&mut self, id: &str) -> io::Result<()> {
        if let Some(n) = self.items.iter().position(|i| i.id == id) {
            let item = self.items.remove(n);
            self.used.push(Used { item, at: now() });
            self.save()?;
        }
        Ok(())
    }

    /// Forgets items used at least `age` seconds ago and returns their files,
    /// for the caller to move to the Trash.
    pub fn expire_used(&mut self, age: u64) -> io::Result<Vec<PathBuf>> {
        let limit = now().saturating_sub(age);
        let (old, keep): (Vec<_>, Vec<_>) = self.used.drain(..).partition(|u| u.at <= limit);
        self.used = keep;
        if !old.is_empty() {
            self.save()?;
        }
        Ok(old.iter().map(|u| self.path(&u.item)).filter(|p| p.is_file()).collect())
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
    fn used_items_leave_the_shelf_but_the_file_waits() {
        let d = testdir("used");
        let src = d.join("a.png");
        fs::write(&src, b"abc").unwrap();
        let mut s = Store::open(d.clone()).unwrap();
        let i = import(&d, &src, Kind::Screenshot).unwrap();
        s.insert(i.clone()).unwrap();
        s.mark_used(&i.id).unwrap();
        let mut s = Store::open(d).unwrap();
        assert!(s.items().is_empty());
        assert!(s.expire_used(3600).unwrap().is_empty());
        assert!(s.path(&i).is_file());
        assert_eq!(s.expire_used(0).unwrap(), [s.path(&i)]);
        assert!(s.expire_used(0).unwrap().is_empty());
    }

    #[test]
    fn copies_dragged_back_are_recognised() {
        let d = testdir("own");
        let make = |n: &str, b: &[u8]| {
            fs::write(d.join(n), b).unwrap();
            d.join(n)
        };
        let shot = make("Snímek 0.29.21.png", b"abc");
        assert!(!is_own_copy(&d, &shot));
        import(&d, &shot, Kind::Screenshot).unwrap();
        assert!(is_own_copy(&d, &make("Snímek 0.29.21 2.png", b"abc")));
        // A new screenshot of an unchanged screen still counts as new.
        assert!(!is_own_copy(&d, &make("Snímek 0.29.40.png", b"abc")));
        assert!(!is_own_copy(&d, &make("Snímek 0.29.21 3.png", b"abd")));
    }

    #[test]
    fn original_goes_only_if_the_copy_matches() {
        let d = testdir("original");
        let src = d.join("a.png");
        fs::write(&src, b"abc").unwrap();
        let mut s = Store::open(d.clone()).unwrap();
        let i = import(&d, &src, Kind::Screenshot).unwrap();
        s.insert(i.clone()).unwrap();
        fs::write(&src, b"abd").unwrap();
        assert!(remove_original(&src, &s.path(&i)).is_err());
        assert!(src.exists());
        assert!(remove_original(&src, &d.join("missing.png")).is_err());
        assert!(src.exists());
        fs::write(&src, b"abc").unwrap();
        remove_original(&src, &s.path(&i)).unwrap();
        assert!(!src.exists() && s.path(&i).is_file());
    }

    #[test]
    fn large_files_are_compared_to_the_end() {
        let d = testdir("large");
        let mut data = vec![7u8; (2 << 20) + 5];
        fs::write(d.join("a"), &data).unwrap();
        fs::write(d.join("b"), &data).unwrap();
        *data.last_mut().unwrap() = 8;
        fs::write(d.join("c"), &data).unwrap();
        assert!(same_contents(&d.join("a"), &d.join("b")).unwrap());
        assert!(!same_contents(&d.join("a"), &d.join("c")).unwrap());
    }

    #[test]
    fn index_from_the_first_version_loads() {
        let d = testdir("v1");
        fs::create_dir_all(d.join("Items/1")).unwrap();
        fs::write(d.join("Items/1/a.png"), b"x").unwrap();
        fs::write(d.join("index.json"), r#"{"version":1,"items":[{"id":"1","kind":"screenshot","name":"a.png"}]}"#).unwrap();
        assert_eq!(Store::open(d).unwrap().items().len(), 1);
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
