//! Packed game folders: one container file that holds a game folder (and default command-line
//! arguments) after any leading bytes, typically an executable (`sa-pack`, docs/tools/sa-pack.md).
//!
//! Layout, all integers little-endian:
//!
//! ```text
//! [leading bytes: the engine executable]
//! [file data, back to back, in index order]
//! [index]   u32 file count, per file: u16 path length, path (UTF-8, `/` separated, as stored),
//!           u64 absolute offset, u64 length;
//!           u32 argument count, per argument: u16 length, argument (UTF-8)
//! [footer]  MAGIC (8 bytes), u64 index offset, u64 index length, u64 payload start
//! ```
//!
//! The footer is the last [`FOOTER_LEN`] bytes, so a reader finds the payload from the end of the
//! file whatever comes before it. [`PackWriter`] writes the payload, [`PackFs`] serves it as a
//! read-only [`GameFs`] with the game's case-insensitive paths.

use std::collections::HashMap;
use std::io::{self, Read, Write};

use crate::fs::{GameFs, RandomRead, components};

/// Files under this folder of the pack are not part of the game folder: the shared libraries the packed
/// executable puts on its library path before it starts (`--libs` of `sa-pack`).
pub const LIB_DIR: &str = ".sa-pack/lib";

/// Identifies the footer (format version 1).
pub const MAGIC: [u8; 8] = *b"SAPACK\x00\x01";
/// The footer's size: the magic and three `u64`s.
pub const FOOTER_LEN: u64 = 32;

/// One packed file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The path relative to the game folder, `/` separated, in its stored case.
    pub path: String,
    /// Absolute offset of the data in the container.
    pub offset: u64,
    pub len: u64,
}

/// The footer and index of a container.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Index {
    pub entries: Vec<Entry>,
    /// Arguments the packed program uses when it is started without any.
    pub args: Vec<String>,
    /// Where the payload begins (the length of the leading bytes).
    pub payload_start: u64,
}

fn invalid(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

fn put_str(out: &mut Vec<u8>, s: &str) -> io::Result<()> {
    let n = u16::try_from(s.len()).map_err(|_| invalid(format!("{s}: longer than 65535 bytes")))?;
    out.extend_from_slice(&n.to_le_bytes());
    out.extend_from_slice(s.as_bytes());
    Ok(())
}

struct Cursor<'a>(&'a [u8]);

impl Cursor<'_> {
    fn take(&mut self, n: usize) -> io::Result<&[u8]> {
        if self.0.len() < n {
            return Err(invalid("pack index is truncated"));
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u16(&mut self) -> io::Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap_or_default()))
    }
    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap_or_default()))
    }
    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap_or_default()))
    }
    fn str(&mut self) -> io::Result<String> {
        let n = self.u16()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| invalid("pack index: path is not UTF-8"))
    }
}

impl Index {
    fn encode(&self) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        let n = u32::try_from(self.entries.len()).map_err(|_| invalid("too many files"))?;
        out.extend_from_slice(&n.to_le_bytes());
        for e in &self.entries {
            put_str(&mut out, &e.path)?;
            out.extend_from_slice(&e.offset.to_le_bytes());
            out.extend_from_slice(&e.len.to_le_bytes());
        }
        let n = u32::try_from(self.args.len()).map_err(|_| invalid("too many arguments"))?;
        out.extend_from_slice(&n.to_le_bytes());
        for a in &self.args {
            put_str(&mut out, a)?;
        }
        Ok(out)
    }

    fn decode(bytes: &[u8], payload_start: u64) -> io::Result<Index> {
        let mut c = Cursor(bytes);
        let n = c.u32()?;
        let mut entries = Vec::with_capacity(n.min(1 << 16) as usize);
        for _ in 0..n {
            entries.push(Entry { path: c.str()?, offset: c.u64()?, len: c.u64()? });
        }
        let n = c.u32()?;
        let mut args = Vec::new();
        for _ in 0..n {
            args.push(c.str()?);
        }
        Ok(Index { entries, args, payload_start })
    }

    /// Reads the index of `container`; `Ok(None)` when it carries no pack (no footer magic).
    pub fn read(container: &mut dyn RandomRead) -> io::Result<Option<Index>> {
        let size = container.len();
        if size < FOOTER_LEN {
            return Ok(None);
        }
        let mut f = [0u8; FOOTER_LEN as usize];
        container.read_at(size - FOOTER_LEN, &mut f)?;
        if f[..8] != MAGIC {
            return Ok(None);
        }
        let word = |i: usize| u64::from_le_bytes(f[i..i + 8].try_into().unwrap_or_default());
        let (index_offset, index_len, payload_start) = (word(8), word(16), word(24));
        let end = size - FOOTER_LEN;
        if payload_start > index_offset || index_offset.checked_add(index_len) != Some(end) {
            return Err(invalid("pack footer does not match the file size"));
        }
        let mut bytes = vec![0u8; usize::try_from(index_len).map_err(|_| invalid("pack index too large"))?];
        container.read_at(index_offset, &mut bytes)?;
        let index = Index::decode(&bytes, payload_start)?;
        if let Some(e) = index
            .entries
            .iter()
            .find(|e| e.offset < payload_start || e.offset.checked_add(e.len).is_none_or(|x| x > index_offset))
        {
            return Err(invalid(format!("{}: data outside the payload", e.path)));
        }
        Ok(Some(index))
    }
}

