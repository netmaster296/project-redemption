#!/usr/bin/env python3
"""
Project Redemption -- Phase B/C/D Rule 10 Bespoke Orpheus-3B Voice Acting Pipeline.

Synthesizes, DSP-masters, lip-syncs, and verifies all 26 bespoke non-canonical NPC / AI /
Force-echo lines replacing mismatched/reused VO across:
  - engine/sim/src/phase_b.rs (8 lines):
      * pr_pir_varek::E5..E10  -> pr_pb_vo_var05..pr_pb_vo_var10 (TSF Inspector Varek, dan, clean_studio)
      * pr_pir_zorla::E5       -> pr_pb_vo_zor05                 (Exchange Broker Zorla, jess, bazaar_merchant)
      * pr_pir_beacon::E1      -> pr_pb_vo_bcn01                 (IGBC Telemetry Relay, mia, comlink)
  - engine/sim/src/phase_c.rs (7 lines):
      * pr_tact_holo::E5       -> pr_pc_vo_hol05                 (Mandalorian Wars Tactical Archive, dan, comlink)
      * pr_rift_nar::E2..E7    -> pr_pc_vo_nar02..pr_pc_vo_nar07 (Echo of the Force, leo, force_echo)
  - engine/sim/src/phase_d.rs (11 lines + 5 muted canonical G0-T0/Mandalore nodes):
      * pr_swp_garage::E6..E7  -> pr_pd_vo_swp06..pr_pd_vo_swp07 (Rixx 'Redline' Vorn, zac, ring_announcer)
      * pr_flight_deck::E5..E12, E15 -> pr_pd_vo_flt05..12, 15   (Aegis-9 Tactical Flight Deck AI, tara, comlink)

Strictly observes Rule 10:
  - Zero canonical voice cloning: G0-T0 (pr_flight_deck::E13, E14; pr_g0t0_econ::E0, E1) and
    Mandalore (pr_mndo_trl::E0) are muted to "" (no_vo = 1, sound_exists = 0).
  - Voice & DSP continuity: matches every character's existing Phase B/C/D cast voice and DSP
    preset from tools/voice_factory/phase_{b,c,d}_cast.json and tactical_savant_cast.json.
  - Zero destructive FX: no pitch-shifting, no ring-mod/AM-tremolo, no hard-clipping.
  - 48 kHz 16-bit mono PCM WAV mastered to -17.5 dBFS active RMS, <= -1.56 dBFS peak, 0 clips.
  - Binary Odyssey LIP V1.0 verified against engine/formats/src/lip.rs invariants.
  - Worktree-local output only (refuses external writes unless --allow-external-out is passed).
"""

from __future__ import annotations

import argparse
import json
import math
import re
import struct
import subprocess
import sys
import time
import wave
from pathlib import Path
from typing import Any

import numpy as np

SCRIPT_PATH = Path(__file__).resolve()
REPO_ROOT = SCRIPT_PATH.parent.parent.parent
FACTORY_DIR = REPO_ROOT / "tools" / "voice_factory"
if str(FACTORY_DIR) not in sys.path:
    sys.path.insert(0, str(FACTORY_DIR))

import voice_factory as vf  # noqa: E402

DEFAULT_OUT_DIR = REPO_ROOT / "pack" / "override"
DEFAULT_MANIFEST_OUT = REPO_ROOT / "tools" / "assets" / "phase_bcd_vo_manifest.json"
SR_SNAC = vf.SR_SNAC
SR_OUT = vf.SR_OUT
TARGET_ACTIVE_RMS_DB = -17.5
PEAK_CEILING_LINEAR = 0.835  # <= -1.56 dBFS (strictly below -1.5 dBFS ceiling)


MUTED_CANONICAL_NODES: list[dict[str, str]] = [
    {
        "source_file": "engine/sim/src/phase_d.rs",
        "dialogue_resref": "pr_flight_deck",
        "dialogue_node": "pr_flight_deck::E13",
        "character": "G0-T0 (Canonical Companion)",
        "previous_vo": "303303g0t0001",
        "new_vo": "",
        "policy": "muted_canonical_npc_no_vo_1_sound_exists_0",
    },
    {
        "source_file": "engine/sim/src/phase_d.rs",
        "dialogue_resref": "pr_flight_deck",
        "dialogue_node": "pr_flight_deck::E14",
        "character": "G0-T0 (Canonical Companion)",
        "previous_vo": "003g0t0hk47001",
        "new_vo": "",
        "policy": "muted_canonical_npc_no_vo_1_sound_exists_0",
    },
    {
        "source_file": "engine/sim/src/phase_d.rs",
        "dialogue_resref": "pr_g0t0_econ",
        "dialogue_node": "pr_g0t0_econ::E0",
        "character": "G0-T0 (Canonical Companion)",
        "previous_vo": "303303g0t0001",
        "new_vo": "",
        "policy": "muted_canonical_npc_no_vo_1_sound_exists_0",
    },
    {
        "source_file": "engine/sim/src/phase_d.rs",
        "dialogue_resref": "pr_g0t0_econ",
        "dialogue_node": "pr_g0t0_econ::E1",
        "character": "G0-T0 (Canonical Companion)",
        "previous_vo": "003g0t0hk47001",
        "new_vo": "",
        "policy": "muted_canonical_npc_no_vo_1_sound_exists_0",
    },
    {
        "source_file": "engine/sim/src/phase_d.rs",
        "dialogue_resref": "pr_mndo_trl",
        "dialogue_node": "pr_mndo_trl::E0",
        "character": "Mandalore / Canderous Ordo (Canonical Companion)",
        "previous_vo": "pr_spc_ond",
        "new_vo": "",
        "policy": "muted_canonical_npc_no_vo_1_sound_exists_0",
    },
]


