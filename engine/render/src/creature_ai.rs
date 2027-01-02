//! - the low-resolution timer: (unless -1) less the time since, held at 0; = now
//! - the pending weapon draw unless the game is paused by combat (PlayDrawAnimation)
//! - UpdatePopUpBubble
//! - the player's creature with an anim base: the anim base's dispatch table
//! - in combat state 1 with the server creature alive and an inventory: the hands' items (slots 0x10, 0x20)
//! through (PowerItem on the client item)
//! - FadeObject: when it is done fading out, the creature leaves the AI list and the object array (CGameObjectArray::
//! Delete) and, when the array answers the image's "found" byte and gave the object, deletes itself (its dispatch table +0
//! with 1): nothing after touches it

use crate::creature_combat::{Bits3, Mem, peek_u8, peek_u16, peek3};
use crate::creature_model::x87_float_copy;
use crate::creature_state::{EXO_BASE, client_app, server_app};

/// The pause.
pub const PAUSE: u16 = 0x2710;
/// The fidgets.
pub const HEAD_TURN_LEFT: u16 = 0x2745;
pub const HEAD_TURN_RIGHT: u16 = 0x2746;
pub const SCRATCH_HEAD: u16 = 0x2747;
pub const BORED: u16 = 0x2748;
pub const PAUSE2: u16 = 0x27a3;
/// The CSWCCombatAttackData static AIUpdate hands AddFireForgetAnimation, its guard and its "zeroed" byte.
pub const ATTACK_DATA: u32 = 0x00a7_eb30;
pub const ATTACK_DATA_SIZE: u32 = 0x48;
pub const ATTACK_GUARD: u32 = 0x00a7_eb78;
pub const ATTACK_ZEROED: u32 = 0x00a7_eb2c;
/// The static's destructor _atexit registers.
pub const ATTACK_ATEXIT: u32 = 0x0098_5370;
pub const APPEARANCE_SWITCH: u32 = 0x00a1_0c08;
pub const HIGHLIGHT: u32 = 0x00a1_0734;
/// GetGameObject's and Delete's "found" byte.
pub const FOUND_BYTE: u32 = 0x0099_447f;
/// The static Z axis (0, 0, 1).
pub const UP: u32 = 0x00a7_d864;
const DEAD_ABOVE: f64 = 80.0;
const DEAD_BELOW: f64 = 65.0;
const TILT_ABOVE: f64 = 40.0;
/// The looping sound's distance.
pub const SOUND_DISTANCE: f32 = 1.5;
/// The two timers' periods.
pub const TIMER_15C: u32 = 6000;
pub const TIMER_160: u32 = 2000;

/// The calls AIUpdate makes out of itself (and the static's own).
#[allow(clippy::too_many_arguments)]
pub trait AiHost: Mem {
    // --- the timers
    /// CExoTimers::GetLowResolutionTimer on g_pExoBase +4.
    fn low_resolution_timer(&mut self, timers: u32) -> u32;
    /// (`(id)`) on the client app: the object's world timer.
    fn object_world_timer(&mut self, app: u32, id: u32) -> u32;
    /// GetWorldTime (`(&day, &ms)`): what it wrote.
    fn world_time(&mut self, timer: u32) -> (u32, u32);
    /// GetWorldTimer on the client app.
    fn world_timer(&mut self, app: u32) -> u32;
    /// CWorldTimer::SubtractWorldTimes (`(day, ms, day2, ms2, &days, &ms)`): what it wrote.
    fn subtract_world_times(&mut self, timer: u32, day: u32, ms: u32, day2: u32, ms2: u32) -> (u32, u32);