/// Writes a payload after `payload_start` bytes the caller has already written to `out`.
pub struct PackWriter<W: Write> {
    out: W,
    pos: u64,
    index: Index,
}

impl<W: Write> PackWriter<W> {
    pub fn new(out: W, payload_start: u64) -> PackWriter<W> {
        PackWriter { out, pos: payload_start, index: Index { payload_start, ..Index::default() } }
    }

    /// Appends one file; `path` is relative to the game folder (`/` separated).
    pub fn add(&mut self, path: &str, data: &mut dyn Read) -> io::Result<u64> {
        let len = io::copy(data, &mut self.out)?;
        self.index.entries.push(Entry { path: components(path).join("/"), offset: self.pos, len });
        self.pos += len;
        Ok(len)
    }

    /// Writes the index and footer; returns the writer and the container's total size.
    pub fn finish(mut self, args: Vec<String>) -> io::Result<(W, u64)> {
        self.index.args = args;
        let index = self.index.encode()?;
        let index_offset = self.pos;
        self.out.write_all(&index)?;
        self.out.write_all(&MAGIC)?;
        for v in [index_offset, index.len() as u64, self.index.payload_start] {
            self.out.write_all(&v.to_le_bytes())?;
        }
        self.out.flush()?;
        Ok((self.out, index_offset + index.len() as u64 + FOOTER_LEN))
    }
}

/// The case-folded lookup key of a game path (`..` steps up).
fn key(path: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for c in components(path) {
        if c == ".." {
            out.pop();
        } else {
            out.push(c.to_ascii_lowercase());
        }
    }
    out.join("/")
}

/// Opens a fresh handle on the container (one per opened file).
pub type Opener = Box<dyn Fn() -> io::Result<Box<dyn RandomRead>> + Send + Sync>;

/// A read-only game folder served from a container's payload.
pub struct PackFs {
    open: Opener,
    files: HashMap<String, (u64, u64)>,
    /// Directory key → the names in it, as stored, sorted.
    dirs: HashMap<String, Vec<String>>,
    args: Vec<String>,
    /// The packed libraries ([`LIB_DIR`]): file name, offset, length.
    libs: Vec<Entry>,
    /// Identifies the libraries' contents (their cache folder's name).
    libs_key: u64,
}

impl PackFs {
    /// Reads the container's index; `Ok(None)` when it carries no pack.
    pub fn new(open: Opener) -> io::Result<Option<PackFs>> {
        let Some(index) = Index::read(open()?.as_mut())? else {
            return Ok(None);
        };
        let mut files = HashMap::new();
        let mut dirs: HashMap<String, Vec<String>> = HashMap::new();
        dirs.insert(String::new(), Vec::new());
        let mut libs = Vec::new();
        // FNV-1a over the container's layout and the libraries' names and places
        let mut libs_key = 0xcbf2_9ce4_8422_2325u64;
        let mut mix = |b: &[u8]| {
            for &x in b {
                libs_key = (libs_key ^ u64::from(x)).wrapping_mul(0x0100_0000_01b3);
            }
        };
        mix(&index.payload_start.to_le_bytes());
        for e in index.entries {
            if let Some(name) = key(&e.path).strip_prefix(&format!("{LIB_DIR}/")).map(|_| {
                e.path.rsplit('/').next().unwrap_or_default().to_owned()
            }) {
                mix(name.as_bytes());
                mix(&e.offset.to_le_bytes());
                mix(&e.len.to_le_bytes());
                libs.push(Entry { path: name, ..e });
                continue;
            }
            let parts = components(&e.path);
            for i in 0..parts.len() {
                let parent = parts[..i].join("/").to_ascii_lowercase();
                let names = dirs.entry(parent).or_default();
                if !names.iter().any(|n| n.eq_ignore_ascii_case(parts[i])) {
                    names.push(parts[i].to_owned());
                }
                if i + 1 < parts.len() {
                    dirs.entry(parts[..=i].join("/").to_ascii_lowercase()).or_default();
                }
            }
            files.insert(key(&e.path), (e.offset, e.len));
        }
        for names in dirs.values_mut() {
            names.sort();
        }
        Ok(Some(PackFs { open, files, dirs, args: index.args, libs, libs_key }))
    }

