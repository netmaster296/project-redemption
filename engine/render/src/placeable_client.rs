//! CSWCPlaceable, the client's placeable: what a placeable shows and plays
//! without a window. The pure core the scene calls (`PlaceableClient`), over `object_anim.rs`'s
//! CSWCObject animation state and the `AnimBase` the scene implements.
//!
//! - the constructor: the animation shown is 0x275c (closed), the appearance -1
//! - AIUpdate: the milliseconds since the last AIUpdate (SubtractWorldTimes' time part)
//! are kept; a non-zero fade countdown goes down by them (to 0
//! when they are as many or more); then AnimationUpdate; then FadeObject (not here)
//! - AnimationUpdate: a fire-and-forget animation showing runs its time down by the
//! milliseconds; below 0 the looping animation is set again (SetAnimation with it, 0, 0). A
//! looping animation showing lets the first queued one play (flag 1, once): the number shown
//! a position/orientation reset for a cutscene animation played out of place (flag 2), the
//! time left set, the entry removed. For the transitions 0x138 (close2open: no sound), 0x139
//! (open2close: `closed`), 0x132 (die: `destroyed`), 0x13a and 0x13b (on2off, off2on: `used`)
//! the placeable's SoundAppType row of placeables.2da picks a row of placeableobjsnds.2da, whose
//! column names the sound, played at the placeable's position (Play3DOneShotSound, group 0x16)
//! - SetAnimation: taken only while the server placeable holds no animation
//! lock; 0x132 and 0x2758 first remove the light; then CSWCObject::SetAnimation
//! - AddFireAndForgetAnimation: the animation's length over the speed, cut toward zero
//! - LoadModel: the head-hit height is the z of the model's node
//! `<model name without its first four characters>_head_hit`, else 1.5
//! - SetAppearance: the Gob's flag 0x90 is `HitCheck == 0` (a missing cell is 0); the
//! NonCull cell is read and dropped
//! - GetCanSeeHeight: placeables.2da CanSeeHeight, 1.5 where the cell is missing
//! - LoadLight and RemoveLight: a placeables.2da LightColor row makes the
//! "fx_placeable01"/"placeablelight" object; no placeables.2da row of the install has one.
//!
//! The server-to-client numbers of the placeable's anim base and
//! its play flags are here too: they decide what row and what channel it plays.

use crate::client_anim::AnimBase;
use crate::object_anim::{Kind, ObjectAnim, Table};
use tsl_formats::twoda::TwoDA;

/// The animation a new placeable shows: closed.
pub const INITIAL: u16 = 0x275c;
/// Play3DOneShotSound's priority group for the placeable's and the door's transitions.
pub const SOUND_GROUP: u32 = 0x16;
/// GetCanSeeHeight's default and LoadModel's head-hit height without the node.
pub const DEFAULT_HEIGHT: f32 = 1.5;

/// CSWCAnimBasePlaceable::ServerToClientAnimation: the animations.2da row a server
/// number plays (numbers it doesn't list are rows already).
pub fn server_to_client(id: u16) -> u16 {
    match id {
        10000 => 0x130,
        0x271e | 0x275d | 0x27e5..=0x27e8 => 0x131,
        0x2758 => 0x133,
        0x2759 => 0x134,
        0x275a => 0x135,
        0x275b => 0x136,
        0x275c => 0x137,
        0x277a => 0x13c,
        0x277b => 0x13d,
        0x277c => 0x13e,
        0x277e => 0x13f,
        0x277f => 0x140,
        0x2780 => 0x141,
        0x2781 => 0x142,
        0x2782 => 0x143,
        0x2783 => 0x144,
        0x2784 => 0x145,
        _ => id,
    }
}

/// What CSWCAnimBasePlaceable::SetAnimation hands the Gob: the flags of its
/// PlayAnimation (0 loops, 1 plays once; `None` is the empty name with speed 1 and flags 0: the
/// Gob's default) and the value the engine returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Play {
    pub flags: u32,
    pub named: bool,
    pub returns: bool,
}

