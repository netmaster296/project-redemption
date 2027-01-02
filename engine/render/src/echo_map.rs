//! Force Sight Echo Galaxy Map overlay, live Force Sight Resonance Flashpoints UI,
//! and OG 2004 Bink32-style Malachor V cinematic takeover.
//!
//! - [`EchoMapOverlay`] renders both the living **Force-Fire & Echo Wake** visualization and the
//!   live **Force Sight Resonance Flashpoints** (`tsl_sim::resonance_cascades::resonance_map_flashpoints`)
//!   directly over `3D_PlanetDisplay`:
//!   - **Dormant:** dim faint dashed slate-indigo ring around latent worlds before Force Sight is
//!     awakened (or on dormant fault-line targets).
//!   - **Sensed:** pulsing luminous gold/amethyst beacon when Force Sight is active (via Early
//!     Tank Golem `INT >= 16` `PR_TEL_GOLEM_FSIGHT` OR Visas/Kreia `PR_FORCE_SIGHT` / `SPELL_FORCE_SIGHT`).
//!   - **Active:** vivid ignited multi-ring beacon + shimmering animated quadratic-Bezier causal
//!     tether arc with directional pulses linking Telos / Citadel Orbital Ring <-> Nar Shaddaa /
//!     Onderon / Dxun / Dantooine / Korriban / Peragus, culminating in the apex `RES_PALINDROME`
//!     convergence over Telos.
//!   - **Tactical Tooltip:** crisp KOTOR II pure-ASCII detail panel showing node code, title,
//!     causal fault line, target planet/orbital ripple, and G0-T0 Shadow Network standing.
//! - [`MalachorEchoTakeover`] plays full-window 2.35:1 widescreen Cycles HIP Part 1 and Part 2
//!   cinematics via [`crate::movie::Gfx`] with synchronized 48 kHz stereo audio and **ZERO stamped
//!   captions** over rendered footage, with a clean procedural fallback when frames are absent.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use tsl_audio::mixer::Mixer;
use tsl_audio::system::VoiceId;
use tsl_render::overlay::Takeover;
use tsl_sim::disturbances::{
    EchoPolarity, GalaxyEchoState, MAL_STATE_DOMINION_DARK, MAL_STATE_MERCY_LIGHT,
    MAL_STATE_UNDIVIDED_WITNESS, PLANET_CITADEL, PLANET_DANTOOINE, PLANET_DXUN,
    PLANET_KORRIBAN, PLANET_M478, PLANET_MALACHOR_V, PLANET_NAR_SHADDAA, PLANET_ONDERON,
    PLANET_PERAGUS, PLANET_TELOS,
};
use tsl_sim::faction_bridge::{self, FactionId, GOTO_ASCENDANT_MIN};
use tsl_sim::resonance_cascades::{
    self, CausalFaultLine, EmbargoBrokerStance, ForceSightOrigin, ResonanceId,
    ResonanceMapFlashpoint, ResonanceStatus, Wave7RippleId,
};
use tsl_sim::script::Runner;

use crate::movie::Gfx;

/// A planet button's normalized anchor inside `3D_PlanetDisplay` (`0.0..=1.0`).
#[derive(Clone, Debug, PartialEq)]
pub struct EchoNode {
    pub planet: i32,
    pub u: f32,
    pub v: f32,
    pub intensity: f32,
    pub polarity: EchoPolarity,
    pub interactive: bool,
    pub flashpoint: bool,
    pub interference_sources: u8,
}

/// Live G0-T0 Shadow Network standing surfaced on the Echo Galaxy Map tooltip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GotoNetworkStatus {
    /// Pre-recruitment (`PR_GOTO_UNLOCKED == 0`): identity strictly hidden / spoiler-safe.
    Locked,
    /// Recruited (`PR_GOTO_UNLOCKED != 0`, `PR_REP_GOTO < GOTO_ASCENDANT_MIN`).
    Active { score: i8, directives_done: u32 },
    /// Ascendant (`PR_GOTO_UNLOCKED != 0`, `PR_REP_GOTO >= GOTO_ASCENDANT_MIN`).
    Ascendant { score: i8, directives_done: u32 },
}

impl GotoNetworkStatus {
    /// Pure-ASCII single-line status string fitting cleanly inside the compact tooltip (`<= 24` chars).
    pub fn hud_line(self) -> String {
        match self {
            Self::Locked => "SHADOW NET: LOCKED".to_string(),
            Self::Active { score, directives_done } => {
                format!("G0-T0: ACTIVE {:+} ({}/6)", score, directives_done)
            }
            Self::Ascendant { score, directives_done } => {
                let full = format!("G0-T0: ASCENDANT {:+} {}/6", score, directives_done);
                if full.len() <= 24 {
                    full
                } else {
                    format!("G0-T0: ASCENDANT {:+}", score)
                }
            }
        }
    }

    /// Bloom-safe accent color for the G0-T0 Shadow Network status row.
    pub fn hud_rgb(self) -> [u8; 3] {
        match self {
            Self::Locked => [146, 160, 184],
            Self::Active { .. } => [124, 224, 232],
            Self::Ascendant { .. } => [246, 206, 118],
        }
    }
}

/// A dormant Force Sight Resonance target ring (`status == ResonanceStatus::Dormant`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DormantResonanceNode {
    pub planet: i32,
    pub resonance: ResonanceId,
    pub fault_line: CausalFaultLine,
    /// True when the early campaign seed is already met and awaiting Force Sight perception.
    pub seed_waiting_on_sight: bool,
}

/// Live Force Sight Resonance Cascades snapshot populated from `tsl_sim::resonance_cascades`.
#[derive(Clone, Debug, PartialEq)]
pub struct ResonanceOverlayState {
    pub force_sight_origin: ForceSightOrigin,
    pub goto_status: GotoNetworkStatus,
    /// Live `Sensed` and `Active` flashpoints from `resonance_cascades::resonance_map_flashpoints`.
    pub flashpoints: Vec<ResonanceMapFlashpoint>,
    /// Dormant resonance targets from `resonance_cascades::evaluate_cascades` (rendered as dim rings).
    pub dormant: Vec<DormantResonanceNode>,
}

impl Default for ResonanceOverlayState {
    fn default() -> Self {
        Self {
            force_sight_origin: ForceSightOrigin::None,
            goto_status: GotoNetworkStatus::Locked,
            flashpoints: Vec::new(),
            dormant: Vec::new(),
        }
    }
}

impl ResonanceOverlayState {
    /// Captures live Force Sight Resonance Flashpoints directly from `tsl_sim::resonance_cascades`.
    pub fn from_runner(runner: &Runner) -> Self {
        let force_sight_origin = resonance_cascades::force_sight_origin(runner);
        let goto_open = faction_bridge::is_goto_unlocked(runner);
        let goto_score = faction_bridge::get_rep(runner, FactionId::GotoShadowNetwork);
        let directives_done = resonance_cascades::executed_directives_count(runner);
        let goto_status = if !goto_open {
            GotoNetworkStatus::Locked
        } else if goto_score >= GOTO_ASCENDANT_MIN {
            GotoNetworkStatus::Ascendant {
                score: goto_score,
                directives_done,
            }
        } else {
            GotoNetworkStatus::Active {
                score: goto_score,
                directives_done,
            }
        };

        // LIVE wiring directly into `tsl_sim::resonance_cascades::resonance_map_flashpoints`!
        let flashpoints = resonance_cascades::resonance_map_flashpoints(runner);

        // Deduplicated dormant rings for worlds without an already-lit Sensed/Active flashpoint.
        let evals = resonance_cascades::evaluate_cascades(runner);
        let mut dormant: Vec<DormantResonanceNode> = Vec::new();
        for ev in evals {
            if ev.status != ResonanceStatus::Dormant {
                continue;
            }
            let target = ev.def.target_planet;
            let cluster = planet_cluster(target);
            if flashpoints.iter().any(|fp| planet_cluster(fp.planet) == cluster) {
                continue;
            }
            if let Some(existing) = dormant
                .iter_mut()
                .find(|d| planet_cluster(d.planet) == cluster)
            {
                if ev.blocked_by_force_sight && !existing.seed_waiting_on_sight {
                    existing.planet = target;
                    existing.resonance = ev.def.id;
                    existing.fault_line = ev.def.fault_line;
                    existing.seed_waiting_on_sight = true;
                }
            } else {
                dormant.push(DormantResonanceNode {
                    planet: target,
                    resonance: ev.def.id,
                    fault_line: ev.def.fault_line,
                    seed_waiting_on_sight: ev.blocked_by_force_sight,
                });
            }
        }

        Self {
            force_sight_origin,
            goto_status,
            flashpoints,
            dormant,
        }
    }

    pub fn has_any_nodes(&self) -> bool {
        !self.flashpoints.is_empty() || !self.dormant.is_empty()
    }

    pub fn active_count(&self) -> usize {
        self.flashpoints
            .iter()
            .filter(|fp| fp.status == ResonanceStatus::Active)
            .count()
    }

    pub fn sensed_count(&self) -> usize {
        self.flashpoints
            .iter()
            .filter(|fp| fp.status == ResonanceStatus::Sensed)
            .count()
    }

    pub fn palindrome_active(&self) -> bool {
        self.flashpoints.iter().any(|fp| {
            fp.resonance == ResonanceId::ShadowHandOverTelos
                && fp.status == ResonanceStatus::Active
        })
    }
}

/// Pure-ASCII KOTOR II tactical tooltip card rendered in the open bottom-right quadrant of
/// `3D_PlanetDisplay` (`<= 24` chars per line, zero dev-ID leaks, zero pre-recruitment spoilers).
#[derive(Clone, Debug, PartialEq)]
pub struct ResonanceTooltipCard {
    pub header: String,
    pub title_lines: Vec<String>,
    pub source_line: String,
    pub route_line: String,
    pub ripple_line: String,
    pub goto_line: String,
    pub accent_rgb: [f32; 3],
    pub goto_rgb: [u8; 3],
}

/// Retail KOTOR II `galaxymap_p.gui` normalized planet centers inside `3D_PlanetDisplay` (`532x214`).
pub fn canonical_planet_uv(planet: i32) -> Option<(f32, f32)> {
    match planet {
        PLANET_DANTOOINE => Some((0.6598, 0.0748)),
        PLANET_DXUN => Some((0.5508, 0.5841)),
        PLANET_KORRIBAN => Some((0.8477, 0.3131)),
        PLANET_M478 => Some((0.8308, 0.1075)),
        PLANET_MALACHOR_V => Some((0.2707, 0.2710)),
        PLANET_NAR_SHADDAA => Some((0.6617, 0.8271)),
        PLANET_ONDERON => Some((0.5883, 0.5467)),
        PLANET_PERAGUS => Some((0.1805, 0.7664)),
        PLANET_TELOS | PLANET_CITADEL => Some((0.3515, 0.6916)),
        _ => None,
    }
}

fn planet_cluster(planet: i32) -> i32 {
    if planet == PLANET_CITADEL {
        PLANET_TELOS
    } else {
        planet
    }
}

fn planet_short_name(planet: i32) -> &'static str {
    match planet {
        PLANET_DANTOOINE => "DANTOOINE",
        PLANET_DXUN => "DXUN",
        PLANET_KORRIBAN => "KORRIBAN",
        PLANET_M478 => "M4-78",
        PLANET_MALACHOR_V => "MALACHOR V",
        PLANET_NAR_SHADDAA => "NAR SHADDAA",
        PLANET_ONDERON => "ONDERON",
        PLANET_PERAGUS => "PERAGUS",
        PLANET_TELOS => "TELOS",
        PLANET_CITADEL => "CITADEL",
        _ => "OUTER RIM",
    }
}

fn fault_line_short(fl: CausalFaultLine) -> &'static str {
    match fl {
        CausalFaultLine::SyndicateFaultLine => "SRC: SYNDICATE FAULT",
        CausalFaultLine::EcologicalPrecedent => "SRC: ECOLOGICAL COURT",
        CausalFaultLine::MachineEcho => "SRC: MACHINE ECHO",
        CausalFaultLine::DisplacedTide => "SRC: DISPLACED TIDE",
        CausalFaultLine::IzizResonance => "SRC: IZIZ RESONANCE",
    }
}

fn resonance_header_label(
    id: ResonanceId,
    fault_line: CausalFaultLine,
    status: ResonanceStatus,
    spoiler_guarded: bool,
) -> &'static str {
    if id == ResonanceId::ShadowHandOverTelos && status == ResonanceStatus::Active {
        return "[APEX] TELOS PALINDROME";
    }
    if spoiler_guarded {
        return "[SENSED] COVERT THREAD";
    }
    match status {
        ResonanceStatus::Active => match fault_line {
            CausalFaultLine::SyndicateFaultLine => "[ACTIVE] SYNDICATE ECHO",
            CausalFaultLine::EcologicalPrecedent => "[ACTIVE] TELOS VERDICT",
            CausalFaultLine::MachineEcho => "[ACTIVE] MACHINE ECHO",
            CausalFaultLine::DisplacedTide => "[ACTIVE] REFUGEE TIDE",
            CausalFaultLine::IzizResonance => "[ACTIVE] IZIZ LEDGER",
        },
        ResonanceStatus::Sensed => {
            if id == ResonanceId::ShadowHandOverTelos {
                "[SENSED] PALINDROME"
            } else {
                match fault_line {
                    CausalFaultLine::SyndicateFaultLine => "[SENSED] SYNDICATE ECHO",
                    CausalFaultLine::EcologicalPrecedent => "[SENSED] TELOS VERDICT",
                    CausalFaultLine::MachineEcho => "[SENSED] MACHINE ECHO",
                    CausalFaultLine::DisplacedTide => "[SENSED] REFUGEE TIDE",
                    CausalFaultLine::IzizResonance => "[SENSED] IZIZ LEDGER",
                }
            }
        }
        ResonanceStatus::Dormant => "[DORMANT] LATENT ECHO",
    }
}

fn resonance_route_line(origin: i32, target: i32, id: ResonanceId) -> String {
    if id == ResonanceId::ShadowHandOverTelos {
        return "PERAGUS -> TELOS APEX".to_string();
    }
    if planet_cluster(origin) == planet_cluster(target) && planet_cluster(target) == PLANET_TELOS {
        return "TELOS -> CITADEL RING".to_string();
    }
    let o = planet_short_name(origin);
    let t = if target == PLANET_CITADEL && o.len() <= 5 {
        "CITADEL RING"
    } else {
        planet_short_name(target)
    };
    format!("{o} -> {t}")
}

fn wave7_ripple_card_lines(
    id: Wave7RippleId,
    stance: Option<EmbargoBrokerStance>,
) -> (&'static str, &'static str, &'static str) {
    match id {
        Wave7RippleId::TsfEmbargoNarShaddaa => match stance {
            Some(EmbargoBrokerStance::SmugglerCover) => (
                "[ACTIVE] EMBARGO COVER",
                "SRC: CITADEL TSF BAN",
                "RIPPLE: SMUGGLER COVER",
            ),
            Some(EmbargoBrokerStance::SurchargeAndHunters) | None => (
                "[ACTIVE] HUTT EMBARGO",
                "SRC: CITADEL TSF BAN",
                "RIPPLE: BOUNTY SURCHARGE",
            ),
        },
        Wave7RippleId::TsfEmbargoOnderon => (
            "[ACTIVE] IZIZ CUSTOMS",
            "SRC: CITADEL TSF BAN",
            "RIPPLE: PORT LOCKDOWN",
        ),
        Wave7RippleId::SeveredThreadsDantooine => (
            "[ACTIVE] KHOONDA FALLOUT",
            "SRC: SEVERED CONTACTS",
            "RIPPLE: MILITIA LOCKDOWN",
        ),
        Wave7RippleId::SeveredThreadsKorriban => (
            "[ACTIVE] VALLEY ALERT",
            "SRC: SEVERED CONTACTS",
            "RIPPLE: SITH TELEMETRY",
        ),
        Wave7RippleId::OpposeForceCascadeReflection => (
            "[ACTIVE] FORCE REFUSAL",
            "SRC: MATERIAL LEDGER",
            "RIPPLE: COLD AUDIT",
        ),
    }
}

fn resonance_ripple_line(
    id: ResonanceId,
    status: ResonanceStatus,
    requires_goto: bool,
    goto_unlocked: bool,
) -> &'static str {
    if status == ResonanceStatus::Sensed && requires_goto && !goto_unlocked {
        return "GATE: SHADOW BROKER";
    }
    match (id, status) {
        (ResonanceId::TelosExchangeConduit, ResonanceStatus::Active) => "RIPPLE: DOCK HANDLER",
        (ResonanceId::TelosExchangeConduit, _) => "SENSE: SYNDICATE TRACE",
        (ResonanceId::ExchangeBloodFeud, ResonanceStatus::Active) => "RIPPLE: HUNTER AMBUSH",
        (ResonanceId::ExchangeBloodFeud, _) => "SENSE: DOCK THREAT",
        (ResonanceId::TsfIntelCorridor, ResonanceStatus::Active) => "RIPPLE: GRENN DOSSIER",
        (ResonanceId::TsfIntelCorridor, _) => "SENSE: CARGO INTERCEPT",
        (ResonanceId::LandCourtShockwave, ResonanceStatus::Active) => "RIPPLE: ORBITAL DEF GRID",
        (ResonanceId::LandCourtShockwave, _) => "SENSE: RING CONDUITS",
        (ResonanceId::VoggaFuelLifeline, ResonanceStatus::Active) => "RIPPLE: REACTOR FUEL",
        (ResonanceId::VoggaFuelLifeline, _) => "SENSE: FUEL CORRIDOR",
        (ResonanceId::RefugeeSerrocoAccord, ResonanceStatus::Active) => "RIPPLE: CITADEL MILITIA",
        (ResonanceId::RefugeeSerrocoAccord, _) => "GATE: G0-T0 MANIFEST",
        (ResonanceId::ShadowExchangeLeverage, ResonanceStatus::Active) => "RIPPLE: ORBITAL MINES",
        (ResonanceId::ShadowExchangeLeverage, _) => "GATE: G0-T0 LEVERAGE",
        (ResonanceId::HuttCartelBlockadeBreakers, ResonanceStatus::Active) => "RIPPLE: CARTEL FLAK",
        (ResonanceId::HuttCartelBlockadeBreakers, _) => "GATE: G0-T0 BROKERAGE",
        (ResonanceId::OnderonFleetAlignment, ResonanceStatus::Active) => "RIPPLE: IZIZ CRUISERS",
        (ResonanceId::OnderonFleetAlignment, _) => "GATE: G0-T0 RELAYS",
        (ResonanceId::MandalorianVanguardPact, ResonanceStatus::Active) => "RIPPLE: CLAN BREACHERS",
        (ResonanceId::MandalorianVanguardPact, _) => "SENSE: DXUN WAR-OATH",
        (ResonanceId::RepublicKhoondaBastion, ResonanceStatus::Active) => "RIPPLE: FLEET RELAY SYNC",
        (ResonanceId::RepublicKhoondaBastion, _) => "GATE: G0-T0 HOLONET",
        (ResonanceId::ShadowHandOverTelos, ResonanceStatus::Active) => "RIPPLE: RAVAGER SABOTAGE",
        (ResonanceId::ShadowHandOverTelos, _) => "NEED: G0-T0 +35 & 3 ACT",
    }
}

