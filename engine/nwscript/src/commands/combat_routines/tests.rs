use super::*;
use crate::commands::presentation::Args;

#[derive(Default)]
struct World {
    me: u32,
    objects: Vec<(u32, (u8, bool))>,
    melee: i32,
    ranged: i32,
    ac: i16,
    dice: Vec<u16>,
    deflected: u32,
    attack_bytes: (u8, u8),
    clients: Vec<(u32, u32)>,
    creatures: Vec<u32>,
    save: u8,
    evasion: bool,
    asked: Vec<String>,
    calls: Vec<CombatCall>,
}

impl CombatEnv for World {
    fn caller(&self) -> u32 {
        self.me
    }
    fn game_object(&mut self, id: u32) -> Option<(u8, bool)> {
        self.asked.push(format!("object {id:#x}"));
        self.objects.iter().find(|o| o.0 == id).map(|o| o.1)
    }
    fn melee_attack_bonus(&mut self, c: u32) -> i32 {
        self.asked.push(format!("melee {c:#x}"));
        self.melee
    }
    fn ranged_attack_bonus(&mut self, c: u32) -> i32 {
        self.asked.push(format!("ranged {c:#x}"));
        self.ranged
    }
    fn armor_class_versus(&mut self, t: u32, a: u32) -> i16 {
        self.asked.push(format!("ac {t:#x} vs {a:#x}"));
        self.ac
    }
    fn roll_d20(&mut self) -> u16 {
        self.asked.push("d20".into());
        self.dice.remove(0)
    }
    fn resolve_deflection(&mut self, a: u32, t: u32) -> u32 {
        self.asked.push(format!("deflection {a:#x} {t:#x}"));
        self.deflected
    }
    fn current_attack_bytes(&mut self, _: u32) -> (u8, u8) {
        self.attack_bytes
    }
    fn client_player(&mut self, id: u32) -> Option<u32> {
        self.clients.iter().find(|c| c.0 == id).map(|c| c.1)
    }
    fn is_creature(&mut self, id: u32) -> bool {
        self.creatures.contains(&id)
    }
    fn saving_throw(&mut self, c: u32, save: u8, dc: u16, kind: u8, versus: u32) -> u8 {
        self.asked.push(format!("save {c:#x} {save} {dc} {kind} {versus:#x}"));
        self.save
    }
    fn has_feat(&mut self, _: u32, feat: u16) -> bool {
        self.asked.push(format!("feat {feat:#x}"));
        self.evasion
    }
    fn call(&mut self, call: CombatCall) {
        self.calls.push(call);
    }
}

const ME: u32 = 0x10;
const T: u32 = 0x20;

fn fighter(dice: &[u16]) -> World {
    World { me: ME, objects: vec![(ME, (5, true)), (T, (5, true))], melee: 5, ranged: 3, ac: 15, dice: dice.to_vec(), clients: vec![(ME, 1), (T, 2)], ..World::default() }
}

fn touch(w: &mut World, routine: u16, args: &[Value]) -> Done {
    run(routine, args.len() as i32, &mut Args::new(args), w).unwrap()
}

fn result(d: &Done) -> i32 {
    match d.push {
        Some(Value::Int(v)) => v,
        _ => panic!("no push"),
    }
}

