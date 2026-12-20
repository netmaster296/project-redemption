//! The HUD's action queue: the four small icons under the combat message that show what the
//! player character is about to do, from
//! the server creature's action list and its combat round.
//!
//! What tsl-world does not keep: the combat round's taken action (the node
//! took off the list), so [`Queue::taken`] is only what the caller can say.

/// The action kinds the queue reads: the game's numbers.
pub mod kind {
    /// AIActionAttackObject, which the round's attack action stands behind.
    pub const ATTACK: u32 = 0xc;
    /// AIActionCastSpell (a Force power; value 0 is the spell).
    pub const CAST_SPELL: u32 = 0xf;
    /// AIActionItemCastSpell's item use (value 0 is the item's object id).
    pub const USE_ITEM: u32 = 0x2e;
    /// The combat action (AIActionCombat), which runs the round.
    pub const COMBAT: u32 = 0x3f;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoundItem {
    pub kind: u8,
    pub spell: u32,
    pub feat: u32,
    pub item: u32,
}

/// What GetActionIcon asks the game: the spell table (CSWSpellArray::GetSpell, CSWSpell the
/// icon), the feat table and the server's items
/// (CServerExoApp::GetItemByGameObjectID, CSWSItem::GetIcon). `None` is a null pointer or an
/// empty name.
pub trait Rules {
    fn spell_icon(&self, spell: u32) -> Option<String>;
    fn feat_icon(&self, feat: u16) -> Option<String>;
    fn item_icon(&self, item: u32) -> Option<String>;
}

/// The icon and its mask (CResRefs: an empty one is no picture).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Icon {
    pub icon: String,
    pub mask: String,
}

fn set(out: &mut Icon, icon: &str, mask: &str) {
    out.icon = resref(icon);
    out.mask = resref(mask);
}

/// CResRef::operator= from a name: at most 16 characters, lower case, up to the first NUL.
pub fn resref(name: &str) -> String {
    name.bytes().take(16).take_while(|&b| b != 0).map(|b| b.to_ascii_lowercase() as char).collect()
}

/// The round action's own icon: the cases both of GetActionIcon's switches share (a round
/// action of kind 1, 6, 7, 9, 10 or 0xb).
fn round_icon(r: &dyn Rules, out: &mut Icon, item: &RoundItem) {
    match item.kind {
        1 => set(out, "i_attack", "i_attackm"),
        6 => set(out, "i_equip", "i_equipm"),
        7 => set(out, "i_unequip", "i_equipm"),
        9 => {
            if let Some(icon) = r.spell_icon(item.spell) {
                set(out, &icon, "i_powerm");
            }
        }
        10 => {
            if let Some(icon) = r.item_icon(item.item) {
                set(out, &icon, "i_useitemm");
            }
        }
        0xb => {
            if let Some(icon) = r.feat_icon((item.feat & 0xffff) as u16) {
                set(out, &icon, "i_featm");
            }
        }
        _ => {}
    }
}

/// A spell the game's table lacks for a 0xf
/// gives no icon here.
pub fn action_icon(r: &dyn Rules, action: Option<(u32, u32)>, item: Option<&RoundItem>, stance: Option<bool>) -> Icon {
    let mut out = Icon::default();
    let (k, value) = action.unwrap_or((kind::ATTACK, 0));
    match k {
        kind::ATTACK => {
            if let Some(item) = item {
                round_icon(r, &mut out, item);
            }
        }
        kind::CAST_SPELL => {
            if let Some(icon) = r.spell_icon(value) {
                set(&mut out, &icon, "i_powerm");
            }
        }
        kind::USE_ITEM => {
            if let Some(icon) = r.item_icon(value) {
                set(&mut out, &icon, "i_useitemm");
            }
        }
        kind::COMBAT => match item {
            None => match stance {
                Some(true) => set(&mut out, "i_stancedef", "i_stancedefm"),
                _ => set(&mut out, "i_attack", "i_attackm"),
            },
            Some(item) => match item.kind {
                0xd => set(&mut out, "i_stancedef", "i_stancedefm"),
                0xe => set(&mut out, "i_swtchwpn", "i_swtchwpn"),
                _ => round_icon(r, &mut out, item),
            },
        },
        _ => {}
    }
    out
}