fn wrap_ascii_upper(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for raw_word in text.split_whitespace() {
        let word: String = raw_word
            .bytes()
            .filter(|b| *b >= 0x20 && *b <= 0x7E)
            .map(|b| (b as char).to_ascii_uppercase())
            .collect();
        if word.is_empty() {
            continue;
        }
        if cur.is_empty() {
            if word.len() <= max_chars {
                cur = word;
            } else {
                cur = word[..max_chars].to_string();
            }
        } else if cur.len() + 1 + word.len() <= max_chars {
            cur.push(' ');
            cur.push_str(&word);
        } else {
            lines.push(cur);
            if lines.len() >= max_lines {
                return lines;
            }
            cur = if word.len() <= max_chars {
                word
            } else {
                word[..max_chars].to_string()
            };
        }
    }
    if !cur.is_empty() && lines.len() < max_lines {
        lines.push(cur);
    }
    lines
}

/// Clickable top-left Force Sight toggle pill rectangle inside `3D_PlanetDisplay` (`x, y, w, h`).
pub const FORCE_SIGHT_PILL_ON: (i32, i32, i32, i32) = (6, 5, 258, 26);
pub const FORCE_SIGHT_PILL_OFF: (i32, i32, i32, i32) = (6, 5, 168, 16);

/// Live Force Sight Echo overlay state attached to `3D_PlanetDisplay` in [`crate::gui_scene::LiveViews`].
#[derive(Clone, Debug)]
pub struct EchoMapOverlay {
    /// Control address of `3D_PlanetDisplay` in `MemWorld`.
    pub label: u32,
    /// Toggle switch: `true` renders full Force Sight Echo fires/ripples & Resonance Flashpoints;
    /// `false` shows vanilla 3D starfield with only subtle Dormant rings & clickable toggle pill.
    pub active: bool,
    /// True once the Exile possesses Force Sight (Early Tank Golem `INT >= 16` OR Visas/Kreia).
    pub force_sight_owned: bool,
    pub state: GalaxyEchoState,
    pub selected_planet: i32,
    pub nodes: Vec<EchoNode>,
    /// Live Force Sight Resonance Cascades flashpoints, dormant rings, and G0-T0 standing.
    pub resonance: ResonanceOverlayState,
}

impl EchoMapOverlay {
    fn node_pos(&self, planet: i32, wf: f32, hf: f32) -> Option<(f32, f32)> {
        self.nodes
            .iter()
            .find(|n| n.planet == planet)
            .map(|n| (n.u * wf, n.v * hf))
    }

    fn planet_pos(&self, planet: i32, wf: f32, hf: f32) -> Option<(f32, f32)> {
        self.node_pos(planet, wf, hf)
            .or_else(|| {
                let cluster = planet_cluster(planet);
                self.nodes
                    .iter()
                    .find(|n| planet_cluster(n.planet) == cluster)
                    .map(|n| (n.u * wf, n.v * hf))
            })
            .or_else(|| canonical_planet_uv(planet).map(|(u, v)| (u * wf, v * hf)))
    }

    /// Selects the highest-priority resonance node (preferring `selected_planet`) and formats the
    /// pure-ASCII KOTOR II tactical tooltip card (`<= 24` chars/line).
    pub fn build_resonance_tooltip(&self) -> Option<ResonanceTooltipCard> {
        if !self.resonance.has_any_nodes() {
            return None;
        }
        let goto_unlocked = !matches!(self.resonance.goto_status, GotoNetworkStatus::Locked);
        let goto_line = self.resonance.goto_status.hud_line();
        let goto_rgb = self.resonance.goto_status.hud_rgb();

        if self.active && !self.resonance.flashpoints.is_empty() {
            let sel_cluster = planet_cluster(self.selected_planet);
            let fp_rank = |fp: &ResonanceMapFlashpoint| -> (u8, u8, u8, i32, std::cmp::Reverse<ResonanceId>) {
                let target_match = u8::from(planet_cluster(fp.planet) == sel_cluster);
                let status_score = match fp.status {
                    ResonanceStatus::Active => 2,
                    ResonanceStatus::Sensed => 1,
                    ResonanceStatus::Dormant => 0,
                };
                let apex_bonus = u8::from(
                    fp.resonance == ResonanceId::ShadowHandOverTelos
                        && fp.status == ResonanceStatus::Active,
                );
                let int_score = (fp.intensity * 100.0) as i32;
                (
                    apex_bonus,
                    target_match,
                    status_score,
                    int_score,
                    std::cmp::Reverse(fp.resonance),
                )
            };

            let picked = self
                .resonance
                .flashpoints
                .iter()
                .filter(|fp| {
                    planet_cluster(fp.planet) == sel_cluster
                        || planet_cluster(fp.origin_planet) == sel_cluster
                })
                .max_by_key(|fp| fp_rank(fp))
                .or_else(|| self.resonance.flashpoints.iter().max_by_key(|fp| fp_rank(fp)))?;

            let spoiler_guarded = picked.wave7_ripple.is_none()
                && picked.status == ResonanceStatus::Sensed
                && picked.requires_goto
                && !goto_unlocked;
            let (header, source_line, ripple_line) =
                if let Some((w7_id, w7_stance)) = picked.wave7_ripple {
                    let (hdr, src, rip) = wave7_ripple_card_lines(w7_id, w7_stance);
                    (hdr.to_string(), src.to_string(), rip.to_string())
                } else {
                    (
                        resonance_header_label(
                            picked.resonance,
                            picked.fault_line,
                            picked.status,
                            spoiler_guarded,
                        )
                        .to_string(),
                        fault_line_short(picked.fault_line).to_string(),
                        resonance_ripple_line(
                            picked.resonance,
                            picked.status,
                            picked.requires_goto,
                            goto_unlocked,
                        )
                        .to_string(),
                    )
                };

            let title_lines = wrap_ascii_upper(picked.label, 24, 2);
            let route_line =
                resonance_route_line(picked.origin_planet, picked.planet, picked.resonance);
            let accent_rgb = match picked.status {
                ResonanceStatus::Active
                    if picked.wave7_ripple.is_none()
                        && picked.resonance == ResonanceId::ShadowHandOverTelos =>
                {
                    [0.92, 0.72, 0.34]
                }
                ResonanceStatus::Active => resonance_active_rgb(picked.polarity),
                ResonanceStatus::Sensed => [0.96, 0.78, 0.34],
                ResonanceStatus::Dormant => [0.46, 0.58, 0.80],
            };

            return Some(ResonanceTooltipCard {
                header,
                title_lines,
                source_line,
                route_line,
                ripple_line,
                goto_line,
                accent_rgb,
                goto_rgb,
            });
        }

        // Pre-Force-Sight / Dormant baseline card (strictly spoiler-free).
        if !self.resonance.dormant.is_empty() {
            let sel_cluster = planet_cluster(self.selected_planet);
            let dormant = self
                .resonance
                .dormant
                .iter()
                .find(|d| planet_cluster(d.planet) == sel_cluster)
                .or_else(|| {
                    self.resonance
                        .dormant
                        .iter()
                        .find(|d| d.seed_waiting_on_sight)
                })
                .unwrap_or(&self.resonance.dormant[0]);
            let seeded_count = self
                .resonance
                .dormant
                .iter()
                .filter(|d| d.seed_waiting_on_sight)
                .count();
            let title_lines = if !self.force_sight_owned {
                vec![
                    "FORCE SIGHT REQUIRED".to_string(),
                    "DORMANT ECHO THREADS".to_string(),
                ]
            } else {
                vec![
                    "FORCE SIGHT PAUSED".to_string(),
                    "PRESS [F] TO AWAKEN".to_string(),
                ]
            };
            let source_line = if seeded_count > 0 {
                format!("LATENT SEEDS: {}", seeded_count)
            } else {
                fault_line_short(dormant.fault_line).to_string()
            };
            let route_line = format!("SECTOR: {}", planet_short_name(dormant.planet));
            let ripple_line = if !self.force_sight_owned {
                "STATUS: UNAWAKENED".to_string()
            } else {
                "STATUS: VIEW TOGGLED OFF".to_string()
            };

            let dormant_footer = if !self.force_sight_owned && !goto_unlocked {
                "ECHOES: UNCHARTED".to_string()
            } else {
                goto_line
            };

            return Some(ResonanceTooltipCard {
                header: "[DORMANT] LATENT ECHO".to_string(),
                title_lines,
                source_line,
                route_line,
                ripple_line,
                goto_line: dormant_footer,
                accent_rgb: [0.44, 0.58, 0.80],
                goto_rgb,
            });
        }

        None
    }

    fn composite_dormant_rings(&self, rgba: &mut [u8], w: usize, h: usize, time: f32) {
        let wf = w as f32;
        let hf = h as f32;
        let sc = (wf / 532.0).clamp(0.75, 2.0);
        for (idx, d) in self.resonance.dormant.iter().enumerate() {
            let Some((cx, cy)) = self.planet_pos(d.planet, wf, hf) else {
                continue;
            };
            let breathe = 0.88 + 0.12 * (time * 1.4 + idx as f32 * 0.9).sin();
            let radius = (if d.seed_waiting_on_sight { 14.2 } else { 12.6 }) * sc;
            let alpha = if d.seed_waiting_on_sight {
                0.36 * breathe
            } else {
                0.24 * breathe
            };
            let rgb = if d.seed_waiting_on_sight {
                [0.52, 0.62, 0.86]
            } else {
                [0.38, 0.50, 0.72]
            };
            draw_dashed_ring(
                rgba,
                w,
                h,
                cx,
                cy,
                radius,
                1.15 * sc,
                10,
                time * 0.18 + idx as f32 * 0.5,
                rgb,
                alpha,
            );
            // Four crisp 2px cardinal compass ticks for diegetic astrogation polish.
            let tick = 2.4 * sc;
            for (dx, dy) in [(1.0_f32, 0.0_f32), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                draw_segment(
                    rgba,
                    w,
                    h,
                    (cx + dx * (radius - 1.0), cy + dy * (radius - 1.0)),
                    (cx + dx * (radius + tick), cy + dy * (radius + tick)),
                    rgb,
                    alpha * 0.92,
                );
            }
        }
    }

    fn composite_resonance_flashpoints(&self, rgba: &mut [u8], w: usize, h: usize, time: f32) {
        if !self.resonance.has_any_nodes() {
            return;
        }
        let wf = w as f32;
        let hf = h as f32;
        let sc = (wf / 532.0).clamp(0.75, 2.0);

        // 1. Subtle Dormant rings on worlds whose cascades have not yet ignited/sensed.
        self.composite_dormant_rings(rgba, w, h, time);

        // 2. Count parallel arcs per unordered planet-cluster pair so multiple Nar Shaddaa <-> Citadel
        //    arcs fan out into a clean braided chord instead of stacking identically.
        let mut pair_totals: BTreeMap<(i32, i32), usize> = BTreeMap::new();
        for fp in &self.resonance.flashpoints {
            let a = planet_cluster(fp.origin_planet);
            let b = planet_cluster(fp.planet);
            if a != b {
                let key = if a < b { (a, b) } else { (b, a) };
                *pair_totals.entry(key).or_insert(0) += 1;
            }
        }
        let mut pair_seen: BTreeMap<(i32, i32), usize> = BTreeMap::new();

        // 3. Draw Sensed preview threads FIRST, then vivid Active shimmering causal tether arcs on top.
        for pass_active in [false, true] {
            for (idx, fp) in self.resonance.flashpoints.iter().enumerate() {
                let is_active = fp.status == ResonanceStatus::Active;
                if is_active != pass_active {
                    continue;
                }
                let Some(p0) = self.planet_pos(fp.origin_planet, wf, hf) else {
                    continue;
                };
                let Some(p1) = self.planet_pos(fp.planet, wf, hf) else {
                    continue;
                };
                let seed = idx as f32 * 1.13 + fp.resonance.bit_index() as f32 * 0.47;
                let dist = (p1.0 - p0.0).hypot(p1.1 - p0.1);

                if dist < 10.0 * sc {
                    // Co-located Telos <-> Citadel Orbital Ring! Render tilted luminous orbital ring.
                    let ring_rgb = if is_active {
                        resonance_active_rgb(fp.polarity)
                    } else {
                        [0.95, 0.78, 0.36]
                    };
                    draw_tilted_orbital_ring(
                        rgba,
                        w,
                        h,
                        p1.0,
                        p1.1,
                        23.5 * sc,
                        10.0 * sc,
                        -0.38,
                        ring_rgb,
                        if is_active { 0.68 } else { 0.38 },
                        time,
                        seed,
                        if is_active { 2 } else { 1 },
                    );
                } else {
                    let a = planet_cluster(fp.origin_planet);
                    let b = planet_cluster(fp.planet);
                    let key = if a < b { (a, b) } else { (b, a) };
                    let total = *pair_totals.get(&key).unwrap_or(&1);
                    let lane = *pair_seen.entry(key).or_insert(0);
                    *pair_seen.get_mut(&key).unwrap() += 1;

                    let lane_offset = lane as f32 - (total.saturating_sub(1) as f32) * 0.5;
                    let base_sign = if fp.origin_planet <= fp.planet { -1.0_f32 } else { 1.0_f32 };
                    let base_arch = (dist * 0.21).clamp(16.0 * sc, 42.0 * sc) * base_sign;
                    let arch = base_arch + lane_offset * 14.0 * sc;

                    let arc_rgb = if fp.resonance == ResonanceId::ShadowHandOverTelos && is_active {
                        [0.90, 0.62, 1.00]
                    } else if is_active {
                        resonance_active_rgb(fp.polarity)
                    } else {
                        [0.96, 0.78, 0.36]
                    };

                    draw_causal_tether_arc(
                        rgba,
                        w,
                        h,
                        p0,
                        p1,
                        arch,
                        arc_rgb,
                        time,
                        seed,
                        is_active,
                        sc,
                    );
                }
            }
        }

        // 4. Draw Sensed (pulsing gold/amethyst) and Active (vivid ignited) planetary beacons.
        let mut lit_clusters: BTreeMap<i32, (ResonanceStatus, EchoPolarity, f32, bool)> =
            BTreeMap::new();
        for fp in &self.resonance.flashpoints {
            let cluster = planet_cluster(fp.planet);
            let is_pal = fp.resonance == ResonanceId::ShadowHandOverTelos;
            let entry = lit_clusters.entry(cluster).or_insert((
                fp.status,
                fp.polarity,
                fp.intensity,
                is_pal && fp.status == ResonanceStatus::Active,
            ));
            if fp.status == ResonanceStatus::Active && entry.0 != ResonanceStatus::Active {
                entry.0 = ResonanceStatus::Active;
                entry.1 = fp.polarity;
                entry.2 = fp.intensity;
            } else if fp.intensity > entry.2 {
                entry.2 = fp.intensity;
                if fp.status == entry.0 {
                    entry.1 = fp.polarity;
                }
            }
            if is_pal && fp.status == ResonanceStatus::Active {
                entry.3 = true;
            }
        }

        for (&cluster, &(status, polarity, intensity, is_palindrome_apex)) in &lit_clusters {
            let Some((cx, cy)) = self.planet_pos(cluster, wf, hf) else {
                continue;
            };
            let phase = cluster as f32 * 0.91;
            let pulse = 0.5 + 0.5 * (time * 3.2 + phase).sin();
            match status {
                ResonanceStatus::Sensed => {
                    // Pulsing luminous solar-gold core + outer sovereign-amethyst Force Sight ring + diamond reticle.
                    let gold = [1.00, 0.78, 0.22];
                    let amethyst = [0.74, 0.38, 0.96];
                    draw_radial_halo(
                        rgba,
                        w,
                        h,
                        cx,
                        cy,
                        (15.0 + 3.2 * pulse) * sc,
                        gold,
                        (0.38 + 0.18 * pulse).min(0.60),
                    );
                    draw_thin_ring(
                        rgba,
                        w,
                        h,
                        cx,
                        cy,
                        (14.6 + 2.8 * pulse) * sc,
                        1.30 * sc,
                        amethyst,
                        0.48 + 0.22 * pulse,
                    );
                    draw_diamond_beacon(
                        rgba,
                        w,
                        h,
                        cx,
                        cy,
                        (10.2 + 1.6 * pulse) * sc,
                        1.25 * sc,
                        gold,
                        0.60 + 0.16 * pulse,
                    );
                }
                ResonanceStatus::Active => {
                    let active_rgb = resonance_active_rgb(polarity);
                    let gold_hot = [
                        (active_rgb[0] * 0.60 + 0.40).min(1.0),
                        (active_rgb[1] * 0.60 + 0.36).min(1.0),
                        (active_rgb[2] * 0.60 + 0.24).min(1.0),
                    ];
                    let halo_r = (17.0 + intensity * 4.5 + 2.2 * pulse) * sc;
                    draw_radial_halo(rgba, w, h, cx, cy, halo_r, active_rgb, 0.38);
                    draw_thin_ring(
                        rgba,
                        w,
                        h,
                        cx,
                        cy,
                        (13.2 + 1.0 * pulse) * sc,
                        1.25 * sc,
                        gold_hot,
                        0.66,
                    );
                    draw_thin_ring(
                        rgba,
                        w,
                        h,
                        cx,
                        cy,
                        (18.2 + 2.0 * pulse) * sc,
                        1.10 * sc,
                        active_rgb,
                        0.48,
                    );
                    draw_diamond_beacon(
                        rgba,
                        w,
                        h,
                        cx,
                        cy,
                        (11.4 + 1.0 * pulse) * sc,
                        1.15 * sc,
                        gold_hot,
                        0.68,
                    );
                    draw_star_flare(rgba, w, h, cx, cy, (17.5 + 3.5 * pulse) * sc, gold_hot, 0.48);

                    if is_palindrome_apex {
                        draw_palindrome_convergence(rgba, w, h, cx, cy, sc, time);
                    }
                }
                ResonanceStatus::Dormant => {}
            }
        }

        // If ShadowHandOverTelos is Sensed (awaiting Ascendant G0-T0 +35), render a faint
        // dotted pre-convergence crown around Telos to telegraph the coming Palindrome.
        if !self.resonance.palindrome_active()
            && self.resonance.flashpoints.iter().any(|fp| {
                fp.resonance == ResonanceId::ShadowHandOverTelos
                    && fp.status == ResonanceStatus::Sensed
            })
            && let Some((tx, ty)) = self.planet_pos(PLANET_TELOS, wf, hf)
        {
            draw_dashed_ring(
                rgba,
                w,
                h,
                tx,
                ty,
                25.0 * sc,
                1.25 * sc,
                16,
                -time * 0.45,
                [0.92, 0.72, 0.44],
                0.42,
            );
        }
    }

