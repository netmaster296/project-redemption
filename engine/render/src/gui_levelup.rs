use super::*;
use tsl_world::chargen::levelup::{self as lu, LevelPointBuy, LevelUp, Powers, STEP_ABILITIES, STEP_FEATS, STEP_FINISH, STEP_POWERS, STEP_SKILLS, STEPS};

/// CSWGuiLevelUpCharGen's loads from MAINCG_p, in the constructor's order.
const LEVELUP_MAIN: [&str; 35] = [
    "MAIN_TITLE_LBL",
    "LBL_NAME",
    "LBL_CLASS",
    "LBL_LEVEL_VAL",
    "STR_LBL",
    "DEX_LBL",
    "CON_LBL",
    "INT_LBL",
    "WIS_LBL",
    "CHA_LBL",
    "STR_AB_LBL",
    "DEX_AB_LBL",
    "CON_AB_LBL",
    "INT_AB_LBL",
    "WIS_AB_LBL",
    "CHA_AB_LBL",
    "LBL_VIT",
    "LBL_DEF",
    "NEW_WILL_LBL",
    "NEW_REFL_LBL",
    "NEW_FORT_LBL",
    "LBL_BEVEL_L",
    "LBL_BEVEL_M",
    "LBL_BEVEL_R",
    "LBL_FORTITUDE",
    "LBL_REFLEX",
    "LBL_WILL",
    "MODEL_LBL",
    "PORTRAIT_LBL",
    "LBL_STATSBACK",
    "LBL_STATSBORDER",
    "LBL_PORTBORDER",
    "LBL_VIT_NAME",
    "LBL_DEF_NAME",
    "LBL_BAR1",
];

/// CSWGuiPowersLevelUp's loads from pwrlvlup_p.
const POWERS: [&str; 14] = [
    "MAIN_TITLE_LBL",
    "SUB_TITLE_LBL",
    "REMAINING_BOX_LBL",
    "REMAINING_SELECTIONS_LBL",
    "SELECTIONS_REMAINING_LBL",
    "LB_DESC",
    "LB_POWERS",
    "LBL_POWER",
    "RECOMMENDED_BTN",
    "SELECT_BTN",
    "ACCEPT_BTN",
    "BACK_BTN",
    "LBL_BAR1",
    "LBL_BAR2",
];

const STEP_CURRENT: [f32; 3] = LIGHT;
const BACK_OFF: [f32; 3] = DARK;
const BACK_ON: [f32; 3] = GREEN;

#[derive(Clone, Debug, Default)]
pub struct PowerPick {
    pub known: Vec<i32>,
    pub available: Vec<i32>,
    pub picked: Vec<i32>,
    pub left: u8,
    pub budget: u8,
    pub automatic: Vec<i32>,
    /// The chart (CreatePowerChart's rows: a line's three tiers, -1 none), the power selected, IsPC (
    /// bit 0).
    pub chart: Vec<[i32; 3]>,
    pub selected: i32,
    pub is_pc: bool,
    /// The chart's blocks and their row items, LB_POWERS's items.
    pub flow: crate::gui_chargen::flow::FlowList,
}

/// A level up under way in the screens.
pub struct State {
    pub l: LevelUp,
    /// The creature's server id and the name the main panel shows.
    pub id: u32,
    pub name: Vec<u8>,
    /// The attribute screen's point buy (level-up mode) and selected row.
    pub point_buy: Option<LevelPointBuy>,
    /// The skills screen's points on entry.
    pub skill_points: u16,
    /// spells.2da as CSWSpellArray::Load fills it (the powers screen's names and tests).
    pub spells: Vec<tsl_world::rules_load::Spell>,
    pub powers: Option<PowerPick>,
    /// The finish's 29/0 frame, for the caller to hand to the server.
    pub frame: Option<Vec<u8>>,
    /// The level up is over (finished or cancelled): its panels are down.
    pub over: bool,
    /// The automatic powers the feats popup's close shows next.
    pub then_powers: Vec<i32>,
    /// The simulation the finish hands its message to (the standalone `--gui levelup`; the
    /// in-game menu applies it with its own).
    pub runner: Option<Box<tsl_sim::script::Runner>>,
    /// True when the character qualifies for Project Redemption's Level 15 Undivided (Purple)
    /// prestige class unlock (`30..=70` alignment with `undivided_tier >= 1` or `PR_UND_PRESTIGE != 0`).
    pub undivided_prestige_eligible: bool,
    /// Active Undivided Prestige specialization (`PR_UND_PRESTIGE` `1..=4`), when selected.
    pub undivided_archetype: Option<tsl_rules::levelup::UndividedPrestigeArchetype>,
}

/// Returns `true` when `creature` is eligible to select prestige class `class` (`0xb..=0x10`)
/// under either vanilla alignment rules or Project Redemption's Level 15 Undivided prestige unlock.
/// Strictly rejects non-Exile party companions (such as Visas Marr via Force bond) on prestige classes.
pub fn prestige_class_eligible(creature: &tsl_world::Creature, class: u8, undivided_unlocked: bool) -> bool {
    if (0xb..=0x10).contains(&class) && creature.player_created == 0 && creature.stats.is_pc == 0 {
        return false;
    }
    let count = usize::from(creature.stats.rules.class_count).min(creature.stats.rules.classes.len());
    let total_level = creature.stats.rules.classes[..count]
        .iter()
        .fold(0u8, |acc, slot| acc.saturating_add(slot.level));
    tsl_rules::levelup::prestige_class_allowed(class, total_level, creature.stats.good_evil as i16, undivided_unlocked)
}

/// Resolves the Level-Up screen `LBL_CLASS` text: displays the Exile's canonical Section 7.4
/// Undivided Echo archetype (`Echo Duelist` / `Echo Historian` / `Echo Manipulator`) when `is_pc`
/// is true and `archetype` matches `class_id`, otherwise preserves `vanilla_fallback` untouched.
pub fn level_up_class_label(
    class_id: u8,
    is_pc: bool,
    archetype: Option<tsl_rules::levelup::UndividedPrestigeArchetype>,
    vanilla_fallback: Vec<u8>,
) -> Vec<u8> {
    if !is_pc {
        return vanilla_fallback;
    }
    match archetype.filter(|a| a.underlying_class_id() == Some(class_id)) {
        Some(arch) => arch.label().as_bytes().to_vec(),
        None => vanilla_fallback,
    }
}

