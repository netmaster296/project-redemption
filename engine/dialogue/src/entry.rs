//! A line going out to the players: CSWSDialog::SendDialogEntry, the per-player
//! it calls, and SendDialogReplyNode, over the steps' `Host` and
//! `Nodes`.
//!
//! In this build the server reaches the host's GUI directly; these functions are where it
//! does: (an entry) and (the replies) are `Call`s with every argument
//! (`EntryGui`, `RepliesGui`), the point co-op routes per player (coop_talk.rs). Around them
//! is the server's side, transcribed: the speakers and listeners, the AnimList participants
//! (PLAYER, OWNER, NPC1, NPC2, a tag), the wait for them to exist client-side (status 10, at
//! most 1.5 s), the camera angles, unequipping, the journal and plot XP, the delay, the wait
//! flags, the node's scripts, then the replies.

use crate::flow::{
    At, Call, CameraFields, Class, EntryGui, FadeFields, Field, GuiRow, Host, LinkAt, NodeAt, Nodes, RepliesGui, Ret, node_scripts,
};
use crate::model::INVALID_OBJECT;
use crate::speaker::exo_eq;

/// What CSWSDialog::SendDialogEntry settles: its result and the status it leaves
/// (None: never written, the caller's 0 stays; 10: a speaker or participant isn't there yet).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Sent {
    pub value: u32,
    pub status: Option<u32>,
}

impl Sent {
    /// The status as the caller reads it (its 0 when the function left it alone).
    pub fn status(&self) -> u32 {
        self.status.unwrap_or(0)
    }
}

/// GetSpeaker through its call, on the step's object: the object's id, 0 for none.
fn get_speaker(h: &mut dyn Host, at: At, tag: Vec<u8>) -> u32 {
    let obj = h.object_id();
    get_speaker_on(h, at, obj, tag)
}

/// GetSpeaker through its call, on `obj` (SendDialogReplyNode passes the dialogue's owner).
fn get_speaker_on(h: &mut dyn Host, at: At, obj: u32, tag: Vec<u8>) -> u32 {
    let ret = h.call(Call::GetSpeaker { obj, tag }, at);
    if ret.value == 0 { 0 } else { ret.extra[0].max(1) }
}

/// The speaker of an entry: the step's object (no Speaker, or the object's own tag) or the
/// object GetSpeaker finds (None: not there).
fn entry_speaker(h: &mut dyn Host, d: &dyn Nodes, entry: u32) -> Option<u32> {
    let speaker = d.speaker(entry);
    let owner_tag = h.object_tag();
    // CExoString::operator!=("") then CompareNoCase(the owner's tag): a null tag compares as
    // unequal to any speaker.
    if speaker.is_empty() || owner_tag.is_some_and(|tag| tag.eq_ignore_ascii_case(&speaker)) {
        return Some(h.object_id());
    }
    match get_speaker(h, At::Speaker(entry), speaker) {
        0 => None,
        id => Some(id),
    }
}

/// An entry's listener (a copy of its camera Listener): none (the invalid object), the step's
/// object ("OWNER"), the player's creature ("PLAYER", GetPlayerCreatureId), or a tag GetSpeaker
/// finds (the invalid object when it doesn't).
fn entry_listener(h: &mut dyn Host, d: &dyn Nodes, n: NodeAt) -> u32 {
    let text = d.listener(n);
    if text.is_empty() {
        return INVALID_OBJECT;
    }
    if text.eq_ignore_ascii_case(b"OWNER") {
        return h.object_id();
    }
    if text.eq_ignore_ascii_case(b"PLAYER") {
        return h.player_creature();
    }
    match get_speaker(h, At::Listener(n), text) {
        0 => INVALID_OBJECT,
        id => id,
    }
}