    fn composite_resonance_tooltip(&self, rgba: &mut [u8], w: usize, h: usize) {
        let Some(card) = self.build_resonance_tooltip() else {
            return;
        };
        if w < 220 || h < 120 {
            return;
        }
        let text_scale = if w >= 1064 && h >= 428 { 2usize } else { 1usize };
        let char_w = 6 * text_scale;
        let line_h = 10 * text_scale;
        let pad_x = 5 * text_scale;
        let pad_y = 4 * text_scale;

        let max_cols = 24usize;
        let box_w = (max_cols * char_w + pad_x * 2).min(w.saturating_sub(8));
        let title_rows = card.title_lines.len().clamp(1, 2);
        // Header + title(1..2) + source + route + ripple + divider(4) + goto
        let total_rows = 1 + title_rows + 4;
        let divider_h = 4 * text_scale;
        let box_h = (pad_y * 2 + total_rows * line_h + divider_h + 2 * text_scale)
            .min(h.saturating_sub(8));

        let x0 = w.saturating_sub(box_w + 4 * text_scale);
        let y0 = h.saturating_sub(box_h + 4 * text_scale);

        // Dark slate-indigo KOTOR II tactical panel backdrop + luminous top bar + border + corners.
        fill_rect_blend(rgba, w, h, x0, y0, box_w, box_h, [8, 12, 24], 0.86);
        // Subtle header band tint
        let hdr_h = line_h + 3 * text_scale;
        fill_rect_blend(rgba, w, h, x0 + 1, y0 + 1, box_w.saturating_sub(2), hdr_h, [18, 22, 42], 0.72);
        draw_rect_border(rgba, w, h, x0, y0, box_w, box_h, card.accent_rgb, 0.70);
        // Top luminous accent strip (2px)
        for dy in 0..(2 * text_scale) {
            for x in (x0 + 1)..(x0 + box_w.saturating_sub(1)) {
                add_pixel(rgba, w, h, x as i32, (y0 + 1 + dy) as i32, card.accent_rgb, 0.58);
            }
        }
        // Crisp KOTOR II corner bracket ticks
        let tick = (4 * text_scale) as i32;
        let x1 = (x0 + box_w - 1) as i32;
        let y1 = (y0 + box_h - 1) as i32;
        for d in 0..tick {
            add_pixel(rgba, w, h, x0 as i32 + d, y0 as i32, [0.96, 0.94, 0.86], 0.74);
            add_pixel(rgba, w, h, x0 as i32, y0 as i32 + d, [0.96, 0.94, 0.86], 0.74);
            add_pixel(rgba, w, h, x1 - d, y0 as i32, [0.96, 0.94, 0.86], 0.74);
            add_pixel(rgba, w, h, x1, y0 as i32 + d, [0.96, 0.94, 0.86], 0.74);
            add_pixel(rgba, w, h, x0 as i32 + d, y1, [0.96, 0.94, 0.86], 0.74);
            add_pixel(rgba, w, h, x0 as i32, y1 - d, [0.96, 0.94, 0.86], 0.74);
            add_pixel(rgba, w, h, x1 - d, y1, [0.96, 0.94, 0.86], 0.74);
            add_pixel(rgba, w, h, x1, y1 - d, [0.96, 0.94, 0.86], 0.74);
        }

        let tx = x0 + pad_x;
        let mut ty = y0 + pad_y;
        let hdr_rgb = [
            ((card.accent_rgb[0] * 0.65 + 0.35) * 255.0).min(255.0) as u8,
            ((card.accent_rgb[1] * 0.65 + 0.35) * 255.0).min(255.0) as u8,
            ((card.accent_rgb[2] * 0.65 + 0.35) * 255.0).min(255.0) as u8,
        ];
        draw_text_5x7_scaled(rgba, w, h, tx, ty, &card.header, hdr_rgb, text_scale);
        ty += line_h + 2 * text_scale;

        for line in &card.title_lines {
            draw_text_5x7_scaled(rgba, w, h, tx, ty, line, [244, 240, 224], text_scale);
            ty += line_h;
        }
        draw_text_5x7_scaled(rgba, w, h, tx, ty, &card.source_line, [158, 214, 238], text_scale);
        ty += line_h;
        draw_text_5x7_scaled(rgba, w, h, tx, ty, &card.route_line, [246, 214, 128], text_scale);
        ty += line_h;
        draw_text_5x7_scaled(rgba, w, h, tx, ty, &card.ripple_line, [202, 212, 230], text_scale);
        ty += line_h;

        // Divider hairline above G0-T0 Shadow Network status row
        let div_y = (ty + text_scale) as i32;
        for x in (x0 + pad_x)..(x0 + box_w.saturating_sub(pad_x)) {
            add_pixel(rgba, w, h, x as i32, div_y, card.accent_rgb, 0.42);
        }
        ty += divider_h;

        draw_text_5x7_scaled(rgba, w, h, tx, ty, &card.goto_line, card.goto_rgb, text_scale);
    }

    /// Composites the animated **Force-Fire & Ripple-Wake** Echo visualization plus live
    /// **Force Sight Resonance Flashpoints** (`Dormant`, `Sensed`, `Active`, `RES_PALINDROME`)
    /// directly onto `3D_PlanetDisplay`'s RGBA frame (`width * height * 4`, top row first).
    pub fn composite(&self, rgba: &mut [u8], width: u32, height: u32, time: f32) {
        let (w, h) = (width as usize, height as usize);
        if w == 0 || h == 0 || rgba.len() < w * h * 4 {
            return;
        }
        let wf = w as f32;
        let hf = h as f32;
        let max_r = wf.hypot(hf) * 0.72;

        // When Force Sight is OFF or not yet awakened, keep the vanilla 3D starfield center
        // pristine while rendering only subtle Dormant rings + compact top-left pill / status card.
        if !self.active {
            if !self.resonance.dormant.is_empty() {
                self.composite_dormant_rings(rgba, w, h, time);
                self.composite_resonance_tooltip(rgba, w, h);
            }
            let (px, py, pw, ph) = FORCE_SIGHT_PILL_OFF;
            let (pxu, pyu) = (px.max(0) as usize, py.max(0) as usize);
            let box_w = (pw as usize).min(w.saturating_sub(10));
            if self.force_sight_owned {
                fill_rect_blend(rgba, w, h, pxu, pyu, box_w, ph as usize, [10, 16, 28], 0.72);
                draw_rect_border(rgba, w, h, pxu, pyu, box_w, ph as usize, [0.36, 0.70, 0.92], 0.60);
                draw_text_5x7(rgba, w, h, pxu + 6, pyu + 5, "[F] FORCE SIGHT: OFF", [168, 212, 240]);
            } else if !self.resonance.dormant.is_empty() {
                fill_rect_blend(rgba, w, h, pxu, pyu, box_w, ph as usize, [10, 14, 26], 0.74);
                draw_rect_border(rgba, w, h, pxu, pyu, box_w, ph as usize, [0.42, 0.56, 0.78], 0.52);
                draw_text_5x7(rgba, w, h, pxu + 6, pyu + 5, "FORCE SIGHT: DORMANT", [158, 178, 210]);
            }
            return;
        }

        // Collect all active Echo Origins (Malachor V + every completed main-story world!).
        // EVERY completed world generates live expanding echoes; the currently selected origin
        // projects full galaxy-spanning shockwaves while other completed worlds radiate clean,
        // compact harmonic ripples so all story echoes remain simultaneously alive and legible!
        let selected_is_origin = self.state.origins.iter().any(|o| o.planet == self.selected_planet);
        struct WaveSource {
            planet: i32,
            x: f32,
            y: f32,
            polarity: EchoPolarity,
            rgb: [f32; 3],
            is_primary: bool,
            emits_ripples: bool,
            magnitude: f32,
            ring_count: usize,
            radii: [f32; 3],
            alphas: [f32; 3],
            max_span: f32,
        }
        let mut sources: Vec<WaveSource> = Vec::with_capacity(self.state.origins.len());
        for (idx, orig) in self.state.origins.iter().enumerate() {
            let Some((ox, oy)) = self.node_pos(orig.planet, wf, hf) else {
                continue;
            };
            let is_primary = orig.planet == PLANET_MALACHOR_V;
            let is_focused = orig.planet == self.selected_planet || (!selected_is_origin && is_primary);
            let emits_ripples = true;
            let ring_count = if is_focused {
                if is_primary { 3 } else { 2 }
            } else {
                2
            };
            let span = if is_focused {
                if is_primary {
                    max_r * 1.12
                } else {
                    max_r * (0.58 + (orig.magnitude / 18.0).clamp(0.0, 0.36))
                }
            } else if is_primary {
                max_r * 0.50
            } else {
                max_r * (0.26 + (orig.magnitude / 28.0).clamp(0.0, 0.14))
            };
            let speed = if is_primary { 0.14_f32 } else { 0.16_f32 + (idx as f32 * 0.017) % 0.07 };
            let base_gain = if is_focused {
                if is_primary { 0.56_f32 } else { (orig.magnitude / 18.0).clamp(0.36, 0.52) }
            } else if is_primary {
                0.30_f32
            } else {
                (orig.magnitude / 26.0).clamp(0.20, 0.30)
            };
            let mut radii = [0.0_f32; 3];
            let mut alphas = [0.0_f32; 3];
            for k in 0..ring_count {
                let phase = (time * speed + idx as f32 * 0.27 + k as f32 / ring_count as f32).fract();
                radii[k] = 18.0 + phase * span;
                let env = (phase * 5.0).min(1.0) * (1.0 - phase).powf(1.05);
                alphas[k] = env * base_gain;
            }
            sources.push(WaveSource {
                planet: orig.planet,
                x: ox,
                y: oy,
                polarity: orig.polarity,
                rgb: polarity_rgb(orig.polarity),
                is_primary,
                emits_ripples,
                magnitude: orig.magnitude,
                ring_count,
                radii,
                alphas,
                max_span: span + 28.0,
            });
        }

        let origin_rgb = polarity_rgb(self.state.malachor_polarity);

        // 1. Subtle Force Sight twilight wash + expanding shockwave ripples (sharp leading crest,
        //    trailing luminous wake behind each wave, brightening on constructive interference).
        for py in 0..h {
            let yf = py as f32 + 0.5;
            let vy = (yf / hf - 0.5) * 2.0;
            for px in 0..w {
                let xf = px as f32 + 0.5;
                let vx = (xf / wf - 0.5) * 2.0;
                let idx = (py * w + px) * 4;

                let vig = (1.0 - (vx * vx * 0.22 + vy * vy * 0.28)).clamp(0.55, 1.0);
                let mut r = rgba[idx] as f32 * (0.76 * vig) + 8.0 * vig;
                let mut g = rgba[idx + 1] as f32 * (0.72 * vig) + 5.0 * vig;
                let mut b = rgba[idx + 2] as f32 * (0.92 * vig) + 18.0 * vig;

                let mut wr = 0.0_f32;
                let mut wg = 0.0_f32;
                let mut wb = 0.0_f32;
                let mut hit_sources = 0u32;
                let mut sum_amp = 0.0_f32;

                for src in &sources {
                    if !src.emits_ripples {
                        continue;
                    }
                    let dx = xf - src.x;
                    let dy = yf - src.y;
                    let dist = dx.hypot(dy);
                    if dist > src.max_span {
                        continue;
                    }
                    let mut amp = 0.0_f32;
                    for k in 0..src.ring_count {
                        let lag = src.radii[k] - dist;
                        // Asymmetric ripple: crisp bright forward crest (-5..+2 px) + soft trailing wake (0..22 px).
                        if lag > -5.5 && lag < 22.0 {
                            let crest = if lag <= 0.0 {
                                (-lag * lag / 3.2).exp()
                            } else {
                                (-lag * lag / 5.5).exp() * 0.85 + (-lag / 9.5).exp() * 0.34
                            };
                            amp += crest * src.alphas[k];
                        }
                    }
                    if amp > 0.010 {
                        // Gentle angular flame-ripple shimmer along the expanding shockwave crest.
                        let ang = dy.atan2(dx);
                        let shimmer = 0.90 + 0.14 * (ang * 9.0 - time * 3.4 + dist * 0.04).sin();
                        let a = amp * shimmer;
                        hit_sources += 1;
                        sum_amp += a;
                        wr += src.rgb[0] * a;
                        wg += src.rgb[1] * a;
                        wb += src.rgb[2] * a;
                    }
                }

                if sum_amp > 0.004 {
                    let boost: f32 = if hit_sources >= 2 { 1.70 } else { 1.0 };
                    let scale = (195.0_f32 * boost).min(245.0);
                    r += (wr * scale).min(220.0);
                    g += (wg * scale).min(220.0);
                    b += (wb * scale).min(238.0);
                }

                rgba[idx] = r.clamp(0.0, 255.0) as u8;
                rgba[idx + 1] = g.clamp(0.0, 255.0) as u8;
                rgba[idx + 2] = b.clamp(0.0, 255.0) as u8;
                rgba[idx + 3] = 255;
            }
        }

        // 2. Living Force-Fire engulfing each discovered Echo Origin event (compact unclipped scale, ZERO lines!).
        for (idx, src) in sources.iter().enumerate() {
            let fire_radius = if src.is_primary {
                34.0
            } else {
                20.0 + (src.magnitude / 18.0).clamp(0.0, 4.0)
            };
            draw_event_fire(
                rgba,
                w,
                h,
                src.x,
                src.y,
                fire_radius,
                src.polarity,
                time,
                idx as f32 * 1.73,
                src.is_primary,
            );
        }

        // 3. Wake-Triggered Planetary Energy Pulses: as each event's ripple sweeps across a planet,
        //    that planet surges and rings with Force energy in its wake!
        for node in &self.nodes {
            let cx = node.u * wf;
            let cy = node.v * hf;
            let base_col = polarity_rgb(node.polarity);
            let is_origin = sources.iter().any(|s| s.planet == node.planet);

            // Compute exact wake excitation from every ripple currently sweeping over this world.
            let mut wake_energy = 0.0_f32;
            let mut wake_r = 0.0_f32;
            let mut wake_g = 0.0_f32;
            let mut wake_b = 0.0_f32;
            let mut best_wake = 0.0_f32;
            let mut best_lag = 0.0_f32;
            let mut wave_hits = 0u32;

            for src in &sources {
                if !src.emits_ripples || src.planet == node.planet {
                    continue;
                }
                let dist = (cx - src.x).hypot(cy - src.y);
                for k in 0..src.ring_count {
                    let lag = src.radii[k] - dist;
                    if lag >= -14.0 && lag <= 115.0 {
                        let impact = if lag < 0.0 {
                            (-lag * lag / 34.0).exp()
                        } else {
                            (-lag / 42.0).exp() * (0.74 + 0.26 * (lag * 0.22).cos())
                        };
                        let intensity_gain = (0.58 + 0.52 * (node.intensity / 7.5)).clamp(0.45, 1.35);
                        let e = impact * (src.alphas[k] * 3.1).min(1.15) * intensity_gain;
                        if e > 0.03 {
                            wave_hits += 1;
                            wake_energy += e;
                            wake_r += src.rgb[0] * e;
                            wake_g += src.rgb[1] * e;
                            wake_b += src.rgb[2] * e;
                            if e > best_wake {
                                best_wake = e;
                                best_lag = lag.max(0.0);
                            }
                        }
                    }
                }
            }

            let wake_clamped = wake_energy.clamp(0.0, 1.50);
            let wake_col = if wake_energy > 0.001 {
                let inv = 1.0 / wake_energy;
                [
                    (wake_r * inv * 0.72 + base_col[0] * 0.28).clamp(0.0, 1.0),
                    (wake_g * inv * 0.72 + base_col[1] * 0.28).clamp(0.0, 1.0),
                    (wake_b * inv * 0.72 + base_col[2] * 0.28).clamp(0.0, 1.0),
                ]
            } else {
                base_col
            };

            // Quiet ambient aura on non-origin planets, surging dramatically when struck by a ripple's wake!
            let ambient_pulse = 0.85 + 0.15 * (time * 2.8 + node.planet as f32 * 0.9).sin();
            if !is_origin {
                let base_r = if node.flashpoint { 15.0 } else { 10.0 };
                let base_str = if node.flashpoint { 0.44 } else { 0.26 };
                draw_radial_halo(rgba, w, h, cx, cy, base_r * ambient_pulse, base_col, base_str);
            }

            if wake_clamped > 0.04 {
                // Incandescent wake-surge corona expanding boldly past the planet icon!
                let surge_r = 21.0 + wake_clamped * 16.0 + if node.flashpoint { 5.0 } else { 0.0 };
                let surge_str = (0.48 + wake_clamped * 0.52).min(1.0);
                draw_radial_halo(rgba, w, h, cx, cy, surge_r, wake_col, surge_str);

                // Hot incandescent inner flash right around the planet rim as the ripple hits!
                let hot_col = [
                    (wake_col[0] * 0.48 + 0.52).min(1.0),
                    (wake_col[1] * 0.48 + 0.52).min(1.0),
                    (wake_col[2] * 0.48 + 0.52).min(1.0),
                ];
                draw_radial_halo(rgba, w, h, cx, cy, 15.5 + wake_clamped * 6.5, hot_col, (wake_clamped * 0.70).min(0.95));

                // Secondary resonant shock-ring radiating off the struck planet like a rung bell!
                let ring_r = 14.5 + (best_lag * 0.22).min(18.0);
                let ring_a = (0.35 + wake_clamped * 0.65).min(0.98);
                draw_thin_ring(rgba, w, h, cx, cy, ring_r, 1.85, hot_col, ring_a);

                // Crisp 4-point Force energy flare piercing outward past the planet silhouette!
                if wake_clamped > 0.15 || wave_hits >= 2 {
                    let flare_len = 20.0 + wake_clamped * 14.0;
                    draw_star_flare(rgba, w, h, cx, cy, flare_len, hot_col, (0.35 + wake_clamped * 0.65).min(0.98));
                }
            } else if node.flashpoint && !is_origin {
                // Simmering unresolved Flashpoint ring awaiting the next passing Echo ripple.
                draw_thin_ring(rgba, w, h, cx, cy, 14.0 + 1.8 * ambient_pulse, 1.3, base_col, 0.56);
            }

            // Crisp targeting lock ring around the currently selected planet (subtler when a
            // Resonance Flashpoint beacon is already active on this world so gold/amethyst stays clear).
            if node.planet == self.selected_planet {
                let sel_cl = planet_cluster(node.planet);
                let has_res = self
                    .resonance
                    .flashpoints
                    .iter()
                    .any(|fp| planet_cluster(fp.planet) == sel_cl);
                let (sel_thick, sel_alpha) = if has_res { (1.15, 0.52) } else { (1.7, 0.90) };
                draw_thin_ring(rgba, w, h, cx, cy, 20.5, sel_thick, [0.96, 0.98, 1.0], sel_alpha);
            }
        }

        // 4. Live Force Sight Resonance Flashpoints (Dormant rings, Sensed gold/amethyst beacons,
        //    Active ignited beacons + shimmering animated Bezier causal tether arcs + Apex Palindrome).
        self.composite_resonance_flashpoints(rgba, w, h, time);

        // 5. Crisp KOTOR II pure-ASCII Resonance Detail / Tooltip Panel (bottom-right open quadrant).
        self.composite_resonance_tooltip(rgba, w, h);

        // 6. Clean clickable Force Sight toggle pill in top-left dark corner.
        let active_origins = self.state.origins.len();
        let res_act = self.resonance.active_count();
        let res_sns = self.resonance.sensed_count();
        let pill_title = match self.resonance.force_sight_origin {
            ForceSightOrigin::EarlyTankGolem => "[F] EARLY FORCE SIGHT: ON",
            _ => "[F] FORCE SIGHT: ON",
        };
        let status_line = if self.resonance.palindrome_active() {
            format!("PALINDROME APEX | RES: {res_act}A {res_sns}S")
        } else if res_act > 0 || res_sns > 0 {
            format!("ECHOES: {active_origins} | RES: {res_act} ACT {res_sns} SNS")
        } else {
            match self.state.malachor_state {
                MAL_STATE_MERCY_LIGHT => format!("ECHOES: {active_origins} | MALACHOR HARMONIZED"),
                MAL_STATE_DOMINION_DARK => format!("ECHOES: {active_origins} | WOUND DEEPENED"),
                MAL_STATE_UNDIVIDED_WITNESS => format!("ECHOES: {active_origins} | MALACHOR WITNESSED"),
                _ if self.state.origins.iter().any(|o| o.planet == PLANET_MALACHOR_V) => {
                    format!("ECHOES: {active_origins} | RIFT-ZERO BURNING")
                }
                _ => format!("ECHOES: {active_origins} | STORY WAKE ACTIVE"),
            }
        };
        let pill_border = if self.resonance.palindrome_active() {
            [0.94, 0.76, 0.38]
        } else if res_sns > 0 && res_act == 0 {
            [0.96, 0.78, 0.34]
        } else {
            origin_rgb
        };
        let (px, py, pw, ph) = FORCE_SIGHT_PILL_ON;
        let (pxu, pyu) = (px.max(0) as usize, py.max(0) as usize);
        let box_w = (pw as usize).min(w.saturating_sub(10));
        fill_rect_blend(rgba, w, h, pxu, pyu, box_w, ph as usize, [12, 8, 24], 0.76);
        draw_rect_border(rgba, w, h, pxu, pyu, box_w, ph as usize, pill_border, 0.66);
        draw_text_5x7(rgba, w, h, pxu + 5, pyu + 4, pill_title, [236, 208, 255]);
        draw_text_5x7(rgba, w, h, pxu + 5, pyu + 14, &status_line, [244, 232, 255]);
    }
}

