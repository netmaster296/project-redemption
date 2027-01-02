// Copyright (c) 2026-2027 Jack Thomas Mann, Jr. All Rights Reserved.
// SPDX-License-Identifier: LicenseRef-Proprietary

//! Reusable, game-agnostic thought processing, ideological clash, and shattered-will
//! combat consequence engine (`pr-thought-cabinet`).
//!
//! This crate depends strictly on the Rust standard library (`std`) and contains zero
//! game-specific lore, renderer, or persistence-file assumptions so it can be shared
//! across distinct RPG projects behind thin domain adapters.

pub mod cabinet;
pub mod clash;
pub mod shattered_will;

pub use cabinet::{
    CabinetError, CabinetEvent, DEFAULT_BASE_SLOTS, DEFAULT_MAX_SLOTS, DissonancePair,
    DissonanceReport, HARD_MAX_SLOTS, MAX_CLASH_CONVICTION, MAX_ID_LEN, MAX_REPUDIATION_STRAIN,
    MAX_REQUIRED_PROGRESS, MIN_CLASH_CONVICTION, MIN_REQUIRED_PROGRESS, OwnedThoughtId,
    REGEN_DELTA_MAX, REGEN_DELTA_MIN, STAT_MOD_MAX, STAT_MOD_MIN, StatModifiers, ThoughtCabinet,
    ThoughtDefinition, ThoughtId, ThoughtState, is_valid_ascii_text, is_valid_identifier,
};
pub use clash::{
    ClashError, ClashMove, ClashRoll, ClashRoundRecord, ClashVerdict, CreedPillar,
    DEFAULT_MAX_CLASH_ROUNDS, IdeologicalClash, MAX_ATTACK_PRESSURE, MAX_PILLAR_DIFFICULTY,
    MIN_ATTACK_PRESSURE, MIN_PILLAR_DIFFICULTY, OpponentCreed, OpponentCreedRegistry,
};
pub use shattered_will::{
    MAX_EFFECT_LABEL_LEN, MAX_OPPONENT_AGGRESSION_BONUS, MAX_OPPONENT_DAMAGE_MULT,
    MAX_PARRY_WINDOW_MULT, MAX_POISE_STABILITY_MULT, MAX_RESOURCE_REGEN_MULT,
    MAX_WILL_SAVE_PENALTY, MIN_OPPONENT_AGGRESSION_BONUS, MIN_OPPONENT_DAMAGE_MULT,
    MIN_PARRY_WINDOW_MULT, MIN_POISE_STABILITY_MULT, MIN_RESOURCE_REGEN_MULT,
    MIN_WILL_SAVE_PENALTY, ShatteredWillEffect, ShatteredWillError, ShatteredWillProfile,
    ShatteredWillSeverity,
};

#[cfg(test)]
mod tests {
    use super::*;

    const THOUGHT_STOIC: ThoughtId = ThoughtId("stoic_endurance");
    const THOUGHT_TYRANT: ThoughtId = ThoughtId("iron_tyrant");
    const THOUGHT_MERCY: ThoughtId = ThoughtId("civic_mercy");
    const THOUGHT_SKEPTIC: ThoughtId = ThoughtId("empirical_skeptic");

