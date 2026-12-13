//! Binding of the ported code's Win32/CRT/DirectInput declarations to sa-platform.
//!
//! Every import the ports call is an `orig!` declaration `=> unported` (ADR-001 §4). In phase B
//! such a call looks up a stand-in registered with `sa_core::orig::host::set` under the
//! declaration's path (`module_path!()::name`) and the declared signature; without one it panics
//! with the function's name, which the boot runner reports. This module registers the stand-ins
//! for the imports on the boot → menu → walking path whose Win32 semantics sa-platform
//! implements. They use the [`Platform`] behind a global mutex (the `CdStream` streaming thread
//! calls the file and kernel stand-ins too) and the lock-free [`kernel()`] table for waits.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

use sa_platform::kernel::Kernel;

use sa_core::input::ComObj;
use sa_core::mem::GPtr;
use sa_core::orig::host;
use sa_core::view::{Field, View};
use sa_platform::input::{DiJoyState2, InputState};
use sa_platform::vfs::{FileTable, Vfs};
use sa_platform::win32::{MessageQueue, Win32Time, map_virtual_key};

/// The window handle the stand-ins hand out (`CreateWindowExA`).
pub const HWND: u32 = 0x0001_0010;
/// Pseudo handles for objects that only need to exist (events, registry keys, COM objects).
const HKEY_SHELL_FOLDERS: u32 = 0x0002_0001;
const EVENT_HANDLE: u32 = 0x0002_0010;
/// Fake COM objects: DirectInput mouse and pads (never dereferenced: every method is bound).
pub const DI_MOUSE: usize = 0x0003_0000;
pub const DI_PAD1: usize = 0x0003_0010;
pub const DI_PAD2: usize = 0x0003_0020;

/// Native platform state behind the stand-ins.
pub struct Platform {
    pub vfs: Vfs,
    pub files: FileTable,
    pub time: Win32Time<crate::det::GameClock>,
    pub queue: MessageQueue,
    pub input: InputState,
    pub last_error: u32,
    /// The open `FindFirstFileA` searches: the entries still to report, per handle.
    pub searches: BTreeMap<u32, std::collections::VecDeque<sa_platform::vfs::FindEntry>>,
    /// Messages `DispatchMessageA` could not deliver because `MainWndProc` (0x747EB0) is not
    /// ported, per message id.
    pub undelivered: BTreeMap<u32, u32>,
    /// Calls of bound stand-ins, per declaration (for the report).
    pub calls: BTreeMap<&'static str, u64>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
static KERNEL: OnceLock<Kernel> = OnceLock::new();

/// The kernel object table (semaphores, threads, `LocalAlloc`).
pub fn kernel() -> &'static Kernel {
    KERNEL.get_or_init(Kernel::default)
}

pub fn install(p: Platform) {
    *PLATFORM.lock().unwrap_or_else(|e| e.into_inner()) = Some(p);
    register();
}

/// Runs `f` on the platform state. Stand-ins never call back into game code while holding it.
pub fn with<R>(key: &'static str, f: impl FnOnce(&mut Platform) -> R) -> R {
    #[cfg(target_arch = "wasm32")]
    crate::platform::web::maybe_sample(key);
    let mut b = match PLATFORM.try_lock() {
        Ok(b) => b,
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => {
            let t = crate::perf::enabled().then(web_time::Instant::now);
            let b = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(t) = t {
                crate::perf::add(crate::perf::C_LOCK_WAITS, 1);
                crate::perf::add(crate::perf::C_LOCK_WAIT_US, t.elapsed().as_micros() as u64);
            }
            b
        }
    };
    let p = b.as_mut().expect("sa-game: platform not installed");
    *p.calls.entry(key).or_default() += 1;
    f(p)
}

/// Platform calls served so far (the sum of [`Platform::calls`]; not counted as a call itself).
pub fn calls_total() -> u64 {
    PLATFORM.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(0, |p| p.calls.values().sum())
}

/// wasm32: whether the platform lock is free (after an iteration left through a JS exception, see `web::recover`).
#[cfg(target_arch = "wasm32")]
pub fn lock_is_free() -> bool {
    !matches!(PLATFORM.try_lock(), Err(std::sync::TryLockError::WouldBlock))
}

/// Reads a NUL-terminated string from game memory (at most 4 KiB).
pub fn cstr(p: GPtr<u8>) -> String {
    let mut v = Vec::new();
    if p.is_null() {
        return String::new();
    }
    for i in 0..4096 {
        let c = p.byte_add(i).read();
        if c == 0 {
            break;
        }
        v.push(c);
    }
    // the game's strings are ANSI (CP1252); paths and literals are ASCII
    v.iter().map(|&b| b as char).collect()
}

/// Writes `s` + NUL into a `cap`-byte buffer; false if it does not fit.
pub(crate) fn write_cstr(dst: GPtr<u8>, s: &str, cap: usize) -> bool {
    let b = s.as_bytes();
    if b.len() + 1 > cap {
        return false;
    }
    for (i, c) in b.iter().chain(std::iter::once(&0)).enumerate() {
        dst.byte_add(i as isize).write(*c);
    }
    true
}

// ------------------------------------------------------------------------------- timers ---

pub(crate) fn qpf(out: GPtr<u64>) -> i32 {
    out.write(with("QueryPerformanceFrequency", |p| {
        p.time.query_performance_frequency()
    }));
    1
}
pub(crate) fn qpc(out: GPtr<u64>) -> i32 {
    out.write(with("QueryPerformanceCounter", |p| {
        p.time.query_performance_counter()
    }));
    1
}
pub(crate) fn time_get_time() -> u32 {
    with("timeGetTime", |p| p.time.time_get_time())
}
pub(crate) fn time_get_dev_caps(caps: GPtr<[u32; 2]>, _size: u32) -> u32 {
    caps.write([1, 1_000_000]);
    0
}
pub(crate) fn time_period(_ms: u32) -> u32 {
    0
}

// --------------------------------------------------------------------------- CRT stdio ---

/// The MSVC CRT's `FILE` as the game sees it (eight dwords: `_ptr`, `_cnt`, `_base`, `_flag`, `_file`, `_charbuf`,
/// `_bufsiz`, `_tmpfname`): the `FILE*` `fopen` hands out points at one of these, so code that reads its fields
/// behaves as with the CRT (`CFileMgr::GetErrorReadWrite` 0x538A50 reads `_flag`). `_file` holds the
/// [`FileTable`] handle; `_flag` has the CRT's open-mode bits and the EOF / error bits of the file table, brought up
/// to date after every call on the stream. The buffer fields stay 0 (sa-platform buffers the file).
type CrtFile = [u32; 8];

sa_core::view!(
    /// A stream's [`CrtFile`] record in game memory (`_flag`; `_file`, the [`FileTable`] handle).
    struct CrtStream, size 0x20
);

impl CrtStream {
    fn flag(self) -> Field<u32> {
        self.field(0xC)
    }

    fn file(self) -> Field<u32> {
        self.field(0x10)
    }
}

/// `_flag` bits of the MSVC CRT: `_IOREAD`, `_IOWRT`, `_IOEOF`, `_IOERR`, `_IORW`.
const IOREAD: u32 = 0x1;
const IOWRT: u32 = 0x2;
const IOEOF: u32 = 0x10;
const IOERR: u32 = 0x20;
const IORW: u32 = 0x80;

/// The file table handle of a `FILE*` (0 for a null stream: no file of the table).
pub(crate) fn handle(f: GPtr<u8>) -> u32 {
    if f.is_null() { 0 } else { CrtStream::from(f).file().read() }
}

