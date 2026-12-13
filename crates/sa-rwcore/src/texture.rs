//! TEXTUREMODULE: `RwTexture` / `RwTexDictionary` (PORT-RW-1). Ported from the 1.0 US bytes;
//! `docs/re/specs/RW/RwTexture.md` is the reading aid.
//!
//! Module `M = G + [0xC97B4C]` (0x34): +0 RwLLLink head of all dictionaries, +8 texture freelist,
//! +0xC dictionary freelist, +0x10 current dictionary, +0x14 read callback, +0x18 find callback,
//! +0x1C mipmapping, +0x20 auto mipmapping, +0x24 dword / +0x28 word cleared at open, +0x2C mipmap
//! generate callback, +0x30 mipmap name callback.
//!
//! `RwTexDictionary` (0x18 + plugins): +0 RwObject (type 6), +8 RwLinkList texturesInDict, +0x10
//! RwLLLink lInInstance. `RwTexture` (0x58 + plugins): +0 raster, +4 dict, +8 RwLLLink lInDictionary,
//! +0x10 name[32], +0x30 mask[32], +0x50 filterAddressing, +0x54 refCount.

use sa_core::abi::HookReg;
use sa_core::field::addr32 as a32;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::view::{Array, Field, View};
use sa_core::views::{RwRaster, RwTexDictionary, RwTexture};
use sa_core::{hook, orig};

use crate::common::{
    RwError, error1, llink, module, p8, rw_error_set, rw_memory_alloc, rw_memory_free, word,
};
use crate::stream::rw_free_list_create_and_preallocate;
use crate::views::{RwImage, RwPluginRegistry, RwTextureGlobals};

sa_core::globals! {
    list TEXTURE_GLOBALS;
    /// TEXTUREMODULE's offset in `RwGlobals`
    pub static TEXTURE_MODULE @ 0xC97B4C: u32 = 0;
    /// TEXTUREMODULE open count
    static TEXTURE_INSTANCES @ 0xC97B50: u32 = 0;
    /// The dictionary created at open
    static DEFAULT_DICTIONARY @ 0xC97B78: u32 = 0;
    /// Static space of the texture and dictionary freelists (0x24 bytes each)
    static TEXTURE_FL_STATIC @ 0xC97B54: [u32; 9] = [0; 9];
    static DICT_FL_STATIC @ 0xC97B28: [u32; 9] = [0; 9];
    /// `RwTexture` and `RwTexDictionary` plugin registries
    pub static TEXTURE_REGISTRY @ 0x8E23CC: [u32; 6] = [0x58, 0x58, 0, 0, 0, 0];
    pub static DICT_REGISTRY @ 0x8E23E4: [u32; 6] = [0x18, 0x18, 0, 0, 0, 0];
    /// Texture freelist entries per block (0x80) and preallocated blocks (1)
    static TEXTURE_FL_PER_BLOCK @ 0x8E23FC: u32 = 0x80;
    static TEXTURE_FL_PREALLOC @ 0x8E2400: u32 = 1;
    /// Dictionary freelist entries per block (5) and preallocated blocks (1)
    static DICT_FL_PER_BLOCK @ 0x8E2404: u32 = 5;
    static DICT_FL_PREALLOC @ 0x8E2408: u32 = 1;
    /// "(null)"
    pub(crate) static STR_NULL @ 0x8E240C: [u8; 8] = *b"(null)\0\0";
    /// The mipmap level characters of the default mipmap names
    static MIPMAP_LEVEL_CHARS @ 0x8846D8: [u8; 16] = *b"0123456789abcdef";
}

/// Default callbacks installed at open.
const DEFAULT_FIND_CB: u32 = 0x7F53D0;
const DEFAULT_READ_CB: u32 = 0x7F40F0;
const DEFAULT_MIPMAP_GENERATE_CB: u32 = 0x7F5140;
const DEFAULT_MIPMAP_NAME_CB: u32 = 0x7F4080;

const E_RW_BADVERSION: u32 = 0x8000_0004;
/// E_RW_TEXTURENOTFOUND-style core code raised by `RwTextureRead`.
const E_READ_FAILED: u32 = 0x16;
/// E_RW_STRING_TRUNCATION (name longer than 31 chars).
const E_RW_TRUNCATED: u32 = 0x8000_001E;

