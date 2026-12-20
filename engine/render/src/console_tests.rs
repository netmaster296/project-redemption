use super::*;
use crate::exo_ini::MemFiles;

struct Host {
    server: bool,
    files: MemFiles,
    party_table: bool,
    creature: Option<u32>,
    stats: bool,
    log: Vec<String>,
    options: [u32; 2],
    gold: i32,
    reveal: u32,
    classes: Vec<u8>,
    level: i8,
}

fn host(ini: &str) -> Host {
    let mut files = MemFiles::default();
    files.files.insert(".\\swkotor2.ini".into(), ini.as_bytes().to_vec());
    Host { server: true, files, party_table: true, creature: Some(7), stats: true, log: vec![], options: [0, 0], gold: 100, reveal: 0, classes: vec![], level: 3 }
}

const ON: &str = "[Game Options]\r\nEnableCheats=1\r\n";

impl CheatHost for Host {
    fn server_exists(&mut self) -> bool {
        self.server
    }
    fn ini_files(&mut self) -> &mut dyn IniFiles {
        &mut self.files
    }
    fn party_table_exists(&mut self) -> bool {
        self.party_table
    }
    fn set_party_table_cheat_flag(&mut self) {
        self.log.push("party table = 1".into());
    }
    fn player_creature(&mut self) -> Option<u32> {
        self.creature
    }
    fn creature_has_stats(&mut self, _: u32) -> bool {
        self.stats
    }
    fn set_skill_rank(&mut self, c: u32, skill: u8, rank: u8) {
        self.log.push(format!("skill {c} {skill} {rank}"));
    }
    fn set_ability(&mut self, c: u32, which: u8, value: u8) {
        self.log.push(format!("ability {c} {which} {value}"));
    }
    fn send_heal(&mut self) {
        self.log.push("heal".into());
    }
    fn send_invulnerability(&mut self) {
        self.log.push("invulnerability".into());
    }
    fn add_experience(&mut self, amount: i32) {
        self.log.push(format!("experience {amount}"));
    }
    fn client_option(&mut self, offset: u32) -> u32 {
        self.options[usize::from(offset == 0x94)]
    }
    fn set_client_option(&mut self, offset: u32, value: u32) {
        self.options[usize::from(offset == 0x94)] = value;
    }
    fn minigame_running(&mut self) -> bool {
        true
    }
    fn restart_minigame(&mut self) {
        self.log.push("restart minigame".into());
    }
    fn area_exists(&mut self) -> bool {
        true
    }
    fn bright(&mut self) {
        self.log.push("bright".into());
    }
    fn shift_alignment(&mut self, c: u32, amount: i16) {
        self.log.push(format!("alignment {c} {amount}"));
    }
    fn reveal_map(&mut self) -> u32 {
        self.reveal
    }
    fn set_reveal_map(&mut self, v: u32) {
        self.reveal = v;
    }
    fn gold(&mut self, _: u32) -> i32 {
        self.gold
    }
    fn set_gold(&mut self, _: u32, gold: i32) {
        self.gold = gold;
    }
    fn acquire_item(&mut self, resref: &str) {
        self.log.push(format!("item {resref}"));
    }
    fn warp(&mut self, module: &str) {
        self.log.push(format!("warp {module}"));
    }
    fn module_name(&mut self) -> Option<String> {
        Some("203tel".into())
    }
    fn position(&mut self, _: u32) -> [f32; 3] {
        [1.0, -2.345, 100.0]
    }
    fn post_string(&mut self, l: Posted) {
        self.log.push(format!("post {} at {},{} for {}", l.text, l.column, l.row, l.seconds));
    }
    fn party_member(&mut self) -> Option<u32> {
        Some(9)
    }
    fn class_count(&mut self, _: u32) -> u8 {
        self.classes.len() as u8
    }
    fn class_at(&mut self, _: u32, i: u8) -> u8 {
        self.classes[usize::from(i)]
    }
    fn class_is_jedi(&mut self, class: u8) -> bool {
        class >= 3
    }
    fn level(&mut self, _: u32) -> i8 {
        self.level
    }
    fn exp_needed_for_level_up(&mut self, _: u32) -> i32 {
        4500
    }
    fn set_dance(&mut self) {
        self.log.push("dance".into());
    }
}

fn type_in(h: &mut Host, line: &str) -> Option<String> {
    interpret(h, line)
}

