//! A conversation as CSWSDialog::LoadDialog leaves it in memory, worked out in Rust
//! from the DLG's GFF, and the conversation logic over it that needs no step state: which
//! links pass their conditions, the starting entry, the replies a player is shown and the
//! entry a reply leads to.
//!
//! The loader reads through tsl-world's `gff::Reader`, so it sees exactly what the game's
//! CResGFF readers see (legacy-hook's `View(Tables::of(gff))` in the game, `gff::File` over a
//! file's bytes) and copies LoadDialog's quirks: one "found" flag shared by most reads (only the last read
//! before each check counts), node and link reads in the game's order, a link Index equal to
//! the list's length accepted, DelayReply read but unused (replies get DelayEntry too), the
//! entry array allocated even when empty, and so on.

use tsl_world::gff::{self as gffview, ResList, Reader};

/// A CResRef as it sits in memory: 16 bytes, lowercased by the copy LoadDialog stores with
pub type Res = [u8; 16];

pub const INVALID_OBJECT: u32 = 0x7f00_0000;

/// What ReadFieldCExoLocString read: the strref and each string's language * 2 + gender and
/// text (the field missing: None, the default CExoLocString).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct LocText {
    pub strref: u32,
    pub strings: Vec<(u32, Vec<u8>)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Camera {
    pub listener: Vec<u8>,
    /// +8, CameraAngle. 0 is replaced at run time by the next of the dialogue's camera angles.
    pub angle: u32,
    /// CameraID; -1 unless CameraAngle is 6 (a placed camera).
    pub id: i32,
    pub cam_height: u32,
    pub target_height: u32,
    /// CameraAnimation.
    pub animation: u16,
    /// CamFieldOfView: -1.0 unless found and above 0 (or NaN).
    pub fov: u32,
    /// CamVidEffect (default -1).
    pub video_effect: i32,
}

/// A node's AnimList entry (0xc bytes: CExoString Participant, WORD Animation at +8).
#[derive(Clone, Debug, PartialEq)]
pub struct Anim {
    pub participant: Vec<u8>,
    pub animation: u16,
}

/// A link (0x64 bytes; 0x68 with DisplayInactive in an entry's RepliesList).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Link {
    pub active: Res,
    /// : the entry or reply it leads to.
    pub index: u32,
    pub params: [i32; 5],
    pub active2: Res,
    pub params2: [i32; 5],
    pub not: u8,
    pub not2: u8,
    /// : 0 = both conditions must hold, else either.
    pub logic: i32,
    pub param_str: Vec<u8>,
    pub param_str2: Vec<u8>,
    /// (reply links only): show the reply greyed out when its condition fails.
    pub display_inactive: Option<bool>,
}

/// An entry (0x10c bytes) or reply (0x110) as LoadDialogBase fills it.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// +0: Speaker (an entry's tag; "" = the owner).
    pub speaker: Vec<u8>,
    /// +8: Text (None: not found, the default CExoLocString).
    pub text: Option<LocText>,
    pub script: Res,
    pub params: [i32; 5],
    pub script2: Res,
    pub params2: [i32; 5],
    pub param_str: Vec<u8>,
    pub param_str2: Vec<u8>,
    /// : NodeUnskippable.
    pub unskippable: i32,
    /// : WaitFlags, with bit 2 added when a sound sets the delay and bit 0x10 when Delay
    /// is given.
    pub wait_flags: u32,
    /// : Delay (0xffffffff = from the voice-over or the text), replaced by DelayEntry
    /// when that applies.
    pub delay: u32,
    /// : -1, or 0 when the delay came from DelayEntry without a sound.
    pub delay_source: u32,
    /// : 1 when the node has no voice-over of its own (or an alien one).
    pub no_vo: u32,
    /// : the sound: the alien voice-over from AlienVO.2da, else VO_ResRef.
    pub sound: Res,
    pub quest: Vec<u8>,
    pub quest_entry: u32,
    pub plot_index: i32,
    pub plot_xp: u32,
    pub fade_type: u8,
    pub fade_color: [u32; 3],
    pub fade_length: u32,
    pub fade_delay: u32,
    /// : SoundExists, with bits 1 and 2 for an alien voice-over.
    pub sound_exists: u8,
    /// : AlienRaceNode, Emotion, FacialAnim (the constructor's 0, 4, 0
    /// stay when the node has a sound already, which LoadDialogBase never has: always read).
    pub alien_race: i32,
    pub emotion: i32,
    pub facial_anim: i32,
    pub anims: Vec<Anim>,
    pub camera: Camera,
    /// / : RepliesList of an entry (0x68-byte links) or EntriesList of a reply
    /// (0x64-byte links). Only loaded with LoadDialog's second argument set; the count is
    /// set either way for entries.
    pub links: Vec<Link>,
    /// : the list's count (set even when the links aren't loaded).
    pub link_count: u32,
    /// The node's struct in the GFF (the in-game writer reads Text from it again, for the
    /// stored string lengths the reader view leaves out).
    pub source: u32,
}

/// A StuntList entry (0x18 bytes: CExoString Participant, CResRef StuntModel at +8).
#[derive(Clone, Debug, PartialEq)]
pub struct Stunt {
    pub participant: Vec<u8>,
    pub model: Res,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AngleCycle {
    pub position: u32,
    pub step: u32,
    pub upward: u32,
}

/// How far LoadDialog got: where it failed (the arrays as loaded up to there, which the
/// game then frees with Cleanup), or Done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Failed in the entries: Cleanup, return 0.
    Entries,
    /// Failed in the replies: Cleanup, return 0.
    Replies,
    /// Failed in the starting list: Cleanup, then on to the stunt list with the flag down
    /// (its array made, not filled), return 0.
    Starting,
    Done,
}