/// What reads of the player character's server creature.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Queue {
    /// The action queue: each node's kind and first value. Only the first four
    /// can show.
    pub actions: Vec<(u32, u32)>,
    /// The combat round's (the round is on) and its byte (the
    /// kind of the action AIActionCombat took, nonzero while one is).
    pub round_on: bool,
    pub taken_kind: u8,
    /// The round's action list.
    pub round: Option<Vec<RoundItem>>,
    /// The round's taken action, if the caller knows it.
    pub taken: Option<RoundItem>,
    /// on the server creature: None when the player character or its server
    /// creature is missing.
    pub stance: Option<bool>,
}

/// One write the fill makes to a queue label.
#[derive(Clone, Debug, PartialEq)]
pub enum Write {
    /// SetFillImage on the label's border parameters.
    Image { slot: usize, image: String },
    /// The border's alpha: 0.25 or 1.0.
    Alpha { slot: usize, alpha: f32 },
    /// The label's flag word bit 1 set or cleared.
    Visible { slot: usize, on: bool },
}

/// 0x3e800000, the dim first label.
pub const DIM: f32 = 0.25;

struct Filler {
    writes: Vec<Write>,
    count: usize,
    has: bool,
}

impl Filler {
    /// : an empty icon shows nothing.
    fn show(&mut self, icon: &Icon) {
        if icon.icon.is_empty() {
            return;
        }
        let slot = self.count;
        self.writes.push(Write::Image { slot, image: icon.icon.clone() });
        let alpha = if !self.has && slot == 0 { DIM } else { 1.0 };
        self.writes.push(Write::Alpha { slot, alpha });
        self.count += 1;
        self.writes.push(Write::Visible { slot, on: true });
    }
}

