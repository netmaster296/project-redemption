//! Project Redemption -- Ongoing Planetary Kreia Force-Bond Telepathic Whispers
//! (`PR_KREIA_TELE_B`, bits `0..=7`, `tsl-sim`).
//!
//! Delivers 8 midgame and endgame planetary Kreia Force-Bond telepathic interjections across
//! Nar Shaddaa, Dxun, Onderon, Dantooine, Korriban, Return to Telos, and the Ravager/Malachor
//! approach -- complementing `80bf724f`'s `PR_KREIA_TELE_A` early/core whisper band with zero
//! file, global, ResRef, or script collisions.
//!
//! Architecture & Rule 8/9/10 Guarantees:
//! - **Off-Party Telepathic Conduit (`EXILE_CYCLES_AND_RPG_SYSTEMS_SPEC.md` Section 6.2):** Uses Kreia
//!   directly if she is alive in the active area party; otherwise spawns an invisible conduit
//!   placeable (`p.appearance = 0`, entry `speaker = ""`) so `GetSpeaker` never aborts even when
//!   Kreia is aboard the Ebon Hawk, outside `711kor`, or reaching across hyperspace from Malachor.
//! - **Calm Non-Combat Gating:** Fires strictly when `gui_state == 0`, no dialog/movie/ring-bout
//!   is running, `904MAL_Kreia_Battle == 0`, no party member is in combat, and no living hostile
//!   creature stands within `16.0 m` of the controlled party leader.
//! - **Escape-Safe Commit Scripts (Rule 8):** `PR_KREIA_TELE_B`, `PR_CYCLE_MASK_A` bit 6 (`0x40`),
//!   XP, alignment (explicit Light/Dark replies only; factual WIS/INT deductions stay strictly
//!   alignment-neutral with zero Purple center-pull), and Kreia Influence commit strictly inside
//!   real `<= 16`-byte lowercase ASCII NWScript action scripts on player reply nodes -- NEVER on
//!   open or Escape/abort! A per-area invisible latch (`pr_kpb_p0..7`) prevents next-frame re-spam
//!   on Escape while keeping rewards strictly zero until a reply commits.
//! - **Rule 9 & Rule 10:** Pure 7-bit ASCII prose, crisp 1-sentence notices, and strictly empty
//!   `sound: [0; 16]` on every node (zero mismatched retail speech reuse; ready for Lane C bespoke
//!   Orpheus-3B telepathic echo WAV + `LIP V1.0`).

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::vm::Value;
use tsl_world::object::ObjectId;

use crate::area::Thing;
use crate::barks::Said;
use crate::disturbances::{
    ALIGN_DARK, ALIGN_LIGHT, exile_pc,
};
use crate::faction_bridge::{read_global_any, read_raw_u8, write_raw_u8};
use crate::phase_a::active_module_lower;
use crate::script::Runner;
use crate::torment_philosophy::{exile_effective_intelligence, exile_effective_wisdom};

// =================================================================================================
// Persistent Global Keys (Strictly <= 21 ASCII Bytes; Routed Through Image::extended)
// =================================================================================================

pub const MAX_GLOBAL_KEY_BYTES: usize = 21;
pub const MAX_RESREF_BYTES: usize = 16;

/// Reserved Wave 5 Lane B bitmask (`u8`, bits `0..=7`) for the 8 midgame/endgame planetary Kreia
/// Force-Bond telepathic whispers (zero overlap with `PR_KREIA_TELE_A`).
pub const GLOBAL_KREIA_TELE_B: &str = "PR_KREIA_TELE_B";
/// Shared Cycles & Echoes bitmask A (`bits 0..=7`); Korriban whisper WIS/INT sets bit 6 (`0x40`).
pub const GLOBAL_CYCLE_MASK_A: &str = "PR_CYCLE_MASK_A";
/// Bit 6 (`0x40`) of `PR_CYCLE_MASK_A`: Korriban Secret Tomb Revan & Clangorous Rapture deduction.
pub const CYCLE_A_KORRIBAN_REVAN: u8 = 1 << 6;

pub const ALL_WHISPER_GLOBAL_KEYS: [&str; 2] = [GLOBAL_KREIA_TELE_B, GLOBAL_CYCLE_MASK_A];

// =================================================================================================
// Custom ResRefs, Conduit Tags & Scripts (Strictly <= 16 Lowercase ASCII Bytes)
// =================================================================================================

const S_CHK_WIS_14: &str = "pr_kpb_w14";
const S_CHK_WIS_15: &str = "pr_kpb_w15";
const S_CHK_WIS_16: &str = "pr_kpb_w16";
const S_CHK_INT_14: &str = "pr_kpb_i14";
const S_CHK_INT_15: &str = "pr_kpb_i15";
const S_CHK_INT_16: &str = "pr_kpb_i16";

pub const ALL_WHISPER_CHECK_SCRIPTS: [&str; 6] = [
    S_CHK_WIS_14,
    S_CHK_WIS_15,
    S_CHK_WIS_16,
    S_CHK_INT_14,
    S_CHK_INT_15,
    S_CHK_INT_16,
];

/// Minimum distance (m) from any living hostile creature required for calm telepathic whispers.
const CALM_HOSTILE_RADIUS_M: f32 = 16.0;
const NPC_KREIA_INFLUENCE_SLOT: usize = 6;

// Standard KOTOR II `repute.fac` hostile / predator factions checked for calm exploration.
const FACTION_HOSTILE_1: u32 = 1;
const FACTION_HOSTILE_2: u32 = 3;
const FACTION_PREDATOR: u32 = 8;

// Read-only `80bf724f` `kreia_telepathy.rs` (`PR_KREIA_TELE_A`) coordination contract so
// `PR_KREIA_TELE_A` and `PR_KREIA_TELE_B` never fire back-to-back on shared planetary hubs.
const GLOBAL_KREIA_TELE_A: &str = "PR_KREIA_TELE_A";
const TAG_KREIA_TELE_A_CONDUIT: &[u8] = b"pr_kt_conduit";
const TELE_A_BIT_ATRIS: u8 = 1 << 4;
const TELE_A_BIT_NAR_SHADDAA: u8 = 1 << 5;
const TELE_A_BIT_MIKAL: u8 = 1 << 6;
const TELE_A_BIT_ONDERON: u8 = 1 << 7;

// =================================================================================================
// 1. Planetary Whisper Catalog (`PR_KREIA_TELE_B`, bits 0..=7)
// =================================================================================================

/// The 8 midgame and endgame planetary Kreia Force-Bond telepathic interjections.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PlanetaryWhisperId {
    /// Bit 0 (`0x01`): Nar Shaddaa Exchange/Hutt unseen strings (`303nar`, separated from `TELE_A` `301nar`).
    NarShaddaaUnseenStrings = 0,
    /// Bit 1 (`0x02`): Nar Shaddaa Refugee Quad & Serocco despair-cycle (`302nar`, post-`TELE_A` & milestone).
    NarShaddaaDespairCycle = 1,
    /// Bit 2 (`0x04`): Dxun Clan Ordo war-renewal vs Sith hunger (`403dxn`, `401dxn` post-`TELE_A` & milestone).
    DxunWarRenewal = 2,
    /// Bit 3 (`0x08`): Onderon Civil War Vaklu/Talia brittle crown (`502ond`, `506ond` post-`TELE_A` & milestone).
    OnderonBrittleCrown = 3,
    /// Bit 4 (`0x10`): Dantooine Enclave blind fear & Cycles (`601dan`, `605dan`, `650dan`, post-`TELE_A`).
    DantooineEnclaveCycles = 4,
    /// Bit 5 (`0x20`): Korriban Valley/Tomb Revan & Clangorous Rapture (`711kor`, or `701kor` off-party only).
    KorribanClangorousRapture = 5,
    /// Bit 6 (`0x40`): Return to Telos & Polar Academy Palindrome echo (`262tel`, `221tel`).
    TelosPalindromeEcho = 6,
    /// Bit 7 (`0x80`): Ravager / Malachor approach final telepathic prelude (`851nih`, `852nih`, `901mal`).
    MalachorFinalPrelude = 7,
}

impl PlanetaryWhisperId {
    pub const ALL: [Self; 8] = [
        Self::NarShaddaaUnseenStrings,
        Self::NarShaddaaDespairCycle,
        Self::DxunWarRenewal,
        Self::OnderonBrittleCrown,
        Self::DantooineEnclaveCycles,
        Self::KorribanClangorousRapture,
        Self::TelosPalindromeEcho,
        Self::MalachorFinalPrelude,
    ];

    #[inline]
    pub const fn bit(self) -> u8 {
        1u8 << (self as u8)
    }

    #[inline]
    pub const fn spec(self) -> &'static PlanetaryWhisperSpec {
        &PLANETARY_WHISPERS[self as usize]
    }
}

/// Complete specification of one planetary Kreia Force-Bond telepathic whisper.
#[derive(Clone, Copy, Debug)]
pub struct PlanetaryWhisperSpec {
    pub id: PlanetaryWhisperId,
    pub title: &'static str,
    pub modules: &'static [&'static str],
    pub dlg_resref: &'static str,
    pub conduit_tag: &'static str,
    pub min_wis: u8,
    pub min_int: u8,
    pub act_wis: &'static str,
    pub act_int: &'static str,
    pub act_light: &'static str,
    pub act_dark: &'static str,
    pub act_silent: &'static str,
    pub wis_xp: i32,
    pub int_xp: i32,
    pub sets_cycle_a_korriban: bool,
    pub kreia_opening: &'static str,
    pub reply_wis: &'static str,
    pub reply_int: &'static str,
    pub reply_light: &'static str,
    pub reply_dark: &'static str,
    pub reply_silent: &'static str,
    pub response_wis: &'static str,
    pub response_int: &'static str,
    pub response_light: &'static str,
    pub response_dark: &'static str,
    pub response_silent: &'static str,
}

