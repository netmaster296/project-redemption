use std::path::{Path, PathBuf};

use tsl_formats::gff::{Gff, Value};

/// An entry's flags. Bit 0 is set when the entry holds a save (a new slot's entry is
/// left with it clear), bit 1 when the folder holds a CORRUPT file.
pub const VALID: u32 = 1;
pub const CORRUPT: u32 = 2;
/// REBOOTAUTOSAVE and PCAUTOSAVE: the autosaves whose picture is named in savenfo.res.
pub const REBOOT_AUTOSAVE: u32 = 8;
pub const PC_AUTOSAVE: u32 = 0x10;
/// CHEATUSED's bits 0 and 1.
pub const CHEATED: u32 = 0x80;
pub const MODDED: u32 = 0x100;
/// The slots the game keeps for itself: QUICKSAVE and AUTOSAVE.
pub const QUICKSAVE: u32 = 0;
pub const AUTOSAVE: u32 = 1;

/// One folder of the saves folder as CSWGuiSaveLoadEntry holds it.
#[derive(Clone, Debug, Default)]
pub struct Slot {
    pub dir: PathBuf,
    /// The folder's name ("000018 - Game17").
    pub folder: String,
    /// : the number before " - " in the folder's name (AsINT; a folder without one is 0
    /// the QUICKSAVE slot).
    pub number: u32,
    /// : the text after the " - " as LoadData cuts it (Right(len - pos - 3); for a name
    /// without the dash, pos is -1).
    pub tail: String,
    pub flags: u32,
    pub area: String,
    pub last_module: String,
    /// TIMEPLAYED, seconds.
    pub played: u32,
    /// SAVEGAMENAME, "Old Save Game" when the file has none.
    pub name: String,
    /// SCREENSHOT, an autosave's picture.
    pub screenshot: String,
    /// PCNAME.
    pub pc_name: String,
    /// SAVENUMBER, what the file says its number is.
    pub save_number: u32,
    /// TIMESTAMP, a FILETIME of the clock the game was saved on.
    pub timestamp: u64,
    /// PORTRAIT0..2.
    pub portraits: [String; 3],
    /// A new slot's entry (the "New Slot" the save screen puts first).
    pub new_slot: bool,
}

/// C's atoi over the text (leading digits; a sign too).
pub fn as_int(text: &str) -> i64 {
    let t = text.trim_start();
    let (neg, t) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let digits: String = t.chars().take_while(char::is_ascii_digit).collect();
    let v = digits.parse::<i64>().unwrap_or(0);
    if neg { -v } else { v }
}

fn string(root: &tsl_formats::gff::Struct, label: &str) -> Option<String> {
    match root.get(label)? {
        Value::String(s) => Some(s.clone()),
        _ => None,
    }
}

fn number(root: &tsl_formats::gff::Struct, label: &str) -> Option<u64> {
    root.get(label).and_then(|v| match v {
        Value::Dword64(d) => Some(*d),
        v => v.as_int().map(|i| i as u64),
    })
}