    fn build_sample_cabinet() -> ThoughtCabinet {
        let mut cab = ThoughtCabinet::with_default_slots();

        let stoic = ThoughtDefinition::new(THOUGHT_STOIC.as_str(), "Stoic Endurance", 10.0)
            .unwrap()
            .with_summaries(
                "Hardship need not decide your character.",
                "Suppressing fatigue stiffens reflexes.",
                "Measured patience outlasts panic and pain.",
            )
            .with_wrestling_modifiers(StatModifiers {
                attack_bonus: -1,
                presence_bonus: -1,
                ..StatModifiers::default()
            })
            .with_internalized_modifiers(StatModifiers {
                resolve_bonus: 2,
                poise_bonus: 2,
                clash_conviction_bonus: 3,
                ..StatModifiers::default()
            })
            .with_dialogue_tags(["tag_stoic", "tag_endurance"])
            .with_contradicts([THOUGHT_TYRANT.as_str()])
            .unwrap()
            .with_synergizes_with([THOUGHT_MERCY.as_str()])
            .unwrap()
            .with_repudiation_will_cost(3);

        let tyrant = ThoughtDefinition::new(THOUGHT_TYRANT.as_str(), "Iron Tyrant", 12.0)
            .unwrap()
            .with_summaries(
                "Order survives only when fear keeps hands still.",
                "Suspicion narrows counsel.",
                "Unflinching command crushes hesitation.",
            )
            .with_wrestling_modifiers(StatModifiers {
                insight_bonus: -2,
                ..StatModifiers::default()
            })
            .with_internalized_modifiers(StatModifiers {
                attack_bonus: 3,
                presence_bonus: 2,
                resource_regen_delta: -0.05,
                ..StatModifiers::default()
            })
            .with_dialogue_tags(["tag_tyrant", "tag_dominion"])
            .with_contradicts([THOUGHT_STOIC.as_str(), THOUGHT_MERCY.as_str()])
            .unwrap()
            .with_repudiation_will_cost(4);

        let mercy = ThoughtDefinition::new(THOUGHT_MERCY.as_str(), "Civic Mercy", 8.0)
            .unwrap()
            .with_summaries(
                "A shelter built for strangers steadies the whole district.",
                "Pulling blows costs tempo.",
                "Steadfast stewardship rallies allies.",
            )
            .with_wrestling_modifiers(StatModifiers {
                attack_bonus: -1,
                ..StatModifiers::default()
            })
            .with_internalized_modifiers(StatModifiers {
                presence_bonus: 2,
                resource_regen_delta: 0.10,
                clash_conviction_bonus: 2,
                ..StatModifiers::default()
            })
            .with_dialogue_tags(["tag_mercy", "tag_steward"])
            .with_contradicts([THOUGHT_TYRANT.as_str()])
            .unwrap()
            .with_synergizes_with([THOUGHT_STOIC.as_str()])
            .unwrap()
            .with_repudiation_will_cost(2);

        let skeptic = ThoughtDefinition::new(THOUGHT_SKEPTIC.as_str(), "Empirical Skeptic", 6.0)
            .unwrap()
            .with_summaries(
                "Verify the ledger before trusting the sermon.",
                "Second-guessing slows commitment.",
                "Clear evidence dismantles dogma.",
            )
            .with_wrestling_modifiers(StatModifiers {
                resolve_bonus: -1,
                ..StatModifiers::default()
            })
            .with_internalized_modifiers(StatModifiers {
                intellect_bonus: 3,
                insight_bonus: 2,
                clash_conviction_bonus: 2,
                ..StatModifiers::default()
            })
            .with_dialogue_tags(["tag_evidence", "tag_skeptic"])
            .with_repudiation_will_cost(2);

        cab.register_definition(stoic).unwrap();
        cab.register_definition(tyrant).unwrap();
        cab.register_definition(mercy).unwrap();
        cab.register_definition(skeptic).unwrap();
        cab
    }

    fn build_iron_warden_creed() -> OpponentCreed {
        let p1 = CreedPillar::new("inevitable_fear", "Inevitable Fear", 8, 13)
            .unwrap()
            .with_weakness_tags(["tag_stoic", "tag_mercy"])
            .with_counter_tags(["tag_tyrant"]);
        let p2 = CreedPillar::new("broken_oath", "Broken Oath", 8, 14)
            .unwrap()
            .with_weakness_tags(["tag_evidence", "tag_endurance"])
            .with_counter_tags(["tag_dominion"]);
        let p3 = CreedPillar::new("hollow_crown", "Hollow Crown", 9, 15)
            .unwrap()
            .with_weakness_tags(["tag_steward", "tag_skeptic"])
            .with_counter_tags(["tag_tyrant"]);

        let profile = ShatteredWillProfile {
            label: "Crushed Conviction".to_string(),
            base_will_save_penalty: -6,
            base_resource_regen_mult: 0.50,
            base_poise_stability_mult: 0.60,
            base_parry_window_mult: 0.70,
            base_opponent_damage_mult: 1.30,
            base_opponent_aggression_bonus: 0.30,
        };

        OpponentCreed::new(
            "iron_warden",
            "Creed of the Iron Warden",
            vec![p1, p2, p3],
            4,
            profile,
        )
        .unwrap()
    }

    #[test]
    fn lifecycle_wrestling_to_internalized_and_dialogue_tags() {
        let mut cab = build_sample_cabinet();
        assert_eq!(cab.slot_cap(), 3);
        assert_eq!(cab.used_slots(), 0);
        assert!(!cab.has_dialogue_tag("tag_stoic"));

        let ev = cab.spark(THOUGHT_STOIC.as_str()).unwrap();
        assert_eq!(
            ev,
            CabinetEvent::ThoughtSparked {
                id: THOUGHT_STOIC.to_owned_id().unwrap()
            }
        );
        assert_eq!(cab.state(THOUGHT_STOIC.as_str()), Some(ThoughtState::Sparked));
        assert_eq!(cab.used_slots(), 0);

        let ev = cab.begin_internalizing(THOUGHT_STOIC.as_str()).unwrap();
        assert_eq!(
            ev,
            CabinetEvent::InternalizationStarted {
                id: THOUGHT_STOIC.to_owned_id().unwrap(),
                required: 10.0,
            }
        );
        assert_eq!(cab.used_slots(), 1);
        assert!(!cab.has_dialogue_tag("tag_stoic"));

        // Temporary wrestling penalties apply while processing.
        let mods_wrestling = cab.effective_modifiers();
        assert_eq!(mods_wrestling.attack_bonus, -1);
        assert_eq!(mods_wrestling.presence_bonus, -1);
        assert_eq!(mods_wrestling.resolve_bonus, 0);

        let evs = cab.advance_progress(4.5).unwrap();
        assert_eq!(evs.len(), 1);
        assert_eq!(
            cab.state(THOUGHT_STOIC.as_str()),
            Some(ThoughtState::Internalizing {
                progress: 4.5,
                required: 10.0
            })
        );
        assert!((cab.state(THOUGHT_STOIC.as_str()).unwrap().completion_ratio() - 0.45).abs() < 1e-4);

        let evs = cab.advance_progress(6.0).unwrap();
        assert_eq!(
            evs,
            vec![CabinetEvent::ThoughtInternalized {
                id: THOUGHT_STOIC.to_owned_id().unwrap()
            }]
        );
        assert!(cab.is_internalized(THOUGHT_STOIC.as_str()));
        assert!(cab.has_dialogue_tag("tag_stoic"));
        assert!(cab.has_dialogue_tag("TAG_ENDURANCE"));

        // Permanent internalized boons replace temporary wrestling trade-offs.
        let mods_final = cab.effective_modifiers();
        assert_eq!(mods_final.attack_bonus, 0);
        assert_eq!(mods_final.resolve_bonus, 2);
        assert_eq!(mods_final.poise_bonus, 2);
        assert_eq!(mods_final.clash_conviction_bonus, 3);
    }