/// CSWSDialog::SendDialogEntry on the step's object (the owner, `this` its dialogue).
///
/// For every player (`player` -1, as CSWSObject::SendDialogEntry always calls it): the entry's
/// speaker (none: 0) and listener; the replies-sent flag cleared; each player shown the entry
/// and given its journal entry; plot XP; the alien
/// voice-over's variant suffix; the client's voice-over (`Host::voice_over`); the last entry
/// speaker; the delay (the entry's Delay with a voice-over or Delay flag, else its
/// reading time, or none in an animated cut, or 0 when its delay came from DelayEntry); the wait
/// flags; Script and Script2; NodeUnskippable and the current entry; then
/// CSWSObject::SendDialogReplies.
///
/// For one player: the current entry (not `entry`) again, its listener then its speaker
/// NodeUnskippable, and their replies when they had gone out.
pub fn send_entry(h: &mut dyn Host, d: &dyn Nodes, player: u32, entry: u32) -> Sent {
    let owner = h.object_id();
    if player != u32::MAX {
        let current = h.get(Field::CurrentEntry);
        let n = NodeAt::Entry(current);
        let listener = entry_listener(h, d, n);
        let Some(speaker) = entry_speaker(h, d, current) else { return Sent::default() };
        h.set(Field::Unskippable, d.unskippable(n));
        let pc = h.get(Field::PcSpeaker);
        let language = h.get(Field::Language) as u8;
        let shown = h.call(Call::ShowEntry { player, owner, speaker, listener, pc, language, entry: current }, At::None);
        let status = Some(shown.extra[0]);
        if shown.extra[0] == 10 {
            return Sent { value: 1, status };
        }
        let mut value = shown.value;
        if value != 0 && h.get(Field::RepliesSent) != 0 {
            value = h.call(Call::SendReplies { obj: owner, player }, At::None).value;
        }
        return Sent { value, status };
    }
    if entry >= d.entry_count() {
        return Sent::default();
    }
    let n = NodeAt::Entry(entry);
    let Some(speaker) = entry_speaker(h, d, entry) else { return Sent::default() };
    let listener = entry_listener(h, d, n);
    h.set(Field::RepliesSent, 0);
    let mut status = None;
    let players = h.players();
    for p in &players {
        let pc = h.get(Field::PcSpeaker);
        let language = h.get(Field::Language) as u8;
        let shown = h.call(Call::ShowEntry { player: p.player, owner, speaker, listener, pc, language, entry }, At::None);
        status = Some(shown.extra[0]);
        if shown.extra[0] == 10 {
            return Sent { value: 1, status };
        }
        let (quest, quest_entry) = d.quest(n);
        h.call(Call::Journal { quest, entry: quest_entry, player: p.player }, At::Quest(n));
    }
    let (plot, percent) = d.plot(n);
    h.call(Call::PlotXp { plot, percent }, At::None);
    // The alien voice-over's variant: its resref gets the second camera angle appended once.
    let exists = h.sound_exists(entry);
    if exists & 2 != 0 && exists & 4 == 0 {
        let second = h.second_angle(entry) as i32;
        h.append_sound(entry, second.to_string().into_bytes());
    }
    let client_speaker = h.client_id(speaker);
    h.call(Call::StartVoice { speaker: client_speaker, entry }, At::None);
    let voiced = h.voice_over(entry);
    if !players.is_empty() {
        h.set(Field::LastEntrySpeaker, speaker);
    }
    let wait = d.wait_flags(n);
    if !voiced && wait & 0x10 == 0 {
        if d.delay_source(n) == u32::MAX {
            if !h.animated_cut() {
                h.call(Call::Delay { obj: owner }, At::EntryDelay { entry, minimum: None });
            } else {
                h.call(Call::SetDelay { obj: owner, seconds: 0 }, At::None);
            }
        } else {
            h.call(Call::Delay { obj: owner }, At::EntryDelay { entry, minimum: Some(0) });
        }
    } else {
        let minimum = d.delay(n);
        h.call(Call::Delay { obj: owner }, At::EntryDelay { entry, minimum: Some(minimum) });
    }
    // An entry's wait flags go on as they are (a reply's are dropped in an animated cut).
    h.call(Call::SetWaitFlags { obj: owner, flags: wait }, At::None);
    node_scripts(h, d, n);
    let unskippable = d.unskippable(n);
    h.set(Field::Unskippable, unskippable);
    h.set(Field::CurrentEntry, entry);
    let value = h.call(Call::ObjSendReplies { obj: owner }, At::None).value;
    Sent { value, status }
}