/// GetCheatsTurnedOn: no server, no cheats; the file is read with a fresh object each time; a value
/// other than 0 sets the party table's flag, and only exactly 1 answers yes.
#[test]
fn cheats_need_the_server_and_enable_cheats_equal_to_one() {
    let mut h = host(ON);
    assert!(get_cheats_turned_on(&mut h));
    assert_eq!(h.log, ["party table = 1"]);
    let mut h = host("[Game Options]\r\nEnableCheats=2\r\n");
    assert!(!get_cheats_turned_on(&mut h));
    assert_eq!(h.log, ["party table = 1"]);
    let mut h = host("[Game Options]\r\nEnableCheats=0\r\n");
    assert!(!get_cheats_turned_on(&mut h));
    assert!(h.log.is_empty());
    let mut h = host("[Game Options]\r\nOther=1\r\n");
    assert!(!get_cheats_turned_on(&mut h));
    let mut h = host(ON);
    h.server = false;
    assert!(!get_cheats_turned_on(&mut h));
    // The file is read again on each call (a fresh CExoIni): a change is seen at once.
    let mut h = host("[Game Options]\r\nEnableCheats=0\r\n");
    assert!(!get_cheats_turned_on(&mut h));
    h.files.files.insert(".\\swkotor2.ini".into(), ON.as_bytes().to_vec());
    assert!(get_cheats_turned_on(&mut h));
}

/// With cheats off every command does nothing at all.
#[test]
fn nothing_happens_without_cheats() {
    let mut h = host("[Game Options]\r\nEnableCheats=0\r\n");
    for (name, _) in REGISTRATION {
        assert_eq!(type_in(&mut h, &format!("{name} 50")), None);
    }
    assert!(h.log.is_empty());
    assert_eq!((h.gold, h.options, h.reveal), (100, [0, 0], 0));
}

/// FuncInterp: leading blanks, the name to a blank or '=', the blanks and '=' skipped, an unknown name
/// answered "Function %s not found".
#[test]
fn the_interpreter_splits_the_line_as_func_interp_does() {
    let mut h = host(ON);
    assert_eq!(type_in(&mut h, "  \tsetstealth=12  \r\n"), None);
    assert_eq!(h.log.last().unwrap(), "skill 7 2 12");
    assert_eq!(type_in(&mut h, "xyzzy 1"), Some("Function xyzzy not found".into()));
    assert_eq!(type_in(&mut h, "HEAL"), Some("Function HEAL not found".into()));
    // The registry is sorted by strcmp and holds all 35.
    let r = registry();
    assert_eq!(r.len(), 35);
    assert!(r.windows(2).all(|w| w[0].0 < w[1].0));
    assert_eq!(r[0].0, "adddarkside");
    assert_eq!(r[34].0, "whereami");
}

/// : the skill thunks pass 0..7 in registration order; the number is clamped to 0..=99 and
/// a missing number is 0.
#[test]
fn the_skill_commands_clamp_to_99() {
    let mut h = host(ON);
    for (i, name) in ["setcomputeruse", "setdemolitions", "setstealth", "setawareness", "setpersuade", "setrepair", "setsecurity", "settreatinjury"].iter().enumerate() {
        type_in(&mut h, &format!("{name} 150"));
        assert_eq!(h.log.last().unwrap(), &format!("skill 7 {i} 99"));
    }
    type_in(&mut h, "setrepair -4");
    assert_eq!(h.log.last().unwrap(), "skill 7 5 0");
    type_in(&mut h, "setrepair");
    assert_eq!(h.log.last().unwrap(), "skill 7 5 0");
    h.party_table = false;
    h.log.clear();
    type_in(&mut h, "setrepair 5");
    assert_eq!(h.log, ["party table = 1"]);
}

#[test]
fn the_ability_commands_need_stats() {
    let mut h = host(ON);
    for (i, name) in ["setstrength", "setdexterity", "setconstitution", "setintelligence", "setwisdom", "setcharisma"].iter().enumerate() {
        type_in(&mut h, &format!("{name} 18"));
        assert_eq!(h.log.last().unwrap(), &format!("ability 7 {i} 18"));
    }
    h.stats = false;
    h.log.clear();
    type_in(&mut h, "setwisdom 18");
    assert_eq!(h.log, ["party table = 1"]);
}

/// givecredits: under 100 becomes 99 (`if (local_8 < 100) iVar1 = 99`), 0 and negatives give
/// nothing; the number is scanned before the gate.
#[test]
fn credits_under_a_hundred_are_ninety_nine() {
    let mut h = host(ON);
    type_in(&mut h, "givecredits 5");
    assert_eq!(h.gold, 199);
    type_in(&mut h, "givecredits 1000");
    assert_eq!(h.gold, 1199);
    type_in(&mut h, "givecredits 0");
    type_in(&mut h, "givecredits -50");
    assert_eq!(h.gold, 1199);
}

