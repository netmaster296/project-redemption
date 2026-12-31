use super::*;
use tsl_formats::ResRef;
use tsl_formats::gff::{Field, Gff, LocString, Struct, Value};

fn text(strref: i32) -> String {
    format!("T{strref}")
}

/// The 2DAs of a small rules set.
fn files(name: &str) -> Option<Vec<u8>> {
    let t = match name {
        // Row 1 has no name (strref 0): "No StrRef: " + its Label.
        "baseitems" => "2DA V2.0\n\n Name Label\n0 100 Short\n1 0 Hidden\n2 102 Long\n",
        // Spells: 0 a Force power (UserType 1), 1 a power that needs 0, 2 a power that needs 1 and 0, 3 a feat-like
        // use (UserType 2), 4 a power without a name.
        "spells" => "2DA V2.0\n\n Label Name UserType Prerequisites\n0 a 500 1 ****\n1 b 501 1 0\n2 c 502 1 1_0\n3 d 503 2 ****\n4 e 0 1 ****\n",
        // Feats: 5 needs 3 and 4, 3 needs 4.
        "feat" => "2DA V2.0\n\n Name PrereqFeat1 PrereqFeat2\n0 600 **** ****\n1 601 **** ****\n2 **** **** ****\n3 603 4 ****\n4 604 **** ****\n5 605 3 4\n",
        "skills" => "2DA V2.0\n\n Name\n0 700\n1 701\n",
        _ => return None,
    };
    Some(t.as_bytes().to_vec())
}

fn rules() -> Rules {
    Rules::load(files)
}

/// A world that records every call, with a creature of two classes and level 5.
#[derive(Default)]
struct World {
    log: Vec<String>,
    feats: Vec<u16>,
    spells: Vec<i32>,
    no_player: bool,
}

impl DebugWorld for World {
    fn player_exists(&mut self) -> bool {
        !self.no_player
    }
    fn class_count(&mut self) -> u8 {
        2
    }
    fn level(&mut self) -> u8 {
        5
    }
    fn can_cast(&mut self, spell: i32) -> bool {
        self.spells.contains(&spell)
    }
    fn add_known_spell(&mut self, class_slot: u8, spell: i32) {
        self.log.push(format!("spell {class_slot} {spell}"));
        self.spells.push(spell);
    }
    fn has_feat(&mut self, feat: u16) -> bool {
        self.feats.contains(&feat)
    }
    fn add_feat(&mut self, feat: u16) {
        self.log.push(format!("feat {feat}"));
        self.feats.push(feat);
    }
    fn set_skill_rank(&mut self, skill: u8, rank: u8) {
        self.log.push(format!("skill {skill} {rank}"));
    }
    fn acquire_item(&mut self, resref: &str) {
        self.log.push(format!("item {resref}"));
    }
    fn warp(&mut self, module: &str) {
        self.log.push(format!("warp {module}"));
    }
}

/// The label's text.
#[test]
fn the_build_label() {
    assert_eq!(build_text(), "Build: 427");
    assert_eq!((GUI, LIST_TAG, BUILD_TAG), ("debug_p", "LB_OPTIONS", "LBL_BUILD"));
}

/// The loaders fill the tables the menus index: three base items, five spells, six feats (five defined), two skills.
#[test]
fn the_tables_load_from_the_2das() {
    let r = rules();
    assert_eq!(r.base_items.iter().map(|b| b.name).collect::<Vec<_>>(), [100, 0, 102]);
    assert_eq!(r.base_labels, ["Short", "Hidden", "Long"]);
    assert_eq!(r.spells.iter().map(|s| (s.name, s.user_type)).collect::<Vec<_>>(), [(500, 1), (501, 1), (502, 1), (503, 2), (0, 1)]);
    assert_eq!(r.defined_feats, [0, 1, 3, 4, 5, 270, 271]);
    assert_eq!(r.skills.iter().map(|s| s.name).collect::<Vec<_>>(), [700, 701]);
}

/// : "Back" first, then one button per base item; an item with no name shows "No StrRef: " and the Label.
#[test]
fn the_create_item_menu_lists_back_and_every_base_item() {
    let m = CreateItemMenu::new(&rules(), &text);
    assert_eq!(m.entries, ["Back", "T100", "No StrRef: Hidden", "T102"]);
    assert_eq!((m.count(), m.nav), (3, 0));
}