/// An AnimList participant's object: "PLAYER" the PC
/// speaker (the invalid object without players), "OWNER" the dialogue's owner, "NPC1" and
/// "NPC2" the client party's characters 1 and 2, else the nearest object with the tag (any
/// distance) from `from` (the object SendDialogEntry runs on; SendDialogReplyNode:
/// the dialogue's owner). The names are case sensitive.
fn participant(h: &mut dyn Host, tag: &[u8], from: u32) -> u32 {
    if exo_eq(Some(tag), b"PLAYER") {
        return if h.players().is_empty() { INVALID_OBJECT } else { h.get(Field::PcSpeaker) };
    }
    if exo_eq(Some(tag), b"OWNER") {
        return h.get(Field::Owner);
    }
    if exo_eq(Some(tag), b"NPC1") {
        return h.party_member(1);
    }
    if exo_eq(Some(tag), b"NPC2") {
        return h.party_member(2);
    }
    h.nearest_by_name(from, tag, 0.0)
}

/// A participant as the GUI gets it: its client id and animation, or the invalid object and 0
/// when there is no such object ("Error: dialogue can't find object", built and dropped).
fn shown_participant(h: &mut dyn Host, id: u32, animation: u16) -> (u32, u16) {
    if h.object_class(id) == Class::Missing { (INVALID_OBJECT, 0) } else { (h.client_id(id), animation) }
}