use crate::bindings::free_list_destroy as rw_free_list_destroy;
use crate::bindings::plugin_add;
use crate::bindings::plugin_add_stream;
use crate::bindings::plugin_deinit_object;
use crate::bindings::plugin_init_object;
use crate::bindings::plugin_read_data_chunks;
use crate::bindings::registry_get_plugin_offset as plugin_get_offset;
use sa_core::bindings::rw_stream_find_chunk_call;
use crate::bindings::rw_raster_destroy;
use crate::bindings::rw_tex_dictionary_create as rw_tex_dictionary_create_call;
use crate::bindings::rw_texture_read as rw_texture_read_call;
use crate::bindings::rw_texture_set_auto_mipmapping as set_auto_mipmapping_call;
use crate::bindings::rw_texture_set_mipmapping as set_mipmapping_call;
use crate::bindings::stream_read as rw_stream_read_call;
use crate::bindings::rw_texture_destroy as rw_texture_destroy_call;
use crate::image2::rw_strcat;
orig! {
    /// `_rwerror(code, a, b)` (0x8088D0, varargs; three arguments)
    fn rw_error3(code: u32, a: u32, b: u32) -> u32 = cdecl 0x8088D0 => unported;
    /// `_rwerror(code, a, b, c, d)` (0x8088D0, varargs; five arguments)
    fn rw_error5(code: u32, a: u32, b: u32, c: u32, d: i32) -> u32 = cdecl 0x8088D0 => unported;
    /// `_rwPluginRegistrySkipDataChunks(reg, stream)` (0x808C10)
    fn plugin_skip_data_chunks(reg: GPtr<u8>, s: GPtr<u8>) -> GPtr<u8> = cdecl 0x808C10 => crate::plugin::registry_skip_data_chunks;
    /// `G->stringFuncs.rwstrncpy(dst, src, n)` (G+0xFC)
    fn rw_strncpy(dst: GPtr<u8>, src: GPtr<u8>, n: u32) -> GPtr<u8> = cdecl table 0xC97B24 0xFC => unported;
    /// `G->stringFuncs.rwstrlen(s)` (G+0x120)
    fn rw_strlen(s: GPtr<u8>) -> u32 = cdecl table 0xC97B24 0x120 => unported;
    /// `G->stdFunc[8]` (+0x68, rwSTANDARDTEXTURESETRASTER)`(texture, raster, 0)`
    fn std_texture_set_raster(t: GPtr<u8>, r: GPtr<u8>, n: u32) -> u32 = cdecl table 0xC97B24 0x68 => unported;
    /// The find callback `M+0x18 (name)` (stored pointer)
    fn call_find_cb(f: u32, name: GPtr<u8>) -> GPtr<u8> = cdecl dyn => unported;
    /// The read callback `M+0x14 (name, mask)` (stored pointer)
    fn call_read_cb(f: u32, name: GPtr<u8>, mask: GPtr<u8>) -> GPtr<u8> = cdecl dyn => unported;
    /// A texture callback `cb(texture, data)` (`RwTexDictionaryForAllTextures`)
    fn call_texture_cb(f: u32, t: GPtr<u8>, data: u32) -> GPtr<u8> = cdecl dyn => unported;
    /// A dictionary callback `cb(dict, data)` (`RwTexDictionaryForAllTexDictionaries`)
    fn call_dict_cb(f: u32, d: GPtr<u8>, data: u32) -> GPtr<u8> = cdecl dyn => unported;

    /// `RwTextureGetMipmapping()` (0x7F3550)
    fn get_mipmapping_call() -> u32 = cdecl 0x7F3550 => rw_texture_get_mipmapping;
    /// `RwTextureGetAutoMipmapping()` (0x7F3580)
    fn get_auto_mipmapping_call() -> u32 = cdecl 0x7F3580 => rw_texture_get_auto_mipmapping;
    /// `_rwStringStreamFindAndRead(string, stream)` (0x80A510)
    fn string_find_and_read_call(string: GPtr<u8>, s: GPtr<u8>) -> GPtr<u8> = cdecl 0x80A510 => crate::stream::string_stream_find_and_read;
}


/// Where a texture's `lInDictionary` link sits in it.
const TEXTURE_DICT_LINK: isize = 8;
/// Where a dictionary's `lInInstance` link sits in it.
const DICT_INSTANCE_LINK: isize = 0x10;

/// The texture that holds `link` as its `lInDictionary` link.
pub(crate) fn texture_of_link(link: GPtr<u8>) -> RwTexture {
    RwTexture::from(link.byte_add(-TEXTURE_DICT_LINK))
}

/// The dictionary that holds `link` as its `lInInstance` link.
pub(crate) fn dict_of_link(link: GPtr<u8>) -> RwTexDictionary {
    RwTexDictionary::from(link.byte_add(-DICT_INSTANCE_LINK))
}

/// TEXTUREMODULE's data.
pub(crate) fn texture_globals() -> RwTextureGlobals {
    RwTextureGlobals::from(module(&TEXTURE_MODULE))
}

fn rw_error_with(code: u32) {
    let mut e = RwError {
        plugin_id: 1,
        error_code: 0,
    };
    e.error_code = code as i32;
    rw_error_set(GPtr::from_raw(&mut e).cast());
}

/// `RwTextureSetFindCallBack(cb)` (0x7F34D0).
#[hook(addr = 0x7F34D0, conv = cdecl, name = "RwTextureSetFindCallBack", expect = "8B 0D 24 7B C9 00")]
pub fn rw_texture_set_find_callback(cb: u32) -> u32 {
    texture_globals().find_callback().write(cb);
    1
}

/// `RwTextureGetFindCallBack()` (0x7F34F0).
#[hook(addr = 0x7F34F0, conv = cdecl, name = "RwTextureGetFindCallBack", expect = "A1 24 7B C9 00")]
pub fn rw_texture_get_find_callback() -> u32 {
    texture_globals().find_callback().read()
}

/// `RwTextureSetReadCallBack(cb)` (0x7F3500).
#[hook(addr = 0x7F3500, conv = cdecl, name = "RwTextureSetReadCallBack", expect = "8B 0D 24 7B C9 00")]
pub fn rw_texture_set_read_callback(cb: u32) -> u32 {
    texture_globals().read_callback().write(cb);
    1
}

/// `RwTextureGetReadCallBack()` (0x7F3520).
#[hook(addr = 0x7F3520, conv = cdecl, name = "RwTextureGetReadCallBack", expect = "A1 24 7B C9 00")]
pub fn rw_texture_get_read_callback() -> u32 {
    texture_globals().read_callback().read()
}

/// `RwTextureSetMipmapping(enable)` (0x7F3530): stores the whole dword.
#[hook(addr = 0x7F3530, conv = cdecl, name = "RwTextureSetMipmapping", expect = "8B 0D 24 7B C9 00")]
pub fn rw_texture_set_mipmapping(v: u32) -> u32 {
    texture_globals().mipmapping().write(v);
    1
}

/// `RwTextureGetMipmapping()` (0x7F3550).
#[hook(addr = 0x7F3550, conv = cdecl, name = "RwTextureGetMipmapping", expect = "A1 24 7B C9 00")]
pub fn rw_texture_get_mipmapping() -> u32 {
    texture_globals().mipmapping().read()
}

/// `RwTextureSetAutoMipmapping(enable)` (0x7F3560).
#[hook(addr = 0x7F3560, conv = cdecl, name = "RwTextureSetAutoMipmapping", expect = "8B 0D 24 7B C9 00")]
pub fn rw_texture_set_auto_mipmapping(v: u32) -> u32 {
    texture_globals().auto_mipmapping().write(v);
    1
}

