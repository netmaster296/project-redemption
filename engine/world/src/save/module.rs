//! `ModuleInfo` is CSWSModule's part of module.ifo: what CSWSModule::LoadModuleStart
//! reads (from a module's IFO or a saved one) and SaveModuleIFOStart writes. Its
//! quirks: Mod_OnEquipItem and Mod_StartMovie are read but never written; without a
//! Mod_Entry_Dir_Y the entry direction becomes (1, 0); Mod_Tag is lowercased; Mod_IsSaveGame
//! is always 1 in a save.

use crate::creature::Creature;
use crate::gff::{Reader, Reads};
use crate::ids::ObjectIds;
use crate::loc::{Loc, Talk};
use crate::object::{ObjectId, resref_of_text, resref_text};

use super::gff::{F, Out};
use super::git::fresh_variables;
use super::objects::Ctx;

/// SaveModuleIFOStart's scripts, in its order.
pub const SCRIPTS: [&str; 14] = [
    "Mod_OnHeartbeat",
    "Mod_OnUsrDefined",
    "Mod_OnClientEntr",
    "Mod_OnClientLeav",
    "Mod_OnActvtItem",
    "Mod_OnAcquirItem",
    "Mod_OnUnAqreItem",
    "Mod_OnModLoad",
    "Mod_OnModStart",
    "Mod_OnPlrDeath",
    "Mod_OnPlrDying",
    "Mod_OnSpawnBtnDn",
    "Mod_OnPlrRest",
    "Mod_OnPlrLvlUp",
];

/// CSWSModule's fields module.ifo holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleInfo {
    /// Mod_ID: 32 bytes.
    pub id: [u8; 32],
    pub creator_id: u32,
    pub version: u32,
    pub name: Loc,
    pub description: Loc,
    pub is_save_game: u32,
    pub is_nwm: u32,
    pub nwm_res_name: Vec<u8>,
    pub hak: Vec<u8>,
    /// Lowercased.
    pub tag: Vec<u8>,
    pub entry_area: [u8; 16],
    /// Float bits.
    pub entry_position: [u32; 3],
    pub entry_direction: [u32; 2],
    pub minutes_per_hour: u8,
    pub dawn_hour: u8,
    pub dusk_hour: u8,
    pub start_year: u32,
    pub start_month: u8,
    pub start_day: u8,
    pub start_hour: u8,
    pub transition: u32,
    /// The world time's minute, second and millisecond of the hour when saved (what the clock
    /// starts at when the save loads).
    pub start_minute: u16,
    pub start_second: u16,
    pub start_millisecond: u16,
    pub pause_day: u32,
    pub pause_time: u32,
    pub xp_scale: u8,
    pub expansions: Vec<(Loc, u32)>,
    pub cutscenes: Vec<([u8; 16], u32)>,
    pub scripts: [Vec<u8>; 14],
    /// Mod_Area_list: the area's name (a CResRef) and object id.
    pub areas: Vec<([u8; 16], ObjectId)>,
    /// The global effect id counter.
    pub effect_next_id: u64,
    pub ids: ObjectIds,
    /// Custom talk-table tokens (CTlkTable::SetCustomToken): (number, text); the save keeps
    /// those numbered past 9.
    pub tokens: Vec<(u32, Vec<u8>)>,
}

impl ModuleInfo {
    /// CSWSModule::LoadModuleStart's reads of the IFO's top-level struct `s`.
    pub fn load<R: Reader + ?Sized>(r: &R, s: u32, talk: &dyn Talk) -> ModuleInfo {
        ModuleInfo::load_over(r, s, talk, 0, 0, b"")
    }