/// `--gui levelup[:TAG] --save DIR`: the save's simulation, the member (the player, or the
/// party member tagged TAG) given the experience for its next level when it can't level up yet
/// (SetExperience(xp, 0)), and the level up's screens for it; the finish's message goes to the
/// simulation (tsl-sim's `levelup::frame`).
///
/// `levelup[:TAG]@LEVEL` first takes the member to LEVEL - 1 by the automatic level up (the
/// sheet's BTN_AUTO), so the screens show LEVEL's steps (an attribute point on a
/// multiple of 4).
pub fn standalone(w: &mut MemWorld<ResHost>, game: &std::path::Path, save: &std::path::Path, tag: Option<&str>) -> Result<Chargen, String> {
    let (tag, to) = match tag.and_then(|t| t.split_once('@')) {
        Some((t, l)) => (Some(t).filter(|t| !t.is_empty()), Some(l.parse::<u8>().map_err(|e| format!("levelup@LEVEL: {e}"))?)),
        None => (tag, None),
    };
    let mut runner = crate::menu_data::runner_for_save(game, save)?;
    let party = crate::menu_data::party(&runner);
    let id = match tag {
        None => party.first().copied().ok_or("no party")?,
        Some(t) => party.iter().copied().find(|&id| crate::menu_data::creature(&runner, id).is_some_and(|c| c.object.tag.eq_ignore_ascii_case(t.as_bytes()))).ok_or_else(|| format!("no party member tagged {t}"))?,
    };
    if let Some(to) = to {
        let xp = runner.server.rules.rule_tables.as_ref().and_then(|t| t.experience.get(to.saturating_sub(2) as usize).copied()).ok_or("no experience table")?;
        tsl_sim::levelup::grant_experience(&mut runner, id, xp);
        let r = tsl_sim::levelup::auto(&mut runner, id, false);
        println!("levelup: {id:#x} taken to level {:?} automatically ({} levels)", tsl_sim::levelup::creature_level(&runner, id), r.and_then(|r| r.ok()).map_or(0, |r| r.autos.len()));
    }
    if !tsl_sim::levelup::can_level_up(&runner, id).unwrap_or(false) {
        let level = tsl_sim::levelup::creature_level(&runner, id).ok_or("no level")?;
        let xp = runner.server.rules.rule_tables.as_ref().and_then(|t| t.experience.get(level as usize).copied()).ok_or("no experience table")?;
        tsl_sim::levelup::grant_experience(&mut runner, id, xp);
        println!("levelup: {id:#x} given {xp} experience (level {level}'s next)");
    }
    let creature = crate::menu_data::creature(&runner, id).ok_or("no creature")?.clone();
    let name = crate::gui_menu::member_name(&mut runner, id).into_bytes();
    let sheet = crate::menu_data::sheet(&mut runner, id).ok_or("no sheet")?;
    let (max_hp, max_fp) = (sheet.vitality.1 as i16, sheet.force.map_or(0, |f| f.1) as i16);
    let portrait = crate::menu_data::alignment_portrait(&runner, &creature);
    let und_tier = tsl_sim::undivided::undivided_tier(&runner.server, id);
    let is_exile = tsl_sim::undivided::exile_id(&runner.server) == Some(id)
        && (creature.player_created != 0 || creature.stats.is_pc != 0);
    let und_prestige = tsl_sim::undivided_prestige::is_undivided_prestige_eligible(&runner.server, id);
    let und_archetype = is_exile
        .then(|| tsl_sim::undivided_prestige::active_undivided_prestige(&runner.server))
        .flatten();
    let mut c = Chargen::level_up_with_undivided_prestige(
        w,
        &creature,
        name,
        &portrait,
        max_hp,
        max_fp,
        sheet.defense as i16,
        und_tier,
        und_prestige,
        und_archetype,
    )?;
    if let Some(lu) = c.levelup.as_mut() {
        lu.runner = Some(Box::new(runner));
    }
    Ok(c)
}

impl Chargen {
    /// CSWGuiLevelUpCharGen for `creature` (the server's, as the client mirrors it), named
    /// `name`, whose portrait is `portrait` (the creature's GetPortrait, dispatch table with (&out, 1): by its good/evil
    /// score portraits.2da's BaseResRefVVVE, VVE, VE or E for its PortraitId, else its Portrait resref or the table's
    /// BaseResRef: menu_data.rs `alignment_portrait`):
    /// the main panel, its step panel, the first step.
    #[allow(dead_code)]
    pub fn level_up(w: &mut MemWorld<ResHost>, creature: &tsl_world::Creature, name: Vec<u8>, portrait: &str, max_hp: i16, max_fp: i16, defense: i16) -> Result<Chargen, String> {
        Self::level_up_with_undivided(w, creature, name, portrait, max_hp, max_fp, defense, 0)
    }

    /// Like [`Self::level_up`], preserving the character's Undivided (Purple) alignment tier in
    /// the Level-Up 3D character preview (`MODEL_LBL`) so balanced Undivided characters never
    /// flash Light Side blue glow/pose while leveling up.
    pub fn level_up_with_undivided(w: &mut MemWorld<ResHost>, creature: &tsl_world::Creature, name: Vec<u8>, portrait: &str, max_hp: i16, max_fp: i16, defense: i16, undivided_tier: u8) -> Result<Chargen, String> {
        Self::level_up_with_undivided_prestige(w, creature, name, portrait, max_hp, max_fp, defense, undivided_tier, undivided_tier >= 1, None)
    }

    /// Like [`Self::level_up_with_undivided`], also wiring the Exile's live Section 7.4 Undivided
    /// prestige eligibility and active Echo archetype (`Echo Duelist` / `Echo Historian` /
    /// `Echo Manipulator`) into Level-Up class labels (`LBL_CLASS`) before rendering the main panel.
    /// Strictly ignores `undivided_prestige_hint` and `undivided_archetype` for non-PC companions.
    #[allow(clippy::too_many_arguments)]
    pub fn level_up_with_undivided_prestige(
        w: &mut MemWorld<ResHost>,
        creature: &tsl_world::Creature,
        name: Vec<u8>,
        portrait: &str,
        max_hp: i16,
        max_fp: i16,
        defense: i16,
        undivided_tier: u8,
        undivided_prestige_hint: bool,
        undivided_archetype: Option<tsl_rules::levelup::UndividedPrestigeArchetype>,
    ) -> Result<Chargen, String> {
        let mut c = Chargen::bare(w, 0)?;
        c.views_on = false;
        let l = LevelUp::begin(&c.tables, creature, max_hp, max_fp, defense);
        let spells = tsl_world::rules_load::load_spells(&mut tsl_world::rules_load::Files(|n: &str| w.host.res.read(n, "2da").ok().flatten())).unwrap_or_default();
        let is_exile = creature.player_created != 0 || creature.stats.is_pc != 0;
        let undivided_prestige_eligible = is_exile
            && undivided_prestige_hint
            && (30..=70).contains(&creature.stats.good_evil)
            && prestige_class_eligible(creature, 0xb, true);
        let undivided_archetype = if is_exile { undivided_archetype } else { None };
        c.character = Some(Character { stats: l.new.clone(), ..Character::new(&c.tables) });
        c.say(format!(
            "levelup: {} to level {}: steps {:?}{}{}",
            String::from_utf8_lossy(&name),
            l.level(),
            l.steps,
            if undivided_prestige_eligible { " (undivided prestige unlocked)" } else { "" },
            undivided_archetype.map_or(String::new(), |a| format!(" [{}]", a.label()))
        ));
        c.levelup = Some(Box::new(State { l, id: creature.object.id.0, name, point_buy: None, skill_points: 0, spells, powers: None, frame: None, over: false, then_powers: Vec::new(), runner: None, undivided_prestige_eligible, undivided_archetype }));
        c.lu_main(w, portrait).map_err(stop_string)?;
        c.lu_view(w, creature, undivided_tier).map_err(stop_string)?;
        c.lu_popups(w);
        Ok(c)
    }

    fn lu_popups(&mut self, w: &mut MemWorld<ResHost>) {
        let (feats, powers) = (self.lu().l.feats_popup.clone(), self.lu().l.powers_popup.clone());
        if !feats.is_empty() {
            self.lu_mut().then_powers = powers;
            self.feat_popup(w, 0xa512, &feats);
        } else if !powers.is_empty() {
            self.powers_popup(w, &powers);
        }
    }

    #[cfg(test)]
    pub fn show_popups_for_test(&mut self, w: &mut MemWorld<ResHost>) {
        self.lu_popups(w);
    }

