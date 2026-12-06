//! The mods' game data in the game (feature `mods`, ADR-004 §4.2, [`sa_mod_host::data`]): each mod's declared files
//! appear in the game folder at `mods\<id>\` (a mount of the file layer), the level file `DATA\GTA.DAT` the game
//! reads carries their lines (the file layer's redirect), the model-info stores grow by what their definitions add
//! (before `CModelInfo::Initialise`), the collision-model and texture dictionary pools are at least their original
//! size plus what the data adds (the pool limits), their texture dictionaries are loaded into slots of their own (before
//! `CGame::Init2`), and their object data lines are read by the game's object data loader after its own (a second run
//! of `CObjectData::Initialise` over `DATA\OBJECT.DAT` with their lines), and their mirror surfaces become mirror zones
//! after the game's ([`crate::mirror_mods`]). Without data mods nothing of this happens.

use std::cell::RefCell;
use std::sync::{Arc, Mutex, OnceLock};

use sa_core::orig::observe::{Observed, Phase};
use sa_mod_host::data::{self, StoreNeeds};
use sa_platform::vfs::GAME_ROOT;
use sa_stream::modelinfo::model_info::{ModelStore, raise_capacity};

use crate::bind;

/// The level file whose lines the mods extend (what `CGame::Initialise` loads after `DATA\DEFAULT.DAT`).
const LEVEL_FILE: &str = "data\\gta.dat";
/// The game's first level file.
const DEFAULT_LEVEL_FILE: &str = "data\\default.dat";

/// `CModelInfo::Initialise`: the stores are raised before it fills them.
pub const MODEL_INFO_INITIALISE: u32 = 0x4C6810;
/// `CGame::Init2`: the mods' texture dictionaries are loaded before it (the level data is loaded then).
pub const GAME_INIT2: u32 = 0x5BA1A0;
/// `CStreaming::LoadCdDirectory()`: the entries the mods replace are pointed at their archives after it.
pub const LOAD_CD_DIRECTORY: u32 = 0x5B82C0;
/// `CObjectData::Initialise(const char*)`: run again after it over the game's object data file with the mods' lines.
pub const OBJECT_DATA_INITIALISE: u32 = 0x5B5360;

/// The game's object data file (`CFileLoader::LoadLevel` passes it to `CObjectData::Initialise`).
const OBJECT_FILE: &str = "data\\object.dat";
/// `CObjectData::ms_aObjectInfo`'s entries (the array is followed by `g_procObjMan`; the loader does not check).
const OBJECT_INFOS: usize = 160;

/// The object data file with the mods' lines, while the loader reads it.
static OBJECTS: Mutex<Option<Arc<Vec<u8>>>> = Mutex::new(None);

/// The level file with the mods' lines.
static LEVEL: OnceLock<Arc<Vec<u8>>> = OnceLock::new();

thread_local! {
    /// What is left to do at the game's start-up.
    static PENDING: RefCell<Pending> = RefCell::default();
}

#[derive(Default)]
struct Pending {
    /// What the mods' definitions add to the model-info stores.
    needs: Option<StoreNeeds>,
    /// The mods' texture dictionaries: (mod id, path in the game folder).
    txds: Vec<(String, String)>,
    /// The game's archive entries the mods replace.
    replacements: Vec<data::Replacement>,
    /// The mods' object data lines.
    objects: Vec<data::ObjectLines>,
    /// The mods' mirror surfaces.
    mirrors: Vec<(String, data::Mirror)>,
}

/// Where the mods' folders appear in the game folder (`mods\<id>`).
const MODS_DIR: &str = "mods";

/// The level file with the mods' lines, and the object data file with theirs while the game reads it again (part of
/// the mod host's file redirect, [`crate::mods`]).
pub(crate) fn level_file(path: &str) -> Option<Arc<Vec<u8>>> {
    let (root, rel) = (
        path.get(..GAME_ROOT.len())?,
        path.get(GAME_ROOT.len()..)?.strip_prefix('\\')?,
    );
    if !root.eq_ignore_ascii_case(GAME_ROOT) {
        return None;
    }
    if rel.eq_ignore_ascii_case(LEVEL_FILE) {
        LEVEL.get().cloned()
    } else if rel.eq_ignore_ascii_case(OBJECT_FILE) {
        OBJECTS.lock().ok()?.clone()
    } else {
        None
    }
}