impl Slot {
    /// CSWGuiSaveLoadEntry::LoadData over the folder `dir`.
    pub fn load(dir: &Path) -> Slot {
        let folder = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut s = Slot { dir: dir.to_path_buf(), folder: folder.clone(), ..Slot::default() };
        // The number: AsINT(Left(Find(" - "))); Left of -1 is empty.
        let dash = folder.find(" - ");
        s.number = dash.map_or(0, |p| as_int(&folder[..p]).max(0) as u32);
        // Right(len - pos - 3), with pos -1: the last len - 2 characters.
        let keep = match dash {
            Some(p) => folder.len() - p - 3,
            None => folder.len().saturating_sub(2),
        };
        s.tail = folder.get(folder.len() - keep.min(folder.len())..).unwrap_or("").to_string();
        if dir.join("CORRUPT").exists() {
            s.flags |= VALID | CORRUPT;
            return s;
        }
        let nfo = std::fs::read(dir.join("savenfo.res")).ok().and_then(|d| Gff::parse(&d).ok());
        let root = nfo.as_ref().map(|g| &g.root);
        let text = |label: &str| root.and_then(|r| string(r, label)).unwrap_or_default();
        s.area = text("AREANAME");
        s.last_module = text("LASTMODULE");
        s.played = root.and_then(|r| number(r, "TIMEPLAYED")).unwrap_or(0) as u32;
        s.name = root.and_then(|r| string(r, "SAVEGAMENAME")).unwrap_or_else(|| "Old Save Game".into());
        let cheat = root.and_then(|r| number(r, "CHEATUSED")).unwrap_or(0);
        if cheat & 1 != 0 {
            s.flags |= CHEATED;
        }
        if cheat & 2 != 0 {
            s.flags |= MODDED;
        }
        if root.and_then(|r| number(r, "REBOOTAUTOSAVE")).unwrap_or(0) & 1 != 0 {
            s.flags |= REBOOT_AUTOSAVE;
        }
        if root.and_then(|r| number(r, "PCAUTOSAVE")).unwrap_or(0) & 1 != 0 {
            s.flags |= PC_AUTOSAVE;
        }
        s.screenshot = text("SCREENSHOT");
        s.timestamp = root.and_then(|r| number(r, "TIMESTAMP")).unwrap_or(0);
        s.pc_name = text("PCNAME");
        s.save_number = root.and_then(|r| number(r, "SAVENUMBER")).unwrap_or(0) as u32;
        for (i, p) in s.portraits.iter_mut().enumerate() {
            if let Some(Value::ResRef(r)) = root.and_then(|r| r.get(&format!("PORTRAIT{i}"))) {
                *p = r.as_str().to_ascii_lowercase();
            }
        }
        // Content the live service named (LIVE1..6 with LIVECONTENT's bits) that the install
        // lacks marks the entry (bit 5); no install here has the aliases, and PC saves have
        // LIVECONTENT 0, so it stays clear.
        s.flags |= VALID;
        s
    }

    /// Whether the entry holds a save that can be shown and loaded (ShowGame's test).
    pub fn is_shown(&self) -> bool {
        self.flags & VALID != 0 && self.flags & CORRUPT == 0
    }

    /// The new slot's entry: number `number`, nothing loaded (flags clear).
    pub fn new_entry(number: u32) -> Slot {
        Slot { number, new_slot: true, ..Slot::default() }
    }
}

/// "SAVES:%06d - %s": the folder of slot `number` named `tail`.
pub fn folder_name(number: u32, tail: &str) -> String {
    format!("{number:06} - {tail}")
}

/// The folder name a save screen's slot is written into (WriteGame, : Format("Game%d"
/// number - 1)), and the two the game keeps for itself ( QUICKSAVE, DoPCAutosave's
/// AUTOSAVE).
pub fn game_folder(number: u32) -> String {
    match number {
        QUICKSAVE => folder_name(0, "QUICKSAVE"),
        AUTOSAVE => folder_name(1, "AUTOSAVE"),
        n => folder_name(n, &format!("Game{}", n - 1)),
    }
}

/// list: the folders of `saves` that hold a SAVEGAME.sav, in the directory's
/// order (NTFS: name order), each read by LoadData.
pub fn list_folders(saves: &Path) -> Vec<Slot> {
    let Ok(read) = std::fs::read_dir(saves) else { return Vec::new() };
    let mut dirs: Vec<PathBuf> = read.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir() && p.join("SAVEGAME.sav").is_file()).collect();
    dirs.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_ascii_uppercase()));
    dirs.iter().map(|d| Slot::load(d)).collect()
}

/// : newest first, a selection sort on the TIMESTAMP (the later of equal ones
/// doesn't displace the earlier).
pub fn sort_newest_first(slots: &mut [Slot]) {
    let n = slots.len();
    for i in 0..n.saturating_sub(1) {
        let mut best = i;
        for j in i + 1..n {
            if slots[j].timestamp > slots[best].timestamp {
                best = j;
            }
        }
        slots.swap(i, best);
    }
}

/// The list the screen gets: the folders read and sorted; in save mode without the game's own
/// QUICKSAVE and AUTOSAVE.
pub fn list(saves: &Path, saving: bool) -> Vec<Slot> {
    list_numbered_at(saves, saving, None).0
}