pub fn polarity_rgb(polarity: EchoPolarity) -> [f32; 3] {
    match polarity {
        EchoPolarity::DissonantVoid => [0.76, 0.28, 1.00],    // Electric Violet-Magenta
        EchoPolarity::DarkNexus => [1.00, 0.24, 0.18],        // Flaring Crimson
        EchoPolarity::HarmonizedLight => [0.45, 0.84, 1.00],  // Luminous Silver-Blue
        EchoPolarity::CorruptedDark => [0.95, 0.14, 0.24],    // Deep Crimson-Obsidian
        EchoPolarity::UndividedAmethyst => [0.80, 0.44, 1.00], // Sovereign Amethyst
    }
}

fn resonance_active_rgb(polarity: EchoPolarity) -> [f32; 3] {
    match polarity {
        EchoPolarity::HarmonizedLight => [0.46, 0.88, 0.96],   // Luminous Ice-Cyan
        EchoPolarity::UndividedAmethyst => [0.88, 0.54, 0.98], // Sovereign Amethyst
        EchoPolarity::CorruptedDark | EchoPolarity::DarkNexus => [0.96, 0.34, 0.28], // Ember Crimson
        EchoPolarity::DissonantVoid => [0.82, 0.42, 0.98],     // Astral Violet
    }
}

fn add_pixel(rgba: &mut [u8], w: usize, h: usize, x: i32, y: i32, rgb: [f32; 3], alpha: f32) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 || alpha <= 0.001 {
        return;
    }
    let idx = (y as usize * w + x as usize) * 4;
    let a = alpha.clamp(0.0, 1.0) * 255.0;
    rgba[idx] = (rgba[idx] as f32 + rgb[0] * a).min(255.0) as u8;
    rgba[idx + 1] = (rgba[idx + 1] as f32 + rgb[1] * a).min(255.0) as u8;
    rgba[idx + 2] = (rgba[idx + 2] as f32 + rgb[2] * a).min(255.0) as u8;
    rgba[idx + 3] = 255;
}

fn draw_radial_halo(rgba: &mut [u8], w: usize, h: usize, cx: f32, cy: f32, radius: f32, rgb: [f32; 3], strength: f32) {
    let r_i = radius.ceil() as i32;
    let x0 = (cx.floor() as i32 - r_i).max(0);
    let x1 = (cx.ceil() as i32 + r_i).min(w as i32 - 1);
    let y0 = (cy.floor() as i32 - r_i).max(0);
    let y1 = (cy.ceil() as i32 + r_i).min(h as i32 - 1);
    let inv_r2 = 1.0 / (radius * radius).max(1.0);
    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            let d2 = dx * dx + dy * dy;
            if d2 <= radius * radius {
                let t = 1.0 - (d2 * inv_r2).sqrt();
                let a = t * t * strength;
                add_pixel(rgba, w, h, x, y, rgb, a);
            }
        }
    }
}

fn draw_thin_ring(rgba: &mut [u8], w: usize, h: usize, cx: f32, cy: f32, radius: f32, thickness: f32, rgb: [f32; 3], alpha: f32) {
    let pad = (radius + thickness + 2.0).ceil() as i32;
    let x0 = (cx.floor() as i32 - pad).max(0);
    let x1 = (cx.ceil() as i32 + pad).min(w as i32 - 1);
    let y0 = (cy.floor() as i32 - pad).max(0);
    let y1 = (cy.ceil() as i32 + pad).min(h as i32 - 1);
    let inv_s = 1.0 / (thickness * thickness).max(0.25);
    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            let delta = (dx.hypot(dy) - radius).abs();
            if delta < thickness * 2.4 {
                let a = (-delta * delta * inv_s).exp() * alpha;
                add_pixel(rgba, w, h, x, y, rgb, a);
            }
        }
    }
}

fn draw_segment(rgba: &mut [u8], w: usize, h: usize, p0: (f32, f32), p1: (f32, f32), rgb: [f32; 3], alpha: f32) {
    let steps = (p1.0 - p0.0).hypot(p1.1 - p0.1).ceil().max(1.0) as i32;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let x = p0.0 + (p1.0 - p0.0) * t;
        let y = p0.1 + (p1.1 - p0.1) * t;
        add_pixel(rgba, w, h, x.round() as i32, y.round() as i32, rgb, alpha);
    }
}

/// Draws a soft-edged dashed ring around `(cx, cy)` for Dormant resonance nodes and pre-convergence cues.
#[allow(clippy::too_many_arguments)]
fn draw_dashed_ring(
    rgba: &mut [u8],
    w: usize,
    h: usize,
    cx: f32,
    cy: f32,
    radius: f32,
    thickness: f32,
    dashes: usize,
    phase: f32,
    rgb: [f32; 3],
    alpha: f32,
) {
    let pad = (radius + thickness + 2.0).ceil() as i32;
    let x0 = (cx.floor() as i32 - pad).max(0);
    let x1 = (cx.ceil() as i32 + pad).min(w as i32 - 1);
    let y0 = (cy.floor() as i32 - pad).max(0);
    let y1 = (cy.ceil() as i32 + pad).min(h as i32 - 1);
    let inv_s = 1.0 / (thickness * thickness).max(0.25);
    let dash_freq = dashes.max(4) as f32;
    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            let delta = (dx.hypot(dy) - radius).abs();
            if delta < thickness * 2.2 {
                let ang = dy.atan2(dx) + phase;
                let wave = (ang * dash_freq).sin();
                if wave > -0.10 {
                    let dash_mask = ((wave + 0.10) / 0.35).clamp(0.0, 1.0);
                    let a = (-delta * delta * inv_s).exp() * alpha * dash_mask;
                    add_pixel(rgba, w, h, x, y, rgb, a);
                }
            }
        }
    }
}

/// Draws a crisp 45-degree rotated KOTOR II Force-Sight diamond reticle around `(cx, cy)`.
#[allow(clippy::too_many_arguments)]
fn draw_diamond_beacon(
    rgba: &mut [u8],
    w: usize,
    h: usize,
    cx: f32,
    cy: f32,
    radius: f32,
    thickness: f32,
    rgb: [f32; 3],
    alpha: f32,
) {
    let pad = (radius + thickness + 2.0).ceil() as i32;
    let x0 = (cx.floor() as i32 - pad).max(0);
    let x1 = (cx.ceil() as i32 + pad).min(w as i32 - 1);
    let y0 = (cy.floor() as i32 - pad).max(0);
    let y1 = (cy.ceil() as i32 + pad).min(h as i32 - 1);
    let inv_s = 1.0 / (thickness * thickness).max(0.25);
    for y in y0..=y1 {
        let dy = (y as f32 + 0.5 - cy).abs();
        for x in x0..=x1 {
            let dx = (x as f32 + 0.5 - cx).abs();
            let delta = ((dx + dy) - radius).abs();
            if delta < thickness * 2.0 {
                let a = (-delta * delta * inv_s).exp() * alpha;
                add_pixel(rgba, w, h, x, y, rgb, a);
            }
        }
    }
}

/// Draws a soft radial dot for curved Bezier ribbons, orbital rings, and travelling pulse motes.
fn draw_soft_dot(rgba: &mut [u8], w: usize, h: usize, cx: f32, cy: f32, radius: f32, rgb: [f32; 3], alpha: f32) {
    let r_i = radius.ceil().max(1.0) as i32;
    let x0 = (cx.floor() as i32 - r_i).max(0);
    let x1 = (cx.ceil() as i32 + r_i).min(w as i32 - 1);
    let y0 = (cy.floor() as i32 - r_i).max(0);
    let y1 = (cy.ceil() as i32 + r_i).min(h as i32 - 1);
    let inv_r2 = 1.0 / (radius * radius).max(0.5);
    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            let d2 = dx * dx + dy * dy;
            if d2 <= radius * radius {
                let falloff = (1.0 - d2 * inv_r2).powf(1.3);
                add_pixel(rgba, w, h, x, y, rgb, falloff * alpha);
            }
        }
    }
}

/// Renders an inclined luminous orbital ring around `(cx, cy)` (Citadel Orbital Ring & Palindrome crown).
#[allow(clippy::too_many_arguments)]
fn draw_tilted_orbital_ring(
    rgba: &mut [u8],
    w: usize,
    h: usize,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    tilt_rad: f32,
    rgb: [f32; 3],
    alpha: f32,
    time: f32,
    seed: f32,
    orbs: usize,
) {
    let (st, ct) = tilt_rad.sin_cos();
    let steps = 96usize;
    let tau = std::f32::consts::TAU;
    let mut prev: Option<(f32, f32)> = None;
    for i in 0..=steps {
        let a = (i as f32 / steps as f32) * tau;
        let lx = a.cos() * rx;
        let ly = a.sin() * ry;
        let px = cx + lx * ct - ly * st;
        let py = cy + lx * st + ly * ct;
        if let Some((qx, qy)) = prev {
            let shimmer = 0.68 + 0.32 * (a * 6.0 - time * 3.8 + seed).sin();
            draw_segment(rgba, w, h, (qx, qy), (px, py), rgb, (alpha * 0.72 * shimmer).min(0.74));
        }
        prev = Some((px, py));
    }
    let orb_col = [
        (rgb[0] * 0.45 + 0.55).min(1.0),
        (rgb[1] * 0.45 + 0.50).min(1.0),
        (rgb[2] * 0.45 + 0.35).min(1.0),
    ];
    for k in 0..orbs {
        let ang = time * 1.65 + seed + (k as f32 / orbs.max(1) as f32) * tau;
        let lx = ang.cos() * rx;
        let ly = ang.sin() * ry;
        let ox = cx + lx * ct - ly * st;
        let oy = cy + lx * st + ly * ct;
        draw_soft_dot(rgba, w, h, ox, oy, 2.8, orb_col, (alpha * 1.05).min(0.76));
    }
}

/// Renders a curved quadratic-Bezier causal tether arc from `p0` (`origin_planet`) to `p1`
/// (`target_planet`). Active cascades draw a shimmering luminous ribbon + 2 animated travelling
/// directional energy pulses; Sensed cascades draw a subtle dashed gold-amethyst preview thread.
#[allow(clippy::too_many_arguments)]
fn draw_causal_tether_arc(
    rgba: &mut [u8],
    w: usize,
    h: usize,
    p0: (f32, f32),
    p1: (f32, f32),
    arch_px: f32,
    rgb: [f32; 3],
    time: f32,
    seed: f32,
    active: bool,
    sc: f32,
) {
    let dx = p1.0 - p0.0;
    let dy = p1.1 - p0.1;
    let dist = dx.hypot(dy).max(1.0);
    let nx = -dy / dist;
    let ny = dx / dist;
    let ctrl = ((p0.0 + p1.0) * 0.5 + nx * arch_px, (p0.1 + p1.1) * 0.5 + ny * arch_px);

    let bezier = |t: f32| -> (f32, f32) {
        let u = 1.0 - t;
        (
            u * u * p0.0 + 2.0 * u * t * ctrl.0 + t * t * p1.0,
            u * u * p0.1 + 2.0 * u * t * ctrl.1 + t * t * p1.1,
        )
    };

    let steps = ((dist / (1.35 * sc)).ceil() as usize).clamp(28, 180);
    let core_rgb = [
        (rgb[0] * 0.72 + 0.28).min(1.0),
        (rgb[1] * 0.72 + 0.26).min(1.0),
        (rgb[2] * 0.72 + 0.18).min(1.0),
    ];
    let pulse_rgb = [
        (rgb[0] * 0.35 + 0.65).min(1.0),
        (rgb[1] * 0.35 + 0.60).min(1.0),
        (rgb[2] * 0.35 + 0.42).min(1.0),
    ];

    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        // Soft taper near planet rims so tethers emerge cleanly from each world's halo.
        let end_fade = (t * 14.0).min(1.0) * ((1.0 - t) * 14.0).min(1.0);
        if end_fade <= 0.02 {
            continue;
        }
        let (x, y) = bezier(t);
        if active {
            let shimmer = 0.64 + 0.36 * (t * 24.0 - time * 5.2 + seed).sin();
            draw_soft_dot(
                rgba,
                w,
                h,
                x,
                y,
                2.6 * sc,
                rgb,
                (0.068 * shimmer * end_fade).min(0.11),
            );
            draw_soft_dot(
                rgba,
                w,
                h,
                x,
                y,
                1.05 * sc,
                core_rgb,
                (0.26 * shimmer * end_fade).min(0.34),
            );
        } else {
            let dash = (t * 34.0 - time * 2.2 + seed).sin();
            if dash > 0.15 {
                let dm = ((dash - 0.15) / 0.35).clamp(0.0, 1.0);
                draw_soft_dot(rgba, w, h, x, y, 1.15 * sc, rgb, 0.22 * dm * end_fade);
            }
        }
    }

    // Two animated directional photon pulses racing along `origin -> target` on Active tethers!
    if active {
        for k in 0..2 {
            let head_t = (time * 0.36 + seed * 0.23 + k as f32 * 0.5).fract();
            for trail in 0..7 {
                let tt = head_t - trail as f32 * 0.018;
                if !(0.02..=0.98).contains(&tt) {
                    continue;
                }
                let fade = (1.0 - trail as f32 / 7.0).powf(1.65);
                let (px, py) = bezier(tt);
                let rad = (if trail == 0 { 2.7 } else { 1.7 }) * sc;
                draw_soft_dot(rgba, w, h, px, py, rad, pulse_rgb, (0.64 * fade).min(0.68));
            }
        }
    }
}