    // --- the client app
    /// CClientExoApp::GetPausedByCombat.
    fn paused_by_combat(&mut self, app: u32) -> u32;
    /// CClientExoApp::GetInGameGui.
    fn in_game_gui(&mut self, app: u32) -> u32;
    /// CClientExoApp::GetPlayerCreatureId.
    fn player_creature_id(&mut self, app: u32) -> u32;
    /// CClientExoApp::GetSWParty.
    fn party(&mut self, app: u32) -> u32;
    /// CSWParty::GetIndex (`(id)`).
    fn party_index(&mut self, party: u32, id: u32) -> u32;
    /// CClientExoApp::GetModule.
    fn module(&mut self, app: u32) -> u32;
    /// CClientExoApp::GetClientOptions.
    fn client_options(&mut self, app: u32) -> u32;
    /// GetClientAIMaster.
    fn client_ai_master(&mut self, app: u32) -> u32;
    /// GetGameObjectArray.
    fn game_object_array(&mut self, app: u32) -> u32;
    /// on the in-game GUI (`(id)`): the GUI's speaker or listener is `id`.
    fn gui_talker(&mut self, gui: u32, id: u32) -> u32;

    // --- the CRT and the static
    /// The CRT's rand.
    fn rand(&mut self) -> i32;
    /// CSWCCombatAttackData::CSWCCombatAttackData on the static.
    fn attack_data_ctor(&mut self, at: u32);
    /// _atexit of the static's destructor.
    fn atexit(&mut self, function: u32);
    /// Writes the engine global at `address` (a dword).
    fn set_global(&mut self, address: u32, value: u32);

    // --- the creature
    /// CSWCCreature::PlayDrawAnimation (`(id)`).
    fn play_draw_animation(&mut self, id: u32);
    fn add_fire_forget_animation(&mut self, id: u32, data: u32);
    fn update_pop_up_bubble(&mut self);
    /// CSWCCreature::IsDriveAnimationBlocked.
    fn drive_animation_blocked(&mut self) -> u32;
    /// : the frame of a creature the server moves.
    fn server_moved_frame(&mut self);
    /// CSWCCreature::AnimateFireAndForget.
    fn animate_fire_and_forget(&mut self);
    /// : the driven creature's walk, run or pause.
    fn drive_animation(&mut self);
    /// CSWCCreature::FollowAnimationUpdate.
    fn follow_animation_update(&mut self);
    fn move_creature_to_position(&mut self, position: Bits3);
    /// CSWCCreature::GetServerCreature.
    fn server_creature(&mut self) -> u32;
    /// on the server creature: its queue's head is the follow action (0x3d).
    fn following(&mut self, creature: u32) -> u32;
    /// The server creature's dispatch table (dead).
    fn server_dead(&mut self, creature: u32) -> u32;
    /// The server creature's dispatch table `(0)`: its hit points (a short).
    fn server_hit_points(&mut self, creature: u32) -> i16;
    fn is_object_corpse(&mut self, area: u32, id: u32) -> u32;
    /// (`(&out, &position)`) on the server app: the walkmesh's normal under the position.
    fn ground_normal(&mut self, app: u32, position: Bits3) -> Bits3;
    fn pitch(&mut self, v: Bits3) -> f32;
    /// on the anim base (`(&direction, &facing)`): its orientation from the facing, tilted to the direction.
    fn anim_base_tilt(&mut self, base: u32, direction: Bits3, facing: Bits3);
    fn combat_frame(&mut self);
    /// The creature's dispatch table.
    fn update_visual_effects(&mut self);
    /// void_return on the creature.
    fn void_return(&mut self);
    /// CSWInventory::GetItemInSlot (`(slot)`).
    fn item_in_slot(&mut self, inventory: u32, slot: u32) -> u32;
    /// on a server item (`(a, b, c)`): its client item powered.
    fn power_server_item(&mut self, item: u32, a: u32, b: u32, c: u32);
    /// CExoSoundSource::SetPosition (`(&position, distance)`).
    fn sound_set_position(&mut self, sound: u32, position: Bits3, distance: f32);
    /// CExoSoundSource::Set3D (`(on)`).
    fn sound_set_3d(&mut self, sound: u32, on: u32);
    /// CExoSoundSource::Play.
    fn sound_play(&mut self, sound: u32);
    /// CSWCCreature::ComputeWeaponOverlays (`(a, b)`).
    fn compute_weapon_overlays(&mut self, a: u32, b: u32);
    /// : the appearance put back.
    fn appearance_back(&mut self);
    /// CSWCCreature::ReAttachCamera.
    fn re_attach_camera(&mut self);
    /// CSWCObject::FadeObject (0x7f12d0): done fading out.
    fn fade_object(&mut self) -> u32;
    /// CClientAIList::RemoveObject (`(object)`) on the master's +4.
    fn ai_list_remove(&mut self, list: u32, object: u32);
    /// CGameObjectArray::Delete (`(id, &out)`): its byte answer and what it wrote to `out`.
    fn array_delete(&mut self, array: u32, id: u32) -> (u8, u32);
    /// The creature's dispatch table +0 (`(1)`): its deleting destructor. Nothing touches the creature after it.
    fn delete_self(&mut self, flag: u32);
    /// (`(on, value)`): the body's highlight.
    fn highlight(&mut self, on: u32, value: f32);
    /// The anim base's dispatch table.
    fn anim_base_d4(&mut self, base: u32);
    /// The anim base's dispatch table (`(player)`).
    fn anim_base_c4(&mut self, base: u32, player: u32);
    /// : the walk's sound.
    fn walk_sound(&mut self);
}