    /// `load` over a module whose Mod_IsSaveGame, Mod_IsNWMFile and Mod_NWMResName are as given:
    /// LoadModuleStart reads those with the module's own values as the defaults.
    pub fn load_over<R: Reader + ?Sized>(r: &R, s: u32, talk: &dyn Talk, is_save_game: u8, is_nwm: u8, nwm_res_name: &[u8]) -> ModuleInfo {
        let is_save_game = r.byte(s, "Mod_IsSaveGame", is_save_game).1 as u32;
        let is_nwm = r.byte(s, "Mod_IsNWMFile", is_nwm).1 as u32;
        let nwm_res_name = if is_nwm == 1 { r.text(s, "Mod_NWMResName", nwm_res_name).1 } else { nwm_res_name.to_vec() };
        let mut id = [0u8; 32];
        id.copy_from_slice(&r.void(s, b"Mod_ID", 32).1[..32]);
        let float = |label: &str| r.float(s, label, 0).1;
        // Without a Mod_Entry_Dir_Y (the last float read's found flag) the direction is (1, 0).
        let (dir_y_found, dir_y) = r.float(s, "Mod_Entry_Dir_Y", 0);
        let mut entry_direction = [float("Mod_Entry_Dir_X"), dir_y];
        if !dir_y_found {
            entry_direction = [1f32.to_bits(), 0];
        }
        let list = |label: &[u8]| -> Vec<u32> {
            let Some(l) = r.list(s, label) else { return Vec::new() };
            (0..r.list_count(&l)).filter_map(|i| r.list_element(&l, i)).collect()
        };
        let expansions = list(b"Mod_Expan_List").into_iter().map(|e| (Loc::read(r, e, "Expansion_Name", &Loc::default(), talk).1, r.int(e, "Expansion_ID", 0).1)).collect();
        let cutscenes = list(b"Mod_CutSceneList").into_iter().map(|e| (r.resref(e, b"CutScene_Name", [0; 16]).1.map(|b| b.to_ascii_lowercase()), r.dword(e, "CutScene_ID", 0).1)).collect();
        let areas = list(b"Mod_Area_list")
            .into_iter()
            .map(|e| (r.resref(e, b"Area_Name", [0; 16]).1.map(|b| b.to_ascii_lowercase()), ObjectId(if is_save_game != 0 { r.dword(e, "ObjectId", 0x7f00_0000).1 } else { 0x7f00_0000 })))
            .collect();
        let tokens = if is_save_game != 0 { list(b"Mod_Tokens").into_iter().map(|e| (r.dword(e, "Mod_TokensNumber", 0).1, r.text(e, "Mod_TokensValue", b"").1)).collect() } else { Vec::new() };
        ModuleInfo {
            id,
            creator_id: r.int(s, "Mod_Creator_ID", 0).1,
            version: r.dword(s, "Mod_Version", 0).1,
            name: Loc::read(r, s, "Mod_Name", &Loc::default(), talk).1,
            description: Loc::read(r, s, "Mod_Description", &Loc::default(), talk).1,
            is_save_game,
            is_nwm,
            nwm_res_name,
            hak: r.text(s, "Mod_Hak", b"").1,
            tag: r.text(s, "Mod_Tag", b"").1.to_ascii_lowercase(),
            entry_area: r.resref(s, b"Mod_Entry_Area", [0; 16]).1.map(|b| b.to_ascii_lowercase()),
            entry_position: [float("Mod_Entry_X"), float("Mod_Entry_Y"), float("Mod_Entry_Z")],
            entry_direction,
            minutes_per_hour: r.byte(s, "Mod_MinPerHour", 0).1,
            dawn_hour: r.byte(s, "Mod_DawnHour", 0).1,
            dusk_hour: r.byte(s, "Mod_DuskHour", 0).1,
            start_year: r.dword(s, "Mod_StartYear", 0x53c).1,
            start_month: r.byte(s, "Mod_StartMonth", 6).1,
            start_day: r.byte(s, "Mod_StartDay", 1).1,
            start_hour: r.byte(s, "Mod_StartHour", 0x17).1,
            transition: r.dword(s, "Mod_Transition", 0).1,
            start_minute: r.word(s, "Mod_StartMinute", 0).1,
            start_second: r.word(s, "Mod_StartSecond", 0).1,
            start_millisecond: r.word(s, "Mod_StartMiliSec", 0).1,
            pause_day: r.dword(s, "Mod_PauseDay", 0).1,
            pause_time: r.dword(s, "Mod_PauseTime", 0).1,
            xp_scale: r.byte(s, "Mod_XPScale", 10).1,
            expansions,
            cutscenes,
            scripts: SCRIPTS.map(|l| resref_text(&r.resref(s, l.as_bytes(), [0; 16]).1)),
            areas,
            effect_next_id: if is_save_game != 0 { r.dword64(s, b"Mod_Effect_NxtId", 0).1 } else { 0 },
            ids: if is_save_game != 0 { ObjectIds::from_ifo(r, s) } else { ObjectIds::default() },
            tokens,
        }
    }
}