pub fn play_of(id: u16) -> Play {
    // The server numbers 0x2758..0x275c loop and report 0.
    if id < 0x275d {
        if id > 0x2757 {
            return Play { flags: 0, named: true, returns: false };
        }
        if id < 0x2711 {
            if id == 0x132 || (0x138..0x13c).contains(&id) {
                return Play { flags: 1, named: true, returns: true };
            }
        } else if id == 0x271e {
            return Play { flags: 1, named: true, returns: true };
        }
    } else {
        match id {
            0x275d | 0x27e5..=0x27e8 => return Play { flags: 1, named: true, returns: true },
            0x277a..=0x277c | 0x277e..=0x2784 => return Play { flags: 0, named: true, returns: true },
            _ => {}
        }
    }
    if !(1000..=0x52f).contains(&id) {
        if !(0x578..=0x6bf).contains(&id) {
            return Play { flags: 0, named: false, returns: true };
        }
        return Play { flags: 0, named: true, returns: true };
    }
    Play { flags: 1, named: true, returns: true }
}

/// CSWCAnimBasePlaceable::GetAnimationName for the numbers below 1000 or above 0x6bf:
/// the row's `name`, else "default". The cutscene numbers (1000..0x6bf) build "cutscene"-style
/// names from a prefix and the number: `None` here (the prefixes are the viewer's cutscene code).
pub fn animation_name(t: &Table, id: u16) -> Option<String> {
    let name = t.name(server_to_client(id));
    if !name.is_empty() {
        return Some(name.to_string());
    }
    if !(1000..=0x6bf).contains(&id) { Some("default".to_string()) } else { None }
}

/// A placeable's sound for the transition that just started: the column of placeableobjsnds.2da
/// None where the animation has none (0x138) or the
/// cell is empty.
pub fn transition_sound_column(id: u16) -> Option<&'static str> {
    match id {
        0x139 => Some("closed"),
        0x132 => Some("destroyed"),
        0x13a | 0x13b => Some("used"),
        _ => None,
    }
}

/// One thing the scene does for the placeable this frame.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Play3DOneShotSound(resref, position, height, group).
    OneShot { resref: String, position: [f32; 3], height: f32, group: u32 },
}

/// The sound a transition plays: `sound_app_type` is the placeables.2da cell (an int), the table
/// placeableobjsnds.2da. None when either is missing or the cell is empty.
pub fn transition_sound(id: u16, sound_app_type: Option<i32>, sounds: &TwoDA) -> Option<String> {
    let column = transition_sound_column(id)?;
    let row = usize::try_from(sound_app_type?).ok()?;
    sounds.get(row, column).map(str::to_string)
}

/// GetCanSeeHeight: placeables.2da CanSeeHeight, else 1.5.
pub fn can_see_height(placeables: &TwoDA, appearance: usize) -> f32 {
    placeables.get(appearance, "CanSeeHeight").and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(DEFAULT_HEIGHT)
}

/// SetAppearance's HitCheck: the value handed to the Gob's virtual method (`HitCheck == 0`).
pub fn hit_check_off(placeables: &TwoDA, appearance: usize) -> bool {
    placeables.get(appearance, "HitCheck").and_then(|v| v.trim().parse::<i32>().ok()).unwrap_or(0) == 0
}

/// LoadModel's node name: the model's name without its first four characters (the "plc_" or
/// "l_"-style prefix; SubString(4, -1)), then "_head_hit".
pub fn head_hit_node(model: &str) -> String {
    let rest: String = model.chars().skip(4).collect();
    format!("{rest}_head_hit")
}

/// LoadModel's : the node's z, 1.5 where the model has none.
pub fn head_hit_height(node_z: Option<f32>) -> f32 {
    node_z.unwrap_or(DEFAULT_HEIGHT)
}

/// LoadLight's parameters when placeables.2da has a LightColor row (lightcolor.2da's index).
#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    /// NewCAurObject("fx_placeable01", "placeablelight").
    pub model: &'static str,
    /// lightcolor.2da's RED, GREEN, BLUE (0 where a cell is missing).
    pub color: [f32; 3],
    /// LightOffsetX/Y/Z, 0, 0 and 3.0 where missing, added to the "root" node's position.
    pub offset: [f32; 3],
}

/// LoadLight's decisions: None where the row has no LightColor (the function returns
/// 1 and does nothing), else the light. `lightcolors` is lightcolor.2da.
pub fn light_for(placeables: &TwoDA, appearance: usize, lightcolors: &TwoDA) -> Option<Light> {
    let row = placeables.get(appearance, "LightColor")?.trim().parse::<usize>().ok()?;
    let cell = |c: &str| lightcolors.get(row, c).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.0);
    let off = |c: &str, default: f32| placeables.get(appearance, c).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(default);
    Some(Light { model: "fx_placeable01", color: [cell("RED"), cell("GREEN"), cell("BLUE")], offset: [off("LightOffsetX", 0.0), off("LightOffsetY", 0.0), off("LightOffsetZ", 3.0)] })
}