/// `RwTextureGetAutoMipmapping()` (0x7F3580).
#[hook(addr = 0x7F3580, conv = cdecl, name = "RwTextureGetAutoMipmapping", expect = "A1 24 7B C9 00")]
pub fn rw_texture_get_auto_mipmapping() -> u32 {
    texture_globals().auto_mipmapping().read()
}

/// `_rwTextureSetAutoMipMapState(enable)` (0x7F3590): mipmapping and auto mipmapping both = enable.
#[hook(addr = 0x7F3590, conv = cdecl, name = "_rwTextureSetAutoMipMapState", expect = "8B 0D 4C 7B C9 00")]
pub fn rw_texture_set_auto_mipmap_state(v: u32) -> u32 {
    texture_globals().mipmapping().write(v);
    texture_globals().auto_mipmapping().write(v);
    1
}

/// `_rwTextureGetAutoMipMapState()` (0x7F35C0): the auto mipmapping flag.
#[hook(addr = 0x7F35C0, conv = cdecl, name = "_rwTextureGetAutoMipMapState", expect = "A1 24 7B C9 00")]
pub fn rw_texture_get_auto_mipmap_state() -> u32 {
    texture_globals().auto_mipmapping().read()
}

/// `RwTextureSetRaster(texture, raster)` (0x7F35D0): a NULL raster clears `t->raster` and returns t;
/// otherwise the driver's `stdFunc[rwSTANDARDTEXTURESETRASTER](t, raster, 0)` decides (t or NULL).
#[hook(addr = 0x7F35D0, conv = cdecl, name = "RwTextureSetRaster", expect = "8B 44 24 08 85 C0")]
pub fn rw_texture_set_raster(t: GPtr<u8>, raster: GPtr<u8>) -> GPtr<u8> {
    if raster.is_null() {
        RwTexture::from(t).raster().clear();
        return t;
    }
    if std_texture_set_raster(t, raster, 0) != 0 {
        t
    } else {
        GPtr::NULL
    }
}

/// `RwTexDictionaryCreate()` (0x7F3600): from the dictionary freelist (hint 0x30016; NULL -> NULL, no
/// error); RwObject type 6, linked at the head of the module list, empty texture list, plugin init.
#[hook(addr = 0x7F3600, conv = cdecl, name = "RwTexDictionaryCreate", expect = "A1 24 7B C9 00")]
pub fn rw_tex_dictionary_create() -> GPtr<u8> {
    let d = rw_memory_alloc(p8(word(texture_globals().tex_dict_free_list()).read()), 0x30016);
    if d.is_null() {
        return GPtr::NULL;
    }
    let dict = RwTexDictionary::from(d);
    dict.object().kind().write(6);
    dict.object().sub_type().write(0);
    dict.object().flags().write(0);
    dict.object().private_flags().write(0);
    dict.object().parent().clear();
    llink::add_head(texture_globals().tex_dict_list(), dict.in_instance());
    let list = dict.textures_in_dict();
    word(list.link().prev()).write(a32(list.ptr()));
    word(list.link().next()).write(a32(list.ptr()));
    plugin_init_object(DICT_REGISTRY.ptr().cast(), d);
    d
}

/// `RwTexDictionaryDestroy(dict)` (0x7F36A0): clears the current dictionary if it is `dict`, destroys
/// every texture (next read first; the walk stops if `RwTextureDestroy` returns 0), plugin deinit,
/// unlinks and frees. Textures still referenced elsewhere stay linked into the freed dictionary
/// (original behaviour). Returns 1.
#[hook(addr = 0x7F36A0, conv = cdecl, name = "RwTexDictionaryDestroy", expect = "A1 4C 7B C9 00")]
pub fn rw_tex_dictionary_destroy(d: GPtr<u8>) -> u32 {
    if word(texture_globals().current_tex_dict()).read() == d.addr() as u32 {
        texture_globals().current_tex_dict().clear();
    }
    let head = RwTexDictionary::from(d).textures_in_dict().ptr();
    let mut l = llink::next(head);
    if l != head {
        loop {
            let next = llink::next(l);
            if rw_texture_destroy_call(texture_of_link(l).ptr()) == 0 {
                break;
            }
            l = next;
            if next == head {
                break;
            }
        }
    }
    plugin_deinit_object(DICT_REGISTRY.ptr().cast(), d);
    llink::remove(RwTexDictionary::from(d).in_instance());
    rw_memory_free(p8(word(texture_globals().tex_dict_free_list()).read()), d);
    1
}

/// `RwTexDictionaryForAllTextures(dict, cb, data)` (0x7F3730): `cb(texture, data)` from the head (next
/// read before the call) until it returns NULL. Returns dict.
#[hook(addr = 0x7F3730, conv = cdecl, name = "RwTexDictionaryForAllTextures", expect = "8B 4C 24 04 53")]
pub fn rw_tex_dictionary_for_all_textures(d: GPtr<u8>, cb: u32, data: u32) -> GPtr<u8> {
    let head = RwTexDictionary::from(d).textures_in_dict().ptr();
    let mut l = llink::next(head);
    while l != head {
        let next = llink::next(l);
        if call_texture_cb(cb, texture_of_link(l).ptr(), data).is_null() {
            break;
        }
        l = next;
    }
    d
}

/// `RwTexDictionaryForAllTexDictionaries(cb, data)` (0x7F3770): `cb(dict, data)` over the module list
/// (link at dict+0x10, next read first) until it returns NULL. Returns 1.
#[hook(addr = 0x7F3770, conv = cdecl, name = "RwTexDictionaryForAllTexDictionaries", expect = "A1 24 7B C9 00")]
pub fn rw_tex_dictionary_for_all_tex_dictionaries(cb: u32, data: u32) -> u32 {
    let head = texture_globals().tex_dict_list().ptr();
    let mut l = llink::next(head);
    while l != head {
        let next = llink::next(l);
        if call_dict_cb(cb, dict_of_link(l).ptr(), data).is_null() {
            break;
        }
        l = next;
    }
    1
}