/// The byte of an exe global.
fn global_u8<H: Mem + ?Sized>(h: &H, address: u32) -> u8 {
    (h.global(address & !3) >> ((address & 3) * 8)) as u8
}

/// What AIUpdate ended with: the creature still there, or deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    Kept,
    Deleted,
}

/// The death gate's verdict and the tilt AIUpdate chose (for TSL_ANIM_DEBUG): `dead`, the Pitch it read (None when it
/// read none) and whether the anim base was tilted to the ground (else to the Z axis).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gate {
    pub dead: bool,
    pub pitch: Option<f32>,
    pub to_ground: bool,
}

/// CSWCCreature::AIUpdate: see the module's notes. Returns whether the creature deleted itself, and the
/// death gate.
pub fn ai_update<H: AiHost + ?Sized>(h: &mut H) -> (Ended, Option<Gate>) {
    let this = h.this();
    // The low-resolution timer.
    let timers = h.peek(h.global(EXO_BASE), 4);
    let now = h.low_resolution_timer(timers);
    if h.peek(this, 0x464) != u32::MAX {
        let since = now.wrapping_sub(h.peek(this, 0x468));
        let left = h.peek(this, 0x464).wrapping_sub(since);
        h.poke(this, 0x464, left);
        if (h.peek(this, 0x464) as i32) < 0 {
            h.poke(this, 0x464, 0);
        }
    }
    h.poke(this, 0x468, now);
    // The frame's world time.
    let app = client_app(h);
    let id = h.peek(this, 4);
    let timer = h.object_world_timer(app, id);
    let (day, ms) = h.world_time(timer);
    let world = h.world_timer(app);
    let (day2, ms2) = (h.peek(this, 0x3c), h.peek(this, 0x40));
    let (_, frame) = h.subtract_world_times(world, day, ms, day2, ms2);
    h.poke(this, 0x44, frame);
    if h.peek(this, 0xf0) != 0 {
        if h.peek(this, 0xf0) > h.peek(this, 0x44) {
            let left = h.peek(this, 0xf0).wrapping_sub(h.peek(this, 0x44));
            h.poke(this, 0xf0, left);
        } else {
            h.poke(this, 0xf0, 0);
        }
    }
    // The pending weapon draw.
    if peek_u16(h, this, 0x45c) != 0xffff {
        let app = client_app(h);
        if h.paused_by_combat(app) == 0 {
            let id = u32::from(peek_u16(h, this, 0x45c));
            h.play_draw_animation(id);
        }
    }
    // The fidget.
    if h.peek(this, 0x68) != 0 {
        if peek_u16(h, this, 0x48) == PAUSE {
            let elapsed = h.peek(this, 0x3a8).wrapping_add(h.peek(this, 0x44));
            h.poke(this, 0x3a8, elapsed);
            if h.peek(this, 0x3a8) >= h.peek(this, 0x3ac) {
                let app = client_app(h);
                let gui = h.in_game_gui(app);
                if h.peek(gui, 0xcc) == 0 {
                    fidget(h);
                }
            }
        } else {
            h.poke(this, 0x3a8, 0);
        }
    }
    h.update_pop_up_bubble();
    // The creature's frame.
    let app = client_app(h);
    let gui = h.in_game_gui(app);
    if h.peek(gui, 0xf00) == 0 && h.peek(this, 0x3c0) == 1 && h.drive_animation_blocked() == 0 {
        let app = client_app(h);
        let player = h.player_creature_id(app);
        let gui = h.in_game_gui(app);
        if h.gui_talker(gui, player) != 0 {
            h.server_moved_frame();
        } else {
            h.animate_fire_and_forget();
            h.drive_animation();
        }
    } else {
        if h.peek(this, 0x3bc) != 0 {
            let id = h.peek(this, 4);
            let app = client_app(h);
            let party = h.party(app);
            let index = h.party_index(party, id);
            if index == 1 || index == 2 {
                // The follow record's.
                let party = h.party(app);
                let _ = h.peek(party, 0x28u32.wrapping_add(index.wrapping_mul(0x88)));
            }
        }
        if h.peek(this, 0x3bc) == 0 {
            h.server_moved_frame();
        } else {
            let server = h.server_creature();
            if server == 0 || h.following(server) == 0 {
                h.server_moved_frame();
            } else {
                h.animate_fire_and_forget();
                h.follow_animation_update();
                let at = peek3(h, this, 0x1e4);
                h.move_creature_to_position(at);
            }
        }
    }
    // The player's creature's anim base.
    if h.peek(this, 4) != 0x7f00_0000 && h.peek(this, 0x68) != 0 {
        let id = h.peek(this, 4);
        let app = client_app(h);
        if id == h.player_creature_id(app) {
            let base = h.peek(this, 0x68);
            h.anim_base_d4(base);
        }
    }
    let gate = if h.peek(this, 0x50) == 0 { Some(death_gate(h)) } else { None };
    h.combat_frame();
    h.update_visual_effects();
    h.void_return();
    // The hands' items powered in combat state 1.
    if h.peek(this, 0x138) == 1 {
        let server = h.server_creature();
        if server != 0 && h.server_hit_points(server) > 0 {
            let inventory = h.peek(server, 0x1150);
            if inventory != 0 {
                let right = h.item_in_slot(inventory, 0x10);
                let left = h.item_in_slot(inventory, 0x20);
                if right != 0 {
                    h.power_server_item(right, 1, 0, 1);
                }
                if left != 0 {
                    h.power_server_item(left, 1, 0, 1);
                }
            }
        }
    }
    // The world time kept.
    let id = h.peek(this, 4);
    let app = client_app(h);
    let timer = h.object_world_timer(app, id);
    let (day, ms) = h.world_time(timer);
    h.poke(this, 0x3c, day);
    h.poke(this, 0x40, ms);
    // The looping sound, started once.
    if h.peek(this, 0x184) != 0 && h.peek(this, 0x188) == 0 {
        let at = peek3(h, this, 0x24);
        let sound = h.peek(this, 0x184);
        h.sound_set_position(sound, at, SOUND_DISTANCE);
        let sound = h.peek(this, 0x184);
        h.sound_set_3d(sound, 1);
        let sound = h.peek(this, 0x184);
        h.sound_play(sound);
        h.poke(this, 0x188, 1);
    }
    // The two timers.
    let left = h.peek(this, 0x15c).wrapping_sub(h.peek(this, 0x44));
    h.poke(this, 0x15c, left);
    if h.peek(this, 0x15c) as i32 <= 0 {
        h.poke(this, 0x15c, TIMER_15C);
        h.void_return();
    }
    let left = h.peek(this, 0x160).wrapping_sub(h.peek(this, 0x44));
    h.poke(this, 0x160, left);
    if h.peek(this, 0x160) as i32 <= 0 {
        h.poke(this, 0x160, TIMER_160);
        h.compute_weapon_overlays(1, 1);
    }
    // The appearance timer and the camera.
    if h.global(APPEARANCE_SWITCH) != 0 {
        let app = client_app(h);
        h.module(app);
        if h.peek(this, 0x328) != 0 {
            if h.peek(this, 0x328) == 1 {
                h.poke(this, 0x328, 0);
            }
            if h.peek(this, 0x328) > h.peek(this, 0x44) {
                let left = h.peek(this, 0x328).wrapping_sub(h.peek(this, 0x44));
                h.poke(this, 0x328, left);
            } else {
                h.appearance_back();
            }
        }
        h.re_attach_camera();
    }
    // The fade, and the creature deleting itself.
    if h.fade_object() != 0 {
        let app = client_app(h);
        let master = h.client_ai_master(app);
        h.ai_list_remove(master.wrapping_add(4), this);
        let id = h.peek(this, 4);
        let app = client_app(h);
        let array = h.game_object_array(app);
        let (answer, out) = h.array_delete(array, id);
        if answer == global_u8(h, FOUND_BYTE) && out != 0 {
            h.delete_self(1);
            return (Ended::Deleted, gate);
        }
    }
    h.void_return();
    // The highlight.
    let app = client_app(h);
    let on = (peek_u8(h, this, 0x90) == 1 && {
        let options = h.client_options(app);
        peek_u8(h, options, 0x79) == 2
    }) || {
        let options = h.client_options(app);
        peek_u8(h, options, 0x79) == 1 && {
            let id = h.peek(this, 4);
            h.player_creature_id(app) == id
        }
    };
    if on {
        let value = f32::from_bits(x87_float_copy(h.global(HIGHLIGHT)));
        h.highlight(1, value);
    } else {
        h.highlight(0, 0.0);
    }
    if h.peek(this, 0x68) != 0 {
        let id = h.peek(this, 4);
        let player = h.player_creature_id(app);
        let base = h.peek(this, 0x68);
        h.anim_base_c4(base, u32::from(id == player));
    }
    h.walk_sound();
    (Ended::Kept, gate)
}