/// `list` with the number a new slot gets and the first free one, both counted as counts them: over the
/// entries in the folder listing's order, before the sort (the first free number is found by a scan that steps on
/// each number met in that order; sorted newest first, it would stop short). `now` (in game, the local clock as a
/// FILETIME) is what gives an entry without a TIMESTAMP as it makes its text, before the sort; from the
/// main menu (no server app) such an entry keeps 0 and shows no date.
pub fn list_numbered_at(saves: &Path, saving: bool, now: Option<u64>) -> (Vec<Slot>, u32, u32) {
    let mut slots = list_folders(saves);
    if let Some(now) = now {
        for s in slots.iter_mut().filter(|s| s.timestamp == 0) {
            s.timestamp = now;
        }
    }
    if saving {
        slots.retain(|s| s.number > AUTOSAVE && !tsl_render::hot_reload::is_hot_reload_slot(s.number, &s.folder));
    }
    let (new_number, next_free) = next_numbers(&slots);
    sort_newest_first(&mut slots);
    (slots, new_number, next_free)
}

/// The number a new slot gets and the first free one: the largest
/// number plus one (unsigned, wrapping), at least 2; and 2 stepped on each time an entry holds it.
pub fn next_numbers(slots: &[Slot]) -> (u32, u32) {
    let largest = slots.iter().map(|s| s.number).max().unwrap_or(0);
    let mut free: u32 = 2;
    for s in slots {
        if s.number == free {
            free = free.wrapping_add(1);
        }
    }
    (largest.wrapping_add(1).max(2), free)
}

/// The names the filter cycles through (AddUnique of every entry's PCNAME that isn't empty).
pub fn pc_names(slots: &[Slot]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for s in slots {
        if !s.pc_name.is_empty() && !names.contains(&s.pc_name) {
            names.push(s.pc_name.clone());
        }
    }
    names
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// A FILETIME broken down as FileTimeToSystemTime does: (year, month, day, hour, minute, second).
pub fn filetime_parts(ft: u64) -> (u32, u32, u32, u32, u32, u32) {
    let secs = ft / 10_000_000;
    let days = secs / 86_400;
    let rest = secs % 86_400;
    // Days since 1601-01-01 to a civil date (Howard Hinnant's algorithm, from 1970).
    let z = days as i64 - 134_774 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y as u32, m as u32, d as u32, (rest / 3600) as u32, (rest % 3600 / 60) as u32, (rest % 60) as u32)
}

/// : the entry's date through the talk table's string 0xbfe6
/// ("<CUSTOM0> <CUSTOM1>, <CUSTOM2> - <CUSTOM3>:<CUSTOM4>:<CUSTOM5>"): the month's three
/// letters, the day (%.2d), the year (%.4d), hour, minute and second (%.2d).
pub fn date_tokens(timestamp: u64) -> [String; 6] {
    let (y, mo, d, h, mi, s) = filetime_parts(timestamp);
    let month = MONTHS.get((mo as usize).wrapping_sub(1)).map_or_else(|| format!("{mo:02}"), |m| m.to_string());
    [month, format!("{d:02}"), format!("{y:04}"), format!("{h:02}"), format!("{mi:02}"), format!("{s:02}")]
}

/// A talk-table text with `<CUSTOMn>` tokens substituted.
pub fn substitute(template: &[u8], tokens: &[String]) -> Vec<u8> {
    let mut out = Vec::with_capacity(template.len());
    let mut i = 0;
    while i < template.len() {
        if template[i..].starts_with(b"<CUSTOM")
            && let Some(end) = template[i..].iter().position(|&b| b == b'>')
        {
            let digits = &template[i + 7..i + end];
            if let Some(n) = std::str::from_utf8(digits).ok().and_then(|d| d.parse::<usize>().ok()) {
                out.extend_from_slice(tokens.get(n).map_or(&b""[..], |t| t.as_bytes()));
                i += end + 1;
                continue;
            }
        }
        out.push(template[i]);
        i += 1;
    }
    out
}