#[test]
fn the_create_item_buttons() {
    let m = CreateItemMenu::new(&rules(), &text);
    assert_eq!(m.press(0, true), [Effect::Hide(Panel::CreateItem)]);
    assert_eq!(m.press(2, true), [Effect::Hide(Panel::CreateItem), Effect::LoadItems(1), Effect::Show(Panel::CreateItemSub)]);
    assert!(m.press(2, false).is_empty() && m.press(9, true).is_empty());
}

/// : Back (0x28, 0x2e) hides; up (0x31, 0x3d) and down (0x32, 0x3e) walk the counter 0..=n with the wrap at
/// either end, clicking when the panel has a manager; a release does nothing.
#[test]
fn the_create_item_menus_counter() {
    let mut m = CreateItemMenu::new(&rules(), &text);
    for back in EV_BACK {
        assert_eq!(m.input(back, true, true), [Effect::Hide(Panel::CreateItem)]);
    }
    // n = 3: up from 0 is 3, then 2, 1, 0; down from 0 walks up to 3 and back to 0.
    assert_eq!(m.input(0x31, true, true), [Effect::Sound(1)]);
    assert_eq!(m.nav, 3);
    for (event, want) in [(0x31, 2), (0x3d, 1), (0x31, 0)] {
        m.input(event, true, true);
        assert_eq!(m.nav, want);
    }
    for want in [1, 2, 3, 0] {
        m.input(0x32, true, false);
        assert_eq!(m.nav, want);
    }
    m.input(0x3e, true, false);
    assert_eq!(m.nav, 1);
    // No click without a manager; none on a release; nothing for other events.
    assert!(m.input(0x32, true, false).is_empty() && m.input(0x32, false, true).is_empty() && m.input(0x27, true, true).is_empty());
    assert_eq!(m.nav, 2);
}

fn uti(template: &str, base_item: Option<i32>, name: Option<LocString>) -> Uti {
    Uti { template: template.to_string(), base_item, name }
}

fn name(strref: Option<u32>, english: Option<&str>) -> LocString {
    LocString { strref, strings: english.map(|s| vec![(0, s.to_string())]).unwrap_or_default() }
}

fn tlk(strref: u32) -> Option<String> {
    (strref < 1000).then(|| format!("tlk{strref}"))
}

/// : the blueprints whose BaseItem field reads and equals the base item, as "name (template)", with the
/// resource's name kept for the press. A UTI without the BaseItem field (its success flag 0), or of another item, is
/// left out; the name is the inline English string, else the talk table's, else empty.
#[test]
fn load_items_filters_by_base_item_and_composes_the_text() {
    let utis = vec![
        ("a_blaster".to_string(), uti("a_blaster", Some(5), Some(name(Some(7), Some("Blaster"))))),
        ("b_other".to_string(), uti("b_other", Some(6), Some(name(None, Some("Other"))))),
        ("c_nobase".to_string(), uti("c_nobase", None, Some(name(None, Some("Lost"))))),
        ("d_tlk".to_string(), uti("d_tlk", Some(5), Some(name(Some(9), None)))),
        ("e_empty".to_string(), uti("e_empty", Some(5), Some(name(Some(5000), None)))),
        ("f_noname".to_string(), uti(BAD_BLUEPRINT, Some(5), None)),
    ];
    let mut s = CreateItemSubMenu::default();
    s.load(5, &utis, &tlk);
    assert_eq!(s.texts, ["Blaster (a_blaster)", "tlk9 (d_tlk)", " (e_empty)", " (bad_blueprint)"]);
    assert_eq!(s.resources, ["a_blaster", "d_tlk", "e_empty", "f_noname"]);
    assert_eq!(s.entries()[0], "Back");
    assert_eq!(s.entries().len(), 5);
    // The BaseItem 0 with a field that exists is a match too (the success flag is the test, not the value).
    let mut zero = CreateItemSubMenu::default();
    zero.load(0, &[("x".to_string(), uti("x", Some(0), None))], &tlk);
    assert_eq!(zero.resources, ["x"]);
}