/// Brings the stream's `_IOEOF` / `_IOERR` bits up to date with the file table.
fn sync_flag(p: &mut Platform, f: GPtr<u8>) {
    if f.is_null() {
        return;
    }
    let stream = CrtStream::from(f);
    let h = stream.file().read();
    let mut v = stream.flag().read() & !(IOEOF | IOERR);
    if p.files.eof(h) {
        v |= IOEOF;
    }
    if p.files.error(h) {
        v |= IOERR;
    }
    stream.flag().write(v);
}

pub(crate) fn fopen(path: GPtr<u8>, mode: GPtr<u8>) -> GPtr<u8> {
    let (path, mode) = (cstr(path), cstr(mode));
    let h = with("fopen", |p| {
        let Platform { files, vfs, .. } = p;
        files.fopen(vfs, &path, &mode)
    });
    let Some(h) = h else { return GPtr::from_addr(0) };
    // `_openfile`: `r` reads, `w` / `a` write, `+` both
    let flag = match (mode.starts_with('r'), mode.contains('+')) {
        (_, true) => IORW,
        (true, false) => IOREAD,
        (false, false) => IOWRT,
    };
    let rec: Box<CrtFile> = Box::new([0, 0, 0, flag, h, 0, 0, 0]);
    GPtr::from_raw(Box::into_raw(rec).cast())
}
/// The whole file at a game path, through the same file layer as `fopen`; `None` when it cannot be opened.
pub(crate) fn read_whole_file(path: &str) -> Option<Vec<u8>> {
    with("read_whole_file", |p| {
        let Platform { files, vfs, .. } = p;
        let h = files.fopen(vfs, path, "rb")?;
        let mut data = Vec::new();
        let mut chunk = vec![0u8; 1 << 16];
        loop {
            let got = files.read(h, &mut chunk);
            if got == 0 {
                break;
            }
            data.extend_from_slice(&chunk[..got]);
        }
        files.close(vfs, h);
        Some(data)
    })
}
pub(crate) fn fread(buf: GPtr<u8>, size: u32, n: u32, f: GPtr<u8>) -> u32 {
    let total = size.saturating_mul(n) as usize;
    let mut tmp = vec![0u8; total];
    let got = with("fread", |p| {
        let got = p.files.read(handle(f), &mut tmp);
        sync_flag(p, f);
        got
    });
    for (i, b) in tmp[..got].iter().enumerate() {
        buf.byte_add(i as isize).write(*b);
    }
    if size == 0 {
        0
    } else {
        (got / size as usize) as u32
    }
}
pub(crate) fn fwrite(buf: GPtr<u8>, size: u32, n: u32, f: GPtr<u8>) -> u32 {
    let total = size.saturating_mul(n) as usize;
    let data: Vec<u8> = (0..total).map(|i| buf.byte_add(i as isize).read()).collect();
    let put = with("fwrite", |p| {
        let put = p.files.write(handle(f), &data);
        sync_flag(p, f);
        put
    });
    if size == 0 {
        0
    } else {
        (put / size as usize) as u32
    }
}
pub(crate) fn fseek(f: GPtr<u8>, offset: i32, origin: i32) -> i32 {
    with("fseek", |p| {
        let r = p.files.seek(handle(f), offset as i64, origin);
        sync_flag(p, f);
        r
    })
}
pub(crate) fn fgets(buf: GPtr<u8>, n: i32, f: GPtr<u8>) -> GPtr<u8> {
    let line = with("fgets", |p| {
        let line = p.files.gets(handle(f), n.max(0) as usize);
        sync_flag(p, f);
        line
    });
    match line {
        Some(line) => {
            for (i, b) in line.iter().enumerate() {
                buf.byte_add(i as isize).write(*b);
            }
            buf
        }
        None => GPtr::from_addr(0),
    }
}
pub(crate) fn fclose(f: GPtr<u8>) -> i32 {
    let h = handle(f);
    let (open, r) = with("fclose", |p| {
        let Platform { files, vfs, .. } = p;
        (files.size(h).is_some(), files.close(vfs, h))
    });
    if open {
        // SAFETY: an open stream's `FILE*` is the record `fopen` boxed; its table handle is closed now (even when
        // the write-back failed), so the record is freed once.
        #[allow(unsafe_code)]
        drop(unsafe { Box::from_raw(f.addr() as *mut CrtFile) });
    }
    r
}
pub(crate) fn getcwd(buf: GPtr<u8>, n: i32) -> GPtr<u8> {
    let cwd = with("_getcwd", |p| p.vfs.getcwd());
    if write_cstr(buf, &cwd, n.max(0) as usize) {
        buf
    } else {
        GPtr::from_addr(0)
    }
}
pub(crate) fn chdir(path: GPtr<u8>) -> i32 {
    let path = cstr(path);
    with("_chdir", |p| p.vfs.chdir(&path))
}
pub(crate) fn rwftell(f: GPtr<u8>) -> i32 {
    with("rwftell", |p| p.files.tell(handle(f)) as i32)
}
pub(crate) fn rwfseek(f: GPtr<u8>, offset: i32, whence: i32) -> i32 {
    with("rwfseek", |p| {
        let r = p.files.seek(handle(f), offset as i64, whence);
        sync_flag(p, f);
        r
    })
}

// ------------------------------------------------------------------- Win32 (kernel/user) ---

pub(crate) fn create_event_a(_attr: u32, _manual: i32, _initial: i32, _name: GPtr<u8>) -> u32 {
    // a fresh named event: the game is not already running
    with("CreateEventA", |p| p.last_error = 0);
    EVENT_HANDLE
}
pub(crate) fn get_last_error() -> u32 {
    with("GetLastError", |p| p.last_error)
}
pub(crate) fn find_window_a(_class: GPtr<u8>, _name: GPtr<u8>) -> u32 {
    0
}
pub(crate) fn set_foreground_window(_hwnd: u32) -> i32 {
    1
}
pub(crate) fn reg_open_key_ex_a(_key: u32, sub: GPtr<u8>, _opts: u32, _sam: u32, out: GPtr<u32>) -> i32 {
    if cstr(sub).eq_ignore_ascii_case("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Shell Folders")
    {
        out.write(HKEY_SHELL_FOLDERS);
        0
    } else {
        2 // ERROR_FILE_NOT_FOUND
    }
}
pub(crate) fn reg_query_value_ex_a(
    key: u32,
    name: GPtr<u8>,
    _r: u32,
    ty: GPtr<u32>,
    data: GPtr<u8>,
    size: GPtr<u32>,
) -> i32 {
    if key != HKEY_SHELL_FOLDERS || !cstr(name).eq_ignore_ascii_case("Personal") {
        return 2;
    }
    let docs = sa_platform::vfs::DOCUMENTS;
    let need = docs.len() as u32 + 1;
    if size.read() < need {
        size.write(need);
        return 234; // ERROR_MORE_DATA
    }
    if !ty.is_null() {
        ty.write(1); // REG_SZ
    }
    write_cstr(data, docs, need as usize);
    size.write(need);
    0
}
pub(crate) fn reg_close_key(_key: u32) -> i32 {
    0
}
pub(crate) fn create_file_a(name: GPtr<u8>, access: u32, _share: u32, _sec: u32, disp: u32, flags: u32, _t: u32) -> u32 {
    let path = cstr(name);
    with("CreateFileA", |p| {
        // FILE_FLAG_BACKUP_SEMANTICS on a directory: a directory handle (only closed again)
        if flags & 0x0200_0000 != 0 && p.vfs.is_dir(&path) {
            return EVENT_HANDLE + 4;
        }
        let write = access & 0x4000_0000 != 0;
        let mode = match (write, disp) {
            (false, _) => "rb",
            (true, 2) => "wb", // CREATE_ALWAYS
            (true, _) => "r+b",
        };
        let Platform {
            files,
            vfs,
            last_error,
            ..
        } = p;
        match files.fopen(vfs, &path, mode) {
            Some(h) => h,
            None => {
                *last_error = 2;
                0xFFFF_FFFF
            }
        }
    })
}
pub(crate) fn create_directory_a(name: GPtr<u8>, _sec: u32) -> i32 {
    let path = cstr(name);
    with("CreateDirectoryA", |p| p.vfs.mkdir(&path).is_ok() as i32)
}
/// The first `FindFirstFileA` handle; later ones follow 4 apart (above the kernel's handles).
const FIRST_FIND_HANDLE: u32 = 0x4000_0000;
const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_NO_MORE_FILES: u32 = 18;