/// What LoadDialog leaves (before the Cleanup a failure ends in: see `stage`).
#[derive(Clone, Debug, PartialEq)]
pub struct Dlg {
    /// LoadDialog's result.
    pub ok: bool,
    pub stage: Stage,
    pub links_loaded: bool,
    pub camera_model: Res,
    pub end_conversation: Res,
    pub end_abort: Res,
    pub skippable: u32,
    pub conversation_type: i32,
    pub computer_type: u8,
    pub ambient_track: Res,
    pub unequip_items: u32,
    pub unequip_head_item: u32,
    pub animated_cut: u32,
    pub old_hit_check: u32,
    pub alien_race_owner: i32,
    pub delay_entry: u32,
    /// EntryList's count (+4; the entries as far as they loaded).
    pub entry_count: u32,
    pub entries: Vec<Node>,
    /// Whether the entry array exists (it is allocated even when empty).
    pub entries_allocated: bool,
    pub replies: Vec<Node>,
    pub reply_count: u32,
    pub replies_allocated: bool,
    pub starting: Vec<Link>,
    pub starting_count: u32,
    /// The starting array exists (not for an empty list).
    pub starting_allocated: bool,
    pub stunts: Vec<Stunt>,
    pub stunt_count: u32,
    pub angle_cycle: AngleCycle,
    pub second_cycle: AngleCycle,
}

/// AlienVO.2da and Emotion.2da, as LoadDialogBase reads them (C2DA::GetCExoStringEntry):
/// the text when found.
pub trait AlienVoice {
    /// Emotion.2da's LABEL for the row.
    fn emotion_label(&mut self, emotion: i32) -> Option<Vec<u8>>;
    /// AlienVO.2da's cell for the race (row) and emotion label (column).
    fn voice(&mut self, race: i32, label: &[u8]) -> Option<Vec<u8>>;
}

/// No 2DAs: no alien voice-overs.
pub struct NoAlienVoice;

impl AlienVoice for NoAlienVoice {
    fn emotion_label(&mut self, _: i32) -> Option<Vec<u8>> {
        None
    }
    fn voice(&mut self, _: i32, _: &[u8]) -> Option<Vec<u8>> {
        None
    }
}

/// `tolower` on all 16 bytes (the C locale: ASCII only).
pub fn lowered(mut r: Res) -> Res {
    r.iter_mut().for_each(|b| *b = b.to_ascii_lowercase());
    r
}

/// CResRef::operator=(CExoString const &): the text up to its NUL, at most 16
/// lowercased.
pub fn res_from_text(text: &[u8]) -> Res {
    let mut r = [0u8; 16];
    let text = &text[..text.iter().position(|&b| b == 0).unwrap_or(text.len())];
    let n = text.len().min(16);
    r[..n].copy_from_slice(&text[..n]);
    lowered(r)
}

/// CResRef == "": the first byte is NUL.
pub fn res_empty(r: &Res) -> bool {
    r[0] == 0
}

/// A resref's text, for logs.
pub fn res_text(r: &Res) -> String {
    let end = r.iter().position(|&b| b == 0).unwrap_or(16);
    String::from_utf8_lossy(&r[..end]).into_owned()
}

pub fn angle_cycle(resref: &Res) -> AngleCycle {
    let lowered = lowered(*resref);
    let text = &lowered[..lowered.iter().position(|&b| b == 0).unwrap_or(16)];
    let mut sum = 0u32;
    for (i, &c) in text.iter().enumerate() {
        let c = c as i8 as i32 as u32;
        let power = f64::from(10f64.powi(i as i32) as f32);
        let factor = if (-2_147_483_648.0..2_147_483_648.0).contains(&power) { power as i32 as u32 } else { 0x8000_0000 };
        sum = factor.wrapping_mul(c).wrapping_add(c).wrapping_add(sum);
    }
    AngleCycle { position: sum % 19, step: sum % 5 + 1, upward: sum % 2 }
}

/// LoadDialog's reads, with the flag the game's callers share between them.
struct Load<'a, R: Reader + ?Sized> {
    r: &'a R,
}

const NO_RES: Res = [0; 16];

