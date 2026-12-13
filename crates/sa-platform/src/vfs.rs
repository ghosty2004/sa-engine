//! The Windows file namespace and the file APIs the ported code calls (CRT stdio for `CFileMgr`,
//! Win32 handles for `CdStream`), on [`GameFs`] trees.
//!
//! The original works with Windows paths: `CFileMgr::Initialise` stores `_getcwd()` (the game
//! folder) as its root, `ChangeDir` `_chdir`s into subfolders, data files are opened relative to
//! the current directory, and the user-files folder is `<My Documents>\GTA San Andreas User Files`
//! (`SHGetFolderPathA(CSIDL_PERSONAL)` in `CFileMgr::InitUserDirectories`). Phase B keeps those
//! strings: [`Vfs`] mounts the user's install at [`GAME_ROOT`] and a writable per-user folder at
//! [`DOCUMENTS`], keeps a current directory, and resolves every path case-insensitively through the
//! mounted trees. [`FileTable`] holds the open files behind the integer handles the game stores
//! (`HANDLE`s for Win32; for stdio the `_file` of the CRT `FILE` record sa-game hands out), with
//! MSVC CRT semantics where the game can observe them (text-mode CR/LF translation, `fgets`,
//! `feof`/error flags, `ftell`).

use std::io;
use std::sync::{Arc, Mutex};

use crate::fs::{GameFs, RandomRead, components};

/// Where the game folder appears in the Windows namespace (what `_getcwd` reports at start).
pub const GAME_ROOT: &str = "C:\\Program Files\\Rockstar Games\\GTA San Andreas";
/// `SHGetFolderPathA(CSIDL_PERSONAL)`.
pub const DOCUMENTS: &str = "C:\\Users\\Player\\Documents";

struct Mount {
    /// Lower-cased components of the Windows prefix, drive first (`c:`).
    prefix: Vec<String>,
    fs: Box<dyn GameFs>,
}

/// A tree with every write refused.
struct ReadOnly(Box<dyn GameFs>);

impl GameFs for ReadOnly {
    fn read(&self, path: &str) -> io::Result<Vec<u8>> {
        self.0.read(path)
    }
    fn open(&self, path: &str) -> io::Result<Box<dyn RandomRead>> {
        self.0.open(path)
    }
    fn exists(&self, path: &str) -> bool {
        self.0.exists(path)
    }
    fn is_dir(&self, path: &str) -> bool {
        self.0.is_dir(path)
    }
    fn list_dir(&self, path: &str) -> io::Result<Vec<String>> {
        self.0.list_dir(path)
    }
}

/// A file layer in front of the mounted trees, at the point where the original's file opens reach kernel32
/// (`CreateFileA`): given the absolute Windows path of the file the game opens (as [`Vfs::absolute_path`] spells it),
/// the replacement bytes or `None` for the disk (a host above the game registers one, e.g. for a mod's story
/// script).
pub type Redirect = fn(&str) -> Option<std::sync::Arc<Vec<u8>>>;

static REDIRECT: std::sync::RwLock<Option<Redirect>> = std::sync::RwLock::new(None);

/// Registers (or with `None` removes) the file redirect.
pub fn set_redirect(r: Option<Redirect>) {
    *REDIRECT.write().unwrap_or_else(|e| e.into_inner()) = r;
}

/// The redirect's answer for the path `path` names (only spelled out when a redirect is registered).
fn redirected(path: impl FnOnce() -> String) -> Option<std::sync::Arc<Vec<u8>>> {
    let r = (*REDIRECT.read().unwrap_or_else(|e| e.into_inner()))?;
    r(&path())
}

/// The Windows file namespace of the game process.
pub struct Vfs {
    mounts: Vec<Mount>,
    /// Current directory, absolute, without a trailing `\` (`C:\…\GTA San Andreas`).
    cwd: String,
}

/// Lower-cased absolute components of `path` relative to `cwd` (drive first), `.`/`..` applied.
fn absolute(cwd: &str, path: &str) -> Vec<String> {
    let p = path.trim();
    let bytes = p.as_bytes();
    let mut out: Vec<String> = Vec::new();
    let rest = if bytes.len() >= 2 && bytes[1] == b':' {
        // drive-absolute (a drive-relative "C:foo" is treated as absolute; the game never uses it)
        out.push(p[..2].to_ascii_lowercase());
        &p[2..]
    } else {
        let base = components(cwd);
        if p.starts_with(['\\', '/']) {
            out.extend(base.first().map(|d| d.to_ascii_lowercase()));
        } else {
            out.extend(base.iter().map(|c| c.to_ascii_lowercase()));
        }
        p
    };
    for c in components(rest) {
        if c == ".." {
            if out.len() > 1 {
                out.pop();
            }
        } else {
            out.push(c.to_ascii_lowercase());
        }
    }
    out
}