/// `RwTextureCreate(raster)` (0x7F37C0): from the texture freelist (hint 0x30006; NULL -> NULL);
/// filterAddressing 0x1101, no dict, empty name and mask, refCount 1 (lInDictionary not initialised),
/// plugin init.
#[hook(addr = 0x7F37C0, conv = cdecl, name = "RwTextureCreate", expect = "A1 24 7B C9 00")]
pub fn rw_texture_create(raster: GPtr<u8>) -> GPtr<u8> {
    let t = rw_memory_alloc(p8(word(texture_globals().texture_free_list()).read()), 0x30006);
    if t.is_null() {
        return GPtr::NULL;
    }
    let texture = RwTexture::from(t);
    texture.filter_addressing().write(0);
    word(texture.raster()).write(a32(raster));
    texture.addressing().write(0x11);
    texture.dict().clear();
    Field::<u8>::at(texture.name().ptr()).write(0);
    Field::<u8>::at(texture.mask().ptr()).write(0);
    texture.ref_count().write(1);
    texture.filter().write(1);
    plugin_init_object(TEXTURE_REGISTRY.ptr().cast(), t);
    t
}

/// `RwTextureDestroy(texture)` (0x7F3820): decrements refCount; still positive -> 1. Otherwise refCount
/// is put back to its entry value around the plugin deinit, the texture is unlinked from its
/// dictionary (`dict` kept), its raster destroyed and cleared, refCount decremented again and the
/// texture freed. Returns 1.
#[hook(addr = 0x7F3820, conv = cdecl, name = "RwTextureDestroy", expect = "56 8B 74 24 08")]
pub fn rw_texture_destroy(t: GPtr<u8>) -> u32 {
    let texture = RwTexture::from(t);
    let rc = texture.ref_count().read().wrapping_sub(1);
    texture.ref_count().write(rc);
    if rc > 0 {
        return 1;
    }
    texture.ref_count().write(rc.wrapping_add(1));
    plugin_deinit_object(TEXTURE_REGISTRY.ptr().cast(), t);
    if word(texture.dict()).read() != 0 {
        llink::remove(texture.in_dictionary());
    }
    let r = word(texture.raster()).read();
    if r != 0 {
        rw_raster_destroy(p8(r));
        texture.raster().clear();
    }
    texture.ref_count().write(texture.ref_count().read().wrapping_sub(1));
    rw_memory_free(p8(word(texture_globals().texture_free_list()).read()), t);
    1
}

/// The body of `RwTextureSetName` / `RwTextureSetMaskName` on one of the texture's 32-byte names.
fn set_name_at(t: GPtr<u8>, name: GPtr<u8>, field: Field<[u8; 32]>) -> GPtr<u8> {
    rw_strncpy(field.ptr(), name, 0x20);
    if rw_strlen(name) >= 0x20 {
        let c = name.byte_add(0x1F).cast::<i8>().read() as i32;
        rw_error_with(rw_error5(E_RW_TRUNCATED, name.addr() as u32, 0x20, 0x1F, c));
        Field::<u8>::at(field.ptr().byte_add(0x1F)).write(0);
    }
    t
}

/// `RwTextureSetName(texture, name)` (0x7F38A0): `rwstrncpy(name, 32)`; a name of 32+ chars raises
/// E_RW_TRUNCATED (name, 0x20, 0x1F, `(signed char)name[0x1F]`) and terminates at [0x1F].
#[hook(addr = 0x7F38A0, conv = cdecl, name = "RwTextureSetName", expect = "83 EC 08 8B 0D 24 7B C9 00")]
pub fn rw_texture_set_name(t: GPtr<u8>, name: GPtr<u8>) -> GPtr<u8> {
    set_name_at(t, name, RwTexture::from(t).name())
}

/// `RwTextureSetMaskName(texture, mask)` (0x7F3910): as `RwTextureSetName` on +0x30.
#[hook(addr = 0x7F3910, conv = cdecl, name = "RwTextureSetMaskName", expect = "83 EC 08 8B 0D 24 7B C9 00")]
pub fn rw_texture_set_mask_name(t: GPtr<u8>, mask: GPtr<u8>) -> GPtr<u8> {
    set_name_at(t, mask, RwTexture::from(t).mask())
}

/// Unlinks `t` from its dictionary if it has one, sets `t->dict = d` and inserts at the head.
fn add_texture(d: GPtr<u8>, t: GPtr<u8>) {
    let texture = RwTexture::from(t);
    if word(texture.dict()).read() != 0 {
        llink::remove(texture.in_dictionary());
    }
    word(texture.dict()).write(d.addr() as u32);
    llink::add_head(RwTexDictionary::from(d).textures_in_dict(), texture.in_dictionary());
}

/// `RwTexDictionaryAddTexture(dict, texture)` (0x7F3980): no duplicate check. Returns texture.
#[hook(addr = 0x7F3980, conv = cdecl, name = "RwTexDictionaryAddTexture", expect = "8B 44 24 08 8B 48 04")]
pub fn rw_tex_dictionary_add_texture(d: GPtr<u8>, t: GPtr<u8>) -> GPtr<u8> {
    add_texture(d, t);
    t
}

/// `RwTexDictionaryRemoveTexture(texture)` (0x7F39C0): clears dict and unlinks when set. Returns texture.
#[hook(addr = 0x7F39C0, conv = cdecl, name = "RwTexDictionaryRemoveTexture", expect = "8B 44 24 04 8B 48 04")]
pub fn rw_tex_dictionary_remove_texture(t: GPtr<u8>) -> GPtr<u8> {
    let texture = RwTexture::from(t);
    if word(texture.dict()).read() != 0 {
        texture.dict().clear();
        llink::remove(texture.in_dictionary());
    }
    t
}

