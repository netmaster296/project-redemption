use crate::layout::INVALID;

/// The server's internal object's fields UnloadModule writes.
pub mod at {
    pub const FACTIONS: usize = 0x1_0054;
    pub const OBJECTS: usize = 0x1_005c;
    pub const MODULE_ID: usize = 0x1_0060;
    pub const PLAYERS: usize = 0x1_0064;
    pub const LIST_A: usize = 0x1_0070;
    pub const LIST_B: usize = 0x1_0074;
    pub const AI_MASTER: usize = 0x1_0044;
    pub const PARTY_TABLE: usize = 0x1_f0b4;
    /// A player's fields it clears.
    pub const PLAYER_FLAG: usize = 0x24;
    pub const PLAYER_7C: usize = 0x7c;
    pub const PLAYER_OBJECT: usize = 0x34;
}

/// The id counters CGameObjectArray's constructor starts from (tsl-world's `ObjectIds::default`).
pub const FRESH_COUNTERS: [u32; 4] = [0, 0, 0x7fff_ffff, 0x7fff_ffff];

/// The server as UnloadModule takes it down. `Player` and `Creature` are the host's handles.
pub trait Unload {
    type Player: Copy;
    type Creature: Copy;
    /// A client whose sound is paused by combat (CClientExoApp::GetSoundPausedByCombat).
    fn sound_paused_by_combat(&mut self) -> bool;
    fn resume_sound(&mut self);
    /// CServerExoAppInternal::SetPauseState(kind, on).
    fn set_pause_state(&mut self, kind: u32, on: u32);
    fn renew_list(&mut self, at: usize);
    /// The players' list, each entry's cast (None: the cast answered 0).
    fn players(&mut self) -> Vec<Option<Self::Player>>;
    /// CObjectTableManager::RemovePlayer(its id) and SendServerToPlayerModule_DumpPlayer.
    fn remove_player(&mut self, p: Self::Player);
    /// CSWSPlayer::GetGameObject and its cast (AsSWSCreature).
    fn player_creature(&mut self, p: Self::Player) -> Option<Self::Creature>;
    /// CSWSObject::GetArea's answer.
    fn in_area(&mut self, c: Self::Creature) -> bool;
    /// CSWSCreature::RemoveFromArea(0).
    fn remove_from_area(&mut self, c: Self::Creature);
    /// The creature's deleting destructor and CSWSPlayer::SetGameObject(0).
    fn delete_creature(&mut self, p: Self::Player, c: Self::Creature);
    fn clear_player(&mut self, p: Self::Player);
    /// The client party (with a client that has one): CSWParty::ClearParty.
    fn clear_client_party(&mut self);
    /// CItemRepository::ClearItems on the party table's repository.
    fn clear_party_items(&mut self);
    /// CTlkTable::ClearCustomTokens.
    fn clear_custom_tokens(&mut self);
    /// GetModule's module (read before anything else) deleted: its deleting destructor, which
    /// deletes its areas and calls RemoveModuleResources on its resource name. False: no module.
    fn delete_module(&mut self) -> bool;
    /// = id.
    fn set_module_id(&mut self, id: u32);
    /// The faction manager deleted and a new one made.
    fn renew_factions(&mut self);
    /// The object array deleted and a new CGameObjectArray(1) made.
    fn renew_objects(&mut self);
    /// CServerAIMaster::ClearEventQueue.
    fn clear_event_queue(&mut self);
    /// CExoResMan::NukeDirectory(folder, 1, 1).
    fn nuke_directory(&mut self, folder: &str);
}

/// CServerExoAppInternal::UnloadModule.
pub fn unload_module<H: Unload>(h: &mut H) -> u32 {
    if h.sound_paused_by_combat() {
        h.resume_sound();
    }
    h.set_pause_state(2, 0);
    h.set_pause_state(1, 0);
    h.renew_list(at::LIST_A);
    h.renew_list(at::LIST_B);
    for p in h.players().into_iter().flatten() {
        h.remove_player(p);
        if let Some(c) = h.player_creature(p) {
            if h.in_area(c) {
                h.remove_from_area(c);
            }
            h.delete_creature(p, c);
        }
        h.clear_player(p);
    }
    h.clear_client_party();
    h.clear_party_items();
    h.clear_custom_tokens();
    h.delete_module();
    h.set_module_id(INVALID);
    h.renew_factions();
    h.renew_objects();
    h.clear_event_queue();
    h.nuke_directory("CURRENTGAME:");
    1
}

