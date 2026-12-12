//! Game-folder file system.
//!
//! Paths are relative to the game folder and written as the game writes them
//! (`DATA\MAPS\LA\LAe.IDE`, `models\gta3.img`): `\` or `/` separated, case-insensitive (the
//! original runs on Windows). Implementations resolve them to real files.

use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::{Arc, Mutex, MutexGuard};

/// Random-access reads from one open file (the IMG archives, `CdStream`).
pub trait RandomRead: Send {
    /// Reads exactly `buf.len()` bytes at `offset`.
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()>;
    fn len(&self) -> u64;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Whether a read of `[offset, offset + len)` would complete without waiting for the file's backend. When it
    /// would wait (the browser's network: RENDER-2 R2a), the backend starts fetching the range in the background,
    /// so a later call returns true. Local files are always ready (the default).
    fn ready(&mut self, offset: u64, len: u64) -> bool {
        let _ = (offset, len);
        true
    }
}

/// The user's game folder (and, writable, the user-files directory).
pub trait GameFs: Send + Sync {
    /// Reads a whole file.
    fn read(&self, path: &str) -> io::Result<Vec<u8>>;
    /// Opens a file for random access.
    fn open(&self, path: &str) -> io::Result<Box<dyn RandomRead>>;
    fn exists(&self, path: &str) -> bool;
    /// Whether `path` names a directory.
    fn is_dir(&self, path: &str) -> bool {
        let _ = path;
        false
    }
    /// Creates or replaces a file (writable trees only: the user-files directory).
    fn write_file(&self, path: &str, data: &[u8]) -> io::Result<()> {
        let _ = (path, data);
        Err(read_only())
    }
    /// Creates one directory level (writable trees only). An existing directory is not an error.
    fn create_dir(&self, path: &str) -> io::Result<()> {
        let _ = path;
        Err(read_only())
    }
    /// Removes a file (writable trees only).
    fn remove_file(&self, path: &str) -> io::Result<()> {
        let _ = path;
        Err(read_only())
    }
    /// The names in a directory (as stored, not case-folded), sorted.
    fn list_dir(&self, path: &str) -> io::Result<Vec<String>> {
        let _ = path;
        Err(io::ErrorKind::Unsupported.into())
    }
}

fn read_only() -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, "read-only file system")
}

/// Splits a game path into its non-empty components (`\` and `/` separators, surrounding
/// blanks trimmed: the game passes `gta.dat` arguments with a trailing space).
pub fn components(path: &str) -> Vec<&str> {
    path.trim()
        .split(['\\', '/'])
        .map(str::trim)
        .filter(|c| !c.is_empty() && *c != ".")
        .collect()
}

/// A file of the host's own file system, read at offsets.
#[cfg(not(target_arch = "wasm32"))]
pub struct StdFile {
    file: Arc<std::fs::File>,
    len: u64,
}

#[cfg(not(target_arch = "wasm32"))]
impl StdFile {
    pub fn open(path: &std::path::Path) -> io::Result<StdFile> {
        let file = std::fs::File::open(path)?;
        let len = file.metadata()?.len();
        Ok(StdFile { file: Arc::new(file), len })
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_exact_at(file: &std::fs::File, offset: u64, buf: &mut [u8]) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileExt;
        file.read_exact_at(buf, offset)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;
        let mut done = 0;
        while done < buf.len() {
            match file.seek_read(&mut buf[done..], offset + done as u64)? {
                0 => return Err(io::ErrorKind::UnexpectedEof.into()),
                n => done += n,
            }
        }
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl RandomRead for StdFile {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        read_exact_at(&self.file, offset, buf)
    }
    fn len(&self) -> u64 {
        self.len
    }
    /// Local bytes never make a read wait for long, but a cold disk does: the range is handed to the
    /// [`prefetch`] thread, which reads it into the OS cache ahead of the caller.
    fn ready(&mut self, offset: u64, len: u64) -> bool {
        let end = (offset + len).min(self.len);
        if end > offset {
            prefetch::request(&self.file, self.len, offset, end - offset);
        }
        true
    }
}

/// The native counterpart of the web loader worker's read-ahead: one background thread reads the
/// ranges [`RandomRead::ready`] announces (the streaming requests queued behind the one being read), so the
/// streaming thread finds them in the OS cache instead of waiting for the disk.
#[cfg(not(target_arch = "wasm32"))]
pub mod prefetch {
    use std::fs::File;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc::{Sender, channel};
    use std::sync::{Arc, Mutex, OnceLock};

    /// The unit of a prefetch, as the web loader's blocks.
    pub const BLOCK: u64 = 256 * 1024;
    /// Blocks remembered as already read, so repeated announcements cost nothing.
    const RECENT: usize = 4096;