/// Renders the apex `RES_PALINDROME` (`ShadowHandOverTelos`) harmonic convergence crown over Telos.
fn draw_palindrome_convergence(rgba: &mut [u8], w: usize, h: usize, cx: f32, cy: f32, sc: f32, time: f32) {
    let pulse = 0.5 + 0.5 * (time * 2.8).sin();
    let amethyst = [0.84, 0.44, 0.98];
    let gold = [0.98, 0.80, 0.36];
    // Soft bloom-safe astral convergence halo
    draw_radial_halo(rgba, w, h, cx, cy, (29.0 + 3.0 * pulse) * sc, amethyst, 0.42);
    // Twin counter-tilted astrolabe convergence rings forming the Palindrome knot over Telos
    draw_tilted_orbital_ring(rgba, w, h, cx, cy, 29.0 * sc, 12.0 * sc, -0.36, amethyst, 0.72, time, 0.4, 2);
    draw_tilted_orbital_ring(rgba, w, h, cx, cy, 29.0 * sc, 12.0 * sc, 0.36, gold, 0.70, -time * 0.85, 2.1, 2);
    // Outer harmonic lock ring + diagonal convergence needles
    draw_thin_ring(rgba, w, h, cx, cy, (23.0 + 1.5 * pulse) * sc, 1.3 * sc, gold, 0.60);
    let diag = (21.0 + 3.0 * pulse) * sc;
    for (dx, dy) in [(0.707_f32, 0.707_f32), (-0.707, 0.707), (0.707, -0.707), (-0.707, -0.707)] {
        draw_segment(
            rgba,
            w,
            h,
            (cx + dx * 8.0 * sc, cy + dy * 8.0 * sc),
            (cx + dx * diag, cy + dy * diag),
            gold,
            0.54,
        );
    }
}

/// Renders a living, flickering Force-Fire engulfing an Echo Origin event (`(cx, cy)`),
/// with upward-licking animated flame tongues, incandescent heart, polarity-tinted mid-flames,
/// and rising ember sparks.
#[allow(clippy::too_many_arguments)]
fn draw_event_fire(
    rgba: &mut [u8],
    w: usize,
    h: usize,
    cx: f32,
    cy: f32,
    radius: f32,
    polarity: EchoPolarity,
    time: f32,
    seed: f32,
    is_primary: bool,
) {
    let (core_col, mid_col, tip_col): ([f32; 3], [f32; 3], [f32; 3]) = match polarity {
        EchoPolarity::DissonantVoid => (
            [1.00, 0.94, 0.86], // Incandescent pale-gold white core
            [1.00, 0.44, 0.16], // Roaring molten amber-flame body
            [0.78, 0.18, 0.96], // Ethereal Force-wound violet tips
        ),
        EchoPolarity::DarkNexus | EchoPolarity::CorruptedDark => (
            [1.00, 0.92, 0.66], // White-gold blaze heart
            [1.00, 0.34, 0.08], // Molten orange-crimson fire
            [0.82, 0.06, 0.14], // Deep blood-ember tips
        ),
        EchoPolarity::HarmonizedLight => (
            [0.96, 0.99, 1.00], // Blistering star-white core
            [0.42, 0.86, 1.00], // Luminous silver-azure Force flame
            [0.18, 0.48, 0.96], // Cool sapphire wisp tips
        ),
        EchoPolarity::UndividedAmethyst => (
            [1.00, 0.95, 0.84], // Warm white-gold heart
            [0.88, 0.50, 1.00], // Sovereign amethyst flame
            [0.54, 0.18, 0.88], // Deep astral violet tips
        ),
    };

    let pad_x = (radius * 1.65).ceil() as i32;
    let pad_top = (radius * 1.95).ceil() as i32;
    let pad_bot = (radius * 1.25).ceil() as i32;
    let x0 = (cx.floor() as i32 - pad_x).max(0);
    let x1 = (cx.ceil() as i32 + pad_x).min(w as i32 - 1);
    let y0 = (cy.floor() as i32 - pad_top).max(0);
    let y1 = (cy.ceil() as i32 + pad_bot).min(h as i32 - 1);
    let gain = if is_primary { 1.24_f32 } else { 1.00_f32 };

    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        // Smooth vertical & horizontal viewport edge margin taper so flame tongues NEVER hard-clip!
        let top_fade = (y as f32 / 14.0).clamp(0.0, 1.0);
        let bot_fade = ((h as f32 - 1.0 - y as f32) / 10.0).clamp(0.0, 1.0);
        let v_fade = top_fade * bot_fade;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            // Balanced upward flame buoyancy (screen -Y is up): compact flickering tongues without hitting neighbors!
            let up_stretch = if dy < 0.0 { 0.80 } else { 1.22 };
            let r_eff = dx.hypot(dy * up_stretch);
            if r_eff > radius * 1.45 {
                continue;
            }
            let ang = dy.atan2(dx);
            // Multi-octave organic flickering flame tongues licking radially + upward off the world.
            let t1 = (ang * 5.0 - time * 4.4 + seed + r_eff * 0.11).sin();
            let t2 = (ang * 9.0 + time * 6.2 - seed * 1.7 - r_eff * 0.16).sin();
            let t3 = (ang * 3.0 - time * 2.7 + seed * 0.6).cos();
            let crown_bias = if dy < 0.0 { (-dy / (r_eff + 1.0)) * 0.24 } else { 0.0 };
            let tongue = 0.78 + 0.20 * t1 + 0.11 * t2 + 0.08 * t3 + crown_bias;
            let norm = r_eff / (radius * tongue).max(4.0);
            if norm >= 1.0 {
                continue;
            }
            let heat = (1.0 - norm).powf(1.22);
            // Turbulence flicker inside the flame body so it reads like live fire rather than a flat disc.
            let flicker = 0.84 + 0.16 * (r_eff * 0.32 - time * 7.5 + ang * 4.0 + seed).sin();
            let h_fade = (x as f32 / 10.0).clamp(0.0, 1.0) * ((w as f32 - 1.0 - x as f32) / 10.0).clamp(0.0, 1.0);
            let alpha = (heat * flicker * gain * v_fade * h_fade).clamp(0.0, 0.96);

            let rgb = if heat > 0.62 {
                let u = ((heat - 0.62) / 0.38).clamp(0.0, 1.0);
                [
                    mid_col[0] + (core_col[0] - mid_col[0]) * u,
                    mid_col[1] + (core_col[1] - mid_col[1]) * u,
                    mid_col[2] + (core_col[2] - mid_col[2]) * u,
                ]
            } else {
                let u = (heat / 0.62).clamp(0.0, 1.0);
                [
                    tip_col[0] + (mid_col[0] - tip_col[0]) * u,
                    tip_col[1] + (mid_col[1] - tip_col[1]) * u,
                    tip_col[2] + (mid_col[2] - tip_col[2]) * u,
                ]
            };
            add_pixel(rgba, w, h, x, y, rgb, alpha);
        }
    }

    // Rising embers / sparks peeling off the burning event crown.
    let ember_count = if is_primary { 16 } else { 8 };
    for i in 0..ember_count {
        let fi = i as f32;
        let life = (time * 0.55 + fi * 0.17 + seed * 0.31).fract();
        let ang = -std::f32::consts::FRAC_PI_2 + (fi * 2.39996 + seed).sin() * 1.55;
        let dist = radius * (0.48 + life * 0.92);
        let sway = (time * 5.0 + fi * 1.7).sin() * 4.0 * life;
        let ex = cx + ang.cos() * dist + sway;
        let ey = cy + ang.sin() * dist - life * 9.0;
        let ea = (1.0 - life).powf(1.1) * (life * 6.0).min(1.0) * 0.96;
        let ix = ex.round() as i32;
        let iy = ey.round() as i32;
        add_pixel(rgba, w, h, ix, iy, core_col, ea);
        add_pixel(rgba, w, h, ix + 1, iy, mid_col, ea * 0.65);
        add_pixel(rgba, w, h, ix - 1, iy, mid_col, ea * 0.45);
        add_pixel(rgba, w, h, ix, iy - 1, mid_col, ea * 0.65);
    }
}

/// Crisp 4-point resonant energy star flare drawn when a Force Echo ripple's wake hits a planet.
fn draw_star_flare(rgba: &mut [u8], w: usize, h: usize, cx: f32, cy: f32, length: f32, rgb: [f32; 3], strength: f32) {
    let steps = length.ceil().max(4.0) as i32;
    for dir in [(1.0_f32, 0.0_f32), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        for s in 1..=steps {
            let frac = s as f32 / steps as f32;
            let a = (1.0 - frac).powf(1.6) * strength;
            let px = (cx + dir.0 * s as f32).round() as i32;
            let py = (cy + dir.1 * s as f32).round() as i32;
            add_pixel(rgba, w, h, px, py, rgb, a);
            add_pixel(rgba, w, h, px + dir.1.abs() as i32, py + dir.0.abs() as i32, rgb, a * 0.45);
            add_pixel(rgba, w, h, px - dir.1.abs() as i32, py - dir.0.abs() as i32, rgb, a * 0.45);
        }
    }
}

fn fill_rect_blend(rgba: &mut [u8], w: usize, h: usize, x0: usize, y0: usize, rw: usize, rh: usize, rgb: [u8; 3], alpha: f32) {
    let x1 = (x0 + rw).min(w);
    let y1 = (y0 + rh).min(h);
    let inv = 1.0 - alpha;
    for y in y0..y1 {
        for x in x0..x1 {
            let idx = (y * w + x) * 4;
            rgba[idx] = (rgba[idx] as f32 * inv + rgb[0] as f32 * alpha) as u8;
            rgba[idx + 1] = (rgba[idx + 1] as f32 * inv + rgb[1] as f32 * alpha) as u8;
            rgba[idx + 2] = (rgba[idx + 2] as f32 * inv + rgb[2] as f32 * alpha) as u8;
            rgba[idx + 3] = 255;
        }
    }
}

fn draw_rect_border(rgba: &mut [u8], w: usize, h: usize, x0: usize, y0: usize, rw: usize, rh: usize, rgb: [f32; 3], alpha: f32) {
    if rw < 2 || rh < 2 {
        return;
    }
    let (x1, y1) = ((x0 + rw - 1) as i32, (y0 + rh - 1) as i32);
    for x in x0 as i32..=x1 {
        add_pixel(rgba, w, h, x, y0 as i32, rgb, alpha);
        add_pixel(rgba, w, h, x, y1, rgb, alpha);
    }
    for y in y0 as i32..=y1 {
        add_pixel(rgba, w, h, x0 as i32, y, rgb, alpha);
        add_pixel(rgba, w, h, x1, y, rgb, alpha);
    }
}

/// Compact 5x7 uppercase bitmap font for the minimal Echo Map status badge.
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0E],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x0E, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x01, 0x0E],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '>' => [0x10, 0x08, 0x04, 0x02, 0x04, 0x08, 0x10],
        '<' => [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '\'' => [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00],
        '&' => [0x0C, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0D],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '%' => [0x19, 0x19, 0x02, 0x04, 0x08, 0x13, 0x13],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        '*' => [0x00, 0x04, 0x15, 0x0E, 0x15, 0x04, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
        _ => [0x00; 7],
    }
}

pub fn draw_text_5x7(rgba: &mut [u8], w: usize, h: usize, x0: usize, y0: usize, text: &str, rgb: [u8; 3]) {
    draw_text_5x7_scaled(rgba, w, h, x0, y0, text, rgb, 1);
}

fn draw_text_5x7_scaled(
    rgba: &mut [u8],
    w: usize,
    h: usize,
    x0: usize,
    y0: usize,
    text: &str,
    rgb: [u8; 3],
    scale: usize,
) {
    let sc = scale.max(1);
    let mut cx = x0;
    for ch in text.chars() {
        let g = glyph_5x7(ch);
        for (ry, &bits) in g.iter().enumerate() {
            for rx in 0..5 {
                if (bits >> (4 - rx)) & 1 != 0 {
                    for sy in 0..sc {
                        let py = y0 + ry * sc + sy;
                        if py >= h {
                            continue;
                        }
                        for sx in 0..sc {
                            let px = cx + rx * sc + sx;
                            if px < w {
                                let idx = (py * w + px) * 4;
                                rgba[idx] = rgb[0];
                                rgba[idx + 1] = rgb[1];
                                rgba[idx + 2] = rgb[2];
                                rgba[idx + 3] = 255;
                            }
                        }
                    }
                }
            }
        }
        cx += 6 * sc;
    }
}

// ====================================================================================================
// OG 2004 Bink32-Style Malachor V Cinematic Takeover (`Part1` & `Part2` + Synced Stereo Audio!)
// ====================================================================================================

const FALLBACK_W: u32 = 640;
const FALLBACK_H: u32 = 272;
const DEFAULT_CINEMA_FPS: f64 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MalachorPart {
    /// Part 1 (72.000 s, 2160 frames @ 30 fps in v27; auto-detects shorter legacy renders):
    /// Inexpugnable Command Ship Slaughter -> Multi-Class Fleet Duel -> Ravager Kills -> Flagship Push-In.
    Part1,
    /// Part 2 (24.000 s, 720 frames @ 30 fps in v22; auto-detects shorter legacy renders):
    /// Bao-Dur Surface Relay -> Mass Shadow Generator -> Vacuum Silence -> Shattering ->
    /// 1:1 Vanilla Ravager -> Trayus Core -> Exile Severing From the Force.
    Part2,
}

impl MalachorPart {
    pub fn duration_secs(self) -> f64 {
        match self {
            MalachorPart::Part1 => 72.0,
            MalachorPart::Part2 => 19.0,
        }
    }

    pub fn total_frames(self) -> usize {
        self.frames_at_fps(DEFAULT_CINEMA_FPS)
    }

    pub fn frames_at_fps(self, fps: f64) -> usize {
        (self.duration_secs() * fps).round() as usize
    }

    pub fn frames_subdir(self) -> &'static str {
        match self {
            MalachorPart::Part1 => "frames_pt1",
            MalachorPart::Part2 => "frames_pt2",
        }
    }

    pub fn wav_filename(self) -> &'static str {
        match self {
            MalachorPart::Part1 => "malachor_pt1.wav",
            MalachorPart::Part2 => "malachor_pt2.wav",
        }
    }
}

/// Base loudness calibration for Malachor V Force Echo cinematics (`malachor_pt1.wav` /
/// `malachor_pt2.wav` are mastered at -13.5 LUFS, ~8 dB louder than KOTOR II's -21.6 LUFS
/// `bridge_malachor_loop.wav` and `prioritygroups.2da` `STREAMS_MUSIC = 64/127`).
/// Combined with the player's `Movie Volume` and `Music Volume` sliders (`0.0..=1.0`), this puts
/// playback right in the comfortable -20..-22 LUFS range matching KOTOR II gameplay.
pub const MALACHOR_CINEMA_BASE_GAIN: f32 = 0.50;

/// Computes linear stereo gain for `MalachorEchoTakeover` honoring the player's movie, music,
/// and master volume settings (`0.0..=1.0` each).
pub fn malachor_cinema_gain(movie: f32, music: f32, master: f32) -> f32 {
    let mv = movie.clamp(0.0, 1.0);
    let mu = music.clamp(0.0, 1.0);
    let ma = master.clamp(0.0, 1.0);
    (mv * mu * ma * MALACHOR_CINEMA_BASE_GAIN).clamp(0.0, 0.72)
}

struct CinemaAudio {
    mixer: Arc<Mutex<Mixer>>,
    _output: tsl_audio::output::Output,
    voice: VoiceId,
    paused_ms: u32,
}

impl CinemaAudio {
    fn open_pcm(pcm: Arc<tsl_audio::decode::Pcm>, label: &str, gain: f32) -> Option<CinemaAudio> {
        if std::env::var_os("TSL_AUDIO_NULL").is_some_and(|v| v == "1") {
            return None;
        }
        let g = gain.clamp(0.0, 1.0);
        let rate = pcm.rate;
        let mixer = Arc::new(Mutex::new(Mixer::new(48000)));
        let output = tsl_audio::output::open(mixer.clone()).ok()?;
        let voice = mixer.lock().unwrap_or_else(|e| e.into_inner()).start(pcm, rate, false, (g, g));
        println!("malachor cinema: synced audio {label} ({rate} Hz, gain {g:.2})");
        Some(CinemaAudio { mixer, _output: output, voice, paused_ms: 0 })
    }

    fn open(wav_path: &std::path::Path, gain: f32) -> Option<CinemaAudio> {
        if std::env::var_os("TSL_AUDIO_NULL").is_some_and(|v| v == "1") {
            return None;
        }
        let bytes = std::fs::read(wav_path).ok()?;
        let pcm = Arc::new(tsl_audio::decode::decode(&bytes).ok()?);
        Self::open_pcm(pcm, &wav_path.display().to_string(), gain)
    }

    fn pause(&mut self) {
        self.paused_ms = self.mixer.lock().unwrap_or_else(|e| e.into_inner()).pause(self.voice);
    }

    fn resume(&mut self) {
        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).resume(self.voice, self.paused_ms);
    }

    fn stop(&mut self) {
        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).stop(self.voice);
    }
}

const CINEMA_PREFETCH_WINDOW: usize = 48;

struct PrefetchState {
    /// Current playback frame index; workers keep `[cursor .. cursor + CINEMA_PREFETCH_WINDOW]` decoded!
    cursor: usize,
    total_frames: usize,
    ready: BTreeMap<usize, Vec<u8>>,
    in_flight: HashSet<usize>,
    failed: HashSet<usize>,
    stop: bool,
}

/// Multi-threaded background PNG frame decoder & bounded ring/sliding-window buffer for
/// zero-stall, zero-hitch full-window cinematic playback (`MalachorEchoTakeover`).
struct FramePrefetcher {
    dir: PathBuf,
    frame_size: (u32, u32),
    shared: Arc<(Mutex<PrefetchState>, Condvar)>,
    workers: Vec<std::thread::JoinHandle<()>>,
}

