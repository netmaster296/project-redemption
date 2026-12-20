//! RemoveFromArea(quiet): out of the area's object list; unless `quiet`, its visible list cleared
//! and every creature of the area that perceived it told so (a perception event, AI event 10 with
//! a CScriptEvent of type 1: INAUDIBLE (1) for one that heard it, then VANISHED (3) for one that
//! saw it) and the creature taken off their visible lists; its areas of effect leave too; then no
//! area and the place (0, 0, 0) (`SetPosition(v, 1, 1, 0)`).

use super::{Answer, EffectView, NewEffect};

/// The module whose creatures wear the cold's visual.
pub const COLD_MODULE: &[u8] = b"261tel";
/// The cold's visual: an effect of type 30 whose integer 0 is 0x1b5b
/// duration type 2.
pub const COLD_EFFECT_TYPE: u16 = 30;
pub const COLD_VISUAL: i32 = 0x1b5b;
pub const COLD_DURATION_TYPE: u16 = 2;
/// The race that doesn't feel the cold.
pub const DROID_RACE: u16 = 5;
/// The perception event RemoveFromArea queues (AddEventDeltaTime's type, the dword at
/// ) and its CScriptEvent's type (the word written first).
pub const EVENT_PERCEPTION: u32 = 10;
pub const SCRIPT_EVENT_PERCEPTION: u16 = 1;
/// The perception kinds (the CScriptEvent's integer 0).
pub const INAUDIBLE: i32 = 1;
pub const VANISHED: i32 = 3;
/// The visible-list entry's flags byte (+4): bit 0 seen, bit 1 heard.
pub const SEEN: u8 = 1;
pub const HEARD: u8 = 2;

/// Every call the two functions make outside the creature's own fields. An area is a handle the
/// implementation gives, 0 for none.
pub trait AreaLife {
    /// CServerExoApp::GetClientObjectByObjectId(the creature's id): it has a client object (a
    /// player's creature).
    fn has_client(&mut self) -> Answer<bool>;
    /// CSWSObject::GetArea.
    fn area(&mut self) -> Answer<u32>;
    /// The area's object id.
    fn area_object_id(&mut self, area: u32) -> Answer<u32>;
    /// The area's count of players in it.
    fn area_players(&mut self, area: u32) -> Answer<i32>;
    /// CServerExoApp::GetServerAIMaster answers (not null).
    fn has_ai_master(&mut self) -> Answer<bool>;
    fn aoe_ids(&mut self) -> Answer<Vec<u32>>;
    /// CGameObjectArray::GetGameObject(id) found it and its AsSWSAreaOfEffectObject (dispatch table
    /// ) isn't null.
    fn is_aoe(&mut self, id: u32) -> Answer<bool>;
    /// CSWSAreaOfEffectObject::AddToArea(area, x, y, z, 1) on it.
    fn aoe_add_to_area(&mut self, id: u32, area: u32, at: [f32; 3]) -> Answer<()>;
    /// CSWSAreaOfEffectObject::RemoveFromArea on it.
    fn aoe_remove_from_area(&mut self, id: u32) -> Answer<()>;
    /// : the module's name.
    fn module_name(&mut self) -> Answer<Vec<u8>>;
    /// The stats' race word.
    fn race(&mut self) -> Answer<u16>;
    /// The effect list as it is now.
    fn effects(&mut self) -> Answer<Vec<EffectView>>;
    /// CSWSObject::RemoveEffectById.
    fn remove_effect_by_id(&mut self, id: u64) -> Answer<()>;
    /// `new CGameEffect(1)` set up as `effect`, then CSWSObject::ApplyEffect(effect, 0, 0).
    fn apply_effect(&mut self, effect: NewEffect) -> Answer<()>;
    /// The creature's last area's id.
    fn last_area_id(&mut self) -> Answer<u32>;
    /// The writes before the client's message: = the area's id, = the place
    /// = 0.
    fn set_last_place(&mut self, area_id: u32, at: [f32; 3]) -> Answer<()>;
    /// CServerExoApp::GetSWSMessage answers (not null).
    fn has_message(&mut self) -> Answer<bool>;
    /// CSWSMessage::SendServerToPlayerArea_ClientArea(client, area, x, y, z, &orientation, 0).
    fn send_client_area(&mut self, area: u32, at: [f32; 3]) -> Answer<()>;
    /// CSWSObject::SetArea.
    fn set_area(&mut self, area: u32) -> Answer<()>;
    /// CSWSObject::SetPosition(&v, a, b, c): the arguments as pushed.
    fn set_position(&mut self, at: [f32; 3], a: u32, b: u32, c: u32) -> Answer<()>;
    /// CSWSArea::AddObjectToArea(the creature's id, flag) on `area`.
    fn area_add_object(&mut self, area: u32, flag: u32) -> Answer<()>;
    /// CSWSArea::RemoveObjectFromArea(the creature's id) on `area`.
    fn area_remove_object(&mut self, area: u32) -> Answer<()>;
    /// The creature's AI level.
    fn ai_level(&mut self) -> Answer<u32>;
    /// CServerAIMaster::SetAILevel(creature, level).
    fn set_ai_level(&mut self, level: u32) -> Answer<()>;
    /// CServerExoApp::GetLoadFromSaveGame.
    fn load_from_save(&mut self) -> Answer<bool>;
    /// : the creature's subareas updated.
    fn update_subareas(&mut self, area_id: u32, events: u32) -> Answer<()>;
    /// CSWSCreature::ClearVisibleList.
    fn clear_visible_list(&mut self) -> Answer<()>;
    /// The area's creature list: the ids.
    fn area_creatures(&mut self, area: u32) -> Answer<Vec<u32>>;
    /// CServerExoApp::GetCreatureByGameObjectID(id) answers.
    fn creature_exists(&mut self, id: u32) -> Answer<bool>;
    /// `of`'s GetVisibleListElement(the creature's id): the entry's flags byte, None
    /// for no entry.
    fn visible_flags(&mut self, of: u32) -> Answer<Option<u8>>;
    /// AddEventDeltaTime(0, 0, the creature, `to`, 10, a CScriptEvent of type 1 with integer 0
    /// `kind` and object 0 the creature).
    fn perception_event(&mut self, to: u32, kind: i32) -> Answer<()>;
    /// `of`'s RemoveFromVisibleList(the creature's id).
    fn remove_from_visible_list(&mut self, of: u32) -> Answer<()>;
}