pub const PLANETARY_WHISPERS: [PlanetaryWhisperSpec; 8] = [
    // Bit 0: Nar Shaddaa Exchange/Hutt Unseen Strings (303nar Docks -- separated from TELE_A 301nar)
    PlanetaryWhisperSpec {
        id: PlanetaryWhisperId::NarShaddaaUnseenStrings,
        title: "Unseen Strings of the Smuggler's Moon",
        modules: &["303nar"],
        dlg_resref: "pr_kpb_dlg0",
        conduit_tag: "pr_kpb_p0",
        min_wis: 14,
        min_int: 14,
        act_wis: "pr_kpb_aw0",
        act_int: "pr_kpb_ai0",
        act_light: "pr_kpb_al0",
        act_dark: "pr_kpb_ad0",
        act_silent: "pr_kpb_an0",
        wis_xp: 200,
        int_xp: 220,
        sets_cycle_a_korriban: false,
        kreia_opening: "Listen past the engines, Exile. Brush the minds of the syndicate factors and dockmasters along these dock corridors. The Exchange believes it owns these lanes, and the Hutts believe credit buys immunity -- yet beneath their greed trembles a quieter terror of an unseen hand auditing every cargo manifest toward Telos.",
        reply_wis: "[Wisdom 14] You are not merely reading their fear, Kreia -- you are measuring how easily I can be steered into hating whoever pulls their strings.",
        reply_int: "[Intelligence 14] Fuel, transit papers, and bounty ledgers all choke through the same dock. Whoever controls the brokerage here does not serve crime -- they are forcing an artificial equilibrium across the Rim.",
        reply_light: "Syndicates and shadow brokers thrive because the Republic stopped protecting these docks. I will break their hold openly, not imitate it.",
        reply_dark: "Let them fear an unseen broker. When I find whoever sits behind those ledgers, their strings will belong to me.",
        reply_silent: "Keep out of my head, Kreia. I will read this moon with my own eyes.",
        response_wis: "Good. Never mistake a whisper in the Force for disinterested counsel -- not even mine. Watch the hands that profit from disorder, and keep your own free.",
        response_int: "Precisely. Every empire that bleeds at its frontier breeds hidden creditors who mistake control for survival. Remember this ledger when you stand before the Republic's ruins.",
        response_light: "Open defiance is loud, and loud gestures announce themselves to every predator in Hutt Space. Do not confuse noise with mercy.",
        response_dark: "Appetite is easily led by a leash made of gold. Take leverage if you must, Exile, but never confuse ownership with mastery.",
        response_silent: "Discipline in closing the mind is no small virtue here. Carry that silence well -- the moon listens back.",
    },
    // Bit 1: Nar Shaddaa Refugee Quad & Serocco Despair-Cycle (302nar)
    PlanetaryWhisperSpec {
        id: PlanetaryWhisperId::NarShaddaaDespairCycle,
        title: "The Echo of the Refugee Quad",
        modules: &["302nar"],
        dlg_resref: "pr_kpb_dlg1",
        conduit_tag: "pr_kpb_p1",
        min_wis: 14,
        min_int: 15,
        act_wis: "pr_kpb_aw1",
        act_int: "pr_kpb_ai1",
        act_light: "pr_kpb_al1",
        act_dark: "pr_kpb_ad1",
        act_silent: "pr_kpb_an1",
        wis_xp: 210,
        int_xp: 230,
        sets_cycle_a_korriban: false,
        kreia_opening: "Feel how thick the air grows in this sector. Touch the thoughts behind those rusted bulkheads: families who fled the Mandalorian Wars praying for rescue, and Serocco veterans who survived those same fires only to prey upon the weak beside them. Despair does not end a war -- it repeats it in smaller cages.",
        reply_wis: "[Wisdom 14] The wound here is grief turned inward, Kreia. Even the Serocco carry the same terror as the families they rob -- breaking that cycle starts by refusing to treat suffering as a lesson.",
        reply_int: "[Intelligence 15] Look at the geometry of this sector: war displaces populations, syndicates weaponize their debt, and desperate survivors enlist in the next crusade. It is a closed feedback loop.",
        reply_light: "They are people, not symptoms of a philosophy. If I lift even one family out of this pit, the echo weakens.",
        reply_dark: "If the weak could not hold their worlds against the Mandalorians, they will not hold this quad either. Only the ruthless endure.",
        reply_silent: "Enough. I know what war leaves behind; I do not need your voice narrating it.",
        response_wis: "You feel the grief without drowning in it. Rare. Then see clearly whether your intervention heals the fracture -- or merely shifts where it breaks next.",
        response_int: "A closed loop, yes -- and every repetition rings louder across the Force than the last. Hold that pattern in your mind when we leave Hutt Space.",
        response_light: "A comforting belief, until the gratitude of the rescued draws a hungrier knife from the dark. Act if you must, but watch the ripple that follows.",
        response_dark: "Crude. Cruelty without design only feeds the echo that hollow men mistake for strength. Look deeper, or you will become another Serocco thug with a lightsaber.",
        response_silent: "Then walk through the sector with open eyes and count how many wars are still being fought in these corridors.",
    },
    // Bit 2: Dxun Clan Ordo War-Renewal vs Sith Hunger (403dxn Mandalorian Camp / deeper 401dxn)
    PlanetaryWhisperSpec {
        id: PlanetaryWhisperId::DxunWarRenewal,
        title: "Iron Oaths Beneath the Canopy",
        modules: &["403dxn", "401dxn"],
        dlg_resref: "pr_kpb_dlg2",
        conduit_tag: "pr_kpb_p2",
        min_wis: 15,
        min_int: 15,
        act_wis: "pr_kpb_aw2",
        act_int: "pr_kpb_ai2",
        act_light: "pr_kpb_al2",
        act_dark: "pr_kpb_ad2",
        act_silent: "pr_kpb_an2",
        wis_xp: 220,
        int_xp: 240,
        sets_cycle_a_korriban: false,
        kreia_opening: "Even across the storm-choked jungle, the minds of these Mandalorians ring like struck steel. Their leader remembers Malachor more sharply than any Jedi alive. Feel the difference between their hunger and that of the Sith: the Mandalorians fight to test whether they deserve to endure; the Sith consume until nothing remains to test.",
        reply_wis: "[Wisdom 15] Mandalore is holding broken clans together through sheer will, because he senses a worse storm coming. You admire his discipline -- yet you also know a war-culture only survives by inviting the next slaughter.",
        reply_int: "[Intelligence 15] Revan shattered their clans at Malachor, yet left their armor and memory intact enough to rally. He did not want the Mandalorians extinct -- he wanted a hardened vanguard ready for whatever waits beyond the Rim.",
        reply_light: "Honor in battle does not erase the worlds they burned. If Clan Ordo marches beside me, it will be to defend the living, not glorify war.",
        reply_dark: "Strength forged under fire is the only creed worth respecting. Better to command warriors like these than beg timid Republic senators.",
        reply_silent: "I fought them at Malachor, Kreia. I know exactly what steel sounds like.",
        response_wis: "You read both the man and his trap with admirable precision. Strength that knows only war eventually summons the enemy that ends it.",
        response_int: "Now you begin to trace Revan's hand across the map rather than his legend. Keep pulling that thread; Dxun is only one piece of his preparation.",
        response_light: "See that you keep their blades aimed forward, then. A warrior who forgets why he holds a rifle soon finds a darker master to remind him.",
        response_dark: "Careful. The Mandalorians respect victory, not tyranny -- and anyone who rules them solely by fear learns how swiftly beskar turns.",
        response_silent: "Then remember what Malachor cost them, and ask why their leader still stands ready to bleed again.",
    },
    // Bit 3: Onderon Civil War Vaklu/Talia Brittle Crown (502ond / 506ond)
    PlanetaryWhisperSpec {
        id: PlanetaryWhisperId::OnderonBrittleCrown,
        title: "The Brittle Crown of Iziz",
        modules: &["502ond", "506ond"],
        dlg_resref: "pr_kpb_dlg3",
        conduit_tag: "pr_kpb_p3",
        min_wis: 15,
        min_int: 15,
        act_wis: "pr_kpb_aw3",
        act_int: "pr_kpb_ai3",
        act_light: "pr_kpb_al3",
        act_dark: "pr_kpb_ad3",
        act_silent: "pr_kpb_an3",
        wis_xp: 220,
        int_xp: 240,
        sets_cycle_a_korriban: false,
        kreia_opening: "Walk slowly through these gates and listen to the thoughts behind every banner. General Vaklu's officers burn with wounded pride, mistaking Sith-fed rebellion for independence. Inside the palace, Queen Talia fears that if Onderon breaks with the Republic, both worlds will collapse into ash. Neither sees how cleanly they replay an older script.",
        reply_wis: "[Wisdom 15] Both factions are acting out of terror of irrelevance -- Vaklu fears losing Onderon's identity, and Talia fears standing alone. Fear makes both crowns brittle before a single blaster fires.",
        reply_int: "[Intelligence 15] Look at Iziz beside Telos: a strained Republic taxes loyal worlds to rebuild war zones, fueling secessionists whom outside Sith quietly arm. Every civil war in this Cycle follows the same fracture line.",
        reply_light: "Talia chose law and cooperation over a coup backed by Sith assassins. Protecting legitimate peace is not weakness.",
        reply_dark: "A republic too exhausted to hold its own worlds deserves to fracture. Let Vaklu tear the crown free if he has the nerve.",
        reply_silent: "Keep your commentary to yourself, Kreia. Onderon's politics are mine to weigh.",
        response_wis: "Yes. Crowns seldom break from outside blows alone; they split along the quiet dread of the ones who wear them.",
        response_int: "Every border war is the same chord struck in a new key. See how easily a distant predator turns Republic recovery into Republic ruin.",
        response_light: "Law endures only while strength defends it. If you uphold the Queen, make certain she survives the gratitude of her allies.",
        response_dark: "Secession bought with Sith coin is merely a quieter surrender. Watch closely who truly inherits Iziz if the throne burns.",
        response_silent: "Then weigh them sharply. A single vote of blood in Iziz will echo across Citadel Station's skies.",
    },
    // Bit 4: Dantooine Enclave Blind Fear & Mikal's Cycles (601dan / 605dan / 650dan)
    PlanetaryWhisperSpec {
        id: PlanetaryWhisperId::DantooineEnclaveCycles,
        title: "Ashes of the Rebuilt Enclave",
        modules: &["601dan", "605dan", "650dan"],
        dlg_resref: "pr_kpb_dlg4",
        conduit_tag: "pr_kpb_p4",
        min_wis: 15,
        min_int: 16,
        act_wis: "pr_kpb_aw4",
        act_int: "pr_kpb_ai4",
        act_light: "pr_kpb_al4",
        act_dark: "pr_kpb_ad4",
        act_silent: "pr_kpb_an4",
        wis_xp: 230,
        int_xp: 260,
        sets_cycle_a_korriban: false,
        kreia_opening: "Look at the scorched stone beneath these plains, Exile. The settlers curse the Jedi in the quiet of their thoughts, blaming the Order for drawing Malak's fire. Even the Republic historian who haunts these ruins has begun to notice what the Masters refuse to admit: the Jedi rebuild the same walls while the same cadence of collapse returns on schedule.",
        reply_wis: "[Wisdom 15] The Masters fear me because they feel the wound of Malachor in the Force and mistake an unfamiliar silence for corruption. Their fear blinds them to the larger pattern.",
        reply_int: "[Intelligence 16] The Enclave's historical archives point to an external rhythm: Great Hyperspace War, Exar Kun, Mandalorian Wars, Jedi Civil War -- each crisis accelerates faster than Republic recovery. Something outside known space is pushing the pendulum.",
        reply_light: "The Jedi erred, yet their compassion still anchored the Republic for millennia. Healing Dantooine proves the Order can learn instead of repeating its mistakes.",
        reply_dark: "They deserve these ruins. Blind Masters clinging to dead stone cannot stop what is coming -- only someone willing to break their dogma can.",
        reply_silent: "Let the ruins speak for themselves, Kreia. I know why I came to Dantooine.",
        response_wis: "At last you hear what truly drives the Council: not wisdom, not serenity, but terror of anything that lives outside their certainty.",
        response_int: "You are beginning to hear the cadence beyond the wars themselves. Hold that reckoning close -- Korriban and the Rim will prove whether your ear is true.",
        response_light: "Hope is an enduring armor, Exile, until the hour the Council asks you to lay down your strength in its name. Remember this warning when they gather.",
        response_dark: "Do not gloat over fallen stones. Destroying blind teachers is effortless; seeing further than they did is the true test.",
        response_silent: "Then listen well when the Masters gather. Their silence will tell you more than their verdict.",
    },
    // Bit 5: Korriban Valley/Tomb Revan & Clangorous Rapture (701kor / 711kor) -> Sets PR_CYCLE_MASK_A bit 6!
    PlanetaryWhisperSpec {
        id: PlanetaryWhisperId::KorribanClangorousRapture,
        title: "The Clangorous Rapture Beyond the Rim",
        modules: &["701kor", "711kor"],
        dlg_resref: "pr_kpb_dlg5",
        conduit_tag: "pr_kpb_p5",
        min_wis: 16,
        min_int: 16,
        act_wis: "pr_kpb_aw5",
        act_int: "pr_kpb_ai5",
        act_light: "pr_kpb_al5",
        act_dark: "pr_kpb_ad5",
        act_silent: "pr_kpb_an5",
        wis_xp: 260,
        int_xp: 280,
        sets_cycle_a_korriban: true,
        kreia_opening: "Even where I cannot walk beside you, the Force Bond carries across these dead sands. Look upon the monuments of ancient Sith Lords and ask why Revan left them empty. He did not fall to petty cruelty -- beyond the Outer Rim he sensed an older empire feeding on centuries of war, a clangorous rapture of echoes waiting to swallow a weak galaxy whole.",
        reply_wis: "[Wisdom 16] I can feel it through the dust of this valley -- every tomb here resonates outward, not inward. Revan saw that fear and slaughter were being harvested beyond the Rim, and tried to starve that hunger by forging a shield.",
        reply_int: "[Intelligence 16] Follow Revan's campaign logically: he spared key Republic infrastructure, preserved military factories, and targeted political chokepoints. His war was an inoculation -- preparing the galaxy for the True Sith Cycle waiting in Unknown Space.",
        reply_light: "No threat beyond the Rim justifies becoming the monster you fear. Revan's sacrifice broke as much as it saved; I will face what waits without surrendering my soul.",
        reply_dark: "Then Revan understood what the Jedi never could: only an empire forged in absolute power survives the dark beyond the stars.",
        reply_silent: "Dead tombs hold only echoes of pride, Kreia. I will not be ruled by Revan's ghosts.",
        response_wis: "You feel the outward pull at last. Every wound in this Cycle sings toward Unknown Space -- and whatever waits there is listening for an answer.",
        response_int: "Sharp and unforgiving. You have reconstructed Revan's true strategy from ruins the Jedi could only call treason. Carry that proof to the end of this journey.",
        response_light: "A noble refusal -- provided your mercy stays sharp enough to survive a choir of worlds bent on your erasure.",
        response_dark: "Revan knew the difference between forging a blade and worshipping the fire. Beware becoming what he walked into the dark to stop.",
        response_silent: "Ghosts do not ask permission to shape the living. Still, your resolve holds steady amid these sands.",
    },
    // Bit 6: Return to Telos & Polar Academy Palindrome Echo (262tel Return / 221tel Siege)
    PlanetaryWhisperSpec {
        id: PlanetaryWhisperId::TelosPalindromeEcho,
        title: "Symmetry of the Telos Palindrome",
        modules: &["262tel", "221tel"],
        dlg_resref: "pr_kpb_dlg6",
        conduit_tag: "pr_kpb_p6",
        min_wis: 16,
        min_int: 16,
        act_wis: "pr_kpb_aw6",
        act_int: "pr_kpb_ai6",
        act_light: "pr_kpb_al6",
        act_dark: "pr_kpb_ad6",
        act_silent: "pr_kpb_an6",
        wis_xp: 260,
        int_xp: 280,
        sets_cycle_a_korriban: false,
        kreia_opening: "Across the hyperspace lanes our bond still rings, Exile. Look around you: ice, orbital steel, and the very world where your exile first took shape. Every alliance you forged and every debt you left unpaid returns to Telos in perfect symmetry. Did you truly believe a Cycle could be outrun without returning to its origin?",
        reply_wis: "[Wisdom 16] You wanted me back on Telos so I could see Atris's fall and Nihilus's hunger side by side -- two halves of the same refusal to let go of the Force.",
        reply_int: "[Intelligence 16] It is a palindrome by design, Kreia: Peragus, Citadel, Polar, the Rim, and back to Telos. Every faction I strengthened or broke now converges here as proof that choice alters the echo, even if it cannot erase the past.",
        reply_light: "Telos will not fall to your lessons or to Nihilus. Every life standing beside me today proves we are more than echoes of Malachor.",
        reply_dark: "Then let Telos burn cleanly as the final stage before Malachor. I am coming for you next, Kreia.",
        reply_silent: "Save your philosophy for Malachor, Kreia. I have a world to defend first.",
        response_wis: "Yes -- one hoarded the Force in frozen terror, the other devoured it until nothing remained of the man. Stand between them and choose what you will become.",
        response_int: "A well-reasoned proof. Then let Citadel's defense be your ledger -- and bring that clarity with you when you cross into the storm of Malachor.",
        response_light: "Defend them well, then. Let the galaxy see whether compassion can stand when hunger itself descends from orbit.",
        response_dark: "Come with open eyes, not blind rage -- or Malachor will swallow you as effortlessly as it swallowed those before you.",
        response_silent: "Then finish your work above Telos, Exile. I await you where the echo began.",
    },
    // Bit 7: Ravager / Malachor Approach Final Telepathic Prelude (851nih / 852nih / 901mal)
    PlanetaryWhisperSpec {
        id: PlanetaryWhisperId::MalachorFinalPrelude,
        title: "Prelude to the Quiet Core",
        modules: &["851nih", "852nih", "901mal"],
        dlg_resref: "pr_kpb_dlg7",
        conduit_tag: "pr_kpb_p7",
        min_wis: 16,
        min_int: 16,
        act_wis: "pr_kpb_aw7",
        act_int: "pr_kpb_ai7",
        act_light: "pr_kpb_al7",
        act_dark: "pr_kpb_ad7",
        act_silent: "pr_kpb_an7",
        wis_xp: 280,
        int_xp: 300,
        sets_cycle_a_korriban: false,
        kreia_opening: "The bond grows sharp as broken glass now that you near the end. Even if Nihilus falls and Malachor cracks once more, hear what still thrums beyond the Rim: an older empire built from a clangorous rapture of echoes, patiently awaiting the next turn of the wheel. Do not come to Trayus as a servant of the Force, Exile -- come as its judge.",
        reply_wis: "[Wisdom 16] I hear both your despair and the void beyond the Rim, Kreia. Silencing the Force will not free the living -- only standing awake inside the current without surrendering to it can break the Cycle.",
        reply_int: "[Intelligence 16] Your final test is a false binary: submit to the Force's pendulum or deafen the galaxy. Every clue from Peragus to Korriban proves an autonomous mind can confront the author of the Cycle beyond the Rim instead.",
        reply_light: "I will defeat Nihilus, end Malachor's shadow, and face whatever waits beyond the stars without abandoning the Light.",
        reply_dark: "When Trayus falls, neither the Force nor any hidden emperor beyond the Rim will dictate my fate.",
        reply_silent: "No more whispers across the dark, Kreia. We settle this face to face.",
        response_wis: "Then bring that wakefulness into the Trayus Core and prove it against my blade. I would ask for no lesser answer.",
        response_int: "If you truly believe an unchained mind can stand before the silence beyond the Rim and refute it, then survive Trayus -- and take your proof into Unknown Space.",
        response_light: "Hold to that conviction when the storm breaks around you. A light untested at Malachor is only a memory.",
        response_dark: "Power without clarity only feeds the Cycle you despise. Prove at Trayus that you command your will rather than your hunger.",
        response_silent: "Face to face, then. Walk the broken stone to the Core, Exile -- every echo awaits your verdict.",
    },
];