/// Takes the loaded mods' data from `host` and prepares the game's start-up for it (call after the mods are loaded
/// and before the boot). Returns the game functions to watch ([`observed`]).
pub fn install(host: &mut sa_mod_host::Host) -> Vec<u32> {
    let mods = host.take_data();
    if mods.is_empty() {
        return Vec::new();
    }
    let read = |f: &str| {
        bind::with("mods data", |p| p.vfs.read(&format!("{GAME_ROOT}\\{f}"))).map_err(|e| format!("{f}: {e}"))
    };
    let (default_level, level) = match (read(DEFAULT_LEVEL_FILE), read(LEVEL_FILE)) {
        (Ok(d), Ok(l)) => (d, l),
        (Err(e), _) | (_, Err(e)) => {
            println!("sa-game: mods: no data loaded: {e}");
            return Vec::new();
        }
    };
    let plan = data::plan(mods, &[&default_level, &level], &level, MODS_DIR, &mut |s| {
        println!("sa-game: {s}")
    });
    if plan.mods.is_empty() || !raise_pools(&plan.needs) {
        return Vec::new();
    }
    let mut txds = Vec::new();
    bind::with("mods data", |p| {
        for m in plan.mods {
            txds.extend(
                m.files
                    .txd
                    .iter()
                    .map(|f| (m.id.clone(), format!("{}\\{f}", m.dir))),
            );
            p.vfs.mount(&format!("{GAME_ROOT}\\{}", m.dir), m.fs);
        }
    });
    let _ = LEVEL.set(Arc::new(plan.level_file));
    let mut watched = vec![MODEL_INFO_INITIALISE, GAME_INIT2];
    if !plan.replacements.is_empty() {
        watched.push(LOAD_CD_DIRECTORY);
    }
    if !plan.objects.is_empty() {
        watched.push(OBJECT_DATA_INITIALISE);
    }
    if !plan.mirrors.is_empty() {
        watched.extend(crate::mirror_mods::WATCHED);
    }
    PENDING.with_borrow_mut(|p| {
        *p = Pending {
            needs: Some(plan.needs),
            txds,
            replacements: plan.replacements,
            objects: plan.objects,
            mirrors: plan.mirrors,
        }
    });
    watched
}

/// The stores' growth: each by what the mods' definitions add.
fn raise_stores(n: StoreNeeds) {
    let all = [
        (ModelStore::Atomic, n.atomic),
        (ModelStore::DamageAtomic, n.damage_atomic),
        (ModelStore::Time, n.time),
        (ModelStore::Weapon, n.weapon),
        (ModelStore::Clump, n.clump),
        (ModelStore::Vehicle, n.vehicle),
        (ModelStore::Ped, n.ped),
    ];
    for (store, extra) in all.into_iter().filter(|s| s.1 > 0) {
        let was = store.capacity();
        if raise_capacity(store, extra) {
            println!(
                "sa-game: mods: {store:?} model-info store {was} -> {}",
                store.capacity()
            );
        } else {
            println!(
                "sa-game: mods: {store:?} model-info store not raised (no memory); the mods' definitions overrun it"
            );
        }
    }
}

/// The game pools the mods' data fills, at least their original size plus what the data adds (on top of the
/// limits a mod set: the stock data stays within the original sizes). False when a pool cannot be that large.
fn raise_pools(n: &StoreNeeds) -> bool {
    use sa_core::options::{Limit, limit, set_limit};
    let all = [
        (Limit::ColModels, n.collision_models, "collision-model"),
        (
            Limit::TextureDictionaries,
            n.texture_dictionaries,
            "texture dictionary",
        ),
    ];
    for (l, extra, name) in all {
        let need = l.original() + extra;
        if need > limit(l) {
            if !set_limit(l, need) {
                println!(
                    "sa-game: mods: no data loaded: the {name} pool cannot hold {need} (at most {})",
                    l.max()
                );
                return false;
            }
            println!("sa-game: mods: {name} pool {need}");
        }
    }
    true
}

/// Loads the mods' texture dictionaries into slots named after their files.
fn load_txds(txds: Vec<(String, String)>) {
    for (id, path) in txds {
        let file = path.rsplit_once('\\').map_or(path.as_str(), |s| s.1);
        let name = file.rsplit_once('.').map_or(file, |s| s.0);
        if sa_access::txd_slot(name.as_bytes()).is_some() {
            println!(
                "sa-game: mod {id}: {file}: the game has a texture dictionary {name:?} already, not loaded"
            );
            continue;
        }
        match sa_access::load_txd_slot(name.as_bytes(), path.as_bytes()) {
            Some(slot) => {
                println!("sa-game: mod {id}: {file} loaded into texture dictionary slot {slot} ({name:?})")
            }
            None => println!("sa-game: mod {id}: {path} could not be opened"),
        }
    }
}

