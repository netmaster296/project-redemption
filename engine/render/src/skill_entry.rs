/// The functions they call, by the game's address.
pub mod fun {
    /// CSWGuiTextParams::operator= (on the entry's text params: the source params).
    pub const TEXT_ASSIGN: u32 = 0x0041_6bd0;
    /// CSWGuiBorderParams::operator= (on a part's params: the source params).
    pub const BORDER_ASSIGN: u32 = 0x0041_44f0;
    /// CSWGuiBorderParams::SetPulsingAlpha (three arguments).
    pub const SET_PULSING: u32 = 0x0041_49f0;
    /// CResRef::CResRef(char *) (on a local: the text).
    pub const RESREF_NEW: u32 = 0x0071_0840;
    /// CSWGuiBorderParams::CSWGuiBorderParams (on a local: the three resrefs, two words, the alpha, the colour's address,
    /// two words); it answers the params.
    pub const BORDER_PARAMS_NEW: u32 = 0x0041_43d0;
    /// CResRef::operator= from a CExoString * and the char-array operator=: on the entry's resref, a temporary
    /// out and the source.
    pub const RESREF_FROM_EXO: u32 = 0x0071_0dc0;
    pub const RESREF_FROM_TEXT: u32 = 0x0071_0ca0;
    /// CSWRules::GetFeat (on the rules) and CSWSpellArray::GetSpell.
    pub const GET_FEAT: u32 = 0x006a_20f0;
    pub const GET_SPELL: u32 = 0x006c_1450;
    /// CSWGuiBorderParams::SetFillImage (the resref's address, a flag) and CSWGuiTextParams::SetStrRef.
    pub const SET_FILL: u32 = 0x0041_4840;
    pub const SET_STRREF: u32 = 0x0041_6ea0;
}

pub const ITM1: u32 = 0x009a_71c8;
pub const EMPTY: u32 = 0x0098_6925;
pub const INONE: u32 = 0x009a_71d8;
pub const RULES: u32 = 0x00a1_b4d0;
/// The dark green's global.
pub const DARK_GLOBAL: u32 = 0x00a7_fde8;
/// The icon box's side in GUI pixels.
pub const SIDE: f64 = 42.0;

/// What the functions call out to, and the memory they write.
pub trait Host {
    /// A on `this` with its stacked arguments; its answer.
    fn call(&mut self, function: u32, this: u32, args: &[u32]) -> u32;
    /// A virtual call through `this`'s dispatch table at `slot`.
    fn vcall(&mut self, this: u32, slot: u32, args: &[u32]) -> u32;
    /// : the GUI's scale (return value).
    fn scale(&mut self) -> f32;
    /// A local of the function's frame, `len` bytes: its address.
    fn local(&mut self, len: u32) -> u32;
    fn read32(&mut self, at: u32) -> u32;
    fn write32(&mut self, at: u32, v: u32);
}

/// The dark green's three dwords copied from its global to `at`.
fn dark(h: &mut impl Host, at: u32) {
    for k in 0..3 {
        let v = h.read32(DARK_GLOBAL + 4 * k);
        h.write32(at + 4 * k, v);
    }
}

/// A frame's border params as the engine makes them: the three resrefs (CResRef(char *): "UIBIT_EQP_ITM1", then two empty
/// ones), the colour white (1, 1, 1 on the frame), the params built (the two empty resrefs first, the frame's third
/// 0, 0, alpha 1.0, the colour, 0, 0) and assigned to `at`.
fn frame(h: &mut impl Host, at: u32) {
    let itm1 = h.local(16);
    h.call(fun::RESREF_NEW, itm1, &[ITM1]);
    let e1 = h.local(16);
    h.call(fun::RESREF_NEW, e1, &[EMPTY]);
    let e2 = h.local(16);
    h.call(fun::RESREF_NEW, e2, &[EMPTY]);
    let white = h.local(12);
    for k in 0..3 {
        h.write32(white + 4 * k, 1f32.to_bits());
    }
    let tmp = h.local(0x80);
    let params = h.call(fun::BORDER_PARAMS_NEW, tmp, &[e2, e1, itm1, 0, 0, 1f32.to_bits(), white, 0, 0]);
    h.call(fun::BORDER_ASSIGN, at, &[params]);
}