    pub(super) fn powers_popup(&mut self, w: &mut MemWorld<ResHost>, powers: &[i32]) {
        if powers.is_empty() {
            return;
        }
        let spells = &self.lu().spells;
        let rows: Vec<crate::gui_skillinfo::Row> = powers
            .iter()
            .map(|&p| match spells.get(p as usize) {
                Some(sp) => {
                    let icon = &sp.icon[..sp.icon.iter().position(|&b| b == 0).unwrap_or(16)];
                    crate::gui_skillinfo::Row { icon: String::from_utf8_lossy(icon).to_ascii_lowercase(), strref: sp.name as u32 }
                }
                None => crate::gui_skillinfo::Row::none(),
            })
            .collect();
        let mut text = String::from_utf8_lossy(&w.host.talk(0x1b413)).into_owned();
        for r in &rows {
            text.push_str(" | ");
            text.push_str(&String::from_utf8_lossy(&w.host.talk(r.strref)));
        }
        self.say(format!("message 0x1b413: {text}"));
        if let Err(e) = self.skill_info(w, 0x1b413, &rows) {
            eprintln!("levelup: powers pop-up: {e}");
        }
    }

    fn lu_view(&mut self, w: &mut MemWorld<ResHost>, creature: &tsl_world::Creature, undivided_tier: u8) -> Res<()> {
        let Some(s) = self.screen(Kind::LevelUpMain) else { return Ok(()) };
        let p = crate::gui_menu::Panel { panel: s.panel, controls: s.controls.clone() };
        if let Some(line) = crate::gui_scene::show_member_undivided(w, &p, "MODEL_LBL", creature, crate::gui_scene::Member::Sheet, undivided_tier)? {
            let who = if creature.object.tag.is_empty() { "the player".into() } else { String::from_utf8_lossy(&creature.object.tag).into_owned() };
            self.say(format!("levelup: 3D view of {who}: charrec_light (undivided_tier={undivided_tier}), {line}"));
        }
        Ok(())
    }

    pub(super) fn lu(&self) -> &State {
        self.levelup.as_ref().expect("a level up")
    }

    pub(super) fn lu_mut(&mut self) -> &mut State {
        self.levelup.as_mut().expect("a level up")
    }

    /// The edited stats into the level up's (the reused screens edit `character`).
    fn lu_pull(&mut self) {
        if let (Some(lu), Some(c)) = (self.levelup.as_mut(), self.character.as_ref()) {
            lu.l.new = c.stats.clone();
        }
    }

    /// The level up's stats back into `character` (after a step's reset).
    fn lu_push(&mut self) {
        if let (Some(lu), Some(c)) = (self.levelup.as_ref(), self.character.as_mut()) {
            c.stats = lu.l.new.clone();
        }
    }

    /// The fill came from the edited copy's portrait resref, which copy leaves empty
    /// for a creature known by its PortraitId alone (the new game's player): the box stood empty.
    fn lu_main(&mut self, w: &mut MemWorld<ResHost>, portrait: &str) -> Res<()> {
        let s = load(w, Kind::LevelUpMain, "MAINCG_p", (1, 1), &tags(&LEVELUP_MAIN))?;
        Edit { w }.strref(&s, "MAIN_TITLE_LBL", 0x42f)?;
        self.add(w, s, 3)?;
        self.lu_show_main(w)?;
        if let Some(s) = self.screen(Kind::LevelUpMain) {
            Edit { w }.fill(s, "PORTRAIT_LBL", portrait.as_bytes())?;
        }
        self.say(format!("levelup: portrait {portrait:?}"));
        // virtual method: the step panel told whether cancel is allowed, then added (AddPanel(1, 1)).
        self.apply(w, Kind::LevelUpMain, tsl_render::chargen_events::levelup_main_added(1, 0))
    }

    fn lu_show_main(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let st = self.character().stats.clone();
        // : GetClassesString(10) cut after its first newline and before the bracket.
        // If an Undivided Echo archetype (`PR_UND_PRESTIGE` 1..=3) matches the active prestige slot,
        // display its canonical Section 7.4 name (`Echo Duelist` / `Echo Historian` / `Echo Manipulator`).
        let last_class = st.class(st.class_count.wrapping_sub(1));
        let tlk = |strref: i32| w.host.talk(strref as u32);
        let vanilla = lu::level_up_class_text(&st.classes_string(&self.tables, 10, &tlk));
        let classes = level_up_class_label(last_class, true, self.lu().undivided_archetype, vanilla);
        let level = [w.host.talk(0x123c8), format!(" {}", st.level()).into_bytes()].concat();
        let name = self.lu().name.clone();
        self.lu_pull();
        let t = &self.tables;
        let shown = self.levelup.as_mut().map(|l| l.l.abilities_changed(t));
        self.lu_push();
        if let Some(s) = self.screen(Kind::LevelUpMain) {
            let mut e = Edit { w };
            e.text(s, "LBL_NAME", &name)?;
            e.text(s, "LBL_CLASS", &classes)?;
            e.text(s, "LBL_LEVEL_VAL", &level)?;
            e.text(s, "PORTRAIT_LBL", b"")?;
            // AbilitiesChanged: the base scores, then the defense, the saves, the vitality.
            for (tag, v) in [("STR_AB_LBL", st.base[0]), ("DEX_AB_LBL", st.base[1]), ("CON_AB_LBL", st.base[2]), ("INT_AB_LBL", st.base[3]), ("WIS_AB_LBL", st.base[4]), ("CHA_AB_LBL", st.base[5])] {
                e.text(s, tag, v.to_string().as_bytes())?;
            }
            if let Some(v) = shown {
                for (tag, n) in [("LBL_DEF", v.defense as i32), ("NEW_FORT_LBL", v.fort as i32), ("NEW_REFL_LBL", v.reflex as i32), ("LBL_VIT", v.vitality as i32), ("NEW_WILL_LBL", v.will as i32)] {
                    e.text(s, tag, n.to_string().as_bytes())?;
                }
            }
        }
        Ok(())
    }

    /// CSWGuiLevelUpPanel's constructor: LEVELUPPNL_p's LBL_n (pulsing), BTN_STEPNAMEn and
    /// LBL_NUMn for each step, BTN_BACK, BTN_CANCEL; a step the level doesn't have hidden, the
    /// others numbered in order.
    pub(super) fn lu_panel(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let mut list = Vec::new();
        for i in 1..=STEPS {
            list.push(format!("LBL_{i}"));
            list.push(format!("BTN_STEPNAME{i}"));
            list.push(format!("LBL_NUM{i}"));
        }
        list.extend(tags(&["BTN_BACK", "BTN_CANCEL"]));
        let s = load(w, Kind::LevelUpPanel, "LEVELUPPNL_p", (1, 1), &list)?;
        let steps = self.lu().l.steps;
        let mut e = Edit { w };
        let mut n = 0;
        for (i, &has) in steps.iter().enumerate() {
            if let Some(c) = s.get(&format!("LBL_{}", i + 1)) {
                e.w.tcall(F_BORDER_SET_PULSING, c + tsl_gui::obj::label::BORDER + tsl_gui::obj::border::PARAMS, &[1, 0, 1])?;
            }
            if has {
                n += 1;
                e.text(&s, &format!("LBL_NUM{}", i + 1), n.to_string().as_bytes())?;
            } else {
                for t in [format!("LBL_{}", i + 1), format!("BTN_STEPNAME{}", i + 1), format!("LBL_NUM{}", i + 1)] {
                    e.visible(&s, &t, false)?;
                }
            }
        }
        e.no_highlight(&s, "BTN_BACK")?;
        e.no_highlight(&s, "BTN_CANCEL")?;
        // CSWGuiLevelUpPanel::virtual method: the head, then the popups below.
        self.add(w, s, 1)?;
        let head = tsl_render::chargen_events::levelup_panel_added_head(u32::from(self.cancel_allowed));
        self.apply(w, Kind::LevelUpPanel, head)
    }