/// `WIN32_FIND_DATAA` (0x140 bytes) of `e`: attributes (directory 0x10, else archive 0x20), size and the name in
/// the ANSI code page (Latin-1, what [`cstr`] reads back; other characters become `?`), the rest zero.
fn write_find_data(out: GPtr<u8>, e: &sa_platform::vfs::FindEntry) {
    for i in 0..0x140 {
        out.byte_add(i).write(0);
    }
    out.cast::<u32>().write(if e.dir { 0x10 } else { 0x20 });
    out.byte_add(0x1C).cast::<u32>().write((e.size >> 32) as u32);
    out.byte_add(0x20).cast::<u32>().write(e.size as u32);
    for (i, c) in e.name.chars().take(259).enumerate() {
        out.byte_add(0x2C + i as isize).write(u8::try_from(u32::from(c)).unwrap_or(b'?'));
    }
}
pub(crate) fn find_first_file_a(pattern: GPtr<u8>, out: GPtr<u8>) -> u32 {
    let pattern = cstr(pattern);
    with("FindFirstFileA", |p| {
        let Some(mut found) = p.vfs.find(&pattern) else {
            p.last_error = ERROR_FILE_NOT_FOUND;
            return 0xFFFF_FFFF;
        };
        write_find_data(out, &found.remove(0));
        let h = (FIRST_FIND_HANDLE..).step_by(4).find(|h| !p.searches.contains_key(h)).unwrap_or(FIRST_FIND_HANDLE);
        p.searches.insert(h, found.into());
        h
    })
}
pub(crate) fn find_next_file_a(h: u32, out: GPtr<u8>) -> i32 {
    with("FindNextFileA", |p| match p.searches.get_mut(&h).and_then(|s| s.pop_front()) {
        Some(e) => {
            write_find_data(out, &e);
            1
        }
        None => {
            p.last_error = ERROR_NO_MORE_FILES;
            0
        }
    })
}
pub(crate) fn find_close(h: u32) -> i32 {
    with("FindClose", |p| p.searches.remove(&h).is_some() as i32)
}
/// `GetFileAttributesA`: directory 0x10, file 0x20, `INVALID_FILE_ATTRIBUTES` when missing.
pub(crate) fn get_file_attributes_a(path: GPtr<u8>) -> u32 {
    let path = cstr(path);
    with("GetFileAttributesA", |p| {
        if p.vfs.is_dir(&path) {
            0x10
        } else if p.vfs.exists(&path) {
            0x20
        } else {
            p.last_error = ERROR_FILE_NOT_FOUND;
            0xFFFF_FFFF
        }
    })
}
pub(crate) fn close_handle(h: u32) -> i32 {
    with("CloseHandle", |p| {
        if (FileTable::FIRST_HANDLE..Kernel::FIRST_HANDLE).contains(&h) {
            let Platform { files, vfs, .. } = p;
            (files.close(vfs, h) == 0) as i32
        } else {
            1
        }
    })
}

// ------------------------------------------------------------------------ window (user32) ---

/// Client size of the native window (`RsGlobal.maximumWidth/Height` start at 640x480).
pub const WINDOW_SIZE: (i32, i32) = (640, 480);