impl Vfs {
    /// The game folder at [`GAME_ROOT`] (current directory) and the per-user documents folder
    /// (`documents`, writable) at [`DOCUMENTS`].
    pub fn new(game: Box<dyn GameFs>, documents: Box<dyn GameFs>) -> Vfs {
        let mut v = Vfs {
            mounts: Vec::new(),
            cwd: GAME_ROOT.to_owned(),
        };
        // the user's install is never written to
        v.mount(GAME_ROOT, Box::new(ReadOnly(game)));
        v.mount(DOCUMENTS, documents);
        v
    }

    /// Mounts `fs` at the Windows directory `prefix` (longest prefix wins).
    pub fn mount(&mut self, prefix: &str, fs: Box<dyn GameFs>) {
        self.mounts.push(Mount {
            prefix: absolute("C:", prefix),
            fs,
        });
        self.mounts.sort_by_key(|m| std::cmp::Reverse(m.prefix.len()));
    }

    /// The absolute Windows spelling of `path` relative to the current directory (`C:\…\GTA San
    /// Andreas\data\script\main.scm`; below the mount points in lower case).
    pub fn absolute_path(&self, path: &str) -> String {
        self.display(&absolute(&self.cwd, path))
    }

    /// `_getcwd`: the current directory (no trailing `\`, like the CRT except at a drive root).
    pub fn getcwd(&self) -> String {
        self.cwd.clone()
    }

    /// `_chdir`: 0 on success, -1 if the directory does not exist (`ENOENT`).
    pub fn chdir(&mut self, path: &str) -> i32 {
        let abs = absolute(&self.cwd, path);
        if !self.is_dir_abs(&abs) {
            return -1;
        }
        self.cwd = self.display(&abs);
        0
    }

    /// The Windows spelling of absolute components: mount prefixes keep their configured case,
    /// the rest is lower case (Windows paths compare case-insensitively).
    fn display(&self, abs: &[String]) -> String {
        if let Some(m) = self.mounts.iter().find(|m| abs.starts_with(&m.prefix)) {
            let base = if m.prefix == absolute("C:", GAME_ROOT) {
                GAME_ROOT.to_owned()
            } else if m.prefix == absolute("C:", DOCUMENTS) {
                DOCUMENTS.to_owned()
            } else {
                m.prefix.join("\\").to_ascii_uppercase()
            };
            let rest = &abs[m.prefix.len()..];
            if rest.is_empty() {
                base
            } else {
                format!("{base}\\{}", rest.join("\\"))
            }
        } else if abs.len() == 1 {
            format!("{}\\", abs[0].to_ascii_uppercase())
        } else {
            abs.join("\\")
        }
    }

    fn locate(&self, abs: &[String]) -> Option<(&dyn GameFs, String)> {
        let m = self.mounts.iter().find(|m| abs.starts_with(&m.prefix))?;
        Some((m.fs.as_ref(), abs[m.prefix.len()..].join("/")))
    }

    fn is_dir_abs(&self, abs: &[String]) -> bool {
        // every prefix of a mount point exists as a directory
        if self.mounts.iter().any(|m| m.prefix.starts_with(abs)) {
            return true;
        }
        self.locate(abs).is_some_and(|(fs, p)| fs.is_dir(&p))
    }

    /// Resolves a Windows path to (tree, path inside the tree).
    pub fn resolve(&self, path: &str) -> io::Result<(&dyn GameFs, String)> {
        let abs = absolute(&self.cwd, path);
        self.locate(&abs)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{path}: outside every mount")))
    }

    pub fn exists(&self, path: &str) -> bool {
        let abs = absolute(&self.cwd, path);
        self.is_dir_abs(&abs) || self.locate(&abs).is_some_and(|(fs, p)| fs.exists(&p))
    }

    pub fn is_dir(&self, path: &str) -> bool {
        self.is_dir_abs(&absolute(&self.cwd, path))
    }

