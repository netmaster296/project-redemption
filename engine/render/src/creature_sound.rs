//! `--sound`'s creature, combat and bark sounds: the queued [`Call`]s (src/sound_calls.rs) turned
//! into what the engine plays, over the tables it reads ("Creature sound sets"
//! "Combat sounds" and "Barks"; tsl-audio's creature.rs and combat.rs hold the rules). This
//! module decides and does not play: [`Tables::resolve`] answers an [`Action`], which sound.rs
//! gives to the sound system.

use std::collections::HashMap;

use tsl_audio::combat::{self, CreatureTarget, ItemSound, WeaponSounds};
use tsl_audio::creature::{self, SoundSetList, VoiceCall};
use tsl_formats::ResType;
use tsl_formats::ssf::Ssf;
use tsl_formats::tlk::Tlk;
use tsl_formats::twoda::TwoDA;

use crate::area::ObjectKind;
use crate::resources::Resources;
use crate::sound_calls::{Call, CreatureAudio, Hit};

/// What to play.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// A creature's voice stream (PlaySoundSetSound).
    Voice { creature: u32, call: VoiceCall },
    /// A positional one-shot sample.
    OneShot { sound: String, group: u8, at: [f32; 3], pitch_variance: f32 },
    /// A one-shot sample with no position (PlayOneShotSound), at the volume its caller gave (0: the source's 127).
    OneShot2d { sound: String, group: u8, volume: u8 },
    /// The bark bubble's stream.
    Bark { sound: String, at: Option<[f32; 3]> },
}

/// What resolving a call asks of the scene.
pub struct World<'a> {
    pub audio: &'a HashMap<u32, CreatureAudio>,
    /// An object's position by tsl-world id.
    pub position: &'a dyn Fn(u32) -> Option<[f32; 3]>,
    /// The player character's id.
    pub player: u32,
}

#[derive(Default)]
pub struct Tables {
    sound_sets: SoundSetList,
    ssf: HashMap<String, Ssf>,
    tlk: Option<Tlk>,
    weapon: WeaponSounds,
    appearance: Option<TwoDA>,
    appearance_sounds: Option<TwoDA>,
    baseitems: Option<TwoDA>,
}

fn table(res: &Resources, name: &str) -> Option<TwoDA> {
    res.read(name, "2da").ok().flatten().and_then(|d| TwoDA::parse(&d).ok())
}

fn int(t: &Option<TwoDA>, row: usize, column: &str) -> Option<i32> {
    t.as_ref()?.get(row, column)?.trim().parse().ok()
}

impl Tables {
    /// soundset.2da and its SSF files, dialog.tlk, weaponsounds.2da and the tables PlayHitSound reads.
    pub fn load(res: &Resources, game: &std::path::Path) -> Tables {
        let sound_sets = table(res, "soundset").map(|t| SoundSetList::from_2da(&t)).unwrap_or_default();
        let ssf_type = ResType::from_extension("ssf");
        let mut ssf = HashMap::new();
        for name in sound_sets.rows.iter().flatten() {
            if let Some(t) = ssf_type
                && let Ok(Some(d)) = res.resman.read(name, t)
                && let Ok(s) = Ssf::parse(&d)
            {
                ssf.insert(name.clone(), s);
            }
        }
        Tables {
            sound_sets,
            ssf,
            tlk: std::fs::read(game.join("dialog.tlk")).ok().and_then(|d| Tlk::parse(d).ok()),
            weapon: table(res, "weaponsounds").map(WeaponSounds::from_2da).unwrap_or_default(),
            appearance: table(res, "appearance"),
            appearance_sounds: table(res, "appearancesndset"),
            baseitems: table(res, "baseitems"),
        }
    }

    fn item(&self, base: Option<u32>) -> Option<ItemSound> {
        let b = base?;
        Some(ItemSound {
            base_item: b,
            weapon_mat_type: int(&self.baseitems, b as usize, "weaponmattype").unwrap_or(0).clamp(0, 255) as u32,
            armor_type: self.baseitems.as_ref().and_then(|t| t.get(b as usize, "armortype")).map(str::to_string).unwrap_or_default(),
        })
    }

    /// appearancesndset.2da's row of an appearance (appearance.2da SoundAppType).
    fn sound_app_type(&self, appearance: u16) -> Option<usize> {
        int(&self.appearance, appearance as usize, "soundapptype").filter(|&r| r >= 0).map(|r| r as usize)
    }

    /// The sound a PlaySoundSetSound entry names: the creature's set's SSF, its strref's sound.
    pub fn set_sound(&self, sound_set: i16, entry: u16) -> Option<String> {
        let ssf = self.ssf.get(self.sound_sets.ssf(sound_set)?)?;
        let sound = self.tlk.as_ref()?.entry(ssf.strref(entry)?)?.sound.as_str().to_string();
        (!sound.is_empty()).then_some(sound)
    }

