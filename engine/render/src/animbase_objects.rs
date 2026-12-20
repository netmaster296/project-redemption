//! The Gob they play on is [`PlayGob`]: its dispatch table (Gob::PlayAnimation : the name
//! the speed, the flags and one more float). The models load as NewCAurObject(name, "placeable"
//! | "trigger" | "door" | "visualeffect", 0, 0); the Rust scene loads them in area.rs.

/// Gob dispatch table : PlayAnimation(name, speed, flags, extra), answering whether the animation
/// exists (the visual effect's anim base returns that).
pub trait PlayGob {
    fn play(&mut self, name: &str, speed: f32, flags: u32, extra: f32) -> bool;
}

pub fn placeable_server_to_client(id: u16) -> u16 {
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
        other => other,
    }
}

/// CSWCAnimBaseDoor::ServerToClientAnimation: `opened` is the anim base's (the
/// door's second opening, 0x2758 giving 0x147 when it is 0, else 0x14a).
pub fn door_server_to_client(id: u16, opened: bool) -> u16 {
    match id {
        0x2758 => {
            if opened {
                0x14a
            } else {
                0x147
            }
        }
        0x271e | 0x275d | 0x27e5..=0x27e8 => 0x148,
        0x2726 => 0x14d,
        0x2742 => 0x14b,
        0x2743 => 0x14c,
        0x27a9 => 0x16e,
        0x281d => 0x158,
        other => other,
    }
}

/// CSWCAnimBaseTrigger::ServerToClientAnimation.
pub fn trigger_server_to_client(id: u16) -> u16 {
    match id {
        0x279f => 0x15b,
        0x27a0 => 0x15e,
        other => other,
    }
}

pub fn placeable_animation_name(row_name: &str, id: u16) -> String {
    if !row_name.is_empty() {
        return row_name.to_string();
    }
    if !(1000..=0x6bf).contains(&id) {
        return "default".to_string();
    }
    let (suffix, base): (&str, i32) = match id {
        1000..=0x467 => ("", 1000),
        0x4b0..=0x52f => ("w", 0x4b0),
        0x578..=0x5f7 => ("l", 0x578),
        0x640..=0x6bf => ("wl", 0x640),
        _ => return String::new(),
    };
    format!("cut{:03}{}", i32::from(id) - base + 1, suffix)
}

/// CSWCAnimBaseDoor::GetAnimationName and the trigger's: the Name cell
/// nothing else (the door only formats a debug line for an empty one).
pub fn door_animation_name(row_name: &str) -> String {
    row_name.to_string()
}

/// CSWCAnimBaseVisualEffect's GetAnimationName: the effect model's four animations.
pub fn visual_effect_animation_name(id: u16) -> &'static str {
    match id {
        0 => "default",
        1 => "impact",
        2 => "duration",
        3 => "cessation",
        _ => "",
    }
}

/// What a SetAnimation plays: the Gob's PlayAnimation arguments. `named` says whether it plays
/// the animation's name or the empty one at speed 1.0 with flags 0; `result` is the function's
/// answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Play {
    pub named: bool,
    pub flags: u32,
    pub result: u32,
}

const NOTHING: Play = Play { named: false, flags: 0, result: 1 };

/// CSWCAnimBasePlaceable::SetAnimation: which flags the Gob plays the placeable's
/// animation with. Flag 1 (once) for the server numbers 0x132, 0x138..=0x13b, 0x271e, 0x275d
/// 0x27e5..=0x27e8 and the cutscene range 1000..=0x52f; flag 0 (a loop) for 10000 and
/// 0x2758..=0x275c (answering 0 though), for 0x277a..=0x277c and 0x277e..=0x2784 and for the
/// cutscene range 0x578..=0x6bf; anything else plays the empty name at speed 1.0.
pub fn placeable_play(id: u16) -> Play {
    let once = Play { named: true, flags: 1, result: 1 };
    let looped = Play { named: true, flags: 0, result: 1 };
    let looped_zero = Play { named: true, flags: 0, result: 0 };
    if id < 0x275d {
        if id > 0x2757 {
            return looped_zero;
        }
        if id < 0x2711 {
            if id == 10000 {
                return looped_zero;
            }
            if id == 0x132 || (0x138..=0x13b).contains(&id) {
                return once;
            }
        } else if id == 0x271e {
            return once;
        }
    } else {
        match id {
            0x275d | 0x27e5..=0x27e8 => return once,
            0x277a..=0x277c | 0x277e..=0x2784 => return looped,
            _ => {}
        }
    }
    if !(1000..=0x52f).contains(&id) {
        if !(0x578..=0x6bf).contains(&id) {
            return NOTHING;
        }
        return looped;
    }
    once
}