pub(crate) fn load_icon_a(_instance: u32, _id: u32) -> u32 {
    0x0005_0001
}
pub(crate) fn load_cursor_a(_instance: u32, _id: u32) -> u32 {
    0x0005_0002
}
pub(crate) fn register_class_a(wc: GPtr<[u32; 10]>) -> u32 {
    WND_PROC.store(wc.read()[1], std::sync::atomic::Ordering::SeqCst);
    0xC001
}
pub(crate) fn adjust_window_rect(_rect: GPtr<[i32; 4]>, _style: u32, _menu: i32) -> i32 {
    // the native window has no Win32 frame: client rect = window rect
    1
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn create_window_ex_a(
    _ex: u32,
    _class: GPtr<u8>,
    _name: GPtr<u8>,
    _style: u32,
    _x: i32,
    _y: i32,
    _w: i32,
    _h: i32,
    _parent: u32,
    _menu: u32,
    _instance: u32,
    _param: u32,
) -> u32 {
    HWND
}
pub(crate) fn show_cursor(show: i32) -> i32 {
    show
}
/// `GetWindowRect`/`GetClientRect`: once the D3D device exists the window covers its back buffer
/// (the exclusive video mode the game selected), before that the initial window size.
pub(crate) fn get_window_rect(_hwnd: u32, rect: GPtr<[i32; 4]>) -> i32 {
    let (w, h) = crate::d3d9::with_device(|d| sa_platform::gpu::D3d9Device::back_buffer_size(d))
        .map_or(WINDOW_SIZE, |(w, h)| (w as i32, h as i32));
    rect.write([0, 0, w, h]);
    1
}
pub(crate) fn set_window_text_a(_hwnd: u32, _text: GPtr<u8>) -> i32 {
    1
}
pub(crate) fn client_to_screen(_hwnd: u32, _pt: GPtr<[i32; 2]>) -> i32 {
    1
}
pub(crate) fn set_cursor_pos(_x: i32, _y: i32) -> i32 {
    1
}
pub(crate) fn lcid() -> u32 {
    0x0409 // en-US
}
pub(crate) fn keyboard_layout(_thread: u32) -> u32 {
    0x0409_0409
}
pub(crate) fn message_box_a(_hwnd: u32, text: GPtr<u8>, caption: GPtr<u8>, _ty: u32) -> i32 {
    eprintln!("sa-game: MessageBox {:?}: {:?}", cstr(caption), cstr(text));
    1 // IDOK
}
pub(crate) fn output_debug_string_a(s: GPtr<u8>) {
    eprintln!("sa-game: OutputDebugString {:?}", cstr(s));
}

// ------------------------------------------------------------------------ messages/keys ---

pub(crate) fn peek_message_a(msg: GPtr<u8>, _hwnd: u32, _min: u32, _max: u32, remove: u32) -> i32 {
    let _perf = crate::perf::scope(crate::perf::PUMP);
    match with("PeekMessageA", |p| p.queue.peek(remove & 1 != 0)) {
        Some(m) => {
            msg.cast::<[u32; 7]>().write(m.to_words());
            1
        }
        None => 0,
    }
}
/// `PostQuitMessage(code)`: `WM_QUIT` once the queue is empty.
pub(crate) fn post_quit_message(code: i32) {
    with("PostQuitMessage", |p| p.queue.post_quit(code as u32));
}
/// `DefWindowProcA`: no default processing a headless window needs; 0.
pub(crate) fn def_window_proc_a(_hwnd: u32, _msg: u32, _wparam: u32, _lparam: u32) -> i32 {
    with("DefWindowProcA", |_| ());
    0
}
/// `SetCapture`/`SetFocus`: no previous window (NULL).
pub(crate) fn set_capture(_hwnd: u32) -> u32 {
    0
}
/// `ReleaseCapture`, `ClipCursor`: success.
pub(crate) fn release_capture() -> i32 {
    1
}
pub(crate) fn clip_cursor(_rect: u32) -> i32 {
    1
}
/// `SetCursor`: no previous cursor.
pub(crate) fn set_cursor(_cursor: u32) -> u32 {
    0
}
/// `SetTimer(hwnd, id, elapse, func)`: the timer id (no `WM_TIMER` is generated; the game's handler
/// for it only returns 0).
pub(crate) fn set_timer(_hwnd: u32, id: u32, _elapse: u32, _func: u32) -> u32 {
    id
}
/// `SendMessageA`: the only sender is `WM_SIZE`'s maximised-window case (`WM_WINDOWPOSCHANGED`,
/// which the game's window procedure passes to `DefWindowProcA`): 0.
pub(crate) fn send_message_a(_hwnd: u32, _msg: u32, _wparam: u32, _lparam: u32) -> i32 {
    0
}
pub(crate) fn translate_message(_msg: GPtr<u8>) -> i32 {
    // WM_CHAR is queued from the layout's text events when the key event arrives
    1
}
/// `DispatchMessageA`: calls the window procedure `RegisterClassA` received (`Win::__MainWndProc`
/// 0x747EB0) through `orig!`'s registry. While it has no Rust port, the message is counted as
/// undelivered (per id, for the report) instead of failing the caller.
pub(crate) fn dispatch_message_a(msg: GPtr<u8>) -> i32 {
    let _perf = crate::perf::scope(crate::perf::PUMP);
    let m = msg.cast::<[u32; 7]>().read();
    with("DispatchMessageA", |_| ());
    let proc_ = WND_PROC.load(std::sync::atomic::Ordering::SeqCst);
    let r = std::panic::catch_unwind(|| call_wnd_proc(proc_, m[0], m[1], m[2], m[3]));
    match r {
        Ok(v) => v,
        Err(_) => {
            with("report", |p| *p.undelivered.entry(m[1]).or_default() += 1);
            0
        }
    }
}

/// The `lpfnWndProc` of the registered window class.
static WND_PROC: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

sa_core::orig! {
    /// a window procedure (`LRESULT CALLBACK (HWND, UINT, WPARAM, LPARAM)`) at a run-time address
    fn call_wnd_proc(f: u32, hwnd: u32, msg: u32, wparam: u32, lparam: u32) -> i32 = stdcall dyn => unported;
}
pub(crate) fn get_key_state(vk: i32) -> i32 {
    with("GetKeyState", |p| p.queue.keys.get_key_state(vk))
}
pub(crate) fn map_virtual_key_a(code: u32, kind: u32) -> u32 {
    map_virtual_key(code, kind)
}

// ------------------------------------------------------------------- CdStream (kernel32) ---

/// `GetDiskFreeSpaceA`: 2048-byte sectors (the original then opens the IMGs with
/// `FILE_FLAG_NO_BUFFERING`, which changes nothing here).
pub(crate) fn get_disk_free_space_a(
    _root: GPtr<u8>,
    spc: GPtr<u32>,
    bps: GPtr<u32>,
    free: GPtr<u32>,
    total: GPtr<u32>,
) -> i32 {
    spc.write(8);
    bps.write(0x800);
    free.write(0x0100_0000);
    total.write(0x0200_0000);
    1
}
pub(crate) use sa_core::field::addr32 as h32;
pub(crate) fn cd_create_file_a(
    name: GPtr<u8>,
    access: u32,
    share: u32,
    sec: u32,
    disp: u32,
    flags: u32,
    t: u32,
) -> GPtr<u8> {
    GPtr::from_addr(create_file_a(name, access, share, sec, disp, flags, t) as usize)
}
pub(crate) fn cd_close_handle(h: GPtr<u8>) -> i32 {
    let h = h32(h);
    if Kernel::is_kernel_handle(h) {
        kernel().close(h) as i32
    } else {
        close_handle(h)
    }
}
pub(crate) fn set_last_error(e: u32) {
    with("SetLastError", |p| p.last_error = e);
}
pub(crate) fn local_alloc(_flags: u32, n: u32) -> GPtr<u8> {
    GPtr::from_addr(kernel().local_alloc(n as usize))
}
pub(crate) fn local_free(p: GPtr<u8>) -> GPtr<u8> {
    if kernel().local_free(p.addr()) {
        GPtr::from_addr(0)
    } else {
        p
    }
}
pub(crate) fn create_semaphore_a(_sec: u32, initial: i32, max: i32, _name: GPtr<u8>) -> GPtr<u8> {
    GPtr::from_addr(kernel().create_semaphore(initial, max) as usize)
}
pub(crate) fn release_semaphore(h: GPtr<u8>, n: i32, prev: GPtr<i32>) -> i32 {
    let r = match kernel().release_semaphore(h32(h), n) {
        Some(v) => {
            if !prev.is_null() {
                prev.write(v);
            }
            1
        }
        None => 0,
    };
    crate::det::released(h32(h));
    #[cfg(target_arch = "wasm32")]
    coop::released(h32(h));
    prefetch_queued_read(h32(h));
    r
}

/// A release of the stream semaphore (`CdStreamRead` queued a request) where the streaming thread is a real thread:
/// the game folder's backend reads the new request's bytes ahead ([`sa_platform::fs::RandomRead::ready`]), so the
/// streaming thread, still busy with the requests before it, finds them cached (as the web loader's
/// read-ahead of queued requests). The deterministic mode reads each request at its release and skips this.
fn prefetch_queued_read(h: u32) {
    let sema = sa_stream::cdstream::STREAM_SEMAPHORE.get().addr() as u32;
    if !crate::platform::HOST_THREADS || crate::det::on() || h != sema {
        return;
    }
    if let Some((file, offset, len)) = sa_stream::cdstream::queue_tail() {
        with("CdStream prefetch", |p| p.files.ready_at(h32(file), offset.into(), len.into()));
    }
}

/// wasm32 has no threads: the streaming thread is cooperative. `ResumeThread` of `CdStreamThread` marks it running;
/// every release of the stream semaphore (`CdStreamRead` queued a request) then runs the thread's loop body
/// (`cd_stream_thread_step`) on the main thread once per semaphore count, so each read completes at its request (as
/// `--fixed-step` arranges natively). The audio threads are cooperative too: once resumed, the main loop runs one pass
/// of `CAESmoothFadeThread::SmoothFadeProc` every iteration (natively `Sleep(1)` between passes) and one pass of
/// `CAEStreamThread::MainLoop` every 100 ms ([`service_audio_threads`]). Natively the deterministic mode
/// (`--fixed-step`) runs the two audio threads the same way, timed by the virtual clock (det.rs): real threads would
/// change the stream state, and with it the number of main-thread clock reads, from run to run.
pub(crate) mod coop {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::kernel;

    /// The `CdStreamThread` handle, and whether it was resumed.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub static STREAM_THREAD: AtomicU32 = AtomicU32::new(0);
    pub static STREAM_RUNNING: AtomicU32 = AtomicU32::new(0);

    /// A cooperative audio thread: handle, entry, parameter, resumed, the stream loop's locals, its last pass (ms).
    struct AudioThread {
        h: u32,
        entry: u32,
        param: u32,
        running: bool,
        stream: sa_audio::port4_hw::StreamLoopState,
        last_ms: f64,
    }

    static AUDIO: Mutex<Vec<AudioThread>> = Mutex::new(Vec::new());

    /// The stream thread's pass period: its `Sleep(100)`.
    const STREAM_PERIOD_MS: f64 = 100.0;

    pub fn audio_thread_created(h: u32, entry: u32, param: u32) {
        AUDIO.lock().unwrap_or_else(|e| e.into_inner()).push(AudioThread {
            h,
            entry,
            param,
            running: false,
            stream: Default::default(),
            last_ms: f64::NEG_INFINITY,
        });
    }

    /// Natively (`--fixed-step`): an audio thread registered before its handle exists ([`audio_thread_handle`]).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn audio_thread_created_suspended(entry: u32, param: u32) {
        audio_thread_created(0, entry, param);
    }

    /// Natively (`--fixed-step`): the handle of the audio thread registered last.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn audio_thread_handle(h: u32) {
        if let Some(t) = AUDIO.lock().unwrap_or_else(|e| e.into_inner()).last_mut() {
            t.h = h;
        }
    }

    /// Marks the audio thread `h` running; false when `h` is not one.
    pub fn audio_thread_resumed(h: u32) -> bool {
        let mut known = false;
        for t in AUDIO.lock().unwrap_or_else(|e| e.into_inner()).iter_mut() {
            if t.h == h {
                t.running = true;
                known = true;
            }
        }
        known
    }

    /// One pass of each resumed audio thread that is due (called once per main-loop iteration). The list is copied
    /// out first: a pass may create or resume threads.
    pub fn service_audio_threads() {
        service(false);
    }

    /// A pass of the stream thread now, from the main thread's busy-wait loops (`sa_core::orig::busy_wait`). The main
    /// thread waits for the stream thread inside one iteration (`PreloadCutsceneTrack` and `StopAmbienceTrack`
    /// service the hardware until the track is loaded or stopped), which a pass per iteration alone would never end.
    /// Not reentrant; main thread only.
    fn stream_pass_now() {
        static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if BUSY.swap(true, Ordering::SeqCst) {
            return;
        }
        service(true);
        BUSY.store(false, Ordering::SeqCst);
    }

    /// Natively (`--fixed-step`): [`stream_pass_now`] (`sa_core::orig::busy_wait`'s handler, installed by
    /// [`crate::det::set_fixed_step`]).
    #[cfg(not(target_arch = "wasm32"))]
    #[cfg_attr(not(target_pointer_width = "32"), allow(dead_code))]
    pub fn service_stream_now() {
        if crate::det::on() && crate::det::on_main_thread() {
            stream_pass_now();
        }
    }

    /// One due pass of each resumed audio thread (`only_stream`: one pass of the stream thread, due or not).
    fn service(only_stream: bool) {
        let ms = if crate::det::on() {
            crate::det::now_us() as f64 / 1000.0
        } else {
            let now = web_time::Instant::now();
            static T0: std::sync::OnceLock<web_time::Instant> = std::sync::OnceLock::new();
            now.duration_since(*T0.get_or_init(|| now)).as_secs_f64() * 1000.0
        };
        let due: Vec<(usize, u32, u32, sa_audio::port4_hw::StreamLoopState)> = {
            let mut g = AUDIO.lock().unwrap_or_else(|e| e.into_inner());
            g.iter_mut()
                .enumerate()
                .filter(|(_, t)| t.running && (!only_stream || t.entry == 0x4F_15C0))
                .filter_map(|(i, t)| {
                    if t.entry == 0x4F_15C0 && !only_stream {
                        if ms - t.last_ms < STREAM_PERIOD_MS {
                            return None;
                        }
                        t.last_ms = ms;
                    }
                    Some((i, t.entry, t.param, t.stream))
                })
                .collect()
        };
        for (i, entry, param, mut st) in due {
            CURRENT.store(i as u32 + 1, Ordering::Relaxed);
            #[cfg_attr(not(target_arch = "wasm32"), allow(unused_mut))]
            let mut pass = || match entry {
                0x4E_EE90 => sa_audio::port4_hw::smooth_fade_step(param),
                _ => sa_audio::port4_hw::stream_thread_step(param, &mut st),
            };
            // natively a panic (an unported callee) ends that thread only, as the real thread's would
            #[cfg(not(target_arch = "wasm32"))]
            let alive = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(pass)) {
                Ok(a) => a,
                Err(_) => {
                    let n = crate::imports::release_critical_sections_of_current_thread();
                    eprintln!(
                        "sa-game: audio thread {entry:#x} (cooperative, --fixed-step) stopped on a panic ({}); {n} \
                         critical section(s) released",
                        crate::boot::last_panic()
                    );
                    false
                }
            };
            #[cfg(target_arch = "wasm32")]
            let alive = pass();
            let mut g = AUDIO.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(t) = g.get_mut(i) {
                t.stream = st;
                // a thread whose loop ended has returned
                t.running = alive;
            }
        }
        CURRENT.store(0, Ordering::Relaxed);
    }

    /// The audio thread whose pass is running (index + 1; 0 = none).
    static CURRENT: AtomicU32 = AtomicU32::new(0);

    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    /// The running pass reached an unported callee and left through a JS exception (`web::audio_threads`): natively
    /// the thread's panic ends that thread and the game goes on, so the thread stops here too. Returns its entry.
    pub fn audio_thread_blocked() -> Option<u32> {
        let i = CURRENT.swap(0, Ordering::Relaxed).checked_sub(1)?;
        let mut g = AUDIO.lock().unwrap_or_else(|e| e.into_inner());
        let t = g.get_mut(i as usize)?;
        t.running = false;
        Some(t.entry)
    }

    /// A release of semaphore `h`: for the stream semaphore (`CdStreamRead` queued a request), the requests whose
    /// bytes are available run now ([`pump`]).
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub fn released(h: u32) {
        if h == sa_stream::cdstream::STREAM_SEMAPHORE.get().addr() as u32 {
            STALLED.store(false, Ordering::Relaxed);
            pump(false);
        }
    }

    /// The head request was not ready at the last [`pump`] and nothing arrived since ([`io_arrived`]): the
    /// per-iteration [`pump_stream`] has nothing to check (the main loop runs thousands of iterations a second).
    static STALLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    /// The game folder's backend received bytes: the next [`pump_stream`] checks the head request again.
    #[allow(dead_code)] // called by the web backend only (platform/web.rs)
    pub fn io_arrived() {
        STALLED.store(false, Ordering::Relaxed);
    }

    /// Runs the cooperative stream thread's loop body once per pending count of the stream semaphore, in queue
    /// order (RENDER-2 R2a). A request runs only once the game folder's backend has its bytes
    /// ([`sa_platform::fs::RandomRead::ready`], which starts fetching them otherwise): until then the stream stays
    /// queued (`CdStreamGetStatus` answers `STATUS_WAITING`) and a later call completes it, as the original's
    /// thread does on a slow disk. `block` (a wait for the stream: `CdStreamSync`, a busy-wait loop) and the
    /// deterministic mode (each read completes at its request) run every pending request, reading synchronously.
    fn pump(block: bool) {
        let sema = sa_stream::cdstream::STREAM_SEMAPHORE.get().addr() as u32;
        if STREAM_RUNNING.load(Ordering::Relaxed) == 0 || sema == 0 {
            return;
        }
        let block = block || crate::det::on();
        loop {
            if !block
                && let Some((file, offset, len)) = sa_stream::cdstream::queue_head()
                && !super::with("CdStream ready", |p| p.files.ready_at(super::h32(file), offset.into(), len.into()))
            {
                STALLED.store(true, Ordering::Relaxed);
                return;
            }
            if kernel().wait(sema, 0) != sa_platform::kernel::WAIT_OBJECT_0 {
                return;
            }
            sa_stream::cdstream::cd_stream_thread_step();
        }
    }

    /// The streaming requests whose bytes arrived since the last call complete (once per main-loop iteration,
    /// before it: `web::frame`).
    #[allow(dead_code)] // called by the web backend only (platform/web.rs)
    pub fn pump_stream() {
        if !STALLED.load(Ordering::Relaxed) {
            pump(false);
        }
    }

    /// The browser's handler of `sa_core::orig::busy_wait` (the original's busy-wait loops on another thread's
    /// progress): every pending streaming request completes now, reading synchronously (e.g.
    /// `CAudioEngine::InitialisePostLoading` until its banks are loaded), and the audio stream thread makes a pass
    /// ([`stream_pass_now`]; e.g. the intro's `PreloadCutsceneTrack` until the ambience track stopped).
    #[allow(dead_code)] // called by the web backend only (platform/web.rs)
    pub fn busy_wait_pass() {
        pump(true);
        stream_pass_now();
    }

    /// Before a wait on semaphore `h` with a timeout: a wait on a stream's sync semaphore (`CdStreamSync`)
    /// completes the pending requests first (synchronous reads), since no thread can release it meanwhile.
    pub fn before_wait(h: u32, ms: u32) {
        if ms != 0 && STREAM_RUNNING.load(Ordering::Relaxed) != 0 && sa_stream::cdstream::is_sync_semaphore(h) {
            pump(true);
        }
    }
}
pub(crate) fn wait_for_single_object(h: GPtr<u8>, ms: u32) -> u32 {
    coop::before_wait(h32(h), ms);
    crate::det::wait(h32(h), ms, |h, ms| kernel().wait(h, ms))
}
pub(crate) fn wait_for_single_object_ex(h: GPtr<u8>, ms: u32, _alertable: i32) -> u32 {
    coop::before_wait(h32(h), ms);
    crate::det::wait(h32(h), ms, |h, ms| kernel().wait(h, ms))
}
/// `ReadFile`. With an `OVERLAPPED` the read happens at its offset and completes synchronously
/// (TRUE, `InternalHigh` = bytes), which Win32 allows for overlapped handles.
pub(crate) fn read_file(h: GPtr<u8>, buf: GPtr<u8>, n: u32, read: GPtr<u32>, ov: GPtr<u32>) -> i32 {
    let mut tmp = vec![0u8; n as usize];
    let off = (!ov.is_null()).then(|| ov.wrapping_index(2).read() as u64 | (ov.wrapping_index(3).read() as u64) << 32);
    // an overlapped read (the streaming thread's) reads the file without holding the platform lock, so the main
    // thread's platform calls do not wait for the disk meanwhile
    let got = match off {
        None => with("ReadFile", |p| p.files.read(h32(h), &mut tmp)),
        Some(off) => match with("ReadFile", |p| p.files.claim_read(h32(h), off, tmp.len())) {
            Some((r, n)) => {
                let ok = r.lock().unwrap_or_else(|e| e.into_inner()).read_at(off, &mut tmp[..n]).is_ok();
                if ok { n } else { 0 }
            }
            None => with("ReadFile", |p| p.files.read_at(h32(h), off, &mut tmp)),
        },
    };
    for (i, b) in tmp[..got].iter().enumerate() {
        buf.byte_add(i as isize).write(*b);
    }
    if !ov.is_null() {
        ov.write(0);
        ov.wrapping_index(1).write(got as u32);
    }
    if !read.is_null() {
        read.write(got as u32);
    }
    1
}
pub(crate) fn get_overlapped_result(_h: GPtr<u8>, ov: GPtr<u32>, n: GPtr<u32>, _wait: i32) -> i32 {
    n.write(ov.wrapping_index(1).read());
    1
}
pub(crate) fn set_file_pointer(h: GPtr<u8>, lo: u32, hi: GPtr<u32>, method: u32) -> u32 {
    let off = if hi.is_null() {
        lo as i32 as i64
    } else {
        ((hi.read() as u64) << 32 | lo as u64) as i64
    };
    with("SetFilePointer", |p| {
        if p.files.seek(h32(h), off, method as i32) != 0 {
            return 0xFFFF_FFFF;
        }
        let pos = p.files.tell(h32(h)) as u64;
        if !hi.is_null() {
            hi.write((pos >> 32) as u32);
        }
        pos as u32
    })
}
/// `CreateThread(…, entry, param, CREATE_SUSPENDED, &id)`: the entry is an original code
/// address, resolved to its Rust port.
/// `CreateThread`'s `CREATE_SUSPENDED`.
const CREATE_SUSPENDED: u32 = 4;