    pub fn resolve(&self, call: &Call, w: &World) -> Option<Action> {
        match call {
            Call::SoundSet { object, entry, server } => {
                let ca = w.audio.get(object)?;
                // The call's gate comes before the lookups.
                let sound = self.set_sound(ca.sound_set, *entry)?;
                if !creature::allowed(*entry, *server) {
                    return None;
                }
                let size = int(&self.appearance, ca.appearance as usize, "sizecategory").unwrap_or(0);
                let group = creature::priority_group(*object == w.player, false, size);
                Some(Action::Voice { creature: *object, call: VoiceCall { sound, group, position: (w.position)(*object) } })
            }
            Call::Swing { object, event, digit } => {
                let ca = w.audio.get(object)?;
                let row = combat::swing_row(self.item(ca.right).as_ref(), self.item(ca.left).as_ref());
                let one = self.weapon.swing(row, event, *digit)?;
                let at = combat::raised((w.position)(*object)?);
                Some(Action::OneShot { sound: one.sound, group: combat::GROUP, at, pitch_variance: one.pitch_variance })
            }
            Call::Hit(h) => self.hit(h, w),
            // The area's switches and the sound objects are the area sound's (sound.rs), not a creature's.
            Call::Area(_) | Call::MusicVolume(_) | Call::SoundMessage(_) | Call::SoundFadeAndStop { .. } => None,
            Call::Bolt { sound, at, group } => Some(Action::OneShot { sound: sound.clone(), group: *group, at: *at, pitch_variance: 0.0 }),
            Call::OneShot { sound, at, group, pitch } => Some(Action::OneShot { sound: sound.clone(), group: *group, at: *at, pitch_variance: *pitch }),
            Call::OneShot2d { sound, group, volume } => Some(Action::OneShot2d { sound: sound.clone(), group: *group, volume: *volume }),
            Call::Bark { over, sound, at } => {
                let at = at.or_else(|| over.and_then(|o| (w.position)(o)));
                Some(Action::Bark { sound: sound.clone(), at })
            }
            // The sound engine's own (redemption sound.rs takes them before resolving).
            Call::BarkStop
            | Call::Pause { .. }
            | Call::Duck(_)
            | Call::MinigameMusic(_)
            | Call::DialogAmbient(_)
            | Call::WalkLoop { .. }
            | Call::Loop2d { .. }
            | Call::MusicSlider(_)
            | Call::VoiceSlider(_)
            | Call::EffectsSlider(_)
            | Call::SyncSoundObjects(_)
            | Call::AudioSliders { .. } => None,
        }
    }