// Compile-time invariants: globals <= 21 ASCII bytes; all DLGs/tags/scripts <= 16 lowercase ASCII.
const fn assert_resref_lower_ascii(s: &str) {
    let b = s.as_bytes();
    assert!(!b.is_empty() && b.len() <= MAX_RESREF_BYTES);
    let mut k = 0;
    while k < b.len() {
        let c = b[k];
        assert!((c >= b'a' && c <= b'z') || (c >= b'0' && c <= b'9') || c == b'_');
        k += 1;
    }
}

const _: () = {
    let mut g = 0;
    while g < ALL_WHISPER_GLOBAL_KEYS.len() {
        let b = ALL_WHISPER_GLOBAL_KEYS[g].as_bytes();
        assert!(!b.is_empty() && b.len() <= MAX_GLOBAL_KEY_BYTES);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j] >= 0x20 && b[j] <= 0x7E);
            j += 1;
        }
        g += 1;
    }

    let mut c = 0;
    while c < ALL_WHISPER_CHECK_SCRIPTS.len() {
        assert_resref_lower_ascii(ALL_WHISPER_CHECK_SCRIPTS[c]);
        c += 1;
    }

    let mut i = 0;
    while i < PLANETARY_WHISPERS.len() {
        let w = &PLANETARY_WHISPERS[i];
        assert_resref_lower_ascii(w.dlg_resref);
        assert_resref_lower_ascii(w.conduit_tag);
        assert_resref_lower_ascii(w.act_wis);
        assert_resref_lower_ascii(w.act_int);
        assert_resref_lower_ascii(w.act_light);
        assert_resref_lower_ascii(w.act_dark);
        assert_resref_lower_ascii(w.act_silent);
        i += 1;
    }
};