/// A player for `Script`: its id and its creature (the creature's id and whether it's in an
/// area); None where the list entry's cast answered none.
pub type ScriptPlayer = Option<(u32, Option<(u32, bool)>)>;

#[derive(Clone, Debug, Default)]
pub struct Script {
    pub sound_paused: bool,
    /// Each player's id and its creature (with whether it's in an area).
    pub players: Vec<ScriptPlayer>,
    pub has_module: bool,
    pub steps: Vec<String>,
}

impl Unload for Script {
    type Player = usize;
    type Creature = usize;
    fn sound_paused_by_combat(&mut self) -> bool {
        self.sound_paused
    }
    fn resume_sound(&mut self) {
        self.steps.push("sound resumed".into());
    }
    fn set_pause_state(&mut self, kind: u32, on: u32) {
        self.steps.push(format!("pause {kind} {on}"));
    }
    fn renew_list(&mut self, at: usize) {
        self.steps.push(format!("list {at:#x} renewed"));
    }
    fn players(&mut self) -> Vec<Option<usize>> {
        self.players.iter().enumerate().map(|(i, p)| p.map(|_| i)).collect()
    }
    fn remove_player(&mut self, p: usize) {
        let id = self.players[p].map_or(0, |p| p.0);
        self.steps.push(format!("player {id:#x} removed"));
    }
    fn player_creature(&mut self, p: usize) -> Option<usize> {
        self.players[p].and_then(|p| p.1).map(|_| p)
    }
    fn in_area(&mut self, c: usize) -> bool {
        self.players[c].and_then(|p| p.1).is_some_and(|c| c.1)
    }
    fn remove_from_area(&mut self, c: usize) {
        let id = self.players[c].and_then(|p| p.1).map_or(0, |c| c.0);
        self.steps.push(format!("creature {id:#x} out of its area"));
    }
    fn delete_creature(&mut self, _p: usize, c: usize) {
        let id = self.players[c].and_then(|p| p.1).map_or(0, |c| c.0);
        self.steps.push(format!("creature {id:#x} deleted"));
    }
    fn clear_player(&mut self, p: usize) {
        let id = self.players[p].map_or(0, |p| p.0);
        self.steps.push(format!("player {id:#x} cleared"));
    }
    fn clear_client_party(&mut self) {
        self.steps.push("client party cleared".into());
    }
    fn clear_party_items(&mut self) {
        self.steps.push("party items cleared".into());
    }
    fn clear_custom_tokens(&mut self) {
        self.steps.push("custom tokens cleared".into());
    }
    fn delete_module(&mut self) -> bool {
        self.steps.push(if self.has_module { "module deleted" } else { "no module" }.into());
        self.has_module
    }
    fn set_module_id(&mut self, id: u32) {
        self.steps.push(format!("module id {id:#x}"));
    }
    fn renew_factions(&mut self) {
        self.steps.push("factions renewed".into());
    }
    fn renew_objects(&mut self) {
        self.steps.push("objects renewed".into());
    }
    fn clear_event_queue(&mut self) {
        self.steps.push("event queue cleared".into());
    }
    fn nuke_directory(&mut self, folder: &str) {
        self.steps.push(format!("{folder} nuked"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unload_takes_the_module_down_in_the_games_order() {
        let mut s = Script { players: vec![Some((0x7fffffff, Some((0x7ffffffe, true)))), None], has_module: true, ..Script::default() };
        assert_eq!(unload_module(&mut s), 1);
        assert_eq!(
            s.steps,
            [
                "pause 2 0",
                "pause 1 0",
                "list 0x10070 renewed",
                "list 0x10074 renewed",
                "player 0x7fffffff removed",
                "creature 0x7ffffffe out of its area",
                "creature 0x7ffffffe deleted",
                "player 0x7fffffff cleared",
                "client party cleared",
                "party items cleared",
                "custom tokens cleared",
                "module deleted",
                "module id 0x7f000000",
                "factions renewed",
                "objects renewed",
                "event queue cleared",
                "CURRENTGAME: nuked",
            ]
        );
        let mut s = Script { sound_paused: true, players: vec![Some((1, None))], ..Script::default() };
        unload_module(&mut s);
        assert_eq!(s.steps[0], "sound resumed");
        assert!(!s.steps.iter().any(|t| t.contains("creature")));
    }
}