/// Splits a save area name on its first '-' into two display lines.
pub fn area_lines(area: &str) -> (String, String) {
    let bytes = area.as_bytes();
    let Some(at) = bytes.iter().position(|&b| b == b'-') else {
        return (area.to_string(), String::new());
    };
    let first = &bytes[..at];
    let rest_start = if bytes.get(at + 1) == Some(&b' ') { at + 2 } else { at + 1 };
    let second = bytes.get(rest_start..).unwrap_or(&[]);
    (String::from_utf8_lossy(first).into_owned(), String::from_utf8_lossy(second).into_owned())
}

/// ShowGame's time line: hours and minutes of the seconds played.
pub fn hours_minutes(seconds: u32) -> (u32, u32) {
    (seconds / 3600, seconds / 60 % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names_and_numbers() {
        assert_eq!(game_folder(0), "000000 - QUICKSAVE");
        assert_eq!(game_folder(1), "000001 - AUTOSAVE");
        assert_eq!(game_folder(18), "000018 - Game17");
        assert_eq!(as_int("000018"), 18);
        assert_eq!(as_int("201TEL"), 201);
        assert_eq!(as_int(""), 0);
    }

    #[test]
    fn dates_are_the_filetimes_civil_time() {
        // 201TEL's savenfo.res: 134367230315830000.
        assert_eq!(filetime_parts(134_367_230_315_830_000), (2026, 10, 17, 15, 3, 51));
        assert_eq!(date_tokens(134_367_230_315_830_000), ["Oct", "17", "2026", "15", "03", "51"].map(String::from));
        assert_eq!(filetime_parts(116_444_736_000_000_000), (1970, 1, 1, 0, 0, 0));
    }

    #[test]
    fn the_area_name_is_cut_at_its_dash() {
        assert_eq!(area_lines("Citadel Station - Dock Module"), ("Citadel Station ".into(), "Dock Module".into()));
        assert_eq!(area_lines("Peragus"), ("Peragus".into(), String::new()));
        assert_eq!(area_lines("A-B"), ("A".into(), "B".into()));
        assert_eq!(area_lines("Nar Shaddaa -Refugee Landing"), ("Nar Shaddaa ".into(), "Refugee Landing".into()));
        assert_eq!(area_lines("-"), (String::new(), String::new()));
    }

    /// counts the first free number over the entries in the folder listing's order: 2, 3, 4 listed (the
    /// newest last) give 5 there, where the sorted order (4, 3, 2) would give 3.
    #[test]
    fn the_first_free_number_is_counted_in_the_listing_order() {
        let mk = |n: u32, t: u64| Slot { number: n, timestamp: t, ..Slot::default() };
        let listed = vec![mk(2, 1), mk(3, 2), mk(4, 3)];
        assert_eq!(next_numbers(&listed), (5, 5));
        let mut sorted = listed.clone();
        sort_newest_first(&mut sorted);
        assert_eq!(next_numbers(&sorted), (5, 3), "what the sorted order would have given");
        assert_eq!(next_numbers(&[mk(u32::MAX, 0)]).0, 2, "the largest plus one wraps to 0: at least 2");
    }

    #[test]
    fn newest_first_keeps_the_earlier_of_equals_first() {
        let mk = |n: u32, t: u64| Slot { number: n, timestamp: t, ..Slot::default() };
        let mut v = vec![mk(2, 5), mk(3, 9), mk(4, 9), mk(5, 1)];
        sort_newest_first(&mut v);
        assert_eq!(v.iter().map(|s| s.number).collect::<Vec<_>>(), [3, 4, 2, 5]);
        assert_eq!(next_numbers(&v), (6, 3), "the largest plus one; the first gap the game's scan finds in list order");
    }

    #[test]
    fn tokens_are_substituted() {
        let text = substitute(b"<CUSTOM0> : <CUSTOM1>\n<CUSTOM2>", &["5".into(), "Name".into(), "Oct 17".into()]);
        assert_eq!(text, b"5 : Name\nOct 17");
    }

    #[test]
    fn hot_reload_slot_99_is_isolated_from_save_menu_numbering() {
        let root = std::env::temp_dir().join(format!("pr-saveslots-hotreload-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for name in [
            "000000 - QUICKSAVE",
            "000001 - AUTOSAVE",
            "000002 - Game1",
            "000003 - Game2",
            "000099 - PR_HOTRELOAD",
        ] {
            let d = root.join(name);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("SAVEGAME.sav"), b"stub").unwrap();
        }
        let (save_slots, new_number, next_free) = list_numbered_at(&root, true, None);
        assert_eq!(save_slots.len(), 2, "Save menu lists only manual slots 2 and 3");
        assert!(save_slots.iter().all(|s| !tsl_render::hot_reload::is_hot_reload_slot(s.number, &s.folder)));
        assert_eq!((new_number, next_free), (4, 4), "hot-reload slot 99 must not shift manual numbering to 100");
        let (load_slots, _, _) = list_numbered_at(&root, false, None);
        assert_eq!(load_slots.len(), 5, "Load menu still sees all valid slots");
        let _ = std::fs::remove_dir_all(&root);
    }
}

// --- the free disk space check ---------------------------------------

/// The unit the check counts the saves folder's free bytes in (`__aulldiv(free, 0x4000)`).
pub const SPACE_UNIT: u64 = 0x4000;
/// The units a save needs, before `SPACE_EXTRA` (`add 0x640`).
pub const SPACE_NEEDED: u32 = 0x640;
/// What is added when the file "OPTIONS:OPT" can't be opened or is empty (`mov, 2`):
/// no install has such a file, so it is always added here.
pub const SPACE_EXTRA: u32 = 2;
/// The talk table string the message uses (CUSTOM0 is the shortfall in megabytes).
pub const NOT_ENOUGH_SPACE: u32 = 0xbe72;

/// HandleSaveButton's check on `free_bytes` of the saves folder (CExoResMan::GetFreeDiskSpace of
/// "SAVES:"): the free bytes in units of 0x4000 against 0x640 + `extra`. A slot that holds a save
/// adds the needed units to the
/// free ones before comparing, so it can never fall short (overwriting reuses the
/// space); a new slot is compared plainly and, when short
/// gets the message ("to save to a new slot"). Returns the shortfall in units and the number the
/// message prints.
pub fn space_shortfall(existing: bool, free_bytes: u64, extra: u32) -> Option<(i32, String)> {
    let need = u64::from(SPACE_NEEDED + extra);
    let mut units = free_bytes / SPACE_UNIT;
    if existing {
        units = units.wrapping_add(need);
    }
    if units >= need {
        return None;
    }
    let short = (need - units) as i32;
    // fild of the low 32 bits shifted left 14, times the double 1e-6, stored as a
    // float, printed with "%2.3f".
    let bytes = short.wrapping_shl(14);
    let megabytes = (f64::from(bytes) * f64::from(1e-6f32)) as f32;
    Some((short, format!("{:2.3}", f64::from(megabytes))))
}

/// The free bytes available to the caller on the volume holding `dir` (GetDiskFreeSpaceExA's
/// lpFreeBytesAvailableToCaller), when the system tells.
#[cfg(windows)]
pub fn free_disk_bytes(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, free_to_caller: *mut u64, total: *mut u64, total_free: *mut u64) -> i32;
    }
    let mut probe = dir;
    while !probe.exists() {
        probe = probe.parent()?;
    }
    let wide: Vec<u16> = probe.as_os_str().encode_wide().chain(Some(0)).collect();
    let (mut caller, mut total, mut free) = (0u64, 0u64, 0u64);
    // SAFETY: the pointers are to locals and the string is NUL-terminated.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut caller, &mut total, &mut free) };
    (ok != 0).then_some(caller)
}