    /// display: the current step's button and number enabled, its label
    /// highlighted, both in the current colour and pulsing; the others neither; the current
    /// button the panel's active control; BTN_BACK enabled unless at the first step (with the
    /// cancel allowed, it stays enabled: the character screen's level up allows it).
    pub(super) fn lu_show_steps(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let step = self.lu().l.step;
        let Some(s) = self.screen(Kind::LevelUpPanel) else { return Ok(()) };
        let mut e = Edit { w };
        for i in 0..STEPS {
            let (lbl, num, btn) = (format!("LBL_{}", i + 1), format!("LBL_NUM{}", i + 1), format!("BTN_STEPNAME{}", i + 1));
            let on = i as i32 == step;
            e.enabled(s, &btn, on)?;
            e.enabled(s, &num, on)?;
            if let Some(c) = s.get(&lbl) {
                e.w.vcall(c, V_HIGHLIGHT, &[on as u32])?;
                e.w.reset_scratch();
            }
            if on {
                e.color(s, &btn, STEP_CURRENT)?;
                e.color(s, &num, STEP_CURRENT)?;
            }
            e.pulse(s, &btn, on)?;
            e.pulse(s, &num, on)?;
        }
        if step >= 0 {
            e.active(s, &format!("BTN_STEPNAME{}", step + 1))?;
        }
        e.enabled(s, "BTN_BACK", true)?;
        e.color(s, "BTN_BACK", BACK_ON)?;
        let _ = BACK_OFF;
        Ok(())
    }

    pub(super) fn lu_step_clicked(&mut self, w: &mut MemWorld<ResHost>, n: usize) -> Res<()> {
        if n as i32 != self.lu().l.step {
            return Ok(());
        }
        match n {
            STEP_ABILITIES => self.lu_abilities_screen(w),
            STEP_SKILLS => self.skills_screen(w),
            STEP_FEATS => {
                // : the bonus panel at once when the level gives no regular feat.
                let (reg, _) = self.character().stats.feat_gains(&self.tables);
                self.feats_panel(w, reg == 0)
            }
            STEP_POWERS => self.lu_powers_screen(w),
            STEP_FINISH => self.lu_finish(w),
            _ => Ok(()),
        }
    }

    /// A step's screen accepted:
    /// the next step, the main panel's stats.
    pub(super) fn lu_step_done(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        self.lu_pull();
        let t = &self.tables;
        if let Some(lu) = self.levelup.as_mut() {
            lu.l.forward(t);
        }
        self.lu_push();
        self.say(format!("levelup: step {}", self.lu().l.step));
        self.lu_show_steps(w)?;
        self.lu_show_main(w)
    }

    /// A step's screen backed out of: the step entered again (its stats reset).
    pub(super) fn lu_step_back(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        self.lu_pull();
        let t = &self.tables;
        if let Some(lu) = self.levelup.as_mut() {
            lu.l.step -= 1;
            lu.l.forward(t);
        }
        self.lu_push();
        self.lu_show_steps(w)?;
        self.lu_show_main(w)
    }

    /// The panel's back: the step before; at the first the
    /// level up is cancelled.
    pub(super) fn lu_back(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        self.lu_pull();
        let t = &self.tables;
        let moved = self.levelup.as_mut().is_some_and(|lu| lu.l.back(t));
        self.lu_push();
        if !moved {
            return self.lu_cancel(w);
        }
        self.lu_show_steps(w)?;
        self.lu_show_main(w)
    }

    /// BTN_CANCEL: every step undone, the copy restored, the
    /// panels down; nothing is sent.
    fn lu_cancel(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        for k in [Kind::Powers, Kind::Feats, Kind::Skills, Kind::Abilities, Kind::LevelUpPanel, Kind::LevelUpMain] {
            self.remove(w, k)?;
        }
        self.say("levelup: cancelled".into());
        let lu = self.lu_mut();
        lu.l.new = lu.l.old.clone();
        lu.over = true;
        Ok(())
    }

    /// and : the finish's grants, the message ( from the
    /// copy and the edited stats), the panels down.
    fn lu_finish(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        self.lu_pull();
        let t = &self.tables;
        let skill_count = t.skill_count() as u8;
        let Some(lu) = self.levelup.as_mut() else { return Ok(()) };
        let (m, level, delta) = lu.l.finish(t);
        let message = tsl_rules::levelup::LevelUpMessage { class: m.class, ability: m.ability, skills: m.skills.clone(), skill_points: m.skill_points, feats: m.feats.clone(), known: m.known.clone(), removed: m.removed.clone() };
        lu.frame = Some(tsl_sim::levelup::client_frame(&message, level, skill_count, delta));
        lu.over = true;
        let und_suffix = match (lu.undivided_prestige_eligible, lu.undivided_archetype) {
            (_, Some(arch)) => format!(", undivided_archetype={}", arch.label()),
            (true, None) => ", undivided_prestige=eligible".to_string(),
            (false, None) => String::new(),
        };
        let line = format!("levelup: finished: class {} level {level}, ability {:?}, skills {:?}, {} skill points left, feats {:?}, powers {:?}{und_suffix}", m.class, m.ability, m.skills, m.skill_points, m.feats, m.known);
        for k in [Kind::LevelUpPanel, Kind::LevelUpMain] {
            self.remove(w, k)?;
        }
        self.say(line);
        // The standalone's simulation takes the message (HandlePlayerToServerLevelUpMessage).
        let Some(lu) = self.levelup.as_mut() else { return Ok(()) };
        let id = lu.id;
        if let (Some(runner), Some(frame)) = (lu.runner.as_mut(), lu.frame.clone()) {
            let outcome = tsl_sim::levelup::frame(runner, id, &frame);
            let level = tsl_sim::levelup::creature_level(runner, id);
            let sheet = crate::menu_data::sheet(runner, id);
            let line = match (outcome, sheet) {
                (Some(Ok(r)), Some(s)) => format!(
                    "levelup: the server: levelled {} to level {:?}; STR..CHA {:?}, vitality {}/{}, force {:?}, saves {:?}",
                    r.levelled,
                    level,
                    s.abilities.map(|a| a.0),
                    s.vitality.0,
                    s.vitality.1,
                    s.force,
                    s.saves
                ),
                (other, _) => format!("levelup: the server: {other:?}"),
            };
            self.say(line);
        }
        Ok(())
    }

    // --- The attributes ------------------------------------

    fn lu_abilities_screen(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        self.abilities_screen(w)?;
        let p = LevelPointBuy::new(&self.character().stats);
        self.lu_mut().point_buy = Some(p);
        if let Some(s) = self.screen(Kind::Abilities) {
            Edit { w }.strref(s, "MAIN_TITLE_LBL", 0x42f)?;
        }
        self.lu_show_abilities(w)
    }

    /// The rows: the values, their modifiers, the minus buttons shown above the entry value
    /// the plus buttons always; the point; the cost 1.
    pub(super) fn lu_show_abilities(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(p) = self.lu().point_buy.clone() else { return Ok(()) };
        let row = self.ability_row;
        let Some(s) = self.screen(Kind::Abilities) else { return Ok(()) };
        let description = w.host.talk(ABILITY_DESCRIPTIONS[row]);
        let mut e = Edit { w };
        e.text(s, "REMAINING_SELECTIONS_LBL", p.points.to_string().as_bytes())?;
        for (i, name) in ABILITY_ROWS.iter().enumerate() {
            let v = p.values[i];
            e.text(s, &format!("{name}_POINTS_BTN"), v.to_string().as_bytes())?;
            e.text(s, &format!("LBL_BONUS_{name}"), chargen::modifier_text(v).as_bytes())?;
            e.visible(s, &format!("{name}_MINUS_BTN"), v != p.entry[i])?;
            e.visible(s, &format!("{name}_PLUS_BTN"), true)?;
            let colour = if i == row { LIGHT } else { GREEN };
            e.color(s, &format!("{name}_POINTS_BTN"), colour)?;
            e.color(s, &format!("{name}_LBL"), colour)?;
        }
        e.text(s, "COST_POINTS_LBL", b"1")?;
        e.description(s, "LB_DESC", "LB_DESC item", &description)?;
        Ok(())
    }