/// The inline string wins over the talk table; language 0 gender 0 is key 0.
#[test]
fn a_localized_names_text() {
    assert_eq!(loc_text(&name(Some(7), Some("Inline")), &tlk), "Inline");
    assert_eq!(loc_text(&name(Some(7), None), &tlk), "tlk7");
    assert_eq!(loc_text(&name(None, None), &tlk), "");
    // A string for another language (key 2: language 1) is not the player's.
    let other = LocString { strref: None, strings: vec![(2, "Deutsch".into())] };
    assert_eq!(loc_text(&other, &tlk), "");
}

/// A UTI as the game's file holds it: TemplateResRef, BaseItem and LocalizedName read by name, the template defaulting
/// to "BAD_BLUEPRINT" (lower-cased by the CResRef copy), the base item missing when the field is.
#[test]
fn a_uti_is_read_by_its_field_names() {
    let field = |label: &str, value: Value| Field { label: label.to_string(), value };
    let root = Struct {
        id: 0xffff_ffff,
        fields: vec![
            field("TemplateResRef", Value::ResRef(ResRef::new("g_w_blstrpstl001"))),
            field("BaseItem", Value::Int(5)),
            field("LocalizedName", Value::LocString(LocString { strref: Some(31), strings: vec![(0, "Blaster Pistol".into())] })),
        ],
    };
    let bytes = Gff { file_type: "UTI ".to_string(), root }.write();
    let u = read_uti(&bytes).unwrap();
    assert_eq!(u.template, "g_w_blstrpstl001");
    assert_eq!(u.base_item, Some(5));
    assert_eq!(u.name.as_ref().map(|n| loc_text(n, &tlk)).as_deref(), Some("Blaster Pistol"));
    let bare = Gff { file_type: "UTI ".to_string(), root: Struct { id: 0xffff_ffff, fields: Vec::new() } }.write();
    let u = read_uti(&bare).unwrap();
    assert_eq!((u.template.as_str(), u.base_item, u.name.is_none()), (BAD_BLUEPRINT, None, true));
    assert!(read_uti(b"not a gff").is_none());
}

#[test]
fn the_sub_menus_buttons() {
    let utis = vec![("a".to_string(), uti("ta", Some(1), None)), ("b".to_string(), uti("tb", Some(1), None))];
    let mut s = CreateItemSubMenu::default();
    s.load(1, &utis, &tlk);
    let mut w = World::default();
    assert!(s.press(2, false, &mut w).is_empty());
    assert_eq!(s.press(2, true, &mut w), [Effect::Hide(Panel::CreateItemSub)]);
    assert_eq!(w.log, ["item b"]);
    // The clear: lists empty, counter -99.
    assert_eq!((s.texts.len(), s.resources.len(), s.nav), (0, 0, SUB_CLEARED));
    s.load(1, &utis, &tlk);
    s.nav = 0;
    assert_eq!(s.press(0, true, &mut w), [Effect::Hide(Panel::CreateItemSub), Effect::Show(Panel::CreateItem)]);
    assert_eq!(w.log.len(), 1);
}