/// Points the streaming entries of the game's texture dictionaries and models that `replacements` name at the
/// mods' archives (after the game read every archive's directory, where the first entry of a name won).
fn replace_entries(replacements: Vec<data::Replacement>) {
    use sa_core::mem::GPtr;
    use sa_stream::shared::{CStreamingInfo, RESOURCE_ID_TXD};
    let files = sa_stream::streaming::FILES.ptr().cast::<sa_stream::streaming::StreamingFile>();
    for r in replacements {
        let image = (0..data::MAX_IMAGES as i32).find(|&i| {
            let name = files.wrapping_index(i).read().name;
            let len = name.iter().position(|&b| b == 0).unwrap_or(name.len());
            // the level file's IMG lines keep their trailing blanks in `ms_files`
            name[..len].trim_ascii().eq_ignore_ascii_case(r.image.as_bytes())
        });
        let (stem, ext) = r.name.rsplit_once('.').unwrap_or((&r.name, ""));
        let mut c_name = stem.as_bytes().to_vec();
        c_name.push(0);
        let id = if ext.eq_ignore_ascii_case("txd") {
            sa_access::txd_slot(stem.as_bytes()).map(|s| s + RESOURCE_ID_TXD)
        } else {
            let mut id = -1i32;
            let found = sa_core::bindings::get_model_info(GPtr::from_raw(c_name.as_mut_ptr()), GPtr::from_raw(&raw mut id));
            (!found.cast::<u8>().is_null()).then_some(id)
        };
        let Some(image) = image else {
            let open: Vec<String> = (0..data::MAX_IMAGES as i32)
                .map(|i| {
                    let name = files.wrapping_index(i).read().name;
                    let len = name.iter().position(|&b| b == 0).unwrap_or(name.len());
                    String::from_utf8_lossy(&name[..len]).into_owned()
                })
                .collect();
            println!("sa-game: mod {}: replace {}: the game has not opened {} ({open:?})", r.id, r.name, r.image);
            continue;
        };
        let Some(id) = id else {
            println!("sa-game: mod {}: replace {}: the game has no such entry, left alone", r.id, r.name);
            continue;
        };
        let info = GPtr::<CStreamingInfo>::from_addr(sa_access::addr::STREAMING_INFO as usize).wrapping_index(id);
        let mut i = info.read();
        i.img_id = image as u8;
        i.cd_offset = r.pos;
        i.cd_size = r.size;
        // the game's next entry on its disc is not next to this one any more
        i.next_index_on_cd = -1;
        info.write(i);
        println!("sa-game: mod {}: {} replaces the game's (streaming id {id})", r.id, r.name);
    }
}

/// The entries of `CObjectData::ms_aObjectInfo` in use: one past the highest a model info names (at least the five
/// defaults `CObjectData::Initialise` sets up).
fn object_infos_used() -> usize {
    use sa_stream::shared::model_infos;
    (0..sa_access::addr::MODEL_INFO_COUNT as usize)
        .filter_map(|i| model_infos().at(i).read())
        .map(|mi| mi.object_info_index().read())
        .filter(|&i| i >= 0)
        .map(|i| i as usize + 1)
        .fold(5, usize::max)
}