    #[test]
    fn slot_limits_and_unlock_scaling() {
        let mut cab = build_sample_cabinet();
        for id in [
            THOUGHT_STOIC.as_str(),
            THOUGHT_TYRANT.as_str(),
            THOUGHT_MERCY.as_str(),
            THOUGHT_SKEPTIC.as_str(),
        ] {
            cab.spark(id).unwrap();
        }
        cab.begin_internalizing(THOUGHT_STOIC.as_str()).unwrap();
        cab.begin_internalizing(THOUGHT_MERCY.as_str()).unwrap();
        cab.begin_internalizing(THOUGHT_SKEPTIC.as_str()).unwrap();
        assert_eq!(cab.used_slots(), 3);
        assert_eq!(cab.free_slots(), 0);

        // 4th slotted thought blocked until slot is unlocked.
        let err = cab.begin_internalizing(THOUGHT_TYRANT.as_str()).unwrap_err();
        assert_eq!(err, CabinetError::NoFreeSlots { used: 3, cap: 3 });

        assert_eq!(
            cab.unlock_slot().unwrap(),
            CabinetEvent::SlotUnlocked { new_slot_cap: 4 }
        );
        cab.begin_internalizing(THOUGHT_TYRANT.as_str()).unwrap();
        assert_eq!(cab.used_slots(), 4);

        assert_eq!(
            cab.unlock_slot().unwrap(),
            CabinetEvent::SlotUnlocked { new_slot_cap: 5 }
        );
        assert_eq!(
            cab.unlock_slot().unwrap(),
            CabinetEvent::SlotUnlocked { new_slot_cap: 6 }
        );
        assert_eq!(
            cab.unlock_slot().unwrap_err(),
            CabinetError::SlotCapReached { max_slots: 6 }
        );
    }

    #[test]
    fn synergy_dissonance_and_repudiation_strain() {
        let mut cab = build_sample_cabinet();
        cab.spark(THOUGHT_STOIC.as_str()).unwrap();
        cab.spark(THOUGHT_MERCY.as_str()).unwrap();
        cab.spark(THOUGHT_TYRANT.as_str()).unwrap();

        cab.begin_internalizing(THOUGHT_STOIC.as_str()).unwrap();
        cab.begin_internalizing(THOUGHT_MERCY.as_str()).unwrap();
        cab.advance_progress(20.0).unwrap();

        assert!(!cab.active_dissonance().has_dissonance());
        assert_eq!(cab.active_synergy_pairs().len(), 1);
        let coherent_seed = cab.clash_conviction_seed(14);

        // Slotting contradicting philosophy creates live dissonance immediately.
        cab.begin_internalizing(THOUGHT_TYRANT.as_str()).unwrap();
        let dis_wrestling = cab.active_dissonance();
        assert_eq!(dis_wrestling.vulnerability_count, 2);
        assert!(dis_wrestling.pairs.iter().all(|p| !p.both_internalized));
        assert_eq!(dis_wrestling.clash_conviction_penalty, -4);

        // Internalizing the contradiction deepens dissonance fracture.
        cab.advance_progress(20.0).unwrap();
        let dis_full = cab.active_dissonance();
        assert_eq!(dis_full.vulnerability_count, 2);
        assert!(dis_full.pairs.iter().all(|p| p.both_internalized));
        assert_eq!(dis_full.clash_conviction_penalty, -8);

        let dissonant_seed = cab.clash_conviction_seed(14);
        assert!(dissonant_seed < coherent_seed);

        // Repudiating frees the slot but imposes real will strain against hot-swap cheese.
        let rep = cab.repudiate(THOUGHT_TYRANT.as_str()).unwrap();
        assert_eq!(
            rep,
            CabinetEvent::ThoughtRepudiated {
                id: THOUGHT_TYRANT.to_owned_id().unwrap(),
                will_cost_applied: 4,
                repudiation_strain_total: 4,
            }
        );
        assert_eq!(cab.used_slots(), 2);
        assert!(!cab.active_dissonance().has_dissonance());
        assert_eq!(cab.repudiation_strain(), 4);
        assert_eq!(cab.repudiation_count(), 1);

        // Cannot silently re-spark a repudiated thought.
        assert_eq!(
            cab.spark(THOUGHT_TYRANT.as_str()).unwrap_err(),
            CabinetError::AlreadyRepudiated(THOUGHT_TYRANT.as_str().to_string())
        );

        let strained_seed = cab.clash_conviction_seed(14);
        assert!(strained_seed < coherent_seed);

        cab.recover_repudiation_strain(4);
        assert_eq!(cab.repudiation_strain(), 0);
        assert_eq!(cab.clash_conviction_seed(14), coherent_seed);
    }