    /// Bytes the thread has read ahead.
    pub static BYTES: AtomicU64 = AtomicU64::new(0);

    struct Job {
        file: Arc<File>,
        offset: u64,
        len: u64,
        file_len: u64,
    }

    static QUEUE: OnceLock<Mutex<Sender<Job>>> = OnceLock::new();

    /// Queues `[offset, offset + len)` of `file` for reading ahead (non-blocking).
    pub fn request(file: &Arc<File>, file_len: u64, offset: u64, len: u64) {
        let q = QUEUE.get_or_init(|| {
            let (tx, rx) = channel::<Job>();
            std::thread::Builder::new()
                .name("sa-prefetch".into())
                .spawn(move || run(rx))
                .expect("sa-platform: prefetch thread");
            Mutex::new(tx)
        });
        let job = Job { file: Arc::clone(file), offset, len, file_len };
        let _ = q.lock().unwrap_or_else(|e| e.into_inner()).send(job);
    }

    fn run(rx: std::sync::mpsc::Receiver<Job>) {
        let mut recent = std::collections::VecDeque::<(usize, u64)>::with_capacity(RECENT);
        let mut buf = vec![0u8; BLOCK as usize];
        for job in rx {
            let id = Arc::as_ptr(&job.file) as usize;
            let mut block = job.offset / BLOCK;
            while block * BLOCK < job.offset + job.len {
                if !recent.contains(&(id, block)) {
                    if recent.len() == RECENT {
                        recent.pop_front();
                    }
                    recent.push_back((id, block));
                    let at = block * BLOCK;
                    let n = BLOCK.min(job.file_len.saturating_sub(at)) as usize;
                    if super::read_exact_at(&job.file, at, &mut buf[..n]).is_ok() {
                        BYTES.fetch_add(n as u64, Ordering::Relaxed);
                    }
                }
                block += 1;
            }
        }
    }
}

/// Bytes a small read fetches ahead: the game reads its text data files a line (or a byte) at a time, and every
/// fetch reaches the file's backend (a system call natively, a call into JavaScript on the web).
pub const READ_AHEAD: usize = 64 * 1024;

/// A [`RandomRead`] whose small reads are served from a window of [`READ_AHEAD`] bytes read at once.
pub struct ReadAhead<R> {
    inner: R,
    /// the last window read: `[at, at + window.len())`
    at: u64,
    window: Vec<u8>,
}

impl<R: RandomRead> ReadAhead<R> {
    pub fn new(inner: R) -> ReadAhead<R> {
        ReadAhead { inner, at: 0, window: Vec::new() }
    }
}

impl<R: RandomRead> RandomRead for ReadAhead<R> {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let len = self.inner.len();
        if offset + buf.len() as u64 > len {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "read past the end"));
        }
        if buf.len() >= READ_AHEAD {
            return self.inner.read_at(offset, buf);
        }
        let end = offset + buf.len() as u64;
        if offset < self.at || end > self.at + self.window.len() as u64 {
            let n = (READ_AHEAD as u64).min(len - offset) as usize;
            self.window.resize(n, 0);
            if let Err(e) = self.inner.read_at(offset, &mut self.window) {
                self.window.clear();
                return Err(e);
            }
            self.at = offset;
        }
        let from = (offset - self.at) as usize;
        buf.copy_from_slice(&self.window[from..from + buf.len()]);
        Ok(())
    }

    fn len(&self) -> u64 {
        self.inner.len()
    }

    fn ready(&mut self, offset: u64, len: u64) -> bool {
        let file_len = self.inner.len();
        let end = (offset + len).min(file_len);
        if end <= offset || (offset >= self.at && end <= self.at + self.window.len() as u64) {
            return true;
        }
        // what `read_at` will read: a small read fills the window
        let n = if len >= READ_AHEAD as u64 { end - offset } else { (READ_AHEAD as u64).min(file_len - offset) };
        self.inner.ready(offset, n)
    }
}

type FileMap = HashMap<String, Arc<Vec<u8>>>;

/// An in-memory file system (tests, and a base for the web implementation's OPFS cache).
/// Writable; directories exist implicitly (any prefix of a file path) or explicitly
/// ([`GameFs::create_dir`]).
#[derive(Default)]
pub struct MemFs {
    files: Mutex<FileMap>,
    dirs: Mutex<HashSet<String>>,
}

impl MemFs {
    fn key(path: &str) -> String {
        components(path).join("/").to_ascii_lowercase()
    }

    pub fn insert(&mut self, path: &str, data: Vec<u8>) {
        self.files().insert(Self::key(path), Arc::new(data));
    }