impl<R: Reader + ?Sized> Load<'_, R> {
    fn int(&self, s: u32, label: &[u8], flag: &mut u32, default: u32) -> u32 {
        let (found, v) = self.r.scalar(gffview::INT, s, label, default);
        *flag = found;
        v
    }
    fn dword(&self, s: u32, label: &[u8], flag: &mut u32, default: u32) -> u32 {
        let (found, v) = self.r.scalar(gffview::DWORD, s, label, default);
        *flag = found;
        v
    }
    fn byte(&self, s: u32, label: &[u8], flag: &mut u32, default: u32) -> u8 {
        let (found, v) = self.r.scalar(gffview::BYTE, s, label, default);
        *flag = found;
        v as u8
    }
    fn word(&self, s: u32, label: &[u8], flag: &mut u32, default: u32) -> u16 {
        let (found, v) = self.r.scalar(gffview::WORD, s, label, default);
        *flag = found;
        v as u16
    }
    fn float(&self, s: u32, label: &[u8], flag: &mut u32) -> u32 {
        let (found, v) = self.r.scalar(gffview::FLOAT, s, label, 0);
        *flag = found;
        gffview::quiet(v)
    }
    fn res(&self, s: u32, label: &[u8], flag: &mut u32) -> Res {
        let (found, v) = self.r.resref(s, label, NO_RES);
        *flag = found;
        lowered(v)
    }
    fn string(&self, s: u32, label: &[u8], flag: &mut u32) -> Vec<u8> {
        let (found, v) = self.r.string(s, label, b"");
        *flag = found;
        v
    }
    fn vector(&self, s: u32, label: &[u8], flag: &mut u32) -> [u32; 3] {
        let (found, v) = self.r.vector(s, label, [0; 12]);
        *flag = found;
        let at = |i: usize| u32::from_le_bytes(v[i * 4..i * 4 + 4].try_into().unwrap_or([0; 4]));
        [at(0), at(1), at(2)]
    }
    fn list(&self, s: u32, label: &[u8]) -> (Option<ResList>, u32) {
        let list = self.r.list(s, label);
        let count = list.as_ref().map_or(0, |l| self.r.list_count(l));
        (list, count)
    }
    fn element(&self, list: &Option<ResList>, i: u32) -> u32 {
        list.as_ref().and_then(|l| self.r.list_element(l, i)).unwrap_or(gffview::NONE)
    }

    /// LoadDialogBase into a fresh node; `ok` is the shared success flag.
    fn node(&self, s: u32, owner_race: i32, delay_entry: u32, ok: &mut u32, voice: &mut dyn AlienVoice) -> Node {
        let mut local = 0u32;
        let (found, strref, strings) = self.r.loc_string(s, b"Text");
        *ok = found;
        let text = (found != 0).then_some(LocText { strref, strings });
        let script = self.res(s, b"Script", &mut local);
        let mut params = [0i32; 5];
        for (i, label) in [&b"ActionParam1"[..], b"ActionParam2", b"ActionParam3", b"ActionParam4", b"ActionParam5"].iter().enumerate() {
            params[i] = self.int(s, label, &mut local, 0) as i32;
        }
        let script2 = self.res(s, b"Script2", &mut local);
        let mut params2 = [0i32; 5];
        for (i, label) in [&b"ActionParam1b"[..], b"ActionParam2b", b"ActionParam3b", b"ActionParam4b", b"ActionParam5b"].iter().enumerate() {
            params2[i] = self.int(s, label, &mut local, 0) as i32;
        }
        let param_str = self.string(s, b"ActionParamStrA", &mut local);
        let param_str2 = self.string(s, b"ActionParamStrB", &mut local);
        let unskippable = self.int(s, b"NodeUnskippable", &mut local, 0) as i32;
        let speaker = self.string(s, b"Speaker", &mut local);
        let mut wait_flags = self.dword(s, b"WaitFlags", &mut local, 0);
        let quest = self.string(s, b"Quest", &mut local);
        let quest_entry = self.dword(s, b"QuestEntry", &mut local, 0);
        let plot_index = self.int(s, b"PlotIndex", &mut local, 0) as i32;
        let plot_xp = self.float(s, b"PlotXPPercentage", &mut local);
        let mut delay = self.dword(s, b"Delay", &mut local, 0);
        let mut fade_found = 0u32;
        let mut fade_type = self.byte(s, b"FadeType", &mut fade_found, 0);
        let mut fade_color = self.vector(s, b"FadeColor", &mut local);
        let mut fade_delay = self.float(s, b"FadeDelay", &mut local);
        let mut fade_length = self.float(s, b"FadeLength", &mut local);
        let mut delay_source = u32::MAX;
        let mut sound = NO_RES;
        let vo = self.res(s, b"VO_ResRef", &mut local);
        let mut sound_exists = self.byte(s, b"SoundExists", &mut local, 0x80);
        // The sound was just cleared, so this always runs.
        let alien_race = self.int(s, b"AlienRaceNode", &mut local, 0) as i32;
        let emotion = self.int(s, b"Emotion", &mut local, 0) as i32;
        let facial_anim = self.int(s, b"FacialAnim", &mut local, 0) as i32;
        let race = if speaker.is_empty() {
            if alien_race > 0 { alien_race } else if owner_race > 0 { owner_race } else { 0 }
        } else if alien_race > 0 {
            alien_race
        } else {
            0
        };
        if race > 0
            && let Some(label) = voice.emotion_label(emotion)
            && let Some(alien) = voice.voice(race, &label)
        {
            sound = res_from_text(&alien);
            if !res_empty(&sound) {
                sound_exists |= 2 | 1;
            }
        }
        let mut no_vo = 0;
        if res_empty(&sound) {
            sound = vo;
            if res_empty(&sound) {
                no_vo = 1;
                sound_exists = 0;
            }
        } else {
            no_vo = 1;
        }
        if delay == u32::MAX {
            if res_empty(&sound) {
                if wait_flags != 0 {
                    delay_source = 0;
                    delay = delay_entry;
                }
            } else {
                delay = delay_entry;
                if wait_flags == 0 {
                    wait_flags |= 2;
                }
            }
        } else {
            wait_flags |= 0x10;
        }
        if fade_type == 1 || fade_type == 2 {
            fade_length = 0;
        }
        if fade_type == 0 || fade_found == 0 {
            fade_type = 0;
            fade_delay = 0;
            fade_length = 0;
            fade_color = [0; 3];
        }
        let (list, count) = self.list(s, b"AnimList");
        let mut anims = Vec::with_capacity(count as usize);
        for i in 0..count {
            let e = self.element(&list, i);
            let participant = self.string(e, b"Participant", ok);
            let animation = self.word(e, b"Animation", ok, 0);
            anims.push(Anim { participant, animation });
        }
        Node {
            speaker,
            text,
            script,
            params,
            script2,
            params2,
            param_str,
            param_str2,
            unskippable,
            wait_flags,
            delay,
            delay_source,
            no_vo,
            sound,
            quest,
            quest_entry,
            plot_index,
            plot_xp,
            fade_type,
            fade_color,
            fade_length,
            fade_delay,
            sound_exists,
            alien_race,
            emotion,
            facial_anim,
            anims,
            camera: self.camera(s),
            links: Vec::new(),
            link_count: 0,
            source: s,
        }
    }

    /// LoadDialogCamera: its own flag.
    fn camera(&self, s: u32) -> Camera {
        let mut found = 0u32;
        let listener = self.string(s, b"Listener", &mut found);
        let angle = self.dword(s, b"CameraAngle", &mut found, 0);
        let mut id = self.int(s, b"CameraID", &mut found, 0) as i32;
        let cam_height = self.float(s, b"CamHeightOffset", &mut found);
        let target_height = self.float(s, b"TarHeightOffset", &mut found);
        let animation = self.word(s, b"CameraAnimation", &mut found, 0);
        let video_effect = self.int(s, b"CamVidEffect", &mut found, u32::MAX) as i32;
        let mut fov = self.float(s, b"CamFieldOfView", &mut found);
        // fcomp against 0.0: kept when greater, or unordered (NaN).
        let value = f32::from_bits(fov);
        if found == 0 || !(value > 0.0 || value.is_nan()) {
            fov = (-1.0f32).to_bits();
        }
        if angle != 6 {
            id = -1;
        }
        Camera { listener, angle, id, cam_height, target_height, animation, fov, video_effect }
    }

    /// The link loader: every read on the shared flag; an Index above `count`
    /// fails the load (equal passes).
    fn link(&self, s: u32, count: u32, ok: &mut u32) -> Link {
        let active = self.res(s, b"Active", ok);
        let mut params = [0i32; 5];
        for (i, label) in [&b"Param1"[..], b"Param2", b"Param3", b"Param4", b"Param5"].iter().enumerate() {
            params[i] = self.int(s, label, ok, 0) as i32;
        }
        let active2 = self.res(s, b"Active2", ok);
        let mut params2 = [0i32; 5];
        for (i, label) in [&b"Param1b"[..], b"Param2b", b"Param3b", b"Param4b", b"Param5b"].iter().enumerate() {
            params2[i] = self.int(s, label, ok, 0) as i32;
        }
        let not = self.byte(s, b"Not", ok, 0);
        let not2 = self.byte(s, b"Not2", ok, 0);
        let logic = self.int(s, b"Logic", ok, 0) as i32;
        let param_str = self.string(s, b"ParamStrA", ok);
        let param_str2 = self.string(s, b"ParamStrB", ok);
        let index = self.dword(s, b"Index", ok, 0);
        if index > count {
            *ok = 0;
        }
        Link { active, index, params, active2, params2, not, not2, logic, param_str, param_str2, display_inactive: None }
    }
}