    #[test]
    fn compact_save_roundtrip_and_malformed_input_rollback() {
        let mut cab = build_sample_cabinet();
        cab.unlock_slot().unwrap();
        cab.spark(THOUGHT_STOIC.as_str()).unwrap();
        cab.spark(THOUGHT_MERCY.as_str()).unwrap();
        cab.spark(THOUGHT_TYRANT.as_str()).unwrap();
        cab.spark(THOUGHT_SKEPTIC.as_str()).unwrap();

        cab.begin_internalizing(THOUGHT_STOIC.as_str()).unwrap();
        cab.advance_thought_progress(THOUGHT_STOIC.as_str(), 10.0)
            .unwrap();
        cab.begin_internalizing(THOUGHT_MERCY.as_str()).unwrap();
        cab.advance_thought_progress(THOUGHT_MERCY.as_str(), 3.25)
            .unwrap();
        cab.begin_internalizing(THOUGHT_TYRANT.as_str()).unwrap();
        cab.repudiate(THOUGHT_TYRANT.as_str()).unwrap();

        let encoded = cab.encode_compact();
        assert!(encoded.is_ascii());
        assert!(encoded.starts_with("TC1|4/6|4|1|"));

        let mut restored = build_sample_cabinet();
        restored.decode_compact(&encoded).unwrap();
        assert_eq!(restored.slot_cap(), 4);
        assert_eq!(restored.repudiation_strain(), 4);
        assert_eq!(restored.repudiation_count(), 1);
        assert_eq!(
            restored.state(THOUGHT_STOIC.as_str()),
            Some(ThoughtState::Internalized)
        );
        assert_eq!(
            restored.state(THOUGHT_MERCY.as_str()),
            Some(ThoughtState::Internalizing {
                progress: 3.25,
                required: 8.0
            })
        );
        assert_eq!(
            restored.state(THOUGHT_TYRANT.as_str()),
            Some(ThoughtState::Repudiated)
        );
        assert_eq!(
            restored.state(THOUGHT_SKEPTIC.as_str()),
            Some(ThoughtState::Sparked)
        );
        assert_eq!(restored.encode_compact(), encoded);

        // Malformed inputs must fail atomically without mutating live cabinet state.
        let snapshot = restored.clone();
        let bad_payloads = [
            "",
            "TC2|3/6|0|0|",
            "TC1|9/6|0|0|",
            "TC1|3/6|99|0|",
            "TC1|3/6|0|0|I:nonexistent_id",
            "TC1|3/6|0|0|I:stoic_endurance,I:stoic_endurance",
            "TC1|3/6|0|0|W:civic_mercy:8000/8000",
            "TC1|3/6|0|0|W:civic_mercy:9000/8000",
            "TC1|3/6|0|0|W:civic_mercy:0/0",
            "TC1|3/6|0|0|I:stoic_endurance,I:civic_mercy,I:iron_tyrant,I:empirical_skeptic",
            "TC1|3/6|0|0|X:stoic_endurance",
        ];
        for bad in bad_payloads {
            assert!(
                restored.decode_compact(bad).is_err(),
                "expected error for payload: {bad}"
            );
            assert_eq!(restored, snapshot);
        }

        // Empty cabinet round-trip succeeds cleanly.
        let empty = build_sample_cabinet();
        let empty_wire = empty.encode_compact();
        assert_eq!(empty_wire, "TC1|3/6|0|0|");
        let mut empty_restored = build_sample_cabinet();
        empty_restored.decode_compact(&empty_wire).unwrap();
        assert_eq!(empty_restored, empty);
    }

