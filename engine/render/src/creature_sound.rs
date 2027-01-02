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
        let raw_mat = int(&self.baseitems, b as usize, "weaponmattype")
            .unwrap_or(0)
            .clamp(0, 255) as u32;
        Some(ItemSound {
            base_item: b,
            weapon_mat_type: combat::effective_weapon_mat_type(b, raw_mat),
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
            | Call::AudioSliders { .. }
            | Call::CustomMusic(_)
            | Call::CustomChatter(_)
            | Call::CutsceneSilence => None,
        }
    }

    /// PlayHitSound for a creature or non-creature breakable target (door / placeable).
    fn hit(&self, h: &Hit, w: &World) -> Option<Action> {
        let ca = w.audio.get(&h.attacker)?;
        let natural = self.sound_app_type(ca.appearance).and_then(|r| int(&self.appearance_sounds, r, "weapon")).unwrap_or(0);
        let right = self.item(ca.right);
        let left = self.item(ca.left);
        let hand_item = combat::hit_item(h.attack_kind, h.weapon_class, right.as_ref(), left.as_ref());
        let row = combat::hit_row(natural, hand_item);
        let (sound, pitch_variance) = if h.parry {
            let one = self.weapon.parry(row, h.digit)?;
            (one.sound, one.pitch_variance)
        } else if h.target_kind == ObjectKind::Creature {
            let target = w.audio.get(&h.target).cloned().unwrap_or_default();
            let t = CreatureTarget {
                force_shield: h.force_shield,
                appearance_armor: self.sound_app_type(target.appearance).and_then(|r| self.appearance_sounds.as_ref()?.get(r, "armortype")).map(str::to_string),
                body_armor: self.item(target.body),
                ..Default::default()
            };
            let one = self.weapon.hit(row, &combat::creature_material(&t), h.digit)?;
            (one.sound, one.pitch_variance)
        } else if matches!(h.target_kind, ObjectKind::Door | ObjectKind::Placeable) {
            // Non-creature bash hits (doors & placeables): resolve weapon impact against
            // metal/wood/stone in `weaponsounds.2da`, falling back cleanly to verified retail
            // `chitin.key` bash impact SFX so bash strikes never drop silently or route as voice.
            if let Some(one) = self
                .weapon
                .hit(row, "metal", h.digit)
                .or_else(|| self.weapon.hit(row, "wood", h.digit))
                .or_else(|| self.weapon.hit(row, "stone", h.digit))
            {
                (one.sound, one.pitch_variance)
            } else {
                use crate::damage_numbers::kotor_adapter::{
                    BashMaterial, BashWeaponClass, resolve_bash_sfx,
                };
                let is_ranged = matches!(h.weapon_class, 5 | 6 | 7 | 8);
                let weapon_class = BashWeaponClass::from_base_item(
                    hand_item.map(|i| i.base_item),
                    row as u32,
                    is_ranged,
                );
                let fallback = resolve_bash_sfx(weapon_class, BashMaterial::Metal, h.digit, false);
                (fallback.to_string(), 0.08)
            }
        } else {
            return None;
        };
        let pos = if matches!(h.target_kind, ObjectKind::Door | ObjectKind::Placeable) {
            (w.position)(h.target).or_else(|| (w.position)(h.attacker))?
        } else {
            (w.position)(h.attacker)?
        };
        Some(Action::OneShot { sound, group: combat::GROUP, at: combat::raised(pos), pitch_variance })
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

    #[test]
    fn all_three_lightsaber_base_items_resolve_to_lightsaber_sfx_never_melee() {
        let mut ws = TwoDA::new(vec![
            "label".into(),
            "pitchoffset".into(),
            "leather0".into(),
            "leather1".into(),
            "parry0".into(),
            "parry1".into(),
            "swingshort0".into(),
            "swinglong0".into(),
            "swingtwirl0".into(),
        ]);
        ws.push_row(
            "0",
            vec![
                "Unarmed".into(),
                "0.0".into(),
                "cb_ht_unarmleth1".into(),
                "cb_ht_unarmleth2".into(),
                "cb_pa_unarm1".into(),
                "cb_pa_unarm2".into(),
                "cb_sw_unarmed1".into(),
                "cb_sw_unarmed1".into(),
                "cb_sw_unarmed1".into(),
            ],
        );
        ws.push_row(
            "1",
            vec![
                "Lightsaber".into(),
                "0.0".into(),
                "cb_ls_hitsoft1".into(),
                "cb_ls_hithard1".into(),
                "cb_pa_saber1".into(),
                "cb_pa_saber1".into(),
                "cb_ls_swingshrt1".into(),
                "cb_ls_swinglong1".into(),
                "cb_ls_twirl1".into(),
            ],
        );
        ws.push_row(
            "2",
            vec![
                "Blade".into(),
                "0.0".into(),
                "cb_ht_bladeleth1".into(),
                "cb_ht_bladeleth2".into(),
                "cb_pa_blade1".into(),
                "cb_pa_blade2".into(),
                "cb_sw_blade1".into(),
                "cb_sw_blade1".into(),
                "cb_sw_blade1".into(),
            ],
        );
        let mut bi = TwoDA::new(vec!["label".into(), "weaponmattype".into(), "armortype".into()]);
        for r in 0..=10 {
            let (label, mat) = match r {
                1 => ("Vibrosword", "2"),
                8 => ("Lightsaber", "1"),
                9 => ("Double_Bladed_Lightsaber", "1"),
                10 => ("Short_Lightsaber", "1"),
                _ => ("Other", "0"),
            };
            bi.push_row(&r.to_string(), vec![label.into(), mat.into(), "****".into()]);
        }
        let mut t = Tables::default();
        t.weapon = WeaponSounds::from_2da(ws);
        t.baseitems = Some(bi);
        let position = |_: u32| Some([0.0, 0.0, 0.0]);

        for base_item in [
            combat::BASE_ITEM_LIGHTSABER,
            combat::BASE_ITEM_DOUBLE_LIGHTSABER,
            combat::BASE_ITEM_SHORT_LIGHTSABER,
        ] {
            let mut audio = HashMap::new();
            audio.insert(7u32, CreatureAudio { right: Some(base_item), left: None, ..Default::default() });
            audio.insert(9u32, CreatureAudio::default());
            let w = World { audio: &audio, position: &position, player: 7 };

            for ev in ["SwingShort", "SwingLong", "SwingTwirl"] {
                let Some(Action::OneShot { sound, .. }) =
                    t.resolve(&Call::Swing { object: 7, event: ev, digit: 0 }, &w)
                else {
                    panic!("base_item={base_item} {ev} did not resolve");
                };
                assert!(sound.starts_with("cb_ls_"), "base_item={base_item} {ev} got non-saber {sound}");
            }

            // Primary strike (kind 1), off-end strike (kind 2 with weapon_class=2 or 3), and parry!
            for (kind, wc, parry) in [(1, 2, false), (1, 3, false), (2, 3, false), (1, 2, true), (2, 3, true)] {
                let hit = Call::Hit(Hit {
                    attacker: 7,
                    target: 9,
                    target_kind: ObjectKind::Creature,
                    attack_kind: kind,
                    weapon_class: wc,
                    parry,
                    digit: 0,
                    force_shield: false,
                });
                let Some(Action::OneShot { sound, .. }) = t.resolve(&hit, &w) else {
                    panic!("base_item={base_item} hit kind={kind} wc={wc} parry={parry} did not resolve");
                };
                if parry {
                    assert!(sound.starts_with("cb_pa_saber"), "base_item={base_item} parry got {sound}");
                } else {
                    assert!(sound.starts_with("cb_ls_"), "base_item={base_item} hit got {sound}");
                }
            }
        }
        // Double-bladed saber off-end strike (`attack_kind = 2`, `weapon_class = 2`, `left = None`) must still play saber SFX!
        let mut audio = HashMap::new();
        audio.insert(7u32, CreatureAudio { right: Some(combat::BASE_ITEM_DOUBLE_LIGHTSABER), left: None, ..Default::default() });
        audio.insert(9u32, CreatureAudio::default());
        let w = World { audio: &audio, position: &position, player: 7 };
        let Some(Action::OneShot { sound, .. }) = t.resolve(
            &Call::Hit(Hit {
                attacker: 7,
                target: 9,
                target_kind: ObjectKind::Creature,
                attack_kind: 2,
                weapon_class: 2,
                parry: false,
                digit: 1,
                force_shield: false,
            }),
            &w,
        ) else {
            panic!("double-bladed off-end hit did not resolve");
        };
        assert_eq!(sound, "cb_ls_hithard1");
    }

    #[test]
    fn non_creature_door_and_placeable_hits_resolve_weapon_impact_sfx_never_voice() {
        let mut ws = TwoDA::new(vec![
            "label".into(),
            "pitchoffset".into(),
            "metal0".into(),
            "metal1".into(),
            "wood0".into(),
        ]);
        ws.push_row("0", vec!["Unarmed".into(), "0.05".into(), "cb_ht_unarmmetal".into(), "cb_ht_unarmmetal".into(), "cb_ht_unarmleth1".into()]);
        ws.push_row("1", vec!["Lightsaber".into(), "0.06".into(), "cb_ls_hithard1".into(), "cb_ls_hithard2".into(), "cb_ls_hitsoft1".into()]);
        ws.push_row("2", vec!["Blade".into(), "0.04".into(), "cb_ht_blademetal".into(), "cb_ht_blademetal".into(), "cb_ht_bladeleth1".into()]);
        let mut baseitems = TwoDA::new(vec!["label".into(), "weaponmattype".into(), "armortype".into()]);
        for r in 0..=12 {
            let mat = match r {
                2 => "2",
                8..=10 => "1",
                _ => "0",
            };
            baseitems.push_row(&r.to_string(), vec![format!("item{r}"), mat.into(), "".into()]);
        }
        let mut t = Tables::default();
        t.weapon = WeaponSounds::from_2da(ws);
        t.baseitems = Some(baseitems);

        let position = |id: u32| match id {
            7 => Some([1.0, 2.0, 0.0]),
            55 => Some([3.0, 4.0, 0.0]),
            _ => None,
        };
        for (base_item, kind, digit, want) in [
            (Some(combat::BASE_ITEM_LIGHTSABER), ObjectKind::Door, 0u32, "cb_ls_hithard1"),
            (Some(combat::BASE_ITEM_LIGHTSABER), ObjectKind::Placeable, 1u32, "cb_ls_hithard2"),
            (Some(2u32), ObjectKind::Door, 0u32, "cb_ht_blademetal"),
            (None, ObjectKind::Placeable, 0u32, "cb_ht_unarmmetal"),
        ] {
            let mut audio = HashMap::new();
            audio.insert(7u32, CreatureAudio { right: base_item, left: None, ..Default::default() });
            let w = World { audio: &audio, position: &position, player: 7 };
            let call = Call::Hit(Hit {
                attacker: 7,
                target: 55,
                target_kind: kind,
                attack_kind: 1,
                weapon_class: 1,
                parry: false,
                digit,
                force_shield: false,
            });
            match t.resolve(&call, &w) {
                Some(Action::OneShot { sound, group, at, .. }) => {
                    assert_eq!(sound, want);
                    assert_eq!(group, combat::GROUP);
                    assert_eq!(at, combat::raised([3.0, 4.0, 0.0]));
                }
                other => panic!("expected OneShot for {kind:?} bash hit, got {other:?}"),
            }
        }

        // Even when weaponsounds.2da lacks metal/wood/stone rows, fallback returns verified retail bash SFX.
        let bare = Tables::default();
        let mut audio = HashMap::new();
        audio.insert(7u32, CreatureAudio { right: Some(combat::BASE_ITEM_LIGHTSABER), left: None, ..Default::default() });
        let w = World { audio: &audio, position: &position, player: 7 };
        let call = Call::Hit(Hit {
            attacker: 7,
            target: 999,
            target_kind: ObjectKind::Door,
            attack_kind: 1,
            weapon_class: 2,
            parry: false,
            digit: 0,
            force_shield: false,
        });
        match bare.resolve(&call, &w) {
            Some(Action::OneShot { sound, group, at, .. }) => {
                assert_eq!(sound, "cb_ls_hithard1");
                assert_eq!(group, combat::GROUP);
                assert_eq!(at, combat::raised([1.0, 2.0, 0.0]));
            }
            other => panic!("expected fallback OneShot when weaponsounds table is empty, got {other:?}"),
        }
    }
}
