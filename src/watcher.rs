//! Notices new screenshots in the folder macOS saves them to.
use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

const EXTENSIONS: [&str; 9] = ["png", "jpg", "jpeg", "heic", "heif", "tiff", "tif", "gif", "bmp"];
/// How long to wait for macOS to finish writing and tagging a new file.
const PATIENCE: Duration = Duration::from_secs(5);
/// Older files showing up are being moved around, not captured.
const FRESH: Duration = Duration::from_secs(120);

pub struct Watcher {
    dir: PathBuf,
    /// `None` until the folder has been read once.
    seen: Option<Seen>,
    mtime: Option<SystemTime>,
    pending: HashMap<OsString, (Instant, u64)>,
}

#[derive(Default)]
struct Seen {
    names: HashSet<OsString>,
    inodes: HashSet<u64>,
}

impl Watcher {
    pub fn new(dir: PathBuf) -> Self {
        Watcher { dir, seen: None, mtime: None, pending: HashMap::new() }
    }
    pub fn dir(&self) -> &Path {
        &self.dir
    }
    pub fn busy(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Returns screenshots that appeared since the last call. The first
    /// successful call only takes note of what is already there.
    pub fn tick(&mut self, is_screenshot: &dyn Fn(&Path) -> bool) -> io::Result<Vec<PathBuf>> {
        let mtime = fs::metadata(&self.dir)?.modified()?;
        if self.mtime != Some(mtime) || self.seen.is_none() {
            let first = self.seen.is_none();
            let entries: Vec<_> = fs::read_dir(&self.dir)?.flatten().collect();
            let seen = self.seen.get_or_insert_with(Seen::default);
            for e in entries {
                use std::os::unix::fs::DirEntryExt;
                let name = e.file_name();
                // Both sets are updated: a rename keeps the inode, and an
                // edit-and-save keeps the name.
                let new_inode = seen.inodes.insert(e.ino());
                let hidden = name.to_string_lossy().starts_with('.');
                if hidden {
                    // Written under a hidden name first, then renamed.
                    seen.inodes.remove(&e.ino());
                    continue;
                }
                let new_name = seen.names.insert(name.clone());
                if !first && new_inode && new_name && is_image(&name) {
                    self.pending.insert(name, (Instant::now(), 0));
                }
            }
            self.mtime = Some(mtime);
        }

        let mut ready = Vec::new();
        let dir = &self.dir;
        self.pending.retain(|name, (since, last_size)| {
            let path = dir.join(name);
            let Ok(meta) = fs::metadata(&path) else { return false };
            let age = meta.created().ok().and_then(|c| c.elapsed().ok());
            if age.is_some_and(|a| a > FRESH) {
                return false;
            }
            let settled = meta.size() > 0 && meta.size() == *last_size;
            *last_size = meta.size();
            if settled && is_screenshot(&path) {
                ready.push(path);
                return false;
            }
            since.elapsed() < PATIENCE
        });
        Ok(ready)
    }
}

fn is_image(name: &OsString) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir;

    fn yes(_: &Path) -> bool {
        true
    }
    fn run(w: &mut Watcher, f: &dyn Fn(&Path) -> bool) -> Vec<PathBuf> {
        let mut out = w.tick(f).unwrap();
        out.extend(w.tick(f).unwrap());
        out.extend(w.tick(f).unwrap());
        out
    }
    fn pause() {
        std::thread::sleep(Duration::from_millis(15));
    }

    #[test]
    fn only_new_screenshots_once() {
        let d = testdir("w-new");
        fs::write(d.join("old.png"), b"x").unwrap();
        let mut w = Watcher::new(d.clone());
        assert!(run(&mut w, &yes).is_empty());
        pause();
        fs::write(d.join("Snímek.png"), b"x").unwrap();
        fs::write(d.join("notes.txt"), b"x").unwrap();
        assert_eq!(run(&mut w, &yes), [d.join("Snímek.png")]);
        assert!(run(&mut w, &yes).is_empty());
    }

    #[test]
    fn hidden_then_renamed_counts_but_plain_rename_does_not() {
        let d = testdir("w-rename");
        let mut w = Watcher::new(d.clone());
        run(&mut w, &yes);
        pause();
        fs::write(d.join(".a.png"), b"x").unwrap();
        assert!(run(&mut w, &yes).is_empty());
        pause();
        fs::rename(d.join(".a.png"), d.join("a.png")).unwrap();
        assert_eq!(run(&mut w, &yes), [d.join("a.png")]);
        pause();
        fs::rename(d.join("a.png"), d.join("b.png")).unwrap();
        assert!(run(&mut w, &yes).is_empty());
    }

    #[test]
    fn waits_for_contents_and_tag() {
        let d = testdir("w-wait");
        let mut w = Watcher::new(d.clone());
        run(&mut w, &yes);
        pause();
        fs::write(d.join("a.png"), b"").unwrap();
        assert!(run(&mut w, &yes).is_empty());
        assert!(w.busy());
        fs::write(d.join("a.png"), b"data").unwrap();
        assert!(run(&mut w, &|_| false).is_empty());
        assert_eq!(run(&mut w, &yes), [d.join("a.png")]);
        assert!(!w.busy());
    }

    #[test]
    fn unreadable_folder_is_an_error_then_recovers_quietly() {
        let d = testdir("w-err");
        let sub = d.join("shots");
        let mut w = Watcher::new(sub.clone());
        assert!(w.tick(&yes).is_err());
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("old.png"), b"x").unwrap();
        assert!(run(&mut w, &yes).is_empty());
    }
}