/// CSWCAnimBaseDoor::SetAnimationInternal: flags 3 (the door's opened/closed loop
/// held) for 0x149, 0x14e..=0x151, 0x271e, 0x275d and 0x27e5..=0x27e8; flags 2 for 0x2726
/// 0x2742, 0x2743, 0x2758 and 0x27a9; anything else the empty name.
pub fn door_play(id: u16) -> Play {
    let held = Play { named: true, flags: 3, result: 1 };
    let single = Play { named: true, flags: 2, result: 1 };
    if id > 0x2743 {
        return match id {
            0x2758 | 0x27a9 => single,
            0x275d | 0x27e5..=0x27e8 => held,
            _ => NOTHING,
        };
    }
    if id < 0x2742 {
        if id < 0x271f {
            if id == 0x271e || id == 0x149 || (0x14d < id && id < 0x152) {
                return held;
            }
        } else if id == 0x2726 {
            return single;
        }
        return NOTHING;
    }
    single
}

/// The speed the placeable's and door's SetAnimation hand to the Gob: 0.0 is 1.0.
pub fn speed(given: f32) -> f32 {
    if given == 0.0 { 1.0 } else { given }
}

/// CSWCAnimBasePlaceable::SetAnimation on a Gob: answers 0 without one. `name` is
/// [`placeable_animation_name`]'s.
pub fn placeable_set_animation(gob: Option<&mut dyn PlayGob>, id: u16, name: &str, given_speed: f32, extra: f32) -> u32 {
    let Some(g) = gob else { return 0 };
    let p = placeable_play(id);
    if p.named {
        g.play(name, speed(given_speed), p.flags, extra);
    } else {
        g.play("", 1.0, 0, extra);
    }
    p.result
}

pub fn door_set_animation(gob: Option<&mut dyn PlayGob>, id: u16, name: &str, given_speed: f32, extra: f32) -> u32 {
    let Some(g) = gob else { return 0 };
    let p = door_play(id);
    if p.named {
        g.play(name, speed(given_speed), p.flags, extra);
    } else {
        g.play("", 1.0, 0, extra);
    }
    p.result
}