pub(crate) fn create_thread(_sec: u32, _stack: u32, entry: u32, param: u32, flags: u32, id: GPtr<u32>) -> GPtr<u8> {
    // the cooperative audio loops (`coop`) where game threads are not host threads
    let audio_loop = matches!(entry, 0x4E_EE90 | 0x4F_15C0);
    let f: Box<dyn FnOnce() + Send> = match entry {
        sa_stream::cdstream::THREAD_ENTRY => Box::new(move || {
            sa_stream::cdstream::cd_stream_thread(param);
        }),
        // the audio threads (sa-audio port4_hw): smooth volume fades and the stream thread
        0x4E_EE90 => Box::new(move || {
            sa_audio::port4_hw::smooth_fade_proc(param);
        }),
        0x4F_15C0 => Box::new(move || {
            // a panic (an unported callee) ends this thread only, as on Windows a fault would end the process:
            // say which one, so the silence has a reason
            if let Err(e) = std::panic::catch_unwind(|| sa_audio::port4_hw::stream_thread_main_loop(param)) {
                let msg = e
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| e.downcast_ref::<&str>().copied())
                    .unwrap_or("(no message)");
                eprintln!("sa-game: the audio stream thread ended: {msg}");
            }
        }),
        // the user-track scan (sa-audio user_track), created running; it ends by itself
        0x4F_4A20 => Box::new(move || {
            sa_audio::user_track::write_user_tracks_thread(param);
        }),
        _ => return GPtr::from_addr(0),
    };
    // a game thread that stops on a panic (an unported function) releases the critical sections it holds, so the
    // main thread does not block on them (the audio stream thread loading a radio track, STD-15)
    let f: Box<dyn FnOnce() + Send> = Box::new(move || {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_err() {
            let n = crate::imports::release_critical_sections_of_current_thread();
            eprintln!(
                "sa-game: game thread (entry {entry:#x}) stopped on a panic ({}); {n} critical section(s) released",
                crate::boot::last_panic()
            );
        }
    });
    // where game threads are cooperative (--fixed-step natively, and wasm32) a thread created running that is not an
    // audio loop runs to its end here, as if it were scheduled at once; its handle is one of a thread that ended
    let cooperative = crate::det::on() || !crate::platform::HOST_THREADS;
    let runs_now = cooperative && !audio_loop && flags & CREATE_SUSPENDED == 0;
    let f: Box<dyn FnOnce() + Send> = if runs_now {
        f();
        Box::new(|| {})
    } else {
        f
    };
    // --fixed-step natively: the audio threads run cooperatively (`coop`); the real thread returns at once, so its
    // handle behaves as one of a thread that ended
    #[cfg(not(target_arch = "wasm32"))]
    let f: Box<dyn FnOnce() + Send> = if crate::det::on() && audio_loop {
        coop::audio_thread_created_suspended(entry, param);
        Box::new(|| {})
    } else {
        f
    };
    let (h, tid) = kernel().create_thread(f);
    #[cfg(not(target_arch = "wasm32"))]
    if crate::det::on() && audio_loop {
        coop::audio_thread_handle(h);
    }
    #[cfg(target_arch = "wasm32")]
    if entry == sa_stream::cdstream::THREAD_ENTRY {
        coop::STREAM_THREAD.store(h, std::sync::atomic::Ordering::Relaxed);
    } else if audio_loop {
        coop::audio_thread_created(h, entry, param);
    }
    // a thread created running starts now (the kernel table creates every thread suspended)
    if flags & CREATE_SUSPENDED == 0 && !runs_now {
        resume_thread(GPtr::from_addr(h as usize));
    }
    if !id.is_null() {
        id.write(tid);
    }
    GPtr::from_addr(h as usize)
}
pub(crate) fn resume_thread(h: GPtr<u8>) -> u32 {
    #[cfg(target_arch = "wasm32")]
    #[allow(clippy::needless_return)] // the native call below is cfg'd out on wasm32
    {
        use std::sync::atomic::Ordering;
        if h32(h) == coop::STREAM_THREAD.load(Ordering::Relaxed) && h32(h) != 0 {
            coop::STREAM_RUNNING.store(1, Ordering::Relaxed);
            // requests queued before the thread ran
            coop::released(sa_stream::cdstream::STREAM_SEMAPHORE.get().addr() as u32);
        }
        let _ = coop::audio_thread_resumed(h32(h));
        // no threads: the others run cooperatively (the previous suspend count, as Win32 returns it)
        return 1;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if crate::det::on() && coop::audio_thread_resumed(h32(h)) {
            return 1;
        }
        kernel().resume_thread(h32(h))
    }
}
pub(crate) fn get_current_thread() -> GPtr<u8> {
    GPtr::from_addr(0xFFFF_FFFE) // the pseudo handle
}
pub(crate) fn get_thread_priority(h: GPtr<u8>) -> i32 {
    kernel().thread_priority(h32(h))
}
pub(crate) fn set_thread_priority(h: GPtr<u8>, p: i32) -> i32 {
    kernel().set_thread_priority(h32(h), p) as i32
}
/// `CMemoryMgr::MallocAlign` (0x72F4C0) / `FreeAlign` (0x72F4F0) stand-ins (not ported): plain
/// leaked-until-freed allocations through the kernel table.
pub(crate) fn malloc_align(size: u32, align: u32, _hint: u32) -> GPtr<u8> {
    if crate::det::fixed_heap() {
        // the deterministic heap: the block's own address in the dword before the aligned pointer
        let a = (align as usize).max(4);
        let raw = crate::detheap::alloc(size as usize + a + 4);
        let p = (raw.addr() + 4).div_ceil(a) * a;
        GPtr::<u32>::from_addr(p - 4).write(raw.addr() as u32);
        return GPtr::from_addr(p);
    }
    GPtr::from_addr(kernel().local_alloc(size as usize))
}
pub(crate) fn free_align(p: GPtr<u8>) {
    if crate::det::fixed_heap() {
        if !p.is_null() {
            crate::detheap::free(GPtr::from_addr(
                GPtr::<u32>::from_addr(p.addr() - 4).read() as usize
            ));
        }
        return;
    }
    kernel().local_free(p.addr());
}

