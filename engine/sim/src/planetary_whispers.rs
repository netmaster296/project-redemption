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
// Tier-2 Engine-Portable Pure Core (Entry #107 / #181: Zero `tsl-*` Deps, Zero KOTOR Literals)
// =================================================================================================

/// Engine-portable Force-Bond / companion telepathic interjection core math.
pub mod core {
    /// Logical branch chosen by the player during a bond interjection.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum BondReplyChoice {
        Insight,
        Analysis,
        Compassionate,
        Ruthless,
        Dismissive,
    }

    /// Deterministic outcome produced by resolving a bond interjection reply.
    /// `alignment_shift`: positive = compassionate/light, negative = ruthless/dark, `0` = neutral.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct BondReplyOutcome {
        pub xp: i32,
        pub influence_delta: i32,
        pub alignment_shift: i8,
        pub grants_bonus_flag: bool,
    }

    /// Resolves XP, influence delta, alignment shift, and optional bonus-flag grant for a reply.
    #[inline]
    pub const fn resolve_reply_outcome(
        choice: BondReplyChoice,
        insight_xp: i32,
        analysis_xp: i32,
        has_bonus_flag: bool,
    ) -> BondReplyOutcome {
        match choice {
            BondReplyChoice::Insight => BondReplyOutcome {
                xp: insight_xp,
                influence_delta: 4,
                alignment_shift: 0,
                grants_bonus_flag: has_bonus_flag,
            },
            BondReplyChoice::Analysis => BondReplyOutcome {
                xp: analysis_xp,
                influence_delta: 6,
                alignment_shift: 0,
                grants_bonus_flag: has_bonus_flag,
            },
            BondReplyChoice::Compassionate => BondReplyOutcome {
                xp: 120,
                influence_delta: -2,
                alignment_shift: 4,
                grants_bonus_flag: false,
            },
            BondReplyChoice::Ruthless => BondReplyOutcome {
                xp: 120,
                influence_delta: 2,
                alignment_shift: -4,
                grants_bonus_flag: false,
            },
            BondReplyChoice::Dismissive => BondReplyOutcome {
                xp: 60,
                influence_delta: 0,
                alignment_shift: 0,
                grants_bonus_flag: false,
            },
        }
    }

    /// Returns `true` when `bit` is set inside `mask`.
    #[inline]
    pub const fn mask_has_bit(mask: u8, bit: u8) -> bool {
        (mask & bit) != 0
    }

    /// Returns the number of completed entries encoded in `mask`.
    #[inline]
    pub const fn mask_completed_count(mask: u8) -> u32 {
        mask.count_ones()
    }

    /// Evaluates whether the controlled protagonist satisfies a minimum stat threshold.
    #[inline]
    pub const fn stat_gate_passes(leader_active: bool, score: u8, min_score: u8) -> bool {
        leader_active && score >= min_score
    }

    /// Returns `true` when UI, dialogue, movie, and busy-scene flags permit opening an interjection.
    #[inline]
    pub const fn can_poll_calm_interjection(
        gui_state: u32,
        dialog_running: bool,
        dialogs_non_empty: bool,
        movie_playing: bool,
        busy_scene: bool,
    ) -> bool {
        gui_state == 0 && !dialog_running && !dialogs_non_empty && !movie_playing && !busy_scene
    }

    /// Returns `true` if `a` and `b` lie within `radius` (inclusive) in 3D space.
    #[inline]
    pub fn within_radius_sq(a: [f32; 3], b: [f32; 3], radius: f32) -> bool {
        let dx = a[0] - b[0];
        let dy = a[1] - b[1];
        let dz = a[2] - b[2];
        dx * dx + dy * dy + dz * dz <= radius * radius
    }

    /// Applies an influence delta to a 0..=100 slot, initializing unset negative slots from `50`.
    #[inline]
    pub const fn clamp_influence_slot(prev: i32, delta: i32) -> i64 {
        let cur = if prev < 0 { 50 } else { prev as i64 };
        let next = cur + (delta as i64);
        if next < 0 {
            0
        } else if next > 100 {
            100
        } else {
            next
        }
    }
}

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
        kreia_opening: "Listen to the dockmasters along these berths, not the engines. The Exchange thinks it owns Nar Shaddaa, yet half the clerks are sweating over who audits their Telos manifests.",
        reply_wis: "[Wisdom 14] You are not pointing them out to help me, Kreia. You want to see how fast I take the bait and chase whoever runs those books.",
        reply_int: "[Intelligence 14] Fuel contracts, transit stamps, and bounties all bottleneck here. Whoever runs the brokerage isn't looting the Republic -- they're propping up Rim trade by force.",
        reply_light: "The Exchange only owns these docks because the Republic stopped showing up. I will break their hold in the open.",
        reply_dark: "Let the clerks sweat. Whoever controls those shipping ledgers built a useful lever, and I intend to take it.",
        reply_silent: "Stay out of my head, Kreia. I can read a smuggling dock on my own.",
        response_wis: "Then do not take the bait. Any voice offering you a target wants your hands doing its work -- mine included.",
        response_int: "Look closer at who pays the dock fees and you will find who still wants the Republic upright. Desperate governments always end up indebted to their own fixers.",
        response_light: "Walk in with your lightsaber lit and every thug on this moon knows where to shoot. Wreck one syndicate cleanly and another takes its docks by morning.",
        response_dark: "Take their books if you can hold them. How much time do you plan to spend policing cargo lanes instead of finding the Jedi?",
        response_silent: "Shut the door, then. Bounty hunters on this moon pay well for a careless thought.",
    },
    // Bit 1: Nar Shaddaa Refugee Quad & Serocco Despair-Cycle (302nar)
    PlanetaryWhisperSpec {
        id: PlanetaryWhisperId::NarShaddaaDespairCycle,
        title: "The Refugee Quad Debt Trap",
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
        kreia_opening: "Look at this quad. Families who ran from the Mandalorian Wars sit penned behind Exchange thugs, while Serocco veterans shake down their own neighbors for rations.",
        reply_wis: "[Wisdom 14] The Serocco are just as terrified as the people they rob. You want me to look at them like an object lesson, not survivors who broke.",
        reply_int: "[Intelligence 15] War strips their worlds, the Exchange traps them in transit debt, and survivors turn to gangs or hire on with the next warlord. Nothing in this quad is an accident.",
        reply_light: "They are not a lecture topic, Kreia. If I get even one family off this sector alive, that matters.",
        reply_dark: "They lost their worlds because they were weak, and they are losing this quad for the same reason. Nobody owes them a rescue.",
        reply_silent: "Save the lecture. I fought in that war -- I do not need you walking me through the wreckage.",
        response_wis: "Pity them if you want, so long as it does not make you stupid. Give a starving man credits in this sector and count how many minutes he keeps them.",
        response_int: "Count the recruits coming out of sectors like this. Every border war leaves another generation of bitter men cheap to hire and easy to point.",
        response_light: "And the next slaver down the hall thanks you for fattening his catch. Help them if it eases your conscience, Exile -- just stay long enough to see what happens after you leave.",
        response_dark: "At least you are not wasting breath on charity. Still, kicking a starving refugee is not power -- any Serocco thug can manage that.",
        response_silent: "Keep your eyes on the doorways, then. Plenty of people in this quad remember which uniform you wore.",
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
        kreia_opening: "Watch the camp through the rain, Exile. Mandalore remembers Malachor behind that visor, and unlike the Sith, his clans want an enemy worth killing -- not an empty galaxy.",
        reply_wis: "[Wisdom 15] Mandalore holds these clans together because he expects another war. You respect his nerve, Kreia, even while betting his kind dies out once they run out of enemies.",
        reply_int: "[Intelligence 15] Revan broke their fleets at Malachor, yet left enough clans alive to rebuild under one helmet. He wanted shock troops ready for whatever sits beyond the Outer Rim.",
        reply_light: "Discipline does not excuse the worlds they burned. If Mandalore's clans march with me, it is to protect people, not relive their glory days.",
        reply_dark: "At least they know what a war requires. I would rather have Mandalore's raiders at my back than ten Republic senators.",
        reply_silent: "I fought them across half the Rim, Kreia. I do not need a briefing on Mandalorians.",
        response_wis: "They are already dying, Exile -- they just prefer to do it in armor. Use their rifles while they still have a cause left to rally behind.",
        response_int: "Revan never wasted a tool he could reforge. Look at the camps on Dxun and think about what kind of army he expected Mandalorians to slow down.",
        response_light: "Then keep giving them a target you choose. Leave armed mercenaries idle on a jungle moon and somebody less scrupulous will hire them for you.",
        response_dark: "Senators talk; these men shoot. Remember they follow a commander who wins -- try ruling them by threats alone and you will learn how fast beskar turns.",
        response_silent: "Then you already know how stubborn they are. Have you wondered why Mandalore is taking orders from you at all?",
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
        kreia_opening: "Vaklu shouts about sovereignty while Sith arm his patrols, and Talia clings to Coruscant out of fear. Look past Iziz's banners -- neither asks who profits if Onderon splits.",
        reply_wis: "[Wisdom 15] Vaklu is frightened of watching Onderon become a Republic province, and Talia is frightened of facing the Rim alone. You can hear panic behind every speech in this city.",
        reply_int: "[Intelligence 15] The Republic taxes Onderon to fund Telos, Vaklu cites the tax rolls to spark riots, and the Sith arm his men. Cut one supply line here and Citadel Station starves.",
        reply_light: "Talia kept her word to the Republic while Vaklu cut a deal with Sith assassins. Backing lawful rule is not naivety.",
        reply_dark: "If the Republic cannot hold its own worlds without bleeding them dry, let Onderon break away. Vaklu at least has the nerve to act.",
        reply_silent: "Stay out of it, Kreia. I will decide who runs Iziz when I have seen both sides.",
        response_wis: "Panic is cheap to exploit. A frightened general reaches for Sith weapons; a frightened queen hands her keys to Coruscant. Either way, Onderon loses its spine.",
        response_int: "Starve Telos and the rest of the Rim watches the Republic fail in plain sight. Whoever backed Vaklu did not need a fleet -- a few crates of rifles and a tax dispute were enough.",
        response_light: "Keep Talia on her throne, then, and watch how quickly the Senate sends another tax levy for her loyalty. Law means very little when the treasury is empty.",
        response_dark: "Nerve is useful; stupidity is not. Vaklu thinks he is hiring the Sith to win Iziz. Who do you think keeps the palace once Talia is dead?",
        response_silent: "Do not take too long to weigh them. The gates are already closed, and Citadel Station is waiting on Onderon's shipments.",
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
        kreia_opening: "Khoonda's settlers still blame the Jedi for drawing Malak's fleet here. Even that Republic historian noticed what the Masters hide: the gaps between these wars keep shrinking.",
        reply_wis: "[Wisdom 15] The Masters are not hiding because they lack troops -- they are terrified of what I became at Malachor. They call anything they cannot read a sickness.",
        reply_int: "[Intelligence 16] Check the dates: Exar Kun, the Mandalorians, Revan and Malak -- each war hits before the Republic rebuilds from the last. Somebody off our charts is timing the blows.",
        reply_light: "The Council made mistakes, but the Jedi kept the Republic standing for generations. Rebuilding Dantooine proves the Order can still do better.",
        reply_dark: "The Order earned this wreckage. Masters who hide while the galaxy burns deserve to be replaced.",
        reply_silent: "Keep quiet, Kreia. I know what happened here, and I know why I came back.",
        response_wis: "That is all the Council ever had left: fear of anything they cannot explain in a lecture hall. Do not expect their blessing when you finally put them in one room.",
        response_int: "Now you are reading the dates instead of the hymns. Take that timeline to Korriban and see why the old Sith tombs sit empty while the Rim keeps bleeding.",
        response_light: "A touching belief. Watch how generous the Masters look once they sit in that courtyard and tell you to hand over your strength a second time.",
        response_dark: "Anyone with a ship and turbolasers can knock down a temple -- Malak proved that much. Replacing the Masters takes more than anger.",
        response_silent: "Then go collect your Masters. Watch their faces when you walk into the council room -- they will not look relieved.",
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
        kreia_opening: "Even where I cannot walk beside you, the bond holds. Ask why Revan left these Sith tombs empty: past the Outer Rim, an older empire is waiting for a soft Republic to break.",
        reply_wis: "[Wisdom 16] Nothing is left in these graves -- whatever built them moved on. Revan felt that older hunger past the Rim and tried to harden the galaxy before it struck.",
        reply_int: "[Intelligence 16] Look at Revan's civil-war targets: he spared shipyards and foundries and struck only political bottlenecks. He was seizing the Republic to fight True Sith past the Rim.",
        reply_light: "A threat past the Rim does not excuse burning half the Republic to prepare for it. I will face what is out there without becoming Revan.",
        reply_dark: "Then Revan had more sense than the whole Jedi Council. Only a hard empire survives whatever is waiting out past the Rim.",
        reply_silent: "These are just empty graves, Kreia. Revan is gone, and I am not fighting his war for him.",
        response_wis: "These ruins are a graveyard for amateurs. The true Sith did not die out after the old wars -- they withdrew into the dark and waited for the Republic to rot.",
        response_int: "The Jedi called it a fall because treason was simpler to explain than strategy. Revan tried to seize the Republic whole so it could survive what he saw past the Rim.",
        response_light: "Easy words in an empty valley. How much will your scruples buy if an old empire crosses the Rim and finds a bickering Senate waiting?",
        response_dark: "Revan built fleets and supply lines; Malak just bombarded planets until there was nothing left to tax. If you want an empire, learn the difference.",
        response_silent: "Leave the tombs behind, then. Pretending Revan's war is finished will not stop what he crossed the Rim to fight.",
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
        kreia_opening: "Back on Telos -- the same ice below, the same docks above. Every faction you backed or broke across the Rim is turning up here now to collect on the bill.",
        reply_wis: "[Wisdom 16] You led me back here to look at Atris and Nihilus side by side. One hoards the Force behind walls of ice; the other eats whole worlds because he cannot let go of it.",
        reply_int: "[Intelligence 16] Every fuel contract and alliance from Peragus to Onderon fed straight back into Citadel Station. You sent me across the Rim to test if my choices could hold Telos.",
        reply_light: "I am not letting Telos burn for Nihilus or for one of your tests. The people holding this station are worth fighting for.",
        reply_dark: "Let Citadel burn if it has to. Once Nihilus is out of the way, I am coming straight for you, Kreia.",
        reply_silent: "Save the speech, Kreia. I have Telos to deal with first.",
        response_wis: "Look closely at both of them, then. Atris kept her Jedi rules and rotted anyway; Nihilus surrendered to his appetite until nothing human was left. Neither escaped the Force.",
        response_int: "Then let the defense of Telos test your arithmetic. If your alliances hold against Nihilus's fleet, bring what is left of them to Malachor.",
        response_light: "Stand on the firing line for them, then. How many turbolasers will your goodwill stop with Nihilus's flagship bearing down on Citadel?",
        response_dark: "Clear Nihilus off your back and come find me on Malachor, then. Leave the temper tantrum in orbit; anger alone will not get you past the Trayus gate.",
        response_silent: "Finish your business on Telos, then. You already know where I will be waiting.",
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
        kreia_opening: "Nihilus is not the end of it, Exile -- past the Outer Rim, the older Sith still wait for the Republic to fold. When you reach Trayus, leave the Force's leash outside.",
        reply_wis: "[Wisdom 16] You hate the Force because it broke you, Kreia. Killing it will not free anyone -- people have to choose for themselves with the Force still in the room.",
        reply_int: "[Intelligence 16] That's a rigged choice: obey the Force or deafen the galaxy. Everything from Peragus to Korriban points to an enemy past the Rim -- I'll face them with my mind intact.",
        reply_light: "I will finish what started on Malachor and face whatever waits past the Rim without giving up the Light.",
        reply_dark: "Once Trayus is finished, neither the Force nor some hidden emperor past the Rim is giving me orders.",
        reply_silent: "Enough talking in my head, Kreia. Wait at Trayus -- we finish this face to face.",
        response_wis: "Bold talk from someone still wearing a lightsaber. Bring that argument into the Trayus Core and try it against my blade.",
        response_int: "If you think one clear head is enough to outmaneuver an empire waiting in Unknown Space, prove it first inside Trayus. Survive me, and you can test your theory past the Rim.",
        response_light: "You brought the Light to Malachor once before, Exile, and left a graveyard behind. We will see whether it holds up any better today.",
        response_dark: "Nihilus thought nobody gave him orders either, and look what is left inside that mask. Walk into Trayus and show me you are more than another hungry Sith.",
        response_silent: "Face to face, then. The doors to the Core are open, Exile -- do not keep an old woman waiting.",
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
    core::mask_has_bit(read_raw_u8(runner, GLOBAL_KREIA_TELE_B), whisper.bit())
}