pub fn initialize(h: &mut impl Host, this: u32, text: u32, border: u32, hilight: u32, width: u32) {
    h.call(fun::TEXT_ASSIGN, this + 0xf0, &[text.wrapping_add(0x18)]);
    h.call(fun::BORDER_ASSIGN, this + 0x74, &[border.wrapping_add(0x14)]);
    dark(h, this + 0x74 + 0x14);
    h.call(fun::BORDER_ASSIGN, this + 0x15c, &[hilight.wrapping_add(0x14)]);
    h.call(fun::SET_PULSING, this + 0x15c, &[1, 1, 0]);
    frame(h, this + 0x1d4);
    dark(h, this + 0x1d4 + 0x14);
    frame(h, this + 0x24c);
    h.call(fun::SET_PULSING, this + 0x24c, &[1, 0, 1]);
    let scale = h.scale();
    // fld dword (the f32 scale), fmul qword 42.0, _ftol: truncation.
    let height = (scale as f64 * SIDE) as i32;
    let rect = h.local(16);
    for (k, v) in [0, 0, width, height as u32].into_iter().enumerate() {
        h.write32(rect + 4 * k as u32, v);
    }
    h.vcall(this, 0x04, &[rect]);
}

pub fn draw(h: &mut impl Host, this: u32, alpha: u32) {
    let parts = if h.read32(this + 0x48) & 1 != 0 { [0x148, 0x238] } else { [0x60, 0x1c0] };
    for part in parts.into_iter().chain([0x2b0, 0xd8]) {
        h.vcall(this + part, 0x0c, &[alpha]);
    }
}