/// : the -99 left by the clear becomes -1 first; up from 0 goes to count - 1 (the buttons' count), down walks to
/// count and wraps to 0; Back is the hide without the show.
#[test]
fn the_sub_menus_counter() {
    let mut s = CreateItemSubMenu::default();
    s.load(1, &[("a".to_string(), uti("ta", Some(1), None)), ("b".to_string(), uti("tb", Some(1), None))], &tlk);
    // Three buttons (Back and two items).
    s.clear();
    assert_eq!(s.nav, SUB_CLEARED);
    s.load(1, &[("a".to_string(), uti("ta", Some(1), None)), ("b".to_string(), uti("tb", Some(1), None))], &tlk);
    // From -99 up: -1, which neither branch moves.
    assert_eq!(s.input(0x31, true, true), [Effect::Sound(1)]);
    assert_eq!(s.nav, -1);
    // From -99 down: -1, then 0.
    s.nav = SUB_CLEARED;
    s.input(0x32, true, true);
    assert_eq!(s.nav, 0);
    // Up from 0: count - 1 = 2; then 1, 0.
    s.input(0x3d, true, true);
    assert_eq!(s.nav, 2);
    s.input(0x31, true, true);
    s.input(0x31, true, true);
    assert_eq!(s.nav, 0);
    // Down: 1, 2, 3 (= count), then 0.
    for want in [1, 2, 3, 0] {
        s.input(0x3e, true, true);
        assert_eq!(s.nav, want);
    }
    // Back: the hide, and the clear.
    assert_eq!(s.input(0x2e, true, true), [Effect::Hide(Panel::CreateItemSub)]);
    assert_eq!((s.texts.len(), s.nav), (0, SUB_CLEARED));
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// GetDirectoryList: the files of the type, lower-cased, inserted in order of their lower-case text
/// other types and the places' lists accumulate into the one list.
#[test]
fn directory_lists_are_sorted_and_lowercased() {
    let place_a = names(&["002EBO.rim", "001ebo.mod", "readme.txt", "001EBO_s.rim", "Zeta.MOD"]);
    let place_b = names(&["000ebo.mod", "003ebo.rim"]);
    let (mods, rims) = module_lists(&[place_a, place_b]);
    assert_eq!(mods, ["000ebo.mod", "001ebo.mod", "zeta.mod"]);
    assert_eq!(rims, ["001ebo_s.rim", "002ebo.rim", "003ebo.rim"]);
}

/// merge: `_s.rim` skipped, a rim and a mod of one name listed once, the
/// others in order of their lower-case names, extensions cut.
#[test]
fn the_module_merge() {
    let mods = names(&["001ebo.mod", "003ebo.mod", "danm13.mod"]);
    let rims = names(&["001ebo.rim", "001ebo_s.rim", "002ebo.rim", "003ebo_s.rim", "danm14ab.rim"]);
    assert_eq!(merge_modules(&mods, &rims), ["001ebo", "002ebo", "003ebo", "danm13", "danm14ab"]);
    // Only one kind: the other's end is the sentinel "zzzzzzzz.zzz".
    assert_eq!(merge_modules(&names(&["a.mod", "b.mod"]), &[]), ["a", "b"]);
    assert_eq!(merge_modules(&[], &names(&["a.rim", "b_s.rim", "c.rim"])), ["a", "c"]);
    assert!(merge_modules(&[], &[]).is_empty());
    // A name that sorts after the sentinel is taken after the other list is done... and a tie takes the rim's name.
    assert_eq!(merge_modules(&names(&["zzzzzzzz.mod"]), &names(&["a.rim"])), ["a", "zzzzzzzz"]);
    // The case of the names is kept; the comparison folds it. Rim "B" and mod "b" are one module (named by the rim);
    // `TypeMatch` compares the exact text, so "B" and "b" are two.
    assert_eq!(merge_modules(&names(&["b.mod"]), &names(&["B.rim"])), ["B", "b"]);
}

/// The copy of the rim index in the mod branch: a mod whose name holds "_s.rim" skips the next rim, not itself (the
/// exe increments there, and the mod stays).
#[test]
fn a_mod_named_like_a_save_rim_skips_a_rim() {
    let mods = names(&["x_s.rim.mod"]);
    let rims = names(&["a.rim", "b.rim"]);
    // Round 1 reads rim a, then the mod's name: the rim index goes to 1 and the round starts again (a is never listed).
    // Round 2 does the same with b. With the rims used up the mod's branch would go on bumping the rim index for ever
    // : the walk stops, with nothing listed.
    assert!(merge_modules(&mods, &rims).is_empty());
}

/// : the module is warped to by the button's text and the menu hides; no press, nothing.
#[test]
fn a_module_button_warps() {
    let m = LoadModuleMenu::new(&[names(&["001ebo.mod", "002ebo.rim"])]);
    assert_eq!(m.entries, ["001ebo", "002ebo"]);
    let mut w = World::default();
    assert!(m.press(1, false, &mut w).is_empty());
    assert_eq!(m.press(1, true, &mut w), [Effect::Hide(Panel::LoadModule)]);
    assert_eq!(w.log, ["warp 002ebo"]);
    assert!(m.press(5, true, &mut w).is_empty());
}

/// : Back hides; up and down mirror the counter against, a field the constructor never writes
/// (0 here): the counter is -1 after an up from 0, and 0 after the down from there.
#[test]
fn the_module_menus_counter_against_an_unwritten_field() {
    let mut m = LoadModuleMenu::new(&[names(&["001ebo.mod"])]);
    assert_eq!(m.input(0x28, true, true), [Effect::Hide(Panel::LoadModule)]);
    m.input(0x31, true, true);
    assert_eq!(m.nav, -1);
    m.input(0x31, true, true);
    assert_eq!(m.nav, -1);
    m.input(0x32, true, true);
    assert_eq!(m.nav, 0);
    m.input(0x32, true, true);
    assert_eq!(m.nav, 0);
    // With a field the heap left at 4: up from 0 is 3; down from 3 is 0 (the `== field - 1` branch is shadowed by
    // `< field` for every counter below 4, so the walk goes on to 4 first).
    m.field = 4;
    m.nav = 0;
    m.input(0x31, true, true);
    assert_eq!(m.nav, 3);
    m.input(0x32, true, true);
    assert_eq!(m.nav, 4);
    m.input(0x32, true, true);
    assert_eq!(m.nav, 4);
}

#[test]
fn the_powers_feats_skills_lists() {
    let r = rules();
    let mut m = PowersFeatsSkillsMenu::default();
    assert_eq!(m.entries.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), ["Add Power", "Add Skill", "Add Feat"]);
    assert_eq!(m.mode, Mode::Main);
    let mut w = World::default();
    // The main entries only open the lists.
    assert!(m.press(0, true, &r, &text, &mut w).is_empty());
    assert_eq!(m.mode, Mode::Powers);
    assert_eq!(m.entries, [("Add T500".to_string(), Entry::Power(0)), ("Add T501".to_string(), Entry::Power(1)), ("Add T502".to_string(), Entry::Power(2))]);
    m.main();
    m.press(1, true, &r, &text, &mut w);
    assert_eq!((m.mode, m.entries.len()), (Mode::Skills, 2));
    assert_eq!(m.entries[1], ("Add T701".to_string(), Entry::Skill(1)));
    m.main();
    m.press(2, true, &r, &text, &mut w);
    assert_eq!(m.mode, Mode::Feats);
    assert_eq!(m.entries.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), ["Add T600", "Add T601", "Add T603", "Add T604", "Add T605", "Add T15728910", "Add T15728912"]);
    assert_eq!(m.entries[2].1, Entry::Feat(3));
    assert!(w.log.is_empty());
}

