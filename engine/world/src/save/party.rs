//! CSWPartyTable::SaveTableInfo: PARTYTABLE.res ("PT "), and the party's files in
//! GAMEINPROGRESS: CSWPartyTable::UpdateInventory ("INV ": the party's items, SaveItem
//! each, no ObjectId) and UpdateMembers (each NPC and puppet in the world through
//! SaveCreature into a "UTC " file, AVAILNPCn / AVAILPUPn).
//!
//! The table's fields are what the world carries (tsl-world doesn't model the party table yet:
//! tsl-sim reads it through tsl-formats). What's modelled here is how the game writes them:
//! depth first, but for two of its quirks. FORFEITVIOL and FORFEITCONDS go into the struct the
//! code last added, the side deck's last element, after two later fields of the table itself
//! (PT_TUT_WND_SHOWN, PT_LAST_GUI_PNL); PT_DISABLEMAP, PT_DISABLEREGEN and the status summary
//! (CStatusSummary::SaveToGFF) into the cost multipliers' last element, right after it. The
//! pazaak card list's 24th element is the cheat flag as a BYTE.

use super::gff::{Builder, F, Out};
use crate::gff::{Reader, Reads};

/// The side deck's last element's fields the game writes late (into the struct it last added).
const LATE: [&str; 2] = ["FORFEITVIOL", "FORFEITCONDS"];

/// SaveTableInfo's file from the table's fields (a PARTYTABLE.res's top-level struct, as
/// stored).
pub fn write_party_table(top: &Out) -> Vec<u8> {
    let mut b = Builder::create(b"PT  ");
    let mut deferred: Option<(u32, Out)> = None;
    for (label, f) in &top.fields {
        if label == "PT_FB_MSG_LIST"
            && let Some((element, late)) = deferred.take()
        {
            b.emit(element, &late);
        }
        match f {
            F::List(items) if label == "PT_PAZSIDELIST" => {
                let Some(list) = b.add_list(0, label) else { continue };
                for (i, item) in items.iter().enumerate() {
                    let Some(e) = b.add_list_element(list, item.id) else { continue };
                    if i + 1 == items.len() {
                        let (late, now): (Vec<_>, Vec<_>) = item.fields.iter().cloned().partition(|(l, _)| LATE.contains(&l.as_str()));
                        b.emit(e, &Out { id: item.id, fields: now });
                        deferred = Some((e, Out { id: item.id, fields: late }));
                    } else {
                        b.emit(e, item);
                    }
                }
            }
            _ => b.emit_field(0, label, f),
        }
    }
    if let Some((element, late)) = deferred {
        b.emit(element, &late);
    }
    b.pack(0, 0);
    b.image()
}

/// UpdateInventory's file: the party's items (each SaveItem's fields, struct 0).
pub fn write_inventory(items: &[Out]) -> Vec<u8> {
    let mut top = Out::new(u32::MAX);
    top.list("ItemList", items.to_vec());
    super::gff::write_gff(b"INV ", &top)
}

// --- the table's fields -------------------------------------------------------------------------

/// CStatusSummary (the in-game GUI's, 10 DWORDs): what CStatusSummary::SaveToGFF
/// writes into the cost multipliers' last element and reads back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatusSummary {
    /// +0: the pending flags (bits 0 DISPLAYSPENDING, 1 SOUNDPENDING, 2 ITEMRECEIVED, 3
    /// ITEMLOST, 4 JOURNAL, 5 LEVELUPSOUND, 6 NEWQUESTSOUND, 7 COMPLETESOUND, 8
    /// DARKALIGNSOUND, 9 LIGHTALIGNSOUND, 10 CREDITSNET).
    pub flags: u32,
    /// +4, +5.
    pub light_shift: u8,
    pub dark_shift: u8,
    /// +8... : CREDITS, XP, STEALTHXP, SUPPRESSED, INFGAIN, INFLOST, MAXFPGAIN, MAXFPLOST.
    pub values: [u32; 8],
}