/// What module.ifo holds besides CSWSModule's fields.
pub struct IfoParts<'a> {
    /// The creatures in limbo, saved in "Creature List".
    pub limbo: Vec<&'a Creature>,
    /// The players (Mod_PlayerList): each one's community name, whether it's the primary
    /// player, and its creature.
    pub players: Vec<(Vec<u8>, u32, &'a Creature)>,
    /// Whether the players' level-up records are written (SaveClassInfo : only while the party table's
    /// is -1, no NPC played in the player's place); None: as each player's carried struct has them.
    pub level_records: Option<bool>,
    /// The IFO the module was loaded from, as stored: the module's variables and AI event queue,
    /// which the world doesn't model, and each creature's carried fields.
    pub source: Option<&'a Out>,
}

fn source_list<'a>(source: Option<&'a Out>, label: &str) -> &'a [Out] {
    match source.and_then(|s| s.get(label)) {
        Some(F::List(items)) => items,
        _ => &[],
    }
}

/// SaveModuleIFOStart's fields up to creatures in limbo: Mod_ID... Mod_XPScale.
pub fn ifo_head(m: &ModuleInfo, w: &mut Out) {
    w.void("Mod_ID", &m.id);
    w.int("Mod_Creator_ID", m.creator_id);
    w.dword("Mod_Version", m.version);
    w.loc("Mod_Name", &m.name);
    w.loc("Mod_Description", &m.description);
    w.byte("Mod_IsSaveGame", 1);
    w.byte("Mod_IsNWMFile", m.is_nwm);
    if m.is_nwm != 0 {
        w.string("Mod_NWMResName", &m.nwm_res_name);
    }
    w.string("Mod_Hak", &m.hak);
    w.dword64("Mod_Effect_NxtId", m.effect_next_id);
    w.dword("Mod_NextCharId0", m.ids.next_char[0]);
    w.dword("Mod_NextCharId1", m.ids.next_char[1]);
    w.dword("Mod_NextObjId0", m.ids.next_object[0]);
    w.dword("Mod_NextObjId1", m.ids.next_object[1]);
    w.string("Mod_Tag", &m.tag);
    w.resref("Mod_Entry_Area", &m.entry_area);
    for (i, label) in ["Mod_Entry_X", "Mod_Entry_Y", "Mod_Entry_Z"].into_iter().enumerate() {
        w.float(label, m.entry_position[i]);
    }
    w.float("Mod_Entry_Dir_X", m.entry_direction[0]);
    w.float("Mod_Entry_Dir_Y", m.entry_direction[1]);
    w.byte("Mod_MinPerHour", m.minutes_per_hour as u32);
    w.byte("Mod_DawnHour", m.dawn_hour as u32);
    w.byte("Mod_DuskHour", m.dusk_hour as u32);
    w.dword("Mod_StartYear", m.start_year);
    w.byte("Mod_StartMonth", m.start_month as u32);
    w.byte("Mod_StartDay", m.start_day as u32);
    w.byte("Mod_StartHour", m.start_hour as u32);
    w.dword("Mod_Transition", m.transition);
    w.word("Mod_StartMinute", m.start_minute as u32);
    w.word("Mod_StartSecond", m.start_second as u32);
    w.word("Mod_StartMiliSec", m.start_millisecond as u32);
    w.dword("Mod_PauseDay", m.pause_day);
    w.dword("Mod_PauseTime", m.pause_time);
    w.byte("Mod_XPScale", m.xp_scale as u32);
}

/// SaveModuleIFOStart's lists after the creatures in limbo: Mod_Expan_List, Mod_CutSceneList,
/// the scripts and Mod_Area_list (the module's one area).
pub fn ifo_lists(m: &ModuleInfo, w: &mut Out) {
    let expansions = m
        .expansions
        .iter()
        .map(|(name, id)| {
            let mut e = Out::new(0);
            e.loc("Expansion_Name", name);
            e.int("Expansion_ID", *id);
            e
        })
        .collect();
    w.list("Mod_Expan_List", expansions);
    let cutscenes = m
        .cutscenes
        .iter()
        .map(|(name, id)| {
            let mut e = Out::new(1);
            e.resref("CutScene_Name", name);
            e.dword("CutScene_ID", *id);
            e
        })
        .collect();
    w.list("Mod_CutSceneList", cutscenes);
    for (i, label) in SCRIPTS.into_iter().enumerate() {
        w.resref(label, &resref_of_text(&m.scripts[i]));
    }
    // The module's one area.
    let areas = m
        .areas
        .iter()
        .take(1)
        .map(|(name, id)| {
            let mut e = Out::new(6);
            e.resref("Area_Name", name);
            e.dword("ObjectId", id.0);
            e
        })
        .collect();
    w.list("Mod_Area_list", areas);
}