// --------------------------------------------------------------------------- DirectInput ---

pub(crate) fn did_acquire(_this: GPtr<ComObj>) -> i32 {
    0
}
pub(crate) fn did_poll(_this: GPtr<ComObj>) -> i32 {
    0
}
pub(crate) fn did_get_device_state(this: GPtr<ComObj>, size: u32, data: GPtr<u8>) -> i32 {
    let bytes: Option<Vec<u8>> = with("IDirectInputDevice8::GetDeviceState", |p| match this.addr() {
        DI_MOUSE if size == 0x14 => {
            // relative axes since the last read, as DirectInput reports them
            let b = p.input.di_mouse_state().to_bytes().to_vec();
            p.input.mouse_delta = (0.0, 0.0);
            p.input.wheel = 0.0;
            Some(b)
        }
        a @ (DI_PAD1 | DI_PAD2) if size == 0x110 => {
            let i = usize::from(a == DI_PAD2);
            p.input.pads.get(i).map(|g| {
                DiJoyState2::from_pad(g, DiJoyState2::GAME_RANGE)
                    .to_bytes()
                    .to_vec()
            })
        }
        _ => None,
    });
    match bytes {
        Some(b) => {
            for (i, v) in b.iter().enumerate() {
                data.byte_add(i as isize).write(*v);
            }
            0
        }
        None => 0x8007_001Eu32 as i32, // DIERR_INPUTLOST
    }
}