    #[test]
    fn ideological_clash_victory_branch() {
        let mut cab = build_sample_cabinet();
        cab.spark(THOUGHT_STOIC.as_str()).unwrap();
        cab.spark(THOUGHT_MERCY.as_str()).unwrap();
        cab.spark(THOUGHT_SKEPTIC.as_str()).unwrap();
        cab.begin_internalizing(THOUGHT_STOIC.as_str()).unwrap();
        cab.begin_internalizing(THOUGHT_MERCY.as_str()).unwrap();
        cab.begin_internalizing(THOUGHT_SKEPTIC.as_str()).unwrap();
        cab.advance_progress(20.0).unwrap();

        let creed = build_iron_warden_creed();
        let mut clash = IdeologicalClash::start(creed, &cab, 14).unwrap();
        assert_eq!(clash.pillars_remaining(), 3);

        // Shatter pillar 0 with Stoic Endurance (matches weakness tag_stoic).
        let (rec, verdict) = clash
            .apply_move(
                ClashMove::PressPhilosophy {
                    thought_id: THOUGHT_STOIC.as_str().to_string(),
                    pillar_idx: 0,
                    skill_bonus: 5,
                    evidence_tags: vec!["tag_mercy".to_string()],
                },
                &cab,
                ClashRoll::deterministic(16),
            )
            .unwrap();
        assert!(rec.pillar_broken);
        assert!(verdict.is_none());

        // Shatter pillar 1 with Empirical Skeptic + endurance evidence.
        let (rec, verdict) = clash
            .apply_move(
                ClashMove::PressPhilosophy {
                    thought_id: THOUGHT_SKEPTIC.as_str().to_string(),
                    pillar_idx: 1,
                    skill_bonus: 5,
                    evidence_tags: vec!["tag_endurance".to_string()],
                },
                &cab,
                ClashRoll::deterministic(17),
            )
            .unwrap();
        assert!(rec.pillar_broken);
        assert!(verdict.is_none());

        // Shatter final pillar 2 with Civic Mercy + skeptic evidence.
        let (rec, verdict) = clash
            .apply_move(
                ClashMove::PressPhilosophy {
                    thought_id: THOUGHT_MERCY.as_str().to_string(),
                    pillar_idx: 2,
                    skill_bonus: 5,
                    evidence_tags: vec!["tag_skeptic".to_string()],
                },
                &cab,
                ClashRoll::deterministic(18),
            )
            .unwrap();
        assert!(rec.pillar_broken);

        match verdict.expect("victory verdict expected") {
            ClashVerdict::IdeologicalVictory {
                pillars_broken,
                redemption_eligible,
                conviction_remaining,
            } => {
                assert_eq!(pillars_broken, 3);
                assert!(redemption_eligible);
                assert!(conviction_remaining > 0);
            }
            other => panic!("expected IdeologicalVictory, got {other:?}"),
        }
    }

    #[test]
    fn ideological_clash_backfire_uninternalized_and_shattered_will() {
        let mut cab = build_sample_cabinet();
        // Spark Stoic without internalizing it, and internalize Iron Tyrant (counter-tag!).
        cab.spark(THOUGHT_STOIC.as_str()).unwrap();
        cab.spark(THOUGHT_TYRANT.as_str()).unwrap();
        cab.begin_internalizing(THOUGHT_TYRANT.as_str()).unwrap();
        cab.advance_progress(20.0).unwrap();

        let creed = build_iron_warden_creed();
        let mut clash = IdeologicalClash::start(creed, &cab, 6).unwrap();
        let start_conviction = clash.player_conviction();

        // Pressing un-internalized Stoic on a low roll lets opponent counter-strike.
        let (rec1, v1) = clash
            .apply_move(
                ClashMove::PressPhilosophy {
                    thought_id: THOUGHT_STOIC.as_str().to_string(),
                    pillar_idx: 0,
                    skill_bonus: 0,
                    evidence_tags: vec![],
                },
                &cab,
                ClashRoll::deterministic(6),
            )
            .unwrap();
        assert!(rec1.player_conviction_delta < 0);
        assert!(clash.player_conviction() < start_conviction);
        assert!(v1.is_none() || matches!(v1, Some(ClashVerdict::ShatteredWill { .. })));

        // Pressing counter-tag Iron Tyrant against pillar 0 triggers severe backfire.
        if clash.verdict().is_none() {
            let (rec2, v2) = clash
                .apply_move(
                    ClashMove::PressPhilosophy {
                        thought_id: THOUGHT_TYRANT.as_str().to_string(),
                        pillar_idx: 0,
                        skill_bonus: 8,
                        evidence_tags: vec![],
                    },
                    &cab,
                    ClashRoll::deterministic(19),
                )
                .unwrap();
            assert!(rec2.backfired);
            assert!(rec2.player_conviction_delta <= -7);
            if v2.is_none() {
                // Concede or eat final hit to confirm Shattered severity.
                let (_, v3) = clash
                    .apply_move(ClashMove::Concede, &cab, ClashRoll::deterministic(10))
                    .unwrap();
                assert!(matches!(v3, Some(ClashVerdict::ShatteredWill { .. })));
            }
        }

        match clash.verdict().expect("expected ShatteredWill verdict") {
            ClashVerdict::ShatteredWill {
                effect,
                shattered_pillar_id,
            } => {
                assert_eq!(shattered_pillar_id, "inevitable_fear");
                assert_eq!(effect.severity, ShatteredWillSeverity::Shattered);
                assert!(effect.is_active());
                assert_eq!(effect.will_save_penalty, -6);
                assert!((effect.resource_regen_mult - 0.50).abs() < 1e-4);
                assert!((effect.poise_stability_mult - 0.60).abs() < 1e-4);
                assert!((effect.parry_window_mult - 0.70).abs() < 1e-4);
                assert!((effect.opponent_damage_mult - 1.30).abs() < 1e-4);
                assert!((effect.opponent_aggression_bonus - 0.30).abs() < 1e-4);
                assert!(effect.difficulty_index() > 0.40);

                let wire = effect.encode_compact();
                let decoded = ShatteredWillEffect::decode_compact(&wire).unwrap();
                assert_eq!(decoded, *effect);
            }
            other => panic!("expected ShatteredWill, got {other:?}"),
        }
    }