pub fn fill(h: &mut impl Host, this: u32, id: u32, kind: u8) {
    let resref = h.local(16);
    h.call(fun::RESREF_NEW, resref, &[INONE]);
    let mut strref = 0;
    match kind {
        0 => {
            let rules = h.read32(RULES);
            let record = ((id & 0xffff) << 5).wrapping_add(h.read32(rules.wrapping_add(0x12c)));
            if record != 0 {
                let tmp = h.local(16);
                h.call(fun::RESREF_FROM_EXO, resref, &[tmp, record + 0x10]);
                strref = h.read32(record);
            }
        }
        1 => {
            let rules = h.read32(RULES);
            let feat = h.call(fun::GET_FEAT, rules, &[id & 0xffff]);
            if feat != 0 {
                let tmp = h.local(16);
                h.call(fun::RESREF_FROM_TEXT, resref, &[tmp, feat + 0x18]);
                strref = h.read32(feat + 8);
            }
        }
        2 => {
            let rules = h.read32(RULES);
            let spells = h.read32(rules.wrapping_add(0x104));
            let spell = h.call(fun::GET_SPELL, spells, &[id]);
            if spell != 0 {
                let tmp = h.local(16);
                h.call(fun::RESREF_FROM_TEXT, resref, &[tmp, spell + 0x14]);
                strref = h.read32(spell + 0xc);
            }
        }
        _ => {}
    }
    let flags = h.read32(this + 0x2c4 + 0x20);
    h.write32(this + 0x2c4 + 0x20, (flags & !3) | 2);
    h.call(fun::SET_FILL, this + 0x2c4, &[resref, 0]);
    h.call(fun::SET_STRREF, this + 0xf0, &[strref]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Log {
        calls: Vec<(u32, u32, Vec<u32>)>,
        memory: Vec<(u32, u32)>,
        locals: u32,
        answers: Vec<(u32, u32)>,
    }

    impl Host for Log {
        fn call(&mut self, function: u32, this: u32, args: &[u32]) -> u32 {
            self.calls.push((function, this, args.to_vec()));
            self.answers.iter().find(|a| a.0 == function).map_or(this, |a| a.1)
        }
        fn vcall(&mut self, this: u32, slot: u32, args: &[u32]) -> u32 {
            self.calls.push((0xf000_0000 | slot, this, args.to_vec()));
            0
        }
        fn scale(&mut self) -> f32 {
            1.5
        }
        fn local(&mut self, len: u32) -> u32 {
            self.locals += 0x100;
            let _ = len;
            0x7000_0000 + self.locals
        }
        fn read32(&mut self, at: u32) -> u32 {
            self.memory.iter().rev().find(|m| m.0 == at).map_or(0, |m| m.1)
        }
        fn write32(&mut self, at: u32, v: u32) {
            self.memory.push((at, v));
        }
    }

    #[test]
    fn initialize_makes_expected_calls() {
        let mut h = Log { memory: vec![(DARK_GLOBAL, 11), (DARK_GLOBAL + 4, 12), (DARK_GLOBAL + 8, 13)], ..Log::default() };
        initialize(&mut h, 0x1000, 0x2000, 0x3000, 0x4000, 250);
        let f: Vec<u32> = h.calls.iter().map(|c| c.0).collect();
        assert_eq!(&f[..4], &[fun::TEXT_ASSIGN, fun::BORDER_ASSIGN, fun::BORDER_ASSIGN, fun::SET_PULSING]);
        assert_eq!(h.calls[0], (fun::TEXT_ASSIGN, 0x10f0, vec![0x2018]));
        assert_eq!(h.calls[1], (fun::BORDER_ASSIGN, 0x1074, vec![0x3014]));
        assert_eq!(h.calls[3], (fun::SET_PULSING, 0x115c, vec![1, 1, 0]));
        assert_eq!(h.read32(0x1074 + 0x14), 11);
        assert_eq!(h.read32(0x11d4 + 0x1c), 13);
        // Each frame: three resrefs (ITM1 first), the params, the assignment.
        assert_eq!(&f[4..9], &[fun::RESREF_NEW, fun::RESREF_NEW, fun::RESREF_NEW, fun::BORDER_PARAMS_NEW, fun::BORDER_ASSIGN]);
        assert_eq!(h.calls[4].2, vec![ITM1]);
        let p = &h.calls[7].2;
        assert_eq!((p[0], p[1], p[2]), (h.calls[6].1, h.calls[5].1, h.calls[4].1));
        assert_eq!(&p[3..6], &[0, 0, 0x3f80_0000]);
        assert_eq!(*h.calls.last().unwrap(), (0xf000_0004, 0x1000, vec![h.calls.last().unwrap().2[0]]));
        let rect = h.calls.last().unwrap().2[0];
        assert_eq!([h.read32(rect), h.read32(rect + 4), h.read32(rect + 8), h.read32(rect + 12)], [0, 0, 250, 63]);
        assert_eq!(h.calls[h.calls.len() - 2], (fun::SET_PULSING, 0x124c, vec![1, 0, 1]));
    }

    /// Draw: the active parts, then the icon and the text, each with the alpha.
    #[test]
    fn draw_takes_the_parts_by_the_active_bit() {
        for (flags, first) in [(0u32, [0x60, 0x1c0]), (1, [0x148, 0x238]), (0xfffe, [0x60, 0x1c0])] {
            let mut h = Log { memory: vec![(0x1000 + 0x48, flags)], ..Log::default() };
            draw(&mut h, 0x1000, 0x3f00_0000);
            let parts: Vec<u32> = h.calls.iter().map(|c| c.1 - 0x1000).collect();
            assert_eq!(parts, vec![first[0], first[1], 0x2b0, 0xd8]);
            assert!(h.calls.iter().all(|c| c.0 == 0xf000_000c && c.2 == vec![0x3f00_0000]));
        }
    }

    /// : the record by kind, "inone" and 0 without one; the fill style 2 kept with the other bits.
    #[test]
    fn fill_reads_the_record_by_kind() {
        let rules = 0x5000;
        let mut h = Log { memory: vec![(RULES, rules), (rules + 0x12c, 0x6000), (0x6000 + 3 * 0x20, 0x77), (0x1000 + 0x2e4, 0xffff_ffff)], ..Log::default() };
        fill(&mut h, 0x1000, 0x1_0003, 0);
        assert!(h.calls.iter().any(|c| c.0 == fun::RESREF_FROM_EXO && c.2[1] == 0x6000 + 3 * 0x20 + 0x10));
        assert_eq!(*h.calls.last().unwrap(), (fun::SET_STRREF, 0x10f0, vec![0x77]));
        assert_eq!(h.read32(0x1000 + 0x2e4), 0xffff_fffe);
        // A feat the rules don't have: the icon "inone", the strref 0.
        let mut h = Log { memory: vec![(RULES, rules)], answers: vec![(fun::GET_FEAT, 0)], ..Log::default() };
        fill(&mut h, 0x1000, 5, 1);
        assert!(!h.calls.iter().any(|c| c.0 == fun::RESREF_FROM_TEXT));
        assert_eq!(*h.calls.last().unwrap(), (fun::SET_STRREF, 0x10f0, vec![0]));
        let mut h = Log { memory: vec![(RULES, rules), (rules + 0x104, 0x8000), (0x9000 + 0xc, 0x99)], answers: vec![(fun::GET_SPELL, 0x9000)], ..Log::default() };
        fill(&mut h, 0x1000, 7, 2);
        assert!(h.calls.contains(&(fun::GET_SPELL, 0x8000, vec![7])));
        assert!(h.calls.iter().any(|c| c.0 == fun::RESREF_FROM_TEXT && c.2[1] == 0x9000 + 0x14));
        assert_eq!(*h.calls.last().unwrap(), (fun::SET_STRREF, 0x10f0, vec![0x99]));
    }
}