/// The case-insensitive compare of `RwTexDictionaryFindNamedTexture`: signed chars, only 'a'..'z'
/// folded (+0xE0), up to the first NUL of either; equal when the final raw bytes are equal.
fn names_match(a: GPtr<u8>, b: GPtr<u8>) -> bool {
    let (mut i, mut j) = (a, b);
    let mut cl = i.read() as i8;
    if cl != 0 {
        loop {
            let mut dl = j.read() as i8;
            if dl == 0 {
                break;
            }
            if (0x61..=0x7A).contains(&cl) {
                cl = cl.wrapping_add(-0x20);
            }
            if (0x61..=0x7A).contains(&dl) {
                dl = dl.wrapping_add(-0x20);
            }
            if cl != dl {
                return false;
            }
            cl = i.byte_add(1).read() as i8;
            i = i.byte_add(1);
            j = j.byte_add(1);
            if cl == 0 {
                break;
            }
        }
    }
    i.read() == j.read()
}

/// `RwTexDictionaryFindNamedTexture(dict, name)` (0x7F39F0): the first texture from the head whose
/// name matches case-insensitively (no length limit), else NULL.
#[hook(addr = 0x7F39F0, conv = cdecl, name = "RwTexDictionaryFindNamedTexture", expect = "8B 44 24 04 53")]
pub fn rw_tex_dictionary_find_named_texture(d: GPtr<u8>, name: GPtr<u8>) -> GPtr<u8> {
    let head = RwTexDictionary::from(d).textures_in_dict().ptr();
    let mut l = llink::next(head);
    while l != head {
        let t = texture_of_link(l);
        // `t->name == NULL` is tested by the original (dead for any real texture)
        if a32(t.name().ptr()) != 0 && names_match(t.name().ptr(), name) {
            return t.ptr();
        }
        l = llink::next(l);
    }
    GPtr::NULL
}

/// `RwTexDictionarySetCurrent(dict)` (0x7F3A70). Returns dict.
#[hook(addr = 0x7F3A70, conv = cdecl, name = "RwTexDictionarySetCurrent", expect = "8B 0D 24 7B C9 00")]
pub fn rw_tex_dictionary_set_current(d: GPtr<u8>) -> GPtr<u8> {
    word(texture_globals().current_tex_dict()).write(d.addr() as u32);
    d
}

/// `RwTexDictionaryGetCurrent()` (0x7F3A90).
#[hook(addr = 0x7F3A90, conv = cdecl, name = "RwTexDictionaryGetCurrent", expect = "A1 24 7B C9 00")]
pub fn rw_tex_dictionary_get_current() -> GPtr<u8> {
    p8(word(texture_globals().current_tex_dict()).read())
}

/// `RwTextureRead(name, mask)` (0x7F3AC0): `findCB(name)` hit -> refCount++ and return it (not moved
/// into the current dictionary). Else `readCB(name, mask)`; NULL -> error 0x16 (name, mask or
/// "(null)"), NULL. A read texture goes into the current dictionary when there is one.
#[hook(addr = 0x7F3AC0, conv = cdecl, name = "RwTextureRead", expect = "A1 24 7B C9 00")]
pub fn rw_texture_read(name: GPtr<u8>, mask: GPtr<u8>) -> GPtr<u8> {
    let t = call_find_cb(texture_globals().find_callback().read(), name);
    if !t.is_null() {
        RwTexture::from(t).ref_count().write(RwTexture::from(t).ref_count().read().wrapping_add(1));
        return t;
    }
    let t = call_read_cb(texture_globals().read_callback().read(), name, mask);
    if t.is_null() {
        let m = if mask.is_null() {
            a32(STR_NULL.ptr().cast())
        } else {
            mask.addr() as u32
        };
        rw_error_with(rw_error3(E_READ_FAILED, name.addr() as u32, m));
        return GPtr::NULL;
    }
    let cur = p8(word(texture_globals().current_tex_dict()).read());
    if !cur.is_null() {
        add_texture(cur, t);
    }
    t
}

/// `RwTextureRegisterPlugin(size, id, ctor, dtor, copy)` (0x7F3BB0).
#[hook(addr = 0x7F3BB0, conv = cdecl, name = "RwTextureRegisterPlugin", expect = "8B 44 24 14 8B 4C 24 10")]
pub fn rw_texture_register_plugin(size: i32, id: u32, ctor: u32, dtor: u32, copy: u32) -> i32 {
    plugin_add(TEXTURE_REGISTRY.ptr().cast(), size, id, ctor, dtor, copy)
}

/// `RwTextureGetPluginOffset(id)` (0x7F3BE0).
#[hook(addr = 0x7F3BE0, conv = cdecl, name = "RwTextureGetPluginOffset", expect = "8B 44 24 04 50")]
pub fn rw_texture_get_plugin_offset(id: u32) -> i32 {
    plugin_get_offset(TEXTURE_REGISTRY.ptr().cast(), id)
}

/// `RwTexDictionaryRegisterPlugin(size, id, ctor, dtor, copy)` (0x7F3C10).
#[hook(addr = 0x7F3C10, conv = cdecl, name = "RwTexDictionaryRegisterPlugin", expect = "8B 44 24 14 8B 4C 24 10")]
pub fn rw_tex_dictionary_register_plugin(size: i32, id: u32, ctor: u32, dtor: u32, copy: u32) -> i32 {
    plugin_add(DICT_REGISTRY.ptr().cast(), size, id, ctor, dtor, copy)
}