/// SaveModuleIFOStart's Mod_Tokens: the custom tokens numbered past 9.
pub fn ifo_tokens(m: &ModuleInfo, w: &mut Out) {
    let tokens = m
        .tokens
        .iter()
        .filter(|(n, _)| *n > 9)
        .map(|(n, text)| {
            let mut e = Out::new(7);
            e.dword("Mod_TokensNumber", *n);
            e.string("Mod_TokensValue", text);
            e
        })
        .collect();
    w.list("Mod_Tokens", tokens);
}

pub fn save_ifo(m: &ModuleInfo, parts: &IfoParts, ctx: &Ctx) -> Out {
    let mut w = Out::new(u32::MAX);
    ifo_head(m, &mut w);
    // : the creatures in limbo.
    let limbo_source = source_list(parts.source, "Creature List");
    let limbo = parts
        .limbo
        .iter()
        .map(|c| {
            let carried = limbo_source.iter().find(|e| e.value("ObjectId") == Some(c.object.id.0));
            let mut e = Out::new(4);
            e.dword("ObjectId", c.object.id.0);
            c.save_into(&mut e, &ctx.with(carried));
            e
        })
        .collect();
    w.list("Creature List", limbo);
    ifo_lists(m, &mut w);
    ifo_tokens(m, &mut w);
    match parts.source {
        Some(src) if src.get("VarTable").is_some() || src.get("SWVarTable").is_some() => {
            if let Some(f) = src.get("VarTable") {
                w.push("VarTable", f.clone());
            } else {
                w.list("VarTable", Vec::new());
            }
            if let Some(f) = src.get("SWVarTable") {
                w.push("SWVarTable", f.clone());
            } else {
                w.structure("SWVarTable", super::git::sw_var_table(&[]));
            }
        }
        _ => fresh_variables(&mut w),
    }
    match parts.source.and_then(|s| s.get("EventQueue")) {
        Some(f) => w.push("EventQueue", f.clone()),
        None => w.list("EventQueue", Vec::new()),
    }
    let player_source = source_list(parts.source, "Mod_PlayerList");
    let players = parts
        .players
        .iter()
        .map(|(community, primary, c)| {
            let carried = player_source.iter().find(|e| e.value("ObjectId") == Some(c.object.id.0));
            let mut e = Out::new(0xbead);
            e.string("Mod_CommntyName", community);
            e.byte("Mod_IsPrimaryPlr", *primary);
            e.loc("Mod_FirstName", &c.stats.first_name);
            e.loc("Mod_LastName", &c.stats.last_name);
            e.dword("ObjectId", c.object.id.0);
            c.save_into(&mut e, &Ctx { level_records: parts.level_records.or(ctx.level_records), ..ctx.with(carried) });
            e
        })
        .collect();
    w.list("Mod_PlayerList", players);
    w
}

/// ... : the module's.sav archive: the GIT under the area's name, the
/// ARE (relayed), then "Module" (the IFO). `build` is the ERF header's year since 1900 and day
/// of the year (CERFFile::WriteHeader's local time).
pub fn module_sav(area: &str, git: &[u8], are: Option<&[u8]>, ifo: &[u8], build: (u32, u32)) -> Vec<u8> {
    let mut entries: Vec<(String, u16, Vec<u8>)> = vec![(area.to_string(), 2023, git.to_vec())];
    if let Some(are) = are {
        entries.push((area.to_string(), 2012, super::gff::relay(are).unwrap_or_else(|| are.to_vec())));
    }
    entries.push(("Module".to_string(), 2014, ifo.to_vec()));
    super::erf::write_erf(b"MOD ", &entries, build)
}