/// The fidget picked and queued, the timer started again.
fn fidget<H: AiHost + ?Sized>(h: &mut H) {
    let this = h.this();
    let base = h.peek(this, 0x68);
    let id = if peek_u8(h, base, 0xc6) == 1 {
        // `cdq; idiv 7`, then a jump table for 0..3 (`ja` unsigned: anything else the default).
        match (h.rand().wrapping_rem(7)) as u32 {
            0 => HEAD_TURN_LEFT,
            1 => HEAD_TURN_RIGHT,
            2 => SCRATCH_HEAD,
            3 => BORED,
            _ => PAUSE2,
        }
    } else {
        match h.rand().wrapping_rem(5) {
            0 => HEAD_TURN_LEFT,
            1 => HEAD_TURN_RIGHT,
            _ => PAUSE2,
        }
    };
    let guard = h.global(ATTACK_GUARD);
    if guard & 1 == 0 {
        h.set_global(ATTACK_GUARD, guard | 1);
        h.attack_data_ctor(ATTACK_DATA);
        h.atexit(ATTACK_ATEXIT);
    }
    if global_u8(h, ATTACK_ZEROED) == 0 {
        for i in 0..ATTACK_DATA_SIZE / 4 {
            h.set_global(ATTACK_DATA + 4 * i, 0);
        }
        let byte = h.global(ATTACK_ZEROED & !3);
        let shift = (ATTACK_ZEROED & 3) * 8;
        h.set_global(ATTACK_ZEROED & !3, (byte & !(0xff << shift)) | (1 << shift));
    }
    h.add_fire_forget_animation(u32::from(id), ATTACK_DATA);
    h.poke(this, 0x3a8, 0);
    let r = h.rand().wrapping_rem(4);
    h.poke(this, 0x3ac, (r.wrapping_mul(5000)).wrapping_add(15000) as u32);
}

