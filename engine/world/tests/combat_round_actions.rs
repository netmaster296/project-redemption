use tsl_combat::RoundActionData;
use tsl_combat::round;
use tsl_world::rules_view::{RulesServer, RulesView};
use tsl_world::tables::RuleTables;
use tsl_world::{Creature, ObjectId};

const INVALID: u32 = 0x7f00_0000;

fn tables() -> RuleTables {
    RuleTables::load(|_| None)
}

fn creature(id: u32) -> Creature {
    let mut c = Creature::new(ObjectId(id));
    c.object.area = ObjectId(0x3fff_fff0);
    c
}

fn server() -> RulesServer {
    RulesServer { rand_seed: 1, player: INVALID, ..RulesServer::default() }
}

fn kinds(c: &Creature) -> Vec<u8> {
    c.combat_round.actions.iter().map(|a| a.kind).collect()
}

#[test]
fn equip_and_unequip_actions_go_first_with_their_words() {
    let t = tables();
    let mut a = creature(1);
    a.equipment.push((0x10, tsl_world::Item::new(ObjectId(0x77))));
    a.combat_round.add_action(RoundActionData { due: 5, kind: 1, ..RoundActionData::cleared() });
    {
        let mut v = RulesView::new_mut(&t, vec![&mut a], server());
        round::add_equip_action(&mut v, ObjectId(1), 0x99, 0x20, 1, 9).unwrap();
        round::add_equip_action(&mut v, ObjectId(1), 0x77, 0x20, 1, 9).unwrap();
        // AddUnequipAction: an item that isn't there is unequipped all the same; kind 7
        // the repository, p3.
        round::add_unequip_action(&mut v, ObjectId(1), 0x55, 0x123, 0).unwrap();
    }
    assert_eq!(kinds(&a), [7, 6, 1]);
    let equip = &a.combat_round.actions[1];
    assert_eq!((equip.due, equip.duration, equip.target, equip.param_84), (0, 0x5dc, 0x77, 9));
    assert_eq!((equip.field(0x1c, 4), equip.field(0x54, 4), equip.field(0x20, 4), equip.flag_18), (0x20, 1, INVALID, 1));
    let unequip = &a.combat_round.actions[0];
    assert_eq!((unequip.target, unequip.field(0x20, 4), unequip.field(0x1c, 4)), (0x55, 0x123, 0));
    // An unequip of an item that is there asks CanUnEquipWeapon, which the view leaves (Left).
    let mut v = RulesView::new_mut(&t, vec![&mut a], server());
    assert!(round::add_unequip_action(&mut v, ObjectId(1), 0x77, 0, 0).is_err());
}

#[test]
fn the_attack_and_move_actions_are_queued_in_due_order() {
    let t = tables();
    let mut a = creature(1);
    a.combat_round.add_action(RoundActionData { due: 5, kind: 2, ..RoundActionData::cleared() });
    {
        let mut v = RulesView::new_mut(&t, vec![&mut a], server());
        tsl_combat::Fields::set_creature_field(&mut v, ObjectId(1), tsl_combat::creature_field::LAST_ATTACK_TARGET, INVALID);
        round::add_attack_action_with(&mut v, ObjectId(1), 0x42, [1, 2, 3]).unwrap();
        round::add_move_action(&mut v, ObjectId(1), 0x43, [0x3f80_0000, 0, 0x4000_0000], 1).unwrap();
        assert_eq!(tsl_combat::Fields::creature_field(&v, ObjectId(1), tsl_combat::creature_field::LAST_ATTACK_TARGET), 0x42);
    }
    // Both due at 0: before the action due at 5, in the order made.
    assert_eq!(kinds(&a), [1, 0xc, 2]);
    let attack = a.combat_round.actions[0].words();
    assert_eq!((attack[1] & 0xffff, attack[5], attack[6], attack[0x1d], attack[0x1e], attack[0x1f], attack[0x20]), (0x2719, 0x42, 1, 1, 1, 2, 3));
    let mv = a.combat_round.actions[1].words();
    assert_eq!((mv[5], mv[0x15], mv[0xe], mv[0xf], mv[0x10]), (0x43, 1, 0x3f80_0000, 0, 0x4000_0000));
}

#[test]
fn two_unarmed_creatures_pair_up_only_with_the_feat() {
    // ResolveChoreographedState: nothing in the right hand (GetItemInSlot(0x10)); both
    // with feat 0xcf, and the target a creature with nothing there.
    let t = tables();
    let (mut a, mut b) = (creature(1), creature(2));
    {
        let mut v = RulesView::new_mut(&t, vec![&mut a, &mut b], server());
        assert_eq!(round::resolve_choreographed_state(&mut v, ObjectId(1), 2), Ok(0));
    }
    a.stats.rules.feats.push(0xcf);
    {
        let mut v = RulesView::new_mut(&t, vec![&mut a, &mut b], server());
        assert_eq!(round::resolve_choreographed_state(&mut v, ObjectId(1), 2), Ok(0), "the target lacks it");
    }
    b.stats.rules.feats.push(0xcf);
    {
        let mut v = RulesView::new_mut(&t, vec![&mut a, &mut b], server());
        assert_eq!(round::resolve_choreographed_state(&mut v, ObjectId(1), 2), Ok(1));
        assert_eq!(round::resolve_choreographed_state(&mut v, ObjectId(1), 9), Ok(0), "no such object");
        assert_eq!(round::creature_weapons_only(&v, ObjectId(1)), Ok(false));
    }
    b.equipment.push((0x4000, tsl_world::Item::new(ObjectId(0x88))));
    let v = RulesView::new_mut(&t, vec![&mut a, &mut b], server());
    assert_eq!(round::creature_weapons_only(&v, ObjectId(2)), Ok(true), ": a creature weapon and empty hands");
}