/// Returns how many of the 8 planetary Kreia Force-Bond whispers have been completed (`0..=8`).
pub fn completed_whispers_count(runner: &Runner) -> u32 {
    core::mask_completed_count(read_raw_u8(runner, GLOBAL_KREIA_TELE_B))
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
    runner.server.area.as_ref().is_some_and(|a| {
        a.objects.values().any(|t| match t {
            Thing::Creature(c) => {
                if c.data.object.current_hp <= 0
                    || !is_hostile_faction(c.data.stats.faction)
                    || c.data.party_member != 0
                {
                    return false;
                }
                core::within_radius_sq(c.data.object.position(), leader_pos, CALM_HOSTILE_RADIUS_M)
            }
            _ => false,
        })
    })
}

/// Returns `true` when `kreia_telepathy.rs` (`PR_KREIA_TELE_A`) has already resolved `tele_a_bit`
/// OR the campaign has moved past the Dantooine Enclave revelation (where `PR_KREIA_TELE_A` no
/// longer triggers). Prevents back-to-back double-whispers on shared planetary hubs.
fn tele_a_cleared_or_post_enclave(runner: &Runner, tele_a_bit: u8) -> bool {
    core::mask_has_bit(read_raw_u8(runner, GLOBAL_KREIA_TELE_A), tele_a_bit)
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
        if core::mask_has_bit(completed, whisper.bit()) {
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
    if !core::can_poll_calm_interjection(
        runner.server.dialogue.gui_state,
        crate::dialogue::running(runner).is_some(),
        !runner.server.dialogue.dialogs.is_empty(),
        runner.server.movies.is_playing(),
        crate::phase_a::active_solo_ring_bout_in_server(&runner.server),
    ) {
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
        *slot = core::clamp_influence_slot(prev, delta);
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

fn commit_whisper_choice(
    runner: &mut Runner,
    owner: u32,
    spec: &PlanetaryWhisperSpec,
    choice: core::BondReplyChoice,
) {
    ensure_globals(runner);
    let leader_ok = active_exile_leader_id(runner).is_some();
    if !leader_ok {
        return;
    }
    let cur = read_raw_u8(runner, GLOBAL_KREIA_TELE_B);
    if core::mask_has_bit(cur, spec.id.bit()) {
        return;
    }
    // Re-verify WIS/INT stat gates inside the commit script so raw script calls cannot cheese.
    match choice {
        core::BondReplyChoice::Insight
            if !core::stat_gate_passes(leader_ok, exile_effective_wisdom(runner), spec.min_wis) =>
        {
            return;
        }
        core::BondReplyChoice::Analysis
            if !core::stat_gate_passes(
                leader_ok,
                exile_effective_intelligence(runner),
                spec.min_int,
            ) =>
        {
            return;
        }
        _ => {}
    }

    write_raw_u8(runner, GLOBAL_KREIA_TELE_B, cur | spec.id.bit());
    let outcome = core::resolve_reply_outcome(
        choice,
        spec.wis_xp,
        spec.int_xp,
        spec.sets_cycle_a_korriban,
    );
    award_xp_to_exile(runner, owner, outcome.xp);
    if outcome.alignment_shift > 0 {
        shift_alignment(runner, owner, ALIGN_LIGHT, i32::from(outcome.alignment_shift));
    } else if outcome.alignment_shift < 0 {
        shift_alignment(runner, owner, ALIGN_DARK, i32::from(-outcome.alignment_shift));
    }
    adjust_kreia_influence(runner, outcome.influence_delta);
    if outcome.grants_bonus_flag {
        let c_cur = read_raw_u8(runner, GLOBAL_CYCLE_MASK_A);
        write_raw_u8(runner, GLOBAL_CYCLE_MASK_A, c_cur | CYCLE_A_KORRIBAN_REVAN);
    }
    match choice {
        core::BondReplyChoice::Insight => {
            runner.server.barks.said.push(Said::Log {
                line: format!("Force Bond Insight: {} reasoned through.", spec.title).into_bytes(),
            });
        }
        core::BondReplyChoice::Analysis => {
            runner.server.barks.said.push(Said::Log {
                line: format!("Cycle Pattern Deduced: {}.", spec.title).into_bytes(),
            });
        }
        _ => {}
    }
}

/// Dispatches planetary Kreia Force-Bond whisper conditional & Escape-safe commit scripts.
pub fn run_custom_dialogue_script(
    runner: &mut Runner,
    name: &str,
    owner: u32,
) -> Option<Option<i32>> {
    let leader_ok = active_exile_leader_id(runner).is_some();
    match name {
        S_CHK_WIS_14 => {
            return Some(Some(i32::from(core::stat_gate_passes(
                leader_ok,
                exile_effective_wisdom(runner),
                14,
            ))));
        }
        S_CHK_WIS_15 => {
            return Some(Some(i32::from(core::stat_gate_passes(
                leader_ok,
                exile_effective_wisdom(runner),
                15,
            ))));
        }
        S_CHK_WIS_16 => {
            return Some(Some(i32::from(core::stat_gate_passes(
                leader_ok,
                exile_effective_wisdom(runner),
                16,
            ))));
        }
        S_CHK_INT_14 => {
            return Some(Some(i32::from(core::stat_gate_passes(
                leader_ok,
                exile_effective_intelligence(runner),
                14,
            ))));
        }
        S_CHK_INT_15 => {
            return Some(Some(i32::from(core::stat_gate_passes(
                leader_ok,
                exile_effective_intelligence(runner),
                15,
            ))));
        }
        S_CHK_INT_16 => {
            return Some(Some(i32::from(core::stat_gate_passes(
                leader_ok,
                exile_effective_intelligence(runner),
                16,
            ))));
        }
        _ => {}
    }

    for spec in &PLANETARY_WHISPERS {
        let choice = if name == spec.act_wis {
            Some(core::BondReplyChoice::Insight)
        } else if name == spec.act_int {
            Some(core::BondReplyChoice::Analysis)
        } else if name == spec.act_light {
            Some(core::BondReplyChoice::Compassionate)
        } else if name == spec.act_dark {
            Some(core::BondReplyChoice::Ruthless)
        } else if name == spec.act_silent {
            Some(core::BondReplyChoice::Dismissive)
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
            assert!(
                spec.kreia_opening.len() <= 190,
                "whisper {idx} kreia_opening exceeds Rule 13 190-char cap ({} chars)",
                spec.kreia_opening.len()
            );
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

    #[test]
    fn entry138_rule12_13_and_entry107_tier2_core_invariants() {
        // 1. Entry #107 / #181 Tier-2 pure core math works cleanly without engine state.
        let ins = core::resolve_reply_outcome(core::BondReplyChoice::Insight, 260, 280, true);
        assert_eq!(ins.xp, 260);
        assert_eq!(ins.influence_delta, 4);
        assert_eq!(ins.alignment_shift, 0);
        assert!(ins.grants_bonus_flag);

        let ana = core::resolve_reply_outcome(core::BondReplyChoice::Analysis, 260, 280, true);
        assert_eq!(ana.xp, 280);
        assert_eq!(ana.influence_delta, 6);
        assert_eq!(ana.alignment_shift, 0);
        assert!(ana.grants_bonus_flag);

        let lt = core::resolve_reply_outcome(core::BondReplyChoice::Compassionate, 260, 280, true);
        assert_eq!((lt.xp, lt.influence_delta, lt.alignment_shift, lt.grants_bonus_flag), (120, -2, 4, false));
        let dk = core::resolve_reply_outcome(core::BondReplyChoice::Ruthless, 260, 280, true);
        assert_eq!((dk.xp, dk.influence_delta, dk.alignment_shift, dk.grants_bonus_flag), (120, 2, -4, false));
        let dm = core::resolve_reply_outcome(core::BondReplyChoice::Dismissive, 260, 280, true);
        assert_eq!((dm.xp, dm.influence_delta, dm.alignment_shift, dm.grants_bonus_flag), (60, 0, 0, false));

        assert!(core::mask_has_bit(0b0010_0000, 1 << 5));
        assert!(!core::mask_has_bit(0b0010_0000, 1 << 4));
        assert_eq!(core::mask_completed_count(0b1010_0101), 4);
        assert!(core::stat_gate_passes(true, 16, 16));
        assert!(!core::stat_gate_passes(false, 16, 16));
        assert!(!core::stat_gate_passes(true, 15, 16));
        assert!(core::can_poll_calm_interjection(0, false, false, false, false));
        assert!(!core::can_poll_calm_interjection(1, false, false, false, false));
        assert!(!core::can_poll_calm_interjection(0, false, false, true, false));
        assert!(core::within_radius_sq([0.0, 0.0, 0.0], [16.0, 0.0, 0.0], 16.0));
        assert!(!core::within_radius_sq([0.0, 0.0, 0.0], [16.5, 0.0, 0.0], 16.0));
        assert_eq!(core::clamp_influence_slot(-1, 4), 54);
        assert_eq!(core::clamp_influence_slot(98, 6), 100);
        assert_eq!(core::clamp_influence_slot(1, -5), 0);

        // 2. Entry #138 Rule 12 banned-slop & Rule 13 strict <= 190c cap on ALL 8 whispers!
        let banned = [
            "echo",
            "wound",
            "cold fracture",
            "cold shear",
            "hollow pull",
            "unbroken chain",
            "beyond the veil",
            "does not ask permission",
            "stillness",
            "resonance",
        ];
        for (idx, spec) in PLANETARY_WHISPERS.iter().enumerate() {
            assert!(
                spec.title.len() <= 190 && spec.title.is_ascii(),
                "whisper {idx} title exceeds <=190c or non-ASCII"
            );
            let t_low = spec.title.to_ascii_lowercase();
            for b in banned {
                assert!(!t_low.contains(b), "whisper {idx} title contains banned `{b}`: {}", spec.title);
            }
            for (label, txt) in [
                ("kreia_opening", spec.kreia_opening),
                ("response_wis", spec.response_wis),
                ("response_int", spec.response_int),
                ("response_light", spec.response_light),
                ("response_dark", spec.response_dark),
                ("response_silent", spec.response_silent),
                ("reply_wis", spec.reply_wis),
                ("reply_int", spec.reply_int),
                ("reply_light", spec.reply_light),
                ("reply_dark", spec.reply_dark),
                ("reply_silent", spec.reply_silent),
            ] {
                assert!(txt.is_ascii(), "whisper {idx} {label} non-ASCII");
                assert!(
                    txt.len() <= 190,
                    "whisper {idx} {label} exceeds Rule 13 <=190c cap ({} chars): {txt}",
                    txt.len()
                );
                if label.starts_with("reply_") {
                    let low = txt.to_ascii_lowercase();
                    for b in banned {
                        assert!(!low.contains(b), "whisper {idx} {label} contains banned `{b}`: {txt}");
                    }
                }
            }
        }
    }
}