// =================================================================================================
// 2. Global State & Calm-Hub Trigger Evaluation
// =================================================================================================

/// Ensures `PR_KREIA_TELE_B` and `PR_CYCLE_MASK_A` exist in `Image::extended` (0 vanilla slots).
pub fn ensure_globals(runner: &mut Runner) {
    for key in ALL_WHISPER_GLOBAL_KEYS {
        let cur = read_raw_u8(runner, key);
        write_raw_u8(runner, key, cur);
    }
}

/// Returns `true` if `whisper` has been permanently committed in `PR_KREIA_TELE_B`.
pub fn is_whisper_completed(runner: &Runner, whisper: PlanetaryWhisperId) -> bool {
    (read_raw_u8(runner, GLOBAL_KREIA_TELE_B) & whisper.bit()) != 0
}

/// Returns how many of the 8 planetary Kreia Force-Bond whispers have been completed (`0..=8`).
pub fn completed_whispers_count(runner: &Runner) -> u32 {
    read_raw_u8(runner, GLOBAL_KREIA_TELE_B).count_ones()
}

fn find_party_kreia(runner: &Runner) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    for &cid in &runner.server.party.creatures {
        if let Some(Thing::Creature(c)) = area.get(ObjectId(cid))
            && c.data.object.current_hp > 0
            && c.data.object.tag.eq_ignore_ascii_case(b"kreia")
        {
            return Some(cid);
        }
    }
    None
}

fn find_placeable_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    for &oid in &area.list {
        if let Some(Thing::Placeable(p)) = area.get(oid)
            && p.object.tag.eq_ignore_ascii_case(tag)
        {
            return Some(oid.0);
        }
    }
    None
}

/// Returns the Exile PC object ID strictly when the Exile is BOTH present/alive in the area
/// AND currently the player-controlled party leader (`controlled_creature() == exile`).
/// Prevents Force-Bond whispers from hijacking companion-solo sequences (Remote on `901mal`,
/// Atton/Mira/T3-M4 on Nar Shaddaa, etc.).
fn active_exile_leader_id(runner: &Runner) -> Option<u32> {
    let exile = exile_pc(runner)?;
    if runner.server.party.controlled_creature() != exile {
        return None;
    }
    let c = runner.creature_of(exile)?;
    if c.data.object.max_hp > 0 && c.data.object.current_hp <= 0 {
        return None;
    }
    Some(exile)
}

fn is_hostile_faction(faction: u32) -> bool {
    matches!(faction, FACTION_HOSTILE_1 | FACTION_HOSTILE_2 | FACTION_PREDATOR)
}

fn is_party_in_combat_or_danger(runner: &Runner) -> bool {
    if runner
        .server
        .party
        .creatures
        .iter()
        .any(|&cid| crate::combat::in_combat(runner, cid))
    {
        return true;
    }
    let Some(leader_id) = active_exile_leader_id(runner) else {
        return true;
    };
    let Some(leader_pos) = runner
        .creature_of(leader_id)
        .map(|c| c.data.object.position())
    else {
        return true;
    };
    let r2 = CALM_HOSTILE_RADIUS_M * CALM_HOSTILE_RADIUS_M;
    runner.server.area.as_ref().is_some_and(|a| {
        a.objects.values().any(|t| match t {
            Thing::Creature(c) => {
                if c.data.object.current_hp <= 0
                    || !is_hostile_faction(c.data.stats.faction)
                    || c.data.party_member != 0
                {
                    return false;
                }
                let p = c.data.object.position();
                let dx = p[0] - leader_pos[0];
                let dy = p[1] - leader_pos[1];
                let dz = p[2] - leader_pos[2];
                dx * dx + dy * dy + dz * dz <= r2
            }
            _ => false,
        })
    })
}

/// Returns `true` when `kreia_telepathy.rs` (`PR_KREIA_TELE_A`) has already resolved `tele_a_bit`
/// OR the campaign has moved past the Dantooine Enclave revelation (where `PR_KREIA_TELE_A` no
/// longer triggers). Prevents back-to-back double-whispers on shared planetary hubs.
fn tele_a_cleared_or_post_enclave(runner: &Runner, tele_a_bit: u8) -> bool {
    (read_raw_u8(runner, GLOBAL_KREIA_TELE_A) & tele_a_bit) != 0
        || read_global_any(runner, "650DAN_Jedi_End") > 0
        || read_global_any(runner, "650DAN_Revelation") > 0
        || read_global_any(runner, "650DAN_Masters_Dead") > 0
}

/// Evaluates whether the retail progression state for `whisper` is active in `module`.
/// Verified against live retail `globalcat.2da` (`#137`) and separated cleanly from
/// `kreia_telepathy.rs` (`PR_KREIA_TELE_A`) so Wave 1 & Wave 2 whispers never collide.
pub fn is_whisper_trigger_ready(runner: &Runner, module: &str, whisper: PlanetaryWhisperId) -> bool {
    if !whisper.spec().modules.contains(&module) {
        return false;
    }
    match whisper {
        PlanetaryWhisperId::NarShaddaaUnseenStrings => {
            // Strictly `303nar` Docks (zero module overlap with `PR_KREIA_TELE_A` `BIT_A5` on `301/302nar`).
            if read_global_any(runner, "303NAR_T3M4_Solo") != 0
                || read_global_any(runner, "301NAR_Red_Eclipse_At") == 1
            {
                return false;
            }
            read_global_any(runner, "303NAR_Entered") != 0
                || read_global_any(runner, "303NAR_Vogga_Rumor") != 0
                || read_global_any(runner, "300NAR_Exchange_Favor") != 0
                || read_global_any(runner, "301NAR_Trade_War") != 0
        }
        PlanetaryWhisperId::NarShaddaaDespairCycle => {
            // Separated from `TELE_A` `BIT_A5` (`301/302nar` arrival): requires `BIT_A5` cleared
            // (or post-Enclave) PLUS deeper Refugee Sector progression beyond bare arrival.
            tele_a_cleared_or_post_enclave(runner, TELE_A_BIT_NAR_SHADDAA)
                && (read_global_any(runner, "302NAR_RefugeeDespair") != 0
                    || read_global_any(runner, "302NAR_Saquesh") != 0
                    || read_global_any(runner, "302NAR_Serroco") != 0)
        }
        PlanetaryWhisperId::DxunWarRenewal => {
            // Separated from `TELE_A` `BIT_A7` (`401dxn` landing arrival): requires `BIT_A7` cleared
            // (or post-Enclave) PLUS reaching `403dxn` Mandalorian Camp or deeper Dxun guide/circle milestone.
            tele_a_cleared_or_post_enclave(runner, TELE_A_BIT_ONDERON)
                && (module == "403dxn"
                    || read_global_any(runner, "401DXN_Circle_Scene") != 0
                    || read_global_any(runner, "401DXN_Man_Guide") != 0)
        }
        PlanetaryWhisperId::OnderonBrittleCrown => {
            if read_global_any(runner, "502OND_Riot") == 1 {
                return false;
            }
            // Separated from `TELE_A` `BIT_A7` (`501/502/503ond` arrival): on `502ond` requires
            // `BIT_A7` cleared (or post-Enclave), and always requires deeper Iziz political progress.
            let tele_a_ok =
                module == "506ond" || tele_a_cleared_or_post_enclave(runner, TELE_A_BIT_ONDERON);
            tele_a_ok
                && (read_global_any(runner, "502OND_First_Visa") != 0
                    || read_global_any(runner, "502OND_Vocal_Vaklu") != 0
                    || read_global_any(runner, "500OND_Civil_War") != 0)
        }
        PlanetaryWhisperId::DantooineEnclaveCycles => {
            if read_global_any(runner, "600DAN_Battle_Spawned") != 0
                && read_global_any(runner, "601DAN_Battle_Mili") == 1
            {
                return false;
            }
            // Separated from `TELE_A` `BIT_A6` (Mikal on `601/605/610/650dan`): requires `BIT_A6`
            // cleared (or post-Enclave) PLUS Enclave/Khoonda progression.
            tele_a_cleared_or_post_enclave(runner, TELE_A_BIT_MIKAL)
                && (read_global_any(runner, "605DAN_Enclave_Open") != 0
                    || read_global_any(runner, "601DAN_Jedi_Exposed") != 0
                    || read_global_any(runner, "650DAN_Rebuilt") != 0
                    || read_global_any(runner, "601DAN_Azkul") != 0)
        }
        PlanetaryWhisperId::KorribanClangorousRapture => {
            // `711kor` (Secret Tomb) canonically excludes Kreia; on `701kor` (Valley) strictly gate
            // on Kreia NOT standing in the active party so her off-party Force-Bond prose stays canon-true.
            let _ = read_global_any(runner, "711KOR_Vision_Track");
            module == "711kor" || find_party_kreia(runner).is_none()
        }
        PlanetaryWhisperId::TelosPalindromeEcho => {
            if module == "221tel" {
                read_global_any(runner, "221TEL_FirstEnter") != 0
                    || read_global_any(runner, "221TEL_Spawned") != 0
            } else {
                // `262tel` strictly gated on Return to Telos (NEVER fires in Act 1 or alongside `BIT_A4`!).
                let return_gate = read_global_any(runner, "650DAN_Rebuilt") > 0
                    || read_global_any(runner, "262TEL_Atris_End") > 0
                    || read_global_any(runner, "262TEL_Atris_Dead") > 0
                    || (tele_a_cleared_or_post_enclave(runner, TELE_A_BIT_ATRIS)
                        && (read_global_any(runner, "000_Jedi_Found") >= 3
                            || read_raw_u8(
                                runner,
                                crate::telos_palindrome::GLOBAL_TEL_PALINDROME,
                            ) != 0));
                read_global_any(runner, "262TEL_Escape_Telos") > 0 && return_gate
            }
        }
        PlanetaryWhisperId::MalachorFinalPrelude => {
            if module == "901mal" {
                let _ = read_global_any(runner, "901MAL_Mass_Shadow");
                true
            } else {
                read_global_any(runner, "851NIH_Bomb_Ravager") != 0
                    || read_global_any(runner, "851NIH_Missile_Bay") != 0
                    || read_global_any(runner, "852NIH_Nihilus_Dead") != 0
            }
        }
    }
}