/// The flag bits SaveToGFF writes, in its order (the BYTEs among its fields).
const STATUS_BITS: [(&str, u32); 11] = [
    ("DISPLAYSPENDING", 0),
    ("ITEMRECEIVED", 2),
    ("ITEMLOST", 3),
    ("JOURNAL", 4),
    ("CREDITSNET", 10),
    ("SOUNDPENDING", 1),
    ("LEVELUPSOUND", 5),
    ("NEWQUESTSOUND", 6),
    ("COMPLETESOUND", 7),
    ("DARKALIGNSOUND", 8),
    ("LIGHTALIGNSOUND", 9),
];

impl StatusSummary {
    /// The 10 DWORDs as the GUI holds them.
    pub fn from_words(w: &[u32; 10]) -> StatusSummary {
        let mut values = [0; 8];
        values.copy_from_slice(&w[2..]);
        StatusSummary { flags: w[0], light_shift: w[1] as u8, dark_shift: (w[1] >> 8) as u8, values }
    }

    /// CStatusSummary::SaveToGFF's fields, in its order.
    pub fn save_into(&self, e: &mut Out) {
        let bit = |b: u32| (self.flags >> b) & 1;
        for (label, b) in &STATUS_BITS[..4] {
            e.byte(label, bit(*b));
        }
        e.byte("LIGHTSHIFT", self.light_shift as u32);
        e.byte("DARKSHIFT", self.dark_shift as u32);
        e.int("CREDITS", self.values[0]);
        e.byte("CREDITSNET", bit(10));
        e.int("XP", self.values[1]);
        e.int("STEALTHXP", self.values[2]);
        for (label, b) in &STATUS_BITS[5..] {
            e.byte(label, bit(*b));
        }
        for (label, v) in ["SUPPRESSED", "INFGAIN", "INFLOST", "MAXFPGAIN", "MAXFPLOST"].into_iter().zip(&self.values[3..]) {
            e.int(label, *v);
        }
    }

    /// : each field read with the summary's own value as the default (the flags
    /// keep their other bits; INFGAIN... MAXFPLOST default to 0).
    pub fn load<R: Reader + ?Sized>(&mut self, r: &R, s: u32) {
        let flag = |this: &mut StatusSummary, label: &str, b: u32| {
            let v = r.byte(s, label, ((this.flags >> b) & 1) as u8).1 as u32;
            this.flags = (this.flags & !(1 << b)) | ((v & 1) << b);
        };
        for (label, b) in &STATUS_BITS[..4] {
            flag(self, label, *b);
        }
        self.light_shift = r.byte(s, "LIGHTSHIFT", self.light_shift).1;
        self.dark_shift = r.byte(s, "DARKSHIFT", self.dark_shift).1;
        self.values[0] = r.int(s, "CREDITS", self.values[0]).1;
        flag(self, "CREDITSNET", 10);
        self.values[1] = r.int(s, "XP", self.values[1]).1;
        self.values[2] = r.int(s, "STEALTHXP", self.values[2]).1;
        for (label, b) in &STATUS_BITS[5..] {
            flag(self, label, *b);
        }
        self.values[3] = r.int(s, "SUPPRESSED", self.values[3]).1;
        for (i, label) in ["INFGAIN", "INFLOST", "MAXFPGAIN", "MAXFPLOST"].into_iter().enumerate() {
            self.values[4 + i] = r.int(s, label, 0).1;
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JournalEntry {
    pub plot: Vec<u8>,
    pub state: u32,
    pub date: u32,
    pub time: u32,
}

/// A message of the GUI's feedback or combat buffer (0x10 bytes: the text, its type at +8, its
/// colour ).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    pub text: Vec<u8>,
    pub kind: u32,
    pub color: u8,
}

/// What PARTYTABLE.res holds: CSWPartyTable's fields and the
/// client's parts SaveTableInfo writes with them (the in-game GUI's tutorial windows, last
/// panel, message buffers and status summary; the base items' cost multipliers; the journal).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PartyTable {
    pub pc_name: Vec<u8>,
    pub gold: u32,
    pub item_component: u32,
    pub item_chemical: u32,
    pub swoop: [u32; 3],
    pub xp_pool: u32,
    /// (SaveTableInfo sets it from GetTotalPlayedSeconds first).
    pub played_seconds: u32,
    pub controlled_npc: u32,
    pub solo_mode: u32,
    pub cheat_used: u32,
    /// +8 (the count at +0), the leader's NPC number.
    pub members: Vec<u32>,
    pub leader: u32,
    /// (the count at +4).
    pub puppets: Vec<u32>,
    pub puppet_available: [u32; 3],
    pub puppet_selectable: [u8; 3],
    pub npc_available: [u32; 12],
    pub npc_selectable: [u8; 12],
    pub influence: [u32; 12],
    pub ai_state: u32,
    pub follow_state: u32,
    pub planets: [u32; 16],
    pub planets_selectable: [u32; 16],
    pub selected_planet: u32,
    pub pazaak_cards: [u32; 23],
    pub side_deck: [u32; 10],
    pub tutorial_windows: Vec<u8>,
    pub last_gui_panel: u32,
    pub forfeit_violations: u32,
    pub forfeit_conditions: u32,
    pub feedback: Vec<Message>,
    pub dialogue: Vec<(Vec<u8>, Vec<u8>)>,
    pub combat: Vec<Message>,
    /// Each base item's cost multiplier, float bits.
    pub cost_multipliers: Vec<u32>,
    pub disable_map: u32,
    pub disable_regen: u32,
    pub status: StatusSummary,
    pub journal_sort: u32,
    pub journal: Vec<JournalEntry>,
}

impl PartyTable {
    pub fn cleared(base_items: usize) -> PartyTable {
        let mut pazaak_cards = [0u32; 23];
        for c in pazaak_cards.iter_mut().take(10) {
            *c = 1;
        }
        PartyTable {
            controlled_npc: u32::MAX,
            leader: u32::MAX,
            npc_selectable: [1; 12],
            puppet_selectable: [1; 3],
            influence: [u32::MAX; 12],
            selected_planet: u32::MAX,
            pazaak_cards,
            side_deck: [u32::MAX; 10],
            cost_multipliers: vec![1f32.to_bits(); base_items],
            ..PartyTable::default()
        }
    }