/// Whether the server and the client both have the object ( checks of the
/// listener, speaker and PC speaker): the server's object as a CSWSObject, then the client's.
fn ready(h: &mut dyn Host, id: u32) -> Result<(), ()> {
    if h.as_object(id).is_none() {
        return Err(());
    }
    let client = h.client_id(id);
    if !h.client_object_ready(client) {
        return Err(());
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn show_entry(h: &mut dyn Host, d: &dyn Nodes, player: u32, owner: u32, speaker: u32, listener: u32, pc: u32, language: u8, entry: u32) -> Ret {
    let n = NodeAt::Entry(entry);
    let anims = d.anims(n);
    let count = anims.len();
    let mut ids = vec![0u32; count];
    let mut shown_anims = vec![0u16; count];
    let mut wait = vec![false; count];
    let from = h.object_id();
    for (i, (tag, animation)) in anims.iter().enumerate() {
        let id = participant(h, tag, from);
        let generic = ![&b"PLAYER"[..], b"OWNER", b"NPC1", b"NPC2"].contains(&tag.as_slice());
        if generic {
            wait[i] = !h.gui_lists_tag(tag);
        }
        (ids[i], shown_anims[i]) = shown_participant(h, id, *animation);
    }
    let waiting = |status: u32| Ret { value: 1, extra: [status, 0] };
    let mut status = 0u32;
    for id in [listener, speaker, pc] {
        if id != INVALID_OBJECT {
            if ready(h, id).is_err() {
                return waiting(10);
            }
            status = 0;
        }
    }
    let mut expired = false;
    let now = h.world_time();
    let last = (h.get(Field::SpawnDay), h.get(Field::SpawnMs));
    // SubtractWorldTimes refusing (the time went back) leaves the game's milliseconds
    // uninitialized: 0 here.
    let elapsed = h.subtract_times(now, last).map_or(0, |e| e.1);
    h.set(Field::SpawnDay, now.0);
    h.set(Field::SpawnMs, now.1);
    let left = h.get(Field::SpawnWait);
    if left > 0 {
        if left > elapsed {
            h.set(Field::SpawnWait, left - elapsed);
        } else {
            h.set(Field::SpawnWait, 0);
            expired = true;
        }
    }
    for i in 0..count {
        if !wait[i] {
            continue;
        }
        let client = ids[i];
        let server = h.client_to_server(client);
        let missing = h.as_object(server).is_none() || !h.client_object_ready(client);
        if missing && !expired {
            if h.get(Field::SpawnWait) == 0 {
                h.set(Field::SpawnWait, 1500);
            }
            return waiting(10);
        }
        status = 0;
    }
    let cycled = h.call(Call::NextAngle { second: false }, At::None).value;
    let mut angle = h.node_angle(entry);
    if angle == 0 {
        angle = if h.get(Field::FirstEntry) != 0 { 2 } else { cycled };
        h.set_node_angle(entry, angle);
    }
    h.set(Field::FirstEntry, 0);
    let second = h.call(Call::NextAngle { second: true }, At::None).value;
    h.set_second_angle(entry, second);
    let text = h.node_text(n, language);
    let (items, head) = d.unequip();
    for (on, unequip) in [(items, true), (head, false)] {
        if on == 0 {
            continue;
        }
        let call = |obj| if unequip { Call::Unequip { obj } } else { Call::UnequipHead { obj } };
        for id in [speaker, listener, pc] {
            h.call(call(id), At::None);
        }
        for &client in &ids {
            let id = h.client_to_server(client);
            h.call(call(id), At::None);
        }
    }
    let mut no_vo = d.no_vo(n);
    if h.vo_disabled() == 1 {
        no_vo = 1;
    }
    let exists = h.sound_exists(entry);
    if exists & 2 != 0 || exists & 1 == 0 {
        no_vo = 1;
    }
    let camera: CameraFields = d.camera(n);
    let fade: FadeFields = d.fade(n);
    let gui = EntryGui {
        player,
        owner: h.client_id(owner),
        speaker: h.client_id(speaker),
        listener: h.client_id(listener),
        pc: h.client_id(pc),
        language,
        text,
        ids,
        anims: shown_anims,
        angle,
        camera_id: camera.id,
        cam_height: camera.cam_height,
        target_height: camera.target_height,
        wait_flags: d.wait_flags(n),
        animation: camera.animation,
        fov: camera.fov,
        video_effect: camera.video_effect,
        fade_type: fade.kind,
        fade_color: fade.color,
        fade_delay: fade.delay,
        fade_length: fade.length,
        no_vo,
    };
    h.call(Call::EntryGui(Box::new(gui)), At::None);
    Ret { value: 1, extra: [status, 0] }
}

/// A row of the reply list SendDialogReplies builds for SendDialogReplyNode: a copy of the reply
/// behind a link of the current entry, or the constructed one of slot 0 (link
/// -1: no reply, its text empty; the constructor leaves its fade and a few fields as the heap
/// had them, which a host over the game's memory reads as they are).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Row {
    /// : the entry's link the reply came from (-1: none).
    pub link: i32,
    /// The reply behind the link (its text is the reply's: the copy has the same).
    pub reply: Option<u32>,
    pub listener: Vec<u8>,
    pub camera: CameraFields,
    pub wait_flags: u32,
    pub fade: FadeFields,
    pub anims: Vec<(Vec<u8>, u16)>,
}

impl Row {
    /// The row of `link` of `entry` (a reply link of the loaded dialogue), as
    /// copies it, or the constructed row for a negative link.
    pub fn of(d: &dyn Nodes, entry: u32, link: i32) -> Row {
        if link < 0 {
            return Row { link, camera: Row::constructed_camera(), ..Row::default() };
        }
        let reply = d.link_index(LinkAt::Entry(entry, link as u32));
        let n = NodeAt::Reply(reply);
        Row { link, reply: Some(reply), listener: d.listener(n), camera: d.camera(n), wait_flags: d.wait_flags(n), fade: d.fade(n), anims: d.anims(n) }
    }

    /// camera block: angle, id and heights 0, animation 0x7fff, field of view
    /// -1.0, video effect -1.
    pub fn constructed_camera() -> CameraFields {
        CameraFields { animation: 0x7fff, fov: (-1.0f32).to_bits(), video_effect: u32::MAX, ..CameraFields::default() }
    }
}

fn row_text(h: &mut dyn Host, row: &Row, language: u8) -> Vec<u8> {
    match row.reply {
        Some(reply) => h.node_text(NodeAt::Reply(reply), language),
        None => Vec::new(),
    }
}

/// CSWSDialog::SendDialogReplyNode: a
/// player's replies to their GUI. A list mixing empty and non-empty texts is an error (the
/// GUI's error flag, 0). Else, after the next camera angle of the cycle: each row's text, its
/// listener ("OWNER" the owner; "PLAYER" is looked up and dropped, so none; a tag GetSpeaker
/// finds; client ids), participants, camera (an angle of 0 the cycle's, or 2 for the first
/// replies, on the row's copy only), wait flags and fade; the first-replies flag cleared
/// unequipping (each row's listener and participants, as client ids); then.
/// `obj` is the player's creature; `rows` the list's `active + inactive` rows.
#[allow(clippy::too_many_arguments)]
pub fn reply_node(h: &mut dyn Host, d: &dyn Nodes, player: u32, obj: u32, language: u8, rows: &[Row], active: u32, inactive: u32, entry: u32, ended: u32) -> u32 {
    let shown = (active as usize).saturating_add(inactive as usize).min(rows.len());
    let (mut texted, mut empty) = (false, false);
    for row in &rows[..shown] {
        if row_text(h, row, language).is_empty() {
            empty = true;
        } else {
            texted = true;
        }
    }
    if texted && empty {
        h.call(Call::ReplyListError, At::None);
        return 0;
    }
    // The dialogue's owner as a CSWSObject: the listeners' GetSpeaker and the
    // participants are looked up from it.
    let owner = h.get(Field::Owner);
    let owner_object = h.as_object(owner).is_some();
    let cycled = h.call(Call::NextAngle { second: false }, At::None).value;
    let mut out = Vec::with_capacity(shown);
    for row in &rows[..shown] {
        let text = row_text(h, row, language);
        let mut listener = INVALID_OBJECT;
        if owner_object && !row.listener.is_empty() {
            if row.listener.eq_ignore_ascii_case(b"OWNER") {
                listener = h.client_id(owner);
            } else if row.listener.eq_ignore_ascii_case(b"PLAYER") {
                // GetPlayerCreatureId, its client object's read and dropped.
                let _ = h.player_creature();
            } else if let Some(reply) = row.reply {
                match get_speaker_on(h, At::Listener(NodeAt::Reply(reply)), owner, row.listener.clone()) {
                    0 => {}
                    id => listener = h.client_id(id),
                }
            }
        }
        let mut ids = Vec::with_capacity(row.anims.len());
        let mut anims = Vec::with_capacity(row.anims.len());
        for (tag, animation) in &row.anims {
            let id = participant(h, tag, owner);
            let (shown_id, shown_anim) = shown_participant(h, id, *animation);
            ids.push(shown_id);
            anims.push(shown_anim);
        }
        let mut angle = row.camera.angle;
        if angle == 0 {
            angle = if h.get(Field::FirstReply) != 0 { 2 } else { cycled };
        }
        out.push(GuiRow {
            text,
            link: row.link,
            listener,
            angle,
            camera_id: row.camera.id,
            cam_height: row.camera.cam_height,
            target_height: row.camera.target_height,
            wait_flags: row.wait_flags,
            animation: row.camera.animation,
            fov: row.camera.fov,
            video_effect: row.camera.video_effect,
            fade_type: row.fade.kind,
            fade_color: row.fade.color,
            fade_delay: row.fade.delay,
            fade_length: row.fade.length,
            ids,
            anims,
        });
    }
    h.set(Field::FirstReply, 0);
    let (items, head) = d.unequip();
    for (on, unequip) in [(items, true), (head, false)] {
        if on == 0 {
            continue;
        }
        for row in &out {
            let call = |obj| if unequip { Call::Unequip { obj } } else { Call::UnequipHead { obj } };
            h.call(call(row.listener), At::None);
            for &id in &row.ids {
                h.call(call(id), At::None);
            }
        }
    }
    let client_obj = h.client_id(obj);
    let gui = RepliesGui { player, obj: client_obj, language, rows: out, active, inactive, entry, ended };
    h.call(Call::RepliesGui(Box::new(gui)), At::None);
    1
}
