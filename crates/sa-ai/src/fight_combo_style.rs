//! `CTaskSimpleFight`'s combo chooser 0x61C7F0, ported from the 1.0 US bytes (not in gta-reversed). Unverified
//! (docs/verify/HOWTO.md).

use sa_anim::manager::assoc_group;
use sa_anim::views::AnimBlock;
use sa_core::abi::HookReg;
use sa_core::bindings::get_weapon_info;
use sa_core::hook;
use sa_core::mem::GPtr;
use sa_world::views::{Ped, WeaponInfo};

use sa_anim::bindings::{anim_add_block_ref, get_animation_block};
use sa_stream::bindings::{anim_remove_block_ref, streaming_request_model};
use sa_world::bindings::anim_get_anim_block_name;

use crate::be_hit::melee_combos;
use crate::views::{MeleeFlags, TaskSimpleFight};

const ANIM_GROUP_NONE: u32 = 0x21;
const MELEE_COMBO_UNARMED_1: u8 = 4;
const FIGHT_COMMAND_NONE: i8 = 0;
const FIGHT_COMMAND_ATTACK_2: i8 = 2;
const FIGHT_COMMAND_ATTACK_FIRST: i8 = 11;
const FIGHT_COMMAND_ATTACK_OWN_STYLE: i8 = 12;
const FIGHT_COMMAND_ATTACK_LAST: i8 = 14;
const WEAPON_SKILL_STD: u8 = 1;
/// The streaming model index of anim block 0 (`RESOURCE_ID_IFP`).
const IFP_MODEL_FIRST: i32 = 0x63E7;
const STREAMING_KEEP_IN_MEMORY: i32 = 8;

/// The animation block of `group`: the group's block, else the block named after the group.
pub(crate) fn group_block(group: u32) -> AnimBlock {
    match assoc_group(group as i32).anim_block().read() {
        Some(block) => block,
        None => get_animation_block(GPtr::from_addr(anim_get_anim_block_name(group).addr() as u32 as usize)).into(),
    }
}

#[hook]
impl TaskSimpleFight {
    /// A negative command only references the current combo group's block when it is loaded. Commands other
    /// than none, 2 and the attacks give 0. Otherwise the combo is the current weapon's base combo, or the
    /// ped's own fighting style for command 12 and for the unarmed combo with command none / 2; a combo that
    /// cannot start a fight from none falls back to the unarmed one. A new combo group drops the old block's
    /// reference; the group's block is then referenced when loaded (the combo) or requested (the unarmed
    /// combo, an attack command reset to the first).
    #[hook(addr = 0x61C7F0, conv = thiscall, name = "FUN_0061c7f0", expect = "53 8A 5C 24 0C 84 DB 57",
           route = "L2", hazards = "ax-al-return", recs = "grove-walk",
           note = "AL result; the original leaves EAX's upper bytes from the weapon-info pointer or the callee")]
    pub fn choose_combo(self, ped: Ped, command: u32) -> u8 {
        let command = command as u8 as i8;
        if command < 0 {
            let group = self.required_anim_group().read();
            if group != ANIM_GROUP_NONE && !self.anims_referenced().read() {
                let block = group_block(group);
                if block.is_loaded().read() {
                    anim_add_block_ref(block.index());
                    self.anims_referenced().write(true);
                }
            }
            return 0;
        }
        let attacks = FIGHT_COMMAND_ATTACK_FIRST..=FIGHT_COMMAND_ATTACK_LAST;
        if !(command == FIGHT_COMMAND_ATTACK_2 || command == FIGHT_COMMAND_NONE || attacks.contains(&command)) {
            return 0;
        }
        let slot = ped.active_weapon_slot().read();
        let weapon_type = ped.weapons().at(slot as isize as usize).weapon_type().read();
        let info = WeaponInfo::from(get_weapon_info(weapon_type, WEAPON_SKILL_STD));
        let mut combo_set = info.base_combo().read();
        if command == FIGHT_COMMAND_ATTACK_OWN_STYLE
            || (combo_set == MELEE_COMBO_UNARMED_1 && (command == FIGHT_COMMAND_ATTACK_2 || command == FIGHT_COMMAND_NONE))
        {
            combo_set = ped.fighting_style().read();
        }
        let combo = melee_combos().at((i32::from(combo_set as i8) - i32::from(MELEE_COMBO_UNARMED_1)) as isize as usize);
        if command == FIGHT_COMMAND_NONE && !combo.flags().byte_intersects(MeleeFlags::UNKNOWN_BIT_10) {
            return MELEE_COMBO_UNARMED_1;
        }
        let combo_group = combo.anim_group().read();
        if combo_group == ANIM_GROUP_NONE {
            return combo_set;
        }
        let current = self.required_anim_group().read();
        if combo_group != current {
            if self.anims_referenced().read() {
                let block = assoc_group(current as i32).anim_block().get();
                anim_remove_block_ref(block.index() as u32);
                self.anims_referenced().write(false);
            }
            self.required_anim_group().write(combo.anim_group().read());
        } else if self.anims_referenced().read() {
            return combo_set;
        }
        let block = group_block(self.required_anim_group().read());
        let index = block.index();
        if block.is_loaded().read() {
            anim_add_block_ref(index);
            self.anims_referenced().write(true);
            return combo_set;
        }
        streaming_request_model(index + IFP_MODEL_FIRST, STREAMING_KEEP_IN_MEMORY);
        if attacks.contains(&(self.next_command().read() as i8)) {
            self.next_command().write(FIGHT_COMMAND_ATTACK_FIRST as u8);
        }
        MELEE_COMBO_UNARMED_1
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_TASK_SIMPLE_FIGHT_CHOOSE_COMBO];