impl Dlg {
    /// LoadDialog on a GFF whose top-level struct is struct 0, for the dialogue
    /// `resref`; `links` is its second argument (StartConversation passes 1).
    pub fn load(r: &(impl Reader + ?Sized), resref: &Res, links: bool, voice: &mut dyn AlienVoice) -> Dlg {
        let l = Load { r };
        let top = r.top_level().unwrap_or(gffview::NONE);
        let mut ok = 1u32;
        let mut found = 1u32;
        let camera_model = l.res(top, b"CameraModel", &mut found);
        let delay_entry = l.dword(top, b"DelayEntry", &mut ok, 0);
        let _delay_reply = l.dword(top, b"DelayReply", &mut ok, 0);
        let end_conversation = l.res(top, b"EndConversation", &mut found);
        let end_abort = l.res(top, b"EndConverAbort", &mut found);
        let skippable = l.byte(top, b"Skippable", &mut found, 1) as u32;
        let conversation_type = l.int(top, b"ConversationType", &mut found, 0) as i32;
        let computer_type = l.byte(top, b"ComputerType", &mut found, 0);
        let ambient_track = l.res(top, b"AmbientTrack", &mut found);
        let unequip_items = l.byte(top, b"UnequipItems", &mut found, 0) as u32;
        let unequip_head_item = l.byte(top, b"UnequipHItem", &mut found, 0) as u32;
        let animated_cut = l.byte(top, b"AnimatedCut", &mut found, 0) as u32;
        let old_hit_check = l.byte(top, b"OldHitCheck", &mut found, 0) as u32;
        let alien_race_owner = l.int(top, b"AlienRaceOwner", &mut found, 0) as i32;
        let cycle = angle_cycle(resref);
        let mut d = Dlg {
            ok: false,
            stage: Stage::Entries,
            links_loaded: links,
            camera_model,
            end_conversation,
            end_abort,
            skippable,
            conversation_type,
            computer_type,
            ambient_track,
            unequip_items,
            unequip_head_item,
            animated_cut,
            old_hit_check,
            alien_race_owner,
            delay_entry,
            entry_count: 0,
            entries: Vec::new(),
            entries_allocated: false,
            replies: Vec::new(),
            reply_count: 0,
            replies_allocated: false,
            starting: Vec::new(),
            starting_count: 0,
            starting_allocated: false,
            stunts: Vec::new(),
            stunt_count: 0,
            angle_cycle: cycle,
            second_cycle: cycle,
        };
        let (reply_list, reply_count) = l.list(top, b"ReplyList");
        let (entry_list, entry_count) = l.list(top, b"EntryList");
        d.reply_count = reply_count;
        d.entry_count = entry_count;
        d.entries_allocated = true;
        let mut i = 0;
        while ok != 0 && i < entry_count {
            let e = l.element(&entry_list, i);
            let mut node = l.node(e, alien_race_owner, delay_entry, &mut ok, voice);
            let (list, count) = l.list(e, b"RepliesList");
            node.link_count = count;
            if links {
                let mut j = 0;
                while ok != 0 && j < count {
                    let s = l.element(&list, j);
                    let mut link = l.link(s, reply_count, &mut ok);
                    let mut flag = 0;
                    link.display_inactive = Some(l.byte(s, b"DisplayInactive", &mut flag, 0) != 0);
                    node.links.push(link);
                    j += 1;
                }
            }
            d.entries.push(node);
            i += 1;
        }
        if ok == 0 {
            return d;
        }
        d.stage = Stage::Replies;
        if links {
            d.replies_allocated = true;
            let mut i = 0;
            while ok != 0 && i < reply_count {
                let e = l.element(&reply_list, i);
                let mut node = l.node(e, alien_race_owner, delay_entry, &mut ok, voice);
                let (list, count) = l.list(e, b"EntriesList");
                node.link_count = count;
                let mut j = 0;
                while ok != 0 && j < count {
                    let s = l.element(&list, j);
                    node.links.push(l.link(s, entry_count, &mut ok));
                    j += 1;
                }
                d.replies.push(node);
                i += 1;
            }
            if ok == 0 {
                return d;
            }
        } else {
            d.reply_count = 0;
        }
        d.stage = Stage::Starting;
        let (start_list, start_count) = l.list(top, b"StartingList");
        d.starting_count = start_count;
        d.starting_allocated = start_count != 0;
        let mut i = 0;
        while ok != 0 && i < start_count {
            let s = l.element(&start_list, i);
            d.starting.push(l.link(s, entry_count, &mut ok));
            i += 1;
        }
        // On a failure here: Cleanup, and on to the stunts with the flag down (their array is
        // made, not filled).
        let (stunt_list, stunt_count) = l.list(top, b"StuntList");
        d.stunt_count = stunt_count;
        let mut i = 0;
        while i < stunt_count && ok != 0 {
            let s = l.element(&stunt_list, i);
            let participant = l.string(s, b"Participant", &mut ok);
            let model = l.res(s, b"StuntModel", &mut ok);
            d.stunts.push(Stunt { participant, model });
            i += 1;
        }
        d.ok = ok != 0;
        if d.ok {
            d.stage = Stage::Done;
        }
        d
    }

