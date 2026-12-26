use tsl_rules::game_effect::GameEffect;

/// CGameObject +8 for a placeable.
pub const TYPE_PLACEABLE: u8 = 9;
/// CGameObject +8 for a door.
pub const TYPE_DOOR: u8 = 10;

/// The type of the effect PostProcess applies for a hardness: damage resistance (2), its first
/// integer every damage type (0x3fff), its second the hardness; duration type 2 (permanent).
pub const HARDNESS_EFFECT: u16 = 2;
pub const HARDNESS_TYPES: i32 = 0x3fff;

/// A door as the combat code reads and writes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Breakable {
    /// CGameObject +8 (always a door here).
    pub kind: u8,
    /// (the object's position).
    pub position: [f32; 3],
    /// The area's id.
    pub area: u32,
    /// : the plot flag (the damage handler sets it on a door it killed).
    pub plot: u32,
    pub hit_points: i32,
    pub max_hit_points: i32,
    pub bonus_hit_points: i32,
    pub min_one_hp: u32,
    /// CSWSDoor : an open door is no target for a round.
    pub open_state: u8,
    /// CSWSDoor (the damage handler clears it before it opens a dead door).
    pub locked: u32,
    pub animation: u32,
    pub hardness: u8,
    /// When `true` (inventory container placeables like footlockers & plasteel cylinders), bashing
    /// to 0 HP unlocks and swings the container open while keeping it in the area with an empty
    /// health bar (`0 / max_hp`) instead of destroying it into a Remains pouch.
    pub open_on_bash: bool,
}

impl Breakable {
    /// Whether the door's own virtual GetDead (CSWSPlaceable::GetDead, which a door
    /// shares): not with the plot flag set, else 0 hit points or fewer (GetCurrentHitPoints(0):
    /// the hit points plus the bonus, as a short).
    pub fn dead(&self) -> bool {
        self.plot == 0 && ((self.hit_points.wrapping_add(self.bonus_hit_points)) as i16) < 1
    }

    /// CSWSObject::SetCurrentHitPoints: the value, at least 1 with Min1HP.
    pub fn set_hit_points(&mut self, value: i32) {
        self.hit_points = if self.min_one_hp != 0 && value < 1 { 1 } else { value };
    }

    /// The effect CSWSDoor::PostProcess applies for a hardness above 0: CGameEffect(1), then
    /// type 2, subtype & ~7 | 2, = 0, integers 0 = 0x3fff
    /// and 1 = the hardness (the other integers the constructor's 0; the creator the constructor's
    /// OBJECT_INVALID).
    pub fn hardness_effect(&self, id: u64) -> Option<GameEffect> {
        if self.hardness == 0 {
            return None;
        }
        let mut e = GameEffect::new(id, 1);
        e.kind = HARDNESS_EFFECT;
        e.subtype = (e.subtype & !7) | 2;
        e.with_id = 0;
        if let Some(ints) = e.ints.as_mut() {
            ints[0] = HARDNESS_TYPES;
            ints[1] = self.hardness as i32;
        }
        Some(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn door() -> Breakable {
        Breakable { kind: TYPE_DOOR, position: [0.0; 3], area: 1, plot: 0, hit_points: 15, max_hit_points: 15, bonus_hit_points: 0, min_one_hp: 0, open_state: 0, locked: 1, animation: 0x2726, hardness: 100, open_on_bash: false }
    }

    #[test]
    fn a_door_is_dead_at_no_hit_points_unless_it_is_plot() {
        let mut d = door();
        assert!(!d.dead());
        d.set_hit_points(0);
        assert!(d.dead());
        d.plot = 1;
        assert!(!d.dead(), "CSWSPlaceable::GetDead: the plot flag says not dead");
    }

    #[test]
    fn min_one_hp_keeps_one() {
        let mut d = door();
        d.min_one_hp = 1;
        d.set_hit_points(-4);
        assert_eq!(d.hit_points, 1);
        assert!(!d.dead());
    }

    #[test]
    fn the_hardness_is_a_resistance_to_every_damage_type() {
        let e = door().hardness_effect(7).expect("a hardness above 0");
        assert_eq!((e.kind, e.subtype & 7, e.int(0), e.int(1)), (2, 2, Some(0x3fff), Some(100)));
        assert_eq!((e.with_id, e.creator), (0, crate::INVALID.0), "PostProcess writes = 0 and leaves the constructor's creator");
        let mut soft = door();
        soft.hardness = 0;
        assert!(soft.hardness_effect(8).is_none());
    }
}