PHASE_BCD_VO_SPEC: list[dict[str, Any]] = [
    # =========================================================================
    # PHASE B (8 lines): Inspector Varek (6), Broker Zorla (1), IGBC Relay (1)
    # =========================================================================
    {
        "resref": "pr_pb_vo_var05",
        "character": "Inspector Varek (TSF Enforcement)",
        "archetype": "tsf_veteran_inspector",
        "module": "202tel",
        "dialogue_resref": "pr_pir_varek",
        "dialogue_node": "pr_pir_varek::E5",
        "source_file": "engine/sim/src/phase_b.rs",
        "voice": "dan",
        "dsp": "clean_studio",
        "temperature": 0.66,
        "seed": 8282,
        "dramatic_stakes": "high_tactical_urgency",
        "acting_direction": (
            "Urgent, authoritative TSF veteran briefing a trusted pilot on live Exchange contraband "
            "frigates moving through the Telos asteroid belt right now. Crisp command focus on "
            "stripping weapons without blowing hulls, rising cleanly on the launch readiness question."
        ),
        "text": (
            "We just tracked two Exchange supply frigates running illegal spice and stolen "
            "Restoration kolto through the asteroid belt outside Telos. They're bristling with "
            "missile launchers, defense turrets, and fighter escorts. Strip their weapons without "
            "blowing the hulls, clear the fighters, and escort the disarmed frigates back to "
            "Citadel Station for TSF arrest -- ready to scramble the Ebon Hawk?"
        ),
        "directed_chunks": [
            (
                "We just tracked two Exchange supply frigates running illegal spice and stolen "
                "Restoration kolto through the asteroid belt outside Telos! They're bristling "
                "with missile launchers, defense turrets, and fighter escorts."
            ),
            (
                "Strip their weapons without blowing the hulls, clear the fighters, and escort "
                "the disarmed frigates back to Citadel Station for TSF arrest! Ready to "
                "scramble the Ebon Hawk?"
            ),
        ],
        "chunk_gap_s": 0.20,
    },
    {
        "resref": "pr_pb_vo_var06",
        "character": "Inspector Varek (TSF Enforcement)",
        "archetype": "tsf_veteran_inspector",
        "module": "202tel",
        "dialogue_resref": "pr_pir_varek",
        "dialogue_node": "pr_pir_varek::E6",
        "source_file": "engine/sim/src/phase_b.rs",
        "voice": "dan",
        "dsp": "clean_studio",
        "temperature": 0.68,
        "seed": 8283,
        "dramatic_stakes": "triumphant_relief",
        "acting_direction": (
            "Energized, genuinely impressed TSF officer praising a clean arrest and intact evidence "
            "after a dangerous orbital operation. Proud punch on the opener, steady warmth on "
            "Citadel Station's debt of gratitude."
        ),
        "text": (
            "Textbook orbital interdiction! Both disarmed Exchange frigates docked cleanly in TSF "
            "detention bays with every crate of evidence intact. Lieutenant Grenn is already "
            "drafting the warrants -- Citadel Station owes you one."
        ),
        "directed_chunks": [
            (
                "Textbook orbital interdiction! Both disarmed Exchange frigates docked cleanly "
                "in TSF detention bays with every crate of evidence intact! Lieutenant Grenn "
                "is already drafting the warrants. Citadel Station owes you one."
            ),
        ],
    },
    {
        "resref": "pr_pb_vo_var07",
        "character": "Inspector Varek (TSF Enforcement)",
        "archetype": "tsf_veteran_inspector",
        "module": "202tel",
        "dialogue_resref": "pr_pir_varek",
        "dialogue_node": "pr_pir_varek::E7",
        "source_file": "engine/sim/src/phase_b.rs",
        "voice": "dan",
        "dsp": "clean_studio",
        "temperature": 0.62,
        "seed": 8107,
        "dramatic_stakes": "high_moral_outrage",
        "acting_direction": (
            "Cold, simmering outrage and disgust from a seasoned cop confronting a ruthless "
            "vigilante who butchered surrendered crews and looted contraband. Flinty accusation "
            "on the vaporized crews, icy finality on the closing warning."
        ),
        "text": (
            "Our orbital scopes saw what you did out in that asteroid belt. You didn't disarm "
            "those frigates -- you vaporized the crews and scooped the illegal Exchange cargo "
            "straight into your own hold! TSF can't prove it in court, but don't expect a medal "
            "on Citadel Station."
        ),
        "directed_chunks": [
            (
                "Our orbital scopes saw what you did out in that asteroid belt. You didn't disarm "
                "those frigates, you vaporized the crews and scooped the illegal Exchange cargo "
                "straight into your own hold! T S F can't prove it in court, but don't expect a "
                "medal on Citadel Station."
            ),
        ],
    },
    {
        "resref": "pr_pb_vo_var08",
        "character": "Inspector Varek (TSF Enforcement)",
        "archetype": "tsf_veteran_inspector",
        "module": "202tel",
        "dialogue_resref": "pr_pir_varek",
        "dialogue_node": "pr_pir_varek::E8",
        "source_file": "engine/sim/src/phase_b.rs",
        "voice": "dan",
        "dsp": "clean_studio",
        "temperature": 0.60,
        "seed": 8108,
        "dramatic_stakes": "measured_respect",
        "acting_direction": (
            "Grounded, slightly gruff Outer Rim lawman reflecting on an unexpected act of mercy. "
            "Natural human candor, weary sigh before acknowledging that mercy still counts out here."
        ),
        "text": (
            "You let the Exchange crews flee the belt instead of gunning them down. Half my squad "
            "wanted collars, yet we still recovered their jettisoned contraband buoys without a "
            "bloodbath. I suppose mercy still counts for something out here."
        ),
        "directed_chunks": [
            (
                "You let the Exchange crews flee the belt instead of gunning them down. Half my "
                "squad wanted collars, yet we still recovered their jettisoned contraband buoys "
                "without a bloodbath. <sigh> I suppose mercy still counts for something out here."
            ),
        ],
    },
    {
        "resref": "pr_pb_vo_var09",
        "character": "Inspector Varek (TSF Enforcement)",
        "archetype": "tsf_veteran_inspector",
        "module": "202tel",
        "dialogue_resref": "pr_pir_varek",
        "dialogue_node": "pr_pir_varek::E9",
        "source_file": "engine/sim/src/phase_b.rs",
        "voice": "dan",
        "dsp": "clean_studio",
        "temperature": 0.62,
        "seed": 8109,
        "dramatic_stakes": "high_awestruck_gravity",
        "acting_direction": (
            "Genuinely stunned, solemn admiration at an unprecedented Force-guided tribunal aboard "
            "a pirate frigate. Quiet awe on the opener, firm conviction recounting rescued captives "
            "and Citadel Code 904 justice, weighty respect at the finish."
        ),
        "text": (
            "By the Force... our boarding cutters just retrieved the Iron Ledger after your "
            "distress beacon. Every captive rescued, the forged-transponder navigator bound with "
            "his own ledger, and the Exchange killers answered under Citadel Code 904 right on "
            "deck. Whatever Force sight you used out there, TSF magistrates are calling it the "
            "cleanest field tribunal in Telos history."
        ),
        "directed_chunks": [
            (
                "By the Force... our boarding cutters just retrieved the Iron Ledger after your "
                "distress beacon. Every captive rescued, the forged-transponder navigator bound "
                "with his own ledger, and the Exchange killers answered under Citadel Code nine "
                "oh four right on deck."
            ),
            (
                "Whatever Force sight you used out there, T S F magistrates are calling it the "
                "cleanest field tribunal in Tell-oss history."
            ),
        ],
        "chunk_gap_s": 0.28,
    },
    {
        "resref": "pr_pb_vo_var10",
        "character": "Inspector Varek (TSF Enforcement)",
        "archetype": "tsf_veteran_inspector",
        "module": "202tel",
        "dialogue_resref": "pr_pir_varek",
        "dialogue_node": "pr_pir_varek::E10",
        "source_file": "engine/sim/src/phase_b.rs",
        "voice": "dan",
        "dsp": "clean_studio",
        "temperature": 0.58,
        "seed": 8287,
        "dramatic_stakes": "grounded_status_update",
        "acting_direction": (
            "Steady, matter-of-fact post-resolution status report from a seasoned TSF inspector. "
            "Grounded satisfaction and alertness without any melodrama."
        ),
        "text": (
            "Word already reached Citadel Station about the Muunilinst routing ledger. The IGBC "
            "piracy trail is blown wide open -- TSF has the shipping lanes on high alert now."
        ),
        "directed_chunks": [
            (
                "Word already reached Citadel Station about the Moonilinst routing ledger. "
                "The IGBC piracy trail is blown wide open. TSF has the shipping lanes on "
                "high alert now."
            ),
        ],
    },
    {
        "resref": "pr_pb_vo_zor05",
        "character": "Broker Zorla (Exchange Freight Syndicate)",
        "archetype": "nar_shaddaa_syndicate_broker",
        "module": "303nar",
        "dialogue_resref": "pr_pir_zorla",
        "dialogue_node": "pr_pir_zorla::E5",
        "source_file": "engine/sim/src/phase_b.rs",
        "voice": "jess",
        "dsp": "bazaar_merchant",
        "temperature": 0.63,
        "seed": 8288,
        "dramatic_stakes": "sharp_underworld_finality",
        "acting_direction": (
            "Street-smart, razor-cool Exchange syndicate broker irritated that a lucrative "
            "blackmail score just evaporated. Slight sardonic edge on smart or reckless, clean "
            "cold finality closing the contract."
        ),
        "text": (
            "You blew the lid off the Muunilinst shell accounts before we could cash in. Smart "
            "play or reckless one -- either way, that ledger's burned and our contract is closed."
        ),
        "directed_chunks": [
            (
                "You blew the lid off the Moonilinst shell accounts before we could cash in. "
                "Smart play or reckless one... either way, that ledger's burned, and our "
                "contract is closed."
            ),
        ],
    },
    {
        "resref": "pr_pb_vo_bcn01",
        "character": "IGBC Encrypted Telemetry Relay",
        "archetype": "encrypted_relay_terminal",
        "module": "502ond",
        "dialogue_resref": "pr_pir_beacon",
        "dialogue_node": "pr_pir_beacon::E1",
        "source_file": "engine/sim/src/phase_b.rs",
        "voice": "mia",
        "dsp": "comlink",
        "temperature": 0.56,
        "seed": 8112,
        "dramatic_stakes": "precise_system_confirmation",
        "acting_direction": (
            "Crisp, composed automated encrypted relay voice matching pr_pir_bcn_lg. Clean, "
            "measured system confirmation with zero melodrama."
        ),
        "text": (
            "Anonymous hyperwave broadcast transmitted across Republic and Outer Rim channels. "
            "InterGalactic Banking Clan Shell Firm Forty-Seven is permanently exposed without "
            "handing leverage to either faction."
        ),
        "directed_chunks": [
            (
                "Anonymous hyperwave broadcast transmitted across Republic and Outer Rim "
                "channels. Intergalactic Banking Clan Shell Firm Forty-Seven is permanently "
                "exposed without handing leverage to either faction."
            ),
        ],
    },
    # =========================================================================
    # PHASE C (7 lines): Tactical Archive (1), Nar Shaddaa Force Rift Echo (6)
    # =========================================================================
    {
        "resref": "pr_pc_vo_hol05",
        "character": "Mandalorian Wars Tactical Archive",
        "archetype": "mandalorian_wars_holoprojector",
        "module": "003ebo",
        "dialogue_resref": "pr_tact_holo",
        "dialogue_node": "pr_tact_holo::E5",
        "source_file": "engine/sim/src/phase_c.rs",
        "voice": "dan",
        "dsp": "comlink",
        "temperature": 0.60,
        "seed": 8382,
        "dramatic_stakes": "high_strategic_culmination",
        "acting_direction": (
            "Deep, commanding military holo-archive voice matching pr_int_done. Crisp tactical "
            "readiness building into ominous strategic gravity as all five Unknown Regions vectors "
            "converge on Trayus Core at Malachor Five."
        ),
        "text": (
            "Tactical Savant protocol active. All five Unknown Regions Force Disturbances have "
            "been charted and sealed--the vector past the Outer Rim converges on Trayus Core at "
            "Malachor V."
        ),
        "directed_chunks": [
            (
                "Tactical Savant protocol active. All five Unknown Regions Force Disturbances "
                "have been charted and sealed. The vector past the Outer Rim converges on "
                "Trayus Core at Malakore Five."
            ),
        ],
    },
    {
        "resref": "pr_pc_vo_nar02",
        "character": "Echo of the Force (Nar Shaddaa)",
        "archetype": "force_disturbance_echo",
        "module": "301nar",
        "dialogue_resref": "pr_rift_nar",
        "dialogue_node": "pr_rift_nar::E2",
        "source_file": "engine/sim/src/phase_c.rs",
        "voice": "leo",
        "dsp": "force_echo",
        "temperature": 0.63,
        "seed": 8406,
        "dramatic_stakes": "high_mythic_revelation",
        "acting_direction": (
            "Haunted, resonant Force-vision narration uncovering the thousand-year Sith exodus "
            "to Dromund Kaas. Impassioned mythic gravity over the blind exodus, dark awe at the "
            "perpetual Force-lightning tempest, chilling weight on the secret war machine."
        ),
        "text": (
            "When Naga Sadow's armada shattered at Korriban and the Republic purged the old Sith "
            "worlds, a remnant of Purebloods and Sith Lords fled beyond the Outer Rim on a "
            "twenty-year blind exodus. They settled the forgotten jungle world of Dromund Kaas, "
            "where dark sorcery tore the atmosphere into a perpetual tempest of Force lightning. "
            "For a thousand years they raised Kaas City and the Dark Temple from storm-drenched "
            "stone, forging an imperial war machine in absolute secrecy."
        ),
        "directed_chunks": [
            (
                "When Naga Saddow's armada shattered at Korriban and the Republic purged "
                "the old Sith worlds, a remnant of Purebloods and Sith Lords fled beyond the "
                "Outer Rim on a twenty-year blind exodus."
            ),
            (
                "They settled the forgotten jungle world of Dromund Kass, where dark sorcery "
                "tore the atmosphere into a perpetual tempest of Force lightning. For a thousand "
                "years they raised Kass City and the Dark Temple from storm-drenched stone, "
                "forging an imperial war machine in absolute secrecy."
            ),
        ],
        "chunk_gap_s": 0.30,
    },
    {
        "resref": "pr_pc_vo_nar03",
        "character": "Echo of the Force (Nar Shaddaa)",
        "archetype": "force_disturbance_echo",
        "module": "301nar",
        "dialogue_resref": "pr_rift_nar",
        "dialogue_node": "pr_rift_nar::E3",
        "source_file": "engine/sim/src/phase_c.rs",
        "voice": "leo",
        "dsp": "force_echo",
        "temperature": 0.63,
        "seed": 8390,
        "dramatic_stakes": "climactic_dread_revelation",
        "acting_direction": (
            "Chilling, deeply urgent Force revelation unmasking the immortal Sith Emperor behind "
            "Nathema, the Mandalorian Wars, and Revan's fall. Measured dread rising to haunting "
            "conviction on the closing warning."
        ),
        "text": (
            "At the heart of Dromund Kaas sits an immortal Sith Emperor who has reigned since the "
            "ashes of Nathema, ruling through a Dark Council of twelve Lords. He did not strike "
            "the Republic head-on; his whispers bent the Mandalorians into invading the Outer Rim "
            "as a probe of Jedi strength, and that same dark current drew Revan and Malak past "
            "Malachor V straight into his citadel. Every ruin since the Mandalorian Wars has been "
            "the prelude to his return."
        ),
        "directed_chunks": [
            (
                "At the heart of Dromund Kass sits an immortal Sith Emperor who has reigned "
                "since the ashes of Nathema, ruling through a Dark Council of twelve Lords."
            ),
            (
                "He did not strike the Republic head-on. His whispers bent the Mandalorians "
                "into invading the Outer Rim as a probe of Jedi strength, and that same dark "
                "current drew Revan and Malak past Malakore Five straight into his citadel. "
                "Every ruin since the Mandalorian Wars has been the prelude to his return."
            ),
        ],
        "chunk_gap_s": 0.30,
    },
    {
        "resref": "pr_pc_vo_nar04",
        "character": "Echo of the Force (Nar Shaddaa)",
        "archetype": "force_disturbance_echo",
        "module": "301nar",
        "dialogue_resref": "pr_rift_nar",
        "dialogue_node": "pr_rift_nar::E4",
        "source_file": "engine/sim/src/phase_c.rs",
        "voice": "leo",
        "dsp": "force_echo",
        "temperature": 0.64,
        "seed": 8214,
        "dramatic_stakes": "high_crucible_temptation",
        "acting_direction": (
            "Visceral, tempestuous Force narration standing inside a living dark side nexus. "
            "Palpable storm pressure, dangerous seductive pull on lightning and fury, turning "
            "steady and resolute on standing unbowed in the tempest."
        ),
        "text": (
            "As the echo deepens, the rift swells into a living dark side nexus--the same "
            "suffocating storm-pressure that crowns the Dark Temple on Dromund Kaas and haunted "
            "the tomb of Freedon Nadd on Dxun. Raw Sith power surges against your senses, "
            "offering to drown every doubt in lightning and fury if you only surrender and bask "
            "in it... or you can stand unbowed in the tempest and rise above its corruption."
        ),
        "directed_chunks": [
            (
                "As the echo deepens, the rift swells into a living dark side nexus... the same "
                "suffocating storm-pressure that crowns the Dark Temple on Droh-mund Kahss and "
                "haunted the tomb of Free-don Nad on Duck-sun."
            ),
            (
                "Raw Sith power surges against your senses, offering to drown every doubt in "
                "lightning and fury if you only surrender and bask in it... or you can stand "
                "unbowed in the tempest, and rise above its corruption."
            ),
        ],
        "chunk_gap_s": 0.30,
    },
    {
        "resref": "pr_pc_vo_nar05",
        "character": "Echo of the Force (Nar Shaddaa)",
        "archetype": "force_disturbance_echo",
        "module": "301nar",
        "dialogue_resref": "pr_rift_nar",
        "dialogue_node": "pr_rift_nar::E5",
        "source_file": "engine/sim/src/phase_c.rs",
        "voice": "leo",
        "dsp": "force_echo",
        "temperature": 0.64,
        "seed": 8215,
        "dramatic_stakes": "high_dark_apotheosis",
        "acting_direction": (
            "Fierce, electric, darkly triumphant Force narration as the Exile embraces the dark "
            "side nexus. Parenthetical RPG stat tags (+1 STR, +1 CHA / +20 Max FP) are omitted "
            "from spoken audio to preserve immersive dramatic prose while matching subtitles."
        ),
        "text": (
            "You open yourself fully to the storm-tainted nexus and bask in the dark side. "
            "Violet static courses through your veins as the legacy of Dromund Kaas floods your "
            "spirit--sharpening your ferocity (+1 STR, +1 CHA) and swelling your command of the "
            "Force (+20 Max FP). The veil lifts from the Smuggler's Moon, and the hidden capital "
            "of the True Sith burns in your mind like a throne waiting to be seized."
        ),
        "directed_chunks": [
            (
                "You open yourself fully to the storm-tainted nexus and bask in the dark side. "
                "Violet static courses through your veins as the legacy of Droh-mund Kahss "
                "floods your spirit, sharpening your ferocity and swelling your command of the "
                "Force."
            ),
            (
                "The veil lifts from the Smuggler's Moon, and the hidden capital of the True "
                "Sith burns in your mind like a throne waiting to be seized."
            ),
        ],
        "chunk_gap_s": 0.28,
    },
    {
        "resref": "pr_pc_vo_nar06",
        "character": "Echo of the Force (Nar Shaddaa)",
        "archetype": "force_disturbance_echo",
        "module": "301nar",
        "dialogue_resref": "pr_rift_nar",
        "dialogue_node": "pr_rift_nar::E6",
        "source_file": "engine/sim/src/phase_c.rs",
        "voice": "leo",
        "dsp": "force_echo",
        "temperature": 0.61,
        "seed": 8216,
        "dramatic_stakes": "high_luminous_resolve",
        "acting_direction": (
            "Noble, unshakeable Light Side resolve as the storm breaks harmlessly against the "
            "Exile. Calm luminous clarity turning solemnly watchful over the coming threat to "
            "the Republic. Parenthetical stat tags omitted from spoken prompt."
        ),
        "text": (
            "You stand unmoved as the dark tempest breaks harmlessly against your resolve, rising "
            "above the nexus rather than yielding to its hunger. Refusing the Emperor's siren "
            "call leaves your mind crystalline and unclouded (+2 WIS, +20 Max FP). The veil lifts "
            "from the Smuggler's Moon, revealing Dromund Kaas not as a temptation, but as a "
            "coming darkness the Republic must be warned against."
        ),
        "directed_chunks": [
            (
                "You stand unmoved as the dark tempest breaks harmlessly against your resolve, "
                "rising above the nexus rather than yielding to its hunger. Refusing the "
                "Emperor's siren call leaves your mind crystalline and unclouded."
            ),
            (
                "The veil lifts from the Smuggler's Moon, revealing Droh-mund Kahss not as a "
                "temptation, but as a coming darkness the Republic must be warned against."
            ),
        ],
        "chunk_gap_s": 0.28,
    },
    {
        "resref": "pr_pc_vo_nar07",
        "character": "Echo of the Force (Nar Shaddaa)",
        "archetype": "force_disturbance_echo",
        "module": "301nar",
        "dialogue_resref": "pr_rift_nar",
        "dialogue_node": "pr_rift_nar::E7",
        "source_file": "engine/sim/src/phase_c.rs",
        "voice": "leo",
        "dsp": "force_echo",
        "temperature": 0.60,
        "seed": 8394,
        "dramatic_stakes": "centered_undivided_stillness",
        "acting_direction": (
            "Centered, meditative, sovereign calm in the eye of the lightning storm. Unhurried "
            "poise landing with quiet steel on leaving your will entirely your own. Parenthetical "
            "stat tags omitted from spoken prompt."
        ),
        "text": (
            "You breathe through the lightning without craving its fire or fearing its shadow, "
            "meeting the nexus in Malachor's stillness (+1 WIS, +1 CON, +15 Max FP). The echo "
            "settles into quiet clarity, fixing the dead hyperlanes to Dromund Kaas in memory "
            "while leaving your will entirely your own."
        ),
        "directed_chunks": [
            (
                "You breathe through the lightning without craving its fire or fearing its "
                "shadow, meeting the nexus in Malakore's stillness. The echo settles into "
                "quiet clarity, fixing the dead hyperlanes to Dromund Kass in memory while "
                "leaving your will entirely your own."
            ),
        ],
    },
    # =========================================================================
    # PHASE D (11 lines): Swoop Pit Chief Rixx Vorn (2), Aegis-9 Flight Deck (9)
    # =========================================================================
    {
        "resref": "pr_pd_vo_swp06",
        "character": "Rixx 'Redline' Vorn (Swoop Pit Chief)",
        "archetype": "swoop_grand_prix_tuner",
        "module": "swoop_garage",
        "dialogue_resref": "pr_swp_garage",
        "dialogue_node": "pr_swp_garage::E6",
        "source_file": "engine/sim/src/phase_d.rs",
        "voice": "zac",
        "dsp": "ring_announcer",
        "temperature": 0.65,
        "seed": 8306,
        "dramatic_stakes": "high_octane_pit_hype",
        "acting_direction": (
            "Electrified, gritty swoop track announcer and chief tuner hyping the Master Class "
            "Overdrive Gauntlet. Fast, punchy trackside adrenaline matching pr_swp_go and pr_swp_chmp."
        ),
        "text": (
            "Welcome to the Master Class Overdrive Gauntlet! Gear Six unlocked, moving crimson "
            "plasma sweepers live on the lanes, and the Phantom Ace is setting blistering par "
            "times. Pick your circuit!"
        ),
        "directed_chunks": [
            (
                "Welcome to the Master Class Overdrive Gauntlet! Gear Six unlocked, moving "
                "crimson plasma sweepers live on the lanes, and the Phantom Ace is setting "
                "blistering par times. Pick your circuit!"
            ),
        ],
    },
    {
        "resref": "pr_pd_vo_swp07",
        "character": "Rixx 'Redline' Vorn (Swoop Pit Chief)",
        "archetype": "swoop_grand_prix_tuner",
        "module": "swoop_garage",
        "dialogue_resref": "pr_swp_garage",
        "dialogue_node": "pr_swp_garage::E7",
        "source_file": "engine/sim/src/phase_d.rs",
        "voice": "zac",
        "dsp": "ring_announcer",
        "temperature": 0.65,
        "seed": 8307,
        "dramatic_stakes": "peak_championship_adrenaline",
        "acting_direction": (
            "Fired-up championship sendoff for the 900 km/h no-limits Apex Overdrive gauntlet. "
            "Razor-edged excitement and daring grit, roaring finish on true Swoop Legend."
        ),
        "text": (
            "No speed limiters, no mercy -- Apex Overdrive! Nine hundred kilometers an hour "
            "through banked tunnels packed with high-speed plasma walls. Show the galaxy what a "
            "true Swoop Legend looks like!"
        ),
        "directed_chunks": [
            (
                "No speed limiters, no mercy! Apex Overdrive! Nine hundred kilometers an hour "
                "through banked tunnels packed with high-speed plasma walls. Show the galaxy "
                "what a true Swoop Legend looks like!"
            ),
        ],
    },
    {
        "resref": "pr_pd_vo_flt05",
        "character": "Aegis-9 Tactical Flight Deck AI",
        "archetype": "ship_tactical_flight_ai",
        "module": "003ebo",
        "dialogue_resref": "pr_flight_deck",
        "dialogue_node": "pr_flight_deck::E5",
        "source_file": "engine/sim/src/phase_d.rs",
        "voice": "tara",
        "dsp": "comlink",
        "temperature": 0.58,
        "seed": 8315,
        "dramatic_stakes": "grounded_deck_briefing",
        "acting_direction": (
            "Composed, crisp ship tactical AI briefing the Ebon Hawk Special Weapons Bay. "
            "Routine interactive bay status with zero melodrama; avoids speaking dynamic credit "
            "numbers or OWNED flags that vary per player save."
        ),
        "text": (
            "Ebon Hawk Special Weapons Bay. Standard racks auto-rearm FREE before every sortie! "
            "Unlock advanced AC8 ordnance: QAAM High-Agility Anti-Ace Missiles | Heavy Ion Pulse "
            "Disruptor Cannon."
        ),
        "directed_chunks": [
            (
                "Ebon Hawk special weapons bay online. Standard ordnance racks auto-rearm free "
                "before every sortie. Select advanced high-agility anti-ace missiles or the "
                "heavy ion pulse disruptor cannon for installation."
            ),
        ],
    },
    {
        "resref": "pr_pd_vo_flt06",
        "character": "Aegis-9 Tactical Flight Deck AI",
        "archetype": "ship_tactical_flight_ai",
        "module": "003ebo",
        "dialogue_resref": "pr_flight_deck",
        "dialogue_node": "pr_flight_deck::E6",
        "source_file": "engine/sim/src/phase_d.rs",
        "voice": "tara",
        "dsp": "comlink",
        "temperature": 0.58,
        "seed": 8316,
        "dramatic_stakes": "grounded_deck_briefing",
        "acting_direction": (
            "Crisp, grounded tactical AI systems readout for the Ebon Hawk Parts & Systems Bay. "
            "Clean technical articulation across all four subsystems; avoids speaking dynamic tier "
            "or credit counters."
        ),
        "text": (
            "Ebon Hawk Tactical Parts & Systems Bay. Ion Drives | Laser Coils & Turrets | "
            "Deflector Shields | Quick-Lock Avionics."
        ),
        "directed_chunks": [
            (
                "Ebon Hawk tactical parts and systems bay online. Ion drives, laser coils and "
                "turrets, deflector shields, and quick-lock targeting avionics are ready for "
                "upgrade."
            ),
        ],
    },
    {
        "resref": "pr_pd_vo_flt07",
        "character": "Aegis-9 Tactical Flight Deck AI",
        "archetype": "ship_tactical_flight_ai",
        "module": "003ebo",
        "dialogue_resref": "pr_flight_deck",
        "dialogue_node": "pr_flight_deck::E7",
        "source_file": "engine/sim/src/phase_d.rs",
        "voice": "tara",
        "dsp": "comlink",
        "temperature": 0.58,
        "seed": 8317,
        "dramatic_stakes": "crisp_confirmation",
        "acting_direction": (
            "Snappy, reassuring post-upgrade confirmation from the flight deck AI. Clean, "
            "grounded professionalism with zero fluff."
        ),
        "text": "Hardware installed and flight-tested, General. All Ebon Hawk systems green.",
        "directed_chunks": [
            "Hardware installed and flight-tested, General. All Ebon Hawk systems green.",
        ],
    },
    {
        "resref": "pr_pd_vo_flt08",
        "character": "Aegis-9 Tactical Flight Deck AI",
        "archetype": "ship_tactical_flight_ai",
        "module": "003ebo",
        "dialogue_resref": "pr_flight_deck",
        "dialogue_node": "pr_flight_deck::E8",
        "source_file": "engine/sim/src/phase_d.rs",
        "voice": "tara",
        "dsp": "comlink",
        "temperature": 0.60,
        "seed": 8318,
        "dramatic_stakes": "alert_ops_briefing",
        "acting_direction": (
            "Alert, purposeful tactical operations readout opening the Outer Rim contracts "
            "holo-board. Crisp pronunciation across all five planetary sectors."
        ),
        "text": (
            "Outer Rim Bounty & Sidequest Holo-Board online, General. Five live multi-faction "
            "contracts active -- discover contracts on Telos, Nar Shaddaa, Onderon, Dxun, and "
            "Dantooine to unlock them directly on the Galaxy Map!"
        ),
        "directed_chunks": [
            (
                "Outer Rim bounty and sidequest holo-board online, General. Five live "
                "multi-faction contracts active. Discover contracts on Tell-oss, Nar Shah-dah, "
                "On-der-on, Duck-sun, and Dan-too-een to unlock them directly on the Galaxy Map!"
            ),
        ],
    },
    {
        "resref": "pr_pd_vo_flt09",
        "character": "Aegis-9 Tactical Flight Deck AI",
        "archetype": "ship_tactical_flight_ai",
        "module": "003ebo",
        "dialogue_resref": "pr_flight_deck",
        "dialogue_node": "pr_flight_deck::E9",
        "source_file": "engine/sim/src/phase_d.rs",
        "voice": "tara",
        "dsp": "comlink",
        "temperature": 0.65,
        "seed": 8496,
        "dramatic_stakes": "high_combat_launch",
        "acting_direction": (
            "Urgent, charged launch-control dispatch scrambling into live-fire Mandalorian "
            "war-drills over Dxun. Sharp vector lock and crisp intensity over the heavy fleet manifest."
        ),
        "text": (
            "Vector locked: Dxun High Orbit! Neo-Crusader Davaab fighters, Basilisk war droids, "
            "a Jehavey'ir frigate, and a Kandosii dreadnought await live-fire combat drills!"
        ),
        "directed_chunks": [
            (
                "Vector locked, Ducksun High Orbit! Neo-Crusader Davab fighters, Basilisk "
                "war droids, a Jehaveer frigate, and a Kandosee dreadnought await "
                "live-fire combat drills!"
            ),
        ],
    },
    {
        "resref": "pr_pd_vo_flt10",
        "character": "Aegis-9 Tactical Flight Deck AI",
        "archetype": "ship_tactical_flight_ai",
        "module": "003ebo",
        "dialogue_resref": "pr_flight_deck",
        "dialogue_node": "pr_flight_deck::E10",
        "source_file": "engine/sim/src/phase_d.rs",
        "voice": "tara",
        "dsp": "comlink",
        "temperature": 0.63,
        "seed": 8497,
        "dramatic_stakes": "high_combat_launch",
        "acting_direction": (
            "Sharp, alert combat intercept dispatch into Hutt Space. Taut urgency on the escaping "
            "yacht and crisp caution warning of Cartel interceptors."
        ),
        "text": (
            "Vector locked: Hutt Space! A gilded Minstrel-class Hutt pleasure yacht is slipping "
            "past customs under Chelandion heavy cruiser escort. Watch for Cartel interceptors!"
        ),
        "directed_chunks": [
            (
                "Vector locked, Hutt Space! A gilded Minstrel-class Hutt pleasure yacht is "
                "slipping past customs under Kelandion heavy cruiser escort. Watch for "
                "Cartel interceptors!"
            ),
        ],
    },
    {
        "resref": "pr_pd_vo_flt11",
        "character": "Aegis-9 Tactical Flight Deck AI",
        "archetype": "ship_tactical_flight_ai",
        "module": "003ebo",
        "dialogue_resref": "pr_flight_deck",
        "dialogue_node": "pr_flight_deck::E11",
        "source_file": "engine/sim/src/phase_d.rs",
        "voice": "tara",
        "dsp": "comlink",
        "temperature": 0.64,
        "seed": 8321,
        "dramatic_stakes": "high_ambush_combat_launch",
        "acting_direction": (
            "Tense, high-alert tactical warning as G0-T0's stealth fleet drops cloak in the "
            "Nar Shaddaa Shadow Sector. Sharp adrenaline spike on decloaking and decisive "
            "combat clearance at the end."
        ),
        "text": (
            "Vector locked: Nar Shaddaa Shadow Sector! G0-T0's stealth-plated Vision command "
            "yacht and obsidian-gold Exchange Enforcers just dropped cloak. Engage at will!"
        ),
        "directed_chunks": [
            (
                "Vector locked, Nar Shah-dah Shadow Sector! Go-Toe's stealth-plated Vision "
                "command yacht and obsidian-gold Exchange Enforcers just dropped cloak. Engage "
                "at will!"
            ),
        ],
    },
    {
        "resref": "pr_pd_vo_flt12",
        "character": "Aegis-9 Tactical Flight Deck AI",
        "archetype": "ship_tactical_flight_ai",
        "module": "003ebo",
        "dialogue_resref": "pr_flight_deck",
        "dialogue_node": "pr_flight_deck::E12",
        "source_file": "engine/sim/src/phase_d.rs",
        "voice": "tara",
        "dsp": "comlink",
        "temperature": 0.66,
        "seed": 8499,
        "dramatic_stakes": "high_rescue_combat_launch",
        "acting_direction": (
            "Urgent emergency scramble dispatch to save a Republic Swiftsure battleship and "
            "commercial convoy taking fire along the Corellian Trade Spine. Passionate military "
            "urgency on under ambush and commanding finish on Move to intercept!"
        ),
        "text": (
            "Vector locked: Corellian Trade Spine! A Republic Swiftsure heavy battleship and "
            "commercial tanker convoy are under ambush by Sith and Exchange raiders. Move to "
            "intercept!"
        ),
        "directed_chunks": [
            (
                "Vector locked, Corellian Trade Spine! A Republic Swiftsure heavy battleship "
                "and commercial tanker convoy are under ambush by Sith and Exchange raiders! "
                "Move to intercept!"
            ),
        ],
    },
    {
        "resref": "pr_pd_vo_flt15",
        "character": "Aegis-9 Tactical Flight Deck AI",
        "archetype": "ship_tactical_flight_ai",
        "module": "003ebo",
        "dialogue_resref": "pr_flight_deck",
        "dialogue_node": "pr_flight_deck::E15",
        "source_file": "engine/sim/src/phase_d.rs",
        "voice": "tara",
        "dsp": "comlink",
        "temperature": 0.62,
        "seed": 8325,
        "dramatic_stakes": "high_tactical_launch_briefing",
        "acting_direction": (
            "Alert, focused combat launch briefing into the Telos Outer Asteroid Belt. Sharp "
            "opening vector lock transitioning into clear tactical command over the multi-path "
            "engagement options."
        ),
        "text": (
            "Vector locked: Telos Outer Asteroid Belt! TSF intelligence confirms two armed "
            "Exchange supply frigates hauling illegal contraband under fighter escort. Disarm "
            "their turrets and missile launchers for TSF arrest, plunder the cargo, let enemies "
            "flee, or spare fleeing fighters and board the frigate for Force-Sight justice!"
        ),
        "directed_chunks": [
            (
                "Vector locked, Tell-oss Outer Asteroid Belt! T S F intelligence confirms two "
                "armed Exchange supply frigates hauling illegal contraband under fighter escort."
            ),
            (
                "Disarm their turrets and missile launchers for T S F arrest, plunder the cargo, "
                "let enemies flee, or spare fleeing fighters and board the frigate for "
                "Force-Sight justice!"
            ),
        ],
        "chunk_gap_s": 0.24,
    },
]