#[test]
fn a_natural_one_misses_and_a_twenty_confirms() {
    let args = [Value::Object(T), Value::Int(0)];
    // 1 misses whatever the bonus.
    let mut w = fighter(&[1]);
    w.melee = 100;
    assert_eq!(result(&touch(&mut w, routine::TOUCH_ATTACK_MELEE, &args)), 0);
    // 9 + 5 < 15: a miss; 10 + 5: a hit.
    let mut w = fighter(&[9]);
    assert_eq!(result(&touch(&mut w, routine::TOUCH_ATTACK_MELEE, &args)), 0);
    let mut w = fighter(&[10]);
    assert_eq!(result(&touch(&mut w, routine::TOUCH_ATTACK_MELEE, &args)), 1);
    // 20 always hits, a second d20 confirms: 10 + 5 >= 15 a critical (2), 9 + 5 a hit (1); a 20 is
    // confirmed even against an armor class the bonus can never reach.
    let mut w = fighter(&[20, 10]);
    assert_eq!(result(&touch(&mut w, routine::TOUCH_ATTACK_MELEE, &args)), 2);
    let mut w = fighter(&[20, 9]);
    assert_eq!(result(&touch(&mut w, routine::TOUCH_ATTACK_MELEE, &args)), 1);
    let mut w = fighter(&[20, 20]);
    w.ac = 100;
    assert_eq!(result(&touch(&mut w, routine::TOUCH_ATTACK_MELEE, &args)), 1);
    // The order the engine asks: the bonus, the target's armor class versus the caller, the d20, the
    // deflection, the confirming d20 (two rand draws only after a 20).
    assert_eq!(w.asked, ["object 0x20", "object 0x10", "melee 0x10", "ac 0x20 vs 0x10", "d20", "deflection 0x10 0x20", "d20"]);
    // The ranged routine asks the ranged bonus.
    let mut w = fighter(&[12]);
    assert_eq!(result(&touch(&mut w, routine::TOUCH_ATTACK_RANGED, &args)), 1);
    assert!(w.asked.contains(&"ranged 0x10".to_string()) && !w.asked.contains(&"melee 0x10".to_string()));
}

#[test]
fn the_feedback_goes_to_both_clients() {
    // Without the flag argument (argc 1) the feedback is on.
    let mut w = fighter(&[12]);
    touch(&mut w, routine::TOUCH_ATTACK_RANGED, &[Value::Object(T)]);
    let message = CcMessage { objects: vec![(0, ME), (1, T)], ints: vec![(0, Some(3)), (1, Some(12)), (2, Some(1)), (3, Some(1))] };
    assert_eq!(w.calls, [CombatCall::SendCc { player: 1, major: 0xd, message: message.clone() }, CombatCall::SendCc { player: 2, major: 0xd, message }]);
    // A miss is 4; a target without a client gets nothing; the melee routine sets no integer 3.
    let mut w = fighter(&[2]);
    w.clients.pop();
    touch(&mut w, routine::TOUCH_ATTACK_MELEE, &[Value::Object(T), Value::Int(1)]);
    assert_eq!(w.calls, [CombatCall::SendCc { player: 1, major: 0xd, message: CcMessage { objects: vec![(0, ME), (1, T)], ints: vec![(0, Some(5)), (1, Some(2)), (2, Some(4))] } }]);
    // A deflection: result 0, the attack's as integer 2 and its as integer 4.
    let mut w = fighter(&[18]);
    w.deflected = 1;
    w.attack_bytes = (8, 3);
    let d = touch(&mut w, routine::TOUCH_ATTACK_MELEE, &[Value::Object(T), Value::Int(1)]);
    assert_eq!(result(&d), 0);
    let CombatCall::SendCc { message, .. } = &w.calls[0] else { panic!() };
    assert_eq!(message.ints[2..], [(2, Some(8)), (4, Some(3))]);
    // A flag other than 1 sends nothing.
    let mut w = fighter(&[12]);
    touch(&mut w, routine::TOUCH_ATTACK_MELEE, &[Value::Object(T), Value::Int(2)]);
    assert!(w.calls.is_empty());
}