    /// `_mkdir`/`CreateDirectoryA`.
    pub fn mkdir(&self, path: &str) -> io::Result<()> {
        let (fs, p) = self.resolve(path)?;
        fs.create_dir(&p)
    }

    pub fn read(&self, path: &str) -> io::Result<Vec<u8>> {
        if let Some(data) = redirected(|| self.absolute_path(path)) {
            return Ok(data.as_ref().clone());
        }
        let (fs, p) = self.resolve(path)?;
        fs.read(&p)
    }

    pub fn write(&self, path: &str, data: &[u8]) -> io::Result<()> {
        let (fs, p) = self.resolve(path)?;
        fs.write_file(&p, data)
    }

    pub fn remove(&self, path: &str) -> io::Result<()> {
        let (fs, p) = self.resolve(path)?;
        fs.remove_file(&p)
    }

    fn open_read(&self, path: &str) -> io::Result<Box<dyn RandomRead>> {
        if let Some(data) = redirected(|| self.absolute_path(path)) {
            return Ok(Box::new(crate::fs::MemFile(data)));
        }
        let (fs, p) = self.resolve(path)?;
        fs.open(&p)
    }

    /// `FindFirstFileA(pattern)`'s matches: the entries of the pattern's directory whose names match its last
    /// component (`*` and `?`, case-insensitive; `*.*` matches every name), `.` and `..` first below a drive root.
    /// `None` when the directory does not exist or nothing matches (`ERROR_FILE_NOT_FOUND`).
    pub fn find(&self, pattern: &str) -> Option<Vec<FindEntry>> {
        let (dir, mask) = match pattern.rfind(['\\', '/']) {
            Some(i) => (&pattern[..i], &pattern[i + 1..]),
            None => ("", pattern),
        };
        let mask = if mask == "*.*" { "*" } else { mask };
        let abs = absolute(&self.cwd, dir);
        if !self.is_dir_abs(&abs) {
            return None;
        }
        let mut found = Vec::new();
        if abs.len() > 1 {
            found.extend([".", ".."].map(|n| FindEntry { name: n.to_owned(), dir: true, size: 0 }));
        }
        if let Some((fs, p)) = self.locate(&abs) {
            // NTFS's order: names compared upper-cased
            let mut names = fs.list_dir(&p).unwrap_or_default();
            names.sort_by_cached_key(|n| n.to_uppercase());
            for name in names {
                let child = if p.is_empty() { name.clone() } else { format!("{p}/{name}") };
                let dir = fs.is_dir(&child);
                let size = if dir { 0 } else { fs.open(&child).map_or(0, |f| f.len()) };
                found.push(FindEntry { name, dir, size });
            }
        }
        found.retain(|e| wildcard_match(mask, &e.name));
        if found.is_empty() { None } else { Some(found) }
    }
}

/// A directory entry [`Vfs::find`] reports (`WIN32_FIND_DATAA`'s name, attributes and size).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindEntry {
    pub name: String,
    pub dir: bool,
    pub size: u64,
}

/// Whether `name` matches the Windows mask `mask` (`*` any run, `?` one character; ASCII case-insensitive).
fn wildcard_match(mask: &str, name: &str) -> bool {
    let (m, n) = (mask.as_bytes(), name.as_bytes());
    let (mut i, mut j) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while j < n.len() {
        if i < m.len() && (m[i] == b'?' || m[i].eq_ignore_ascii_case(&n[j])) {
            i += 1;
            j += 1;
        } else if i < m.len() && m[i] == b'*' {
            star = Some((i, j));
            i += 1;
        } else if let Some((si, sj)) = star {
            i = si + 1;
            j = sj + 1;
            star = Some((si, sj + 1));
        } else {
            return false;
        }
    }
    m[i..].iter().all(|&c| c == b'*')
}

// --------------------------------------------------------------------------- open files ---

/// A parsed `fopen` mode string (MSVC: `r w a`, optional `+`, `b`/`t`; text is the default).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenMode {
    pub read: bool,
    pub write: bool,
    pub append: bool,
    pub truncate: bool,
    pub create: bool,
    pub text: bool,
}