/// `cb_TEXTUREMODULE_RwEngine_Open(instance, offset, size)` (0x7F3EA0): the texture freelist (entry
/// size from the registry, hint 0x40006), the dictionary freelist (hint 0x40408; failure destroys the
/// texture freelist), the empty dictionary list, the instance count, the default dictionary
/// (`[0xC97B78]` and current; failure destroys both freelists, dictionaries first), then the default
/// state and callbacks. Returns instance, or NULL on failure.
#[hook(addr = 0x7F3EA0, conv = cdecl, name = "cb_TEXTUREMODULE_RwEngine_Open", expect = "8B 44 24 08 8B 0D 00 24 8E 00")]
pub fn texture_module_open(instance: GPtr<u8>, offset: u32, _size: u32) -> GPtr<u8> {
    let prealloc = TEXTURE_FL_PREALLOC.get();
    let per_block = TEXTURE_FL_PER_BLOCK.get();
    TEXTURE_MODULE.set(offset);
    let size = TEXTURE_REGISTRY.place::<RwPluginRegistry>().size_of_struct().read() as u32;
    let fl = rw_free_list_create_and_preallocate(
        size,
        per_block,
        4,
        prealloc,
        TEXTURE_FL_STATIC.ptr().cast(),
        0x40006,
    );
    word(texture_globals().texture_free_list()).write(fl.addr() as u32);
    if word(texture_globals().texture_free_list()).read() == 0 {
        return GPtr::NULL;
    }
    let prealloc = DICT_FL_PREALLOC.get();
    let per_block = DICT_FL_PER_BLOCK.get();
    let size = DICT_REGISTRY.place::<RwPluginRegistry>().size_of_struct().read() as u32;
    let fl =
        rw_free_list_create_and_preallocate(size, per_block, 4, prealloc, DICT_FL_STATIC.ptr().cast(), 0x40408);
    word(texture_globals().tex_dict_free_list()).write(fl.addr() as u32);
    let m = texture_globals();
    if word(m.tex_dict_free_list()).read() == 0 {
        rw_free_list_destroy(p8(word(m.texture_free_list()).read()));
        texture_globals().texture_free_list().clear();
        return GPtr::NULL;
    }
    word(m.tex_dict_list().link().next()).write(a32(m.ptr()));
    let m = texture_globals();
    word(m.tex_dict_list().link().prev()).write(a32(m.ptr()));
    TEXTURE_INSTANCES.set(TEXTURE_INSTANCES.get().wrapping_add(1));
    let d = rw_tex_dictionary_create_call();
    DEFAULT_DICTIONARY.set(a32(d));
    word(texture_globals().current_tex_dict()).write(d.addr() as u32);
    if word(texture_globals().current_tex_dict()).read() == 0 {
        rw_free_list_destroy(p8(word(texture_globals().tex_dict_free_list()).read()));
        texture_globals().tex_dict_free_list().clear();
        rw_free_list_destroy(p8(word(texture_globals().texture_free_list()).read()));
        texture_globals().texture_free_list().clear();
        return GPtr::NULL;
    }
    let m = texture_globals();
    m.mipmapping().write(0);
    m.auto_mipmapping().write(0);
    m.find_callback().write(DEFAULT_FIND_CB);
    m.read_callback().write(DEFAULT_READ_CB);
    m.mipmap_generate_callback().write(DEFAULT_MIPMAP_GENERATE_CB);
    m.mipmap_name_callback().write(DEFAULT_MIPMAP_NAME_CB);
    m.scratch().clear();
    m.scratch_size().write(0);
    instance
}

/// `RwTextureRegisterPluginStream(id, read, write, getSize)` (0x804550).
#[hook(addr = 0x804550, conv = cdecl, name = "RwTextureRegisterPluginStream", expect = "8B 44 24 10 8B 4C 24 0C")]
pub fn rw_texture_register_plugin_stream(id: u32, read: u32, write: u32, get_size: u32) -> i32 {
    plugin_add_stream(TEXTURE_REGISTRY.ptr().cast(), id, read, write, get_size)
}

/// The 0x110-byte local frame of `RwTextureStreamRead` in the original's order, so that the unchecked
/// struct-chunk read (`length` bytes into `flags`) overwrites the same neighbours.
#[repr(C)]
struct StreamReadFrame {
    flags: u32,
    /// the `RwError.errorCode` slot of the version error
    err_code: u32,
    length: u32,
    version: u32,
    mask: [u8; 0x80],
    name: [u8; 0x80],
}

/// `RwTextureStreamRead(stream)` (0x8046E0): the struct chunk (version in [0x34000, 0x36003], else
/// E_RW_BADVERSION) gives the flags (addressV := addressU when 0), the mip state for the read (filter
/// modes 3..6 -> mipmapping on, auto unless bit 16), the name and mask strings, `RwTextureRead`
/// (NULL -> plugin chunks skipped), filterAddressing = `flags & 0xFFFF` for a fresh texture (refCount
/// 1), the mip state restored, then the plugin data chunks (failure -> NULL, texture leaked).
/// Original bug kept: `length` is not checked against 4 (the read overwrites the following locals; past
/// the 0x110-byte frame the original corrupts its saved registers, the port its own stack).
#[hook(addr = 0x8046E0, conv = cdecl, name = "RwTextureStreamRead", expect = "81 EC 10 01 00 00")]
pub fn rw_texture_stream_read(s: GPtr<u8>) -> GPtr<u8> {
    let mut f = StreamReadFrame {
        flags: 0,
        err_code: 0,
        length: 0,
        version: 0,
        mask: [0; 0x80],
        name: [0; 0x80],
    };
    let fp: GPtr<u8> = GPtr::from_raw(&mut f).cast();
    let flags_p = fp;
    let length_p = fp.byte_add(8).cast::<u32>();
    let version_p = fp.byte_add(0xC).cast::<u32>();
    let mask_p = fp.byte_add(0x10);
    let name_p = fp.byte_add(0x90);
    if rw_stream_find_chunk_call(s, 1, length_p, version_p) as u32 == 0 {
        return GPtr::NULL;
    }
    let v = version_p.read();
    if !(0x34000..=0x36003).contains(&v) {
        error1(E_RW_BADVERSION);
        return GPtr::NULL;
    }
    flags_p.cast::<u32>().write(0);
    let n = rw_stream_read_call(s, flags_p, length_p.read());
    if n != length_p.read() {
        return GPtr::NULL;
    }
    let mut flags = flags_p.cast::<u32>().read();
    let filter = flags & 0xFF;
    if flags & 0xF000 == 0 {
        flags |= (flags & 0xF00) << 4;
        flags_p.cast::<u32>().write(flags);
    }
    let b2 = flags_p.byte_add(2).read();
    let old_mip = get_mipmapping_call();
    let old_auto = get_auto_mipmapping_call();
    if matches!(filter, 3..=6) {
        set_mipmapping_call(1);
        set_auto_mipmapping_call(if b2 & 1 != 0 { 0 } else { 1 });
    } else {
        set_mipmapping_call(0);
        set_auto_mipmapping_call(0);
    }
    if string_find_and_read_call(name_p, s).is_null() || string_find_and_read_call(mask_p, s).is_null() {
        set_mipmapping_call(old_mip);
        set_auto_mipmapping_call(old_auto);
        return GPtr::NULL;
    }
    let t = rw_texture_read_call(name_p, mask_p);
    if t.is_null() {
        plugin_skip_data_chunks(TEXTURE_REGISTRY.ptr().cast(), s);
        set_mipmapping_call(old_mip);
        set_auto_mipmapping_call(old_auto);
        return GPtr::NULL;
    }
    if RwTexture::from(t).ref_count().read() == 1 {
        RwTexture::from(t).filter_addressing().write(flags_p.cast::<u32>().read() & 0xFFFF);
    }
    set_mipmapping_call(old_mip);
    set_auto_mipmapping_call(old_auto);
    if plugin_read_data_chunks(TEXTURE_REGISTRY.ptr().cast(), s, t).is_null() {
        GPtr::NULL
    } else {
        t
    }
}