#[test]
fn back_in_the_powers_feats_skills_menu() {
    let r = rules();
    let mut m = PowersFeatsSkillsMenu::default();
    assert_eq!(m.input(0x28, true, true), [Effect::Hide(Panel::PowersFeatsSkills)]);
    m.feats(&r, &text);
    m.nav = 3;
    assert_eq!(m.input(0x2e, true, true), [Effect::PowersFeatsSkillsMain]);
    assert_eq!((m.mode, m.nav, m.entries.len()), (Mode::Main, 0, 3));
}

/// : the skill's rank is the level plus 3 as a byte; the creature must exist; the menu closes either way.
#[test]
fn adding_a_skill() {
    let r = rules();
    let mut m = PowersFeatsSkillsMenu::default();
    m.skills(&r, &text);
    let mut w = World::default();
    assert_eq!(m.press(1, true, &r, &text, &mut w), [Effect::PowersFeatsSkillsMain, Effect::Hide(Panel::PowersFeatsSkills)]);
    assert_eq!(w.log, ["skill 1 8"]);
    assert_eq!(m.mode, Mode::Main);
    m.skills(&r, &text);
    let mut none = World { no_player: true, ..World::default() };
    assert_eq!(m.press(0, true, &r, &text, &mut none), [Effect::PowersFeatsSkillsMain, Effect::Hide(Panel::PowersFeatsSkills)]);
    assert!(none.log.is_empty());
}