    #[test]
    fn ideological_clash_stalemate_hold_fast_and_registry() {
        let mut cab = build_sample_cabinet();
        cab.spark(THOUGHT_SKEPTIC.as_str()).unwrap();
        cab.begin_internalizing(THOUGHT_SKEPTIC.as_str()).unwrap();
        cab.advance_progress(20.0).unwrap();

        let mut registry = OpponentCreedRegistry::new();
        registry.register(build_iron_warden_creed()).unwrap();
        assert_eq!(registry.len(), 1);
        assert!(registry.register(build_iron_warden_creed()).is_err());

        let creed = registry.get("iron_warden").unwrap().clone();
        let mut clash = IdeologicalClash::start_with_round_limit(creed, &cab, 12, 3).unwrap();

        // Expose contradiction without breaking, then HoldFast, then hit round limit -> Stalemate.
        let (r1, v1) = clash
            .apply_move(
                ClashMove::ExposeContradiction {
                    pillar_idx: 1,
                    evidence_tags: vec!["tag_evidence".to_string()],
                    skill_bonus: 2,
                },
                &cab,
                ClashRoll::deterministic(10),
            )
            .unwrap();
        assert!(r1.pillar_damage > 0 || r1.player_conviction_delta < 0);
        assert!(v1.is_none());

        let (r2, v2) = clash
            .apply_move(
                ClashMove::HoldFast { will_bonus: 4 },
                &cab,
                ClashRoll::deterministic(12),
            )
            .unwrap();
        assert!(r2.player_conviction_delta >= 0);
        assert!(v2.is_none());

        let (_, v3) = clash
            .apply_move(
                ClashMove::HoldFast { will_bonus: 4 },
                &cab,
                ClashRoll::deterministic(12),
            )
            .unwrap();
        assert!(matches!(v3, Some(ClashVerdict::Stalemate { .. })));
        assert_eq!(
            clash.conclude_stalemate().unwrap_err(),
            ClashError::ClashAlreadyConcluded
        );
    }

    #[test]
    fn nan_infinity_and_extreme_bounds_safety() {
        let mut cab = build_sample_cabinet();
        assert_eq!(
            cab.advance_progress(f32::NAN).unwrap_err(),
            CabinetError::InvalidProgressDelta
        );
        assert_eq!(
            cab.advance_progress(f32::INFINITY).unwrap_err(),
            CabinetError::InvalidProgressDelta
        );
        assert_eq!(
            cab.advance_progress(-1.0).unwrap_err(),
            CabinetError::InvalidProgressDelta
        );

        let wild_mods = StatModifiers {
            resolve_bonus: i32::MAX,
            insight_bonus: i32::MIN,
            intellect_bonus: 999,
            presence_bonus: -999,
            poise_bonus: 500,
            attack_bonus: -500,
            defense_bonus: 500,
            clash_conviction_bonus: i32::MAX,
            resource_regen_delta: f32::NAN,
        }
        .sanitized();
        assert_eq!(wild_mods.resolve_bonus, STAT_MOD_MAX);
        assert_eq!(wild_mods.insight_bonus, STAT_MOD_MIN);
        assert_eq!(wild_mods.resource_regen_delta, 0.0);

        let broken_profile = ShatteredWillProfile {
            label: "Bad|Label\n\u{0007}".to_string(),
            base_will_save_penalty: -999,
            base_resource_regen_mult: f32::NAN,
            base_poise_stability_mult: -5.0,
            base_parry_window_mult: f32::INFINITY,
            base_opponent_damage_mult: 99.0,
            base_opponent_aggression_bonus: f32::NEG_INFINITY,
        };
        let eff = broken_profile.resolve_effect(ShatteredWillSeverity::Shattered, "p1");
        assert!(eff.resource_regen_mult.is_finite());
        assert!(eff.poise_stability_mult.is_finite());
        assert!(eff.parry_window_mult.is_finite());
        assert!(eff.opponent_damage_mult.is_finite());
        assert!(eff.opponent_aggression_bonus.is_finite());
        assert_eq!(eff.will_save_penalty, MIN_WILL_SAVE_PENALTY);
        assert_eq!(eff.resource_regen_mult, 1.0);
        assert_eq!(eff.poise_stability_mult, MIN_POISE_STABILITY_MULT);
        assert_eq!(eff.parry_window_mult, 1.0);
        assert_eq!(eff.opponent_damage_mult, MAX_OPPONENT_DAMAGE_MULT);
        assert_eq!(eff.opponent_aggression_bonus, 0.0);
        assert!(!eff.label.contains('|'));
    }