    /// The default arguments stored in the pack.
    pub fn args(&self) -> &[String] {
        &self.args
    }

    /// The game folder's files (the libraries not counted).
    pub fn file_count(&self) -> usize {
        self.files.len()
    }

    /// The packed libraries (file names, no folders).
    pub fn libs(&self) -> &[Entry] {
        &self.libs
    }

    fn read_range(&self, offset: u64, len: u64) -> io::Result<Vec<u8>> {
        let mut buf = vec![0u8; usize::try_from(len).map_err(|_| io::ErrorKind::OutOfMemory)?];
        (self.open)()?.read_at(offset, &mut buf)?;
        Ok(buf)
    }

    fn find(&self, path: &str) -> io::Result<(u64, u64)> {
        self.files
            .get(&key(path))
            .copied()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{path}: not in the pack")))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl PackFs {
    /// The pack carried by the file at `path` (an executable made by `sa-pack`), if any.
    pub fn from_file(path: &std::path::Path) -> io::Result<Option<PackFs>> {
        let path = path.to_path_buf();
        PackFs::new(Box::new(move || {
            Ok(Box::new(crate::fs::StdFile::open(&path)?) as Box<dyn RandomRead>)
        }))
    }

    /// Writes the packed libraries into a folder under `cache_root` named after their contents (kept for later
    /// starts) and returns it; `None` when the pack has none.
    pub fn extract_libs(&self, cache_root: &std::path::Path) -> io::Result<Option<std::path::PathBuf>> {
        if self.libs.is_empty() {
            return Ok(None);
        }
        let dir = cache_root.join(format!("{:016x}", self.libs_key));
        if dir.join(".complete").is_file() {
            return Ok(Some(dir));
        }
        let tmp = cache_root.join(format!("{:016x}.{}", self.libs_key, std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp)?;
        for e in &self.libs {
            std::fs::write(tmp.join(&e.path), self.read_range(e.offset, e.len)?)?;
        }
        std::fs::write(tmp.join(".complete"), b"")?;
        match std::fs::rename(&tmp, &dir) {
            Ok(()) => {}
            // another start extracted them first
            Err(_) if dir.join(".complete").is_file() => {
                let _ = std::fs::remove_dir_all(&tmp);
            }
            Err(e) => return Err(e),
        }
        Ok(Some(dir))
    }

    /// The pack appended to the running executable, if any.
    pub fn from_current_exe() -> io::Result<Option<PackFs>> {
        PackFs::from_file(&std::env::current_exe()?)
    }
}

/// One packed file: a window on the container.
struct Slice {
    inner: Box<dyn RandomRead>,
    base: u64,
    len: u64,
}

impl RandomRead for Slice {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        if offset.checked_add(buf.len() as u64).is_none_or(|end| end > self.len) {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.inner.read_at(self.base + offset, buf)
    }
    fn len(&self) -> u64 {
        self.len
    }
    fn ready(&mut self, offset: u64, len: u64) -> bool {
        self.inner.ready(self.base + offset, len)
    }
}

impl GameFs for PackFs {
    fn read(&self, path: &str) -> io::Result<Vec<u8>> {
        let mut f = self.open(path)?;
        let mut buf = vec![0u8; usize::try_from(f.len()).map_err(|_| io::ErrorKind::OutOfMemory)?];
        f.read_at(0, &mut buf)?;
        Ok(buf)
    }
    fn open(&self, path: &str) -> io::Result<Box<dyn RandomRead>> {
        let (base, len) = self.find(path)?;
        Ok(Box::new(Slice { inner: (self.open)()?, base, len }))
    }
    fn exists(&self, path: &str) -> bool {
        let k = key(path);
        self.files.contains_key(&k) || self.dirs.contains_key(&k)
    }
    fn is_dir(&self, path: &str) -> bool {
        self.dirs.contains_key(&key(path))
    }
    fn list_dir(&self, path: &str) -> io::Result<Vec<String>> {
        self.dirs.get(&key(path)).cloned().ok_or_else(|| io::ErrorKind::NotFound.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::MemFile;
    use std::sync::Arc;

    fn container(lead: &[u8], files: &[(&str, &[u8])], args: &[&str]) -> Arc<Vec<u8>> {
        let mut out = lead.to_vec();
        let mut w = PackWriter::new(&mut out, lead.len() as u64);
        for (p, d) in files {
            w.add(p, &mut &d[..]).unwrap();
        }
        let (_, size) = w.finish(args.iter().map(|s| s.to_string()).collect()).unwrap();
        assert_eq!(size, out.len() as u64);
        Arc::new(out)
    }

    fn fs_of(c: Arc<Vec<u8>>) -> Option<PackFs> {
        PackFs::new(Box::new(move || Ok(Box::new(MemFile(c.clone())) as Box<dyn RandomRead>))).unwrap()
    }

    #[test]
    fn round_trip() {
        let c = container(
            b"\x7fELF-engine",
            &[
                ("models/gta3.img", b"img"),
                ("Data/Maps/LAe.IDE", b"objs"),
                ("data/gta.dat", b""),
                (".sa-pack/lib/libxkbcommon.so.0", b"elf"),
            ],
            &["--window", "--persistent-documents"],
        );
        let fs = fs_of(c).unwrap();
        assert_eq!(fs.args(), ["--window", "--persistent-documents"]);
        assert_eq!(fs.read("MODELS\\GTA3.IMG").unwrap(), b"img");
        assert_eq!(fs.read("data\\maps\\..\\maps\\lae.ide ").unwrap(), b"objs");
        assert_eq!(fs.read("DATA/GTA.DAT").unwrap(), b"");
        let mut f = fs.open("data/maps/LAE.IDE").unwrap();
        let mut b = [0u8; 2];
        f.read_at(2, &mut b).unwrap();
        assert_eq!(&b, b"js");
        assert!(f.read_at(3, &mut b).is_err());
        assert!(fs.is_dir("DATA/maps") && fs.exists("data") && !fs.exists("data/none"));
        assert_eq!(fs.list_dir("").unwrap(), vec!["Data", "models"]);
        assert_eq!(fs.list_dir("data").unwrap(), vec!["Maps", "gta.dat"]);
        assert!(fs.write_file("x", b"").is_err());
        // the libraries are not part of the game folder
        assert_eq!(fs.file_count(), 3);
        assert!(!fs.exists(".sa-pack"));
        assert_eq!(fs.libs().len(), 1);
        assert_eq!(fs.libs()[0].path, "libxkbcommon.so.0");
        assert_eq!(fs.read_range(fs.libs()[0].offset, 3).unwrap(), b"elf");
    }

    #[test]
    fn libraries_are_extracted_once() {
        let fs = fs_of(container(b"lead", &[("a", b"1"), (".sa-pack/lib/liba.so.1", b"lib-a")], &[])).unwrap();
        let root = std::env::temp_dir().join(format!("sa-platform-pack-{}", std::process::id()));
        let dir = fs.extract_libs(&root).unwrap().unwrap();
        assert_eq!(std::fs::read(dir.join("liba.so.1")).unwrap(), b"lib-a");
        std::fs::write(dir.join("liba.so.1"), b"kept").unwrap();
        assert_eq!(fs.extract_libs(&root).unwrap().unwrap(), dir);
        assert_eq!(std::fs::read(dir.join("liba.so.1")).unwrap(), b"kept");
        assert!(fs_of(container(b"lead", &[("a", b"1")], &[])).unwrap().extract_libs(&root).unwrap().is_none());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn no_pack_and_corrupt_footer() {
        assert!(fs_of(Arc::new(b"just an executable, nothing appended".to_vec())).is_none());
        let mut c = container(b"lead", &[("a", b"1")], &[]).to_vec();
        let n = c.len();
        c[n - 8] ^= 1; // payload start
        let c = Arc::new(c);
        assert!(PackFs::new(Box::new(move || Ok(Box::new(MemFile(c.clone())) as Box<dyn RandomRead>))).is_err());
    }
}
