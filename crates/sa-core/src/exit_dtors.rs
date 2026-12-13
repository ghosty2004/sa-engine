//! Exit-time destructors of static arrays and pools (registered with `atexit` by their initialisers). Natively
//! `atexit` only records, so these run under the original exe alone; ported so that nothing it reaches stays
//! original.

use crate::bindings::{crt_free_8214bd as free, eh_vector_dtor};
use crate::field::{rd, wr};
use crate::hook;
use crate::mem::GPtr;

crate::globals! {
    list GLOBALS;
}

/// `__dtor_CTempColModels__ms_colModelCutObj` (0x856040): 20 elements of 0x30 at 0x968A30, element destructor 0x40F700.
#[hook(addr = 0x856040, conv = cdecl, name = "__dtor_CTempColModels__ms_colModelCutObj", expect = "68 00 F7 40 00",
       unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
pub fn dtor_temp_col_models_cut_obj() {
    eh_vector_dtor(GPtr::from_addr(0x968A30), 0x30, 20, 0x40F700);
}

/// `__dtor_CTheScripts__ScriptSprites` (0x856170): 128 elements of 0x4 at 0xA94B68, element destructor 0x7281E0.
#[hook(addr = 0x856170, conv = cdecl, name = "__dtor_CTheScripts__ScriptSprites", expect = "68 E0 81 72 00",
       unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
pub fn dtor_script_sprites() {
    eh_vector_dtor(GPtr::from_addr(0xA94B68), 0x4, 128, 0x7281E0);
}

/// `__dtor_CTheScripts__IntroTextLines` (0x856190): 96 elements of 0x44 at 0xA913E8, element destructor 0x463760.
#[hook(addr = 0x856190, conv = cdecl, name = "__dtor_CTheScripts__IntroTextLines", expect = "68 60 37 46 00",
       unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
pub fn dtor_intro_text_lines() {
    eh_vector_dtor(GPtr::from_addr(0xA913E8), 0x44, 96, 0x463760);
}

/// `__dtor_CTheScripts__IntroRectangles` (0x8561B0): 128 elements of 0x3C at 0xA92D68, element destructor 0x463780.
#[hook(addr = 0x8561B0, conv = cdecl, name = "__dtor_CTheScripts__IntroRectangles", expect = "68 80 37 46 00",
       unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
pub fn dtor_intro_rectangles() {
    eh_vector_dtor(GPtr::from_addr(0xA92D68), 0x3C, 128, 0x463780);
}

/// `__dtor_CInformFriendsEventQueue__ms_informFriendsEvents` (0x8561F0): 8 elements of 0xC at 0xA9AFB8, element destructor 0x4B2950.
#[hook(addr = 0x8561F0, conv = cdecl, name = "__dtor_CInformFriendsEventQueue__ms_informFriendsEvents", expect = "68 50 29 4B 00",
       unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
pub fn dtor_inform_friends_events() {
    eh_vector_dtor(GPtr::from_addr(0xA9AFB8), 0xC, 8, 0x4B2950);
}

/// `__dtor_CInformGroupEventQueue__ms_informGroupEvents` (0x856210): 8 elements of 0x10 at 0xA9B018, element destructor 0x4B29A0.
#[hook(addr = 0x856210, conv = cdecl, name = "__dtor_CInformGroupEventQueue__ms_informGroupEvents", expect = "68 A0 29 4B 00",
       unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
pub fn dtor_inform_group_events() {
    eh_vector_dtor(GPtr::from_addr(0xA9B018), 0x10, 8, 0x4B29A0);
}

/// `__dtor_FurnitureManager_c__g_subGroupStore` (0x856600): 128 elements of 0x1C at 0xBAD3F8, element destructor 0x590E70.
#[hook(addr = 0x856600, conv = cdecl, name = "__dtor_FurnitureManager_c__g_subGroupStore", expect = "68 70 0E 59 00",
       unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
pub fn dtor_furniture_sub_group_store() {
    eh_vector_dtor(GPtr::from_addr(0xBAD3F8), 0x1C, 128, 0x590E70);
}