/// `cb_TEXTUREMODULE_RwEngine_Close(instance, offset, size)` (0x7F3D00): frees the scratch buffer (+0x24, its
/// word +0x28 cleared); when both freelists exist and the default dictionary is still in the module's ring, it
/// stops being current (+0x10), its textures are destroyed (until one refuses), its plugins deinitialised and it
/// is unlinked and freed; then both freelists are destroyed and the instance count drops. Returns `instance`.
#[hook(addr = 0x7F3D00, conv = cdecl, name = "cb_TEXTUREMODULE_RwEngine_Close", expect = "8B 15 24 7B C9 00 A1 4C 7B C9 00 55",
       unverified = "frontier2-rw2", route = "L2", hazards = "heap-writes")]
pub fn texture_module_close(instance: u32, _offset: u32, _size: u32) -> u32 {
    let scratch = p8(word(texture_globals().scratch()).read());
    if !scratch.is_null() {
        crate::common::rw_free(scratch);
        texture_globals().scratch().clear();
        texture_globals().scratch_size().write(0);
    }
    let m = texture_globals();
    if word(m.texture_free_list()).read() != 0 && word(m.tex_dict_free_list()).read() != 0 {
        let def = p8(DEFAULT_DICTIONARY.get());
        let mut l = p8(word(m.tex_dict_list().link().next()).read());
        while l != m.ptr() && dict_of_link(l).ptr() != def {
            l = llink::next(l);
        }
        if l != m.ptr() {
            if word(m.current_tex_dict()).read() == def.addr() as u32 {
                m.current_tex_dict().clear();
            }
            let head = RwTexDictionary::from(def).textures_in_dict().ptr();
            let mut t = p8(word(RwTexDictionary::from(def).textures_in_dict().link().next()).read());
            while t != head {
                let next = llink::next(t);
                if rw_texture_destroy(texture_of_link(t).ptr()) == 0 {
                    break;
                }
                t = next;
            }
            plugin_deinit_object(DICT_REGISTRY.ptr().cast(), def);
            llink::remove(RwTexDictionary::from(def).in_instance());
            rw_memory_free(p8(word(texture_globals().tex_dict_free_list()).read()), def);
            DEFAULT_DICTIONARY.set(0);
        }
    }
    for free_list in [RwTextureGlobals::texture_free_list, RwTextureGlobals::tex_dict_free_list] {
        let fl = p8(word(free_list(texture_globals())).read());
        if !fl.is_null() {
            rw_free_list_destroy(fl);
            free_list(texture_globals()).clear();
        }
    }
    TEXTURE_INSTANCES.set(TEXTURE_INSTANCES.get().wrapping_sub(1));
    instance
}

/// `RwTextureGenerateMipmapName`-style default callback (0x7F4080, cdecl `(name, mask, level)`): the suffix `"m"`
/// plus the level's character (table 0x8846D8, levels 1..15) is appended (`RwGlobals` +0x100, `strcat`) to the
/// name and to a non-empty mask name; levels without a character change nothing. Returns 1.
#[hook(addr = 0x7F4080, conv = cdecl, name = "FUN_007f4080", expect = "51 8B 44 24 10 C6 44 24 00 6D",
       unverified = "frontier2-rw2", route = "L2", hazards = "heap-writes")]
pub fn default_mipmap_name(name: GPtr<u8>, mask: GPtr<u8>, level: u32) -> u32 {
    let l = level as u8;
    let c = if l > 0 && l < 0x10 { MIPMAP_LEVEL_CHARS.place::<Array<Field<u8>, 16>>().at(l as usize).read() } else { 0 };
    let mut suffix = [b'm', c, 0, 0];
    if c != 0 {
        let sp: GPtr<u8> = GPtr::from_raw(suffix.as_mut_ptr());
        rw_strcat(name, sp);
        if !mask.is_null() && mask.read() != 0 {
            rw_strcat(mask, sp);
        }
    }
    1
}

/// The default mipmap generation callback (0x7F5140, cdecl `(raster, image)`): the 32-bit base image (created
/// from the raster, converted from `image`, or `image` itself), one resampled image per further raster level,
/// palettised together (4 or 8 bits) for palettised rasters or else gamma-corrected, then written into each
/// level and destroyed (except `image`). The raster's private flag 0x10 is cleared meanwhile and restored. Returns
/// the raster, or null (images already made are then leaked as by the original, except on a failed resample).
#[hook(addr = 0x7F5140, conv = cdecl, name = "FUN_007f5140", expect = "81 EC 40 04 00 00 53 8B 9C 24 4C 04 00 00",
       unverified = "frontier2-rw2", route = "L2", hazards = "heap-writes")]
