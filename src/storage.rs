//! Files directly in /data, named after the app (`/data/trainer.st` and so on):
//! an installed app may only make `/data/NAME` and `/data/NAME.*`, only names
//! directly in /data are kept across a restart (a folder `/data/NAME/` is not),
//! and a name there is at most 16 characters (runtime/open/README.md, Policy),
//! temporary copies included, so the keys are two letters and the temporary
//! suffix one (`~`). Sized for the smallest phone: the emulator
//! gives an app a quarter of its 2 MiB volume (512 KiB) and a quarter of the
//! volume's files, which is 8 (`services/storage/vfs.rs`: `blocks / 4`,
//! `inodes / 4`, with an inode per 16 blocks of 4 KiB). So Trainer keeps a
//! fixed set of five files, not a file per plan or per day:
//!
//! | File | What | Written |
//! |---|---|---|
//! | `NAME.st` (`state.json`) | profile, settings, intake, memory note, flags | on change (small) |
//! | `NAME.td` (`today.json`) | plans created today and yesterday, and one in progress | after every plan change |
//! | `NAME.pl` (`plans.json`) | older plans | when a day rolls over or one changes |
//! | `NAME.en` (`entries.jsonl`) | one line per logged item | appended |
//! | `NAME.ch` (`chat.jsonl`) | typed chat and call transcripts, one line per message | appended |
//!
//! That is five of the eight, leaving room for the temporary name a small file
//! is written under before it is renamed into place. (The code names the
//! files by their long names; `Store::path` maps them.) A first version kept
//! a folder `/data/trainer/`, read once by the migration (`Store::folder`).
//! Each file stays under a cap; past it the oldest lines or plans go. A write
//! that fails (EDQUOT or ENOSPC comes back from `fsync` on Violet) prunes,
//! retries once, and leaves a notice the app shows; it is never silent.
//! Every line and every file carries `"v"`, the schema number.
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub const SCHEMA: u32 = 1;
/// For serde defaults.
pub fn schema() -> u32 {
    SCHEMA
}
pub const BLOCK: u64 = 4096;
/// What an app may hold in the emulator.
pub const QUOTA: u64 = 512 * 1024;
pub const MAX_FILES: usize = 8;

pub const STATE: &str = "state.json";
pub const TODAY: &str = "today.json";
pub const PLANS: &str = "plans.json";
pub const ENTRIES: &str = "entries.jsonl";
pub const CHAT: &str = "chat.jsonl";

/// Caps in bytes; together they leave room for one temporary copy.
pub const CAP_STATE: u64 = 40 * 1024;
pub const CAP_TODAY: u64 = 32 * 1024;
pub const CAP_PLANS: u64 = 128 * 1024;
pub const CAP_ENTRIES: u64 = 160 * 1024;
pub const CAP_CHAT: u64 = 96 * 1024;

/// Files larger than this are rewritten in place rather than through a
/// temporary name: the runtime already replaces a file whole on Violet, and a
/// second copy of a large file would not fit the quota.
const IN_PLACE_ABOVE: u64 = 32 * 1024;

#[derive(Debug, Clone)]
pub struct Store {
    pub dir: PathBuf,
    /// The app's name: files are `dir/NAME.KEY`. None: a plain folder (a
    /// first version's, for the migration).
    pub prefix: Option<String>,
    /// fsync every write (where EDQUOT and ENOSPC come back on Violet);
    /// host tests that write thousands of lines turn it off.
    pub sync: bool,
}

/// /data, or $VIOLET_HOST_DATA on the Mac host.
pub fn default_dir() -> PathBuf {
    std::env::var_os("VIOLET_HOST_DATA").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/data"))
}

/// The app's name as the phone knows it: its folder under /apps (an installed
/// copy may have another name than "trainer"), else "trainer".
pub fn app_name() -> String {
    std::env::current_exe().ok().and_then(|p| name_in(&p)).unwrap_or_else(|| "trainer".into())
}

fn name_in(exe: &Path) -> Option<String> {
    let rest = exe.strip_prefix("/apps").ok()?;
    let first = rest.components().next()?.as_os_str().to_str()?.to_string();
    let ok = !first.is_empty() && first.len() <= 12 && first.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    ok.then_some(first)
}