/// : the writes to the four labels. `has` is the round on with a taken action.
pub fn fill(r: &dyn Rules, q: &Queue) -> Vec<Write> {
    let has = q.round_on && q.taken_kind != 0;
    let mut f = Filler { writes: Vec::new(), count: 0, has };
    let mut done = false;
    for &(k, value) in &q.actions {
        if f.count >= 4 {
            break;
        }
        let node = Some((k, value));
        if ((k == kind::COMBAT && has) || k == kind::ATTACK || k == kind::CAST_SPELL || k == kind::USE_ITEM) && !done {
            match &q.taken {
                Some(t) => {
                    done = true;
                    let icon = action_icon(r, node, Some(t), q.stance);
                    f.show(&icon);
                }
                None if k != kind::COMBAT => {
                    let icon = action_icon(r, node, None, q.stance);
                    f.show(&icon);
                    done = true;
                }
                None => {}
            }
        }
        if k == kind::COMBAT
            && let Some(list) = &q.round
        {
            if list.is_empty() {
                if !done {
                    let icon = action_icon(r, node, q.taken.as_ref(), q.stance);
                    f.show(&icon);
                }
            } else {
                for item in list {
                    if f.count >= 4 {
                        break;
                    }
                    let icon = action_icon(r, node, Some(item), q.stance);
                    f.show(&icon);
                }
            }
        }
    }
    for slot in f.count..4 {
        f.writes.push(Write::Visible { slot, on: false });
    }
    f.writes
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Show {
    Flag { at: u32, on: bool },
    /// (the combat message's timer) = -1.0.
    MessageTimerIdle,
    Move { at: u32, dy: i32 },
    /// += dy.
    Add5d48 { dy: i32 },
    MoveIndicator { index: u32, dy: i32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShowIn {
    pub f_a904: u32,
    pub f_6e54: u32,
    pub f_732c: u32,
    pub height: u8,
}

/// The controls whose flag dwords ShowActionQueue sets or clears: the combat backgrounds' three (stride 0x148), the five
/// buttons and messages, the two the hidden-flag word allows, and the four queue labels.
const BACKGROUNDS: u32 = 0x644c;
const FLAGS: [u32; 4] = [0x6e0c, 0x689c, 0x6a6c, 0x6c3c];
const GATED: [u32; 2] = [0x6f54, 0x709c];
const MOVED: [u32; 3] = [0x596c, 0x5ab4, 0x5d5c];

/// ShowActionQueue(on): nothing when `on` is the combat mode it already has (compared whole: a value other than 0 and 1 is
/// never equal); else the flags of the HUD and its controls, and, unless it hides with the control already hidden, the
/// controls and the indicators moved by the queue's height (down when it shows, back up when it hides).
pub fn show_action_queue(on: u32, i: &ShowIn) -> Vec<Show> {
    let mut out = Vec::new();
    if on == (i.f_a904 >> 1) & 1 {
        return out;
    }
    let bit = on & 1 != 0;
    let moves = !(on == 0 && (i.f_6e54 >> 1) & 1 == 0);
    out.push(Show::Flag { at: 0xa904, on: bit });
    for k in 0..3 {
        out.push(Show::Flag { at: BACKGROUNDS + k * 0x148 + 0x48, on: bit });
    }
    for base in FLAGS {
        out.push(Show::Flag { at: base + 0x48, on: bit });
    }
    if i.f_732c == 0 {
        for base in GATED {
            out.push(Show::Flag { at: base + 0x48, on: bit });
        }
    }
    for k in 0..4 {
        out.push(Show::Flag { at: 0x5f2c + k * 0x148 + 0x48, on: bit });
    }
    let dy = if on == 0 {
        out.push(Show::MessageTimerIdle);
        -(i.height as i32)
    } else {
        i.height as i32
    };
    if moves {
        for at in MOVED {
            out.push(Show::Move { at, dy });
        }
        out.push(Show::Add5d48 { dy });
        for index in 0..13 {
            out.push(Show::MoveIndicator { index, dy });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Table;

    impl Rules for Table {
        fn spell_icon(&self, spell: u32) -> Option<String> {
            (spell < 100).then(|| format!("ip_{spell}"))
        }
        fn feat_icon(&self, feat: u16) -> Option<String> {
            (feat < 100).then(|| format!("if_{feat}"))
        }
        fn item_icon(&self, item: u32) -> Option<String> {
            (item != 0x7f00_0000).then(|| format!("it_{item:x}"))
        }
    }

    fn images(w: &[Write]) -> Vec<(usize, &str)> {
        w.iter().filter_map(|w| if let Write::Image { slot, image } = w { Some((*slot, image.as_str())) } else { None }).collect()
    }

    #[test]
    fn a_power_cast_shows_its_spell_icon_under_the_power_mask() {
        // Case 0xf reads the node's first value as the spell.
        let i = action_icon(&Table, Some((kind::CAST_SPELL, 5)), None, None);
        assert_eq!(i, Icon { icon: "ip_5".into(), mask: "i_powerm".into() });
        let i = action_icon(&Table, Some((kind::USE_ITEM, 0x1234)), None, None);
        assert_eq!(i, Icon { icon: "it_1234".into(), mask: "i_useitemm".into() });
        // An item the server lacks (GetItemByGameObjectID 0): nothing.
        assert_eq!(action_icon(&Table, Some((kind::USE_ITEM, 0x7f00_0000)), None, None), Icon::default());
    }

    #[test]
    fn the_attack_node_needs_the_round_action_for_its_icon() {
        let r = RoundItem { kind: 6, ..Default::default() };
        assert_eq!(action_icon(&Table, Some((kind::ATTACK, 0)), Some(&r), None).icon, "i_equip");
        // A null node is an attack (0xc) too, and a null item gives nothing.
        assert_eq!(action_icon(&Table, None, None, None), Icon::default());
        let r = RoundItem { kind: 0xd, ..Default::default() };
        // 0xd and 0xe are the combat action's cases only.
        assert_eq!(action_icon(&Table, Some((kind::ATTACK, 0)), Some(&r), None), Icon::default());
        assert_eq!(action_icon(&Table, Some((kind::COMBAT, 0)), Some(&r), None).icon, "i_stancedef");
        let r = RoundItem { kind: 0xe, ..Default::default() };
        assert_eq!(action_icon(&Table, Some((kind::COMBAT, 0)), Some(&r), None), Icon { icon: "i_swtchwpn".into(), mask: "i_swtchwpn".into() });
    }

    #[test]
    fn the_combat_action_without_a_round_action_asks_the_stance() {
        let c = Some((kind::COMBAT, 0));
        assert_eq!(action_icon(&Table, c, None, None).icon, "i_attack");
        assert_eq!(action_icon(&Table, c, None, Some(false)).icon, "i_attack");
        assert_eq!(action_icon(&Table, c, None, Some(true)), Icon { icon: "i_stancedef".into(), mask: "i_stancedefm".into() });
    }

    #[test]
    fn a_round_actions_feat_word_is_cut_to_sixteen_bits() {
        let r = RoundItem { kind: 0xb, feat: 0x1_0007, ..Default::default() };
        assert_eq!(action_icon(&Table, Some((kind::ATTACK, 0)), Some(&r), None).icon, "if_7");
        let r = RoundItem { kind: 9, spell: 100, ..Default::default() };
        assert_eq!(action_icon(&Table, Some((kind::COMBAT, 0)), Some(&r), None), Icon::default());
    }

    #[test]
    fn the_first_label_is_dim_unless_the_round_is_on() {
        let q = Queue { actions: vec![(kind::CAST_SPELL, 5), (kind::USE_ITEM, 9)], ..Default::default() };
        let w = fill(&Table, &q);
        // No taken action: the first node asks for itself (and is a quarter bright); the second
        // does not (local_80 is set once a node has asked).
        assert_eq!(images(&w), [(0, "ip_5")]);
        assert_eq!(w[1], Write::Alpha { slot: 0, alpha: 0.25 });
        assert_eq!(w[2], Write::Visible { slot: 0, on: true });
        // The three labels the walk did not reach are hidden, in order.
        assert_eq!(&w[3..], [Write::Visible { slot: 1, on: false }, Write::Visible { slot: 2, on: false }, Write::Visible { slot: 3, on: false }]);
        let q = Queue { round_on: true, taken_kind: 1, ..q };
        let w = fill(&Table, &q);
        assert_eq!(w[1], Write::Alpha { slot: 0, alpha: 1.0 });
    }

    #[test]
    fn a_taken_action_takes_the_first_node_and_the_rest_wait() {
        // Two attack nodes queued with the round's taken action a feat: only the first node asks
        // (local_80), and it is given the taken action, which an attack node names the icon by.
        let taken = RoundItem { kind: 0xb, feat: 3, ..Default::default() };
        let q = Queue { actions: vec![(kind::ATTACK, 0), (kind::ATTACK, 0)], taken: Some(taken), ..Default::default() };
        let w = fill(&Table, &q);
        assert_eq!(images(&w), [(0, "if_3")]);
        // A power cast names its own spell whatever the round took.
        let q = Queue { actions: vec![(kind::CAST_SPELL, 5)], taken: Some(taken), ..Default::default() };
        assert_eq!(images(&fill(&Table, &q)), [(0, "ip_5")]);
    }

    #[test]
    fn the_combat_action_lists_the_rounds_actions_up_to_four() {
        let list: Vec<RoundItem> = (0..6).map(|i| RoundItem { kind: 9, spell: i, ..Default::default() }).collect();
        let q = Queue { actions: vec![(kind::COMBAT, 1)], round_on: true, taken_kind: 1, round: Some(list), ..Default::default() };
        let w = fill(&Table, &q);
        assert_eq!(images(&w), [(0, "ip_0"), (1, "ip_1"), (2, "ip_2"), (3, "ip_3")]);
        assert!(!w.iter().any(|w| matches!(w, Write::Visible { on: false, .. })));
        // An empty list with nothing taken: the combat action's own icon, the attack.
        let q = Queue { actions: vec![(kind::COMBAT, 1)], round_on: true, taken_kind: 1, round: Some(Vec::new()), ..Default::default() };
        assert_eq!(images(&fill(&Table, &q)), [(0, "i_attack")]);
        // No list at all: nothing, and every label hides.
        let q = Queue { actions: vec![(kind::COMBAT, 1)], round_on: true, taken_kind: 1, round: None, ..Default::default() };
        assert_eq!(fill(&Table, &q).len(), 4);
    }

    #[test]
    fn a_combat_action_with_no_round_on_is_skipped_by_the_first_block() {
        // 0x3f counts for the first block only with the round on and a taken action (`has`).
        let q = Queue { actions: vec![(kind::COMBAT, 1)], round: Some(Vec::new()), ..Default::default() };
        // The second block still runs (the list is empty, nothing is done yet): the attack.
        assert_eq!(images(&fill(&Table, &q)), [(0, "i_attack")]);
        let w = fill(&Table, &q);
        assert_eq!(w[1], Write::Alpha { slot: 0, alpha: 0.25 });
    }

    #[test]
    fn showing_the_queue_sets_every_flag_and_moves_by_the_height() {
        let hud = ShowIn { f_a904: 0, f_6e54: 0, f_732c: 0, height: 0 };
        let w = show_action_queue(1, &hud);
        // The HUD's word, three backgrounds, four controls, two gated, four labels; three moves, thirteen indicators.
        assert_eq!(w.iter().filter(|s| matches!(s, Show::Flag { on: true, .. })).count(), 1 + 3 + 4 + 2 + 4);
        assert_eq!(w[0], Show::Flag { at: 0xa904, on: true });
        assert!(w.contains(&Show::Flag { at: 0x5f2c + 3 * 0x148 + 0x48, on: true }));
        assert!(w.contains(&Show::Move { at: 0x5d5c, dy: 0 }) && w.contains(&Show::MoveIndicator { index: 12, dy: 0 }));
        assert!(!w.contains(&Show::MessageTimerIdle));
        // Already on: nothing. A hidden-flag word of 1 keeps the two gated controls as they are.
        assert!(show_action_queue(1, &ShowIn { f_a904: 2, ..hud }).is_empty());
        let w = show_action_queue(1, &ShowIn { f_732c: 1, height: 9, ..hud });
        assert!(!w.contains(&Show::Flag { at: 0x6f54 + 0x48, on: true }));
        assert!(w.contains(&Show::Move { at: 0x596c, dy: 9 }));
        // Hiding: the timer idles and everything moves back up; with hidden already nothing moves.
        let w = show_action_queue(0, &ShowIn { f_a904: 2, f_6e54: 2, f_732c: 0, height: 9 });
        assert!(w.contains(&Show::MessageTimerIdle) && w.contains(&Show::Add5d48 { dy: -9 }));
        let w = show_action_queue(0, &ShowIn { f_a904: 2, f_6e54: 0, f_732c: 0, height: 9 });
        assert!(w.contains(&Show::MessageTimerIdle) && !w.iter().any(|s| matches!(s, Show::Move { .. })));
        // A value of 2 is never "already": it sets the bit it is the low bit of (0).
        assert!(!show_action_queue(2, &ShowIn { f_a904: 2, ..hud }).is_empty());
    }

    #[test]
    fn resrefs_are_lower_case_and_sixteen_long() {
        assert_eq!(resref("I_PowerM"), "i_powerm");
        assert_eq!(resref("abcdefghijklmnopqrstuvwxyz"), "abcdefghijklmnop");
        assert_eq!(resref(""), "");
    }
}