impl FramePrefetcher {
    fn spawn(dir: PathBuf, frame_size: (u32, u32), total_frames: usize) -> Self {
        let shared = Arc::new((
            Mutex::new(PrefetchState {
                cursor: 0,
                total_frames,
                ready: BTreeMap::new(),
                in_flight: HashSet::new(),
                failed: HashSet::new(),
                stop: false,
            }),
            Condvar::new(),
        ));
        let worker_count = std::thread::available_parallelism()
            .map(|n| (n.get() / 2).clamp(4, 8))
            .unwrap_or(4)
            .min(total_frames.max(1));
        let mut workers = Vec::with_capacity(worker_count);
        for wid in 0..worker_count {
            let shared = Arc::clone(&shared);
            let dir = dir.clone();
            if let Ok(handle) = std::thread::Builder::new()
                .name(format!("malachor-cinema-dec-{wid}"))
                .spawn(move || {
                    let (lock, cvar) = &*shared;
                    loop {
                        let next_idx = {
                            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
                            loop {
                                if st.stop {
                                    return;
                                }
                                let end = (st.cursor + CINEMA_PREFETCH_WINDOW).min(st.total_frames);
                                let pick = (st.cursor..end).find(|i| {
                                    !st.ready.contains_key(i)
                                        && !st.in_flight.contains(i)
                                        && !st.failed.contains(i)
                                });
                                if let Some(idx) = pick {
                                    st.in_flight.insert(idx);
                                    break idx;
                                }
                                st = cvar.wait(st).unwrap_or_else(|e| e.into_inner());
                            }
                        };
                        let path = dir.join(format!("frame_{:04}.png", next_idx + 1));
                        let decoded = load_png_rgba(&path)
                            .filter(|(w, h, _)| (*w, *h) == frame_size)
                            .map(|(_, _, px)| px);
                        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
                        st.in_flight.remove(&next_idx);
                        if !st.stop && next_idx >= st.cursor && next_idx < st.cursor + CINEMA_PREFETCH_WINDOW + 4 {
                            if let Some(px) = decoded {
                                st.ready.insert(next_idx, px);
                            } else {
                                st.failed.insert(next_idx);
                            }
                        }
                        cvar.notify_all();
                    }
                })
            {
                workers.push(handle);
            }
        }
        FramePrefetcher { dir, frame_size, shared, workers }
    }

    fn take_frame(&self, frame_idx: usize) -> Option<Vec<u8>> {
        let (lock, cvar) = &*self.shared;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        if frame_idx > st.cursor {
            st.cursor = frame_idx;
            st.ready.retain(|&k, _| k >= frame_idx);
            st.failed.retain(|&k| k >= frame_idx);
            cvar.notify_all();
        } else if frame_idx < st.cursor {
            st.cursor = frame_idx;
            cvar.notify_all();
        }
        if let Some(px) = st.ready.remove(&frame_idx) {
            cvar.notify_all();
            return Some(px);
        }
        // If a background worker is already decoding this exact frame, wait briefly for it
        // instead of duplicating PNG decode work on the main thread!
        while st.in_flight.contains(&frame_idx) && !st.stop {
            st = cvar.wait(st).unwrap_or_else(|e| e.into_inner());
            if let Some(px) = st.ready.remove(&frame_idx) {
                cvar.notify_all();
                return Some(px);
            }
            if st.failed.contains(&frame_idx) {
                return None;
            }
        }
        drop(st);
        // Fallback immediate decode only if playback jumped beyond the prefetched window.
        let path = self.dir.join(format!("frame_{:04}.png", frame_idx + 1));
        load_png_rgba(&path)
            .filter(|(w, h, _)| (*w, *h) == self.frame_size)
            .map(|(_, _, px)| px)
    }

    /// Waits briefly for the initial `min_ready` frames to finish background PNG decoding before
    /// starting the playback clock & audio stream so frame 0 launches at full 30 fps with zero hitch.
    fn wait_initial(&self, min_ready: usize, max_wait: std::time::Duration) {
        let (lock, cvar) = &*self.shared;
        let deadline = Instant::now() + max_wait;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        let want = min_ready.min(st.total_frames);
        while !st.stop && st.ready.len() + st.failed.len() < want {
            let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            let (next, res) = cvar.wait_timeout(st, rem).unwrap_or_else(|e| e.into_inner());
            st = next;
            if res.timed_out() {
                break;
            }
        }
    }

    fn shutdown(&mut self) {
        {
            let (lock, cvar) = &*self.shared;
            if let Ok(mut st) = lock.lock() {
                st.stop = true;
                st.ready.clear();
            }
            cvar.notify_all();
        }
        for handle in self.workers.drain(..) {
            let _ = handle.join();
        }
    }
}

impl Drop for FramePrefetcher {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Full-window 2.35:1 widescreen Bink32-style Malachor V cinematic takeover (`Part1` or `Part2`).
///
/// Plays Cycles HIP-rendered frames (`1280x544`) with **ZERO stamped captions**, a multi-threaded
/// background PNG prefetch ring buffer, and synchronized 48 kHz stereo audio (`malachor_pt1.wav` /
/// `malachor_pt2.wav`) pre-decoded asynchronously so frame 0 launches instantaneously with zero
/// stall or hitching. Skippable anytime via Esc/Space/Click.
pub struct MalachorEchoTakeover {
    part: MalachorPart,
    start: Instant,
    paused_at: Option<Instant>,
    paused_total: f64,
    cancelled: bool,
    frames_dir: Option<PathBuf>,
    prefetcher: Option<FramePrefetcher>,
    fps: f64,
    total_frames: usize,
    wav_path: Option<PathBuf>,
    audio_gain: f32,
    audio_preload: Option<std::thread::JoinHandle<Option<Arc<tsl_audio::decode::Pcm>>>>,
    audio_started: bool,
    audio: Option<CinemaAudio>,
    gfx: Option<Gfx>,
    frame_size: (u32, u32),
    last_frame_idx: usize,
    uploaded_frame_idx: usize,
    rgba: Vec<u8>,
}

impl MalachorEchoTakeover {
    pub fn new_with_gain(part: MalachorPart, audio_gain: f32) -> MalachorEchoTakeover {
        let frames_dir = discover_part_frames_dir(part);
        let (fps, total_frames) = detect_part_cadence(part, frames_dir.as_deref());
        let frame_size = frames_dir
            .as_deref()
            .and_then(|d| probe_png_dimensions(&d.join("frame_0001.png")))
            .unwrap_or((FALLBACK_W, FALLBACK_H));
        let wav_path = discover_malachor_wav(part);
        if let Some(dir) = frames_dir.as_deref() {
            println!(
                "malachor cinema: {:?} frames {} ({total_frames} frames @ {fps:.0} fps = {:.1} s, {}x{})",
                part,
                dir.display(),
                total_frames as f64 / fps.max(1.0),
                frame_size.0,
                frame_size.1,
            );
        } else {
            println!(
                "malachor cinema: {:?} using procedural fallback ({total_frames} frames @ {fps:.0} fps)",
                part
            );
        }
        // Start background PNG prefetch pool immediately at frame 0 so frame 0 is already decoded
        // before the first `draw()` call!
        let prefetcher = frames_dir
            .as_ref()
            .map(|dir| FramePrefetcher::spawn(dir.clone(), frame_size, total_frames));
        // Pre-read & decode the stereo WAV asynchronously on a background thread so audio launch
        // on `step()` is instantaneous!
        let audio_preload = if std::env::var_os("TSL_AUDIO_NULL").is_some_and(|v| v == "1") {
            None
        } else {
            wav_path.clone().and_then(|path| {
                std::thread::Builder::new()
                    .name("malachor-cinema-wav".into())
                    .spawn(move || {
                        let bytes = std::fs::read(&path).ok()?;
                        tsl_audio::decode::decode(&bytes).ok().map(Arc::new)
                    })
                    .ok()
            })
        };
        let rgba = vec![0u8; (frame_size.0 * frame_size.1 * 4) as usize];
        MalachorEchoTakeover {
            part,
            start: Instant::now(),
            paused_at: None,
            paused_total: 0.0,
            cancelled: false,
            frames_dir,
            prefetcher,
            fps,
            total_frames,
            wav_path,
            audio_gain: audio_gain.clamp(0.0, 1.0),
            audio_preload,
            audio_started: false,
            audio: None,
            gfx: None,
            frame_size,
            last_frame_idx: usize::MAX,
            uploaded_frame_idx: usize::MAX,
            rgba,
        }
    }

    /// Actual playback duration (seconds) based on the detected frame count and cadence.
    pub fn duration_secs(&self) -> f64 {
        (self.total_frames as f64) / self.fps.max(1.0)
    }

    fn elapsed(&self) -> f64 {
        let now = self.paused_at.unwrap_or_else(Instant::now);
        (now.saturating_duration_since(self.start).as_secs_f64() - self.paused_total).max(0.0)
    }

    fn update_frame(&mut self, frame_idx: usize) {
        if frame_idx == self.last_frame_idx {
            return;
        }
        self.last_frame_idx = frame_idx;
        let loaded = if let Some(ref pre) = self.prefetcher {
            pre.take_frame(frame_idx)
        } else {
            self.frames_dir
                .as_deref()
                .and_then(|dir| load_png_rgba(&dir.join(format!("frame_{:04}.png", frame_idx + 1))))
                .filter(|(w, h, _)| (*w, *h) == self.frame_size)
                .map(|(_, _, px)| px)
        };
        if let Some(pixels) = loaded {
            self.rgba = pixels;
        } else {
            render_procedural_malachor_frame(
                &mut self.rgba,
                self.frame_size.0,
                self.frame_size.1,
                frame_idx,
                self.part,
            );
        }
    }
}

impl Takeover for MalachorEchoTakeover {
    fn step(&mut self) -> bool {
        if !self.audio_started && !self.cancelled {
            self.audio_started = true;
            // Warm the first 6 frames in background (typically <40 ms on 4-8 cores) before
            // starting audio and frame-0 timer so playback starts silky smooth without catch-up drops.
            if let Some(ref pre) = self.prefetcher {
                pre.wait_initial(6, std::time::Duration::from_millis(250));
            }
            // Start cinematic audio strictly AFTER Viewer has flushed Sound::flush_takeover_calls,
            // guaranteeing 0 ms of background music bleed before frame 0!
            let preloaded_pcm = self.audio_preload.take().and_then(|h| h.join().ok()).flatten();
            self.audio = match (preloaded_pcm, self.wav_path.as_deref()) {
                (Some(pcm), Some(path)) => CinemaAudio::open_pcm(pcm, &path.display().to_string(), self.audio_gain),
                (Some(pcm), None) => CinemaAudio::open_pcm(pcm, "preloaded", self.audio_gain),
                (None, Some(path)) => CinemaAudio::open(path, self.audio_gain),
                (None, None) => None,
            };
            self.start = Instant::now();
            self.paused_total = 0.0;
        }
        let dur = (self.total_frames as f64) / self.fps.max(1.0);
        !self.cancelled && self.elapsed() < dur
    }

    fn cancel(&mut self, why: &'static str) {
        if let Some(a) = self.audio.as_mut() {
            a.stop();
        }
        self.audio = None;
        if let Some(pre) = self.prefetcher.as_mut() {
            pre.shutdown();
        }
        println!("malachor echo {:?}: skipped ({why})", self.part);
        self.cancelled = true;
    }

    fn input_event(&mut self, event: u32) {
        if tsl_render::overlay::CANCEL_EVENTS.contains(&event) {
            self.cancel("key");
        }
    }

    fn cancel_all(&mut self, why: &'static str) {
        self.cancel(why);
    }

    fn focus(&mut self, gained: bool) {
        if !gained && self.paused_at.is_none() {
            self.paused_at = Some(Instant::now());
            if let Some(a) = self.audio.as_mut() {
                a.pause();
            }
        } else if gained
            && let Some(p) = self.paused_at.take()
        {
            self.paused_total += p.elapsed().as_secs_f64();
            if let Some(a) = self.audio.as_mut() {
                a.resume();
            }
        }
    }

    fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        size: (u32, u32),
    ) {
        let max_idx = self.total_frames.saturating_sub(1);
        let frame_idx = ((self.elapsed() * self.fps).floor() as usize).min(max_idx);
        self.update_frame(frame_idx);
        let fresh_gfx = self.gfx.is_none();
        let gfx = self
            .gfx
            .get_or_insert_with(|| Gfx::new(device.clone(), queue.clone(), format, self.frame_size));
        // Only upload the 2.78 MB RGBA frame to the GPU when the 30 fps movie frame actually
        // advances (prevents multi-GB/s PCIe upload storms & PNG decoder starvation on high-refresh
        // / unlocked Mailbox swapchains!).
        if fresh_gfx || self.uploaded_frame_idx != frame_idx {
            gfx.upload(&self.rgba);
            self.uploaded_frame_idx = frame_idx;
        }
        gfx.draw(target, size);
    }

    fn finish(mut self: Box<Self>) -> f64 {
        if let Some(a) = self.audio.as_mut() {
            a.stop();
        }
        self.audio = None;
        if let Some(pre) = self.prefetcher.as_mut() {
            pre.shutdown();
        }
        self.elapsed()
    }
}

fn scan_max_frame_number(dir: &std::path::Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut max_n = 0usize;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(s) = name.to_str() else { continue };
        if let Some(stem) = s.strip_prefix("frame_").and_then(|r| r.strip_suffix(".png"))
            && let Ok(n) = stem.parse::<usize>()
        {
            max_n = max_n.max(n);
        }
    }
    max_n
}

fn detect_part_cadence(part: MalachorPart, frames_dir: Option<&std::path::Path>) -> (f64, usize) {
    if let Some(dir) = frames_dir {
        let max_n = scan_max_frame_number(dir);
        if max_n > 0 {
            // Legacy v2..v4 renders ran at 24 fps (528 frames for Part 1 / 360 frames for Part 2).
            // All v5..v20 renders run at 30 fps (e.g. 1200 frames = 40.0 s Part 1, 540 frames = 18.0 s Part 2).
            let legacy_24 = matches!((part, max_n), (MalachorPart::Part1, 528) | (MalachorPart::Part2, 360));
            let fps = if legacy_24 { 24.0 } else { 30.0 };
            return (fps, max_n);
        }
    }
    (DEFAULT_CINEMA_FPS, part.frames_at_fps(DEFAULT_CINEMA_FPS))
}

fn discover_part_frames_dir(part: MalachorPart) -> Option<PathBuf> {
    for media in tsl_render::resources::malachor_media_dirs() {
        let sub = media.join(part.frames_subdir());
        if sub.join("frame_0001.png").is_file() {
            return Some(sub);
        }
        if part == MalachorPart::Part1 && media.join("frame_0001.png").is_file() {
            return Some(media);
        }
    }
    None
}

fn discover_malachor_wav(part: MalachorPart) -> Option<PathBuf> {
    tsl_render::resources::find_malachor_media_file(part.wav_filename())
}

/// Discovers the seamless Mark Griskey-style somber KOTOR II bridge loop (`bridge_malachor_loop.wav`).
pub fn discover_bridge_loop_wav() -> Option<PathBuf> {
    tsl_render::resources::find_malachor_media_file("bridge_malachor_loop.wav")
}

fn probe_png_dimensions(path: &std::path::Path) -> Option<(u32, u32)> {
    let f = std::fs::File::open(path).ok()?;
    let dec = png::Decoder::new(std::io::BufReader::new(f));
    let reader = dec.read_info().ok()?;
    let info = reader.info();
    Some((info.width, info.height))
}

fn load_png_rgba(path: &std::path::Path) -> Option<(u32, u32, Vec<u8>)> {
    let f = std::fs::File::open(path).ok()?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(f));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    Some((info.width, info.height, buf))
}