/// Returns the next eligible uncompleted planetary Kreia whisper for the active module, if any.
pub fn next_eligible_whisper(runner: &Runner) -> Option<PlanetaryWhisperId> {
    if read_global_any(runner, "904MAL_Kreia_Battle") != 0 {
        return None;
    }
    // Strictly require the Exile PC to be the actively controlled party leader (zero companion-solo hijack!).
    active_exile_leader_id(runner)?;
    // Never fire back-to-back in the same area visit where `kreia_telepathy.rs` (`PR_KREIA_TELE_A`)
    // already opened a Force-Bond interjection (`pr_kt_conduit`).
    if find_placeable_by_tag(runner, TAG_KREIA_TELE_A_CONDUIT).is_some() {
        return None;
    }
    let module = active_module_lower(runner);
    if matches!(
        module.as_str(),
        "001ebo"
            | "101per"
            | "102per"
            | "103per"
            | "104per"
            | "105per"
            | "106per"
            | "107per"
            | "151har"
            | "152har"
            | "153har"
            | "154har"
    ) {
        return None;
    }
    let completed = read_raw_u8(runner, GLOBAL_KREIA_TELE_B);
    for whisper in PlanetaryWhisperId::ALL {
        if (completed & whisper.bit()) != 0 {
            continue;
        }
        // Per-area latch prevents immediate re-trigger spam if the pilot dismissed via Escape.
        if find_placeable_by_tag(runner, whisper.spec().conduit_tag.as_bytes()).is_some() {
            continue;
        }
        if is_whisper_trigger_ready(runner, &module, whisper) {
            return Some(whisper);
        }
    }
    None
}

// =================================================================================================
// 3. Programmatic Pure-ASCII `.dlg` Builder (Rule 10 Strictly `sound: [0; 16]`)
// =================================================================================================

fn default_camera() -> Camera {
    Camera {
        listener: Vec::new(),
        angle: 0,
        id: -1,
        cam_height: 0,
        target_height: 0,
        animation: 0,
        fov: (-1.0f32).to_bits(),
        video_effect: -1,
    }
}

fn res(name: &str) -> Res {
    if name.is_empty() {
        [0; 16]
    } else {
        res_from_text(name.as_bytes())
    }
}

fn loc_ascii(text: &str) -> Option<LocText> {
    Some(LocText {
        strref: u32::MAX,
        strings: vec![(0, text.as_bytes().to_vec())],
    })
}

fn link(index: u32, active: &str) -> Link {
    Link {
        active: res(active),
        index,
        params: [0; 5],
        active2: [0; 16],
        params2: [0; 5],
        not: 0,
        not2: 0,
        logic: 0,
        param_str: Vec::new(),
        param_str2: Vec::new(),
        display_inactive: Some(false),
    }
}

fn rlink(index: u32) -> Link {
    link(index, "")
}

/// Pure-ASCII node with `speaker = ""` (owner-safe for both Kreia and invisible off-party conduit)
/// and strictly empty `sound: [0; 16]` per Rule 10 (zero mismatched retail speech reuse).
fn node(text: &str, script: &str, links: Vec<Link>) -> Node {
    let link_count = links.len() as u32;
    Node {
        speaker: Vec::new(),
        text: loc_ascii(text),
        script: res(script),
        params: [0; 5],
        script2: [0; 16],
        params2: [0; 5],
        param_str: Vec::new(),
        param_str2: Vec::new(),
        unskippable: 0,
        wait_flags: 0,
        delay: 0,
        delay_source: 0,
        no_vo: 1,
        sound: [0; 16],
        quest: Vec::new(),
        quest_entry: 0,
        plot_index: -1,
        plot_xp: 0,
        fade_type: 0,
        fade_color: [0; 3],
        fade_length: 0,
        fade_delay: 0,
        sound_exists: 0,
        alien_race: 0,
        emotion: 4,
        facial_anim: 0,
        anims: Vec::new(),
        camera: default_camera(),
        links,
        link_count,
        source: 0,
    }
}

fn wis_check_script(min_wis: u8) -> &'static str {
    match min_wis {
        14 => S_CHK_WIS_14,
        15 => S_CHK_WIS_15,
        _ => S_CHK_WIS_16,
    }
}

fn int_check_script(min_int: u8) -> &'static str {
    match min_int {
        14 => S_CHK_INT_14,
        15 => S_CHK_INT_15,
        _ => S_CHK_INT_16,
    }
}

/// Builds the pure-ASCII, Rule-10-compliant `.dlg` tree for a planetary Kreia Force-Bond whisper.
/// Every reward/bitmask commit executes strictly on the player's chosen reply node (Escape-safe).
pub fn build_whisper_dlg(whisper: PlanetaryWhisperId) -> Dlg {
    let spec = whisper.spec();
    let entries = vec![
        // E0: Kreia Force-Bond telepathic opening (zero commit script on entry!)
        node(
            spec.kreia_opening,
            "",
            vec![
                link(0, wis_check_script(spec.min_wis)),
                link(1, int_check_script(spec.min_int)),
                rlink(2),
                rlink(3),
                rlink(4),
            ],
        ),
        // E1..E5: Kreia's tailored replies closing the whisper cleanly
        node(spec.response_wis, "", vec![]),
        node(spec.response_int, "", vec![]),
        node(spec.response_light, "", vec![]),
        node(spec.response_dark, "", vec![]),
        node(spec.response_silent, "", vec![]),
    ];

    let replies = vec![
        node(spec.reply_wis, spec.act_wis, vec![rlink(1)]),
        node(spec.reply_int, spec.act_int, vec![rlink(2)]),
        node(spec.reply_light, spec.act_light, vec![rlink(3)]),
        node(spec.reply_dark, spec.act_dark, vec![rlink(4)]),
        node(spec.reply_silent, spec.act_silent, vec![rlink(5)]),
    ];

    let cycle = angle_cycle(&[0; 16]);
    Dlg {
        ok: true,
        stage: Stage::Done,
        links_loaded: true,
        camera_model: [0; 16],
        end_conversation: [0; 16],
        end_abort: [0; 16],
        skippable: 1,
        conversation_type: 0,
        computer_type: 0,
        ambient_track: [0; 16],
        unequip_items: 0,
        unequip_head_item: 0,
        animated_cut: 0,
        old_hit_check: 0,
        alien_race_owner: 0,
        delay_entry: 0,
        entry_count: entries.len() as u32,
        entries,
        entries_allocated: true,
        reply_count: replies.len() as u32,
        replies,
        replies_allocated: true,
        starting_count: 1,
        starting: vec![rlink(0)],
        starting_allocated: true,
        stunts: Vec::new(),
        stunt_count: 0,
        angle_cycle: cycle,
        second_cycle: cycle,
    }
}

/// Registers all 8 planetary Kreia Force-Bond telepathic `.dlg` trees in memory.
pub fn register_dialogues(runner: &mut Runner) {
    ensure_globals(runner);
    for whisper in PlanetaryWhisperId::ALL {
        let spec = whisper.spec();
        runner
            .server
            .dialogue
            .register_custom_dlg(spec.dlg_resref, build_whisper_dlg(whisper));
    }
}

/// Module-entry hook called from `phase_a::ensure_module_spawns` (strictly idempotent).
pub fn ensure_module_hooks(runner: &mut Runner) -> usize {
    ensure_globals(runner);
    let module = active_module_lower(runner);
    if PLANETARY_WHISPERS
        .iter()
        .any(|w| w.modules.contains(&module.as_str()))
    {
        register_dialogues(runner);
    }
    0
}

// =================================================================================================
// 4. Invisible Off-Party Conduit Spawner & Live Calm-Hub Poller (`phase_a::tick_bazaar_patrol`)
// =================================================================================================

fn spawn_or_find_conduit(runner: &mut Runner, spec: &PlanetaryWhisperSpec) -> u32 {
    if let Some(existing) = find_placeable_by_tag(runner, spec.conduit_tag.as_bytes()) {
        return existing;
    }
    let pos = active_exile_leader_id(runner)
        .and_then(|id| runner.creature_of(id))
        .map(|c| c.data.object.position())
        .unwrap_or([0.0, 0.0, 0.0]);
    let id = runner.server.ids.allocate(false);
    let mut p = tsl_world::Placeable::new(id);
    p.object.tag = spec.conduit_tag.as_bytes().to_vec();
    p.template = res("plc_invisobj");
    p.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, b"Kreia (Force Bond)".to_vec())],
        fetched: false,
    };
    p.appearance = 0; // placeables.2da row 0 = Invisible (PLC_Invis)
    p.object.set_position(pos.map(f32::to_bits), false);
    p.faction = 5;
    p.object.plot = 1;
    p.useable = 0;
    p.is_static = 1;
    p.conversation = res(spec.dlg_resref);
    runner.server.module.tags.add(&p.object.tag, id.0);
    runner
        .server
        .made
        .push((tsl_nwscript::commands::kind::PLACEABLE, id.0));
    if let Some(area) = runner.server.area.as_mut() {
        p.object.area = area.header.id;
        area.objects.insert(id, Thing::Placeable(Box::new(p)));
        area.add_to_list(id);
    }
    id.0
}

/// Polled during calm exploration (via `phase_a::tick_bazaar_patrol`): triggers the next eligible
/// planetary Kreia Force-Bond telepathic whisper (`PR_KREIA_TELE_B` bits `0..=7`).
///
/// Uses Kreia directly if present in the active area party, otherwise opens through an invisible
/// telepathic conduit placeable (`p.appearance = 0`, `speaker = ""`). Never grants rewards on open
/// or Escape -- every bitmask/XP/alignment/influence write runs inside reply commit scripts.
pub fn poll_planetary_whispers(runner: &mut Runner) -> bool {
    if runner.server.dialogue.gui_state != 0
        || crate::dialogue::running(runner).is_some()
        || !runner.server.dialogue.dialogs.is_empty()
    {
        return false;
    }
    if runner.server.movies.is_playing() {
        return false;
    }
    if crate::phase_a::active_solo_ring_bout_in_server(&runner.server) {
        return false;
    }
    let Some(whisper) = next_eligible_whisper(runner) else {
        return false;
    };
    if is_party_in_combat_or_danger(runner) {
        return false;
    }
    let Some(pc) = active_exile_leader_id(runner) else {
        return false;
    };

    ensure_globals(runner);
    let spec = whisper.spec();
    runner
        .server
        .dialogue
        .register_custom_dlg(spec.dlg_resref, build_whisper_dlg(whisper));

    // Always place the invisible per-area latch/conduit so an Escape abort cannot infinite-loop
    // on the next frame; when Kreia is in the active party, she owns the dialogue directly.
    let conduit_id = spawn_or_find_conduit(runner, spec);
    let owner = find_party_kreia(runner).unwrap_or(conduit_id);

    let mut quiet = crate::script::Quiet;
    let started = crate::dialogue::start(runner, &mut quiet, owner, pc, spec.dlg_resref, 0);
    if !started {
        let _ = crate::dialogue::begin(runner, &mut quiet, owner, spec.dlg_resref, pc);
    }
    runner.server.dialogue.gui_state != 0 || crate::dialogue::running(runner).is_some()
}