impl OpenMode {
    pub fn parse(mode: &str) -> Option<OpenMode> {
        let mut c = mode.chars();
        let mut m = match c.next()? {
            'r' => OpenMode {
                read: true,
                write: false,
                append: false,
                truncate: false,
                create: false,
                text: true,
            },
            'w' => OpenMode {
                read: false,
                write: true,
                append: false,
                truncate: true,
                create: true,
                text: true,
            },
            'a' => OpenMode {
                read: false,
                write: true,
                append: true,
                truncate: false,
                create: true,
                text: true,
            },
            _ => return None,
        };
        for ch in c {
            match ch {
                '+' => {
                    m.read = true;
                    m.write = true;
                }
                'b' => m.text = false,
                't' => m.text = true,
                // MSVC extensions (c, n, S, R, T, D) do not change the data
                _ => {}
            }
        }
        Some(m)
    }
}

/// An open read-only file that a caller may read outside the [`FileTable`] ([`FileTable::claim_read`]).
pub type SharedRead = Arc<Mutex<Box<dyn RandomRead>>>;

fn lock(r: &SharedRead) -> std::sync::MutexGuard<'_, Box<dyn RandomRead>> {
    r.lock().unwrap_or_else(|e| e.into_inner())
}

enum Body {
    /// Read-only, streamed from the tree (the IMG archives are ~1 GB).
    Stream(SharedRead),
    /// Read/write, in memory; written back on flush/close.
    Buffer {
        data: Vec<u8>,
        path: String,
        dirty: bool,
    },
}

struct OpenFile {
    body: Body,
    pos: u64,
    mode: OpenMode,
    eof: bool,
    error: bool,
}

impl OpenFile {
    fn len(&self) -> u64 {
        match &self.body {
            Body::Stream(r) => lock(r).len(),
            Body::Buffer { data, .. } => data.len() as u64,
        }
    }

    fn read_raw(&mut self, out: &mut [u8]) -> usize {
        let len = self.len();
        let n = (len.saturating_sub(self.pos)).min(out.len() as u64) as usize;
        let ok = match &mut self.body {
            Body::Stream(r) => lock(r).read_at(self.pos, &mut out[..n]).is_ok(),
            Body::Buffer { data, .. } => {
                out[..n].copy_from_slice(&data[self.pos as usize..self.pos as usize + n]);
                true
            }
        };
        if !ok {
            self.error = true;
            return 0;
        }
        self.pos += n as u64;
        n
    }
}

/// Seek origins (`SEEK_SET`, `SEEK_CUR`, `SEEK_END`; `FILE_BEGIN`… have the same values).
pub const SEEK_SET: i32 = 0;
pub const SEEK_CUR: i32 = 1;
pub const SEEK_END: i32 = 2;

/// Open files behind integer handles. Handles start at [`FileTable::FIRST_HANDLE`] and are
/// multiples of 4 (like real `FILE*`/`HANDLE` values, so code that tests them against 0 or
/// `INVALID_HANDLE_VALUE` behaves).
#[derive(Default)]
pub struct FileTable {
    files: Vec<Option<OpenFile>>,
}

impl FileTable {
    pub const FIRST_HANDLE: u32 = 0x1000;

    fn handle_of(i: usize) -> u32 {
        Self::FIRST_HANDLE + 4 * i as u32
    }

    fn get(&mut self, h: u32) -> Option<&mut OpenFile> {
        let i = h.checked_sub(Self::FIRST_HANDLE)?;
        if i % 4 != 0 {
            return None;
        }
        self.files.get_mut((i / 4) as usize)?.as_mut()
    }

    fn insert(&mut self, f: OpenFile) -> u32 {
        let i = match self.files.iter().position(Option::is_none) {
            Some(i) => {
                self.files[i] = Some(f);
                i
            }
            None => {
                self.files.push(Some(f));
                self.files.len() - 1
            }
        };
        Self::handle_of(i)
    }

    /// Number of open files.
    pub fn open_count(&self) -> usize {
        self.files.iter().flatten().count()
    }