/// Self-contained procedural 2.35:1 fallback frame (zero text stamps) when external rendered frames are absent.
pub fn render_procedural_malachor_frame(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    frame_idx: usize,
    part: MalachorPart,
) {
    let (w, h) = (width as usize, height as usize);
    let total = part.total_frames().max(1) as f32;
    let t = (frame_idx as f32 / total).clamp(0.0, 1.0);
    let collapse = match part {
        MalachorPart::Part1 => 0.0,
        MalachorPart::Part2 => ((t - 0.13) / 0.65).clamp(0.0, 1.0),
    };

    for px in rgba.chunks_exact_mut(4) {
        px[0] = 4;
        px[1] = 4;
        px[2] = 12;
        px[3] = 255;
    }
    for i in 0..220u32 {
        let sx = ((i.wrapping_mul(7919) ^ 0x5a3c) % width) as usize;
        let sy = ((i.wrapping_mul(4217) ^ 0x19e5) % (height * 2 / 3)) as usize;
        let br = 120 + ((i * 37) % 130) as u8;
        let idx = (sy * w + sx) * 4;
        rgba[idx] = br;
        rgba[idx + 1] = br;
        rgba[idx + 2] = br.saturating_add(15);
    }

    let pcx = w as f32 * 0.5;
    let pcy = h as f32 * 1.48;
    let pr = h as f32 * 0.96;
    for y in (h / 3)..h {
        let dy = y as f32 - pcy;
        for x in 0..w {
            let dx = x as f32 - pcx;
            let d = dx.hypot(dy);
            if d <= pr {
                let rim = ((d / pr - 0.88) / 0.12).clamp(0.0, 1.0);
                let crack_wave = ((dx * 0.045 + dy * 0.03).sin() * (dx * 0.03 - dy * 0.05).cos()).abs();
                let crack = if collapse > 0.05 && crack_wave < 0.06 { collapse } else { 0.0 };
                let r = (18.0 * (1.0 - collapse) + 18.0 * collapse + rim * 70.0 + crack * 210.0).min(255.0) as u8;
                let g = (76.0 * (1.0 - collapse) + 12.0 * collapse + rim * 85.0 + crack * 75.0).min(255.0) as u8;
                let b = (62.0 * (1.0 - collapse) + 28.0 * collapse + rim * 160.0 + crack * 245.0).min(255.0) as u8;
                let idx = (y * w + x) * 4;
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
            }
        }
    }

    for k in 0..6 {
        let shift = t * 48.0;
        let plunge = collapse * collapse * 90.0;
        let rx = (w as f32 * 0.18 + k as f32 * 22.0 + shift * 0.35).min(w as f32 - 16.0);
        let ry = h as f32 * 0.34 + (k as f32 - 2.5) * 14.0 + plunge;
        draw_radial_halo(rgba, w, h, rx, ry, 7.0, [0.22, 0.78, 1.0], 0.85);
        let mx = (w as f32 * 0.82 - k as f32 * 20.0 - shift * 0.45).max(16.0);
        let my = h as f32 * 0.30 + (k as f32 - 2.5) * 16.0 + plunge;
        draw_radial_halo(rgba, w, h, mx, my, 9.0, [1.0, 0.36, 0.08], 0.90);
        if part == MalachorPart::Part1 {
            let bx = rx + ((frame_idx as f32 * 9.0 + k as f32 * 53.0) % (mx - rx).max(12.0));
            draw_segment(rgba, w, h, (bx, ry), (bx + 14.0, my * 0.3 + ry * 0.7), [0.28, 1.0, 0.48], 0.85);
        }
    }

    if collapse > 0.0 {
        let shock_r = 18.0 + collapse * (w as f32 * 0.62);
        draw_thin_ring(rgba, w, h, pcx, h as f32 * 0.56, shock_r, 3.5, [0.76, 0.32, 1.0], 0.88);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_sim::disturbances::{EchoOrigin, PLANET_DXUN, PLANET_KORRIBAN, PLANET_PERAGUS, PLANET_TELOS};

    #[test]
    fn echo_map_overlay_composites_multi_origin_flashpoints_cleanly() {
        let state = GalaxyEchoState {
            origin_planet: PLANET_MALACHOR_V,
            origin_year_bby: 3960,
            origin_magnitude: 10.0,
            malachor_state: 0,
            malachor_polarity: EchoPolarity::DissonantVoid,
            peragus_state: 0,
            disturbances_resolved: 0,
            completed_worlds: 3,
            origins: vec![
                EchoOrigin { planet: PLANET_MALACHOR_V, label: "Malachor V", year_tag: "3960 BBY", magnitude: 10.0, polarity: EchoPolarity::DissonantVoid },
                EchoOrigin { planet: PLANET_KORRIBAN, label: "Korriban", year_tag: "Sith Nexus", magnitude: 7.6, polarity: EchoPolarity::DarkNexus },
                EchoOrigin { planet: PLANET_PERAGUS, label: "Peragus II", year_tag: "3951 BBY", magnitude: 6.8, polarity: EchoPolarity::DissonantVoid },
                EchoOrigin { planet: PLANET_DXUN, label: "Dxun", year_tag: "War Scar", magnitude: 6.4, polarity: EchoPolarity::DarkNexus },
            ],
            planets: vec![],
        };
        let overlay = EchoMapOverlay {
            label: 0x1000,
            active: true,
            force_sight_owned: true,
            state,
            selected_planet: PLANET_MALACHOR_V,
            nodes: vec![
                EchoNode { planet: PLANET_MALACHOR_V, u: 0.27, v: 0.27, intensity: 7.35, polarity: EchoPolarity::DissonantVoid, interactive: true, flashpoint: true, interference_sources: 4 },
                EchoNode { planet: PLANET_KORRIBAN, u: 0.85, v: 0.31, intensity: 7.81, polarity: EchoPolarity::DarkNexus, interactive: false, flashpoint: true, interference_sources: 3 },
                EchoNode { planet: PLANET_PERAGUS, u: 0.18, v: 0.77, intensity: 5.64, polarity: EchoPolarity::DissonantVoid, interactive: false, flashpoint: true, interference_sources: 2 },
                EchoNode { planet: PLANET_TELOS, u: 0.35, v: 0.69, intensity: 5.23, polarity: EchoPolarity::DissonantVoid, interactive: false, flashpoint: false, interference_sources: 2 },
            ],
            resonance: ResonanceOverlayState::default(),
        };
        let (w, h) = (532u32, 214u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        overlay.composite(&mut rgba, w, h, 1.25);

        let sample = |u: f32, v: f32| {
            let x = (u * w as f32) as usize;
            let y = (v * h as f32) as usize;
            let idx = (y * w as usize + x) * 4;
            (rgba[idx], rgba[idx + 1], rgba[idx + 2])
        };
        let mal = sample(0.27, 0.27);
        let kor = sample(0.85, 0.31);
        assert!(mal.2 > 130 && mal.0 > 95, "Malachor V epicenter must glow electric violet: {mal:?}");
        assert!(kor.0 > 110, "Korriban Dark Nexus Flashpoint must flare crimson: {kor:?}");

        let mut rgba_later = vec![0u8; (w * h * 4) as usize];
        overlay.composite(&mut rgba_later, w, h, 2.75);
        assert_ne!(rgba, rgba_later, "Multi-origin Force Echo waves must animate across time");

        // When toggled OFF, the starfield center stays completely untouched (zero Force tint/fires)
        // while only the compact top-left `[F] FORCE SIGHT: OFF` pill is drawn.
        let mut off_overlay = overlay.clone();
        off_overlay.active = false;
        let mut rgba_off = vec![0u8; (w * h * 4) as usize];
        off_overlay.composite(&mut rgba_off, w, h, 1.25);
        let mid_idx = ((h as usize / 2) * w as usize + (w as usize / 2)) * 4;
        assert_eq!(&rgba_off[mid_idx..mid_idx + 3], &[0, 0, 0], "Force Sight OFF must leave starfield untouched");
        let pill_idx = (10 * w as usize + 18) * 4;
        assert!(rgba_off[pill_idx + 2] > 10, "Force Sight OFF must still render subtle clickable toggle pill");
    }

    #[test]
    fn procedural_malachor_cinematic_renders_part1_and_part2() {
        let mut pt1 = vec![0u8; (FALLBACK_W * FALLBACK_H * 4) as usize];
        let mut pt2 = vec![0u8; (FALLBACK_W * FALLBACK_H * 4) as usize];
        render_procedural_malachor_frame(&mut pt1, FALLBACK_W, FALLBACK_H, 12, MalachorPart::Part1);
        render_procedural_malachor_frame(&mut pt2, FALLBACK_W, FALLBACK_H, 300, MalachorPart::Part2);
        assert_ne!(pt1, pt2, "Part 2 collapse must visually diverge from Part 1 orbital battle");
    }

    #[test]
    fn detects_v20_cutscene_cadence_and_durations() {
        assert_eq!(MalachorPart::Part1.duration_secs(), 72.0);
        assert_eq!(MalachorPart::Part2.duration_secs(), 19.0);
        assert_eq!(detect_part_cadence(MalachorPart::Part1, None), (30.0, 2160));
        assert_eq!(detect_part_cadence(MalachorPart::Part2, None), (30.0, 570));
        if let Some(d1) = discover_part_frames_dir(MalachorPart::Part1) {
            let (fps, frames) = detect_part_cadence(MalachorPart::Part1, Some(&d1));
            assert!(fps >= 24.0 && frames >= 528, "unexpected Part1 cadence: ({fps}, {frames}) in {}", d1.display());
        }
        if let Some(d2) = discover_part_frames_dir(MalachorPart::Part2) {
            let (fps, frames) = detect_part_cadence(MalachorPart::Part2, Some(&d2));
            assert!(fps >= 24.0 && frames >= 360, "unexpected Part2 cadence: ({fps}, {frames}) in {}", d2.display());
        }
    }

    #[test]
    fn frame_prefetcher_decodes_frames_in_background_and_handles_seeks() {
        let dir = std::env::temp_dir().join(format!(
            "pr_echo_prefetch_test_{}_{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (w, h) = (8u32, 4u32);
        let total = 12usize;
        for i in 0..total {
            let path = dir.join(format!("frame_{:04}.png", i + 1));
            let f = std::fs::File::create(&path).unwrap();
            let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            let mut data = vec![0u8; (w * h * 4) as usize];
            for px in data.chunks_exact_mut(4) {
                px[0] = (i as u8).wrapping_mul(17);
                px[1] = 200u8.wrapping_sub(i as u8 * 11);
                px[2] = 64;
                px[3] = 255;
            }
            writer.write_image_data(&data).unwrap();
        }
        let mut pre = FramePrefetcher::spawn(dir.clone(), (w, h), total);
        for i in [0usize, 1, 2, 3, 8, 9, 11] {
            let px = pre.take_frame(i).expect("decoded frame");
            assert_eq!(px.len(), (w * h * 4) as usize);
            assert_eq!(px[0], (i as u8).wrapping_mul(17));
            assert_eq!(px[1], 200u8.wrapping_sub(i as u8 * 11));
            assert_eq!(px[3], 255);
        }
        pre.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn malachor_cinema_gain_scales_with_movie_music_and_master_volumes() {
        // Default 85/85/100 stays safely below clipping (~0.36..0.44 instead of loud 0.92).
        let def = malachor_cinema_gain(0.85, 0.85, 1.0);
        assert!(def > 0.25 && def < 0.50, "default cinema gain should sit in -20..-22 LUFS band, got {def}");
        assert_eq!(malachor_cinema_gain(0.0, 0.85, 1.0), 0.0, "muted movie slider must mute cinema");
        assert_eq!(malachor_cinema_gain(0.85, 0.85, 0.0), 0.0, "muted master slider must mute cinema");
        assert!(
            malachor_cinema_gain(0.85, 0.0, 1.0) < def,
            "lowering music slider must lower Malachor score gain"
        );
    }

    fn make_resonance_test_runner() -> Runner {
        let mut server = tsl_sim::server::Server::blank_for_test();
        server.module.name = "003ebo".to_string();
        server.module.entry_area = "003ebo".to_string();
        let defs = tsl_nwscript::nss::Definitions::parse("").unwrap();
        let mut r = Runner::new(server, defs);
        resonance_cascades::ensure_globals(&mut r);
        r
    }

    fn retail_nodes_for_state(state: &GalaxyEchoState) -> Vec<EchoNode> {
        let planets = [
            PLANET_DANTOOINE,
            PLANET_DXUN,
            PLANET_KORRIBAN,
            PLANET_M478,
            PLANET_MALACHOR_V,
            PLANET_NAR_SHADDAA,
            PLANET_ONDERON,
            PLANET_PERAGUS,
            PLANET_TELOS,
            PLANET_CITADEL,
        ];
        planets
            .into_iter()
            .filter_map(|p| {
                let (u, v) = canonical_planet_uv(p)?;
                let echo = state.planet(p);
                Some(EchoNode {
                    planet: p,
                    u,
                    v,
                    intensity: echo.map_or(2.0, |e| e.intensity),
                    polarity: echo.map_or(EchoPolarity::DissonantVoid, |e| e.polarity),
                    interactive: echo.is_some_and(|e| e.interactive_echo),
                    flashpoint: echo.is_some_and(|e| e.flashpoint),
                    interference_sources: echo.map_or(1, |e| e.interference_sources),
                })
            })
            .collect()
    }

    fn save_rgba_png_if_requested(name: &str, w: u32, h: u32, rgba: &[u8]) {
        let Some(dir) = std::env::var_os("PR_DUMP_ECHO_QA_DIR") else {
            return;
        };
        let path = PathBuf::from(dir).join(name);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(f) = std::fs::File::create(&path) {
            let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            if let Ok(mut wr) = enc.write_header() {
                let _ = wr.write_image_data(rgba);
            }
        }
    }

    #[test]
    fn resonance_flashpoints_live_pipeline_renders_dormant_sensed_active_and_palindrome() {
        let (w, h) = (532u32, 214u32);
        let sample_rgb = |buf: &[u8], x: usize, y: usize| -> (u8, u8, u8) {
            let idx = (y * w as usize + x) * 4;
            (buf[idx], buf[idx + 1], buf[idx + 2])
        };

        // 1) PRE-FORCE-SIGHT BASELINE (Dormant rings, G0-T0 Locked, starfield center untouched!)
        let mut r1 = make_resonance_test_runner();
        let _ = faction_bridge::set_rep(&mut r1, FactionId::Exchange, 20);
        faction_bridge::write_raw_u8(
            &mut r1,
            faction_bridge::GLOBAL_TEL_COURT_RULING,
            faction_bridge::COURT_RULING_ITHORIANS,
        );
        let res1 = ResonanceOverlayState::from_runner(&r1);
        assert_eq!(res1.force_sight_origin, ForceSightOrigin::None);
        assert_eq!(res1.goto_status, GotoNetworkStatus::Locked);
        assert!(res1.flashpoints.is_empty(), "No Sensed/Active flashpoints before Force Sight");
        assert!(!res1.dormant.is_empty(), "Dormant rings must populate pre-Force-Sight");

        let state1 = tsl_sim::disturbances::galaxy_echo_state(&r1);
        let ov1 = EchoMapOverlay {
            label: 0x1001,
            active: false,
            force_sight_owned: false,
            nodes: retail_nodes_for_state(&state1),
            state: state1,
            selected_planet: PLANET_TELOS,
            resonance: res1,
        };
        let tip1 = ov1.build_resonance_tooltip().expect("Dormant tooltip present");
        assert_eq!(tip1.header, "[DORMANT] LATENT ECHO");
        assert_eq!(tip1.goto_line, "ECHOES: UNCHARTED");
        assert!(
            !tip1.header.contains("G0-T0")
                && !tip1.ripple_line.contains("G0-T0")
                && !tip1.goto_line.contains("SHADOW NET")
        );
        let mut buf1 = vec![0u8; (w * h * 4) as usize];
        ov1.composite(&mut buf1, w, h, 1.0);
        assert_eq!(sample_rgb(&buf1, w as usize / 2, h as usize / 2), (0, 0, 0));
        // Telos dormant ring at radius ~14px east of (187, 148) must show subtle dim slate-blue pixels!
        let (tx, ty) = ((0.3515 * w as f32) as usize, (0.6916 * h as f32) as usize);
        let ring_lit = (10..=18).any(|dx| sample_rgb(&buf1, tx + dx, ty).2 > 20);
        assert!(ring_lit, "Dormant ring must softly illuminate Telos rim");
        save_rgba_png_if_requested("rust_p1_dormant.png", w, h, &buf1);

        // 2) EARLY FORCE SIGHT (232tel Tank Golem INT >= 16 -> PR_TEL_GOLEM_FSIGHT = 1, NO Visas!)
        let mut r2 = make_resonance_test_runner();
        faction_bridge::write_raw_u8(&mut r2, resonance_cascades::GLOBAL_TEL_GOLEM_FSIGHT, 1);
        let _ = faction_bridge::set_rep(&mut r2, FactionId::Serroco, 22);
        let _ = faction_bridge::set_rep(&mut r2, FactionId::OnderonRoyalists, 28);
        let _ = faction_bridge::set_rep(&mut r2, FactionId::Republic, 30);
        let res2 = ResonanceOverlayState::from_runner(&r2);
        assert_eq!(res2.force_sight_origin, ForceSightOrigin::EarlyTankGolem);
        assert_eq!(res2.goto_status, GotoNetworkStatus::Locked);
        assert!(res2.sensed_count() >= 3, "Early Force Sight must reveal Sensed resonances: {res2:?}");
        assert_eq!(res2.active_count(), 0);
        let state2 = tsl_sim::disturbances::galaxy_echo_state(&r2);
        let ov2 = EchoMapOverlay {
            label: 0x1002,
            active: true,
            force_sight_owned: true,
            nodes: retail_nodes_for_state(&state2),
            state: state2,
            selected_planet: PLANET_CITADEL,
            resonance: res2,
        };
        let tip2 = ov2.build_resonance_tooltip().expect("Sensed tooltip present");
        assert_eq!(tip2.header, "[SENSED] COVERT THREAD", "Pre-G0-T0 sensed node must stay spoiler-free");
        assert!(!tip2.ripple_line.contains("G0-T0") && !tip2.goto_line.contains("G0-T0"));
        let mut buf2 = vec![0u8; (w * h * 4) as usize];
        ov2.composite(&mut buf2, w, h, 0.75);
        let tel_px2 = sample_rgb(&buf2, tx, ty);
        assert!(tel_px2.0 > 80 && tel_px2.1 > 60, "Sensed Telos beacon must glow luminous gold: {tel_px2:?}");
        save_rgba_png_if_requested("rust_p2_early_sensed.png", w, h, &buf2);

        // 3) MIDGAME ACTIVE CAUSAL TETHER ARCS + G0-T0 ACTIVE
        let mut r3 = make_resonance_test_runner();
        faction_bridge::write_raw_u8(&mut r3, tsl_sim::disturbances::GLOBAL_FORCE_SIGHT, 1);
        faction_bridge::write_raw_u8(&mut r3, faction_bridge::GLOBAL_GOTO_UNLOCKED, 1);
        faction_bridge::write_raw_u8(&mut r3, resonance_cascades::GLOBAL_GOTO_DIR_MASK, 0b0000_0011);
        let _ = faction_bridge::set_rep(&mut r3, FactionId::GotoShadowNetwork, 18);
        let _ = faction_bridge::set_rep(&mut r3, FactionId::Exchange, 24);
        let _ = faction_bridge::set_rep(&mut r3, FactionId::Tsf, 30);
        let _ = faction_bridge::set_rep(&mut r3, FactionId::Mandalorians, 24);
        faction_bridge::write_raw_u8(
            &mut r3,
            faction_bridge::GLOBAL_TEL_COURT_RULING,
            faction_bridge::COURT_RULING_ITHORIANS,
        );
        let res3 = ResonanceOverlayState::from_runner(&r3);
        assert_eq!(res3.goto_status, GotoNetworkStatus::Active { score: 18, directives_done: 2 });
        assert!(res3.active_count() >= 4, "Midgame must ignite >= 4 Active cascades");
        assert!(!res3.palindrome_active(), "Palindrome stays Sensed below G0-T0 +35");
        let state3 = tsl_sim::disturbances::galaxy_echo_state(&r3);
        let ov3 = EchoMapOverlay {
            label: 0x1003,
            active: true,
            force_sight_owned: true,
            nodes: retail_nodes_for_state(&state3),
            state: state3,
            selected_planet: PLANET_NAR_SHADDAA,
            resonance: res3,
        };
        let tip3 = ov3.build_resonance_tooltip().expect("Active tooltip present");
        assert_eq!(tip3.header, "[ACTIVE] SYNDICATE ECHO");
        assert_eq!(tip3.route_line, "CITADEL -> NAR SHADDAA");
        assert_eq!(tip3.goto_line, "G0-T0: ACTIVE +18 (2/6)");
        let mut buf3a = vec![0u8; (w * h * 4) as usize];
        let mut buf3b = vec![0u8; (w * h * 4) as usize];
        ov3.composite(&mut buf3a, w, h, 1.10);
        ov3.composite(&mut buf3b, w, h, 2.25);
        assert_ne!(buf3a, buf3b, "Active causal tether arcs & pulses must animate over time");
        // Verify curved causal tether pixels illuminate between Citadel and Nar Shaddaa!
        let tether_lit = (240..310).any(|x| (130..205).any(|y| {
            let (r, g, b) = sample_rgb(&buf3a, x, y);
            r > 45 || g > 45 || b > 65
        }));
        assert!(tether_lit, "Active Citadel <-> Nar Shaddaa causal tether arc must illuminate");
        save_rgba_png_if_requested("rust_p3_midgame_active.png", w, h, &buf3a);

        // Verify canonical Korriban tether arc also resolves & renders cleanly when targeted!
        let kor_ov = EchoMapOverlay {
            label: 0x1005,
            active: true,
            force_sight_owned: true,
            state: ov3.state.clone(),
            selected_planet: PLANET_KORRIBAN,
            nodes: ov3.nodes.clone(),
            resonance: ResonanceOverlayState {
                force_sight_origin: ForceSightOrigin::VisasOrKreia,
                goto_status: GotoNetworkStatus::Active { score: 20, directives_done: 3 },
                flashpoints: vec![ResonanceMapFlashpoint {
                    planet: PLANET_KORRIBAN,
                    origin_planet: PLANET_CITADEL,
                    resonance: ResonanceId::ExchangeBloodFeud,
                    fault_line: CausalFaultLine::SyndicateFaultLine,
                    status: ResonanceStatus::Active,
                    polarity: EchoPolarity::DarkNexus,
                    intensity: 0.85,
                    requires_goto: false,
                    label: "Korriban Dark Nexus Echo",
                    detail: "Dark resonance arcs toward Korriban.",
                    wave7_ripple: None,
                }],
                dormant: Vec::new(),
            },
        };
        let kor_tip = kor_ov.build_resonance_tooltip().expect("Korriban tooltip");
        assert_eq!(kor_tip.route_line, "CITADEL -> KORRIBAN");
        let mut kor_buf = vec![0u8; (w * h * 4) as usize];
        kor_ov.composite(&mut kor_buf, w, h, 1.5);
        let (kx, ky) = ((0.8477 * w as f32) as usize, (0.3131 * h as f32) as usize);
        assert!(sample_rgb(&kor_buf, kx, ky).0 > 80, "Korriban active beacon must illuminate");

        // 4) APEX RES_PALINDROME CONVERGENCE OVER TELOS (G0-T0 Ascendant +38, 6/6 directives)
        let mut r4 = make_resonance_test_runner();
        faction_bridge::write_raw_u8(&mut r4, resonance_cascades::GLOBAL_TEL_GOLEM_FSIGHT, 1);
        faction_bridge::write_raw_u8(&mut r4, tsl_sim::disturbances::GLOBAL_FORCE_SIGHT, 1);
        faction_bridge::write_raw_u8(&mut r4, faction_bridge::GLOBAL_GOTO_UNLOCKED, 1);
        faction_bridge::write_raw_u8(&mut r4, resonance_cascades::GLOBAL_GOTO_DIR_MASK, 0b0011_1111);
        let _ = faction_bridge::set_rep(&mut r4, FactionId::GotoShadowNetwork, 38);
        let _ = faction_bridge::set_rep(&mut r4, FactionId::Exchange, 28);
        let _ = faction_bridge::set_rep(&mut r4, FactionId::Tsf, 34);
        let _ = faction_bridge::set_rep(&mut r4, FactionId::Hutts, 26);
        let _ = faction_bridge::set_rep(&mut r4, FactionId::OnderonRoyalists, 30);
        let _ = faction_bridge::set_rep(&mut r4, FactionId::Mandalorians, 26);
        let _ = faction_bridge::set_rep(&mut r4, FactionId::Republic, 32);
        faction_bridge::write_raw_u8(
            &mut r4,
            faction_bridge::GLOBAL_TEL_COURT_RULING,
            faction_bridge::COURT_RULING_ITHORIANS,
        );
        let res4 = ResonanceOverlayState::from_runner(&r4);
        assert_eq!(res4.force_sight_origin, ForceSightOrigin::Both);
        assert_eq!(res4.goto_status, GotoNetworkStatus::Ascendant { score: 38, directives_done: 6 });
        assert!(res4.palindrome_active(), "Apex RES_PALINDROME must ignite with Ascendant G0-T0 + >=3 Active");
        let state4 = tsl_sim::disturbances::galaxy_echo_state(&r4);
        let ov4 = EchoMapOverlay {
            label: 0x1004,
            active: true,
            force_sight_owned: true,
            nodes: retail_nodes_for_state(&state4),
            state: state4,
            selected_planet: PLANET_TELOS,
            resonance: res4,
        };
        let tip4 = ov4.build_resonance_tooltip().expect("Palindrome tooltip present");
        assert_eq!(tip4.header, "[APEX] TELOS PALINDROME");
        assert_eq!(tip4.route_line, "PERAGUS -> TELOS APEX");
        assert_eq!(tip4.ripple_line, "RIPPLE: RAVAGER SABOTAGE");
        assert_eq!(tip4.goto_line, "G0-T0: ASCENDANT +38 6/6");
        let mut buf4 = vec![0u8; (w * h * 4) as usize];
        ov4.composite(&mut buf4, w, h, 1.85);
        // Verify convergence crown lights up well beyond the standard planet rim around Telos.
        let crown_lit = (20..=30).any(|dx| sample_rgb(&buf4, tx + dx, ty).0 > 80);
        assert!(crown_lit, "Apex RES_PALINDROME convergence crown must encircle Telos");
        save_rgba_png_if_requested("rust_p4_palindrome.png", w, h, &buf4);

        // Edge-case viewport safety: zero panics on tiny & HiDPI viewports
        let mut tiny = vec![0u8; 64 * 32 * 4];
        ov4.composite(&mut tiny, 64, 32, 0.5);
        let mut empty = Vec::new();
        ov4.composite(&mut empty, 0, 0, 0.5);
    }

    #[test]
    fn all_twelve_resonance_tooltips_are_strictly_pure_ascii_bounded_and_spoiler_safe() {
        let base_state = GalaxyEchoState {
            origin_planet: PLANET_MALACHOR_V,
            origin_year_bby: 3960,
            origin_magnitude: 10.0,
            malachor_state: 0,
            malachor_polarity: EchoPolarity::DissonantVoid,
            peragus_state: 0,
            disturbances_resolved: 0,
            completed_worlds: 0,
            origins: Vec::new(),
            planets: Vec::new(),
        };

        for id in ResonanceId::ALL {
            let def = id.def();
            for (status, goto_status) in [
                (ResonanceStatus::Sensed, GotoNetworkStatus::Locked),
                (ResonanceStatus::Sensed, GotoNetworkStatus::Active { score: 15, directives_done: 2 }),
                (ResonanceStatus::Active, GotoNetworkStatus::Ascendant { score: 40, directives_done: 6 }),
            ] {
                let fp = ResonanceMapFlashpoint {
                    planet: def.target_planet,
                    origin_planet: def.origin_planet,
                    resonance: id,
                    fault_line: def.fault_line,
                    status,
                    polarity: def.polarity,
                    intensity: if status == ResonanceStatus::Active { 0.90 } else { 0.50 },
                    requires_goto: def.requires_goto_network,
                    label: if status == ResonanceStatus::Sensed
                        && def.requires_goto_network
                        && matches!(goto_status, GotoNetworkStatus::Locked)
                    {
                        def.fault_line.label()
                    } else {
                        def.title
                    },
                    detail: def.sense_vision,
                    wave7_ripple: None,
                };
                let ov = EchoMapOverlay {
                    label: 0x2000,
                    active: true,
                    force_sight_owned: true,
                    state: base_state.clone(),
                    selected_planet: def.target_planet,
                    nodes: Vec::new(),
                    resonance: ResonanceOverlayState {
                        force_sight_origin: ForceSightOrigin::EarlyTankGolem,
                        goto_status,
                        flashpoints: vec![fp],
                        dormant: Vec::new(),
                    },
                };
                let card = ov.build_resonance_tooltip().expect("tooltip built");
                let all_lines = std::iter::once(&card.header)
                    .chain(card.title_lines.iter())
                    .chain(std::iter::once(&card.source_line))
                    .chain(std::iter::once(&card.route_line))
                    .chain(std::iter::once(&card.ripple_line))
                    .chain(std::iter::once(&card.goto_line));
                for line in all_lines {
                    assert!(line.is_ascii(), "{id:?} non-ASCII line: `{line}`");
                    assert!(line.len() <= 24, "{id:?} line > 24 chars ({}): `{line}`", line.len());
                    assert!(
                        !line.contains("PR_")
                            && !line.contains("RES_")
                            && !line.contains("301NAR")
                            && !line.contains("851NIH"),
                        "{id:?} leaked dev ID in `{line}`"
                    );
                    if status == ResonanceStatus::Sensed
                        && def.requires_goto_network
                        && matches!(goto_status, GotoNetworkStatus::Locked)
                    {
                        assert!(
                            !line.contains("G0-T0") && !line.contains("GOTO"),
                            "{id:?} leaked G0-T0 pre-recruitment in `{line}`"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn wave7_flashpoint_cards_render_accurate_non_inverted_tooltips_and_gate_telos_oppose() {
        let assert_card_bounds = |tag: &str, card: &ResonanceTooltipCard| {
            let all_lines = std::iter::once(&card.header)
                .chain(card.title_lines.iter())
                .chain(std::iter::once(&card.source_line))
                .chain(std::iter::once(&card.route_line))
                .chain(std::iter::once(&card.ripple_line))
                .chain(std::iter::once(&card.goto_line));
            for line in all_lines {
                assert!(line.is_ascii(), "{tag}: non-ASCII line `{line}`");
                assert!(
                    line.len() <= 24,
                    "{tag}: line exceeds 24 chars ({}): `{line}`",
                    line.len()
                );
                assert!(
                    !line.contains("PR_") && !line.contains("RES_"),
                    "{tag}: leaked dev ID in `{line}`"
                );
            }
        };

        let make_overlay = |r: &Runner, selected_planet: i32| -> EchoMapOverlay {
            let res = ResonanceOverlayState::from_runner(r);
            let state = tsl_sim::disturbances::galaxy_echo_state(r);
            EchoMapOverlay {
                label: 0x3000,
                active: true,
                force_sight_owned: true,
                nodes: retail_nodes_for_state(&state),
                state,
                selected_planet,
                resonance: res,
            }
        };

        // 1) Nar Shaddaa SmugglerCover (TSF Hostile <= -25, Exchange friendly >= +10):
        //    MUST show SMUGGLER COVER (NEVER HUNTER AMBUSH!).
        let mut r_nar_cover = make_resonance_test_runner();
        faction_bridge::write_raw_u8(&mut r_nar_cover, resonance_cascades::GLOBAL_TEL_GOLEM_FSIGHT, 1);
        let _ = faction_bridge::set_rep(&mut r_nar_cover, FactionId::Tsf, -30);
        let _ = faction_bridge::set_rep(&mut r_nar_cover, FactionId::Exchange, 12);
        let ov_nar_cover = make_overlay(&r_nar_cover, PLANET_NAR_SHADDAA);
        let tip_nar_cover = ov_nar_cover.build_resonance_tooltip().expect("Nar Shaddaa cover card");
        assert_card_bounds("nar_cover", &tip_nar_cover);
        assert_eq!(tip_nar_cover.header, "[ACTIVE] EMBARGO COVER");
        assert_eq!(tip_nar_cover.source_line, "SRC: CITADEL TSF BAN");
        assert_eq!(tip_nar_cover.route_line, "CITADEL -> NAR SHADDAA");
        assert_eq!(tip_nar_cover.ripple_line, "RIPPLE: SMUGGLER COVER");
        assert!(!tip_nar_cover.ripple_line.contains("HUNTER AMBUSH"));

        // 2) Nar Shaddaa SurchargeAndHunters (TSF Hostile <= -25, unfriendly Exchange/Hutts):
        let mut r_nar_hunt = make_resonance_test_runner();
        faction_bridge::write_raw_u8(&mut r_nar_hunt, resonance_cascades::GLOBAL_TEL_GOLEM_FSIGHT, 1);
        let _ = faction_bridge::set_rep(&mut r_nar_hunt, FactionId::Tsf, -30);
        let _ = faction_bridge::set_rep(&mut r_nar_hunt, FactionId::Exchange, -5);
        let _ = faction_bridge::set_rep(&mut r_nar_hunt, FactionId::Hutts, -5);
        let ov_nar_hunt = make_overlay(&r_nar_hunt, PLANET_NAR_SHADDAA);
        let tip_nar_hunt = ov_nar_hunt.build_resonance_tooltip().expect("Nar Shaddaa surcharge card");
        assert_card_bounds("nar_surcharge", &tip_nar_hunt);
        assert_eq!(tip_nar_hunt.header, "[ACTIVE] HUTT EMBARGO");
        assert_eq!(tip_nar_hunt.source_line, "SRC: CITADEL TSF BAN");
        assert_eq!(tip_nar_hunt.route_line, "CITADEL -> NAR SHADDAA");
        assert_eq!(tip_nar_hunt.ripple_line, "RIPPLE: BOUNTY SURCHARGE");

        // 3) Onderon Iziz Customs Alert (TSF Hostile <= -25):
        //    MUST NEVER claim GRENN DOSSIER while TSF is hostile!
        let ov_ond = make_overlay(&r_nar_hunt, PLANET_ONDERON);
        let tip_ond = ov_ond.build_resonance_tooltip().expect("Onderon customs card");
        assert_card_bounds("onderon_customs", &tip_ond);
        assert_eq!(tip_ond.header, "[ACTIVE] IZIZ CUSTOMS");
        assert_eq!(tip_ond.source_line, "SRC: CITADEL TSF BAN");
        assert_eq!(tip_ond.route_line, "CITADEL -> ONDERON");
        assert_eq!(tip_ond.ripple_line, "RIPPLE: PORT LOCKDOWN");
        assert!(!tip_ond.ripple_line.contains("GRENN DOSSIER"));

        // 4) Dantooine & Korriban Severed Contacts (`PR_THREADS_CUT >= 1`):
        //    Dantooine MUST NEVER show TELOS VERDICT / ECOLOGICAL COURT / FLEET RELAY SYNC!
        //    Korriban MUST NEVER show REFUGEE TIDE / DISPLACED TIDE / HUNTER AMBUSH!
        let mut r_threads = make_resonance_test_runner();
        faction_bridge::write_raw_u8(&mut r_threads, resonance_cascades::GLOBAL_TEL_GOLEM_FSIGHT, 1);
        faction_bridge::write_raw_u8(&mut r_threads, "PR_THREADS_CUT", 2);

        let ov_dan = make_overlay(&r_threads, PLANET_DANTOOINE);
        let tip_dan = ov_dan.build_resonance_tooltip().expect("Dantooine fallout card");
        assert_card_bounds("dantooine_fallout", &tip_dan);
        assert_eq!(tip_dan.header, "[ACTIVE] KHOONDA FALLOUT");
        assert_eq!(tip_dan.source_line, "SRC: SEVERED CONTACTS");
        assert_eq!(tip_dan.route_line, "CITADEL -> DANTOOINE");
        assert_eq!(tip_dan.ripple_line, "RIPPLE: MILITIA LOCKDOWN");
        assert!(!tip_dan.header.contains("TELOS VERDICT"));
        assert!(!tip_dan.source_line.contains("ECOLOGICAL COURT"));
        assert!(!tip_dan.ripple_line.contains("FLEET RELAY SYNC"));

        let ov_kor = make_overlay(&r_threads, PLANET_KORRIBAN);
        let tip_kor = ov_kor.build_resonance_tooltip().expect("Korriban telemetry card");
        assert_card_bounds("korriban_telemetry", &tip_kor);
        assert_eq!(tip_kor.header, "[ACTIVE] VALLEY ALERT");
        assert_eq!(tip_kor.source_line, "SRC: SEVERED CONTACTS");
        assert_eq!(tip_kor.route_line, "CITADEL -> KORRIBAN");
        assert_eq!(tip_kor.ripple_line, "RIPPLE: SITH TELEMETRY");
        assert!(!tip_kor.header.contains("REFUGEE TIDE"));
        assert!(!tip_kor.source_line.contains("DISPLACED TIDE"));
        assert!(!tip_kor.ripple_line.contains("HUNTER AMBUSH"));

        // 5) Telos Oppose-Force Reflection gating:
        //    5a) Un-committed `PR_OPPOSE_FORCE = 1` + Early Force Sight MUST NOT hijack PLANET_TELOS!
        let mut r_opp = make_resonance_test_runner();
        faction_bridge::write_raw_u8(&mut r_opp, resonance_cascades::GLOBAL_TEL_GOLEM_FSIGHT, 1);
        faction_bridge::write_raw_u8(&mut r_opp, "PR_OPPOSE_FORCE", 1);
        let res_opp_uncommitted = ResonanceOverlayState::from_runner(&r_opp);
        assert!(
            !res_opp_uncommitted.flashpoints.iter().any(|fp| matches!(
                fp.wave7_ripple,
                Some((Wave7RippleId::OpposeForceCascadeReflection, _))
            )),
            "un-committed PR_OPPOSE_FORCE must not emit OpposeForceCascadeReflection flashpoint"
        );

        //    5b) Committed `WAVE7_BIT_OPPOSE_REFLECT` emits accurate Force Refusal card (NEVER ORBITAL DEF GRID!).
        faction_bridge::write_raw_u8(
            &mut r_opp,
            resonance_cascades::GLOBAL_RES_EXEC_B,
            resonance_cascades::core::WAVE7_BIT_OPPOSE_REFLECT,
        );
        let ov_tel = make_overlay(&r_opp, PLANET_TELOS);
        let tip_tel = ov_tel.build_resonance_tooltip().expect("Telos force refusal card");
        assert_card_bounds("telos_oppose", &tip_tel);
        assert_eq!(tip_tel.header, "[ACTIVE] FORCE REFUSAL");
        assert_eq!(tip_tel.source_line, "SRC: MATERIAL LEDGER");
        assert_eq!(tip_tel.route_line, "PERAGUS -> TELOS");
        assert_eq!(tip_tel.ripple_line, "RIPPLE: COLD AUDIT");
        assert!(!tip_tel.ripple_line.contains("ORBITAL DEF GRID"));

        // Composite full 532x214 overlay cleanly with Wave 7 cards active (zero panics).
        let mut rgba = vec![0u8; 532 * 214 * 4];
        ov_tel.composite(&mut rgba, 532, 214, 1.25);
        ov_kor.composite(&mut rgba, 532, 214, 1.25);
        assert!(rgba.iter().any(|&b| b > 0));
    }
}