/// `__dtor_g_bae1f8` (0x856620): 256 elements of 0x14 at 0xBAE1F8, element destructor 0x590ED0.
#[hook(addr = 0x856620, conv = cdecl, name = "__dtor_g_bae1f8", expect = "68 D0 0E 59 00",
       unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
pub fn dtor_g_bae1f8() {
    eh_vector_dtor(GPtr::from_addr(0xBAE1F8), 0x14, 256, 0x590ED0);
}

/// `__dtor_CPlantMgr__m_LocTrisTab` (0x856720): 256 elements of 0x54 at 0xC03A48, element destructor 0x5DB2C0.
#[hook(addr = 0x856720, conv = cdecl, name = "__dtor_CPlantMgr__m_LocTrisTab", expect = "68 C0 B2 5D 00",
       unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
pub fn dtor_plant_loc_tris() {
    eh_vector_dtor(GPtr::from_addr(0xC03A48), 0x54, 256, 0x5DB2C0);
}

/// `__dtor_CPlantMgr__m_ColEntCacheTab` (0x856740): 40 elements of 0x14 at 0xC08E48, element destructor 0x5DB2A0.
#[hook(addr = 0x856740, conv = cdecl, name = "__dtor_CPlantMgr__m_ColEntCacheTab", expect = "68 A0 B2 5D 00",
       unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
pub fn dtor_plant_col_ent_cache() {
    eh_vector_dtor(GPtr::from_addr(0xC08E48), 0x14, 40, 0x5DB2A0);
}

/// `__dtor_CPedGroups__ms_groups` (0x856860): 8 elements of 0x2D4 at 0xC09920, element destructor 0x5FC190.
#[hook(addr = 0x856860, conv = cdecl, name = "__dtor_CPedGroups__ms_groups", expect = "68 90 C1 5F 00",
       unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
pub fn dtor_ped_groups() {
    eh_vector_dtor(GPtr::from_addr(0xC09920), 0x2D4, 8, 0x5FC190);
}

/// `__dtor_CPedScriptedTaskRecord__ms_scriptedTasks` (0x8568B0): 128 elements of 0x14 at 0xC0B1E8, element destructor 0x6082E0.
#[hook(addr = 0x8568B0, conv = cdecl, name = "__dtor_CPedScriptedTaskRecord__ms_scriptedTasks", expect = "68 E0 82 60 00",
       unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
pub fn dtor_ped_scripted_tasks() {
    eh_vector_dtor(GPtr::from_addr(0xC0B1E8), 0x14, 128, 0x6082E0);
}

/// `__dtor_CScriptedBrainTaskStore__ms_entries` (0x856900): 48 elements of 0x10 at 0xC188F0, element destructor 0x62EC50.
#[hook(addr = 0x856900, conv = cdecl, name = "__dtor_CScriptedBrainTaskStore__ms_entries", expect = "68 50 EC 62 00",
       unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
pub fn dtor_scripted_brain_tasks() {
    eh_vector_dtor(GPtr::from_addr(0xC188F0), 0x10, 48, 0x62EC50);
}

/// `__dtor_CTaskSequences__ms_taskSequence` (0x856920): 64 elements of 0x40 at 0xC178F0, element destructor 0x6389F0.
#[hook(addr = 0x856920, conv = cdecl, name = "__dtor_CTaskSequences__ms_taskSequence", expect = "68 F0 89 63 00",
       unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
pub fn dtor_task_sequences() {
    eh_vector_dtor(GPtr::from_addr(0xC178F0), 0x40, 64, 0x6389F0);
}

/// `__dtor_CScripted2dEffects__ms_userLists` (0x856A90): 64 elements of 0x24 at 0xC3A200, element destructor 0x6F9E00.
#[hook(addr = 0x856A90, conv = cdecl, name = "__dtor_CScripted2dEffects__ms_userLists", expect = "68 00 9E 6F 00",
       unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