/// The client placeable.
#[derive(Clone, Debug)]
pub struct PlaceableClient {
    pub anim: ObjectAnim,
    /// CSWCObject_data : the fade countdown AIUpdate runs down.
    pub fade_ms: u32,
    /// : the placeables.2da row (-1 before SetAppearance).
    pub appearance: i32,
    /// The placeable's position, where its sounds play.
    pub position: [f32; 3],
    /// placeables.2da SoundAppType, read when a transition plays.
    pub sound_app_type: Option<i32>,
    /// The server placeable's : an animation lock, set while it holds the animation.
    pub server_locked: bool,
    /// The light object: LoadLight made it.
    pub light: Option<Light>,
    pub head_hit: f32,
}

impl PlaceableClient {
    /// CSWCPlaceable::CSWCPlaceable.
    pub fn new(position: [f32; 3]) -> PlaceableClient {
        PlaceableClient { anim: ObjectAnim::new(Kind::Placeable, INITIAL, server_to_client), fade_ms: 0, appearance: -1, position, sound_app_type: None, server_locked: false, light: None, head_hit: DEFAULT_HEIGHT }
    }

    /// AIUpdate's countdown: `dt_ms` is the time since the last update. A fade
    /// countdown that is not 0 loses `dt_ms` (to 0 when that is as much).
    pub fn ai_update_clock(&mut self, dt_ms: u32) {
        self.anim.dt_ms = dt_ms;
        if self.fade_ms != 0 {
            self.fade_ms = self.fade_ms.saturating_sub(dt_ms);
        }
    }

    /// CSWCPlaceable::AnimationUpdate. `sounds` is placeableobjsnds.2da.
    pub fn animation_update<B: AnimBase>(&mut self, base: &mut B, t: &Table, sounds: Option<&TwoDA>) -> Vec<Effect> {
        let mut effects = Vec::new();
        if self.anim.showing_fire_and_forget(t) {
            self.anim.remaining = self.anim.remaining.wrapping_sub(self.anim.dt_ms as i32);
            if self.anim.remaining < 0 {
                let looping = self.anim.looping;
                self.set_animation(looping, false, base, t);
            }
        }
        if t.looping(self.anim.current, self.anim.map)
            && let Some((id, speed, time)) = self.anim.top()
        {
            self.anim.current = id;
            if self.anim.out_of_place {
                // The Gob back on its place (position and orientation restored), the looping
                // animation set again.
                self.anim.out_of_place = false;
                base.out_of_place(false);
                self.anim.abort_fire_forget(false, base, t);
            }
            if crate::client_anim::play_out_of_place(id) {
                self.anim.out_of_place = true;
                self.anim.cutscene_lock = true;
                base.out_of_place(true);
            }
            base.play(id, speed, 1, 0.0);
            self.anim.remaining = time as i32;
            self.anim.remove_top();
            if let Some(sounds) = sounds
                && let Some(resref) = transition_sound(id, self.sound_app_type, sounds)
            {
                effects.push(Effect::OneShot { resref, position: self.position, height: 0.0, group: SOUND_GROUP });
            }
        }
        effects
    }

    /// CSWCPlaceable::SetAnimation: refused while the server placeable holds the
    /// animation; 0x132 and 0x2758 put the light out first.
    pub fn set_animation<B: AnimBase>(&mut self, id: u16, keep: bool, base: &mut B, t: &Table) -> bool {
        if self.server_locked {
            return true;
        }
        if id == 0x132 || id == 0x2758 {
            self.remove_light();
        }
        self.anim.set_animation(id, keep, base, t)
    }

    /// CSWCPlaceable::AddFireAndForgetAnimation.
    pub fn add_fire_forget<B: AnimBase>(&mut self, id: u16, base: &mut B) {
        self.anim.add_fire_forget(id, base);
    }