    /// The attribute screen's handlers in the level up.
    pub(super) fn lu_abilities_press(&mut self, w: &mut MemWorld<ResHost>, t: &str) -> Res<()> {
        if let Some(i) = ABILITY_ROWS.iter().position(|r| t == format!("{r}_PLUS_BTN")) {
            self.ability_row = i;
            if let Some(p) = self.lu_mut().point_buy.as_mut() {
                p.raise(i);
            }
        } else if let Some(i) = ABILITY_ROWS.iter().position(|r| t == format!("{r}_MINUS_BTN")) {
            self.ability_row = i;
            if let Some(p) = self.lu_mut().point_buy.as_mut() {
                p.lower(i);
            }
        } else if let Some(i) = ABILITY_ROWS.iter().position(|r| t == format!("{r}_POINTS_BTN")) {
            self.ability_row = i;
        } else {
            match t {
                "BTN_ACCEPT" => {
                    let Some(p) = self.lu().point_buy.clone() else { return Ok(()) };
                    if p.points >= 1 {
                        self.message(w, chargen::Refused::PointsLeft.strref());
                        return Ok(());
                    }
                    let tables = &self.tables;
                    if let Some(c) = self.character.as_mut() {
                        p.apply(tables, &mut c.stats);
                    }
                    self.say(format!("attributes {:?}", self.character().stats.base));
                    self.remove(w, Kind::Abilities)?;
                    return self.lu_step_done(w);
                }
                // virtual method's 0x2a: only with the point left.
                "BTN_RECOMMENDED" => {
                    let st = self.character().stats.clone();
                    let tables = &self.tables;
                    if let Some(p) = self.levelup.as_mut().and_then(|l| l.point_buy.as_mut())
                        && p.points > 0
                    {
                        p.recommended(tables, &st);
                    }
                }
                "BTN_BACK" => {
                    self.remove(w, Kind::Abilities)?;
                    return self.lu_step_back(w);
                }
                _ => {}
            }
        }
        self.lu_show_abilities(w)
    }

    // --- The powers (CSWGuiPowersLevelUp) --------------------------------------------------------

    fn power_name(&self, w: &mut MemWorld<ResHost>, spell: i32) -> Vec<u8> {
        let strref = self.lu().spells.get(spell as usize).map_or(-1, |s| s.name);
        if strref >= 0 { w.host.talk(strref as u32) } else { Vec::new() }
    }

    fn lu_powers_screen(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let mut s = load(w, Kind::Powers, "pwrlvlup_p", (1, 1), &tags(&POWERS))?;
        if let Some(lb) = s.get("LB_POWERS") {
            w.vcall(lb, V_SELECT_ON_LEFT_CLICK, &[1])?;
        }
        let mut e = Edit { w };
        e.description_item(&mut s, "LB_DESC", "LB_DESC item")?;
        for tag in ["RECOMMENDED_BTN", "SELECT_BTN", "ACCEPT_BTN", "BACK_BTN"] {
            e.no_highlight(&s, tag)?;
        }
        let mut names: Vec<(i32, Vec<u8>)> = Vec::new();
        let known: Vec<i32> = self.character().stats.known.iter().take(self.character().stats.class_count as usize).flatten().copied().collect();
        for &k in &known {
            names.push((k, self.power_name(w, k)));
        }
        let mut sorted: Vec<i32> = Vec::new();
        for (k, n) in &names {
            let at = sorted.iter().position(|o| names.iter().find(|x| x.0 == *o).is_some_and(|x| x.1 > *n));
            match at {
                Some(i) => sorted.insert(i, *k),
                None => sorted.push(*k),
            }
        }
        let automatic = match self.character.as_mut() {
            Some(c) => lu::automatic_powers(&mut c.stats),
            None => Vec::new(),
        };
        let left = lu::powers_to_pick(&self.tables, &self.character().stats);
        let is_pc = self.character().stats.tag.is_empty();
        let chart = lu::power_chart(&self.tables, &self.character().stats, &self.lu().spells, true);
        // The chart's rows, their
        // row items LB_POWERS's items (CSWGuiSkillFlow, 262 x 40 at 800 x 600).
        let ids: Vec<[u32; 3]> = chart.iter().map(|r| r.map(|sp| if sp < 0 { tsl_render::flow_chart::NO_FEAT } else { sp as u32 })).collect();
        let spells = &self.lu().spells;
        let icon = |id: u32| spells.get(id as usize).map(|sp| sp.icon[..sp.icon.iter().position(|&b| b == 0).unwrap_or(16)].to_ascii_lowercase()).unwrap_or_default();
        let flow = crate::gui_chargen::flow::FlowList::new(w, s.get("LB_POWERS"), &ids, &icon)?;
        for (i, it) in flow.items.iter().enumerate() {
            s.extra.push((format!("power row {i}"), *it));
        }
        self.add(w, s, 3)?;
        // : the first row's first power selected.
        let selected = chart.first().map_or(-1, |r| r[0]);
        self.say(format!("powers: {} lines, {} to pick", chart.len(), left));
        let popup = automatic.clone();
        self.lu_mut().powers = Some(PowerPick { known: sorted, left, budget: left.wrapping_add(1), automatic, chart, selected, is_pc, flow, ..PowerPick::default() });
        self.lu_refresh_powers(w)?;
        let ids: Vec<u16> = popup.iter().map(|&p| p as u16).collect();
        self.popups(w, true, u32::from(!popup.is_empty()), &ids)?;
        Ok(())
    }