#[test]
fn objects_that_are_no_creatures() {
    // A door or a placeable is hit without a roll; the message carries the game's uninitialised
    // bonus and roll.
    for (kind, hit) in [(10u8, 1), (9, 1), (7, 0)] {
        let mut w = fighter(&[]);
        w.objects[1].1 = (kind, false);
        assert_eq!(result(&touch(&mut w, routine::TOUCH_ATTACK_MELEE, &[Value::Object(T), Value::Int(1)])), hit);
        let CombatCall::SendCc { message, .. } = &w.calls[0] else { panic!() };
        assert_eq!(message.ints[..2], [(0, None), (1, None)]);
    }
    // A caller that is no creature: 0, nothing asked past the lookups.
    let mut w = fighter(&[]);
    w.objects[0].1 = (9, false);
    assert_eq!(result(&touch(&mut w, routine::TOUCH_ATTACK_MELEE, &[Value::Object(T), Value::Int(0)])), 0);
    assert_eq!(w.asked.len(), 2);
    // A target (or caller) GetGameObject can't find: 0 and no feedback whatever the flag; the
    // caller is not looked up when the target isn't found.
    let mut w = fighter(&[]);
    w.objects.remove(1);
    assert_eq!(result(&touch(&mut w, routine::TOUCH_ATTACK_MELEE, &[Value::Object(T), Value::Int(1)])), 0);
    assert!(w.calls.is_empty());
    assert_eq!(w.asked, ["object 0x20"]);
    // Failed pops end the handler with -2001.
    let mut w = fighter(&[]);
    assert_eq!(touch(&mut w, routine::TOUCH_ATTACK_MELEE, &[Value::Int(1)]).code, -2001);
    assert_eq!(touch(&mut w, routine::TOUCH_ATTACK_MELEE, &[Value::Object(T), Value::Float(1.0)]).code, -2001);
}

#[test]
fn reflex_adjusted_damage() {
    let mut w = World { creatures: vec![T], save: 1, ..World::default() };
    let five = [Value::Int(-7), Value::Object(T), Value::Int(0x1_0014), Value::Int(0x105), Value::Object(ME)];
    let d = run(routine::GET_REFLEX_ADJUSTED_DAMAGE, 5, &mut Args::new(&five), &mut w).unwrap();
    // Made: half, truncated toward zero (cdq; sub; sar); the DC's low 16 bits and the type's low byte.
    assert_eq!(result(&d), -3);
    assert_eq!(w.asked, ["save 0x20 2 20 5 0x10", "feat 0x7d"]);
    assert_eq!(w.calls, [CombatCall::ReflexEffect { creature: T, creator: ME }]);
    // Evasion: none.
    let mut w = World { creatures: vec![T], save: 1, evasion: true, ..World::default() };
    let d = run(routine::GET_REFLEX_ADJUSTED_DAMAGE, 5, &mut Args::new(&five), &mut w).unwrap();
    assert_eq!(result(&d), 0);
    // Failed: the damage, no effect; no creature: not even a roll.
    let mut w = World { creatures: vec![T], save: 0, ..World::default() };
    assert_eq!(result(&run(routine::GET_REFLEX_ADJUSTED_DAMAGE, 5, &mut Args::new(&five), &mut w).unwrap()), -7);
    assert!(w.calls.is_empty());
    let mut w = World { save: 1, ..World::default() };
    assert_eq!(result(&run(routine::GET_REFLEX_ADJUSTED_DAMAGE, 5, &mut Args::new(&five), &mut w).unwrap()), -7);
    assert!(w.asked.is_empty());
    // argc 4: (target, damage, type, versus) and DC 0.
    let mut w = World { creatures: vec![T], save: 1, ..World::default() };
    let four = [Value::Object(T), Value::Int(9), Value::Int(3), Value::Object(ME)];
    assert_eq!(result(&run(routine::GET_REFLEX_ADJUSTED_DAMAGE, 4, &mut Args::new(&four), &mut w).unwrap()), 4);
    assert_eq!(w.asked[0], "save 0x20 2 0 3 0x10");
    // A failed pop: -2001.
    assert_eq!(run(routine::GET_REFLEX_ADJUSTED_DAMAGE, 5, &mut Args::new(&four), &mut w).unwrap().code, -2001);
}