// =================================================================================================
// 5. Escape-Safe Reply Commit Scripts (`dialogue::run_vm` Hook)
// =================================================================================================

fn award_xp_to_exile(runner: &mut Runner, owner: u32, xp: i32) {
    if xp <= 0 {
        return;
    }
    let Some(exile) = exile_pc(runner) else {
        return;
    };
    let had_table = runner.server.party.table.is_some();
    let _ = runner.engine_call(
        "GiveXPToCreature",
        &[Value::Object(exile), Value::Int(xp)],
        owner,
    );
    if !had_table
        && let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    {
        c.data.stats.experience = c.data.stats.experience.saturating_add(xp as u32);
    }
}

fn shift_alignment(runner: &mut Runner, owner: u32, kind: i32, pts: i32) {
    if pts <= 0 {
        return;
    }
    let Some(exile) = exile_pc(runner) else {
        return;
    };
    let _ = runner.engine_call(
        "AdjustAlignment",
        &[
            Value::Object(exile),
            Value::Int(kind),
            Value::Int(pts),
            Value::Int(0),
        ],
        owner,
    );
    // In blank tests without full nwscript defs, mirror alignment directly onto `good_evil`.
    if runner.scripts.defs.functions.is_empty()
        && let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    {
        if kind == ALIGN_LIGHT {
            c.data.stats.good_evil = c.data.stats.good_evil.saturating_add(pts as u16).min(100);
        } else if kind == ALIGN_DARK {
            c.data.stats.good_evil = c.data.stats.good_evil.saturating_sub(pts as u16);
        }
    }
}