    /// (the available list) and (the chart's cells' states, the selection), the picks left
    /// the selected power's name and description.
    pub(super) fn lu_refresh_powers(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(mut p) = self.lu().powers.clone() else { return Ok(()) };
        let spells = std::mem::take(&mut self.lu_mut().spells);
        let mut names: std::collections::HashMap<i32, Vec<u8>> = std::collections::HashMap::new();
        for id in 0..spells.len() as i32 {
            let strref = spells[id as usize].name;
            if strref > 0 {
                names.insert(id, w.host.talk(strref as u32));
            }
        }
        let st = self.character().stats.clone();
        let exclude: Vec<i32> = p.known.iter().chain(&p.automatic).copied().collect();
        let mut available = Powers { spells: &spells }.available(&self.tables, &st, p.budget, &p.picked, &exclude, &|id| names.get(&id).cloned().unwrap_or_default());
        // Companions cannot learn PC-only powers (6, 0xe); exclude them from `p.available` so
        // high-level Jedi companions who know every other power never softlock on Accept.
        if !p.is_pc {
            available.retain(|&id| !is_pc_only_power(id));
        }
        self.lu_mut().spells = spells;
        p.available = available;
        {
            let PowerPick { known, picked, available, automatic, is_pc, selected, flow, .. } = &mut p;
            let chart = &mut flow.chart;
            chart.set_states(3);
            for &k in known.iter() {
                chart.set_feat_state(k as u32, 1);
            }
            for &k in picked.iter() {
                chart.set_feat_state(k as u32, 4);
            }
            for &k in available.iter() {
                chart.set_feat_state(k as u32, if !*is_pc && (k == 6 || k == 0xe) { 3 } else { 0 });
            }
            for &k in automatic.iter() {
                chart.set_feat_state(k as u32, 2);
            }
            if *selected == -1 {
                *selected = chart.first() as i32;
            }
            chart.select(*selected as u32);
        }
        let row = p.flow.chart.row as usize;
        let item = p.flow.items.get(row).copied();
        let left = p.left;
        let selected = Some(p.selected).filter(|&s| s >= 0);
        self.lu_mut().powers = Some(p);
        if let (Some(lb), Some(item)) = (self.screen(Kind::Powers).and_then(|s| s.get("LB_POWERS")), item) {
            w.tcall(super::F_LB_SELECT_CONTROL, lb, &[item, 0])?;
            w.reset_scratch();
        }
        let description = match selected {
            Some(id) => {
                let d = self.lu().spells.get(id as usize).map_or(-1, |s| s.description);
                if d >= 0 { w.host.talk(d as u32) } else { Vec::new() }
            }
            None => Vec::new(),
        };
        let name = selected.map(|id| self.power_name(w, id)).unwrap_or_default();
        if let Some(s) = self.screen(Kind::Powers) {
            let mut e = Edit { w };
            e.text(s, "REMAINING_SELECTIONS_LBL", left.to_string().as_bytes())?;
            e.text(s, "LBL_POWER", &name)?;
            e.description(s, "LB_DESC", "LB_DESC item", &description)?;
        }
        // (flow_screens.rs `power_shown`; its state is : known 2, picked 1, available 0, automatic
        // 4, the rest 3) and virtual method: SELECT_BTN's text, colours and glyph; LBL_POWER and the
        // description are the ones above.
        if let (Some(id), Some(p)) = (selected, self.lu().powers.clone()) {
            let state = if p.known.contains(&id) {
                2
            } else if p.picked.contains(&id) {
                1
            } else if p.available.contains(&id) {
                0
            } else if p.automatic.contains(&id) {
                4
            } else {
                3
            };
            let talk = |w: &mut MemWorld<ResHost>, k: u32| [w.host.talk(k), b" ".to_vec(), w.host.talk(0xa5f8)].concat();
            let (add, remove) = (talk(w, 0x9637), talk(w, 0x9638));
            let b = tsl_render::flow_screens::POWERS_SELECT;
            self.select_button(w, Kind::Powers, "SELECT_BTN", b, (&add, &remove), &|h| {
                h.state = state;
                tsl_render::flow_screens::power_shown(h, id as u32);
                tsl_render::flow_screens::select_drawn(h, true, 1f32.to_bits());
            })?;
        }
        Ok(())
    }

    /// The chart's cells CSWGuiSkillFlow::Draw draws (as the feats chart's: the frame
    /// UIBIT_ABI_BACK coloured by state, the power's IconResRef at 0.8, a
    /// quarter's alpha for states 0 and 3, the arrows UIBIT_ABI_ARROW before the second and third
    /// tiers, hidden into a state-3 cell).
    /// Drawn after the powers panel when it is drawn (`overlay_for`), so a box over the screen leaves them in view.
    pub(super) fn power_overlay(&self, w: &mut MemWorld<ResHost>, panel: u32) -> Vec<tsl_gui::mem::Draw> {
        let (Some(lu), Some(s)) = (self.levelup.as_ref(), self.screen(Kind::Powers)) else { return Vec::new() };
        let Some(p) = lu.powers.as_ref() else { return Vec::new() };
        if s.panel != panel || !Chargen::panel_drawn(w, s.panel) {
            return Vec::new();
        }
        let Some(lb) = s.get("LB_POWERS") else { return Vec::new() };
        p.flow.draw(w, lb)
    }

    fn lu_power_toggle(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(mut p) = self.lu().powers.clone() else { return Ok(()) };
        let id = p.selected;
        if p.available.contains(&id) {
            if !(!p.is_pc && is_pc_only_power(id)) && p.left != 0 {
                p.picked.push(id);
                p.left -= 1;
            }
        } else if p.picked.contains(&id) {
            let spells = std::mem::take(&mut self.lu_mut().spells);
            let st = self.character().stats.clone();
            let auto = &p.automatic;
            unpick_power_cascade(
                &mut p.picked,
                &mut p.left,
                id,
                |cand| {
                    usize::try_from(cand)
                        .ok()
                        .and_then(|idx| spells.get(idx))
                        .map_or(([-1; 5], [-1; 5]), |sp| (sp.master_spell_ids, sp.prerequisite_ids))
                },
                |req| st.knows(req) || auto.contains(&req),
            );
            self.lu_mut().spells = spells;
        }
        self.lu_mut().powers = Some(p);
        self.lu_refresh_powers(w)
    }

    fn lu_powers_recommended(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(mut p) = self.lu().powers.clone() else { return Ok(()) };
        p.left += p.picked.len() as u8;
        p.picked.clear();
        let spells = std::mem::take(&mut self.lu_mut().spells);
        let st = self.character().stats.clone();
        let rec = Powers { spells: &spells }.recommended(&self.tables, &st);
        self.lu_mut().spells = spells;
        for r in rec {
            if !p.is_pc && is_pc_only_power(r) {
                continue;
            }
            if p.left != 0 && !p.picked.contains(&r) {
                p.picked.push(r);
                p.left -= 1;
            }
        }
        self.say(format!("message 0xa511: the recommended powers {:?}", p.picked));
        self.lu_mut().powers = Some(p);
        self.lu_refresh_powers(w)
    }

    /// : with picks left and powers to pick the message 0x1eba5; else the picks
    /// join the last slot's known powers, the screen goes, the step is done.
    fn lu_powers_accept(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(p) = self.lu().powers.clone() else { return Ok(()) };
        if p.left != 0 && !p.available.is_empty() {
            self.message(w, 0x1eba5);
            return Ok(());
        }
        if let Some(c) = self.character.as_mut() {
            let last = c.stats.class_count.wrapping_sub(1);
            for &k in &p.picked {
                c.stats.add_known(last, k);
            }
        }
        self.say(format!("powers {:?}", p.picked));
        self.remove(w, Kind::Powers)?;
        self.lu_step_done(w)
    }