    /// `fopen(path, mode)`: a handle, or `None` (the CRT returns NULL).
    pub fn fopen(&mut self, vfs: &Vfs, path: &str, mode: &str) -> Option<u32> {
        let m = OpenMode::parse(mode)?;
        let body = if !m.write {
            Body::Stream(Arc::new(Mutex::new(vfs.open_read(path).ok()?)))
        } else {
            let (fs, p) = vfs.resolve(path).ok()?;
            let data = if m.truncate {
                Vec::new()
            } else {
                match fs.read(&p) {
                    Ok(d) => d,
                    Err(_) if m.create => Vec::new(),
                    Err(_) => return None,
                }
            };
            // creating the file now makes a failing (read-only) target fail at fopen, like the CRT
            if m.truncate || !fs.exists(&p) {
                fs.write_file(&p, &data).ok()?;
            }
            Body::Buffer {
                data,
                path: path.to_owned(),
                dirty: false,
            }
        };
        let mut f = OpenFile {
            body,
            pos: 0,
            mode: m,
            eof: false,
            error: false,
        };
        if m.append {
            f.pos = f.len();
        }
        Some(self.insert(f))
    }

    /// `fread(buf, 1, n, f)` / `ReadFile`: bytes read. Text mode drops the `\r` of `\r\n` pairs
    /// and stops at Ctrl-Z, as the MSVC CRT does; a short read sets the EOF flag.
    pub fn read(&mut self, h: u32, out: &mut [u8]) -> usize {
        let Some(f) = self.get(h) else { return 0 };
        if !f.mode.read {
            f.error = true;
            return 0;
        }
        if !f.mode.text {
            let n = f.read_raw(out);
            if n < out.len() {
                f.eof = true;
            }
            return n;
        }
        let mut n = 0;
        let mut byte = [0u8; 1];
        while n < out.len() {
            if f.read_raw(&mut byte) == 0 {
                f.eof = true;
                break;
            }
            match byte[0] {
                0x1A => {
                    f.pos -= 1;
                    f.eof = true;
                    break;
                }
                b'\r' => {
                    let mut next = [0u8; 1];
                    out[n] = match f.read_raw(&mut next) {
                        1 if next[0] == b'\n' => b'\n',
                        1 => {
                            f.pos -= 1;
                            b'\r'
                        }
                        // `\r` at the end of the file stays a `\r`
                        _ => b'\r',
                    };
                }
                b => out[n] = b,
            }
            n += 1;
        }
        n
    }

    /// `fgets(buf, n, f)`: at most `n - 1` bytes, up to and including `\n`, NUL-terminated.
    /// `None` when nothing could be read (EOF or error), like the CRT's NULL.
    pub fn gets(&mut self, h: u32, n: usize) -> Option<Vec<u8>> {
        let mut line = Vec::new();
        let mut b = [0u8; 1];
        while line.len() + 1 < n {
            if self.read(h, &mut b) == 0 {
                break;
            }
            line.push(b[0]);
            if b[0] == b'\n' {
                break;
            }
        }
        if line.is_empty() && n > 1 {
            return None;
        }
        line.push(0);
        Some(line)
    }

    /// `fwrite(buf, 1, n, f)` / `WriteFile`: bytes written (text mode writes `\n` as `\r\n`).
    pub fn write(&mut self, h: u32, src: &[u8]) -> usize {
        let Some(f) = self.get(h) else { return 0 };
        if !f.mode.write {
            f.error = true;
            return 0;
        }
        if f.mode.append {
            f.pos = f.len();
        }
        let text = f.mode.text;
        let Body::Buffer { data, dirty, .. } = &mut f.body else {
            f.error = true;
            return 0;
        };
        let mut bytes = Vec::with_capacity(src.len());
        for &b in src {
            if text && b == b'\n' {
                bytes.push(b'\r');
            }
            bytes.push(b);
        }
        let pos = f.pos as usize;
        if data.len() < pos {
            data.resize(pos, 0);
        }
        let end = pos + bytes.len();
        if data.len() < end {
            data.resize(end, 0);
        }
        data[pos..end].copy_from_slice(&bytes);
        *dirty = true;
        f.pos = end as u64;
        src.len()
    }

    /// `fseek`/`SetFilePointer`: 0 on success, -1 on a bad origin or a negative position. Clears
    /// the EOF flag.
    pub fn seek(&mut self, h: u32, offset: i64, origin: i32) -> i32 {
        let Some(f) = self.get(h) else { return -1 };
        let base = match origin {
            SEEK_SET => 0,
            SEEK_CUR => f.pos as i64,
            SEEK_END => f.len() as i64,
            _ => return -1,
        };
        let p = base + offset;
        if p < 0 {
            return -1;
        }
        f.pos = p as u64;
        f.eof = false;
        0
    }

    /// `ftell`: the byte position (MSVC reports the file offset, also in text mode).
    pub fn tell(&mut self, h: u32) -> i64 {
        self.get(h).map_or(-1, |f| f.pos as i64)
    }