pub fn dtor_scripted_2d_effect_user_lists() {
    eh_vector_dtor(GPtr::from_addr(0xC3A200), 0x24, 64, 0x6F9E00);
}

/// `__dtor_CScripted2dEffects__ms_effectPairs` (0x856AB0): 64 elements of 0x94 at 0xC3BB00, element destructor 0x6F9E60.
#[hook(addr = 0x856AB0, conv = cdecl, name = "__dtor_CScripted2dEffects__ms_effectPairs", expect = "68 60 9E 6F 00",
       unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
pub fn dtor_scripted_2d_effect_pairs() {
    eh_vector_dtor(GPtr::from_addr(0xC3BB00), 0x94, 64, 0x6F9E60);
}

/// `__dtor_COctTree__ms_octTreePool` (0x8566A0): a pool with slots frees its storage when it owns it, then forgets it.
#[hook(addr = 0x8566A0, conv = cdecl, name = "__dtor_COctTree__ms_octTreePool", expect = "A1 EC 12 BC 00",
       unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
pub fn dtor_oct_tree_pool() {
    let pool = crate::pools::OCT_TREE_POOL.ptr();
    if rd::<i32>(pool, 8) <= 0 {
        return;
    }
    if rd::<u8>(pool, 0x10) != 0 {
        free(rd::<GPtr<u8>>(pool, 0));
        free(rd::<GPtr<u8>>(pool, 4));
    }
    for offset in [0, 4, 8, 0xC] {
        wr::<u32>(pool, offset, 0);
    }
}

/// `__dtor_g_c09860` (0x856780): frees the array at 0xC09860 and clears it with its two counters.
#[hook(addr = 0x856780, conv = cdecl, name = "__dtor_g_c09860", expect = "A1 60 98 C0 00",
       unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
pub fn dtor_g_c09860() {
    let array = GPtr::<u8>::from_addr(0xC09860);
    let data = rd::<GPtr<u8>>(array, 0);
    if !data.is_null() {
        free(data);
    }
    for offset in [0, 4, 8] {
        wr::<u32>(array, offset, 0);
    }
}

/// The `CScripted2dEffects` effect pair's destructor (0x6F9E60, thiscall): its four 0x24-byte entries at +4, element
/// destructor 0x6F9E30.
#[hook(addr = 0x6F9E60, conv = thiscall, name = "(missed by ghidra: data-code-immediate)", expect = "68 30 9E 6F 00",
       unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
pub fn scripted_2d_effect_pair_dtor(this: GPtr<u8>) {
    eh_vector_dtor(this.byte_add(4), 0x24, 4, 0x6F9E30);
}

/// This module's hooks.
pub const HOOKS: &[crate::abi::HookReg] = &[
    HOOK_DTOR_TEMP_COL_MODELS_CUT_OBJ,
    HOOK_DTOR_SCRIPT_SPRITES,
    HOOK_DTOR_INTRO_TEXT_LINES,
    HOOK_DTOR_INTRO_RECTANGLES,
    HOOK_DTOR_INFORM_FRIENDS_EVENTS,
    HOOK_DTOR_INFORM_GROUP_EVENTS,
    HOOK_DTOR_FURNITURE_SUB_GROUP_STORE,
    HOOK_DTOR_G_BAE1F8,
    HOOK_DTOR_PLANT_LOC_TRIS,
    HOOK_DTOR_PLANT_COL_ENT_CACHE,
    HOOK_DTOR_PED_GROUPS,
    HOOK_DTOR_PED_SCRIPTED_TASKS,
    HOOK_DTOR_SCRIPTED_BRAIN_TASKS,
    HOOK_DTOR_TASK_SEQUENCES,
    HOOK_DTOR_SCRIPTED_2D_EFFECT_USER_LISTS,
    HOOK_DTOR_SCRIPTED_2D_EFFECT_PAIRS,
    HOOK_DTOR_OCT_TREE_POOL,
    HOOK_DTOR_G_C09860,
    HOOK_SCRIPTED_2D_EFFECT_PAIR_DTOR,
];