    /// The left button down on `c` while the powers screen is the front one: on LB_POWERS (select-on-left-click, set by
    /// the constructor) the list's HandleLMouseDown fires 0x1f9 first when it is a double click (the manager's
    /// bit 0), then selects the row under the mouse and fires 0x1f8, as on the feats screen (`pressed`). The handlers:
    /// - (0x1f8): the cell holding the point in the row now selected becomes the chart's selection
    /// and is shown.
    ///
    /// The release does nothing to the chart (LB_POWERS has no 0x27 handler).
    pub(super) fn lu_powers_pressed(&mut self, w: &mut MemWorld<ResHost>, c: u32) -> Res<()> {
        let Some(lb) = self.screen(Kind::Powers).and_then(|s| s.get("LB_POWERS")) else { return Ok(()) };
        if c != lb {
            return Ok(());
        }
        if (w.r32(lb + control::FLAGS)? >> 3) & 1 == 0 {
            self.say("powers: press on LB_POWERS: the list is disabled, no chart event".to_string());
            return Ok(());
        }
        // The row the list had selected before the press is gone by now (HandleLMouseDown selected the new one after
        // 0x1f9): it is taken as the chart's selected power's row (`before`, below), as the feats screen does; only a
        // press selects a row of this list, and the press's 0x1f8 selects a power of that row.
        let at = w.scratch(4)?;
        let hit = w.tcall(tsl_gui::funcs::controls::F_LISTBOX_HIT_LOCAL, lb, &[at])?;
        let index = w.ri32(at)?;
        w.reset_scratch();
        let (x, y) = (w.ri32(lb + tsl_gui::obj::listbox::LOCAL_X)?, w.ri32(lb + tsl_gui::obj::listbox::LOCAL_Y)?);
        let double = w.r32(w.manager + tsl_gui::obj::manager::FLAGS)? & 1 != 0;
        if hit == 0 || index < 0 {
            let on = if index < 0 && hit != 0 { "its scroll bar" } else { "no row" };
            self.say(format!("powers: press on LB_POWERS at ({x}, {y}) of its item area, on {on}: no chart event"));
            return Ok(());
        }
        let r = index as usize;
        let Some(mut p) = self.lu().powers.clone() else { return Ok(()) };
        p.flow.lay_out(w);
        let Some(row_e) = p.flow.row_extent(w, r).filter(|_| r < p.flow.chart.rows.len()) else {
            self.say(format!("powers: press on LB_POWERS row {r} at ({x}, {y}): no chart row {r}"));
            return Ok(());
        };
        if !row_e.contains_inclusive(x, y) {
            self.say(format!("powers: press on LB_POWERS at ({x}, {y}), right of row {r}'s flow ({}, {}, {} x {}): no row, no chart event", row_e.left, row_e.top, row_e.width, row_e.height));
            return Ok(());
        }
        self.say(format!("powers: press on LB_POWERS row {r} at ({x}, {y}), double click {double}"));
        use tsl_render::flow_screens::{self as screens, fun};
        if double {
            // 0x1f9 runs before the press selects the row: GetSelectedControl answers the chart's row.
            let before = p.flow.items.get(p.flow.chart.row as usize).copied();
            let then = {
                let mut h = super::flow::Handlers::new(w, screens::POWERS.chart, &mut p.flow, lb, screens::POWERS.list);
                h.selected_item = before;
                screens::double_clicked(&mut h, screens::POWERS, fun::POWERS_TOGGLE);
                h.then
            };
            self.lu_mut().powers = Some(p.clone());
            match then.iter().find(|t| t.0 == fun::POWERS_TOGGLE) {
                Some((_, a)) => {
                    self.say(format!("powers: 0x1f9: the cell at the point in the row selected before holds power {}, the chart's selected one: picked or put back", a[0]));
                    self.lu_power_toggle(w)?;
                }
                None => self.say(format!("powers: 0x1f9: the cell at the point is not the chart's selected power ({}): nothing", p.selected)),
            }
            let Some(q) = self.lu().powers.clone() else { return Ok(()) };
            p = q;
        }
        let then = {
            let mut h = super::flow::Handlers::new(w, screens::POWERS.chart, &mut p.flow, lb, screens::POWERS.list);
            screens::pressed(&mut h, screens::POWERS, fun::POWERS_SHOW);
            h.then
        };
        self.lu_mut().powers = Some(p);
        for (function, args) in then {
            if function != fun::POWERS_SHOW {
                continue;
            }
            let power = args[0] as i32;
            if args[0] == 0xffff {
                self.say(format!("powers: 0x1f8: row {r} has no power at the point or in its first cell: nothing"));
                continue;
            }
            let name = self.power_name(w, power);
            self.say(format!("powers: 0x1f8: row {r}'s cell at the point holds power {power} ({}): selected and shown", String::from_utf8_lossy(&name)));
            if let Some(p) = self.lu_mut().powers.as_mut() {
                p.selected = power;
            }
            self.lu_refresh_powers(w)?;
        }
        Ok(())
    }

    /// The powers screen's buttons.
    pub(super) fn lu_powers_press(&mut self, w: &mut MemWorld<ResHost>, c: Option<u32>, t: &str) -> Res<()> {
        let _ = c;
        match t {
            "SELECT_BTN" => self.lu_power_toggle(w),
            "RECOMMENDED_BTN" => self.lu_powers_recommended(w),
            "ACCEPT_BTN" => self.lu_powers_accept(w),
            // : back; the screen goes, the step is entered again.
            "BACK_BTN" => {
                self.remove(w, Kind::Powers)?;
                self.lu_step_back(w)
            }
            _ => Ok(()),
        }
    }

    /// A power of the chart selected by number (the drive's `click=power N`: row N's first
    /// tier, or `power N.T` its tier T, from 1).
    pub fn lu_select_power(&mut self, w: &mut MemWorld<ResHost>, row: usize, tier: usize) -> Res<()> {
        if let Some(p) = self.levelup.as_mut().and_then(|l| l.powers.as_mut())
            && let Some(r) = p.chart.get(row)
        {
            let s = r[tier.min(2)];
            if s >= 0 {
                p.selected = s;
                p.flow.chart.select(s as u32);
            }
        }
        self.lu_refresh_powers(w)
    }

    /// The level up's panel presses.
    pub(super) fn lu_press(&mut self, w: &mut MemWorld<ResHost>, kind: Kind, t: &str) -> Res<()> {
        match kind {
            Kind::LevelUpPanel => {
                if let Some(n) = t.strip_prefix("BTN_STEPNAME").and_then(|n| n.parse::<usize>().ok()) {
                    self.lu_step_clicked(w, n - 1)
                } else if t == "BTN_BACK" {
                    self.lu_back(w)
                } else if t == "BTN_CANCEL" {
                    self.lu_cancel(w)
                } else {
                    Ok(())
                }
            }
            Kind::Powers => {
                let c = self.screen(Kind::Powers).and_then(|s| s.get(t));
                let _ = c;
                self.lu_powers_press(w, None, t)
            }
            _ => Ok(()),
        }
    }
}

/// PC-only Force Powers (Force Enlightenment / Crush / Breath Control slots 6 and 0xe) that
/// companions are not permitted to pick on the Force Powers screen.
fn is_pc_only_power(id: i32) -> bool {
    id == 6 || id == 0xe
}