#[cfg(not(windows))]
pub fn free_disk_bytes(_dir: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod space_tests {
    use super::*;

    /// 1e-6 as the game's double.
    #[test]
    fn the_constant_is_the_floats_one_millionth() {
        assert_eq!(f64::from(1e-6f32), 9.999999974752427e-07);
    }

    /// A new slot needs 0x640 + 2 units of 16 KiB (about 26.3 MB); the message prints the
    /// shortfall in megabytes.
    #[test]
    fn a_new_slot_short_of_space_gets_the_message() {
        let need = u64::from(SPACE_NEEDED + SPACE_EXTRA);
        assert_eq!(space_shortfall(false, need * SPACE_UNIT, SPACE_EXTRA), None);
        assert_eq!(space_shortfall(false, (need + 5) * SPACE_UNIT + 100, SPACE_EXTRA), None);
        // 1000 units free: 602 short, 602 * 16384 = 9,863,168 bytes -> "9.863".
        let (short, text) = space_shortfall(false, 1000 * SPACE_UNIT + 77, SPACE_EXTRA).expect("short");
        assert_eq!((short, text.as_str()), (602, "9.863"));
        // Nothing free: all 1602 units, 26,247,168 bytes.
        let (short, text) = space_shortfall(false, 0, SPACE_EXTRA).expect("short");
        assert_eq!((short, text.as_str()), (1602, "26.247"));
        // The file OPTIONS:OPT present and not empty adds nothing: 1600 units.
        assert_eq!(space_shortfall(false, 1600 * SPACE_UNIT, 0), None);
    }

    /// The branch of a slot that holds a save adds the needed units to the free ones before
    /// comparing them with the needed ones, so it never falls short, whatever is free.
    #[test]
    fn an_existing_slot_never_falls_short() {
        assert_eq!(space_shortfall(true, 0, SPACE_EXTRA), None);
        assert_eq!(space_shortfall(true, 1, SPACE_EXTRA), None);
    }
}


#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AutosaveParams {
    pub load_music: String,
    pub start_waypoint: String,
    pub movies: Vec<String>,
    /// TIME_YEAR, MONTH, DAY, HOUR, MINUTE, SECOND, MILLISECOND.
    pub time: [u32; 7],
    pub pause_day: u32,
    pub pause_time: u32,
}