def _normalize_and_master(x: np.ndarray, sr: int = SR_OUT) -> np.ndarray:
    """Master active speech to -17.5 dBFS RMS, peak <= -1.56 dBFS, 8 ms raised-cosine fades."""
    peak_raw = float(np.max(np.abs(x))) if x.size else 0.0
    active = np.abs(x) > (peak_raw * 0.03 + 1e-6)
    rms = (
        float(np.sqrt(np.mean(x[active] ** 2)))
        if np.any(active)
        else float(np.sqrt(np.mean(x ** 2)) + 1e-9)
    )
    target_rms = 10.0 ** (TARGET_ACTIVE_RMS_DB / 20.0)
    if rms > 1e-6:
        x = x * (target_rms / rms)

    peak = float(np.max(np.abs(x))) if x.size else 0.0
    if peak > PEAK_CEILING_LINEAR:
        x = x * (PEAK_CEILING_LINEAR / peak)

    fade_n = min(int(sr * 0.008), x.size // 4)
    if fade_n > 1:
        ramp = 0.5 * (1.0 - np.cos(np.linspace(0.0, math.pi, fade_n, dtype=np.float32)))
        x[:fade_n] *= ramp
        x[-fade_n:] *= ramp[::-1]

    return x.astype(np.float32)


def apply_phase_bcd_character_dsp(audio_24k: np.ndarray, preset: str) -> np.ndarray:
    """
    Resample 24 kHz SNAC audio cleanly to 48 kHz and apply character DSP matching each
    character's existing Phase B/C/D voice_factory preset.
    ZERO pitch-shifting, ZERO ring-modulation, ZERO hard-clipping.
    """
    allowed = {"clean_studio", "bazaar_merchant", "comlink", "force_echo", "ring_announcer"}
    if preset not in allowed:
        raise ValueError(f"Unknown Phase B/C/D DSP preset: {preset!r}")
    x = vf.apply_dsp(audio_24k, preset, add_chime=False, pitch_ratio=1.0)
    return _normalize_and_master(x, SR_OUT)


def estimate_k_weighted_lufs(samples: np.ndarray, sr: int = SR_OUT) -> float:
    """ITU-R BS.1770-4 K-weighted integrated loudness approximation on 48 kHz mono audio."""
    from scipy import signal

    if samples.size == 0:
        return -99.0
    x = samples.astype(np.float64)
    b1 = np.array([1.53512485958697, -2.69169618940638, 1.19839281085285], dtype=np.float64)
    a1 = np.array([1.0, -1.69065929318241, 0.73248077421585], dtype=np.float64)
    b2 = np.array([1.0, -2.0, 1.0], dtype=np.float64)
    a2 = np.array([1.0, -1.99004745483398, 0.99007225036621], dtype=np.float64)
    y = signal.lfilter(b2, a2, signal.lfilter(b1, a1, x))

    win = min(y.size, int(sr * 0.400))
    hop = max(1, int(sr * 0.100))
    energies: list[float] = []
    pos = 0
    while pos + win <= y.size:
        seg = y[pos : pos + win]
        e = float(np.mean(seg * seg))
        if e > 10.0 ** ((-70.0 + 0.691) / 10.0):
            energies.append(e)
        pos += hop
    if not energies:
        mean_e = float(np.mean(y * y)) + 1e-12
        return -0.691 + 10.0 * math.log10(mean_e)
    abs_mean = float(np.mean(energies))
    rel_thresh = abs_mean * (10.0 ** (-10.0 / 10.0))
    gated = [e for e in energies if e >= rel_thresh] or energies
    return -0.691 + 10.0 * math.log10(float(np.mean(gated)) + 1e-12)


def _synthesize_single_chunk(
    sess: Any,
    resref: str,
    voice: str,
    directed_chunk: str,
    temp: float,
    base_seed: int,
    model: str,
    ollama_url: str,
    takes: int,
    wps: float = 2.55,
) -> tuple[np.ndarray, int]:
    """Synthesize one natural-length sentence chunk via Orpheus-3B + SNAC ONNX."""
    words = max(3, len(re.findall(r"[A-Za-z0-9']+", directed_chunk)))
    expected_s = max(1.1, words / wps)
    min_s = max(0.70, expected_s * 0.52)
    max_s = max(4.2, expected_s * 1.75 + 1.8)
    num_predict = int(min(3800, max(640, int(expected_s * 145) + 360)))
    prompt = vf.build_orpheus_prompt(voice, directed_chunk)

    best_audio: np.ndarray | None = None
    best_score = 1e9
    best_seed = base_seed
    last_err: Exception | None = None
    good_takes = 0
    max_attempts = max(3, takes * 2)

    for t_idx in range(max_attempts):
        seed = base_seed + t_idx * 43
        try:
            tokens = vf.ollama_generate_tokens(
                prompt, model, ollama_url, temp, 0.92, 1.12, seed, num_predict
            )
            l0, l1, l2 = vf.deinterleave_snac(tokens)
            out = sess.run(
                None,
                {"audio_codes.0": l0, "audio_codes.1": l1, "audio_codes.2": l2},
            )[0]
            raw = np.asarray(out, dtype=np.float32).reshape(-1)
            trimmed = vf.trim_silence(raw, SR_SNAC, thresh_db=-44.0, pad_ms=48.0)
            dur = float(trimmed.size) / float(SR_SNAC)
            rms = float(np.sqrt(np.mean(trimmed * trimmed)) + 1e-9)
            if rms < 0.004 or dur < 0.55:
                raise ValueError(f"take {t_idx + 1} too quiet/short ({dur:.2f}s, rms={rms:.4f})")

            penalty = 0.0
            if dur < min_s:
                penalty += (min_s - dur) * 6.0
            if dur > max_s:
                penalty += (dur - max_s) * 6.0
            score = abs(dur - expected_s) + penalty
            if score < best_score:
                best_score = score
                best_audio = trimmed
                best_seed = seed
            if penalty == 0.0:
                good_takes += 1
                if good_takes >= max(1, takes):
                    break
        except Exception as exc:
            last_err = exc
            print(f"  [retry] {resref} attempt {t_idx + 1}/{max_attempts} (seed {seed}): {exc}", flush=True)

    if best_audio is None:
        raise RuntimeError(f"All {takes} takes failed for {resref}: {last_err}")

    return best_audio, best_seed


def synthesize_line(
    sess: Any,
    item: dict[str, Any],
    model: str,
    ollama_url: str,
    takes: int,
    seed_offset: int,
) -> tuple[np.ndarray, float, list[int]]:
    """Synthesize all sentence chunks, match intra-line RMS, stitch naturally, apply DSP."""
    resref = item["resref"]
    voice = item["voice"]
    temp = float(item["temperature"])
    base_seed = int(item["seed"]) + int(seed_offset)
    chunks = list(item["directed_chunks"])
    gap_s = float(item.get("chunk_gap_s", 0.28))

    # Speaking rate heuristic calibrated by voice/archetype
    wps = 2.35 if item["dsp"] == "force_echo" else (2.75 if item["dsp"] == "ring_announcer" else 2.55)

    part_audios: list[np.ndarray] = []
    used_seeds: list[int] = []
    for c_idx, chunk_text in enumerate(chunks):
        chunk_seed = base_seed + c_idx * 101
        raw_24k, seed_used = _synthesize_single_chunk(
            sess,
            f"{resref}[{c_idx}]",
            voice,
            chunk_text,
            temp,
            chunk_seed,
            model,
            ollama_url,
            takes,
            wps=wps,
        )
        # Level-match chunks before stitching so multi-sentence narration never jumps in volume.
        c_rms = float(np.sqrt(np.mean(raw_24k * raw_24k)) + 1e-9)
        if c_rms > 1e-5:
            raw_24k = raw_24k * (0.12 / c_rms)
        fade = min(int(SR_SNAC * 0.010), raw_24k.size // 4)
        if fade > 1:
            ramp = 0.5 * (1.0 - np.cos(np.linspace(0.0, math.pi, fade, dtype=np.float32)))
            raw_24k[:fade] *= ramp
            raw_24k[-fade:] *= ramp[::-1]
        part_audios.append(raw_24k.astype(np.float32))
        used_seeds.append(int(seed_used))

    if len(part_audios) == 1:
        stitched_24k = part_audios[0]
    else:
        gap = np.zeros(int(SR_SNAC * gap_s), dtype=np.float32)
        pieces: list[np.ndarray] = []
        for idx, p in enumerate(part_audios):
            if idx > 0:
                pieces.append(gap)
            pieces.append(p)
        stitched_24k = np.concatenate(pieces)

    final_wav = apply_phase_bcd_character_dsp(stitched_24k, item["dsp"])
    return final_wav, float(final_wav.size) / float(SR_OUT), used_seeds


def verify_wav_and_lip(
    wav_path: Path,
    lip_path: Path,
    resref: str,
    spoken_text: str,
) -> dict[str, Any]:
    """Exact WAV + engine/formats/src/lip.rs (`Lip::parse` + `Lip::curve(0.0)`) binary QC."""
    errors: list[str] = []
    if not vf.VALID_RESREF_RE.match(resref):
        errors.append(f"invalid resref {resref!r}")
    if not wav_path.is_file():
        errors.append(f"missing wav: {wav_path}")
    if not lip_path.is_file():
        errors.append(f"missing lip: {lip_path}")
    if errors:
        raise ValueError("; ".join(errors))

    with wave.open(str(wav_path), "rb") as wf:
        ch = wf.getnchannels()
        sw = wf.getsampwidth()
        sr = wf.getframerate()
        raw_bytes = wf.readframes(wf.getnframes())

    if ch != 1:
        errors.append(f"expected mono WAV, got {ch} channels")
    if sw != 2:
        errors.append(f"expected 16-bit PCM WAV, got {sw * 8}-bit")
    if sr != SR_OUT:
        errors.append(f"expected {SR_OUT} Hz WAV, got {sr} Hz")

    pcm = np.frombuffer(raw_bytes, dtype=np.int16)
    samples = pcm.astype(np.float32) / 32767.0
    duration_s = float(pcm.size) / float(sr) if sr > 0 else 0.0
    peak_lin = float(np.max(np.abs(samples))) if samples.size else 0.0
    peak_db = 20.0 * math.log10(max(peak_lin, 1e-9))
    rms_all = float(np.sqrt(np.mean(samples * samples))) if samples.size else 0.0
    rms_db = 20.0 * math.log10(max(rms_all, 1e-9))
    active_mask = np.abs(samples) > (peak_lin * 0.03 + 1e-6)
    active_rms = (
        float(np.sqrt(np.mean(samples[active_mask] ** 2)))
        if np.any(active_mask)
        else rms_all
    )
    active_rms_db = 20.0 * math.log10(max(active_rms, 1e-9))
    lufs = estimate_k_weighted_lufs(samples, sr)
    clipped_samples = int(np.sum((pcm >= 32767) | (pcm <= -32768)))

    if peak_db > -1.49:
        errors.append(f"peak {peak_db:.2f} dBFS exceeds -1.5 dBFS ceiling")
    if clipped_samples > 0:
        errors.append(f"detected {clipped_samples} clipped PCM16 samples")
    if not (-20.0 <= active_rms_db <= -15.5):
        errors.append(f"active RMS {active_rms_db:.2f} dBFS out of [-20.0, -15.5] range")

    clean_spoken = re.sub(r"<[^>]+>", " ", spoken_text)
    words = max(3, len(re.findall(r"[A-Za-z0-9']+", clean_spoken)))
    wps_actual = float(words) / max(duration_s, 1e-6)
    if duration_s < 1.0:
        errors.append(f"suspiciously short duration {duration_s:.2f}s for {words} words")
    if wps_actual < 0.95 or wps_actual > 5.2:
        errors.append(
            f"speech rate {wps_actual:.2f} words/s outside sanity bounds [0.95, 5.20] "
            f"({words} words in {duration_s:.2f}s)"
        )

    lip_data = lip_path.read_bytes()
    if len(lip_data) < 16 or lip_data[:8] != b"LIP V1.0":
        errors.append("LIP header is not 'LIP V1.0'")
        lip_length = 0.0
        lip_count = 0
    else:
        lip_length, lip_count = struct.unpack_from("<fI", lip_data, 8)
        expected_size = 16 + lip_count * 5
        if len(lip_data) != expected_size:
            errors.append(f"LIP byte length {len(lip_data)} != expected {expected_size}")
        if not math.isfinite(lip_length) or lip_length <= 0.0:
            errors.append(f"invalid LIP length {lip_length}")
        if abs(lip_length - duration_s) > 0.002:
            errors.append(f"LIP length {lip_length:.4f}s disagrees with WAV {duration_s:.4f}s")
        if lip_count < 4:
            errors.append(f"LIP has too few keyframes ({lip_count} < 4)")

        keys: list[tuple[float, int]] = []
        for idx in range(lip_count):
            off = 16 + idx * 5
            if off + 5 <= len(lip_data):
                kt, ks = struct.unpack_from("<fB", lip_data, off)
                keys.append((kt, ks))
        if keys:
            if keys[0][0] != 0.0 or keys[0][1] != 0:
                errors.append(f"LIP first key must be (0.0, 0), got {keys[0]!r}")
            last_ratio = float(keys[-1][0]) / float(lip_length) if lip_length > 0 else 0.0
            if not (0.99999 < last_ratio < 1.00001):
                errors.append(
                    f"LIP last key ratio {last_ratio:.7f} fails Lip::curve (0.99999, 1.00001)"
                )
            if keys[-1][1] != 0:
                errors.append(f"LIP last key shape must be 0 (neutral), got {keys[-1][1]}")
            for idx in range(1, len(keys)):
                if not (keys[idx][0] > keys[idx - 1][0]):
                    errors.append(
                        f"LIP timestamps non-monotonic at key {idx}: "
                        f"{keys[idx - 1][0]} -> {keys[idx][0]}"
                    )
                    break
            for idx, (_, shape) in enumerate(keys):
                if shape > 15:
                    errors.append(f"LIP key {idx} shape {shape} > 15")
                    break

    if errors:
        raise ValueError(f"QC failed for {resref}: " + "; ".join(errors))

    return {
        "duration_s": round(duration_s, 4),
        "sample_rate_hz": sr,
        "channels": ch,
        "bits_per_sample": sw * 8,
        "peak_db": round(peak_db, 2),
        "rms_db": round(rms_db, 2),
        "active_rms_db": round(active_rms_db, 2),
        "approx_lufs": round(lufs, 2),
        "clipped_samples": clipped_samples,
        "word_count": words,
        "words_per_sec": round(wps_actual, 2),
        "lip_keyframes": lip_count,
        "lip_length_s": round(lip_length, 4),
        "lip_bytes": len(lip_data),
        "wav_bytes": wav_path.stat().st_size,
        "wav_valid": True,
        "lip_valid": True,
    }


def build_audition_reel(
    wav_entries: list[tuple[str, Path]],
    out_mp3: Path,
    gap_s: float = 0.55,
    bitrate: str = "192k",
) -> list[dict[str, Any]]:
    ffmpeg = vf.find_ffmpeg()
    if not ffmpeg:
        raise RuntimeError("ffmpeg not found on PATH")
    gap = np.zeros(int(SR_OUT * gap_s), dtype=np.float32)
    chunks: list[np.ndarray] = []
    cue_sheet: list[dict[str, Any]] = []
    cursor_s = 0.0

    for resref, wav_path in wav_entries:
        with wave.open(str(wav_path), "rb") as wf:
            raw = (
                np.frombuffer(wf.readframes(wf.getnframes()), dtype=np.int16).astype(np.float32)
                / 32767.0
            )
        dur_s = float(raw.size) / float(SR_OUT)
        cue_sheet.append(
            {
                "resref": resref,
                "start_s": round(cursor_s, 3),
                "end_s": round(cursor_s + dur_s, 3),
                "duration_s": round(dur_s, 3),
            }
        )
        chunks.append(raw)
        chunks.append(gap)
        cursor_s += dur_s + gap_s

    out_mp3.parent.mkdir(parents=True, exist_ok=True)
    tmp_wav = out_mp3.with_suffix(".tmp.wav")
    vf.write_wav_pcm16(tmp_wav, np.concatenate(chunks), SR_OUT)
    res = subprocess.run(
        [
            ffmpeg,
            "-y",
            "-i",
            str(tmp_wav),
            "-ac",
            "1",
            "-ar",
            str(SR_OUT),
            "-b:a",
            bitrate,
            str(out_mp3),
        ],
        capture_output=True,
        text=True,
    )
    tmp_wav.unlink(missing_ok=True)
    if res.returncode != 0:
        raise RuntimeError(f"ffmpeg failed: {res.stderr}")
    return cue_sheet


def write_manifest(
    manifest_path: Path,
    out_dir: Path,
    entries: list[dict[str, Any]],
    model: str,
) -> None:
    try:
        rel_out = out_dir.resolve().relative_to(REPO_ROOT.resolve()).as_posix()
    except ValueError:
        rel_out = out_dir.as_posix()

    node_map: dict[str, dict[str, Any]] = {}
    for row in entries:
        node_map[row["dialogue_node"]] = {
            "wav_resref": row["wav_resref"],
            "lip_resref": row["lip_resref"],
            "dramatic_stakes": row["dramatic_stakes"],
            "duration_s": row["duration_s"],
            "peak_db": row["peak_db"],
            "rms_db": row["rms_db"],
            "active_rms_db": row["active_rms_db"],
            "approx_lufs": row["approx_lufs"],
            "lip_keyframes": row["lip_keyframes"],
        }

    payload = {
        "schema_version": 1,
        "pack": "phase_bcd_rule10_vo",
        "engine_voice_dir": rel_out,
        "model": model,
        "sample_rate_hz": SR_OUT,
        "bits_per_sample": 16,
        "channels": 1,
        "target_active_rms_db": TARGET_ACTIVE_RMS_DB,
        "peak_ceiling_db": -1.5,
        "line_count": len(entries),
        "muted_canonical_count": len(MUTED_CANONICAL_NODES),
        "muted_canonical_nodes": MUTED_CANONICAL_NODES,
        "dialogue_node_map": node_map,
        "lines": entries,
    }
    text = json.dumps(payload, indent=2, ensure_ascii=True) + "\n"
    manifest_path.parent.mkdir(parents=True, exist_ok=True)
    manifest_path.write_bytes(text.encode("ascii"))


def main() -> int:
    ap = argparse.ArgumentParser(
        description="Project Redemption Phase B/C/D Rule 10 Bespoke VO Pipeline"
    )
    ap.add_argument("--out-dir", type=Path, default=DEFAULT_OUT_DIR)
    ap.add_argument("--manifest-out", type=Path, default=DEFAULT_MANIFEST_OUT)
    ap.add_argument("--reel", type=Path, default=None)
    ap.add_argument("--model", default=vf.ORPHEUS_MODEL_DEFAULT)
    ap.add_argument("--ollama-url", default=vf.OLLAMA_URL_DEFAULT)
    ap.add_argument("--snac-onnx", default=None)
    ap.add_argument("--takes", type=int, default=2)
    ap.add_argument("--seed-offset", type=int, default=0)
    ap.add_argument("--temp-override", type=float, default=None)
    ap.add_argument("--only", nargs="*")
    ap.add_argument("--skip-existing", action="store_true")
    ap.add_argument("--verify-only", action="store_true")
    ap.add_argument("--allow-external-out", action="store_true")
    args = ap.parse_args()

    out_dir = args.out_dir.resolve()
    if not args.allow_external_out:
        try:
            out_dir.relative_to(REPO_ROOT.resolve())
        except ValueError as exc:
            raise SystemExit(
                f"ERROR: refusing to write outside worktree ({out_dir} not under {REPO_ROOT})"
            ) from exc

    only_set = set(args.only) if args.only else None
    sess = None
    if not args.verify_only:
        import onnxruntime as ort

        snac_path = vf.find_snac_onnx(args.snac_onnx)
        sess = ort.InferenceSession(str(snac_path), providers=["CPUExecutionProvider"])
        print(
            f"phase_bcd_vo: SNAC={snac_path.name} | Ollama={args.model} | "
            f"out={out_dir} | takes={args.takes}"
        )

    seed_record: dict[str, list[int]] = {}
    if args.manifest_out.is_file():
        try:
            prev = json.loads(args.manifest_out.read_text(encoding="ascii"))
            for row in prev.get("lines", []):
                if "wav_resref" in row and "used_seeds" in row:
                    seed_record[row["wav_resref"]] = [int(s) for s in row["used_seeds"]]
        except Exception:
            pass

    t0 = time.time()
    manifest_rows: list[dict[str, Any]] = []
    wav_entries: list[tuple[str, Path]] = []

    for idx, spec in enumerate(PHASE_BCD_VO_SPEC, 1):
        resref = spec["resref"]
        wav_path = out_dir / f"{resref}.wav"
        lip_path = out_dir / f"{resref}.lip"
        wav_entries.append((resref, wav_path))
        directed_joined = " ".join(spec["directed_chunks"])

        should_synth = (
            (not args.verify_only)
            and (only_set is None or resref in only_set)
            and (not (args.skip_existing and wav_path.is_file() and lip_path.is_file()))
        )

        used_seeds = seed_record.get(resref, [int(spec["seed"])])
        if should_synth:
            item = dict(spec)
            if args.temp_override is not None:
                item["temperature"] = float(args.temp_override)
            line_t0 = time.time()
            final_wav, _dur, used_seeds = synthesize_line(
                sess,
                item,
                args.model,
                args.ollama_url,
                args.takes,
                args.seed_offset,
            )
            vf.write_wav_pcm16(wav_path, final_wav, SR_OUT)
            vf.generate_lip_v1(final_wav, SR_OUT, lip_path)
            synth_elapsed = time.time() - line_t0
        else:
            synth_elapsed = 0.0

        if wav_path.is_file() and lip_path.is_file():
            qc = verify_wav_and_lip(wav_path, lip_path, resref, directed_joined)
            status = f"synth {synth_elapsed:.1f}s" if should_synth else "verified"
            print(
                f"[{idx:02d}/{len(PHASE_BCD_VO_SPEC):02d}] {resref:<16} "
                f"{qc['duration_s']:5.2f}s | rms={qc['rms_db']:6.2f}dB "
                f"act={qc['active_rms_db']:6.2f}dB lufs={qc['approx_lufs']:6.2f} "
                f"peak={qc['peak_db']:6.2f}dB lip={qc['lip_keyframes']:3d}k "
                f"wps={qc['words_per_sec']:4.2f} seeds={used_seeds} ({status})"
            )
            manifest_rows.append(
                {
                    "wav_resref": resref,
                    "lip_resref": resref,
                    "wav_file": f"{resref}.wav",
                    "lip_file": f"{resref}.lip",
                    "character": spec["character"],
                    "archetype": spec["archetype"],
                    "module": spec["module"],
                    "dialogue_resref": spec["dialogue_resref"],
                    "dialogue_node": spec["dialogue_node"],
                    "source_file": spec["source_file"],
                    "voice": spec["voice"],
                    "dsp_preset": spec["dsp"],
                    "dramatic_stakes": spec["dramatic_stakes"],
                    "acting_direction": spec["acting_direction"],
                    "temperature": float(spec["temperature"]),
                    "used_seeds": [int(s) for s in used_seeds],
                    "text": spec["text"],
                    "directed": directed_joined,
                    "directed_chunks": list(spec["directed_chunks"]),
                    **qc,
                }
            )
        else:
            print(f"[{idx:02d}/{len(PHASE_BCD_VO_SPEC):02d}] {resref:<16} (not generated yet)")

    if len(manifest_rows) == len(PHASE_BCD_VO_SPEC):
        write_manifest(args.manifest_out, out_dir, manifest_rows, args.model)
        print(f"phase_bcd_vo: wrote pure-ASCII manifest -> {args.manifest_out}")

        if args.reel:
            cues = build_audition_reel(wav_entries, args.reel)
            kb = args.reel.stat().st_size / 1024.0
            print(f"phase_bcd_vo: built 192 kbps MP3 audition reel -> {args.reel} ({kb:.1f} KB)")
            for c in cues:
                print(
                    f"  cue {c['resref']:<16} {c['start_s']:6.2f}s .. {c['end_s']:6.2f}s "
                    f"({c['duration_s']:5.2f}s)"
                )

    print(f"phase_bcd_vo: finished in {time.time() - t0:.1f}s")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