    #[test]
    fn shattered_will_severity_scaling_and_malformed_wire_rejection() {
        let neutral = ShatteredWillEffect::neutral();
        assert!(!neutral.is_active());
        assert_eq!(neutral.difficulty_index(), 0.0);

        let profile = ShatteredWillProfile::severe("Fractured Focus");
        let shaken = profile.resolve_effect(ShatteredWillSeverity::Shaken, "pillar_a");
        let fractured = profile.resolve_effect(ShatteredWillSeverity::Fractured, "pillar_a");
        let shattered = profile.resolve_effect(ShatteredWillSeverity::Shattered, "pillar_a");

        assert!(shaken.is_active());
        assert!(shaken.difficulty_index() < fractured.difficulty_index());
        assert!(fractured.difficulty_index() < shattered.difficulty_index());
        assert!(shaken.will_save_penalty >= fractured.will_save_penalty);
        assert!(fractured.will_save_penalty >= shattered.will_save_penalty);
        assert!(shaken.resource_regen_mult > shattered.resource_regen_mult);
        assert!(shaken.opponent_damage_mult < shattered.opponent_damage_mult);

        for bad in [
            "",
            "SW2|shattered|a|b|-5|500|600|700|1200|200",
            "SW1|unknown|a|b|-5|500|600|700|1200|200",
            "SW1|shattered|a|b|not_an_int|500|600|700|1200|200",
            "SW1|shattered|a|b|-5|500",
        ] {
            assert!(ShatteredWillEffect::decode_compact(bad).is_err());
        }
    }

    #[test]
    fn dissonance_exploited_and_partial_progress_severity_in_clash() {
        let mut cab = build_sample_cabinet();
        cab.spark_if_new(THOUGHT_STOIC.as_str()).unwrap();
        // Second call is cleanly idempotent.
        assert_eq!(cab.spark_if_new(THOUGHT_STOIC.as_str()).unwrap(), None);
        cab.spark(THOUGHT_TYRANT.as_str()).unwrap();
        cab.spark(THOUGHT_SKEPTIC.as_str()).unwrap();
        // Repudiating an unslotted Sparked thought incurs 0 will strain.
        let dismiss = cab.repudiate(THOUGHT_SKEPTIC.as_str()).unwrap();
        assert_eq!(
            dismiss,
            CabinetEvent::ThoughtRepudiated {
                id: THOUGHT_SKEPTIC.to_owned_id().unwrap(),
                will_cost_applied: 0,
                repudiation_strain_total: 0,
            }
        );

        // Internalize both Stoic and Iron Tyrant -> active dissonance!
        cab.begin_internalizing(THOUGHT_STOIC.as_str()).unwrap();
        cab.begin_internalizing(THOUGHT_TYRANT.as_str()).unwrap();
        cab.advance_progress(20.0).unwrap();
        assert!(cab.active_dissonance().involves_thought(THOUGHT_STOIC.as_str()));

        let creed = build_iron_warden_creed();
        let mut clash = IdeologicalClash::start(creed, &cab, 12).unwrap();

        // Break 1 of 3 pillars while dissonant; note dissonance_exploited is flagged!
        let (rec, _) = clash
            .apply_move(
                ClashMove::PressPhilosophy {
                    thought_id: THOUGHT_STOIC.as_str().to_string(),
                    pillar_idx: 0,
                    skill_bonus: 8,
                    evidence_tags: vec!["tag_mercy".to_string()],
                },
                &cab,
                ClashRoll::deterministic(18),
            )
            .unwrap();
        assert!(rec.dissonance_exploited);
        assert!(rec.pillar_broken);
        assert_eq!(clash.pillars_broken(), 1);

        // Conceding after breaking 1 of 3 pillars yields Fractured severity (not Shattered).
        let (_, verdict) = clash
            .apply_move(ClashMove::Concede, &cab, ClashRoll::deterministic(10))
            .unwrap();
        match verdict.expect("concede yields verdict") {
            ClashVerdict::ShatteredWill { effect, .. } => {
                assert_eq!(effect.severity, ShatteredWillSeverity::Fractured);
            }
            other => panic!("expected Fractured ShatteredWill, got {other:?}"),
        }
    }