    /// SaveTableInfo's fields (PARTYTABLE.res's top-level struct), as the file holds them: the
    /// late fields are where the file has them (FORFEITVIOL and FORFEITCONDS in the side deck's
    /// last element, PT_DISABLEMAP, PT_DISABLEREGEN and the status summary in the cost
    /// multipliers' last), and `write_party_table` lays it out in the game's write order.
    pub fn save(&self) -> Out {
        let mut w = Out::new(u32::MAX);
        w.string("PT_PCNAME", &self.pc_name);
        w.dword("PT_GOLD", self.gold);
        w.dword("PT_ITEM_COMPONENT", self.item_component);
        w.dword("PT_ITEM_CHEMICAL", self.item_chemical);
        for (i, label) in ["PT_SWOOP1", "PT_SWOOP2", "PT_SWOOP3"].into_iter().enumerate() {
            w.dword(label, self.swoop[i]);
        }
        w.int("PT_XP_POOL", self.xp_pool);
        w.dword("PT_PLAYEDSECONDS", self.played_seconds);
        w.int("PT_CONTROLLED_NPC", self.controlled_npc);
        w.byte("PT_SOLOMODE", self.solo_mode);
        w.byte("PT_CHEAT_USED", self.cheat_used);
        w.byte("PT_NUM_MEMBERS", self.members.len() as u32);
        let members = self
            .members
            .iter()
            .map(|&m| {
                let mut e = Out::new(0);
                e.int("PT_MEMBER_ID", m);
                e.byte("PT_IS_LEADER", (m == self.leader) as u32);
                e
            })
            .collect();
        w.list("PT_MEMBERS", members);
        w.byte("PT_NUM_PUPPETS", self.puppets.len() as u32);
        w.list("PT_PUPPETS", self.puppets.iter().map(|&p| one(|e| e.int("PT_PUPPET_ID", p))).collect());
        let pups = (0..3)
            .map(|i| {
                let mut e = Out::new(0);
                e.byte("PT_PUP_AVAIL", self.puppet_available[i]);
                e.byte("PT_PUP_SELECT", self.puppet_selectable[i] as u32);
                e
            })
            .collect();
        w.list("PT_AVAIL_PUPS", pups);
        let npcs = (0..12)
            .map(|i| {
                let mut e = Out::new(0);
                e.byte("PT_NPC_AVAIL", self.npc_available[i]);
                e.byte("PT_NPC_SELECT", self.npc_selectable[i] as u32);
                e
            })
            .collect();
        w.list("PT_AVAIL_NPCS", npcs);
        w.list("PT_INFLUENCE", self.influence.iter().map(|&v| one(|e| e.int("PT_NPC_INFLUENCE", v))).collect());
        w.int("PT_AISTATE", self.ai_state);
        w.int("PT_FOLLOWSTATE", self.follow_state);
        let mut map = Out::new(0);
        map.dword("GlxyMapNumPnts", 16);
        map.dword("GlxyMapPlntMsk", self.planet_mask());
        map.int("GlxyMapSelPnt", self.selected_planet);
        w.structure("GlxyMap", map);
        let mut cards: Vec<Out> = self.pazaak_cards.iter().map(|&v| one(|e| e.int("PT_PAZAAKCOUNT", v))).collect();
        cards.push(one(|e| e.byte("PT_PAZAAKCOUNT", self.cheat_used)));
        w.list("PT_PAZAAKCARDS", cards);
        let mut side: Vec<Out> = self.side_deck.iter().map(|&v| one(|e| e.int("PT_PAZSIDECARD", v))).collect();
        if let Some(last) = side.last_mut() {
            last.int("FORFEITVIOL", self.forfeit_violations);
            last.int("FORFEITCONDS", self.forfeit_conditions);
        }
        w.list("PT_PAZSIDELIST", side);
        let mut windows = self.tutorial_windows.clone();
        windows.resize(0x21, 0);
        w.void("PT_TUT_WND_SHOWN", &windows);
        w.int("PT_LAST_GUI_PNL", self.last_gui_panel);
        let message = |m: &Message, labels: [&str; 3]| {
            let mut e = Out::new(0);
            e.string(labels[0], &m.text);
            e.dword(labels[1], m.kind);
            e.byte(labels[2], m.color as u32);
            e
        };
        w.list("PT_FB_MSG_LIST", self.feedback.iter().map(|m| message(m, ["PT_FB_MSG_MSG", "PT_FB_MSG_TYPE", "PT_FB_MSG_COLOR"])).collect());
        let dialogue = self
            .dialogue
            .iter()
            .map(|(speaker, text)| {
                let mut e = Out::new(0);
                e.string("PT_DLG_MSG_SPKR", speaker);
                e.string("PT_DLG_MSG_MSG", text);
                e
            })
            .collect();
        w.list("PT_DLG_MSG_LIST", dialogue);
        w.list("PT_COM_MSG_LIST", self.combat.iter().map(|m| message(m, ["PT_COM_MSG_MSG", "PT_COM_MSG_TYPE", "PT_COM_MSG_COOR"])).collect());
        let mut costs: Vec<Out> = self.cost_multipliers.iter().map(|&v| one(|e| e.float("PT_COST_MULT_VALUE", v))).collect();
        if let Some(last) = costs.last_mut() {
            last.int("PT_DISABLEMAP", self.disable_map);
            last.int("PT_DISABLEREGEN", self.disable_regen);
            self.status.save_into(last);
        }
        w.list("PT_COST_MULT_LIST", costs);
        // SaveJournal: only a journal with entries.
        if !self.journal.is_empty() {
            w.int("JNL_SortOrder", self.journal_sort);
            let entries = self
                .journal
                .iter()
                .map(|j| {
                    let mut e = Out::new(0);
                    e.string("JNL_PlotID", &j.plot);
                    e.int("JNL_State", j.state);
                    e.dword("JNL_Date", j.date);
                    e.dword("JNL_Time", j.time);
                    e
                })
                .collect();
            w.list("JNL_Entries", entries);
        }
        w
    }