/// Removes `id` from `picked` and transitively cascades removal of any remaining picked powers
/// whose prerequisites (`prerequisite_ids` / `master_spell_ids`) are no longer satisfied, returning
/// every removed pick to `left`.
fn unpick_power_cascade(
    picked: &mut Vec<i32>,
    left: &mut u8,
    id: i32,
    prereqs_of: impl Fn(i32) -> ([i32; 5], [i32; 5]),
    knows: impl Fn(i32) -> bool,
) {
    let before = picked.len();
    picked.retain(|&x| x != id);
    if picked.len() == before {
        return;
    }
    *left = left.saturating_add(1);
    loop {
        let mut removed = false;
        let mut i = 0;
        while i < picked.len() {
            let cand = picked[i];
            let (masters, prereqs) = prereqs_of(cand);
            let met = [&masters, &prereqs].into_iter().all(|list| {
                list.iter()
                    .take_while(|&&req| req != -1)
                    .all(|&req| knows(req) || picked.iter().any(|&x| x != cand && x == req))
            });
            if !met {
                picked.remove(i);
                *left = left.saturating_add(1);
                removed = true;
            } else {
                i += 1;
            }
        }
        if !removed {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{is_pc_only_power, level_up_class_label, prestige_class_eligible, unpick_power_cascade};
    use crate::gui_chargen::Kind;
    use crate::gui_menu::tests::setup_at;
    use crate::gui_menu::{Act, ScreenId};

    #[test]
    fn undivided_level_15_prestige_eligibility_matches_rules_in_gui_levelup() {
        let mut exile = tsl_world::Creature::new(tsl_world::ObjectId(0x8000_0001));
        exile.player_created = 1;
        exile.stats.is_pc = 1;
        exile.stats.good_evil = 50;
        exile.stats.rules.class_count = 1;
        exile.stats.rules.classes[0].class = 4; // Jedi Consular
        exile.stats.rules.classes[0].level = 15;

        // Vanilla non-Undivided neutral (good_evil = 50) rejected on all 6 prestige classes.
        for class in 0xb..=0x10 {
            assert!(!prestige_class_eligible(&exile, class, false));
        }
        // Undivided Level 15 Exile (good_evil = 50, undivided_unlocked = true) unlocks all 6 classic
        // classes AND all 3 Undivided Echo chassis (`0xb` Duelist, `0xd` Historian, `0xc` Manipulator)!
        for class in 0xb..=0x10 {
            assert!(prestige_class_eligible(&exile, class, true));
        }
        for arch in [
            tsl_rules::levelup::UndividedPrestigeArchetype::EchoDuelist,
            tsl_rules::levelup::UndividedPrestigeArchetype::EchoHistorian,
            tsl_rules::levelup::UndividedPrestigeArchetype::EchoManipulator,
        ] {
            let class_id = arch.underlying_class_id().expect("echo chassis");
            assert!(prestige_class_eligible(&exile, class_id, true));
            assert!(!prestige_class_eligible(&exile, class_id, false));
        }
        // Strict Level 15 floor holds even with Undivided unlock.
        exile.stats.rules.classes[0].level = 14;
        for class in 0xb..=0x10 {
            assert!(!prestige_class_eligible(&exile, class, true));
        }

        // Non-PC companion (e.g. Visas Marr with Force-bond undivided_tier >= 1) MUST NEVER unlock prestige!
        let mut visas = tsl_world::Creature::new(tsl_world::ObjectId(0x8000_0002));
        visas.object.tag = b"visasmarr".to_vec();
        visas.player_created = 0;
        visas.stats.is_pc = 0;
        visas.stats.rules.class_count = 1;
        visas.stats.rules.classes[0].class = 5; // Jedi Sentinel
        visas.stats.rules.classes[0].level = 15;
        for ge in [50u16, 80, 20] {
            visas.stats.good_evil = ge;
            for class in 0xb..=0x10 {
                assert!(
                    !prestige_class_eligible(&visas, class, true),
                    "companion Visas (align={ge}) must NEVER unlock prestige class {class:#x}"
                );
            }
        }

        // Level-Up LBL_CLASS label mapping: displays Echo Duelist/Historian/Manipulator for Exile only.
        use tsl_rules::levelup::UndividedPrestigeArchetype;
        assert_eq!(
            level_up_class_label(0x0b, true, Some(UndividedPrestigeArchetype::EchoDuelist), b"Jedi Weapon Master".to_vec()),
            b"Echo Duelist"
        );
        assert_eq!(
            level_up_class_label(0x0d, true, Some(UndividedPrestigeArchetype::EchoHistorian), b"Jedi Watchman".to_vec()),
            b"Echo Historian"
        );
        assert_eq!(
            level_up_class_label(0x0c, true, Some(UndividedPrestigeArchetype::EchoManipulator), b"Jedi Master".to_vec()),
            b"Echo Manipulator"
        );
        assert_eq!(
            level_up_class_label(0x0b, true, Some(UndividedPrestigeArchetype::ClassicViaUndivided), b"Jedi Weapon Master".to_vec()),
            b"Jedi Weapon Master"
        );
        assert_eq!(
            level_up_class_label(4, true, Some(UndividedPrestigeArchetype::EchoDuelist), b"Jedi Consular".to_vec()),
            b"Jedi Consular"
        );
        assert_eq!(
            level_up_class_label(0x0b, false, Some(UndividedPrestigeArchetype::EchoDuelist), b"Jedi Weapon Master".to_vec()),
            b"Jedi Weapon Master",
            "companions must NEVER display Echo prestige labels in Level-Up"
        );
    }

    #[test]
    fn unpick_power_cascades_dependent_tiers_and_excludes_pc_only_for_companions() {
        assert!(is_pc_only_power(6));
        assert!(is_pc_only_power(0xe));
        assert!(!is_pc_only_power(1));

        // Synthetic 3-tier Force power chain: 0 -> 1 -> 2, plus independent power 3 and
        // already-known prerequisite chain 10 (known) -> 11 (picked).
        let prereqs_of = |id: i32| match id {
            1 => ([-1; 5], [0, -1, -1, -1, -1]),
            2 => ([-1; 5], [1, -1, -1, -1, -1]),
            11 => ([-1; 5], [10, -1, -1, -1, -1]),
            _ => ([-1; 5], [-1; 5]),
        };
        let knows = |id: i32| id == 10;

        let mut picked = vec![0, 1, 2, 3, 11];
        let mut left = 0u8;
        unpick_power_cascade(&mut picked, &mut left, 0, prereqs_of, knows);
        assert_eq!(picked, vec![3, 11], "unpicking tier 1 must cascade-remove tiers 2 and 3 while keeping independent & known-prereq powers");
        assert_eq!(left, 3, "all three removed picks must return to `left`");
    }

    #[test]
    fn the_feats_popup_hands_on_to_the_powers_popup() {
        let Some((mut w, mut r, player, mut menu)) = setup_at("__REDEMPTION_TEST_SAVES__/201TEL", "201tel") else { return };
        let id = r.server.party.creatures[0];
        let next = r.server.rules.rule_tables.as_ref().map(|t| t.experience[29]).expect("exptable");
        assert!(tsl_sim::levelup::grant_experience(&mut r, id, next));
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Character)).expect("open");
        menu.act(&mut w, &mut r, &player, Act::LevelUp).expect("level up");
        let lu = menu.levelup.as_mut().expect("the level up");
        // Whatever the real level's popups were, close them.
        while lu.front() == Some(Kind::SkillInfo) {
            lu.press_tag(&mut w, "BTN_OK").expect("OK");
        }
        assert!(lu.front().is_some_and(|k| k != Kind::SkillInfo));
        let said = |lu: &crate::gui_chargen::Chargen, what: &str| lu.said.iter().filter(|l| l.contains(what)).count();
        let (before_feats, before_powers) = (said(lu, "message 0xa512"), said(lu, "message 0x1b413"));
        // Feats and powers: the feats popup first, the powers popup when it closes.
        lu.levelup.as_mut().expect("state").l.feats_popup = vec![0x1, 0x2];
        lu.levelup.as_mut().expect("state").l.powers_popup = vec![0, 1];
        lu.show_popups_for_test(&mut w);
        assert_eq!(lu.front(), Some(Kind::SkillInfo));
        assert_eq!(said(lu, "message 0xa512"), before_feats + 1);
        assert_eq!(said(lu, "message 0x1b413"), before_powers);
        lu.press_tag(&mut w, "BTN_OK").expect("OK");
        assert_eq!(lu.front(), Some(Kind::SkillInfo), "the powers popup follows the feats popup");
        assert_eq!(said(lu, "message 0x1b413"), before_powers + 1);
        lu.press_tag(&mut w, "BTN_OK").expect("OK");
        assert_ne!(lu.front(), Some(Kind::SkillInfo), "and its close ends them");
        // Powers only: at once.
        lu.levelup.as_mut().expect("state").l.feats_popup.clear();
        lu.show_popups_for_test(&mut w);
        assert_eq!(lu.front(), Some(Kind::SkillInfo));
        assert_eq!(said(lu, "message 0x1b413"), before_powers + 2);
        lu.press_tag(&mut w, "BTN_OK").expect("OK");
        // Neither: nothing added.
        lu.levelup.as_mut().expect("state").l.powers_popup.clear();
        lu.show_popups_for_test(&mut w);
        assert_ne!(lu.front(), Some(Kind::SkillInfo));
    }
}