/// Runs `CObjectData::Initialise(name)` again over the game's object data file with the lines of the mods in
/// `mods` that fit the entries its own data left (each line with values of its own takes at most one,
/// [`data::ObjectLines::new_entries`]), then logs what each mod's models got.
fn add_object_data(name: sa_core::mem::GPtr<u8>, mods: Vec<data::ObjectLines>) {
    use sa_core::mem::GPtr;
    let used = object_infos_used();
    let mut room = OBJECT_INFOS.saturating_sub(used);
    let mut seen = Vec::new();
    let mut loaded = Vec::new();
    for m in mods {
        let mut with = seen.clone();
        let need = m.new_entries(&mut with);
        if need > room {
            println!(
                "sa-game: mod {}: object data not loaded: it may need {need} entries, the game's {OBJECT_INFOS} object data entries have room for {room}",
                m.id
            );
            continue;
        }
        room -= need;
        seen = with;
        loaded.push(m);
    }
    if loaded.is_empty() {
        return;
    }
    let original = match bind::with("mods data", |p| p.vfs.read(&format!("{GAME_ROOT}\\{OBJECT_FILE}"))) {
        Ok(f) => f,
        Err(e) => {
            println!("sa-game: mods: no object data loaded: {OBJECT_FILE}: {e}");
            return;
        }
    };
    let lines: Vec<&str> = loaded.iter().flat_map(|m| m.lines.iter().map(String::as_str)).collect();
    let merged = Arc::new(data::merge_object_file(&original, &lines));
    let Ok(mut o) = OBJECTS.lock() else { return };
    *o = Some(merged);
    drop(o);
    sa_stream::bindings::object_data_initialise(name, 0);
    if let Ok(mut o) = OBJECTS.lock() {
        *o = None;
    }
    let infos = sa_world::views::ObjectData::from(sa_world::world::object::OBJECT_INFOS.ptr());
    for m in &loaded {
        for model in &m.models {
            let mut c_name = model.as_bytes().to_vec();
            c_name.push(0);
            let mut id = -1i32;
            let mi = sa_core::bindings::get_model_info(GPtr::from_raw(c_name.as_mut_ptr()), GPtr::from_raw(&raw mut id));
            let idx = if mi.cast::<u8>().is_null() {
                -1
            } else {
                sa_stream::shared::model_infos().at(id as usize).read().map_or(-1, |mi| mi.object_info_index().read())
            };
            if idx < 0 {
                println!("sa-game: mod {}: object data for {model}: the model has no entry", m.id);
                continue;
            }
            let d = sa_core::view::View::offset(infos, isize::from(idx));
            println!(
                "sa-game: mod {}: object data for {model} (model {id}): entry {idx}, mass {}, turn mass {}, special collision response {}",
                m.id,
                d.mass().read(),
                d.turn_mass().read(),
                d.special_col_response_case().read()
            );
        }
    }
    println!("sa-game: mods: object data entries in use {used} -> {}/{OBJECT_INFOS}", object_infos_used());
}

/// The use of the pools the game's data fills (`CPool`: objects, byte map, size; a free slot's byte has bit 7).
fn pool_use() -> String {
    use sa_core::pools::{BUILDING_POOL, COL_MODEL_POOL, DUMMY_POOL};
    let pools = [
        ("buildings", BUILDING_POOL.get().addr()),
        ("dummies", DUMMY_POOL.get().addr()),
        ("collision models", COL_MODEL_POOL.get().addr()),
        ("texture dictionaries", sa_stream::shared::TXD_POOL.get().addr()),
    ];
    let one = |(name, at): (&str, usize)| {
        let pool = sa_core::mem::GPtr::<u8>::from_addr(at);
        if pool.is_null() {
            return format!("{name} -");
        }
        let map = pool.byte_add(4).cast::<sa_core::mem::GPtr<u8>>().read();
        let size = pool.byte_add(8).cast::<i32>().read().max(0);
        let used = (0..size)
            .filter(|&i| (map.byte_add(i as isize).read() as i8) >= 0)
            .count();
        format!("{name} {used}/{size}")
    };
    pools.map(one).join(", ")
}

/// The game's start-up points the mods' data needs ([`install`]'s functions).
pub fn observed(o: &Observed<'_>) {
    match o.entry.addr {
        MODEL_INFO_INITIALISE if matches!(o.phase, Phase::Before) => {
            if let Some(n) = PENDING.with_borrow_mut(|p| p.needs.take()) {
                raise_stores(n);
            }
        }
        OBJECT_DATA_INITIALISE if matches!(o.phase, Phase::After) => {
            let mods = PENDING.with_borrow_mut(|p| std::mem::take(&mut p.objects));
            if let (false, Some(sa_core::orig::observe::Raw::Address(name))) = (mods.is_empty(), o.arg(0)) {
                add_object_data(sa_core::mem::GPtr::from_addr(name as usize), mods);
            }
        }
        LOAD_CD_DIRECTORY if matches!(o.phase, Phase::After) => {
            replace_entries(PENDING.with_borrow_mut(|p| std::mem::take(&mut p.replacements)));
        }
        GAME_INIT2 if matches!(o.phase, Phase::Before) => {
            let txds = PENDING.with_borrow_mut(|p| std::mem::take(&mut p.txds));
            load_txds(txds);
            // the level's cull zones are loaded: the mods' mirror zones go after the game's
            let mirrors = PENDING.with_borrow_mut(|p| std::mem::take(&mut p.mirrors));
            if !mirrors.is_empty() {
                crate::mirror_mods::install(mirrors, &mut |l| println!("sa-game: {l}"));
            }
            let used: Vec<String> = [ModelStore::Atomic, ModelStore::Ped, ModelStore::Clump]
                .into_iter()
                .map(|s| format!("{s:?} {}/{}", s.count(), s.capacity()))
                .collect();
            println!(
                "sa-game: mods: model-info stores after the level data: {}",
                used.join(", ")
            );
            println!("sa-game: mods: pools after the level data: {}", pool_use());
        }
        _ => {}
    }
}
