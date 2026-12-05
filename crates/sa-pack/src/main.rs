//! `sa-pack`: one executable from the engine and a game folder (docs/tools/sa-pack.md).
//!
//! `sa-pack build` builds `sa-game` (or takes `--engine FILE`), copies it to the output and appends the game
//! folder and the default arguments in the [`sa_platform::pack`] format. The packed `sa-game` finds the payload
//! at the end of its own file and boots from it when no `--game DIR` is given. `sa-pack list` shows what a
//! packed executable holds.
//!
//! The output holds every file of the folder it is given: packed from a GTA San Andreas install it holds
//! Rockstar's files and is for the owner's own use only, never to be shared or committed (CLAUDE.md).

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use sa_platform::fs::{GameFs, RandomRead, StdFile};
use sa_platform::pack::{Index, LIB_DIR, PackFs, PackWriter};

/// The arguments a packed executable runs with when it is started without any.
const DEFAULT_ARGS: &str = "--window --persistent-documents";
/// The engine's target (the native build: Makefile `build`).
const TARGET: &str = "i686-unknown-linux-gnu";

const USAGE: &str = "\
sa-pack build --game DIR -o OUT [--engine FILE | --features LIST | --no-mods] [--exclude PATH]... [--args \"ARGS\"]
              [--libs DIR | --no-libs] [--verify]
    Builds sa-game (cargo build --release --target i686-unknown-linux-gnu -p sa-game --features LIST; default
    LIST: mods, --no-mods for the default build without mod support) unless --engine FILE names a built one, and writes OUT: the engine with every file of DIR appended. OUT runs like
    sa-game, without --game DIR; started without arguments it uses ARGS (default: \"--window --persistent-documents\",
    whitespace separated, no quoting; --args \"\" for none). Mods are not packed: OUT loads the mods in ./mods,
    else in the mods folder beside OUT (the same mod folders as --mods DIR). --exclude PATH leaves out a file or folder of DIR
    (relative, case-insensitive; repeatable). --libs DIR packs the shared libraries in DIR (default: the play
    package's target/play/lib32 when it exists: the 32-bit X11 / xkbcommon libraries of --window); OUT extracts them
    to ~/.cache/sa-engine/pack-libs on its first start and puts them on its library path. --no-libs packs none.
    --verify reads OUT back and compares every file with its source.
sa-pack list FILE
    The default arguments and the files a packed executable holds.

A pack built from a GTA San Andreas install holds Rockstar's files: keep it for your own use, never share it.";

struct BuildArgs {
    game: PathBuf,
    out: PathBuf,
    engine: Option<PathBuf>,
    /// The engine build's features (default `mods`); `None`: the default build.
    features: Option<String>,
    exclude: Vec<String>,
    args: Vec<String>,
    /// `None`: the default folder when it exists; `Some(None)`: `--no-libs`.
    libs: Option<Option<PathBuf>>,
    verify: bool,
}

fn parse_build(mut it: impl Iterator<Item = String>) -> Result<BuildArgs, String> {
    let mut game = None;
    let mut out = None;
    let mut b = BuildArgs {
        game: PathBuf::new(),
        out: PathBuf::new(),
        engine: None,
        features: Some("mods".into()),
        exclude: Vec::new(),
        args: DEFAULT_ARGS.split_whitespace().map(str::to_owned).collect(),
        libs: None,
        verify: false,
    };
    while let Some(k) = it.next() {
        let mut val = || it.next().ok_or(format!("{k} needs a value"));
        match k.as_str() {
            "--game" => game = Some(PathBuf::from(val()?)),
            "-o" | "--out" => out = Some(PathBuf::from(val()?)),
            "--engine" => b.engine = Some(PathBuf::from(val()?)),
            "--features" => b.features = Some(val()?),
            "--no-mods" => b.features = None,
            "--exclude" => b.exclude.push(normalize(&val()?)),
            "--args" => b.args = val()?.split_whitespace().map(str::to_owned).collect(),
            "--libs" => b.libs = Some(Some(PathBuf::from(val()?))),
            "--no-libs" => b.libs = Some(None),
            "--verify" => b.verify = true,
            _ => return Err(format!("unknown option {k}")),
        }
    }
    if b.engine.is_some() {
        // a given engine is used as built
        b.features = None;
    }
    b.game = game.ok_or("--game DIR is required")?;
    b.out = out.ok_or("-o OUT is required")?;
    Ok(b)
}

/// A relative path as the pack stores it, case-folded for comparisons.
fn normalize(p: &str) -> String {
    sa_platform::fs::components(p).join("/").to_ascii_lowercase()
}

/// Whether `rel` is `prefix` or lies inside it.
fn excluded(rel: &str, exclude: &[String]) -> bool {
    let rel = rel.to_ascii_lowercase();
    exclude.iter().any(|x| rel == *x || rel.strip_prefix(x.as_str()).is_some_and(|r| r.starts_with('/')))
}

/// Every file under `root`, relative and `/` separated, sorted (the pack's order is deterministic).
fn walk(root: &Path, rel: &str, out: &mut Vec<(String, PathBuf, u64)>) -> io::Result<()> {
    let mut names: Vec<_> = std::fs::read_dir(root.join(rel))?.collect::<Result<_, _>>()?;
    names.sort_by_key(|e| e.file_name());
    for e in names {
        let name = e.file_name().into_string().map_err(|n| {
            io::Error::new(io::ErrorKind::InvalidData, format!("{}: file name is not UTF-8", n.to_string_lossy()))
        })?;
        let r = if rel.is_empty() { name } else { format!("{rel}/{name}") };
        let meta = std::fs::metadata(e.path())?;
        if meta.is_dir() {
            walk(root, &r, out)?;
        } else if meta.is_file() {
            out.push((r, e.path(), meta.len()));
        }
    }
    Ok(())
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Builds sa-game and returns its path.
fn build_engine(features: Option<&str>) -> Result<PathBuf, String> {
    let root = workspace_root();
    let mut cmd = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    cmd.current_dir(&root).args(["build", "--release", "--target", TARGET, "-p", "sa-game"]);
    if let Some(f) = features {
        cmd.args(["--features", f]);
    }
    eprintln!("sa-pack: building the engine ({})", features.map_or("default features".into(), |f| format!("features {f}")));
    let status = cmd.status().map_err(|e| format!("cargo: {e}"))?;
    if !status.success() {
        return Err(format!("cargo build of sa-game failed ({status})"));
    }
    let target_dir = std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    Ok(target_dir.join(TARGET).join("release").join("sa-game"))
}

fn gib(n: u64) -> String {
    format!("{:.2} GiB", n as f64 / (1u64 << 30) as f64)
}

fn build(b: BuildArgs) -> Result<(), String> {
    let game = &b.game;
    if !game.is_dir() {
        return Err(format!("--game {}: not a directory", game.display()));
    }
    let engine = match &b.engine {
        Some(e) => e.clone(),
        None => build_engine(b.features.as_deref())?,
    };
    let mut engine_file = StdFile::open(&engine).map_err(|e| format!("{}: {e}", engine.display()))?;
    if Index::read(&mut engine_file).map_err(|e| format!("{}: {e}", engine.display()))?.is_some() {
        return Err(format!("{} is already a packed executable: give the plain engine", engine.display()));
    }

    let mut files = Vec::new();
    walk(game, "", &mut files).map_err(|e| format!("{}: {e}", game.display()))?;
    let out_abs = std::path::absolute(&b.out).map_err(|e| e.to_string())?;
    files.retain(|(rel, path, _)| !excluded(rel, &b.exclude) && std::path::absolute(path).ok() != Some(out_abs.clone()));
    if !files.iter().any(|(rel, ..)| rel.eq_ignore_ascii_case("models/gta3.img")) {
        return Err(format!("{} does not look like a GTA San Andreas folder (no models/gta3.img)", game.display()));
    }
    // the game folder's own `.sa-pack` (none in an install) would mix with the pack's libraries
    files.retain(|(rel, ..)| !excluded(rel, &[normalize(".sa-pack")]));
    let total: u64 = files.iter().map(|f| f.2).sum();
    eprintln!("sa-pack: {} files, {} from {}", files.len(), gib(total), game.display());
    let game_files = files.len();

    let libs = match b.libs.clone() {
        Some(l) => l,
        None => Some(workspace_root().join("target/play/lib32")).filter(|d| d.is_dir()),
    };
    if let Some(dir) = &libs {
        let mut found = Vec::new();
        walk(dir, "", &mut found).map_err(|e| format!("--libs {}: {e}", dir.display()))?;
        found.retain(|(rel, ..)| !rel.contains('/'));
        eprintln!("sa-pack: {} libraries from {}", found.len(), dir.display());
        files.extend(found.into_iter().map(|(rel, p, n)| (format!("{LIB_DIR}/{rel}"), p, n)));
    }

    let partial = b.out.with_extension("partial");
    let result = write_pack(&engine, &partial, &files, b.args.clone(), total);
    let size = match result {
        Ok(s) => s,
        Err(e) => {
            let _ = std::fs::remove_file(&partial);
            return Err(e);
        }
    };
    make_executable(&partial).map_err(|e| format!("{}: {e}", partial.display()))?;
    std::fs::rename(&partial, &b.out).map_err(|e| format!("{}: {e}", b.out.display()))?;

    let pack = PackFs::from_file(&b.out)
        .map_err(|e| format!("{}: {e}", b.out.display()))?
        .ok_or_else(|| format!("{}: the pack just written is not found", b.out.display()))?;
    if pack.file_count() != game_files || pack.file_count() + pack.libs().len() != files.len() {
        return Err(format!(
            "{}: {} files and {} libraries read back, {} written",
            b.out.display(),
            pack.file_count(),
            pack.libs().len(),
            files.len()
        ));
    }
    if b.verify {
        verify(&pack, &files[..game_files])?;
    }
    eprintln!(
        "sa-pack: wrote {} ({}); run it without arguments for \"{}\"",
        b.out.display(),
        gib(size),
        b.args.join(" ")
    );
    Ok(())
}

/// Maps an IO error to a message naming `p`.
fn ctx(p: &Path) -> impl Fn(io::Error) -> String + '_ {
    move |e| format!("{}: {e}", p.display())
}

fn write_pack(
    engine: &Path,
    out: &Path,
    files: &[(String, PathBuf, u64)],
    args: Vec<String>,
    total: u64,
) -> Result<u64, String> {
    let mut w = BufWriter::with_capacity(4 << 20, File::create(out).map_err(ctx(out))?);
    let lead = io::copy(&mut File::open(engine).map_err(ctx(engine))?, &mut w).map_err(ctx(engine))?;
    let mut pack = PackWriter::new(w, lead);
    let mut done = 0u64;
    for (i, (rel, path, _)) in files.iter().enumerate() {
        done += pack.add(rel, &mut File::open(path).map_err(ctx(path))?).map_err(ctx(path))?;
        eprint!("\rsa-pack: {}/{} files, {} / {}   ", i + 1, files.len(), gib(done), gib(total));
    }
    eprintln!();
    let (w, size) = pack.finish(args).map_err(ctx(out))?;
    let f = w.into_inner().map_err(|e| format!("{}: {}", out.display(), e.error()))?;
    f.sync_all().map_err(ctx(out))?;
    Ok(size)
}

/// Reads every packed file back and compares it with its source.
fn verify(pack: &PackFs, files: &[(String, PathBuf, u64)]) -> Result<(), String> {
    for (i, (rel, path, _)) in files.iter().enumerate() {
        let mut a = pack.open(rel).map_err(|e| format!("{rel}: {e}"))?;
        let mut b = StdFile::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if a.len() != b.len() {
            return Err(format!("{rel}: {} bytes packed, {} on disk", a.len(), b.len()));
        }
        let mut x = vec![0u8; 1 << 20];
        let mut y = vec![0u8; 1 << 20];
        let mut off = 0;
        while off < a.len() {
            let n = (a.len() - off).min(x.len() as u64) as usize;
            a.read_at(off, &mut x[..n]).map_err(|e| format!("{rel}: {e}"))?;
            b.read_at(off, &mut y[..n]).map_err(|e| format!("{}: {e}", path.display()))?;
            if x[..n] != y[..n] {
                return Err(format!("{rel}: differs from {} near offset {off}", path.display()));
            }
            off += n as u64;
        }
        eprint!("\rsa-pack: verified {}/{} files   ", i + 1, files.len());
    }
    eprintln!();
    Ok(())
}

#[cfg(unix)]
fn make_executable(p: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_: &Path) -> io::Result<()> {
    Ok(())
}

fn list(file: &Path) -> Result<(), String> {
    let mut f = StdFile::open(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let index = Index::read(&mut f)
        .map_err(|e| format!("{}: {e}", file.display()))?
        .ok_or_else(|| format!("{}: not a packed executable", file.display()))?;
    let total: u64 = index.entries.iter().map(|e| e.len).sum();
    let libs = index.entries.iter().filter(|e| normalize(&e.path).starts_with(&format!("{LIB_DIR}/"))).count();
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "engine: {} bytes", index.payload_start);
    let _ = writeln!(out, "default arguments: {}", index.args.join(" "));
    let _ = writeln!(out, "files: {} ({}), of which {libs} libraries under {LIB_DIR}", index.entries.len(), gib(total));
    for e in &index.entries {
        let _ = writeln!(out, "{:>12}  {}", e.len, e.path);
    }
    Ok(())
}

fn main() {
    let mut it = std::env::args().skip(1);
    let r = match it.next().as_deref() {
        Some("build") => parse_build(it).and_then(build),
        Some("list") => match (it.next(), it.next()) {
            (Some(f), None) => list(Path::new(&f)),
            _ => Err("list takes one FILE".into()),
        },
        Some("-h" | "--help") | None => {
            println!("{USAGE}");
            return;
        }
        Some(c) => Err(format!("unknown command {c}")),
    };
    if let Err(e) = r {
        eprintln!("sa-pack: {e}\n\n{USAGE}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclusion_is_by_path_component() {
        let x = vec![normalize("Movies"), normalize("audio\\SFX/")];
        assert!(excluded("movies", &x) && excluded("movies/Logo.mpg", &x) && excluded("AUDIO/sfx/GENRL", &x));
        assert!(!excluded("movies2/a", &x) && !excluded("audio/streams/AA", &x));
    }
}