/// : a power's prerequisites the creature cannot cast are added first (each through the same function), then the
/// power, to the last class slot (the class count - 1).
#[test]
fn adding_a_power_adds_what_it_needs_first() {
    let r = rules();
    // Spell 2 needs 1 and 0 (in that order); spell 1 needs 0.
    assert_eq!(prerequisite_run(r.spell(2).unwrap()), [1, 0]);
    let mut m = PowersFeatsSkillsMenu::default();
    m.powers(&r, &text);
    let mut w = World::default();
    m.press(2, true, &r, &text, &mut w);
    assert_eq!(w.log, ["spell 1 0", "spell 1 1", "spell 1 2"]);
    // Once 0 is known, only 1 and 2 follow.
    m.powers(&r, &text);
    let mut w = World { spells: vec![0], ..World::default() };
    m.press(2, true, &r, &text, &mut w);
    assert_eq!(w.log, ["spell 1 1", "spell 1 2"]);
    // Without the creature nothing is added and the menu still closes.
    m.powers(&r, &text);
    let mut none = World { no_player: true, ..World::default() };
    assert_eq!(m.press(0, true, &r, &text, &mut none).len(), 2);
    assert!(none.log.is_empty());
}

/// reads ` + 4 * i` until -1: past the five ids it reads the master spells' and then the fields after.
#[test]
fn the_prerequisite_run_reads_on_past_the_five_ids() {
    let mut s = rules().spell(0).unwrap().clone();
    s.prerequisite_ids = [3, 4, 5, 6, 7];
    s.master_spell_ids = [8, -1, 9, 9, 9];
    assert_eq!(prerequisite_run(&s), [3, 4, 5, 6, 7, 8]);
    s.master_spell_ids = [8, 9, 10, 11, 12];
    s.exclusion = -1;
    assert_eq!(prerequisite_run(&s), [3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
    s.exclusion = 1;
    s.forbid_mask = 2;
    s.require_mask = 3;
    s.form_mask = 4;
    assert_eq!(prerequisite_run(&s).len(), 14);
}

/// : a feat's two prerequisites the creature lacks come first, each through the same function
/// then the feat; 0xffff (-1) is none. The list's entry 4 (index 4, feat 5) needs 3 and 4, and 3 needs 4.
#[test]
fn adding_a_feat_adds_its_prerequisites_first() {
    let r = rules();
    let mut m = PowersFeatsSkillsMenu::default();
    m.feats(&r, &text);
    assert_eq!(m.entries[4].1, Entry::Feat(5));
    let mut w = World::default();
    assert_eq!(m.press(4, true, &r, &text, &mut w), [Effect::PowersFeatsSkillsMain, Effect::Hide(Panel::PowersFeatsSkills)]);
    // Prerequisite 1 (feat 3) lacks 4 itself: 4, 3, then 5's second prerequisite 4 is had by then.
    assert_eq!(w.log, ["feat 4", "feat 3", "feat 5"]);
    // A feat with no prerequisite is added alone; one the creature has is still added again (AddFeat's own check).
    m.feats(&r, &text);
    let mut w = World { feats: vec![0], ..World::default() };
    m.press(0, true, &r, &text, &mut w);
    assert_eq!(w.log, ["feat 0"]);
}

/// A cycle in a table ends at the chain limit instead of the game's stack.
#[test]
fn a_prerequisite_cycle_ends() {
    let mut r = rules();
    r.feats[0].prereqs = [1, 0xffff];
    r.feats[1].prereqs = [0, 0xffff];
    let mut w = World::default();
    add_feat(&r, 0, &mut w, 0);
    assert!(w.log.len() <= CHAIN_LIMIT * 2 + 2, "{}", w.log.len());
}

/// : nothing without the press; with it the game's calls in order. The two globals are set only when G_PC_LEVEL
/// read 0, to 12 and 70.
#[test]
fn the_developer_warp_start() {
    let list = names(&["001ebo", "danm13"]);
    assert!(warp_start(false, &list, 0, 0).is_empty());
    assert!(warp_start(true, &list, 2, 0).is_empty());
    let steps = warp_start(true, &list, 1, 0);
    assert_eq!(
        steps,
        [
            WarpStep::StampTime,
            WarpStep::NewServer,
            WarpStep::PauseWorldTimers,
            WarpStep::ReadGlobal("G_PC_LEVEL"),
            WarpStep::SetGlobal("G_PC_LEVEL", 12),
            WarpStep::SetGlobal("G_PC_Align_Val", 70),
            WarpStep::StartSession,
            WarpStep::PlayerToServer,
            WarpStep::Message("sModule.Load danm13".into()),
            WarpStep::Test,
            WarpStep::InputOff,
            WarpStep::LoadScreen("danm13".into()),
            WarpStep::MenuTakenDown,
            WarpStep::MenuGone,
            WarpStep::Unpauseable,
        ]
    );
    let set = warp_start(true, &list, 0, 9);
    assert!(!set.iter().any(|s| matches!(s, WarpStep::SetGlobal(..))));
    assert_eq!(set.len(), 13);
    assert_eq!(module_load_message("101PER"), "sModule.Load 101PER");
}

/// Clamps and wraps use wrapping arithmetic on the game's int fields: the counters never panic on the extremes.
#[test]
fn counters_do_not_overflow() {
    for c in [Counter::CreateItem(i32::MAX), Counter::Sub(i32::MIN), Counter::Other(i32::MIN)] {
        for nav in [i32::MIN, -99, -1, 0, 1, i32::MAX] {
            let _ = (c.up(nav), c.down(nav));
        }
    }
    assert_eq!(Counter::Other(i32::MIN).up(0), i32::MAX);
}

/// Module search directories in priority order: each place's `\modules`, then `MODULES:`.
#[test]
fn module_places_are_listed_in_order() {
    let places = Places::default();
    assert_eq!(places.names(), ["HD0:localized\\english"]);
    assert_eq!(module_dirs(&places.names()), ["HD0:localized\\english\\modules", "MODULES:"]);
    let all = Places { language: "french".into(), extra: vec!["FULLPATH:C:\\ws\\1".into(), "FULLPATH:C:\\ws\\2".into()], docmods: true };
    assert_eq!(all.names(), ["HD0:localized\\french", "FULLPATH:C:\\ws\\1", "FULLPATH:C:\\ws\\2", "DOCMODS:french"]);
    assert_eq!(
        module_dirs(&all.names()),
        [
            "HD0:localized\\french\\modules",
            "FULLPATH:C:\\ws\\1\\modules",
            "FULLPATH:C:\\ws\\2\\modules",
            "DOCMODS:french\\modules",
            "MODULES:",
        ]
    );
}

/// The gathered lists: each directory asked for .mod and then .rim, each file of the type lower-cased and inserted at its sorted place into the
/// one list of all the places; other files are ignored; the merge reads the two lists.
#[test]
fn the_directory_lists_are_gathered_in_order() {
    let mut asked = Vec::new();
    let mut list = |dir: &str, kind: u16| -> Vec<String> {
        asked.push(format!("{dir} {kind:#x}"));
        match dir {
            "HD0:localized\\english\\modules" => vec!["Zed.MOD".into(), "readme.txt".into(), "alpha.rim".into(), "beta.RIM".into()],
            "DOCMODS:english\\modules" => vec!["Alpha.mod".into(), "alpha_s.rim".into()],
            "MODULES:" => vec!["001EBO.mod".into(), "001ebo.rim".into(), "001ebo_s.rim".into(), "danm13.mod".into()],
            _ => Vec::new(),
        }
    };
    let places = Places { docmods: true, ..Places::default() };
    let (mods, rims) = gather_module_lists(&places.names(), &mut list);
    assert_eq!(
        asked,
        [
            "HD0:localized\\english\\modules 0x7db",
            "HD0:localized\\english\\modules 0xbba",
            "DOCMODS:english\\modules 0x7db",
            "DOCMODS:english\\modules 0xbba",
            "MODULES: 0x7db",
            "MODULES: 0xbba",
        ]
    );
    assert_eq!(mods, ["001ebo.mod", "alpha.mod", "danm13.mod", "zed.mod"]);
    assert_eq!(rims, ["001ebo.rim", "001ebo_s.rim", "alpha.rim", "alpha_s.rim", "beta.rim"]);
    assert_eq!(merge_modules(&mods, &rims), ["001ebo", "alpha", "beta", "danm13", "zed"]);
}

/// merge_modules_checked: the game's endless walk is reported (and ended), a clean one is not.
#[test]
fn the_endless_walk_is_reported() {
    assert_eq!(merge_modules_checked(&names(&["a.mod"]), &names(&["a.rim"])), (vec!["a".to_string()], false));
    let (out, spun) = merge_modules_checked(&names(&["b.mod", "x_s.rim.mod"]), &names(&["a.rim", "c.rim"]));
    assert!(spun, "the second mod's name holds _s.rim");
    assert_eq!(out, ["a", "b"]);
    // Without a rim to give up, the very first test spins.
    assert_eq!(merge_modules_checked(&names(&["x_s.rim.mod"]), &[]), (Vec::new(), true));
}

#[test]
fn the_factories_register_their_events_in_their_own_order() {
    assert_eq!(Factory::Items.events(), [0x27, 0x2d]);
    assert_eq!(Factory::LoadModule.events(), [0x2d, 0x27]);
    assert_eq!(Factory::MainMenu.events(), [0x27, 0x2d]);
    assert_eq!([Factory::Items.address(), Factory::LoadModule.address(), Factory::MainMenu.address()], [0x8bfe30, 0x8c17f0, 0x882c00]);
}

#[test]
fn the_handlers_are_the_callbacks_of_the_builders() {
    assert_eq!([handler(Panel::CreateItem, None, 0), handler(Panel::CreateItem, None, 5)], [0x8c2140, 0x8c21a0]);
    assert_eq!([handler(Panel::CreateItemSub, None, 0), handler(Panel::CreateItemSub, None, 5)], [0x8bfa40, 0x8bfaa0]);
    assert_eq!(handler(Panel::LoadModule, None, 3), 0x8c1930);
    assert_eq!([0, 1, 2].map(|i| handler(Panel::PowersFeatsSkills, Some(Mode::Main), i)), [0x8bff80, 0x8bffb0, 0x8bffe0]);
    assert_eq!(handler(Panel::PowersFeatsSkills, Some(Mode::Powers), 7), 0x8c0880);
    assert_eq!(handler(Panel::PowersFeatsSkills, Some(Mode::Feats), 7), 0x8c0a00);
    assert_eq!(handler(Panel::PowersFeatsSkills, Some(Mode::Skills), 7), 0x8c0bd0);
    assert_eq!(MAIN_MENU_HANDLER, 0x883560);
}

#[test]
fn the_warp_start_makes_expected_calls_in_its_order() {
    let list = names(&["001ebo", "danm13"]);
    let calls: Vec<(u32, Vec<CallArg>)> = expected_warp_calls(true, &list, 1, 0).into_iter().map(|c| (c.function, c.args)).collect();
    let t = |s: &str| CallArg::Text(s.to_string());
    let i = CallArg::Int;
    assert_eq!(
        calls,
        [
            (0x5ff000, vec![]),
            (0x401bc0, vec![i(0)]),
            (0x73f3b0, vec![]),
            (0x51b050, vec![]),
            (0x51c370, vec![]),
            (0x51b050, vec![]),
            (0x51c890, vec![]),
            (0x654860, vec![t("G_PC_LEVEL")]),
            (0x51c890, vec![]),
            (0x654cc0, vec![t("G_PC_LEVEL"), i(12)]),
            (0x51c890, vec![]),
            (0x654cc0, vec![t("G_PC_Align_Val"), i(70)]),
            (0x73f310, vec![]),
            (NET_LAYER_SLOT, vec![]),
            (0x7045b0, vec![i(0), i(10), i(0x10)]),
            (0x73f810, vec![]),
            (0x87a530, vec![]),
            (NET_LAYER_SLOT, vec![]),
            (0x704060, vec![i(0xfffffffd), t("sModule.Load danm13"), i(19), i(0)]),
            (0x73ffc0, vec![t("test")]),
            (0x73fee0, vec![i(0), i(1)]),
            (0x7402d0, vec![]),
            (0x740560, vec![t("danm13")]),
            (0x7405a0, vec![]),
            (0x740540, vec![t("danm13")]),
            (0x73ff20, vec![i(1), i(1), i(0)]),
            (0x740dc0, vec![t("danm13"), i(0)]),
            (0x740980, vec![]),
            (0x883c40, vec![]),
            (0x41d290, vec![]),
            (0x741360, vec![]),
            (0x73f750, vec![]),
            (0x7d0af0, vec![i(1)]),
        ]
    );
    // G_PC_LEVEL already set: the two writes are not made; no press: nothing.
    assert_eq!(expected_warp_calls(true, &list, 1, 5).len(), calls.len() - 4);
    assert!(expected_warp_calls(false, &list, 1, 0).is_empty());
}