/// The two-letter key a file is kept under.
fn key(name: &str) -> Option<&'static str> {
    Some(match name {
        STATE => "st",
        TODAY => "td",
        PLANS => "pl",
        ENTRIES => "en",
        CHAT => "ch",
        _ => return None,
    })
}

fn long(key: &str) -> Option<&'static str> {
    [STATE, TODAY, PLANS, ENTRIES, CHAT].into_iter().find(|n| self::key(n) == Some(key))
}

fn blocks(bytes: u64) -> u64 {
    bytes.div_ceil(BLOCK).max(1) * BLOCK
}

impl Store {
    /// The app's files directly in `dir` (/data on the phone).
    pub fn open(dir: PathBuf) -> Store {
        Store::named(dir, app_name())
    }

    pub fn named(dir: PathBuf, name: String) -> Store {
        let _ = fs::create_dir_all(&dir);
        Store { dir, prefix: Some(name), sync: true }
    }

    /// A plain folder (a first version's `/data/trainer/`); nothing is made.
    pub fn folder(dir: PathBuf) -> Store {
        Store { dir, prefix: None, sync: true }
    }

    /// Where a first version of this app kept its files.
    pub fn first_version(&self) -> Store {
        Store::folder(self.dir.join(self.prefix.as_deref().unwrap_or("trainer")))
    }

    pub fn path(&self, name: &str) -> PathBuf {
        match &self.prefix {
            Some(p) => match key(name) {
                Some(k) => self.dir.join(format!("{p}.{k}")),
                None => self.dir.join(format!("{p}.{name}")),
            },
            None => self.dir.join(name),
        }
    }

    /// The app's files in `dir`, by their long names (a folder: every name in it).
    fn names(&self) -> Vec<String> {
        let Ok(rd) = fs::read_dir(&self.dir) else { return Vec::new() };
        let mut out = Vec::new();
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            match &self.prefix {
                None => out.push(n),
                Some(p) => {
                    if let Some(k) = n.strip_prefix(&format!("{p}.")) {
                        out.push(long(k).map(String::from).unwrap_or_else(|| k.to_string()));
                    }
                }
            }
        }
        out.sort();
        out
    }

    pub fn size(&self, name: &str) -> u64 {
        fs::metadata(self.path(name)).map(|m| m.len()).unwrap_or(0)
    }

    /// (bytes charged in 4 KiB blocks, files including the folder).
    pub fn usage(&self) -> (u64, usize) {
        // (a folder counts itself as one file; flat files have none)
        let (mut bytes, mut files) = if self.prefix.is_none() { (BLOCK, 1) } else { (0, 0) };
        for n in self.names() {
            files += 1;
            bytes += fs::metadata(self.path(&n)).map(|m| if m.is_dir() { BLOCK } else { blocks(m.len()) }).unwrap_or(BLOCK);
        }
        (bytes, files)
    }

    pub fn read_json<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        let bytes = fs::read(self.path(name)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// Lines that parse; a torn or foreign line costs only itself.
    pub fn read_lines<T: DeserializeOwned>(&self, name: &str) -> Vec<T> {
        let Ok(text) = fs::read_to_string(self.path(name)) else { return Vec::new() };
        text.lines().filter(|l| !l.trim().is_empty()).filter_map(|l| serde_json::from_str(l).ok()).collect()
    }

    /// Replace a file whole.
    pub fn write(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let path = self.path(name);
        if (bytes.len() as u64) > IN_PLACE_ABOVE || self.size(name) > IN_PLACE_ABOVE {
            let mut f = File::create(&path)?;
            f.write_all(bytes)?;
            return if self.sync { f.sync_all() } else { Ok(()) };
        }
        write_atomic(&path, bytes, self.sync)
    }

    pub fn write_json<T: Serialize>(&self, name: &str, value: &T) -> io::Result<()> {
        let bytes = serde_json::to_vec(value).map_err(io::Error::other)?;
        self.write(name, &bytes)
    }

    pub fn write_lines<T: Serialize>(&self, name: &str, items: &[T]) -> io::Result<()> {
        let mut out = Vec::new();
        for i in items {
            serde_json::to_writer(&mut out, i).map_err(io::Error::other)?;
            out.push(b'\n');
        }
        self.write(name, &out)
    }

    /// Append one line; a line cut short by a crash is closed first.
    pub fn append_line<T: Serialize>(&self, name: &str, item: &T) -> io::Result<()> {
        let line = serde_json::to_vec(item).map_err(io::Error::other)?;
        let mut f = OpenOptions::new().read(true).append(true).create(true).open(self.path(name))?;
        let len = f.seek(SeekFrom::End(0))?;
        let mut bytes = Vec::with_capacity(line.len() + 2);
        if len > 0 {
            let mut last = [0u8; 1];
            f.seek(SeekFrom::Start(len - 1))?;
            f.read_exact(&mut last)?;
            if last[0] != b'\n' {
                bytes.push(b'\n');
            }
        }
        bytes.extend_from_slice(&line);
        bytes.push(b'\n');
        f.write_all(&bytes)?;
        if self.sync {
            f.sync_all()?;
        }
        Ok(())
    }

    pub fn remove(&self, name: &str) {
        let p = self.path(name);
        if p.is_dir() {
            let _ = fs::remove_dir_all(p);
        } else {
            let _ = fs::remove_file(p);
        }
    }

    pub fn exists(&self, name: &str) -> bool {
        self.path(name).exists()
    }

    /// The app's other files, except these names.
    pub fn others(&self, keep: &[&str]) -> Vec<String> {
        self.names().into_iter().filter(|n| !keep.contains(&n.as_str())).collect()
    }
}

