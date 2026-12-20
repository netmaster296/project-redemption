//! PARTYTABLE.res ("PT "): what belongs to the party rather than to one character: who is in
//! the party and who could join, influence, credits and crafting parts, the XP pool, pazaak
//! cards, the journal, and the feedback, dialogue and combat logs.
//!
//! NPCs are numbered by the NPC_* constants of nwscript.nss ([`NPC_NAMES`]); the PC isn't one
//! of them. Several labels are cut short at GFF's 16 characters (PT_CONTROLLED_NP).

use super::{float, int, list, optional_int, string, void};
use crate::gff::{Gff, Struct, Value};
use crate::{Result, bad};

/// Party NPCs by NPC_* number. Mandalore is NPC_CANDEROUS in the scripts.
pub const NPC_NAMES: [&str; 12] =
    ["Atton", "Bao-Dur", "Mandalore", "G0-T0", "Handmaiden", "HK-47", "Kreia", "Mira", "T3-M4", "Visas", "Hanharr", "Disciple"];

/// Puppets by PUP_* number: the party members' own followers. Only Bao-Dur's remote
/// (PUP_SENSORBALL) is used; PUP_OTHER1 and 2 are spare.
pub const PUPPET_NAMES: [&str; 3] = ["Remote", "PUP_OTHER1", "PUP_OTHER2"];

pub fn npc_name(npc: i64) -> Option<&'static str> {
    usize::try_from(npc).ok().and_then(|i| NPC_NAMES.get(i)).copied()
}