/// CExoString::CompareNoCase(const char *): `_stricmp` equal.
fn same_name(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.eq_ignore_ascii_case(b)
}

/// The cold's visual on the creature: (the effect found, its id).
fn find_cold<L: AreaLife + ?Sized>(env: &mut L) -> Answer<Option<u64>> {
    Ok(env.effects()?.iter().find(|e| e.kind == COLD_EFFECT_TYPE && e.int0 == COLD_VISUAL).map(|e| e.id))
}

/// The cold's visual as AddToArea makes it.
pub fn cold_effect(creator: u32) -> NewEffect {
    let mut e = NewEffect::new(COLD_EFFECT_TYPE, creator).int(0, COLD_VISUAL);
    e.duration_type = COLD_DURATION_TYPE;
    e
}

pub fn add_to_area<L: AreaLife + ?Sized>(env: &mut L, id: u32, area: u32, at: [f32; 3], reload: u32, subareas: u32) -> Answer<()> {
    let client = env.has_client()?;
    if env.area()? != area || reload == 1 {
        remove_from_area(env, 0)?;
    }
    let ai = env.has_ai_master()?;
    // The areas of effect follow it (the list's count is read each time round).
    let mut i = 0;
    while i < env.aoe_ids()?.len() {
        let aoe = env.aoe_ids()?[i];
        if env.is_aoe(aoe)? {
            env.aoe_add_to_area(aoe, area, at)?;
        }
        i += 1;
    }
    if area == 0 {
        return Ok(());
    }
    let in_cold = same_name(&env.module_name()?, COLD_MODULE);
    if env.race()? != DROID_RACE {
        let found = find_cold(env)?;
        match (in_cold, found) {
            (true, None) => env.apply_effect(cold_effect(id))?,
            (false, Some(effect)) => env.remove_effect_by_id(effect)?,
            _ => {}
        }
    }
    // GetArea first; the two ids only when it differs.
    let changing = env.area()? != area && env.area_object_id(area)? != env.last_area_id()?;
    if changing && client && env.has_message()? {
        let area_id = env.area_object_id(area)?;
        env.set_last_place(area_id, at)?;
        env.send_client_area(area, at)?;
        env.set_area(0)?;
        return env.set_position(at, 0, 1, 0);
    }
    env.set_position(at, 1, 1, 0)?;
    if env.area()? != area || reload == 1 {
        env.area_add_object(area, (reload == 0) as u32)?;
    }
    env.set_area(area)?;
    if env.ai_level()? == 0 && env.area_players(area)? > 0 && ai {
        env.set_ai_level(1)?;
    }
    if env.ai_level()? == 1 && env.area_players(area)? == 0 && ai {
        env.set_ai_level(0)?;
    }
    if subareas != 0 {
        let area_id = env.area_object_id(area)?;
        let events = !env.load_from_save()? as u32;
        env.update_subareas(area_id, events)?;
    }
    Ok(())
}

pub fn remove_from_area<L: AreaLife + ?Sized>(env: &mut L, quiet: u32) -> Answer<()> {
    let area = env.area()?;
    if area != 0 {
        // the engine pushes the id, then asks GetArea again for the call's `this`.
        let area = env.area()?;
        env.area_remove_object(area)?;
    }
    if quiet == 0 {
        env.clear_visible_list()?;
        let area = env.area()?;
        if area != 0 {
            let _ai = env.has_ai_master()?;
            let mut i = 0;
            while i < env.area_creatures(area)?.len() {
                let other = env.area_creatures(area)?[i];
                i += 1;
                if !env.creature_exists(other)? {
                    continue;
                }
                let Some(flags) = env.visible_flags(other)? else { continue };
                if flags >> 1 & 1 == 1 {
                    env.perception_event(other, INAUDIBLE)?;
                }
                if flags & 1 == 1 {
                    env.perception_event(other, VANISHED)?;
                }
                env.remove_from_visible_list(other)?;
            }
        }
    }
    let mut i = 0;
    while i < env.aoe_ids()?.len() {
        let aoe = env.aoe_ids()?[i];
        if env.is_aoe(aoe)? {
            env.aoe_remove_from_area(aoe)?;
        }
        i += 1;
    }
    env.set_area(0)?;
    env.set_position([0.0; 3], 1, 1, 0)
}

#[cfg(test)]
#[path = "area_tests.rs"]
mod tests;