/// Write to `name.tmp`, fsync, rename over `path`.
fn write_atomic(path: &Path, bytes: &[u8], sync: bool) -> io::Result<()> {
    // (`~`, not `.tmp`: a name in /data is at most 16 characters)
    let mut tmp = path.as_os_str().to_owned();
    tmp.push("~");
    let tmp = PathBuf::from(tmp);
    let result = (|| {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        if sync {
            f.sync_all()?;
        }
        drop(f);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Quota or disk full.
pub fn is_full(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(28) | Some(69) | Some(122)) || e.kind() == io::ErrorKind::StorageFull || e.kind() == io::ErrorKind::QuotaExceeded
}

#[cfg(test)]
pub fn temp_dir(tag: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!("trainer-{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let _ = fs::remove_dir_all(&d);
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_append_survive_a_torn_line_and_usage_counts_blocks() {
        let s = Store::open(temp_dir("store"));
        s.append_line(CHAT, &serde_json::json!({"v": 1, "x": "one"})).unwrap();
        let mut f = OpenOptions::new().append(true).open(s.path(CHAT)).unwrap();
        f.write_all(b"{\"v\":1,\"x\":\"tw").unwrap();
        drop(f);
        s.append_line(CHAT, &serde_json::json!({"v": 1, "x": "three"})).unwrap();
        let back: Vec<serde_json::Value> = s.read_lines(CHAT);
        assert_eq!(back.len(), 2);
        s.write_json(STATE, &serde_json::json!({"v": 1})).unwrap();
        assert!(!s.dir.join("trainer.st~").exists());
        assert_eq!(s.usage(), (2 * BLOCK, 2));
        assert_eq!(s.others(&[STATE]), vec![CHAT.to_string()]);
        let _ = fs::remove_dir_all(&s.dir);
    }

    #[test]
    fn files_sit_directly_in_data_under_short_names() {
        let dir = temp_dir("flat");
        let s = Store::named(dir.clone(), "trainer".into());
        s.write_json(STATE, &serde_json::json!({"v": 1})).unwrap();
        s.append_line(ENTRIES, &serde_json::json!({"v": 1})).unwrap();
        let mut names: Vec<String> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        names.sort();
        assert_eq!(names, ["trainer.en", "trainer.st"], "no folder: a folder in /data is lost at a restart");
        // the longest installed name (12) with a key and the temporary suffix fits 16
        assert!(format!("{}.st~", "x".repeat(12)).len() <= 16);
        assert_eq!(name_in(Path::new("/apps/trainer2/bin/trainer2")).as_deref(), Some("trainer2"));
        assert_eq!(name_in(Path::new("/apps/trainer")).as_deref(), Some("trainer"));
        assert_eq!(name_in(Path::new("/tmp/x")), None);
        assert_eq!(Store::named(dir.clone(), "trainer".into()).first_version().dir, dir.join("trainer"));
        let _ = fs::remove_dir_all(&dir);
    }
}