    /// GlxyMapPlntMsk: bit i for planet i set, bit 16 + i for its selectable flag.
    pub fn planet_mask(&self) -> u32 {
        let mut mask = 0u32;
        for i in 0..16 {
            if self.planets[i] != 0 {
                mask |= 1 << i;
            }
            if self.planets_selectable[i] != 0 {
                mask |= 1 << (i + 16);
            }
        }
        mask
    }

    /// reset of the fields this holds (what LoadTableInfo starts from).
    pub fn reset(&mut self) {
        self.gold = 0;
        self.item_chemical = 0;
        self.item_component = 0;
        self.controlled_npc = u32::MAX;
        self.xp_pool = 0;
        self.played_seconds = 0;
        self.planets = [0; 16];
        self.planets_selectable = [0; 16];
        self.selected_planet = u32::MAX;
        self.solo_mode = 0;
        self.cheat_used = 0;
        self.members.clear();
        self.puppets.clear();
        self.ai_state = 0;
        self.follow_state = 0;
        self.leader = u32::MAX;
        self.npc_available = [0; 12];
        self.npc_selectable = [1; 12];
        self.influence = [u32::MAX; 12];
        self.puppet_available = [0; 3];
        self.puppet_selectable = [1; 3];
        self.pazaak_cards = [0; 23];
        self.pazaak_cards[..10].fill(1);
        self.side_deck = [u32::MAX; 10];
        self.forfeit_violations = 0;
        self.forfeit_conditions = 0;
        self.disable_map = 0;
        self.disable_regen = 0;
    }