/// CSWCAnimBaseVisualEffect::SetAnimationInternal: the named animation with the
/// arguments as given; 1 when the Gob has it, else 0, and 0 without a Gob.
pub fn visual_effect_set_animation(gob: Option<&mut dyn PlayGob>, id: u16, speed: f32, flags: u32, extra: f32) -> u32 {
    let Some(g) = gob else { return 0 };
    u32::from(g.play(visual_effect_animation_name(id), speed, flags, extra))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Spy(Vec<(String, u32, u32)>, bool);

    impl PlayGob for Spy {
        fn play(&mut self, name: &str, speed: f32, flags: u32, _extra: f32) -> bool {
            self.0.push((name.to_string(), speed.to_bits(), flags));
            self.1
        }
    }

    #[test]
    fn placeable_numbers() {
        assert_eq!(placeable_server_to_client(10000), 0x130);
        assert_eq!(placeable_server_to_client(0x271e), 0x131);
        assert_eq!(placeable_server_to_client(0x27e6), 0x131);
        assert_eq!(placeable_server_to_client(0x275c), 0x137);
        assert_eq!(placeable_server_to_client(0x277d), 0x277d);
        assert_eq!(placeable_server_to_client(0x277e), 0x13f);
        assert_eq!(placeable_server_to_client(0x2784), 0x145);
        assert_eq!(placeable_server_to_client(0x2785), 0x2785);
        assert_eq!(placeable_server_to_client(5), 5);
    }

    #[test]
    fn door_and_trigger_numbers() {
        assert_eq!(door_server_to_client(0x2758, false), 0x147);
        assert_eq!(door_server_to_client(0x2758, true), 0x14a);
        assert_eq!(door_server_to_client(0x275d, false), 0x148);
        assert_eq!(door_server_to_client(0x2726, false), 0x14d);
        assert_eq!(door_server_to_client(0x2742, false), 0x14b);
        assert_eq!(door_server_to_client(0x2743, false), 0x14c);
        assert_eq!(door_server_to_client(0x27a9, true), 0x16e);
        assert_eq!(door_server_to_client(0x281d, true), 0x158);
        assert_eq!(door_server_to_client(0x1234, true), 0x1234);
        assert_eq!(trigger_server_to_client(0x279f), 0x15b);
        assert_eq!(trigger_server_to_client(0x27a0), 0x15e);
        assert_eq!(trigger_server_to_client(0x27a1), 0x27a1);
    }

    #[test]
    fn placeable_names() {
        assert_eq!(placeable_animation_name("open", 5), "open");
        assert_eq!(placeable_animation_name("", 5), "default");
        assert_eq!(placeable_animation_name("", 999), "default");
        assert_eq!(placeable_animation_name("", 0x6c0), "default");
        assert_eq!(placeable_animation_name("", 1000), "cut001");
        assert_eq!(placeable_animation_name("", 1127), "cut128");
        assert_eq!(placeable_animation_name("", 0x468), "");
        assert_eq!(placeable_animation_name("", 0x4b0), "cut001w");
        assert_eq!(placeable_animation_name("", 0x52f), "cut128w");
        assert_eq!(placeable_animation_name("", 0x530), "");
        assert_eq!(placeable_animation_name("", 0x578), "cut001l");
        assert_eq!(placeable_animation_name("", 0x5f7), "cut128l");
        assert_eq!(placeable_animation_name("", 0x5f8), "");
        assert_eq!(placeable_animation_name("", 0x640), "cut001wl");
        assert_eq!(placeable_animation_name("", 0x6bf), "cut128wl");
        assert_eq!(visual_effect_animation_name(3), "cessation");
        assert_eq!(visual_effect_animation_name(4), "");
    }

    #[test]
    fn placeable_plays() {
        assert_eq!(placeable_play(10000), Play { named: true, flags: 0, result: 0 });
        assert_eq!(placeable_play(0x2758), Play { named: true, flags: 0, result: 0 });
        assert_eq!(placeable_play(0x275c), Play { named: true, flags: 0, result: 0 });
        assert_eq!(placeable_play(0x132), Play { named: true, flags: 1, result: 1 });
        assert_eq!(placeable_play(0x138), Play { named: true, flags: 1, result: 1 });
        assert_eq!(placeable_play(0x13c), NOTHING);
        assert_eq!(placeable_play(0x271e), Play { named: true, flags: 1, result: 1 });
        assert_eq!(placeable_play(0x275d), Play { named: true, flags: 1, result: 1 });
        assert_eq!(placeable_play(0x277a), Play { named: true, flags: 0, result: 1 });
        assert_eq!(placeable_play(0x277d), NOTHING);
        assert_eq!(placeable_play(0x2784), Play { named: true, flags: 0, result: 1 });
        assert_eq!(placeable_play(1000), Play { named: true, flags: 1, result: 1 });
        assert_eq!(placeable_play(0x52f), Play { named: true, flags: 1, result: 1 });
        assert_eq!(placeable_play(0x530), NOTHING);
        assert_eq!(placeable_play(0x578), Play { named: true, flags: 0, result: 1 });
        assert_eq!(placeable_play(0x6bf), Play { named: true, flags: 0, result: 1 });
        assert_eq!(placeable_play(0x6c0), NOTHING);
        assert_eq!(placeable_play(0), NOTHING);
    }

    #[test]
    fn door_plays() {
        for id in [0x149, 0x14e, 0x151, 0x271e, 0x275d, 0x27e5, 0x27e8] {
            assert_eq!(door_play(id), Play { named: true, flags: 3, result: 1 }, "{id:#x}");
        }
        for id in [0x2726, 0x2742, 0x2743, 0x2758, 0x27a9] {
            assert_eq!(door_play(id), Play { named: true, flags: 2, result: 1 }, "{id:#x}");
        }
        for id in [0, 0x14a, 0x14d, 0x152, 0x2741 - 1, 0x2727, 0x2744, 0x2759, 0x27e9] {
            assert_eq!(door_play(id), NOTHING, "{id:#x}");
        }
    }

    #[test]
    fn set_animation_hands_the_gob_its_arguments() {
        let mut g = Spy::default();
        assert_eq!(placeable_set_animation(Some(&mut g), 0x132, "close", 0.0, 0.5), 1);
        assert_eq!(placeable_set_animation(Some(&mut g), 0x13c, "close", 2.0, 0.5), 1);
        assert_eq!(placeable_set_animation(Some(&mut g), 10000, "default", 3.0, 0.5), 0);
        assert_eq!(g.0, [("close".to_string(), 1.0f32.to_bits(), 1), (String::new(), 1.0f32.to_bits(), 0), ("default".to_string(), 3.0f32.to_bits(), 0)]);
        assert_eq!(placeable_set_animation(None, 10000, "", 1.0, 0.0), 0);
        let mut d = Spy::default();
        assert_eq!(door_set_animation(Some(&mut d), 0x2758, "open1", 0.0, 0.0), 1);
        assert_eq!(d.0, [("open1".to_string(), 1.0f32.to_bits(), 2)]);
        assert_eq!(door_set_animation(None, 0x2758, "", 1.0, 0.0), 0);
        let mut v = Spy::default();
        assert_eq!(visual_effect_set_animation(Some(&mut v), 1, 1.0, 1, 0.0), 0);
        v.1 = true;
        assert_eq!(visual_effect_set_animation(Some(&mut v), 2, 1.0, 0, 0.0), 1);
        assert_eq!(v.0[1].0, "duration");
        assert_eq!(visual_effect_set_animation(None, 2, 1.0, 0, 0.0), 0);
    }
}