pub fn default_mipmap_generate(r: GPtr<u8>, image: GPtr<u8>) -> GPtr<u8> {
    use crate::image::{rw_image_allocate_pixels, rw_image_copy_port, rw_image_create, rw_image_create_resample_port,
        rw_image_destroy, rw_image_gamma_correct, rw_image_set_from_raster, rw_raster_set_from_image};
    let (w, h) = (RwRaster::from(r).width().read(), RwRaster::from(r).height().read());
    let base = if !image.is_null() && RwImage::from(image).depth().read() == 32 {
        image
    } else {
        let img = rw_image_create(w, h, 32);
        if img.is_null() || rw_image_allocate_pixels(img).is_null() {
            return GPtr::NULL;
        }
        if image.is_null() {
            rw_image_set_from_raster(img, r);
        } else {
            rw_image_copy_port(img, image);
        }
        img
    };
    let flags = RwRaster::from(r).format().read();
    let private = flags & 0x10;
    RwRaster::from(r).format().write(flags & !private);
    let restore = || RwRaster::from(r).format().write(RwRaster::from(r).format().read() | private);
    let n = crate::raster::rw_raster_get_num_levels(r);
    let mut imgs = [0u32; 0x10];
    imgs[0] = base.addr() as u32;
    let mut i = 1;
    while i < n {
        imgs[i as usize] = 0;
        if crate::bindings::rw_raster_lock(r, i as u32, 2) != 0 {
            let img = rw_image_create_resample_port(p8(imgs[i as usize - 1]), RwRaster::from(r).width().read(), RwRaster::from(r).height().read());
            imgs[i as usize] = img.addr() as u32;
            crate::bindings::rw_raster_unlock(r);
        }
        if imgs[i as usize] == 0 {
            for k in (0..i).rev() {
                if imgs[k as usize] != image.addr() as u32 {
                    rw_image_destroy(p8(imgs[k as usize]));
                }
            }
            restore();
            return GPtr::NULL;
        }
        i += 1;
    }
    let f = RwRaster::from(r).format().read();
    if f & 0x60 != 0 {
        let mut palette = [0u8; 0x400];
        let bits = if f & 0x40 != 0 { 4 } else { 8 };
        let ok = crate::image2::images_make_shared_palette(GPtr::from_raw(palette.as_mut_ptr()), image.addr() as u32,
            GPtr::from_raw(imgs.as_mut_ptr()), n, bits);
        if ok == 0 && n > 0 {
            if imgs[0] != image.addr() as u32 {
                rw_image_destroy(p8(imgs[0]));
            }
            restore();
            return GPtr::NULL;
        }
        rw_image_gamma_correct(p8(imgs[0]));
    } else {
        for k in 0..n.max(0) {
            rw_image_gamma_correct(p8(imgs[k as usize]));
        }
    }
    for k in 0..n.max(0) {
        if crate::bindings::rw_raster_lock(r, k as u32, 5) != 0 {
            rw_raster_set_from_image(r, p8(imgs[k as usize]));
            crate::bindings::rw_raster_unlock(r);
        }
        if imgs[k as usize] != image.addr() as u32 {
            rw_image_destroy(p8(imgs[k as usize]));
        }
    }
    restore();
    r
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_DEFAULT_MIPMAP_NAME,
    HOOK_DEFAULT_MIPMAP_GENERATE,
    HOOK_TEXTURE_MODULE_CLOSE,
    HOOK_RW_TEXTURE_SET_FIND_CALLBACK,
    HOOK_RW_TEXTURE_GET_FIND_CALLBACK,
    HOOK_RW_TEXTURE_SET_READ_CALLBACK,
    HOOK_RW_TEXTURE_GET_READ_CALLBACK,
    HOOK_RW_TEXTURE_SET_MIPMAPPING,
    HOOK_RW_TEXTURE_GET_MIPMAPPING,
    HOOK_RW_TEXTURE_SET_AUTO_MIPMAPPING,
    HOOK_RW_TEXTURE_GET_AUTO_MIPMAPPING,
    HOOK_RW_TEXTURE_SET_AUTO_MIPMAP_STATE,
    HOOK_RW_TEXTURE_GET_AUTO_MIPMAP_STATE,
    HOOK_RW_TEXTURE_SET_RASTER,
    HOOK_RW_TEX_DICTIONARY_CREATE,
    HOOK_RW_TEX_DICTIONARY_DESTROY,
    HOOK_RW_TEX_DICTIONARY_FOR_ALL_TEXTURES,
    HOOK_RW_TEX_DICTIONARY_FOR_ALL_TEX_DICTIONARIES,
    HOOK_RW_TEXTURE_CREATE,
    HOOK_RW_TEXTURE_DESTROY,
    HOOK_RW_TEXTURE_SET_NAME,
    HOOK_RW_TEXTURE_SET_MASK_NAME,
    HOOK_RW_TEX_DICTIONARY_ADD_TEXTURE,
    HOOK_RW_TEX_DICTIONARY_REMOVE_TEXTURE,
    HOOK_RW_TEX_DICTIONARY_FIND_NAMED_TEXTURE,
    HOOK_RW_TEX_DICTIONARY_SET_CURRENT,
    HOOK_RW_TEX_DICTIONARY_GET_CURRENT,
    HOOK_RW_TEXTURE_READ,
    HOOK_RW_TEXTURE_REGISTER_PLUGIN,
    HOOK_RW_TEXTURE_GET_PLUGIN_OFFSET,
    HOOK_RW_TEX_DICTIONARY_REGISTER_PLUGIN,
    HOOK_TEXTURE_MODULE_OPEN,
    HOOK_RW_TEXTURE_REGISTER_PLUGIN_STREAM,
    HOOK_RW_TEXTURE_STREAM_READ,
];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = TEXTURE_GLOBALS;