    fn files(&self) -> MutexGuard<'_, FileMap> {
        self.files.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn dirs(&self) -> MutexGuard<'_, HashSet<String>> {
        self.dirs.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn get(&self, path: &str) -> Option<Arc<Vec<u8>>> {
        self.files().get(&Self::key(path)).cloned()
    }
}

/// A file held in memory.
pub struct MemFile(pub Arc<Vec<u8>>);

impl RandomRead for MemFile {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let start = usize::try_from(offset).map_err(|_| io::ErrorKind::UnexpectedEof)?;
        let src = self
            .0
            .get(start..start + buf.len())
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        buf.copy_from_slice(src);
        Ok(())
    }
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
}

impl GameFs for MemFs {
    fn read(&self, path: &str) -> io::Result<Vec<u8>> {
        self.get(path)
            .map(|d| d.to_vec())
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }
    fn open(&self, path: &str) -> io::Result<Box<dyn RandomRead>> {
        let d = self.get(path).ok_or(io::ErrorKind::NotFound)?;
        Ok(Box::new(MemFile(d)))
    }
    fn exists(&self, path: &str) -> bool {
        self.get(path).is_some() || self.is_dir(path)
    }
    fn is_dir(&self, path: &str) -> bool {
        let k = Self::key(path);
        if k.is_empty() || self.dirs().contains(&k) {
            return true;
        }
        let p = format!("{k}/");
        self.files().keys().any(|f| f.starts_with(&p))
    }
    fn write_file(&self, path: &str, data: &[u8]) -> io::Result<()> {
        self.files().insert(Self::key(path), Arc::new(data.to_vec()));
        Ok(())
    }
    fn create_dir(&self, path: &str) -> io::Result<()> {
        self.dirs().insert(Self::key(path));
        Ok(())
    }
    fn remove_file(&self, path: &str) -> io::Result<()> {
        self.files()
            .remove(&Self::key(path))
            .map(|_| ())
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }
    fn list_dir(&self, path: &str) -> io::Result<Vec<String>> {
        let k = Self::key(path);
        let p = if k.is_empty() {
            String::new()
        } else {
            format!("{k}/")
        };
        let mut all: Vec<String> = self.files().keys().cloned().collect();
        all.extend(self.dirs().iter().cloned());
        let mut v: Vec<String> = all
            .iter()
            .filter_map(|f| f.strip_prefix(&p))
            .filter_map(|r| r.split('/').next())
            .filter(|r| !r.is_empty())
            .map(str::to_owned)
            .collect();
        v.sort();
        v.dedup();
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn components_split_and_trim() {
        assert_eq!(
            components("DATA\\MAPS\\LA\\LAe.IDE "),
            vec!["DATA", "MAPS", "LA", "LAe.IDE"]
        );
        assert_eq!(components("./models/gta3.img"), vec!["models", "gta3.img"]);
    }

    #[test]
    fn memfs_is_case_insensitive() {
        let mut fs = MemFs::default();
        fs.insert("data/gta.dat", b"abc".to_vec());
        assert_eq!(fs.read("DATA\\GTA.DAT").unwrap(), b"abc");
        let mut f = fs.open("Data/Gta.dat").unwrap();
        let mut b = [0u8; 2];
        f.read_at(1, &mut b).unwrap();
        assert_eq!(&b, b"bc");
        assert!(f.read_at(2, &mut b).is_err());
        fs.write_file("User/Save.b", b"x").unwrap();
        assert!(fs.is_dir("USER") && fs.exists("user\\save.B"));
        assert_eq!(fs.list_dir("").unwrap(), vec!["data", "user"]);
    }

    struct Counted(MemFile, usize);

    impl RandomRead for Counted {
        fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
            self.1 += 1;
            self.0.read_at(offset, buf)
        }
        fn len(&self) -> u64 {
            self.0.len()
        }
    }

    #[test]
    fn read_ahead_serves_small_reads_from_one_window() {
        let data: Vec<u8> = (0..200_000u32).map(|i| i as u8).collect();
        let mut f = ReadAhead::new(Counted(MemFile(Arc::new(data.clone())), 0));
        let mut b = [0u8; 1];
        for i in 0..1000u64 {
            f.read_at(i, &mut b).unwrap();
            assert_eq!(b[0], data[i as usize]);
        }
        assert_eq!(f.inner.1, 1);
        let mut big = vec![0u8; READ_AHEAD];
        f.read_at(100_000, &mut big).unwrap();
        assert_eq!(big, data[100_000..100_000 + READ_AHEAD]);
        assert_eq!(f.inner.1, 2);
        let mut tail = [0u8; 8];
        f.read_at(199_992, &mut tail).unwrap();
        assert_eq!(tail, data[199_992..]);
        assert!(f.read_at(199_996, &mut tail).is_err());
        assert!(f.ready(0, 10));
    }
}