    /// The file size (`GetFileSize`, or the RW `rwfseek(END)`/`rwftell` pair).
    pub fn size(&mut self, h: u32) -> Option<u64> {
        self.get(h).map(|f| f.len())
    }

    pub fn eof(&mut self, h: u32) -> bool {
        self.get(h).is_some_and(|f| f.eof)
    }

    pub fn error(&mut self, h: u32) -> bool {
        self.get(h).is_some_and(|f| f.error)
    }

    /// Reads `out.len()` bytes at `offset` without moving the position (overlapped `ReadFile`).
    pub fn read_at(&mut self, h: u32, offset: u64, out: &mut [u8]) -> usize {
        let Some(f) = self.get(h) else { return 0 };
        let saved = f.pos;
        f.pos = offset;
        let n = f.read_raw(out);
        f.pos = saved;
        n
    }

    /// A read of up to `n` bytes at `offset` of `h` that the caller makes itself, without holding the table: the
    /// file's reader and the byte count (clamped at the end), as [`FileTable::read_at`] would read. `None` for an
    /// in-memory file or an unknown handle (read those with [`FileTable::read_at`]). Lets a thread read a large
    /// range while other threads use the table (the streaming thread's overlapped `ReadFile`).
    pub fn claim_read(&mut self, h: u32, offset: u64, n: usize) -> Option<(SharedRead, usize)> {
        let Body::Stream(r) = &self.get(h)?.body else { return None };
        let n = lock(r).len().saturating_sub(offset).min(n as u64) as usize;
        Some((Arc::clone(r), n))
    }

    /// Whether a read of `len` bytes at `offset` of `h` would complete without waiting ([`RandomRead::ready`]); an
    /// unknown handle or an in-memory file is ready.
    pub fn ready_at(&mut self, h: u32, offset: u64, len: u64) -> bool {
        match self.get(h).map(|f| &mut f.body) {
            Some(Body::Stream(r)) => lock(r).ready(offset, len),
            _ => true,
        }
    }

    /// Writes buffered changes back (`fflush`).
    pub fn flush(&mut self, vfs: &Vfs, h: u32) -> io::Result<()> {
        let Some(f) = self.get(h) else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        if let Body::Buffer { data, path, dirty } = &mut f.body
            && *dirty
        {
            vfs.write(path, data)?;
            *dirty = false;
        }
        Ok(())
    }