fn adjust_kreia_influence(runner: &mut Runner, delta: i32) {
    if delta == 0 {
        return;
    }
    let prev_raw = if let Some(table) = runner.server.party.table.as_mut()
        && let Some(slot) = table.influence.get_mut(NPC_KREIA_INFLUENCE_SLOT)
    {
        let prev = *slot as i32;
        let cur = if prev < 0 { 50 } else { prev as i64 };
        *slot = (cur + i64::from(delta)).clamp(0, 100);
        if delta > 0 {
            runner.server.summary_events.push((9, NPC_KREIA_INFLUENCE_SLOT as u32));
        } else {
            runner.server.summary_events.push((10, NPC_KREIA_INFLUENCE_SLOT as u32));
        }
        Some(prev)
    } else {
        None
    };
    if let Some(prev) = prev_raw {
        crate::party_world::record_kreia_influence_delta(runner, prev, delta);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WhisperReplyChoice {
    Wisdom,
    Intelligence,
    Light,
    Dark,
    Silent,
}

fn commit_whisper_choice(
    runner: &mut Runner,
    owner: u32,
    spec: &PlanetaryWhisperSpec,
    choice: WhisperReplyChoice,
) {
    ensure_globals(runner);
    if active_exile_leader_id(runner).is_none() {
        return;
    }
    let cur = read_raw_u8(runner, GLOBAL_KREIA_TELE_B);
    if (cur & spec.id.bit()) != 0 {
        return;
    }
    // Re-verify WIS/INT stat gates inside the commit script so raw script calls cannot cheese.
    match choice {
        WhisperReplyChoice::Wisdom if exile_effective_wisdom(runner) < spec.min_wis => return,
        WhisperReplyChoice::Intelligence
            if exile_effective_intelligence(runner) < spec.min_int =>
        {
            return;
        }
        _ => {}
    }

    write_raw_u8(runner, GLOBAL_KREIA_TELE_B, cur | spec.id.bit());

    match choice {
        WhisperReplyChoice::Wisdom => {
            award_xp_to_exile(runner, owner, spec.wis_xp);
            adjust_kreia_influence(runner, 4);
            if spec.sets_cycle_a_korriban {
                let c_cur = read_raw_u8(runner, GLOBAL_CYCLE_MASK_A);
                write_raw_u8(runner, GLOBAL_CYCLE_MASK_A, c_cur | CYCLE_A_KORRIBAN_REVAN);
            }
            runner.server.barks.said.push(Said::Log {
                line: format!("Force Bond Echo: {} reasoned through.", spec.title).into_bytes(),
            });
        }
        WhisperReplyChoice::Intelligence => {
            award_xp_to_exile(runner, owner, spec.int_xp);
            adjust_kreia_influence(runner, 6);
            if spec.sets_cycle_a_korriban {
                let c_cur = read_raw_u8(runner, GLOBAL_CYCLE_MASK_A);
                write_raw_u8(runner, GLOBAL_CYCLE_MASK_A, c_cur | CYCLE_A_KORRIBAN_REVAN);
            }
            runner.server.barks.said.push(Said::Log {
                line: format!("Cycle Pattern Deduced: {}.", spec.title).into_bytes(),
            });
        }
        WhisperReplyChoice::Light => {
            award_xp_to_exile(runner, owner, 120);
            shift_alignment(runner, owner, ALIGN_LIGHT, 4);
            adjust_kreia_influence(runner, -2);
        }
        WhisperReplyChoice::Dark => {
            award_xp_to_exile(runner, owner, 120);
            shift_alignment(runner, owner, ALIGN_DARK, 4);
            adjust_kreia_influence(runner, 2);
        }
        WhisperReplyChoice::Silent => {
            award_xp_to_exile(runner, owner, 60);
        }
    }
}

/// Dispatches planetary Kreia Force-Bond whisper conditional & Escape-safe commit scripts.
pub fn run_custom_dialogue_script(
    runner: &mut Runner,
    name: &str,
    owner: u32,
) -> Option<Option<i32>> {
    match name {
        S_CHK_WIS_14 => {
            return Some(Some(i32::from(
                active_exile_leader_id(runner).is_some() && exile_effective_wisdom(runner) >= 14,
            )));
        }
        S_CHK_WIS_15 => {
            return Some(Some(i32::from(
                active_exile_leader_id(runner).is_some() && exile_effective_wisdom(runner) >= 15,
            )));
        }
        S_CHK_WIS_16 => {
            return Some(Some(i32::from(
                active_exile_leader_id(runner).is_some() && exile_effective_wisdom(runner) >= 16,
            )));
        }
        S_CHK_INT_14 => {
            return Some(Some(i32::from(
                active_exile_leader_id(runner).is_some()
                    && exile_effective_intelligence(runner) >= 14,
            )));
        }
        S_CHK_INT_15 => {
            return Some(Some(i32::from(
                active_exile_leader_id(runner).is_some()
                    && exile_effective_intelligence(runner) >= 15,
            )));
        }
        S_CHK_INT_16 => {
            return Some(Some(i32::from(
                active_exile_leader_id(runner).is_some()
                    && exile_effective_intelligence(runner) >= 16,
            )));
        }
        _ => {}
    }

    for spec in &PLANETARY_WHISPERS {
        let choice = if name == spec.act_wis {
            Some(WhisperReplyChoice::Wisdom)
        } else if name == spec.act_int {
            Some(WhisperReplyChoice::Intelligence)
        } else if name == spec.act_light {
            Some(WhisperReplyChoice::Light)
        } else if name == spec.act_dark {
            Some(WhisperReplyChoice::Dark)
        } else if name == spec.act_silent {
            Some(WhisperReplyChoice::Silent)
        } else {
            None
        };
        if let Some(c) = choice {
            commit_whisper_choice(runner, owner, spec, c);
            return Some(None);
        }
    }
    None
}

// =================================================================================================
// Unit Tests
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phase_a::GLOBAL_UNDIVIDED_PTS;
    use crate::server::Server;
    use tsl_nwscript::nss::Definitions;

    fn make_runner(module: &str, wis: u8, intel: u8, with_kreia_in_party: bool) -> Runner {
        let mut server = Server::blank_for_test();
        server.module.name = module.to_string();
        server.module.entry_area = module.to_string();
        let area_id = server.ids.allocate(false);
        let mut area = crate::server::SimArea::new(
            tsl_world::Area::new(area_id),
            tsl_walkmesh::test_mesh::two_rooms(),
        );
        let pc_id = server.ids.allocate(false);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.object.tag = b"exile_pc".to_vec();
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.object.max_hp = 100;
        pc.object.current_hp = 100;
        pc.stats.good_evil = 50;
        // GFF ability order: [STR, DEX, INT, WIS, CON, CHA]
        pc.stats.abilities = [10, 10, intel, wis, 10, 10];
        pc.object.set_position([0.0f32, 0.0, 0.0].map(f32::to_bits), false);
        area.objects.insert(
            pc_id,
            Thing::Creature(Box::new(crate::area::Creature {
                data: pc,
                pathfind: tsl_walkmesh::Walker::new(pc_id.0, 0.4, 0.5, 1.8),
            })),
        );
        area.add_to_list(pc_id);
        server.party.creatures.push(pc_id.0);
        server.party.controlled = Some(pc_id.0);

        if with_kreia_in_party {
            let kid = server.ids.allocate(false);
            let mut k = tsl_world::Creature::new(kid);
            k.object.tag = b"kreia".to_vec();
            k.party_member = 1;
            k.object.max_hp = 100;
            k.object.current_hp = 100;
            k.object.set_position([1.5f32, 0.0, 0.0].map(f32::to_bits), false);
            area.objects.insert(
                kid,
                Thing::Creature(Box::new(crate::area::Creature {
                    data: k,
                    pathfind: tsl_walkmesh::Walker::new(kid.0, 0.4, 0.5, 1.8),
                })),
            );
            area.add_to_list(kid);
            server.party.creatures.push(kid.0);
        }

        server.area = Some(area);
        let pt = tsl_formats::save::PartyTable {
            pc_name: String::new(),
            credits: 1000,
            components: 0,
            chemicals: 0,
            swoop_times: [0; 3],
            xp_pool: 0,
            seconds_played: 0,
            controlled_npc: -1,
            solo_mode: false,
            cheat_used: 0,
            members: Vec::new(),
            puppets: Vec::new(),
            npcs: Vec::new(),
            puppets_available: Vec::new(),
            influence: vec![50; 12],
            ai_state: 0,
            follow_state: 0,
            galaxy_map: None,
            pazaak_cards: Vec::new(),
            pazaak_side_deck: Vec::new(),
            tutorials_shown: Vec::new(),
            last_gui_panel: 0,
            cost_multipliers: Vec::new(),
            journal_sort_order: 0,
            journal: Vec::new(),
            feedback_log: Vec::new(),
            dialogue_log: Vec::new(),
            combat_log: Vec::new(),
        };
        server.party.table = Some(pt);
        Runner::new(server, Definitions::parse("").unwrap())
    }

    fn set_retail_global(r: &mut Runner, key: &str, val: u8) {
        write_raw_u8(r, key, val);
    }

    #[test]
    fn all_eight_whispers_obey_ascii_resref_length_and_rule10_empty_sound() {
        assert_eq!(PLANETARY_WHISPERS.len(), 8);
        for (idx, spec) in PLANETARY_WHISPERS.iter().enumerate() {
            assert_eq!(spec.id as usize, idx);
            assert!(spec.title.is_ascii());
            assert!(spec.kreia_opening.is_ascii());
            assert!(!spec.kreia_opening.contains("PR_") && !spec.kreia_opening.contains("G0-T0"));
            for txt in [
                spec.kreia_opening,
                spec.reply_wis,
                spec.reply_int,
                spec.reply_light,
                spec.reply_dark,
                spec.reply_silent,
                spec.response_wis,
                spec.response_int,
                spec.response_light,
                spec.response_dark,
                spec.response_silent,
            ] {
                assert!(!txt.contains("Canderous"), "whisper {idx} must preserve Mandalore canon identity");
            }
            let dlg = build_whisper_dlg(spec.id);
            assert!(dlg.ok && dlg.stage == Stage::Done);
            assert_eq!(dlg.starting.len(), 1);
            // Opening entry MUST NOT have a commit script (strict Rule 8 Escape safety!).
            assert_eq!(dlg.entries[0].script, [0; 16], "E0 must never auto-commit on open");
            for (ei, e) in dlg.entries.iter().enumerate() {
                assert_eq!(e.sound, [0; 16], "whisper {idx} E{ei} violates Rule 10 empty sound");
                assert_eq!(e.sound_exists, 0);
                assert!(e.speaker.is_empty(), "whisper {idx} E{ei} must keep speaker empty for off-party conduit");
                let txt = String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii(), "whisper {idx} E{ei} non-ASCII");
                for lk in &e.links {
                    assert!((lk.index as usize) < dlg.replies.len());
                }
            }
            for (ri, rep) in dlg.replies.iter().enumerate() {
                assert_eq!(rep.sound, [0; 16], "whisper {idx} R{ri} violates Rule 10 empty sound");
                assert_ne!(rep.script, [0; 16], "whisper {idx} R{ri} must bind an Escape-safe commit script");
                let txt = String::from_utf8_lossy(&rep.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii(), "whisper {idx} R{ri} non-ASCII");
                for lk in &rep.links {
                    assert!((lk.index as usize) < dlg.entries.len());
                }
            }
        }
    }

    #[test]
    fn off_party_conduit_and_escape_safety_prevent_free_rewards_and_loop_spam() {
        // Korriban Secret Tomb (`711kor`) with Kreia NOT in active party!
        let mut r = make_runner("711kor", 16, 16, false);
        assert!(find_party_kreia(&r).is_none());

        // Live caller `phase_a::tick_bazaar_patrol` fires bit 5 once time >= 2.5 s!
        crate::phase_a::tick_bazaar_patrol(&mut r, 1.0);
        assert_eq!(r.server.dialogue.gui_state, 0, "must wait for module entry settle window");

        crate::phase_a::tick_bazaar_patrol(&mut r, 3.0);
        assert_eq!(r.server.dialogue.gui_state, 1, "711kor whisper must open via off-party conduit");

        // Verify invisible conduit spawned with appearance == 0!
        let cid = find_placeable_by_tag(&r, b"pr_kpb_p5").expect("invisible conduit spawned");
        let app = match r.server.area.as_ref().unwrap().get(ObjectId(cid)) {
            Some(Thing::Placeable(p)) => p.appearance,
            _ => panic!("expected placeable"),
        };
        assert_eq!(app, 0, "off-party conduit must use invisible appearance row 0");

        // Player hits Escape (closes dialog without clicking any reply): ZERO rewards, ZERO bitmask!
        r.server.dialogue.gui_state = 0;
        r.server.dialogue.dialogs.clear();
        assert_eq!(read_raw_u8(&r, GLOBAL_KREIA_TELE_B), 0, "Escape must NOT set PR_KREIA_TELE_B");
        assert_eq!(read_raw_u8(&r, GLOBAL_CYCLE_MASK_A), 0, "Escape must NOT set PR_CYCLE_MASK_A");
        assert_eq!(read_raw_u8(&r, GLOBAL_UNDIVIDED_PTS), 0, "Escape must NOT award Purple points");

        // Next frame in the same area visit must NOT infinite-loop re-open after Escape!
        assert!(!poll_planetary_whispers(&mut r));
    }

    #[test]
    fn korriban_wis_int_commit_writes_cycle_mask_a_bit6_and_is_strictly_idempotent() {
        let mut r = make_runner("711kor", 16, 16, false);
        let pc_id = exile_pc(&r).unwrap();
        if let Some(Thing::Creature(c)) = r
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(pc_id))
        {
            c.data.stats.good_evil = 95;
        }
        assert!(poll_planetary_whispers(&mut r));

        // Execute WIS 16 commit script via dialogue::run_vm dispatcher!
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_WIS_16, 0), Some(Some(1)));
        assert_eq!(
            run_custom_dialogue_script(&mut r, PlanetaryWhisperId::KorribanClangorousRapture.spec().act_wis, 0),
            Some(None)
        );
        assert!(is_whisper_completed(&r, PlanetaryWhisperId::KorribanClangorousRapture));
        assert_ne!(
            read_raw_u8(&r, GLOBAL_CYCLE_MASK_A) & CYCLE_A_KORRIBAN_REVAN,
            0,
            "Korriban WIS 16 pushback must set PR_CYCLE_MASK_A bit 6 (0x40)"
        );
        assert_eq!(
            read_raw_u8(&r, GLOBAL_UNDIVIDED_PTS),
            0,
            "factual WIS whisper deduction must stay alignment-neutral (zero Purple center-pull)"
        );
        assert_eq!(
            r.creature_of(pc_id).unwrap().data.stats.good_evil,
            95,
            "pure LS Exile alignment must stay untouched on factual WIS whisper deduction"
        );
        assert_eq!(r.server.party.table.as_ref().unwrap().influence[6], 54);

        // Re-running the action script must be strictly idempotent (zero double-grants)!
        let xp_after = r.creature_of(pc_id).unwrap().data.stats.experience;
        assert_eq!(
            run_custom_dialogue_script(&mut r, PlanetaryWhisperId::KorribanClangorousRapture.spec().act_int, 0),
            Some(None)
        );
        assert_eq!(read_raw_u8(&r, GLOBAL_UNDIVIDED_PTS), 0);
        assert_eq!(
            r.creature_of(pc_id).unwrap().data.stats.experience,
            xp_after
        );

        // Passive Light reply on Korriban must NOT grant the earned WIS/INT Cycle bit 6!
        let mut r_light = make_runner("711kor", 10, 10, false);
        assert_eq!(run_custom_dialogue_script(&mut r_light, S_CHK_WIS_16, 0), Some(Some(0)));
        assert_eq!(
            run_custom_dialogue_script(&mut r_light, PlanetaryWhisperId::KorribanClangorousRapture.spec().act_light, 0),
            Some(None)
        );
        assert!(is_whisper_completed(&r_light, PlanetaryWhisperId::KorribanClangorousRapture));
        assert_eq!(
            read_raw_u8(&r_light, GLOBAL_CYCLE_MASK_A) & CYCLE_A_KORRIBAN_REVAN,
            0,
            "Passive non-WIS/INT reply must NOT grant earned Cycle bit 6"
        );
    }

    #[test]
    fn act1_polar_and_combat_and_cutscene_gates_protect_all_eight_hubs() {
        // 1. Act 1 first visit to 262tel Polar Academy MUST NOT fire bit 6 (Return to Telos)!
        let mut r_act1 = make_runner("262tel", 16, 16, true);
        assert!(!poll_planetary_whispers(&mut r_act1));

        // 2. Return to Telos (`262TEL_Escape_Telos = 1` + `650DAN_Rebuilt = 1`) DOES fire bit 6!
        set_retail_global(&mut r_act1, "262TEL_Escape_Telos", 1);
        set_retail_global(&mut r_act1, "650DAN_Rebuilt", 1);
        assert!(poll_planetary_whispers(&mut r_act1));

        // 3. Nearby hostile within 16m blocks calm whisper (HOSTILE_1=1, HOSTILE_2=3, PREDATOR=8); distant hostile at 45m does NOT!
        for hostile_faction in [FACTION_HOSTILE_1, FACTION_HOSTILE_2, FACTION_PREDATOR] {
            let mut r_dxn = make_runner("403dxn", 15, 15, true);
            set_retail_global(&mut r_dxn, GLOBAL_KREIA_TELE_A, TELE_A_BIT_ONDERON);
            let hid = r_dxn.server.ids.allocate(false);
            let mut hostile = tsl_world::Creature::new(hid);
            hostile.stats.faction = hostile_faction;
            hostile.object.current_hp = 50;
            hostile.object.set_position([8.0f32, 0.0, 0.0].map(f32::to_bits), false);
            r_dxn.server.area.as_mut().unwrap().objects.insert(
                hid,
                Thing::Creature(Box::new(crate::area::Creature {
                    data: hostile,
                    pathfind: tsl_walkmesh::Walker::new(hid.0, 0.4, 0.5, 1.8),
                })),
            );
            assert!(
                !poll_planetary_whispers(&mut r_dxn),
                "faction {hostile_faction} within 16m must block whisper"
            );

            // Move hostile 45m away -> calm camp whisper now fires cleanly!
            r_dxn
                .server
                .area
                .as_mut()
                .unwrap()
                .set_position(hid, [45.0f32, 0.0, 0.0].map(f32::to_bits), true);
            assert!(
                poll_planetary_whispers(&mut r_dxn),
                "distant faction {hostile_faction} beast must not block calm camp whisper"
            );
        }

        // 4. Peragus/Harbinger and post-Trayus-battle (`904MAL_Kreia_Battle = 1`) never fire!
        let mut r_per = make_runner("101per", 16, 16, true);
        assert!(!poll_planetary_whispers(&mut r_per));
        let mut r_mal = make_runner("901mal", 16, 16, false);
        set_retail_global(&mut r_mal, "904MAL_Kreia_Battle", 1);
        assert!(!poll_planetary_whispers(&mut r_mal));

        // 5. Nar Shaddaa T3 solo / Onderon riot / Dantooine Khoonda battle skips work!
        let mut r_nar = make_runner("303nar", 14, 14, true);
        set_retail_global(&mut r_nar, "303NAR_Entered", 1);
        set_retail_global(&mut r_nar, "303NAR_T3M4_Solo", 1);
        assert!(!poll_planetary_whispers(&mut r_nar));

        let mut r_ond = make_runner("502ond", 15, 15, true);
        set_retail_global(&mut r_ond, GLOBAL_KREIA_TELE_A, TELE_A_BIT_ONDERON);
        set_retail_global(&mut r_ond, "502OND_First_Visa", 1);
        set_retail_global(&mut r_ond, "502OND_Riot", 1);
        assert!(!poll_planetary_whispers(&mut r_ond));

        let mut r_dan = make_runner("601dan", 15, 16, true);
        set_retail_global(&mut r_dan, GLOBAL_KREIA_TELE_A, TELE_A_BIT_MIKAL);
        set_retail_global(&mut r_dan, "605DAN_Enclave_Open", 1);
        set_retail_global(&mut r_dan, "600DAN_Battle_Spawned", 1);
        set_retail_global(&mut r_dan, "601DAN_Battle_Mili", 1);
        assert!(!poll_planetary_whispers(&mut r_dan));
    }

    #[test]
    fn companion_solo_leader_and_tele_a_overlap_and_701kor_party_guards_are_enforced() {
        // 1. Companion-solo leader guard (e.g. Remote on 901mal / Atton on 303nar):
        //    When controlled_creature() != exile_pc, whispers MUST NOT fire and raw commits MUST no-op!
        let mut r_solo = make_runner("901mal", 16, 16, false);
        let remote_id = r_solo.server.ids.allocate(false);
        let mut remote = tsl_world::Creature::new(remote_id);
        remote.object.tag = b"remote".to_vec();
        remote.party_member = 1;
        remote.object.max_hp = 50;
        remote.object.current_hp = 50;
        r_solo.server.area.as_mut().unwrap().objects.insert(
            remote_id,
            Thing::Creature(Box::new(crate::area::Creature {
                data: remote,
                pathfind: tsl_walkmesh::Walker::new(remote_id.0, 0.4, 0.5, 1.8),
            })),
        );
        r_solo.server.area.as_mut().unwrap().add_to_list(remote_id);
        r_solo.server.party.creatures.push(remote_id.0);
        r_solo.server.party.controlled = Some(remote_id.0);

        assert_eq!(next_eligible_whisper(&r_solo), None, "Remote solo must NOT queue Malachor whisper");
        assert!(!poll_planetary_whispers(&mut r_solo), "Remote solo must NOT open Malachor whisper");
        assert_eq!(run_custom_dialogue_script(&mut r_solo, S_CHK_WIS_16, 0), Some(Some(0)));
        assert_eq!(
            run_custom_dialogue_script(
                &mut r_solo,
                PlanetaryWhisperId::MalachorFinalPrelude.spec().act_wis,
                0
            ),
            Some(None)
        );
        assert_eq!(
            read_raw_u8(&r_solo, GLOBAL_KREIA_TELE_B),
            0,
            "Remote solo raw commit must NOT burn PR_KREIA_TELE_B"
        );

        // Switching control back to the Exile restores Malachor whisper cleanly!
        r_solo.server.party.controlled = exile_pc(&r_solo);
        assert_eq!(
            next_eligible_whisper(&r_solo),
            Some(PlanetaryWhisperId::MalachorFinalPrelude)
        );

        // 2. PR_KREIA_TELE_A separation:
        //    (a) 301nar is strictly owned by TELE_A BIT_A5 (TELE_B bit 0 fires on 303nar Docks only).
        let mut r_301 = make_runner("301nar", 16, 16, true);
        set_retail_global(&mut r_301, "300NAR_Exchange_Favor", 1);
        assert_eq!(next_eligible_whisper(&r_301), None, "301nar must yield strictly to TELE_A");

        //    (b) 302nar / 401dxn / 502ond / 605dan wait for matching PR_KREIA_TELE_A bit + deeper milestone.
        let mut r_302 = make_runner("302nar", 16, 16, true);
        set_retail_global(&mut r_302, "302NAR_Entered", 1);
        assert_eq!(next_eligible_whisper(&r_302), None, "bare 302nar arrival must not collide with TELE_A");
        set_retail_global(&mut r_302, "302NAR_Saquesh", 1);
        assert_eq!(next_eligible_whisper(&r_302), None, "302nar must wait for TELE_A BIT_A5");
        set_retail_global(&mut r_302, GLOBAL_KREIA_TELE_A, TELE_A_BIT_NAR_SHADDAA);
        assert_eq!(
            next_eligible_whisper(&r_302),
            Some(PlanetaryWhisperId::NarShaddaaDespairCycle)
        );

        //    (c) Same-area `pr_kt_conduit` (spawned when TELE_A fired this visit) blocks back-to-back TELE_B!
        let kt_id = r_302.server.ids.allocate(false);
        let mut kt = tsl_world::Placeable::new(kt_id);
        kt.object.tag = TAG_KREIA_TELE_A_CONDUIT.to_vec();
        r_302
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .insert(kt_id, Thing::Placeable(Box::new(kt)));
        r_302.server.area.as_mut().unwrap().add_to_list(kt_id);
        assert_eq!(
            next_eligible_whisper(&r_302),
            None,
            "same-visit pr_kt_conduit must prevent back-to-back TELE_A -> TELE_B whisper spam"
        );

        // 3. 701kor on-party Kreia guard:
        //    When Kreia IS walking in the active party on 701kor, off-party whisper MUST NOT fire!
        let mut r_kor_with_kreia = make_runner("701kor", 16, 16, true);
        assert_eq!(
            next_eligible_whisper(&r_kor_with_kreia),
            None,
            "701kor must NOT fire off-party Force-Bond prose while Kreia is physically in the party"
        );
        assert!(!poll_planetary_whispers(&mut r_kor_with_kreia));

        //    When Kreia is NOT in active party on 701kor (or inside 711kor Secret Tomb), it DOES fire!
        let mut r_kor_off_party = make_runner("701kor", 16, 16, false);
        assert_eq!(
            next_eligible_whisper(&r_kor_off_party),
            Some(PlanetaryWhisperId::KorribanClangorousRapture)
        );
        assert!(poll_planetary_whispers(&mut r_kor_off_party));
    }

    #[test]
    fn all_eight_planetary_whispers_trigger_and_commit_unique_bits_0_through_7() {
        let cases: [(&str, Option<(&str, u8)>, u8, PlanetaryWhisperId); 8] = [
            ("303nar", Some(("303NAR_Entered", 1)), 0, PlanetaryWhisperId::NarShaddaaUnseenStrings),
            ("302nar", Some(("302NAR_Saquesh", 1)), TELE_A_BIT_NAR_SHADDAA, PlanetaryWhisperId::NarShaddaaDespairCycle),
            ("403dxn", None, TELE_A_BIT_ONDERON, PlanetaryWhisperId::DxunWarRenewal),
            ("506ond", Some(("500OND_Civil_War", 1)), 0, PlanetaryWhisperId::OnderonBrittleCrown),
            ("605dan", Some(("605DAN_Enclave_Open", 1)), TELE_A_BIT_MIKAL, PlanetaryWhisperId::DantooineEnclaveCycles),
            ("711kor", None, 0, PlanetaryWhisperId::KorribanClangorousRapture),
            ("221tel", Some(("221TEL_FirstEnter", 1)), 0, PlanetaryWhisperId::TelosPalindromeEcho),
            ("901mal", None, 0, PlanetaryWhisperId::MalachorFinalPrelude),
        ];
        let mut combined_mask = 0u8;
        for (module, trigger, tele_a_bits, id) in cases {
            let with_kreia = !matches!(module, "711kor" | "901mal");
            let mut r = make_runner(module, 16, 16, with_kreia);
            if tele_a_bits != 0 {
                set_retail_global(&mut r, GLOBAL_KREIA_TELE_A, tele_a_bits);
            }
            if let Some((k, v)) = trigger {
                set_retail_global(&mut r, k, v);
            }
            assert_eq!(next_eligible_whisper(&r), Some(id), "module {module} must queue {id:?}");
            assert!(poll_planetary_whispers(&mut r), "module {module} must open whisper {id:?}");
            assert_eq!(run_custom_dialogue_script(&mut r, id.spec().act_int, 0), Some(None));
            let mask = read_raw_u8(&r, GLOBAL_KREIA_TELE_B);
            assert_eq!(mask, id.bit(), "whisper {id:?} must set exact bit {:#04x}", id.bit());
            assert_eq!(completed_whispers_count(&r), 1);
            combined_mask |= mask;
        }
        assert_eq!(combined_mask, 0xFF, "all 8 whispers must cleanly cover PR_KREIA_TELE_B bits 0..=7");
    }

    #[test]
    fn live_dialogue_vm_steps_off_party_conduit_and_commits_via_reply_only() {
        let mut r = make_runner("711kor", 16, 16, false);
        crate::phase_a::tick_bazaar_patrol(&mut r, 3.0);
        assert_eq!(r.server.dialogue.gui_state, 1);
        let active_owner = crate::dialogue::running(&r).expect("whisper dialog must be running");
        let mut quiet = crate::script::Quiet;

        // Advancing into E0 must NOT commit any bitmask or reward before a reply is chosen!
        let _ = crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        assert_eq!(read_raw_u8(&r, GLOBAL_KREIA_TELE_B), 0);
        assert_eq!(read_raw_u8(&r, GLOBAL_CYCLE_MASK_A), 0);
        assert_eq!(read_raw_u8(&r, GLOBAL_UNDIVIDED_PTS), 0);

        // Pick Reply 0 (`[Wisdom 16]` -> runs `pr_kpb_aw5` live through `dialogue::run_vm`)!
        assert_ne!(
            crate::dialogue::reply(&mut r, &mut quiet, active_owner, crate::dialogue::PLAYER, 0),
            0
        );
        assert_eq!(
            read_raw_u8(&r, GLOBAL_KREIA_TELE_B),
            PlanetaryWhisperId::KorribanClangorousRapture.bit()
        );
        assert_ne!(read_raw_u8(&r, GLOBAL_CYCLE_MASK_A) & CYCLE_A_KORRIBAN_REVAN, 0);
        assert_eq!(read_raw_u8(&r, GLOBAL_UNDIVIDED_PTS), 0);

        // Advance through Kreia's closing E1 response -> [Continue] (-1) -> clean exit (`gui_state == 0`).
        let _ = crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        let _ = crate::dialogue::reply_dialog(
            &mut r,
            &mut quiet,
            active_owner,
            crate::dialogue::PLAYER,
            -1,
            0,
            1,
            0,
        );
        crate::dialogue::update(&mut r, &mut quiet);
        assert_eq!(crate::dialogue::running(&r), None);
        assert_eq!(r.server.dialogue.gui_state, 0);
    }
}