    /// CSWPartyTable::LoadTableInfo's reads of PARTYTABLE.res's top-level struct `s` into the
    /// table as it is (after `reset`, as the game's does); `base_items` is how many cost
    /// multipliers it reads (the base item array's count). The message buffers are appended
    /// to; the swoop times, the solo mode (SetSoloMode), the GUI's last panel and the status
    /// summary are read with their own values as defaults. tsl-party's `table_io::load_table_info`
    /// is the function itself (the standalone flow, step by step); this is its result as data, and
    /// sim/tests/party_io.rs checks the two agree over the library.
    ///
    /// The game keeps one CResList and one element CResStruct for the whole load, and a failed
    /// GetList or GetListElement writes neither: a missing list leaves the
    /// previous one, and an element past a list's end the previous element (a side deck of three
    /// cards reads the third for the other seven and for FORFEITVIOL; base items past the stored
    /// cost multipliers take the last one's). Before the first call that writes them the game's
    /// hold stack leftovers; the model reads defaults there (the standalone flow leaves such a file to the
    /// game).
    pub fn load<R: Reader + ?Sized>(&mut self, r: &R, s: u32, base_items: usize) {
        self.reset();
        let mut cur = Cursor::default();
        cur.get_list(r, s, "PT_MEMBERS");
        self.pc_name = r.text(s, "PT_PCNAME", b"").1;
        self.gold = r.dword(s, "PT_GOLD", 0).1;
        self.item_component = r.dword(s, "PT_ITEM_COMPONENT", 0).1;
        self.item_chemical = r.dword(s, "PT_ITEM_CHEMICAL", 0).1;
        for (i, label) in ["PT_SWOOP1", "PT_SWOOP2", "PT_SWOOP3"].into_iter().enumerate() {
            self.swoop[i] = r.dword(s, label, 0).1;
        }
        self.xp_pool = r.int(s, "PT_XP_POOL", 0).1;
        let (found, seconds) = r.dword(s, "PT_PLAYEDSECONDS", 0);
        self.played_seconds = if found { seconds } else { r.dword(s, "PT_PLAYEDMINUTES", 0).1.wrapping_mul(60) };
        self.controlled_npc = r.int(s, "PT_CONTROLLED_NPC", u32::MAX).1;
        self.solo_mode = r.byte(s, "PT_SOLOMODE", self.solo_mode as u8).1 as u32;
        self.cheat_used = r.byte(s, "PT_CHEAT_USED", 0).1 as u32;
        let n = (r.byte(s, "PT_NUM_MEMBERS", 0).1 as u32).min(cur.count(r));
        for i in 0..n {
            cur.get_element(r, i);
            let id = cur.int(r, "PT_MEMBER_ID", u32::MAX);
            self.members.push(id);
            if cur.byte(r, "PT_IS_LEADER", 0) != 0 {
                self.leader = id;
            }
        }
        cur.get_list(r, s, "PT_PUPPETS");
        let n = (r.byte(s, "PT_NUM_PUPPETS", 0).1 as u32).min(cur.count(r));
        for i in 0..n {
            cur.get_element(r, i);
            self.puppets.push(cur.int(r, "PT_PUPPET_ID", u32::MAX));
        }
        cur.get_list(r, s, "PT_AVAIL_PUPS");
        for i in 0..cur.count(r).min(3) {
            cur.get_element(r, i);
            self.puppet_available[i as usize] = cur.byte(r, "PT_PUP_AVAIL", 0) as u32;
            self.puppet_selectable[i as usize] = cur.byte(r, "PT_PUP_SELECT", 0);
        }
        cur.get_list(r, s, "PT_AVAIL_NPCS");
        for i in 0..cur.count(r).min(12) {
            cur.get_element(r, i);
            self.npc_available[i as usize] = cur.byte(r, "PT_NPC_AVAIL", 0) as u32;
            self.npc_selectable[i as usize] = cur.byte(r, "PT_NPC_SELECT", 0);
        }
        cur.get_list(r, s, "PT_INFLUENCE");
        for i in 0..cur.count(r).min(12) {
            cur.get_element(r, i);
            self.influence[i as usize] = cur.int(r, "PT_NPC_INFLUENCE", u32::MAX);
        }
        self.ai_state = r.int(s, "PT_AISTATE", 0).1;
        self.follow_state = r.int(s, "PT_FOLLOWSTATE", 0).1;
        // GetStructFromStruct writes the same element local.
        if let Some(map) = r.struct_from_struct(s, b"GlxyMap") {
            cur.element = Some(map);
            let points = r.dword(map, "GlxyMapNumPnts", 0).1;
            let mask = r.dword(map, "GlxyMapPlntMsk", 0).1;
            self.selected_planet = r.int(map, "GlxyMapSelPnt", u32::MAX).1;
            if points == 16 {
                for i in 0..16 {
                    if mask & (1 << i) != 0 {
                        self.planets[i] = 1;
                    }
                    if mask & (1 << (i + 16)) != 0 {
                        self.planets_selectable[i] = 1;
                    }
                }
            }
        }
        cur.get_list(r, s, "PT_PAZAAKCARDS");
        for i in 0..23 {
            cur.get_element(r, i as u32);
            self.pazaak_cards[i] = cur.int(r, "PT_PAZAAKCOUNT", 0);
        }
        cur.get_list(r, s, "PT_PAZSIDELIST");
        for i in 0..10 {
            cur.get_element(r, i as u32);
            self.side_deck[i] = cur.int(r, "PT_PAZSIDECARD", 0);
        }
        let (found, windows) = r.void(s, b"PT_TUT_WND_SHOWN", 0x21);
        // ReadFieldVOID copies what's stored (at most 0x21 bytes) and leaves the GUI's bytes
        // as they are when there is no field (a stored one shorter than 0x21 is taken as zero
        // padded here: the game keeps the bytes past it).
        if found != 0 {
            self.tutorial_windows = windows;
        }
        self.tutorial_windows.resize(0x21, 0);
        self.last_gui_panel = r.int(s, "PT_LAST_GUI_PNL", self.last_gui_panel).1;
        // FORFEITVIOL and FORFEITCONDS from the element read last: the side deck's tenth.
        self.forfeit_violations = cur.int(r, "FORFEITVIOL", 0);
        self.forfeit_conditions = cur.int(r, "FORFEITCONDS", 0);
        let message = |cur: &Cursor, labels: [&str; 3]| Message { text: cur.text(r, labels[0]), kind: cur.dword(r, labels[1], 0x1000_0000), color: cur.byte(r, labels[2], 0) };
        cur.get_list(r, s, "PT_FB_MSG_LIST");
        for i in 0..cur.count(r) {
            cur.get_element(r, i);
            self.feedback.push(message(&cur, ["PT_FB_MSG_MSG", "PT_FB_MSG_TYPE", "PT_FB_MSG_COLOR"]));
        }
        cur.get_list(r, s, "PT_DLG_MSG_LIST");
        for i in 0..cur.count(r) {
            cur.get_element(r, i);
            self.dialogue.push((cur.text(r, "PT_DLG_MSG_SPKR"), cur.text(r, "PT_DLG_MSG_MSG")));
        }
        cur.get_list(r, s, "PT_COM_MSG_LIST");
        for i in 0..cur.count(r) {
            cur.get_element(r, i);
            self.combat.push(message(&cur, ["PT_COM_MSG_MSG", "PT_COM_MSG_TYPE", "PT_COM_MSG_COOR"]));
        }
        cur.get_list(r, s, "PT_COST_MULT_LIST");
        let one_f = 1f32.to_bits();
        self.cost_multipliers = (0..base_items)
            .map(|i| {
                cur.get_element(r, i as u32);
                crate::gff::quiet(cur.element.map_or(one_f, |e| r.float(e, "PT_COST_MULT_VALUE", one_f).1))
            })
            .collect();
        // PT_DISABLEMAP, PT_DISABLEREGEN and the status summary from the element read last (the
        // cost multipliers' last, where SaveTableInfo writes them).
        self.disable_map = cur.int(r, "PT_DISABLEMAP", 0);
        self.disable_regen = cur.int(r, "PT_DISABLEREGEN", 0);
        if let Some(e) = cur.element {
            self.status.load(r, e);
        }
        // : the journal (its sort order only with a JNL_Entries list; the entries
        // go through CSWSJournal::SetState, which keeps its own order). Its list and element are
        // its own locals.
        let Some(list) = r.list(s, b"JNL_Entries") else {
            self.journal.clear();
            return;
        };
        self.journal_sort = r.int(s, "JNL_SortOrder", self.journal_sort).1;
        let mut entry: Option<u32> = None;
        self.journal = (0..r.list_count(&list) as i32)
            .map(|i| {
                if let Some(e) = r.list_element(&list, i as u32) {
                    entry = Some(e);
                }
                match entry {
                    Some(e) => JournalEntry { plot: r.text(e, "JNL_PlotID", b"").1, state: r.int(e, "JNL_State", 0).1, date: r.dword(e, "JNL_Date", 0).1, time: r.dword(e, "JNL_Time", 0).1 },
                    None => JournalEntry::default(),
                }
            })
            .collect();
    }
}

/// LoadTableInfo's CResList and element CResStruct : written only by a
/// GetList or GetListElement that succeeds. A read through an element never written reads the
/// default (the game's reads its stack's leftovers).
#[derive(Clone, Copy, Default)]
struct Cursor {
    list: Option<crate::gff::ResList>,
    element: Option<u32>,
}

impl Cursor {
    fn get_list<R: Reader + ?Sized>(&mut self, r: &R, s: u32, label: &str) {
        if let Some(l) = r.list(s, label.as_bytes()) {
            self.list = Some(l);
        }
    }