/// The death gate and the ground tilt: the anim base turned to the walkmesh's normal or the Z axis.
fn death_gate<H: AiHost + ?Sized>(h: &mut H) -> Gate {
    let this = h.this();
    let mut dead = false;
    let mut corpse = false;
    if h.peek(this, 0x20) != 0 {
        let id = h.peek(this, 4);
        let area = h.peek(this, 0x20);
        corpse = h.is_object_corpse(area, id) == 1;
        dead = corpse;
    }
    if !corpse && h.server_creature() != 0 {
        let server = h.server_creature();
        if h.server_dead(server) == 1 {
            dead = true;
        } else {
            let server = h.server_creature();
            if h.peek(server, 0x11ac) != 0 && h.server_hit_points(server) <= 0 {
                dead = true;
            }
        }
    }
    let up = [h.global(UP), h.global(UP + 4), h.global(UP + 8)];
    let facing = peek3(h, this, 0x30);
    if dead {
        let app = server_app(h);
        let at = peek3(h, this, 0x24);
        let normal = h.ground_normal(app, at);
        let pitch = f32::from_bits(x87_float_copy(h.pitch(normal).to_bits()));
        // `test ah, 0x41; jp` (above 80 or unordered) and `test ah, 1; jne` (below 65): the Z axis.
        let p = f64::from(pitch);
        let to_up = p > DEAD_ABOVE || pitch.is_nan() || p < DEAD_BELOW;
        let base = h.peek(this, 0x68);
        let facing = peek3(h, this, 0x30);
        h.anim_base_tilt(base, if to_up { up } else { normal }, facing);
        return Gate { dead, pitch: Some(pitch), to_ground: !to_up };
    }
    let appearance = h.peek(this, 0x224);
    if h.peek(appearance, 0x38) == 0 {
        let base = h.peek(this, 0x68);
        h.anim_base_tilt(base, up, facing);
        return Gate { dead, pitch: None, to_ground: false };
    }
    let app = server_app(h);
    let at = peek3(h, this, 0x24);
    let normal = h.ground_normal(app, at);
    let pitch = h.pitch(normal);
    // `test ah, 0x41; jne`: at most 40, or unordered.
    let to_up = f64::from(pitch) <= TILT_ABOVE || pitch.is_nan();
    let base = h.peek(this, 0x68);
    let facing = peek3(h, this, 0x30);
    h.anim_base_tilt(base, if to_up { up } else { normal }, facing);
    Gate { dead, pitch: Some(pitch), to_ground: !to_up }
}