    /// (RemoveLight): the light object goes.
    pub fn remove_light(&mut self) {
        self.light = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Base {
        played: Vec<(u16, f32, u32)>,
        outs: Vec<bool>,
    }
    impl AnimBase for Base {
        fn has(&self, _id: u16) -> bool {
            true
        }
        fn length_ms(&self, _id: u16) -> f32 {
            1000.0
        }
        fn time_ms(&self, _id: u16) -> f32 {
            0.0
        }
        fn play(&mut self, id: u16, speed: f32, flags: u32, _start: f32) {
            self.played.push((id, speed, flags));
        }
        fn overlay(&mut self, _id: u16, _speed: f32, _flags: u32) {}
        fn out_of_place(&mut self, on: bool) {
            self.outs.push(on);
        }
    }

    fn rows() -> Table {
        let mut t = TwoDA::new(["name", "looping", "fireforget", "stationary"].map(String::from).to_vec());
        for row in 0..0x200u32 {
            let (name, looping, ff) = match row {
                0x130 => ("default", 1, 0),
                0x137 => ("close", 1, 0),
                0x136 => ("open", 1, 0),
                0x138..=0x13b => ("trans", 0, 1),
                _ => ("****", 0, 0),
            };
            t.push_row(row.to_string(), vec![name.into(), looping.to_string(), ff.to_string(), "1".into()]);
        }
        Table::new(&t)
    }

    fn sounds() -> TwoDA {
        let mut t = TwoDA::new(["label", "opened", "closed", "destroyed", "used"].map(String::from).to_vec());
        t.push_row("0", ["A", "", "", "", ""].map(String::from).to_vec());
        t.push_row("1", ["B", "b_open", "b_close", "b_dead", "b_used"].map(String::from).to_vec());
        t
    }

    #[test]
    fn the_anim_base_numbers_and_flags_are_expected() {
        // switch.
        assert_eq!(server_to_client(10000), 0x130);
        assert_eq!(server_to_client(0x271e), 0x131);
        assert_eq!(server_to_client(0x27e8), 0x131);
        assert_eq!(server_to_client(0x2758), 0x133);
        assert_eq!(server_to_client(0x275c), 0x137);
        assert_eq!(server_to_client(0x277e), 0x13f);
        assert_eq!(server_to_client(0x2784), 0x145);
        assert_eq!(server_to_client(0x277d), 0x277d);
        assert_eq!(server_to_client(0x138), 0x138);
        // : the loops that report 0, the once ones, the 0x277a group, the cutscene numbers.
        assert_eq!(play_of(0x2759), Play { flags: 0, named: true, returns: false });
        assert_eq!(play_of(0x275c), Play { flags: 0, named: true, returns: false });
        assert_eq!(play_of(0x132), Play { flags: 1, named: true, returns: true });
        assert_eq!(play_of(0x13b), Play { flags: 1, named: true, returns: true });
        assert_eq!(play_of(0x13c), Play { flags: 0, named: false, returns: true });
        assert_eq!(play_of(0x271e), Play { flags: 1, named: true, returns: true });
        assert_eq!(play_of(0x27e6), Play { flags: 1, named: true, returns: true });
        assert_eq!(play_of(0x277b), Play { flags: 0, named: true, returns: true });
        assert_eq!(play_of(1000), Play { flags: 1, named: true, returns: true });
        assert_eq!(play_of(0x52f), Play { flags: 1, named: true, returns: true });
        assert_eq!(play_of(0x578), Play { flags: 0, named: true, returns: true });
        assert_eq!(play_of(0x6bf), Play { flags: 0, named: true, returns: true });
        assert_eq!(play_of(0x6c0), Play { flags: 0, named: false, returns: true });
        assert_eq!(play_of(10000), Play { flags: 0, named: false, returns: true });
    }

    #[test]
    fn which_transitions_have_a_sound() {
        // compare chain: 0x138 none; closed, destroyed, used.
        assert_eq!(transition_sound_column(0x138), None);
        assert_eq!(transition_sound_column(0x139), Some("closed"));
        assert_eq!(transition_sound_column(0x132), Some("destroyed"));
        assert_eq!(transition_sound_column(0x13a), Some("used"));
        assert_eq!(transition_sound_column(0x13b), Some("used"));
        assert_eq!(transition_sound_column(0x134), None);
        let s = sounds();
        assert_eq!(transition_sound(0x139, Some(1), &s).as_deref(), Some("b_close"));
        assert_eq!(transition_sound(0x13b, Some(1), &s).as_deref(), Some("b_used"));
        assert_eq!(transition_sound(0x139, Some(0), &s), None, "an empty cell");
        assert_eq!(transition_sound(0x139, None, &s), None, "no SoundAppType");
        assert_eq!(transition_sound(0x139, Some(-1), &s), None);
        assert_eq!(transition_sound(0x139, Some(9), &s), None, "no such row");
    }

    #[test]
    fn the_fade_countdown_runs_down_to_zero() {
        let mut p = PlaceableClient::new([0.0; 3]);
        p.ai_update_clock(40);
        assert_eq!(p.fade_ms, 0, "a 0 countdown stays 0");
        p.fade_ms = 100;
        p.ai_update_clock(40);
        assert_eq!(p.fade_ms, 60);
        p.ai_update_clock(60);
        assert_eq!(p.fade_ms, 0, "as many milliseconds as are left: 0, not wrapped");
        p.fade_ms = 10;
        p.ai_update_clock(5000);
        assert_eq!(p.fade_ms, 0);
        assert_eq!(p.anim.dt_ms, 5000);
    }

    #[test]
    fn a_queued_transition_plays_once_with_its_sound_and_hands_back_to_the_loop() {
        let t = rows();
        let s = sounds();
        let mut base = Base { played: vec![], outs: vec![] };
        let mut p = PlaceableClient::new([1.0, 2.0, 3.0]);
        p.sound_app_type = Some(1);
        p.anim.current = 0x136;
        p.anim.looping = 0x136;
        p.anim.now = 5;
        p.add_fire_forget(0x139, &mut base);
        assert_eq!(p.anim.queue[0].time, 1000);
        p.anim.dt_ms = 16;
        let effects = p.animation_update(&mut base, &t, Some(&s));
        assert_eq!(base.played, vec![(0x139, 1.0, 1)]);
        assert_eq!(effects, vec![Effect::OneShot { resref: "b_close".into(), position: [1.0, 2.0, 3.0], height: 0.0, group: 0x16 }]);
        assert_eq!(p.anim.current, 0x139);
        assert_eq!(p.anim.remaining, 1000);
        assert!(p.anim.queue.is_empty());
        // Frames run it down; below zero the looping animation is set again.
        for _ in 0..70 {
            p.anim.dt_ms = 16;
            p.animation_update(&mut base, &t, Some(&s));
        }
        assert_eq!(p.anim.current, 0x136, "back to the loop it came from");
        assert_eq!(base.played.last().unwrap().0, 0x136);
    }

    #[test]
    fn open2close_has_no_sound_for_close2open_and_the_server_lock_refuses_the_animation() {
        let t = rows();
        let s = sounds();
        let mut base = Base { played: vec![], outs: vec![] };
        let mut p = PlaceableClient::new([0.0; 3]);
        p.sound_app_type = Some(1);
        p.anim.current = 0x137;
        p.anim.looping = 0x137;
        p.add_fire_forget(0x138, &mut base);
        assert!(p.animation_update(&mut base, &t, Some(&s)).is_empty());
        p.server_locked = true;
        let before = base.played.len();
        assert!(p.set_animation(0x136, false, &mut base, &t), "returns 1 and does nothing");
        assert_eq!(base.played.len(), before);
        // Dying or going dark puts the light out, even for the locked placeable it does not (the gate is first).
        p.server_locked = false;
        p.light = Some(Light { model: "fx_placeable01", color: [1.0; 3], offset: [0.0, 0.0, 3.0] });
        p.set_animation(0x132, false, &mut base, &t);
        assert!(p.light.is_none());
    }

    #[test]
    fn a_cutscene_animation_takes_the_gob_off_its_place_and_the_next_puts_it_back() {
        let t = rows();
        let mut base = Base { played: vec![], outs: vec![] };
        let mut p = PlaceableClient::new([0.0; 3]);
        p.anim.current = 0x136;
        p.anim.looping = 0x136;
        p.anim.insert(0x4b0, 800, 1.0);
        p.anim.dt_ms = 10;
        // 0x4b0 is a cutscene one-shot (fire-and-forget, out of place).
        p.animation_update(&mut base, &t, None);
        assert_eq!(base.played, vec![(0x4b0, 1.0, 1)], "pushes the flags 1 whether or not it is out of place");
        assert_eq!(base.outs, vec![true]);
        assert!(p.anim.out_of_place && p.anim.cutscene_lock);
    }

    #[test]
    fn appearance_flags_height_and_the_head_hit_node() {
        let mut t = TwoDA::new(["label", "HitCheck", "CanSeeHeight", "NonCull", "LightColor", "LightOffsetZ"].map(String::from).to_vec());
        t.push_row("0", ["a", "0", "****", "1", "****", "****"].map(String::from).to_vec());
        t.push_row("1", ["b", "1", "2.25", "0", "****", "****"].map(String::from).to_vec());
        t.push_row("2", ["c", "****", "****", "****", "1", "****"].map(String::from).to_vec());
        assert!(hit_check_off(&t, 0));
        assert!(!hit_check_off(&t, 1));
        assert!(hit_check_off(&t, 2), "a missing HitCheck is 0");
        assert_eq!(can_see_height(&t, 0), 1.5);
        assert_eq!(can_see_height(&t, 1), 2.25);
        assert_eq!(can_see_height(&t, 99), 1.5);
        assert_eq!(head_hit_node("PLC_Chest01"), "Chest01_head_hit");
        assert_eq!(head_hit_node("ab"), "_head_hit");
        assert_eq!(head_hit_height(None), 1.5);
        assert_eq!(head_hit_height(Some(0.75)), 0.75);
        // No LightColor: LoadLight returns without making a light. With one: the offsets default.
        let mut lc = TwoDA::new(["label", "RED", "GREEN", "BLUE"].map(String::from).to_vec());
        lc.push_row("0", ["x", "0.1", "0.2", "0.3"].map(String::from).to_vec());
        lc.push_row("1", ["y", "1.0", "****", "0.5"].map(String::from).to_vec());
        assert_eq!(light_for(&t, 0, &lc), None);
        let l = light_for(&t, 2, &lc).unwrap();
        assert_eq!(l.color, [1.0, 0.0, 0.5]);
        assert_eq!(l.offset, [0.0, 0.0, 3.0]);
        assert_eq!(l.model, "fx_placeable01");
    }

    #[test]
    fn the_install_has_no_placeable_light_and_the_transition_rows() {
        let Some(dir) = std::env::var_os("TSL_DIR").map(std::path::PathBuf::from).or_else(crate::steam_install) else {
            eprintln!("skipped: no KOTOR II install");
            return;
        };
        if !dir.join("chitin.key").is_file() {
            eprintln!("skipped: no KOTOR II install");
            return;
        }
        let mut res = crate::resources::Resources::new(&dir, None, crate::resources::DEFAULT_TEXTURE_PACK).unwrap();
        let placeables = res.table("placeables").expect("placeables.2da");
        let with_light = (0..placeables.rows()).filter(|&r| placeables.get(r, "LightColor").is_some()).count();
        assert_eq!(with_light, 0, "no placeables.2da row of the install has a LightColor");
        for r in 0..placeables.rows() {
            assert!(light_for(&placeables, r, &TwoDA::new(vec![])).is_none());
        }
        // LoadModel's node: no model of a placeables.2da row has a `<name>_head_hit` node (nor any
        // node ending so), so every shipped placeable's head-hit height is the default 1.5.
        let mut seen = 0;
        for r in 0..placeables.rows() {
            let Some(model) = placeables.get(r, "ModelName") else { continue };
            let chain = res.model_chain(model);
            let Some(m) = chain.first() else { continue };
            seen += 1;
            assert!(m.find(&head_hit_node(model)).is_none(), "{model} has its head-hit node");
            assert!(!m.nodes.iter().any(|n| n.name.to_ascii_lowercase().ends_with("_head_hit")), "{model} has a *_head_hit node");
        }
        assert!(seen > 300, "{seen} models read");
        let animations = res.table("animations").expect("animations.2da");
        let t = Table::new(&animations);
        // The six transitions and the loops of the placeable's set, by the names the table gives.
        assert_eq!(t.name(0x130), "default");
        assert_eq!(t.name(0x138), "close2open");
        assert_eq!(t.name(0x139), "open2close");
        assert_eq!(t.name(0x13a), "on2off");
        assert_eq!(t.name(0x13b), "off2on");
        assert_eq!(t.name(0x132), "die");
        for id in [0x132u16, 0x138, 0x139, 0x13a, 0x13b] {
            assert!(t.fire_and_forget(Kind::Placeable, id, server_to_client), "row {id:#x} is fire-and-forget");
        }
        for id in [0x2759u16, 0x275a, 0x275b, 0x275c, 0x2758, 10000] {
            assert!(t.looping(id, server_to_client), "server number {id:#x} is a loop");
        }
        let sounds = res.table("placeableobjsnds").expect("placeableobjsnds.2da");
        for c in ["opened", "closed", "destroyed", "used"] {
            assert!(sounds.column(c).is_some(), "placeableobjsnds.2da has a {c} column");
        }
    }
}