    /// `fclose`/`CloseHandle`: 0, or -1 (EOF) for an unknown handle or a failed write-back.
    pub fn close(&mut self, vfs: &Vfs, h: u32) -> i32 {
        if self.get(h).is_none() {
            return -1;
        }
        let r = self.flush(vfs, h);
        let i = ((h - Self::FIRST_HANDLE) / 4) as usize;
        self.files[i] = None;
        if r.is_ok() { 0 } else { -1 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::MemFs;

    fn vfs() -> Vfs {
        let mut game = MemFs::default();
        game.insert(
            "DATA/gta.dat",
            b"IDE DATA\\DEFAULT.IDE\r\nIMG MODELS\\GTA_INT.IMG\r\n\x1Atail".to_vec(),
        );
        game.insert("models/gta3.img", vec![7; 64]);
        Vfs::new(Box::new(game), Box::new(MemFs::default()))
    }

    #[test]
    fn cwd_and_paths() {
        let mut v = vfs();
        assert_eq!(v.getcwd(), GAME_ROOT);
        assert!(v.exists("data\\GTA.DAT"));
        assert_eq!(v.chdir("DATA\\"), 0);
        assert!(v.getcwd().ends_with("GTA San Andreas\\data"));
        assert!(v.exists("gta.dat") && v.exists("..\\MODELS\\gta3.img"));
        assert_eq!(v.chdir("\\nowhere"), -1);
        assert_eq!(v.chdir(&format!("{GAME_ROOT}\\")), 0);
        assert_eq!(v.getcwd(), GAME_ROOT);
        assert!(v.is_dir("C:\\Users") && v.is_dir(DOCUMENTS));
        let user = format!("{DOCUMENTS}\\GTA San Andreas User Files");
        assert!(!v.exists(&user));
        v.mkdir(&user).unwrap();
        assert!(v.is_dir(&user.to_uppercase()));
    }

    #[test]
    fn absolute_paths_for_the_redirect() {
        let mut v = vfs();
        assert_eq!(v.chdir("DATA"), 0);
        assert_eq!(v.absolute_path("Script\\MAIN.scm"), format!("{GAME_ROOT}\\data\\script\\main.scm"));
        assert_eq!(v.absolute_path("..\\models\\gta3.img"), format!("{GAME_ROOT}\\models\\gta3.img"));
    }

    #[test]
    fn text_mode_reads() {
        let v = vfs();
        let mut t = FileTable::default();
        let h = t.fopen(&v, "data\\gta.dat", "r").unwrap();
        assert_eq!(t.gets(h, 256).unwrap(), b"IDE DATA\\DEFAULT.IDE\n\0");
        assert_eq!(t.gets(h, 5).unwrap(), b"IMG \0");
        assert_eq!(t.gets(h, 256).unwrap(), b"MODELS\\GTA_INT.IMG\n\0");
        assert!(t.gets(h, 256).is_none() && t.eof(h));
        assert_eq!(t.close(&v, h), 0);
        let h = t.fopen(&v, "data\\gta.dat", "rb").unwrap();
        let mut b = [0u8; 100];
        assert_eq!(t.read(h, &mut b), 51);
        assert_eq!(t.tell(h), 51);
        assert_eq!(t.seek(h, -4, SEEK_END), 0);
        assert_eq!(t.read(h, &mut b[..4]), 4);
        assert_eq!(&b[..4], b"tail");
        assert!(t.fopen(&v, "data\\none.dat", "rb").is_none());
        let h = t.fopen(&v, "models\\gta3.img", "rb").unwrap();
        let (r, n) = t.claim_read(h, 60, 8).unwrap();
        assert_eq!(n, 4);
        r.lock().unwrap().read_at(60, &mut b[..n]).unwrap();
        assert_eq!(&b[..4], &[7; 4]);
        assert_eq!(t.tell(h), 0);
        assert!(
            t.fopen(&v, "data\\gta.dat", "wb").is_none(),
            "the game folder is read-only"
        );
    }

    #[test]
    fn find_lists_matching_entries() {
        let v = vfs();
        let tracks = format!("{DOCUMENTS}\\User Tracks");
        v.mkdir(&tracks).unwrap();
        v.mkdir(&format!("{tracks}\\Album")).unwrap();
        v.write(&format!("{tracks}\\Song.WAV"), &[0; 44]).unwrap();
        v.write(&format!("{tracks}\\notes"), b"x").unwrap();
        let names = |p: &str| v.find(p).map(|e| e.iter().map(|e| (e.name.clone(), e.dir, e.size)).collect::<Vec<_>>());
        assert_eq!(
            names(&format!("{tracks}\\\\*.*")).unwrap(),
            [
                (".".into(), true, 0),
                ("..".into(), true, 0),
                ("album".into(), true, 0),
                ("notes".into(), false, 1),
                ("song.wav".into(), false, 44)
            ]
        );
        assert_eq!(names(&format!("{tracks}\\*.WAV")).unwrap(), [("song.wav".into(), false, 44)]);
        assert_eq!(names(&format!("{tracks}\\S?ng.*")).unwrap(), [("song.wav".into(), false, 44)]);
        assert!(names(&format!("{tracks}\\*.mp3")).is_none());
        assert!(names(&format!("{DOCUMENTS}\\none\\*.*")).is_none());
        assert!(wildcard_match("*a*b", "xxaYYb") && !wildcard_match("*a*b", "xxaYYbc"));
    }

    #[test]
    fn user_files_round_trip() {
        let v = vfs();
        let mut t = FileTable::default();
        let p = format!("{DOCUMENTS}\\gta_sa.set");
        let h = t.fopen(&v, &p, "wb").unwrap();
        assert_eq!(t.write(h, b"abc"), 3);
        assert_eq!(t.close(&v, h), 0);
        let h = t.fopen(&v, &p, "ab").unwrap();
        t.write(h, b"d\n");
        t.close(&v, h);
        assert_eq!(v.read(&p).unwrap(), b"abcd\n");
        let h = t.fopen(&v, &p, "w").unwrap();
        t.write(h, b"x\ny");
        t.close(&v, h);
        assert_eq!(v.read(&p).unwrap(), b"x\r\ny");
        assert_eq!(t.open_count(), 0);
    }
}
