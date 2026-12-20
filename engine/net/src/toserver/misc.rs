use super::input::bad;
use super::{Ask, AskExt, Call, Decline, MessageReader, Res, Server, vec3};

/// ServerStatus, major 1: minor 0 answers with the server's status.
pub fn server_status(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<u32> {
    if m.overflowed() || minor != 0 {
        return Ok(0);
    }
    s.act(Call::ServerStatus { player })
}

/// Area, major 4: minor 3, the client has loaded the area. A player loading for
/// the first time moves on to 2; on a running server (mode 2) the player is moved
/// into the area, the player lists go out and the pause states follow.
pub fn area(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<u32> {
    if m.overflowed() || minor != 3 {
        return Ok(0);
    }
    let mut ret = 1;
    if s.ask(Ask::PlayerLoadState(player))? == 1 {
        s.act(Call::WritePlayerLoadState { player, value: 2 })?;
    }
    // GetServerMode returns a SHORT, compared sign-extended.
    if s.ask(Ask::ServerMode)? as u16 as i16 == 2 {
        s.act(Call::MovePlayerToArea { player })?;
        ret &= s.act(Call::PlayerListAdd { player })?;
        ret &= s.act(Call::PlayerListAll { player })?;
        for kind in [1, 2] {
            if s.ask(Ask::PauseState(kind))? == 1 {
                s.act(Call::SendPauseState { kind })?;
            }
        }
    }
    Ok(ret)
}

/// Gold, major 8: minor 1 gives gold to an object, or drops it at a location (when
/// the object is OBJECT_INVALID).
pub fn gold(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<u32> {
    // The creature is taken before anything is read; it stays an uninitialized local when the
    // player's object isn't a creature.
    let creature = match s.object(Ask::PlayerObject(player))? {
        Some(o) if s.yes(Ask::IsCreature(o))? => Some(o),
        _ => None,
    };
    if m.overflowed() || minor != 1 {
        return Ok(0);
    }
    let to = m.object();
    let amount = m.dword();
    if m.overflowed() {
        return Ok(0);
    }
    let location = if to == super::INVALID { [m.float(), m.float(), m.float()] } else { [0.0; 3] };
    if m.overflowed() {
        return Ok(0);
    }
    let creature = creature.ok_or(Decline::Refused("gold from a player without a creature (the game uses an uninitialized pointer)"))?;
    s.act(Call::TransferGold { creature, to, location: vec3(location), amount })?;
    Ok(0)
}

/// GuiInventory, major 0xd: minor 1, the inventory screen opened or closed.
pub fn gui_inventory(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<u32> {
    let open = m.byte();
    if bad(m) {
        return Ok(0);
    }
    if minor == 1 {
        s.act(Call::InventoryGuiSetOpen { player, open: u32::from(open != 0) })?;
    }
    Ok(1)
}

/// Dialog, major 0x14: minor 3, a reply chosen: `ReplyDialog` on the object.
pub fn dialog(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<u32> {
    if m.overflowed() || minor != 3 {
        return Ok(0);
    }
    let object = m.object();
    let link = m.dword();
    let abort = u32::from(m.byte() != 0);
    let entry = m.dword();
    if bad(m) || !s.yes(Ask::Exists(object))? {
        return Ok(0);
    }
    s.act(Call::ReplyDialog { object, player, link, abort, entry, last: 0 })
}

/// GuiCharacterSheet, major 0x15: minor 1, the character sheet shows another
/// creature (or, not permitted, none).
pub fn character_sheet(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<u32> {
    let mut byte = m.byte();
    let mut object = m.object();
    if bad(m) {
        return Ok(0);
    }
    if minor != 1 {
        return Ok(1);
    }
    if !s.yes(Ask::PlayerMayShowSheet(player, object))? {
        byte = 0xff;
        s.act(Call::SheetNotPermitted { player, object })?;
        object = super::INVALID;
    }
    let shown = s.ask(Ask::PlayerSheetCreature(player))?;
    if s.yes(Ask::CreatureById(shown))? {
        s.act(Call::SheetViewers { creature: shown, delta: -1 })?;
    }
    if s.yes(Ask::CreatureById(object))? {
        s.act(Call::SheetViewers { creature: object, delta: 1 })?;
    }
    s.act(Call::SheetSetCreature { player, object })?;
    s.act(Call::WriteSheetByte { player, value: byte })?;
    if byte == 0xff {
        s.act(Call::SheetClearIcons { player })?;
    }
    Ok(1)
}

/// QuickChat, major 0x16: a quick-chat line from the player's object.
pub fn quick_chat(s: &mut impl Server, player: u32, _minor: u8, m: &mut MessageReader) -> Res<u32> {
    if m.overflowed() {
        return Ok(0);
    }
    let n = m.word();
    if bad(m) {
        return Ok(0);
    }
    let Some(object) = s.object(Ask::PlayerObject(player))? else { return Ok(0) };
    s.act(Call::QuickChat { object, n: n as u32 })
}

/// GuiContainer, major 0x19: minor 2, a container's inventory closed (a placeable's
/// type 9, or an item's, type 6).
pub fn gui_container(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<u32> {
    if minor != 2 {
        return Ok(1);
    }
    let container = m.object();
    let flag = m.boolean();
    if bad(m) {
        return Ok(0);
    }
    if !s.yes(Ask::Exists(container))? {
        return Ok(1);
    }
    let kind = s.ask(Ask::Kind(container))?;
    if kind != 9 && kind != 6 {
        return Ok(1);
    }
    // GetGameObject's id, read untested.
    let by = s.object(Ask::PlayerObject(player))?.ok_or(Decline::Refused("a container closed by a player without an object"))?;
    if kind == 9 {
        s.act(Call::PlaceableCloseInventory { placeable: container, by, flag })?;
    } else {
        s.act(Call::ItemCloseInventory { item: container, by, flag })?;
    }
    Ok(1)
}

/// Journal, major 0x1c: 10 the journal opened (the full update), 11 closed, 13 a
/// world entry added, 14 an entry's state.
pub fn journal(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<u32> {
    let module = s.yes(Ask::ModuleExists)?;
    match minor {
        10 => {
            s.act(Call::JournalSend { player })?;
        }
        11 => {
            s.act(Call::JournalClear { player })?;
        }
        13 => {
            let first = m.exo_string();
            let second = m.exo_string();
            if bad(m) {
                return Ok(0);
            }
            if module {
                let (day, time) = (s.ask(Ask::WorldDay)?, s.ask(Ask::WorldTime)?);
                let index = s.ask(Ask::WorldJournalIndex)?;
                s.act(Call::WorldJournalEntry { index, second, first, day, time })?;
            }
        }
        14 => {
            let id = m.dword();
            let on = m.boolean();
            if bad(m) {
                return Ok(0);
            }
            if module {
                s.act(Call::JournalEntryState { id, on: on != 0 })?;
            }
        }
        _ => {}
    }
    Ok(1)
}

/// Death, major 0x25: minor 1, the player-death event (0x21) from the player's object
/// to the module.
pub fn death(s: &mut impl Server, player: u32, minor: u8, _m: &mut MessageReader) -> Res<u32> {
    if minor == 1 {
        let object = s.object(Ask::PlayerObject(player))?.ok_or(Decline::Refused("a player death without an object"))?;
        s.act(Call::PlayerDeathEvent { object })?;
    }
    Ok(1)
}

/// Character_Download, major 0x2b: minor 1, the reply (or the failure).
pub fn character_download(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<u32> {
    if m.overflowed() || minor != 1 {
        return Ok(0);
    }
    let ready = s.ask(Ask::PlayerDownloadReady(player))? == 1;
    s.act(Call::CharacterDownload { player, ready })
}

/// ShutDownServer, major 0x2f.
pub fn shut_down(s: &mut impl Server, _player: u32, _minor: u8, m: &mut MessageReader) -> Res<u32> {
    if m.overflowed() {
        return Ok(0);
    }
    let flag = m.boolean();
    if bad(m) {
        return Ok(0);
    }
    s.act(Call::Shutdown { a: u32::from(flag == 0), b: 1 })?;
    Ok(1)
}