    #[test]
    fn definition_and_creed_validation_guards() {
        // Invalid ID (> 32 chars, or forbidden punctuation).
        assert!(OwnedThoughtId::new("a".repeat(33)).is_err());
        assert!(OwnedThoughtId::new("bad id|pipe").is_err());
        assert!(ThoughtId("valid_id-1").is_valid());

        // Self-contradiction and contradict+synergy overlap rejected.
        let self_contra = ThoughtDefinition::new("self_ref", "Self Ref", 5.0)
            .unwrap()
            .with_contradicts(["self_ref"])
            .unwrap();
        assert!(self_contra.validate().is_err());

        let overlap = ThoughtDefinition::new("alpha", "Alpha", 5.0)
            .unwrap()
            .with_contradicts(["beta"])
            .unwrap()
            .with_synergizes_with(["beta"])
            .unwrap();
        assert!(overlap.validate().is_err());

        // Pillar weakness/counter tag overlap rejected.
        let bad_pillar = CreedPillar::new("p1", "Pillar One", 10, 12)
            .unwrap()
            .with_weakness_tags(["tag_a"])
            .with_counter_tags(["TAG_A"]);
        assert!(bad_pillar.validate().is_err());

        // Duplicate pillar IDs on OpponentCreed rejected.
        let p_dup1 = CreedPillar::new("dup", "First", 5, 10).unwrap();
        let p_dup2 = CreedPillar::new("dup", "Second", 5, 10).unwrap();
        assert!(
            OpponentCreed::new(
                "boss_x",
                "Creed X",
                vec![p_dup1, p_dup2],
                3,
                ShatteredWillProfile::moderate("Shaken"),
            )
            .is_err()
        );
    }

    #[test]
    fn tier2_zero_forbidden_domain_literals_and_pure_ascii() {
        let crate_files: [(&str, &str); 5] = [
            ("Cargo.toml", include_str!("../Cargo.toml")),
            ("src/lib.rs", include_str!("lib.rs")),
            ("src/cabinet.rs", include_str!("cabinet.rs")),
            ("src/clash.rs", include_str!("clash.rs")),
            ("src/shattered_will.rs", include_str!("shattered_will.rs")),
        ];

        // XOR-0x5A encoded domain-leak tokens so zero forbidden plaintext appears in source.
        let forbidden_substrings: [&[u8]; 15] = [
            &[49, 53, 46, 53, 40],
            &[41, 46, 59, 40, 122, 45, 59, 40, 41],
            &[41, 46, 59, 40, 45, 59, 40, 41],
            &[53, 62, 35, 41, 41, 63, 35],
            &[52, 51, 50, 51, 54, 47, 41],
            &[55, 59, 54, 59, 57, 50, 53, 40],
            &[42, 63, 40, 59, 61, 47, 41],
            &[46, 41, 54, 119],
            &[46, 41, 54, 5],
            &[61, 54, 59, 55],
            &[45, 61, 42, 47],
            &[41, 5, 60, 63, 55, 59, 54, 63, 106, 104],
            &[41, 59, 44, 63, 61, 59, 55, 63, 116, 41, 59, 44],
            &[57, 50, 51, 46, 51, 52, 116, 49, 63, 35],
            &[61, 54, 53, 56, 59, 54, 44, 59, 40, 41],
        ];
        let forbidden_words: [&[u8]; 8] = [
            &[63, 34, 51, 54, 63],
            &[41, 51, 53, 52],
            &[46, 40, 59, 35, 59],
            &[49, 40, 63, 51, 59],
            &[59, 46, 40, 51, 41],
            &[60, 53, 40, 57, 63],
            &[48, 63, 62, 51],
            &[41, 51, 46, 50],
        ];

        let decode = |bytes: &[u8]| -> String {
            bytes.iter().map(|b| (b ^ 0x5A) as char).collect()
        };

        let allow_dead_attr = decode(&[
            121, 1, 59, 54, 54, 53, 45, 114, 62, 63, 59, 62, 5, 57, 53, 62, 63, 115, 7,
        ]);

        for (name, content) in crate_files {
            assert!(
                !content.as_bytes().starts_with(&[0xEF, 0xBB, 0xBF]),
                "{name} must not have a UTF-8 BOM"
            );
            assert!(content.is_ascii(), "{name} must be pure 7-bit ASCII");
            assert!(
                !content.contains(&allow_dead_attr),
                "{name} must not contain dead-code suppression attributes"
            );

            let lower = content.to_ascii_lowercase();
            for raw in forbidden_substrings {
                let needle = decode(raw);
                assert!(
                    !lower.contains(&needle),
                    "Tier 2 hygiene violation in {name}: found forbidden token '{needle}'"
                );
            }
            for raw in forbidden_words {
                let word = decode(raw);
                let found = lower
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .any(|tok| tok == word);
                assert!(
                    !found,
                    "Tier 2 hygiene violation in {name}: found forbidden word '{word}'"
                );
            }
        }
    }
}