    pub fn node_count(&self) -> usize {
        self.entries.len() + self.replies.len()
    }
}

// --- the conversation logic over a loaded dialogue ------------------------------------------------

/// Which script of a link: Active or Active2.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Which {
    Active,
    Active2,
}

/// Whether a link passes (the same code in GetStartingEntry, SendDialogReplies and
/// HandleReply): each script that is set is run (CheckScript, after its parameters are set)
/// and negated by Not / Not2; no script passes; with both, Logic 0 needs both, else either.
/// `check` runs one script; both run before they are combined.
pub fn link_passes(link: &Link, check: &mut dyn FnMut(Which) -> bool) -> bool {
    let first = (!res_empty(&link.active)).then(|| check(Which::Active) != (link.not != 0));
    let second = (!res_empty(&link.active2)).then(|| check(Which::Active2) != (link.not2 != 0));
    match (first, second) {
        (None, None) => true,
        (Some(a), None) => a,
        (None, Some(b)) => b,
        (Some(a), Some(b)) => {
            if link.logic == 0 {
                a && b
            } else {
                a || b
            }
        }
    }
}

/// Whether an entry's speaker has to be found (GetSpeaker) before a link to it is tested: it
/// names a tag other than the owner's (CExoString::CompareNoCase against the owner's
/// tag, which a null tag never matches).
pub fn needs_speaker(speaker: &[u8], owner_tag: Option<&[u8]>) -> bool {
    !speaker.is_empty() && !owner_tag.is_some_and(|tag| speaker.eq_ignore_ascii_case(tag))
}

/// The reply list SendDialogReplies builds for an entry: the passing links in order, then the
/// failing ones with DisplayInactive, last first. `as_inactive`: a multiplayer conversation's
/// later players see every reply greyed out.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Replies {
    pub active: Vec<u32>,
    pub inactive: Vec<u32>,
}

pub fn replies(entry: &Node, as_inactive: bool, check: &mut dyn FnMut(u32, Which) -> bool) -> Replies {
    let mut out = Replies::default();
    let mut inactive_reversed = Vec::new();
    for (i, link) in entry.links.iter().enumerate() {
        let i = i as u32;
        let passes = link_passes(link, &mut |which| check(i, which));
        if passes {
            if as_inactive {
                inactive_reversed.push(i);
            } else {
                out.active.push(i);
            }
        } else if link.display_inactive == Some(true) {
            inactive_reversed.push(i);
        }
    }
    // Each inactive one went to the end of the array, before the previous one.
    out.inactive = inactive_reversed.into_iter().rev().collect();
    out
}

/// What GetStartingEntry settles on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// No starting link passes: -1, nothing run.
    Nothing,
    /// The entry to begin with.
    Entry(u32),
    /// A one-liner (an entry without replies, or with one reply that ends the conversation,
    /// outside cutscene and computer conversations): it is barked, its scripts (and the
    /// reply's) run, the players are dropped and -1 returned.
    OneLiner { entry: u32, with_reply: Option<u32> },
}