/// Registers every stand-in. The keys and signatures must match the `orig!` declarations
/// exactly (`host::get` asserts the signature).
pub(crate) fn register() {
    host::set::<fn(GPtr<u64>) -> i32>("sa_core::timer::query_performance_frequency", qpf);
    host::set::<fn(GPtr<u64>) -> i32>("sa_core::timer::query_performance_counter_cycles", qpc);
    host::set::<fn() -> u32>("sa_core::platform::call::time_get_time", time_get_time);
    host::set::<fn(GPtr<[u32; 2]>, u32) -> u32>(
        "sa_core::platform::call::time_get_dev_caps",
        time_get_dev_caps,
    );
    host::set::<fn(u32) -> u32>("sa_core::platform::call::time_begin_period", time_period);
    host::set::<fn(u32) -> u32>("sa_core::platform::call::time_end_period", time_period);

    host::set::<fn(GPtr<u8>, GPtr<u8>) -> GPtr<u8>>("sa_core::bindings::fopen", fopen);
    host::set::<fn(GPtr<u8>, u32, u32, GPtr<u8>) -> u32>("sa_core::filemgr::fread", fread);
    host::set::<fn(GPtr<u8>, u32, u32, GPtr<u8>) -> u32>("sa_core::filemgr::fwrite", fwrite);
    host::set::<fn(GPtr<u8>, i32, i32) -> i32>("sa_core::filemgr::fseek", fseek);
    host::set::<fn(GPtr<u8>, i32, GPtr<u8>) -> GPtr<u8>>("sa_core::filemgr::fgets", fgets);
    host::set::<fn(GPtr<u8>) -> i32>("sa_core::bindings::fclose", fclose);
    host::set::<fn(GPtr<u8>, i32) -> GPtr<u8>>("sa_core::filemgr::getcwd", getcwd);
    host::set::<fn(GPtr<u8>) -> i32>("sa_core::filemgr::chdir", chdir);
    host::set::<fn(GPtr<u8>) -> i32>("sa_core::filemgr::rwftell", rwftell);
    host::set::<fn(GPtr<u8>, i32, i32) -> i32>("sa_core::filemgr::rwfseek", rwfseek);

    host::set::<fn(u32, i32, i32, GPtr<u8>) -> u32>(
        "sa_core::platform::call::create_event_a",
        create_event_a,
    );
    host::set::<fn() -> u32>("sa_core::platform::call::get_last_error", get_last_error);
    host::set::<fn(GPtr<u8>, GPtr<u8>) -> u32>("sa_core::platform::call::find_window_a", find_window_a);
    host::set::<fn(u32) -> i32>(
        "sa_core::platform::call::set_foreground_window_found",
        set_foreground_window,
    );
    host::set::<fn(u32) -> i32>(
        "sa_core::platform::call::set_foreground_window_own",
        set_foreground_window,
    );
    host::set::<fn(u32, GPtr<u8>, u32, u32, GPtr<u32>) -> i32>(
        "sa_core::platform::call::reg_open_key_ex_a",
        reg_open_key_ex_a,
    );
    host::set::<fn(u32, GPtr<u8>, u32, GPtr<u32>, GPtr<u8>, GPtr<u32>) -> i32>(
        "sa_core::platform::call::reg_query_value_ex_a",
        reg_query_value_ex_a,
    );
    host::set::<fn(u32) -> i32>("sa_core::platform::call::reg_close_key_ok", reg_close_key);
    host::set::<fn(u32) -> i32>("sa_core::platform::call::reg_close_key_fail", reg_close_key);
    host::set::<fn(GPtr<u8>, u32, u32, u32, u32, u32, u32) -> u32>(
        "sa_core::platform::call::create_file_a",
        create_file_a,
    );
    host::set::<fn(GPtr<u8>, u32) -> i32>("sa_core::platform::call::create_directory_a", create_directory_a);
    host::set::<fn(u32) -> i32>("sa_core::platform::call::close_handle", close_handle);

    host::set::<fn(u32, u32) -> u32>("sa_core::platform::call::load_icon_a", load_icon_a);
    host::set::<fn(u32, u32) -> u32>("sa_core::platform::call::load_cursor_a", load_cursor_a);
    host::set::<fn(GPtr<[u32; 10]>) -> u32>("sa_core::platform::call::register_class_a", register_class_a);
    host::set::<fn(GPtr<[i32; 4]>, u32, i32) -> i32>(
        "sa_core::platform::call::adjust_window_rect",
        adjust_window_rect,
    );
    host::set::<fn(u32, GPtr<u8>, GPtr<u8>, u32, i32, i32, i32, i32, u32, u32, u32, u32) -> u32>(
        "sa_core::platform::call::create_window_ex_a",
        create_window_ex_a,
    );
    host::set::<fn(i32) -> i32>("sa_core::platform::call::show_cursor", show_cursor);
    host::set::<fn(u32, GPtr<[i32; 4]>) -> i32>("sa_core::platform::call::get_window_rect", get_window_rect);
    host::set::<fn(u32, GPtr<[i32; 4]>) -> i32>(
        "sa_core::platform::call::get_window_rect_grab",
        get_window_rect,
    );
    host::set::<fn(u32, GPtr<u8>) -> i32>("sa_core::platform::call::set_window_text_a", set_window_text_a);
    host::set::<fn(u32, GPtr<[i32; 2]>) -> i32>(
        "sa_core::platform::call::client_to_screen",
        client_to_screen,
    );
    host::set::<fn(i32, i32) -> i32>("sa_core::platform::call::set_cursor_pos", set_cursor_pos);
    host::set::<fn() -> u32>("sa_core::platform::call::get_system_default_lcid", lcid);
    host::set::<fn() -> u32>("sa_core::platform::call::get_user_default_lcid_1", lcid);
    host::set::<fn() -> u32>("sa_core::platform::call::get_user_default_lcid_2", lcid);
    host::set::<fn(u32) -> u32>("sa_core::platform::call::get_keyboard_layout_1", keyboard_layout);
    host::set::<fn(u32) -> u32>("sa_core::platform::call::get_keyboard_layout_2", keyboard_layout);
    host::set::<fn(u32, GPtr<u8>, GPtr<u8>, u32) -> i32>(
        "sa_core::platform::call::message_box_a_error",
        message_box_a,
    );
    host::set::<fn(u32, GPtr<u8>, GPtr<u8>, u32) -> i32>(
        "sa_core::platform::call::message_box_a_warning",
        message_box_a,
    );
    host::set::<fn(GPtr<u8>)>(
        "sa_core::platform::call::output_debug_string_a",
        output_debug_string_a,
    );

    host::set::<fn(GPtr<u8>, u32, u32, u32, u32) -> i32>("sa_core::input::peek_message_a", peek_message_a);
    host::set::<fn(GPtr<u8>) -> i32>("sa_core::input::translate_message", translate_message);
    host::set::<fn(GPtr<u8>) -> i32>("sa_core::input::dispatch_message_a", dispatch_message_a);
    host::set::<fn(i32) -> i32>("sa_core::input::get_key_state", get_key_state);
    host::set::<fn(u32, u32) -> u32>("sa_core::input::map_virtual_key_a", map_virtual_key_a);

    host::set::<fn(GPtr<u8>, GPtr<u32>, GPtr<u32>, GPtr<u32>, GPtr<u32>) -> i32>(
        "sa_stream::cdstream::get_disk_free_space_a",
        get_disk_free_space_a,
    );
    host::set::<fn(GPtr<u8>, u32, u32, u32, u32, u32, u32) -> GPtr<u8>>(
        "sa_stream::cdstream::create_file_a",
        cd_create_file_a,
    );
    host::set::<fn(GPtr<u8>) -> i32>("sa_stream::cdstream::close_handle", cd_close_handle);
    host::set::<fn() -> u32>("sa_stream::cdstream::get_last_error", get_last_error);
    host::set::<fn(u32)>("sa_stream::cdstream::set_last_error", set_last_error);
    host::set::<fn(u32, u32) -> GPtr<u8>>("sa_stream::cdstream::local_alloc", local_alloc);
    host::set::<fn(GPtr<u8>) -> GPtr<u8>>("sa_stream::cdstream::local_free", local_free);
    host::set::<fn(u32, i32, i32, GPtr<u8>) -> GPtr<u8>>(
        "sa_stream::cdstream::create_semaphore_a",
        create_semaphore_a,
    );
    host::set::<fn(GPtr<u8>, i32, GPtr<i32>) -> i32>(
        "sa_stream::cdstream::release_semaphore",
        release_semaphore,
    );
    host::set::<fn(GPtr<u8>, u32) -> u32>(
        "sa_stream::cdstream::wait_for_single_object",
        wait_for_single_object,
    );
    host::set::<fn(GPtr<u8>, u32, i32) -> u32>(
        "sa_stream::cdstream::wait_for_single_object_ex",
        wait_for_single_object_ex,
    );
    host::set::<fn(GPtr<u8>, GPtr<u8>, u32, GPtr<u32>, GPtr<u32>) -> i32>(
        "sa_stream::cdstream::read_file",
        read_file,
    );
    host::set::<fn(GPtr<u8>, GPtr<u32>, GPtr<u32>, i32) -> i32>(
        "sa_stream::cdstream::get_overlapped_result",
        get_overlapped_result,
    );
    host::set::<fn(GPtr<u8>, u32, GPtr<u32>, u32) -> u32>(
        "sa_stream::cdstream::set_file_pointer",
        set_file_pointer,
    );
    host::set::<fn(u32, u32, u32, u32, u32, GPtr<u32>) -> GPtr<u8>>(
        "sa_stream::cdstream::create_thread",
        create_thread,
    );
    host::set::<fn(GPtr<u8>) -> u32>("sa_stream::cdstream::resume_thread", resume_thread);
    host::set::<fn() -> GPtr<u8>>("sa_stream::cdstream::get_current_thread", get_current_thread);
    host::set::<fn(GPtr<u8>) -> i32>("sa_stream::cdstream::get_thread_priority", get_thread_priority);
    host::set::<fn(GPtr<u8>, i32) -> i32>("sa_stream::cdstream::set_thread_priority", set_thread_priority);
    host::set::<fn(u32, u32, u32) -> GPtr<u8>>("sa_core::bindings::mem_malloc_align", malloc_align);
    host::set::<fn(GPtr<u8>)>("sa_core::bindings::mem_free_align", free_align);

    host::set::<fn(GPtr<ComObj>) -> i32>("sa_input::pad::did_acquire", did_acquire);
    host::set::<fn(GPtr<ComObj>) -> i32>("sa_input::pad::did_poll", did_poll);
    host::set::<fn(GPtr<ComObj>, u32, GPtr<u8>) -> i32>(
        "sa_input::pad::did_get_device_state",
        did_get_device_state,
    );
}