    /// PlayHitSound for a creature, or a target whose material table isn't read.
    fn hit(&self, h: &Hit, w: &World) -> Option<Action> {
        let ca = w.audio.get(&h.attacker)?;
        let natural = self.sound_app_type(ca.appearance).and_then(|r| int(&self.appearance_sounds, r, "weapon")).unwrap_or(0);
        let hand = combat::hit_hand(h.attack_kind, h.weapon_class).and_then(|slot| if slot == 0x10 { ca.right } else { ca.left });
        let row = combat::hit_row(natural, self.item(hand).as_ref());
        let one = if h.parry {
            self.weapon.parry(row, h.digit)
        } else if h.target_kind == ObjectKind::Creature {
            let target = w.audio.get(&h.target).cloned().unwrap_or_default();
            let t = CreatureTarget {
                force_shield: h.force_shield,
                appearance_armor: self.sound_app_type(target.appearance).and_then(|r| self.appearance_sounds.as_ref()?.get(r, "armortype")).map(str::to_string),
                body_armor: self.item(target.body),
                ..Default::default()
            };
            self.weapon.hit(row, &combat::creature_material(&t), h.digit)
        } else {
            // A door's or placeable's material comes from its template's SoundAppType
            // (placeableobjsnds.2da), which the scene doesn't carry yet: silent.
            None
        }?;
        Some(Action::OneShot { sound: one.sound, group: combat::GROUP, at: combat::raised((w.position)(h.attacker)?), pitch_variance: one.pitch_variance })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables() -> Tables {
        let mut ssf_bytes = b"SSF V1.1".to_vec();
        ssf_bytes.extend(12u32.to_le_bytes());
        for i in 0..28u32 {
            ssf_bytes.extend(if i == 9 { 7u32 } else { 0xffff_ffff }.to_le_bytes());
        }
        let mut tlk = b"TLK V3.0".to_vec();
        tlk.extend([0u8; 4]);
        tlk.extend(8u32.to_le_bytes());
        tlk.extend((20u32 + 8 * 40).to_le_bytes());
        for i in 0..8u32 {
            tlk.extend((if i == 7 { 2u32 } else { 0 }).to_le_bytes());
            let mut r = [0u8; 16];
            if i == 7 {
                r[..8].copy_from_slice(b"kin_atk1");
            }
            tlk.extend(r);
            tlk.extend([0u8; 8]);
            tlk.extend(0u32.to_le_bytes());
            tlk.extend(0u32.to_le_bytes());
            tlk.extend(0f32.to_le_bytes());
        }
        let mut sets = TwoDA::new(vec!["label".into(), "resref".into()]);
        sets.push_row("0", vec!["None".into(), "****".into()]);
        sets.push_row("1", vec!["Kinrath".into(), "c_kin".into()]);
        let mut appearance = TwoDA::new(vec!["label".into(), "soundapptype".into(), "sizecategory".into()]);
        appearance.push_row("0", vec!["a".into(), "0".into(), "3".into()]);
        let mut t = Tables::default();
        t.sound_sets = SoundSetList::from_2da(&sets);
        t.ssf.insert("c_kin".into(), Ssf::parse(&ssf_bytes).unwrap());
        t.tlk = Some(Tlk::parse(tlk).unwrap());
        t.appearance = Some(appearance);
        t
    }

    #[test]
    fn a_sound_set_entry_goes_through_the_ssf_and_the_talk_table() {
        let t = tables();
        assert_eq!(t.set_sound(1, 10).as_deref(), Some("kin_atk1"));
        assert_eq!(t.set_sound(1, 11), None);
        assert_eq!(t.set_sound(0, 10), None);
        assert_eq!(t.set_sound(-1, 10), None);
    }

    #[test]
    fn a_battle_cry_is_a_group_17_voice_at_the_creature_and_a_downed_one_is_silent() {
        let t = tables();
        let mut audio = HashMap::new();
        audio.insert(5u32, CreatureAudio { sound_set: 1, appearance: 0, ..Default::default() });
        let position = |_: u32| Some([1.0, 2.0, 3.0]);
        let w = World { audio: &audio, position: &position, player: 9 };
        let call = Call::SoundSet { object: 5, entry: 10, server: Some((false, 4)) };
        assert_eq!(t.resolve(&call, &w), Some(Action::Voice { creature: 5, call: VoiceCall { sound: "kin_atk1".into(), group: 0x11, position: Some([1.0, 2.0, 3.0]) } }));
        let down = Call::SoundSet { object: 5, entry: 10, server: Some((false, 0)) };
        assert_eq!(t.resolve(&down, &w), None);
        let w = World { player: 5, ..w };
        assert!(matches!(t.resolve(&call, &w), Some(Action::Voice { call: VoiceCall { group: 8, .. }, .. })));
    }

    #[test]
    fn a_bark_over_an_object_is_3d_and_over_none_is_2d() {
        let t = tables();
        let audio = HashMap::new();
        let position = |o: u32| (o == 4).then_some([1.0, 1.0, 1.0]);
        let w = World { audio: &audio, position: &position, player: 0 };
        assert_eq!(t.resolve(&Call::Bark { over: Some(4), sound: "x".into(), at: None }, &w), Some(Action::Bark { sound: "x".into(), at: Some([1.0, 1.0, 1.0]) }));
        assert_eq!(t.resolve(&Call::Bark { over: None, sound: "x".into(), at: None }, &w), Some(Action::Bark { sound: "x".into(), at: None }));
        // The position the pusher gave (the simulation's) wins over the scene's lookup by id.
        assert_eq!(t.resolve(&Call::Bark { over: Some(4), sound: "x".into(), at: Some([9.0, 8.0, 7.0]) }, &w), Some(Action::Bark { sound: "x".into(), at: Some([9.0, 8.0, 7.0]) }));
    }

    #[test]
    fn a_one_shot_without_a_position_keeps_the_volume_its_caller_asked() {
        let t = tables();
        let audio = HashMap::new();
        let position = |_: u32| None;
        let w = World { audio: &audio, position: &position, player: 0 };
        for (volume, name) in [(100u8, "mgs_ebon_death"), (0x7f, "mgs_accelpad"), (0, "mgs_ebon_fire")] {
            let call = Call::OneShot2d { sound: name.into(), group: 0x18, volume };
            assert_eq!(t.resolve(&call, &w), Some(Action::OneShot2d { sound: name.into(), group: 0x18, volume }));
        }
    }

    #[test]
    fn a_bolt_is_a_one_shot_at_its_position_in_its_group() {
        let t = tables();
        let audio = HashMap::new();
        let position = |_: u32| None;
        let w = World { audio: &audio, position: &position, player: 0 };
        let c = Call::Bolt { sound: "w_blast".into(), at: [0.0, 0.0, 1.0], group: 15 };
        assert_eq!(t.resolve(&c, &w), Some(Action::OneShot { sound: "w_blast".into(), group: 15, at: [0.0, 0.0, 1.0], pitch_variance: 0.0 }));
    }
}