/// The first starting link whose entry's speaker can be found (`speaker_found`, for an entry
/// spoken by a tag) and whose conditions pass. `cutscene_or_computer`: or set.
pub fn starting_entry(
    d: &Dlg,
    cutscene_or_computer: bool,
    owner_tag: Option<&[u8]>,
    speaker_found: &mut dyn FnMut(u32) -> bool,
    check: &mut dyn FnMut(u32, Which) -> bool,
) -> Start {
    for (i, link) in d.starting.iter().enumerate() {
        let Some(entry) = d.entries.get(link.index as usize) else { continue };
        if needs_speaker(&entry.speaker, owner_tag) && !speaker_found(link.index) {
            continue;
        }
        if !link_passes(link, &mut |which| check(i as u32, which)) {
            continue;
        }
        let one_reply = (entry.link_count == 1).then(|| entry.links.first().map(|l| l.index)).flatten();
        if entry.link_count == 0 && !cutscene_or_computer {
            return Start::OneLiner { entry: link.index, with_reply: None };
        }
        if entry.link_count != 1 {
            return Start::Entry(link.index);
        }
        if let Some(reply) = one_reply
            && d.replies.get(reply as usize).is_some_and(|r| r.link_count == 0)
            && !cutscene_or_computer
        {
            return Start::OneLiner { entry: link.index, with_reply: Some(reply) };
        }
        return Start::Entry(link.index);
    }
    Start::Nothing
}

/// The entry a reply leads to (HandleReply's last loop): the first of its links whose entry's
/// speaker can be found and whose conditions pass; None ends the conversation.
pub fn next_entry(
    d: &Dlg,
    reply: u32,
    owner_tag: Option<&[u8]>,
    speaker_found: &mut dyn FnMut(u32) -> bool,
    check: &mut dyn FnMut(u32, Which) -> bool,
) -> Option<u32> {
    let node = d.replies.get(reply as usize)?;
    for (i, link) in node.links.iter().enumerate() {
        if let Some(entry) = d.entries.get(link.index as usize)
            && needs_speaker(&entry.speaker, owner_tag)
            && !speaker_found(link.index)
        {
            continue;
        }
        if link_passes(link, &mut |which| check(i as u32, which)) {
            return Some(link.index);
        }
    }
    None
}

pub const ANGLE_TABLE: [u32; 19] = [1, 3, 1, 3, 2, 2, 1, 3, 1, 2, 1, 2, 1, 3, 2, 3, 1, 1, 1];
pub const SECOND_ANGLE_TABLE: [u32; 19] = [1, 1, 2, 3, 1, 2, 1, 2, 2, 3, 3, 3, 1, 3, 2, 1, 3, 2, 2];