/// Real military mercenary tactical combat AI controller for Telos Surface (`231tel` / `233tel` exterior).
#[path = "telos_merc_ai.rs"]
pub mod telos_merc_ai;

/// Re-exported universal combat movement & anti-skate rules (`0.40x` backwards speed,
/// Forward Dodge + `X` anti-backpedal lock, and mandatory non-thruster combat run animation).
pub use telos_merc_ai::{
    AppliedCombatLocomotion, BACKWARD_MOVE_DOT_THRESHOLD, CombatMoveAnimHint,
    ENEMY_BACKPEDAL_SPEED_MULT, FORWARD_DODGE_LIGHT_BACKPEDAL_LOCK_S, SIM_ANIM_RUN,
    applied_locomotion_state, apply_enemy_backpedal_movement_rules, combat_move_anim_hint,
    is_moving_backwards_from_player, is_thruster_or_hover_droid,
};

/// Re-exported active enemy parrying & aggressive melee charge/rush controllers (Entry #97 #2).
pub use crate::hivemind_ai::{
    EnemyChargeController, EnemyChargeProfile, EnemyChargeState, EnemyChargeStep,
    EnemyParryArchetype, EnemyParryDecision, EnemyParryProfile, EnemyParryState,
    IncomingPlayerStrike, StrikeKind,
};

/// Re-exported Consular / `Jedi Support` (`AISTATE = 13 / 0x0d`) tactical companion solver (Entry #132 #2).
pub use crate::jedi_support_ai::{
    ConsularTacticalDecision, JediSupportAiController, JediSupportConfig,
    NPC_AISTYLE_JEDI_SUPPORT, NPC_AISTYLE_PARTY_AGGRESSIVE, NPC_AISTYLE_PARTY_RANGED,
    NPC_AISTYLE_PARTY_STATIONARY, NPC_AISTYLE_PARTY_SUPPORT, SupportAllySnapshot,
    SupportCasterSnapshot, SupportEnemySnapshot, SupportSpellKind, SupportSpellSpec,
    is_jedi_support_style, kotor2_effective_fp_cost, kotor2_known_spells_from_ids,
    kotor2_spell_restricted_by_armor,
};

#[cfg(test)]
mod tests;