impl AutosaveParams {
    /// The struct of a PCAUTOSAVE save's savenfo.res.
    pub fn from_struct(s: &tsl_formats::gff::Struct) -> AutosaveParams {
        let num = |label: &str| number(s, label).unwrap_or(0) as u32;
        let labels = ["TIME_YEAR", "TIME_MONTH", "TIME_DAY", "TIME_HOUR", "TIME_MINUTE", "TIME_SECOND", "TIME_MILLISECOND"];
        let mut time = [0u32; 7];
        for (t, l) in time.iter_mut().zip(labels) {
            *t = num(l);
        }
        AutosaveParams {
            load_music: string(s, "LOADMUSIC").unwrap_or_default(),
            start_waypoint: string(s, "STARTWAYPOINT").unwrap_or_default(),
            movies: (1..=6).filter_map(|i| string(s, &format!("MOVIE{i}"))).filter(|m| !m.is_empty()).collect(),
            time,
            pause_day: num("TIME_PAUSEDAY"),
            pause_time: num("TIME_PAUSETIME"),
        }
    }

    /// The line the load prints.
    pub fn describe(&self, module: &str) -> String {
        let t = self.time;
        format!(
            "autosave through pifo.ifo: starts {module} at waypoint {:?}, load music {:?}, movies [{}], time {:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}, paused at day {} time {}",
            self.start_waypoint,
            self.load_music,
            self.movies.join(", "),
            t[0], t[1], t[2], t[3], t[4], t[5], t[6],
            self.pause_day,
            self.pause_time
        )
    }
}

#[cfg(test)]
mod autosave_tests {
    use super::*;

    /// A transition autosave the test saves hold (written by the game's DoPCAutosave): its
    /// AUTOSAVEPARAMS as the file has them.
    #[test]
    fn the_autosave_params_are_read_from_savenfo() {
        let dir = std::path::Path::new("__REDEMPTION_TEST_SAVES__/_autosave-before-1792259448");
        let Ok(save) = tsl_formats::save::Save::open(dir) else { return };
        let info = save.info.expect("savenfo.res");
        assert!(info.autosave, "PCAUTOSAVE is 1");
        let params = AutosaveParams::from_struct(info.autosave_params.as_ref().expect("AUTOSAVEPARAMS"));
        assert_eq!(params.load_music, "MUS_MAIN");
        assert_eq!(params.start_waypoint, "");
        assert!(params.movies.is_empty());
        assert_eq!(params.time, [0, 9, 12, 22, 1, 46, 656]);
        assert_eq!((params.pause_day, params.pause_time), (235, 2_746_656));
        assert!(params.describe("devroom").contains("22:01:46.656"));
    }
}