pub fn next_angle(cycle: &mut AngleCycle, table: &[u32; 19]) -> u32 {
    let angle = table[cycle.position as usize % 19];
    let mut p = cycle.position as i32;
    if cycle.upward == 0 {
        p = p.wrapping_sub(cycle.step as i32);
    } else {
        p = p.wrapping_add(cycle.step as i32);
    }
    if p > 18 {
        p = 0;
    }
    if p < 0 {
        p = 18;
    }
    cycle.position = p as u32;
    angle
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use tsl_formats::gff::Gff;
    use tsl_formats::twoda::TwoDA;
    use tsl_formats::{Archive, Install, ResType};

    use super::*;
    use tsl_world::gff::File;

    fn view(bytes: &[u8]) -> File<'_> {
        File::new(bytes).expect("a GFF header")
    }

    struct Tables2da {
        emotion: Option<TwoDA>,
        alien: Option<TwoDA>,
    }

    impl AlienVoice for Tables2da {
        fn emotion_label(&mut self, emotion: i32) -> Option<Vec<u8>> {
            let t = self.emotion.as_ref()?;
            let v = t.get(usize::try_from(emotion).ok()?, "LABEL")?;
            (!v.is_empty() && v != "****").then(|| v.as_bytes().to_vec())
        }
        fn voice(&mut self, race: i32, label: &[u8]) -> Option<Vec<u8>> {
            let t = self.alien.as_ref()?;
            let v = t.get(usize::try_from(race).ok()?, std::str::from_utf8(label).ok()?)?;
            (!v.is_empty() && v != "****").then(|| v.as_bytes().to_vec())
        }
    }

    fn res(text: &str) -> Res {
        res_from_text(text.as_bytes())
    }

    #[test]
    fn angle_cycles() {
        let c = angle_cycle(&res("a"));
        assert_eq!((c.position, c.step, c.upward), ((97 * 2) % 19, (97 * 2) % 5 + 1, 0));
        let long = angle_cycle(&res("abcdefghijklmnop"));
        assert!(long.position < 19 && (1..=5).contains(&long.step) && long.upward < 2);
        // Characters from the eleventh on multiply by the integer indefinite: what the game
        // loaded for these (sithspawn_dlg in 101PER, the others in 201TEL).
        for (name, game) in [("sithspawn_dlg", (18, 3, 0)), ("airport_tarsis", (5, 1, 1)), ("czerkaofficer", (8, 2, 1))] {
            let c = angle_cycle(&res(name));
            assert_eq!((c.position, c.step, c.upward), game, "{name}");
        }
        let mut cycle = AngleCycle { position: 17, step: 3, upward: 1 };
        let table: [u32; 19] = std::array::from_fn(|i| i as u32);
        assert_eq!(next_angle(&mut cycle, &table), 17);
        assert_eq!(cycle.position, 0);
        let mut down = AngleCycle { position: 1, step: 2, upward: 0 };
        next_angle(&mut down, &table);
        assert_eq!(down.position, 18);
    }

    #[test]
    fn link_logic() {
        let mut link = Link::default();
        assert!(link_passes(&link, &mut |_| false), "no scripts pass");
        link.active = res("c_a");
        assert!(!link_passes(&link, &mut |_| false));
        link.not = 1;
        assert!(link_passes(&link, &mut |_| false));
        link.not = 0;
        link.active2 = res("c_b");
        // Logic 0: both.
        assert!(!link_passes(&link, &mut |w| w == Which::Active));
        link.logic = 1;
        assert!(link_passes(&link, &mut |w| w == Which::Active));
        // Both scripts run even when the first decides it.
        let mut ran = Vec::new();
        link_passes(&link, &mut |w| {
            ran.push(w);
            true
        });
        assert_eq!(ran, [Which::Active, Which::Active2]);
    }

    #[test]
    fn reply_order() {
        let link = |cond: &str, inactive: bool| Link { active: res(cond), display_inactive: Some(inactive), ..Link::default() };
        let mut entry = Dlg::load(&view(&tiny()), &res("tiny"), true, &mut NoAlienVoice).entries[0].clone();
        entry.links = vec![link("pass", false), link("fail", true), link("pass", true), link("fail", false), link("fail", true)];
        let check = &mut |i: u32, _| entry_link_name(i) == "pass";
        fn entry_link_name(i: u32) -> &'static str {
            ["pass", "fail", "pass", "fail", "fail"][i as usize]
        }
        let r = replies(&entry, false, check);
        assert_eq!(r.active, [0, 2]);
        assert_eq!(r.inactive, [4, 1], "greyed-out replies come last, in reverse");
        let later = replies(&entry, true, &mut |i: u32, _| entry_link_name(i) == "pass");
        assert!(later.active.is_empty());
        assert_eq!(later.inactive, [4, 2, 1, 0]);
    }

    /// A minimal DLG: one entry, no replies.
    fn tiny() -> Vec<u8> {
        use tsl_formats::ResRef;
        use tsl_formats::gff::{Field, LocString, Struct, Value};
        let f = |label: &str, value: Value| Field { label: label.into(), value };
        let entry = Struct {
            id: 0,
            fields: vec![
                f("Text", Value::LocString(LocString { strref: Some(12), strings: vec![] })),
                f("Speaker", Value::String(String::new())),
                f("Delay", Value::Dword(u32::MAX)),
                f("WaitFlags", Value::Dword(0)),
                f("RepliesList", Value::List(vec![])),
            ],
        };
        let start = Struct { id: 0, fields: vec![f("Index", Value::Dword(0)), f("Active", Value::ResRef(ResRef::new("")))] };
        let root = Struct {
            id: u32::MAX,
            fields: vec![
                f("DelayEntry", Value::Dword(0)),
                f("DelayReply", Value::Dword(0)),
                f("EntryList", Value::List(vec![entry])),
                f("ReplyList", Value::List(vec![])),
                f("StartingList", Value::List(vec![start])),
            ],
        };
        Gff { file_type: "DLG ".into(), root }.write()
    }

    #[test]
    fn loads_a_minimal_dialogue() {
        let d = Dlg::load(&view(&tiny()), &res("tiny"), true, &mut NoAlienVoice);
        // A starting link lacks Param1 and the rest: the shared flag ends on Index, found.
        assert!(d.ok, "{d:#?}");
        assert_eq!(d.entries.len(), 1);
        assert_eq!(d.entries[0].text, Some(LocText { strref: 12, strings: vec![] }));
        assert_eq!(d.entries[0].no_vo, 1);
        assert_eq!(d.entries[0].camera.fov, (-1.0f32).to_bits());
        assert_eq!(d.entries[0].camera.id, -1);
        assert_eq!(d.skippable, 1, "Skippable defaults to 1");
        let mut found = |_| true;
        assert_eq!(starting_entry(&d, false, None, &mut found, &mut |_, _| true), Start::OneLiner { entry: 0, with_reply: None });
        assert_eq!(starting_entry(&d, true, None, &mut found, &mut |_, _| true), Start::Entry(0));
    }

    /// The loader's fields against tsl-formats' own parse of the same file (an independent
    /// reader): a mistyped label would read a default here.
    fn check_against_tsl_formats(name: &str, bytes: &[u8], d: &Dlg) {
        use tsl_formats::gff::Value;
        let gff = Gff::parse(bytes).unwrap();
        let root = &gff.root;
        let list = |s: &tsl_formats::gff::Struct, label: &str| -> Vec<tsl_formats::gff::Struct> {
            match s.get(label) {
                Some(Value::List(l)) => l.clone(),
                _ => Vec::new(),
            }
        };
        let resref = |s: &tsl_formats::gff::Struct, label: &str| -> Res {
            match s.get(label) {
                Some(Value::ResRef(r)) => res_from_text(r.as_str().as_bytes()),
                _ => [0; 16],
            }
        };
        let string = |s: &tsl_formats::gff::Struct, label: &str| -> Vec<u8> {
            match s.get(label) {
                Some(Value::String(t)) => t.as_bytes().iter().copied().take_while(|&b| b != 0).collect(),
                _ => Vec::new(),
            }
        };
        let int = |s: &tsl_formats::gff::Struct, label: &str| -> i64 {
            match s.get(label) {
                Some(Value::Int(v)) => *v as i64,
                Some(Value::Dword(v)) => *v as i64,
                Some(Value::Byte(v)) => *v as i64,
                Some(Value::Word(v)) => *v as i64,
                _ => 0,
            }
        };
        let entries = list(root, "EntryList");
        let replies = list(root, "ReplyList");
        assert_eq!(d.entries.len(), entries.len(), "{name}");
        assert_eq!(d.replies.len(), replies.len(), "{name}");
        assert_eq!(d.end_conversation, resref(root, "EndConversation"), "{name}");
        assert_eq!(d.end_abort, resref(root, "EndConverAbort"), "{name}");
        assert_eq!(d.ambient_track, resref(root, "AmbientTrack"), "{name}");
        assert_eq!(d.conversation_type as i64, int(root, "ConversationType"), "{name}");
        for (kind, nodes, structs, links_label) in [("entry", &d.entries, &entries, "RepliesList"), ("reply", &d.replies, &replies, "EntriesList")] {
            for (i, (n, s)) in nodes.iter().zip(structs.iter()).enumerate() {
                let at = || format!("{name} {kind} {i}");
                assert_eq!(n.script, resref(s, "Script"), "{}", at());
                assert_eq!(n.script2, resref(s, "Script2"), "{}", at());
                assert_eq!(n.speaker, string(s, "Speaker"), "{}", at());
                assert_eq!(n.quest, string(s, "Quest"), "{}", at());
                assert_eq!(n.param_str, string(s, "ActionParamStrA"), "{}", at());
                assert_eq!(n.param_str2, string(s, "ActionParamStrB"), "{}", at());
                assert_eq!(n.params[0] as i64, int(s, "ActionParam1"), "{}", at());
                assert_eq!(n.params2[4] as i64, int(s, "ActionParam5b"), "{}", at());
                assert_eq!(n.camera.listener, string(s, "Listener"), "{}", at());
                assert_eq!(n.camera.angle as i64, int(s, "CameraAngle"), "{}", at());
                assert_eq!(n.emotion as i64, int(s, "Emotion"), "{}", at());
                assert_eq!(n.anims.len(), list(s, "AnimList").len(), "{}", at());
                if let Some(Value::LocString(loc)) = s.get("Text") {
                    let text = n.text.as_ref().expect("Text read");
                    assert_eq!(text.strref, loc.strref.unwrap_or(u32::MAX), "{}", at());
                }
                let links = list(s, links_label);
                assert_eq!(n.link_count as usize, links.len(), "{}", at());
                for (j, (l, ls)) in n.links.iter().zip(links.iter()).enumerate() {
                    let at = || format!("{name} {kind} {i} link {j}");
                    assert_eq!(l.index as i64, int(ls, "Index"), "{}", at());
                    assert_eq!(l.active, resref(ls, "Active"), "{}", at());
                    assert_eq!(l.active2, resref(ls, "Active2"), "{}", at());
                    assert_eq!(l.not as i64, int(ls, "Not"), "{}", at());
                    assert_eq!(l.not2 as i64, int(ls, "Not2"), "{}", at());
                    assert_eq!(l.logic as i64, int(ls, "Logic"), "{}", at());
                    assert_eq!(l.params[0] as i64, int(ls, "Param1"), "{}", at());
                    assert_eq!(l.params2[4] as i64, int(ls, "Param5b"), "{}", at());
                    assert_eq!(l.param_str, string(ls, "ParamStrA"), "{}", at());
                    assert_eq!(l.param_str2, string(ls, "ParamStrB"), "{}", at());
                    if kind == "entry" {
                        assert_eq!(l.display_inactive.map(|b| b as i64), Some(int(ls, "DisplayInactive")), "{}", at());
                    }
                }
            }
        }
        let starting = list(root, "StartingList");
        assert_eq!(d.starting.len(), starting.len(), "{name}");
        for (l, ls) in d.starting.iter().zip(starting.iter()) {
            assert_eq!(l.index as i64, int(ls, "Index"), "{name} start");
            assert_eq!(l.active, resref(ls, "Active"), "{name} start");
        }
    }

    /// Every DLG in the install loads (as the game would: some don't) and its graph is
    /// consistent: every link that loaded points inside its list.
    #[test]
    fn every_dialogue_in_the_install() {
        let Some(install) = crate::game_dir().and_then(|dir| Install::open(dir).ok()) else {
            eprintln!("no install: skipped");
            return;
        };
        let dlg = ResType::from_extension("dlg").unwrap();
        let tda = ResType::from_extension("2da").unwrap();
        let table = |name: &str| install.bif_resource(name, tda).ok().flatten().and_then(|b| TwoDA::parse(&b).ok());
        let mut voice = Tables2da { emotion: table("emotion"), alien: table("alienvo") };
        let mut seen = BTreeMap::new();
        for path in install.archive_paths().unwrap_or_default() {
            let Ok(archive) = Archive::open(&path) else { continue };
            for e in archive.entries.iter().filter(|e| e.restype == dlg) {
                if let Ok(bytes) = archive.read(e) {
                    seen.entry(e.resref.as_str().to_ascii_lowercase()).or_insert(bytes);
                }
            }
        }
        for bif in &install.bifs {
            for e in bif.entries.iter().filter(|e| e.restype == dlg) {
                if let Ok(bytes) = bif.read(e) {
                    seen.entry(e.resref.as_str().to_ascii_lowercase()).or_insert(bytes);
                }
            }
        }
        let (mut ok, mut failed, mut nodes, mut links, mut alien) = (0, 0, 0, 0, 0);
        for (name, bytes) in &seen {
            if Gff::parse(bytes).is_err() || bytes.len() < 0x38 {
                continue;
            }
            let d = Dlg::load(&view(bytes), &res(name), true, &mut voice);
            if !d.ok {
                failed += 1;
                continue;
            }
            ok += 1;
            check_against_tsl_formats(name, bytes, &d);
            nodes += d.node_count();
            for e in &d.entries {
                for l in &e.links {
                    assert!(l.index as usize <= d.replies.len(), "{name}: reply link {}", l.index);
                    links += 1;
                }
                alien += (e.sound_exists & 2 != 0) as usize;
            }
            for r in &d.replies {
                for l in &r.links {
                    assert!(l.index as usize <= d.entries.len(), "{name}: entry link {}", l.index);
                    links += 1;
                }
            }
            assert_eq!(d.starting.len(), d.starting_count as usize);
            assert_eq!(d.stunts.len(), d.stunt_count as usize);
        }
        eprintln!("{} dialogues: {ok} load, {failed} don't; {nodes} nodes, {links} links, {alien} entries with alien voice-overs", seen.len());
        assert!(ok > 1000, "{ok} loaded");
    }
}