    fn count<R: Reader + ?Sized>(&self, r: &R) -> u32 {
        self.list.as_ref().map_or(0, |l| r.list_count(l))
    }

    fn get_element<R: Reader + ?Sized>(&mut self, r: &R, index: u32) {
        if let Some(e) = self.list.as_ref().and_then(|l| r.list_element(l, index)) {
            self.element = Some(e);
        }
    }

    fn int<R: Reader + ?Sized>(&self, r: &R, label: &str, default: u32) -> u32 {
        self.element.map_or(default, |e| r.int(e, label, default).1)
    }

    fn dword<R: Reader + ?Sized>(&self, r: &R, label: &str, default: u32) -> u32 {
        self.element.map_or(default, |e| r.dword(e, label, default).1)
    }

    fn byte<R: Reader + ?Sized>(&self, r: &R, label: &str, default: u8) -> u8 {
        self.element.map_or(default, |e| r.byte(e, label, default).1)
    }

    fn text<R: Reader + ?Sized>(&self, r: &R, label: &str) -> Vec<u8> {
        self.element.map_or_else(Vec::new, |e| r.text(e, label, b"").1)
    }
}

/// A list element with one field.
fn one(f: impl FnOnce(&mut Out)) -> Out {
    let mut e = Out::new(0);
    f(&mut e);
    e
}