/// givemed and the others: n of the item, 0 or over 99 being 99; giveitem
/// takes the first word as the resref, givesitharmour one "ptar_sitharmor".
#[test]
fn the_give_commands_hand_out_their_items() {
    let mut h = host(ON);
    type_in(&mut h, "givemed 3");
    let items: Vec<_> = h.log.iter().filter(|l| l.starts_with("item")).cloned().collect();
    assert_eq!(items, ["item g_i_medeqpmnt02"; 3]);
    h.log.clear();
    type_in(&mut h, "giverepair");
    assert_eq!(h.log.iter().filter(|l| *l == "item g_i_drdrepeqp002").count(), 99);
    h.log.clear();
    type_in(&mut h, "givecomspikes 500");
    assert_eq!(h.log.iter().filter(|l| *l == "item g_i_progspike01").count(), 99);
    h.log.clear();
    type_in(&mut h, "givesecspikes 1");
    assert_eq!(h.log.last().unwrap(), "item g_i_secspike01");
    h.log.clear();
    type_in(&mut h, "givesitharmour");
    assert_eq!(h.log.last().unwrap(), "item ptar_sitharmor");
    type_in(&mut h, "giveitem g_w_lghtsbr01 3");
    assert_eq!(h.log.last().unwrap(), "item g_w_lghtsbr01");
}

/// The alignment commands: the value held to -100..=100, dark side negated; the
/// word is the low 16 bits.
#[test]
fn the_alignment_commands_clamp_to_a_hundred() {
    let mut h = host(ON);
    type_in(&mut h, "addlightside 250");
    assert_eq!(h.log.last().unwrap(), "alignment 7 100");
    type_in(&mut h, "adddarkside 30");
    assert_eq!(h.log.last().unwrap(), "alignment 7 -30");
    type_in(&mut h, "adddarkside -400");
    assert_eq!(h.log.last().unwrap(), "alignment 7 100");
    type_in(&mut h, "addlightside -400");
    assert_eq!(h.log.last().unwrap(), "alignment 7 -100");
}

/// turbo, infiniteuses and revealmap flip a flag; addexp needs a positive number; addlevel adds the
/// experience the next level needs, unless a non-Jedi is at 15 or anyone at 20.
#[test]
fn the_toggles_and_the_experience_commands() {
    let mut h = host(ON);
    type_in(&mut h, "turbo");
    type_in(&mut h, "infiniteuses");
    type_in(&mut h, "infiniteuses");
    type_in(&mut h, "revealmap");
    assert_eq!((h.options, h.reveal), ([1, 0], 1));
    h.log.clear();
    type_in(&mut h, "addexp 0");
    type_in(&mut h, "addexp -5");
    type_in(&mut h, "addexp 800");
    assert_eq!(h.log.iter().filter(|l| l.starts_with("experience")).collect::<Vec<_>>(), ["experience 800"]);
    h.log.clear();
    type_in(&mut h, "addlevel");
    assert_eq!(h.log.last().unwrap(), "experience 4500");
    h.level = 15;
    h.log.clear();
    type_in(&mut h, "addlevel");
    assert!(!h.log.iter().any(|l| l.starts_with("experience")));
    h.classes = vec![0, 4];
    type_in(&mut h, "addlevel");
    assert_eq!(h.log.last().unwrap(), "experience 4500");
    h.level = 20;
    h.log.clear();
    type_in(&mut h, "addlevel");
    assert!(!h.log.iter().any(|l| l.starts_with("experience")));
}

/// whereami: "Module: %s" at column 3, row 3 and "Position: (%3.2f, %3.2f, %3.2f)" at row 4
/// each posted for ten seconds.
#[test]
fn whereami_posts_the_module_and_the_position() {
    let mut h = host(ON);
    type_in(&mut h, "whereami");
    let posted: Vec<_> = h.log.iter().filter(|l| l.starts_with("post")).cloned().collect();
    assert_eq!(posted, ["post Module: 203tel at 3,3 for 10", "post Position: (1.00, -2.35, 100.00) at 3,4 for 10"]);
    // Without a creature, nothing.
    let mut h = host(ON);
    h.creature = None;
    type_in(&mut h, "whereami");
    assert!(!h.log.iter().any(|l| l.starts_with("post")));
}

/// lockcamera: '0' and '1' set the flag and the camera's two floats; anything else leaves them; the answer is the flag.
#[test]
fn lockcamera_takes_a_zero_or_a_one() {
    let mut locked = 0;
    let mut data = [0.5, 0.5];
    assert_eq!(lockcamera(&mut locked, Some(&mut data), Some("1")), 1);
    assert_eq!(data, [1.0, 1.0]);
    assert_eq!(lockcamera(&mut locked, Some(&mut data), Some("x")), 1);
    assert_eq!(lockcamera(&mut locked, Some(&mut data), Some("0")), 0);
    assert_eq!(data, [0.0, 0.0]);
    assert_eq!(lockcamera(&mut locked, None, Some("1")), 0);
}

/// sscanf("%d"): leading white space, a sign, digits; nothing else.
#[test]
fn scan_int_is_sscanf_percent_d() {
    assert_eq!(scan_int("  42abc"), Some(42));
    assert_eq!(scan_int("-7"), Some(-7));
    assert_eq!(scan_int("+3"), Some(3));
    assert_eq!(scan_int("x1"), None);
    assert_eq!(scan_int(""), None);
    assert_eq!(scan_int("99999999999"), Some(i32::MAX));
}