#[derive(Clone, Debug, PartialEq)]
pub struct PartyTable {
    pub pc_name: String,
    pub credits: i64,
    /// Crafting materials.
    pub components: i64,
    pub chemicals: i64,
    /// PT_SWOOP1-3, swoop race records (0 until raced).
    pub swoop_times: [i64; 3],
    /// Experience waiting for NPCs who join later, so they arrive at the party's level.
    pub xp_pool: i64,
    pub seconds_played: i64,
    /// The NPC the player is controlling, or -1 for the PC.
    pub controlled_npc: i64,
    /// Set while the PC goes on alone (SetSoloMode); party members don't follow.
    pub solo_mode: bool,
    pub cheat_used: i64,
    /// The NPCs in the party now, besides the PC.
    pub members: Vec<Member>,
    /// Puppets in the party now, by PUP_* number.
    pub puppets: Vec<i64>,
    /// Per NPC_* number: whether they have joined, and whether the party screen lets the player
    /// pick them.
    pub npcs: Vec<Availability>,
    /// The same per PUP_* number.
    pub puppets_available: Vec<Availability>,
    /// Influence with each NPC, by NPC_* number; -1 for those who haven't joined yet.
    pub influence: Vec<i64>,
    /// The party AI and formation settings from the party screen.
    pub ai_state: i64,
    pub follow_state: i64,
    pub galaxy_map: Option<GalaxyMap>,
    /// How many of each pazaak card the player owns, by card number, and the chosen side deck.
    pub pazaak_cards: Vec<i64>,
    pub pazaak_side_deck: Vec<i64>,
    /// One bit per tutorial pop-up already shown.
    pub tutorials_shown: Vec<u8>,
    pub last_gui_panel: i64,
    /// Price multipliers (PT_COST_MULT_LIST).
    pub cost_multipliers: Vec<f32>,
    pub journal_sort_order: i64,
    pub journal: Vec<JournalEntry>,
    /// The message logs, oldest first.
    pub feedback_log: Vec<String>,
    /// (speaker, line)
    pub dialogue_log: Vec<(String, String)>,
    pub combat_log: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Member {
    pub npc: i64,
    /// Whether this NPC leads the party instead of the PC.
    pub is_leader: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Availability {
    pub available: bool,
    pub selectable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GalaxyMap {
    pub points: i64,
    /// One bit per planet the Ebon Hawk can fly to.
    pub planets: i64,
    pub selected: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalEntry {
    /// The quest's tag in global.jrl.
    pub plot_id: String,
    pub state: i64,
    /// Game date and time of the last update.
    pub date: i64,
    pub time: i64,
}

impl PartyTable {
    pub fn parse(data: &[u8]) -> Result<PartyTable> {
        PartyTable::from_gff(&Gff::parse(data)?)
    }

    pub fn from_gff(gff: &Gff) -> Result<PartyTable> {
        let s = &gff.root;
        let flag = |s: &Struct, label: &str| -> Result<bool> { Ok(int(s, label)? != 0) };
        let availability = |label: &str, prefix: &str| -> Result<Vec<Availability>> {
            list(s, label)?
                .iter()
                .map(|item| {
                    let available = flag(item, &format!("{prefix}_AVAIL"))?;
                    Ok(Availability { available, selectable: flag(item, &format!("{prefix}_SELECT"))? })
                })
                .collect()
        };
        let galaxy_map = match s.get("GlxyMap") {
            Some(Value::Struct(map)) => Some(GalaxyMap {
                points: int(map, "GlxyMapNumPnts")?,
                planets: int(map, "GlxyMapPlntMsk")?,
                selected: int(map, "GlxyMapSelPnt")?,
            }),
            Some(_) => return Err(bad("GlxyMap is not a struct")),
            None => None,
        };
        let journal = optional_list(s, "JNL_Entries")?
            .iter()
            .map(|e| {
                Ok(JournalEntry {
                    plot_id: string(e, "JNL_PlotID")?,
                    state: int(e, "JNL_State")?,
                    date: int(e, "JNL_Date")?,
                    time: int(e, "JNL_Time")?,
                })
            })
            .collect::<Result<_>>()?;
        Ok(PartyTable {
            pc_name: string(s, "PT_PCNAME")?,
            credits: int(s, "PT_GOLD")?,
            components: int(s, "PT_ITEM_COMPONEN")?,
            chemicals: int(s, "PT_ITEM_CHEMICAL")?,
            swoop_times: [int(s, "PT_SWOOP1")?, int(s, "PT_SWOOP2")?, int(s, "PT_SWOOP3")?],
            xp_pool: int(s, "PT_XP_POOL")?,
            seconds_played: int(s, "PT_PLAYEDSECONDS")?,
            controlled_npc: int(s, "PT_CONTROLLED_NP")?,
            solo_mode: flag(s, "PT_SOLOMODE")?,
            cheat_used: int(s, "PT_CHEAT_USED")?,
            members: list(s, "PT_MEMBERS")?
                .iter()
                .map(|m| Ok(Member { npc: int(m, "PT_MEMBER_ID")?, is_leader: flag(m, "PT_IS_LEADER")? }))
                .collect::<Result<_>>()?,
            puppets: ints(s, "PT_PUPPETS", "PT_PUPPET_ID")?,
            npcs: availability("PT_AVAIL_NPCS", "PT_NPC")?,
            puppets_available: availability("PT_AVAIL_PUPS", "PT_PUP")?,
            influence: ints(s, "PT_INFLUENCE", "PT_NPC_INFLUENCE")?,
            ai_state: int(s, "PT_AISTATE")?,
            follow_state: int(s, "PT_FOLLOWSTATE")?,
            galaxy_map,
            pazaak_cards: ints(s, "PT_PAZAAKCARDS", "PT_PAZAAKCOUNT")?,
            pazaak_side_deck: ints(s, "PT_PAZSIDELIST", "PT_PAZSIDECARD")?,
            tutorials_shown: match s.get("PT_TUT_WND_SHOWN") {
                Some(_) => void(s, "PT_TUT_WND_SHOWN")?.to_vec(),
                None => Vec::new(),
            },
            last_gui_panel: optional_int(s, "PT_LAST_GUI_PNL")?.unwrap_or(0),
            cost_multipliers: optional_list(s, "PT_COST_MULT_LIS")?.iter().map(|m| float(m, "PT_COST_MULT_VAL")).collect::<Result<_>>()?,
            journal_sort_order: optional_int(s, "JNL_SortOrder")?.unwrap_or(0),
            journal,
            feedback_log: optional_list(s, "PT_FB_MSG_LIST")?.iter().map(|m| string(m, "PT_FB_MSG_MSG")).collect::<Result<_>>()?,
            dialogue_log: optional_list(s, "PT_DLG_MSG_LIST")?
                .iter()
                .map(|m| Ok((string(m, "PT_DLG_MSG_SPKR")?, string(m, "PT_DLG_MSG_MSG")?)))
                .collect::<Result<_>>()?,
            combat_log: optional_list(s, "PT_COM_MSG_LIST")?.iter().map(|m| string(m, "PT_COM_MSG_MSG")).collect::<Result<_>>()?,
        })
    }
}

/// A list of one-field structs, as the integers they hold.
fn ints(s: &Struct, label: &str, item_label: &str) -> Result<Vec<i64>> {
    list(s, label)?.iter().map(|item| int(item, item_label)).collect()
}

/// The journal, logs and prices are bookkeeping a save could do without; empty if absent.
fn optional_list<'a>(s: &'a Struct, label: &str) -> Result<&'a [Struct]> {
    match s.get(label) {
        Some(_) => list(s, label),
        None => Ok(&[]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff::Field;

    fn field(label: &str, value: Value) -> Field {
        Field { label: label.into(), value }
    }

    fn item(fields: Vec<Field>) -> Struct {
        Struct { id: 0, fields }
    }

    fn availability(prefix: &str, available: u8, selectable: u8) -> Struct {
        item(vec![field(&format!("{prefix}_AVAIL"), Value::Byte(available)), field(&format!("{prefix}_SELECT"), Value::Byte(selectable))])
    }

    #[test]
    fn reads_members_availability_and_influence() {
        let fields = vec![
            field("PT_PCNAME", Value::String("Meetra Surik".into())),
            field("PT_GOLD", Value::Dword(4888)),
            field("PT_ITEM_COMPONEN", Value::Dword(10)),
            field("PT_ITEM_CHEMICAL", Value::Dword(20)),
            field("PT_SWOOP1", Value::Dword(0)),
            field("PT_SWOOP2", Value::Dword(0)),
            field("PT_SWOOP3", Value::Dword(0)),
            field("PT_XP_POOL", Value::Int(473414)),
            field("PT_PLAYEDSECONDS", Value::Dword(100)),
            field("PT_CONTROLLED_NP", Value::Int(-1)),
            field("PT_SOLOMODE", Value::Byte(1)),
            field("PT_CHEAT_USED", Value::Byte(0)),
            field("PT_MEMBERS", Value::List(vec![item(vec![field("PT_MEMBER_ID", Value::Int(7)), field("PT_IS_LEADER", Value::Byte(0))])])),
            field("PT_PUPPETS", Value::List(vec![])),
            field("PT_AVAIL_PUPS", Value::List(vec![availability("PT_PUP", 1, 0)])),
            field("PT_AVAIL_NPCS", Value::List(vec![availability("PT_NPC", 0, 1)])),
            field("PT_INFLUENCE", Value::List(vec![item(vec![field("PT_NPC_INFLUENCE", Value::Int(98))])])),
            field("PT_AISTATE", Value::Int(0)),
            field("PT_FOLLOWSTATE", Value::Int(0)),
            field("PT_PAZAAKCARDS", Value::List(vec![])),
            field("PT_PAZSIDELIST", Value::List(vec![])),
        ];
        let party = PartyTable::from_gff(&Gff { file_type: "PT  ".into(), root: item(fields) }).unwrap();
        assert_eq!(party.members, [Member { npc: 7, is_leader: false }]);
        assert_eq!(npc_name(party.members[0].npc), Some("Mira"));
        assert_eq!(party.npcs, [Availability { available: false, selectable: true }]);
        assert_eq!(party.puppets_available, [Availability { available: true, selectable: false }]);
        assert_eq!(party.influence, [98]);
        assert!(party.solo_mode);
        assert!(party.journal.is_empty() && party.galaxy_map.is_none());
    }

    #[test]
    fn npc_names_cover_the_nwscript_constants() {
        assert_eq!(npc_name(0), Some("Atton"));
        assert_eq!(npc_name(11), Some("Disciple"));
        assert_eq!(npc_name(-1), None);
        assert_eq!(npc_name(12), None);
    }
}
