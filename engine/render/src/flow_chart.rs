use crate::gui_colours as colour;

/// The block's size.
pub const SIZE: usize = 0x324;
/// A cell's size and the first one's offset (the cell fields below are from the block's start for cell 0).
pub const CELL: usize = 0xb4;
pub const ICON_PARAMS: usize = 0x88;
pub const ICON_ALPHA: usize = 0x9c;
pub const EXTENT: usize = 0xb8;
pub const FRAME_PARAMS: usize = 0xdc;
pub const FRAME_ALPHA: usize = 0xf0;
pub const FRAME_COLOUR: usize = 0xf4;
pub const FEAT: usize = 0x108;
pub const STATE: usize = 0x10c;
pub const FLAGS: usize = 0x110;
/// The image params word the highlight flag is copied to.
pub const PARAMS_FLAGS: usize = 0x24;
/// The first arrow's image, its stride, its params' offset and the alpha of the arrow into cell `i` ( of its image
/// the engine reads it + (i - 1) * 0x54).
pub const ARROWS: usize = 0x27c;
pub const ARROW: usize = 0x54;
pub const ARROW_PARAMS: usize = 0x2a4;
pub const ARROW_ALPHA: usize = 0x2b8;
/// The dispatch table the constructor stores.
pub const VTABLE: u32 = 0x009a_6bac;
pub const FRAME_IMAGE: &[u8] = b"UIBIT_ABI_BACK";
pub const ARROW_IMAGE: &[u8] = b"UIBIT_ABI_ARROW";
/// The row's extent the builder asks for: 0x106 wide (SetExtent scales it), 40.0 times the GUI's scale high.
pub const ROW_WIDTH: i32 = 0x106;
pub const ROW_HEIGHT: f64 = 40.0;
/// The empty cell's feat id, as the engine stores it.
pub const NO_FEAT: u32 = 0xffff_ffff;

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// CSWGuiControl::CSWGuiControl on the block.
    ControlCtor { block: u32 },
    Vector { at: u32, size: u32, count: u32, ctor: u32, dtor: u32 },
    /// CSWGuiImageParams::SetDrawStyle on the params at the offset.
    DrawStyle { at: u32, style: u32 },
    /// CSWGuiImageParams::SetAlignment.
    Alignment { at: u32, alignment: u32 },
    /// A CResRef built from a string and handed to CSWGuiImageParams::SetImage: the params, the 16
    /// bytes, the flag.
    Image { at: u32, resref: [u8; 16], flag: u32 },
    /// `allocator`.
    Alloc { size: u32 },
    /// CSWRules::GetFeat with a feat id.
    GetFeat { feat: u16 },
    /// The dispatch table's SetExtent (slot 4) with the rectangle.
    SetExtent { item: u32, rect: [i32; 4] },
    /// : the row appended to the chart's list.
    Push { list: u32, item: u32 },
    /// CExoArrayList::CExoArrayList with its argument.
    ListCtor { list: u32, size: u32 },
    /// : a feat id appended to a feat list.
    PushFeat { list: u32, feat: u16 },
}

/// What the functions need from outside the block.
pub trait FlowHost {
    /// Every call out, in order.
    fn event(&mut self, e: Event);
    /// `operator new`: the address of the block (0: out of memory).
    fn alloc(&mut self, size: u32) -> u32;
    /// CSWRules::GetFeat: the feat's record's icon, None when the engine answers 0.
    fn feat_icon(&mut self, feat: u16) -> Option<[u8; 16]>;
    /// (the GUI's scale, which it also stores; return value).
    fn scale(&mut self) -> f32;
    /// : the truncation to an int of an x87 value.
    fn ftol(&mut self, v: f64) -> i32 {
        v as i32
    }
    /// The row's constructor on the block `item` stands for.
    fn construct(&mut self, item: &mut FlowItem, block: u32)
    where
        Self: Sized,
    {
        item.construct(block, self);
    }
}

/// One flow row's block.
#[derive(Clone, Debug, PartialEq)]
pub struct FlowItem(pub [u8; SIZE]);

fn lower(b: u8) -> u8 {
    b.to_ascii_lowercase()
}

impl FlowItem {
    pub fn word(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.0[at..at + 4].try_into().unwrap())
    }

    pub fn set_word(&mut self, at: usize, v: u32) {
        self.0[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn set_colour(&mut self, at: usize, rgb: [f32; 3]) {
        for (i, c) in rgb.iter().enumerate() {
            self.set_word(at + 4 * i, c.to_bits());
        }
    }

    /// The feat of cell `i`.
    pub fn feat(&self, i: usize) -> u32 {
        self.word(FEAT + i * CELL)
    }

    pub fn construct(&mut self, block: u32, h: &mut impl FlowHost) {
        h.event(Event::ControlCtor { block });
        self.set_word(0, VTABLE);
        h.event(Event::Vector { at: 0x60, size: CELL as u32, count: 3, ctor: 0x0089_9af0, dtor: 0x0089_9b50 });
        h.event(Event::Vector { at: ARROWS as u32, size: ARROW as u32, count: 2, ctor: 0x0041_6290, dtor: 0x0041_6410 });
        for i in 0..3 {
            let at = (ICON_PARAMS + i * CELL) as u32;
            h.event(Event::DrawStyle { at, style: 0 });
            h.event(Event::Alignment { at, alignment: 0x12 });
            h.event(Event::Image { at: (FRAME_PARAMS + i * CELL) as u32, resref: resref_of(FRAME_IMAGE), flag: 0 });
        }
        for i in 0..2 {
            let at = (ARROW_PARAMS + i * ARROW) as u32;
            h.event(Event::DrawStyle { at, style: 1 });
            h.event(Event::Alignment { at, alignment: 0x12 });
            h.event(Event::Image { at, resref: resref_of(ARROW_IMAGE), flag: 0 });
        }
        self.empty_cells();
    }

    /// Clears each cell's highlight flag, sets its feat to -1, and resets its state to 0.
    pub fn empty_cells(&mut self) {
        for i in 0..3 {
            let flags = self.word(FLAGS + i * CELL) & !1;
            self.set_word(FLAGS + i * CELL, flags);
            self.set_word(FEAT + i * CELL, NO_FEAT);
            self.0[STATE + i * CELL] = 0;
        }
    }

    pub fn set_highlight(&mut self, cell: u8, flag: u32) {
        let at = cell as usize * CELL;
        if self.word(FLAGS + at) & 1 != flag {
            let word = (self.word(FLAGS + at) & !1) | (flag & 1);
            self.set_word(FLAGS + at, word);
            let state = self.0[STATE + at];
            self.set_state(cell, state);
        }
    }

    pub fn set_state(&mut self, cell: u8, state: u8) {
        let i = cell as usize;
        let at = i * CELL;
        let arrow = |i: usize| ARROW_ALPHA + (i - 1) * ARROW;
        let one = 1.0f32.to_bits();
        let quarter = 0.25f32.to_bits();
        self.0[STATE + at] = state;
        self.set_word(ICON_ALPHA + at, one);
        self.set_word(FRAME_ALPHA + at, one);
        if i != 0 {
            self.set_word(arrow(i), one);
        }
        let highlighted = self.word(FLAGS + at) & 1 != 0;
        match state {
            0 => {
                self.set_word(ICON_ALPHA + at, quarter);
                self.set_colour(FRAME_COLOUR + at, colour::DARK);
            }
            1 | 2 => self.set_colour(FRAME_COLOUR + at, colour::NORMAL),
            3 => {
                self.set_word(ICON_ALPHA + at, quarter);
                self.set_colour(FRAME_COLOUR + at, colour::RED);
                if i != 0 {
                    self.set_word(arrow(i), 0);
                }
            }
            4 => self.set_colour(FRAME_COLOUR + at, colour::HIGHLIGHT),
            5 => {
                self.set_colour(FRAME_COLOUR + at, colour::ORANGE);
                if i != 0 {
                    self.set_word(arrow(i), quarter);
                }
            }
            6 => self.set_colour(FRAME_COLOUR + at, if highlighted { colour::HIGHLIGHT } else { colour::DARK }),
            _ => {}
        }
        let params = FRAME_PARAMS + at + PARAMS_FLAGS;
        let flags = self.word(params) & !1;
        self.set_word(params, flags | u32::from(highlighted));
    }

    pub fn feat_at(&self, x: i32, y: i32) -> u32 {
        let mut hit = 0;
        for c in 0..3 {
            if self.word(FEAT + c * CELL) == NO_FEAT {
                break;
            }
            let e = |k: usize| self.word(EXTENT + c * CELL + 4 * k) as i32;
            let (left, top, w, h) = (e(0), e(1), e(2), e(3));
            if x >= left && x <= left.wrapping_add(w) && y >= top && y <= top.wrapping_add(h) {
                hit = c;
                break;
            }
        }
        self.word(FEAT + hit * CELL)
    }
}

/// A CResRef made from a string: 16 bytes, the string lower-cased up to its NUL.
pub fn resref_of(text: &[u8]) -> [u8; 16] {
    let mut out = [0u8; 16];
    for (o, &b) in out.iter_mut().zip(text) {
        if b == 0 {
            break;
        }
        *o = lower(b);
    }
    out
}

pub fn add_row(h: &mut impl FlowHost, list: u32, feats: [u32; 3], item: &mut FlowItem) -> bool {
    h.event(Event::Alloc { size: SIZE as u32 });
    let block = h.alloc(SIZE as u32);
    if block == 0 {
        return false;
    }
    h.construct(item, block);
    for (i, &feat) in feats.iter().enumerate() {
        h.event(Event::GetFeat { feat: feat as u16 });
        let resref = match h.feat_icon(feat as u16) {
            Some(icon) => icon.map(lower),
            None => [0u8; 16],
        };
        item.set_word(FEAT + i * CELL, feat);
        h.event(Event::Image { at: (ICON_PARAMS + i * CELL) as u32, resref, flag: 0 });
    }
    let scale = h.scale();
    let height = h.ftol(scale as f64 * ROW_HEIGHT);
    h.event(Event::SetExtent { item: block, rect: [0, 0, ROW_WIDTH, height] });
    h.event(Event::Push { list, item: block });
    true
}

pub fn server_class_id(stats: &[u8], n: u8) -> u8 {
    if n >= stats[0x8d] {
        return 0xff;
    }
    stats[0xab + n as usize * 0x28]
}

/// CSWGuiSkillFlowChart::CSWGuiSkillFlowChart: the row list's constructor with 0 (its size and
/// capacity 0, no data) and the two flag bytes and cleared. The chart's block is its list's three words
/// the flags and more the framework doesn't touch.
pub fn chart_construct(chart: &mut [u8], h: &mut impl FlowHost, at: u32) {
    h.event(Event::ListCtor { list: at, size: 0 });
    chart[0xc] = 0;
    chart[0xd] = 0;
}

pub fn skill_info_stores(block: &mut [u8], first: u32, second: u32) {
    block[0x670..0x674].copy_from_slice(&second.to_le_bytes());
    block[0x674..0x678].copy_from_slice(&first.to_le_bytes());
}

pub fn copy_feats(list: &mut [u8], h: &mut impl FlowHost, at: u32, from: &[u16]) {
    list[4..8].copy_from_slice(&0u32.to_le_bytes());
    for &feat in from {
        h.event(Event::PushFeat { list: at, feat });
    }
}

/// What the engine does not guard: a row byte at or past the count, a column past 2, a row whose cells are all empty under
/// the arrows' search, an empty chart under the arrows. the engine then reads past the list or the row; no screen gets
/// there (every row's first cell holds a feat, the selection is always a cell of a row). Here such a read answers
/// [`NO_FEAT`] and writes nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chart {
    pub rows: Vec<FlowItem>,
    pub col: u8,
    pub row: u8,
}

/// The sound the chart's arrows make (CClientExoApp::GetSWGuiManager, then CSWGuiManager::PlayGuiSound(1)).
pub trait ChartSound {
    fn sound(&mut self, id: u32);
}

impl<F: FnMut(u32)> ChartSound for F {
    fn sound(&mut self, id: u32) {
        self(id)
    }
}

impl Chart {
    /// The feat of cell `col` of row `row`, None past the list or the row.
    pub fn cell(&self, row: u8, col: u8) -> Option<u32> {
        if col > 2 {
            return None;
        }
        self.rows.get(row as usize).map(|r| r.feat(col as usize))
    }

    fn highlight(&mut self, row: u8, col: u8, flag: u32) {
        if col <= 2
            && let Some(r) = self.rows.get_mut(row as usize)
        {
            r.set_highlight(col, flag);
        }
    }

    /// Returns the selected cell's feat, or -1 for an empty chart.
    pub fn selected(&self) -> u32 {
        if self.rows.is_empty() {
            return NO_FEAT;
        }
        self.cell(self.row, self.col).unwrap_or(NO_FEAT)
    }

    pub fn select(&mut self, feat: u32) {
        for r in 0..self.rows.len() {
            let Some(c) = (0..3).find(|&c| self.rows[r].feat(c) == feat) else { continue };
            let (r, c) = (r as u8, c as u8);
            if self.col != c || self.row != r {
                self.highlight(self.row, self.col, 0);
                self.col = c;
                self.row = r;
            }
            self.highlight(self.row, self.col, 1);
            return;
        }
    }

    pub fn set_feat_state(&mut self, feat: u32, state: u8) {
        for row in self.rows.iter_mut() {
            if let Some(c) = (0..3).find(|&c| row.feat(c) == feat) {
                row.set_state(c as u8, state);
                return;
            }
        }
    }

    pub fn set_states(&mut self, state: u8) {
        for row in self.rows.iter_mut() {
            for c in 0..3 {
                row.set_state(c, state);
            }
        }
    }

    /// Resets the selection back to the first cell (clearing the previous cell's highlight when its
    /// row is inside the list), highlights the first row's first cell, and returns its feat (-1 if empty).
    pub fn first(&mut self) -> u32 {
        if self.col != 0 || self.row != 0 {
            if (self.row as usize) < self.rows.len() {
                self.highlight(self.row, self.col, 0);
            }
            self.row = 0;
            self.col = 0;
        }
        if self.rows.is_empty() {
            return NO_FEAT;
        }
        self.highlight(0, 0, 1);
        self.rows[0].feat(0)
    }

    pub fn arrow(&mut self, event: u32, h: &mut impl ChartSound) -> u32 {
        let (row0, col0) = (self.row, self.col);
        let count = self.rows.len() as u32;
        let walk_left = |c: &mut Chart| {
            // the game's loop: a column left while the cell is empty (its first cell always holds a feat in the screens).
            while c.cell(c.row, c.col) == Some(NO_FEAT) {
                c.col = c.col.wrapping_sub(1);
            }
        };
        match event {
            0x2f | 0x3f => {
                if self.col != 0 {
                    h.sound(1);
                    self.col -= 1;
                }
            }
            0x30 | 0x40 => {
                if self.col < 2 && self.cell(self.row, self.col.wrapping_add(1)).is_some_and(|f| f != NO_FEAT) {
                    h.sound(1);
                    self.col += 1;
                }
            }
            0x31 | 0x3d => {
                self.row = if self.row == 0 { (count as u8).wrapping_sub(1) } else { self.row - 1 };
                walk_left(self);
            }
            0x32 | 0x3e => {
                self.row = if self.row as u32 == count.wrapping_sub(1) { 0 } else { self.row.wrapping_add(1) };
                walk_left(self);
            }
            _ => {}
        }
        if row0 != self.row || col0 != self.col {
            self.highlight(row0, col0, 0);
            self.highlight(self.row, self.col, 1);
        }
        self.cell(self.row, self.col).unwrap_or(NO_FEAT)
    }

    /// The row and column of the cell holding `feat`.
    pub fn find(&self, feat: u32) -> Option<(usize, usize)> {
        self.rows.iter().enumerate().find_map(|(r, row)| (0..3).find(|&c| row.feat(c) == feat).map(|c| (r, c)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Quiet {
        events: Vec<Event>,
        icon: Option<[u8; 16]>,
    }

    impl FlowHost for Quiet {
        fn event(&mut self, e: Event) {
            self.events.push(e);
        }
        fn alloc(&mut self, _: u32) -> u32 {
            0x1000_0000
        }
        fn feat_icon(&mut self, _: u16) -> Option<[u8; 16]> {
            self.icon
        }
        fn scale(&mut self) -> f32 {
            1.5
        }
    }

    fn item() -> FlowItem {
        FlowItem([0xa5; SIZE])
    }

    #[test]
    fn the_cells_are_emptied() {
        let mut f = item();
        f.empty_cells();
        for i in 0..3 {
            assert_eq!(f.word(FLAGS + i * CELL), 0xa5a5_a5a4);
            assert_eq!(f.feat(i), 0xffff_ffff);
            assert_eq!(f.0[STATE + i * CELL], 0);
            // The fields next to the three it writes stay.
            assert_eq!(f.0[STATE + i * CELL + 1], 0xa5);
        }
        assert_eq!(f.0[FLAGS + 2 * CELL + 4], 0xa5);
    }

    /// : nothing happens when bit 0 of the flags already equals the argument (an argument above 1 never
    /// equals it, so it sets the cell's state again every time: reads `param_3 & 1` for the flag).
    #[test]
    fn a_highlight_flag_changes_the_state_only_when_it_changes() {
        let mut f = item();
        f.0[STATE + CELL] = 1;
        let before = f.clone();
        // The flag word 0xa5a5a5a5 has bit 0 set: setting 1 changes nothing.
        f.set_highlight(1, 1);
        assert_eq!(f, before);
        f.set_highlight(1, 0);
        assert_eq!(f.word(FLAGS + CELL) & 1, 0);
        assert_eq!(f.0[STATE + CELL], 1);
        assert_eq!(f.word(FRAME_ALPHA + CELL), 1.0f32.to_bits());
        assert_eq!(f.word(FRAME_COLOUR + CELL), colour::NORMAL[0].to_bits());
        // The frame params' flags: bit 0 follows the highlight.
        assert_eq!(f.word(FRAME_PARAMS + CELL + PARAMS_FLAGS) & 1, 0);
        f.set_highlight(1, 1);
        assert_eq!(f.word(FRAME_PARAMS + CELL + PARAMS_FLAGS) & 1, 1);
    }

    #[test]
    fn a_cell_state_sets_its_colours_and_alphas() {
        let one = 1.0f32.to_bits();
        let quarter = 0.25f32.to_bits();
        for (state, icon, frame, arrow) in [
            (0u8, quarter, colour::DARK, one),
            (1, one, colour::NORMAL, one),
            (2, one, colour::NORMAL, one),
            (3, quarter, colour::RED, 0),
            (4, one, colour::HIGHLIGHT, one),
            (5, one, colour::ORANGE, quarter),
        ] {
            for cell in 0..3u8 {
                let mut f = item();
                f.set_state(cell, state);
                let at = cell as usize * CELL;
                assert_eq!(f.0[STATE + at], state);
                assert_eq!(f.word(ICON_ALPHA + at), icon, "state {state}");
                assert_eq!(f.word(FRAME_ALPHA + at), one);
                assert_eq!([f.word(FRAME_COLOUR + at), f.word(FRAME_COLOUR + at + 4), f.word(FRAME_COLOUR + at + 8)], frame.map(f32::to_bits));
                if cell != 0 {
                    assert_eq!(f.word(ARROW_ALPHA + (cell as usize - 1) * ARROW), arrow, "state {state} cell {cell}");
                } else {
                    // No arrow into the first cell: the words where an arrow's alpha would be stay.
                    assert_eq!(f.word(ARROW_ALPHA), 0xa5a5_a5a5);
                }
            }
        }
        // State 6: dark when the cell is not highlighted, else the highlight colour; states above 6 only the byte.
        let mut f = item();
        f.set_word(FLAGS, 0);
        f.set_state(0, 6);
        assert_eq!(f.word(FRAME_COLOUR), colour::DARK[0].to_bits());
        f.set_word(FLAGS, 1);
        f.set_state(0, 6);
        assert_eq!(f.word(FRAME_COLOUR), colour::HIGHLIGHT[0].to_bits());
        let mut f = item();
        f.set_state(0, 7);
        assert_eq!(f.word(FRAME_COLOUR), 0xa5a5_a5a5);
        assert_eq!(f.word(ICON_ALPHA), 1.0f32.to_bits());
    }

    /// : the cells in order, a cell without a feat ends it, both ends of an extent count, the first
    /// cell's feat when no cell holds the point.
    #[test]
    fn the_feat_under_a_point() {
        let mut f = FlowItem([0; SIZE]);
        for (i, (left, feat)) in [(10, 5u32), (100, 6), (190, 7)].into_iter().enumerate() {
            f.set_word(FEAT + i * CELL, feat);
            f.set_word(EXTENT + i * CELL, left);
            f.set_word(EXTENT + i * CELL + 4, 20);
            f.set_word(EXTENT + i * CELL + 8, 40);
            f.set_word(EXTENT + i * CELL + 12, 40);
        }
        assert_eq!(f.feat_at(10, 20), 5);
        assert_eq!(f.feat_at(50, 60), 5);
        assert_eq!(f.feat_at(51, 60), 5, "past the first cell: the first cell's feat");
        assert_eq!(f.feat_at(100, 20), 6);
        assert_eq!(f.feat_at(230, 60), 7);
        assert_eq!(f.feat_at(231, 60), 5);
        // An empty second cell ends the search: the third cell is not looked at.
        f.set_word(FEAT + CELL, NO_FEAT);
        assert_eq!(f.feat_at(230, 60), 5);
    }

    /// : the slot's byte + n * 0x28, 0xff past the count.
    #[test]
    fn a_class_slot_of_the_server_stats() {
        let mut stats = vec![0u8; 0x2000];
        stats[0x8d] = 3;
        for n in 0..3 {
            stats[0xab + n * 0x28] = 10 + n as u8;
        }
        assert_eq!(server_class_id(&stats, 0), 10);
        assert_eq!(server_class_id(&stats, 1), 11);
        assert_eq!(server_class_id(&stats, 2), 12);
        assert_eq!(server_class_id(&stats, 3), 0xff);
        stats[0x8d] = 200;
        stats[0xab + 100 * 0x28] = 7;
        assert_eq!(server_class_id(&stats, 100), 7);
        stats[0xab + 49 * 0x28] = 0x2b;
        assert_eq!(server_class_id(&stats, 49), 0x2b);
    }

    /// : the calls in the game's order and the icons lower-cased over all 16 bytes.
    #[test]
    fn a_row_is_built_from_three_feats() {
        let mut h = Quiet { events: Vec::new(), icon: Some(*b"IF_Toughness\0\0\0\0") };
        let mut item = FlowItem([0; SIZE]);
        assert!(add_row(&mut h, 0x77, [0x18, 0xffff, 0x2a], &mut item));
        assert_eq!(item.feat(0), 0x18);
        assert_eq!(item.feat(1), 0xffff);
        assert_eq!(item.feat(2), 0x2a);
        let n = h.events.len();
        assert!(matches!(h.events[0], Event::Alloc { size: 0x324 }));
        assert!(matches!(h.events[1], Event::ControlCtor { block: 0x1000_0000 }));
        let after_ctor = h.events.iter().position(|e| matches!(e, Event::GetFeat { .. })).unwrap();
        assert_eq!(h.events[after_ctor], Event::GetFeat { feat: 0x18 });
        assert_eq!(h.events[after_ctor + 1], Event::Image { at: 0x88, resref: *b"if_toughness\0\0\0\0", flag: 0 });
        assert_eq!(h.events[after_ctor + 2], Event::GetFeat { feat: 0xffff });
        assert_eq!(h.events[n - 2], Event::SetExtent { item: 0x1000_0000, rect: [0, 0, 0x106, 60] });
        assert_eq!(h.events[n - 1], Event::Push { list: 0x77, item: 0x1000_0000 });
        // A feat the rules don't have: the empty resref.
        let mut h = Quiet { events: Vec::new(), icon: None };
        assert!(add_row(&mut h, 0, [1, 2, 3], &mut FlowItem([0; SIZE])));
        assert!(h.events.contains(&Event::Image { at: 0x88, resref: [0; 16], flag: 0 }));
    }

    fn chart(rows: &[[u32; 3]]) -> Chart {
        let rows = rows
            .iter()
            .map(|r| {
                let mut f = FlowItem([0; SIZE]);
                for (i, &feat) in r.iter().enumerate() {
                    f.set_word(FEAT + i * CELL, feat);
                }
                f
            })
            .collect();
        Chart { rows, col: 0, row: 0 }
    }

    fn lit(c: &Chart) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for (r, row) in c.rows.iter().enumerate() {
            for i in 0..3 {
                if row.word(FLAGS + i * CELL) & 1 != 0 {
                    out.push((r, i));
                }
            }
        }
        out
    }

    #[test]
    fn a_feat_is_selected_by_its_cell() {
        assert_eq!(Chart::default().selected(), NO_FEAT);
        let mut c = chart(&[[1, 2, NO_FEAT], [3, 4, 5], [6, NO_FEAT, NO_FEAT]]);
        assert_eq!(c.selected(), 1);
        c.select(4);
        assert_eq!((c.row, c.col, c.selected()), (1, 1, 4));
        assert_eq!(lit(&c), vec![(1, 1)]);
        c.select(6);
        assert_eq!((c.row, c.col), (2, 0));
        assert_eq!(lit(&c), vec![(2, 0)]);
        // The same cell again: only the highlight set again; a feat no row holds: nothing.
        c.select(6);
        c.select(99);
        assert_eq!((c.row, c.col, lit(&c)), (2, 0, vec![(2, 0)]));
        // The first cell holding it: rows in order.
        let mut c = chart(&[[1, 7, NO_FEAT], [7, NO_FEAT, NO_FEAT]]);
        c.select(7);
        assert_eq!((c.row, c.col), (0, 1));
    }

    #[test]
    fn states_and_the_first_cell() {
        let mut c = chart(&[[1, 2, NO_FEAT], [3, 2, 5]]);
        c.set_states(6);
        for row in &c.rows {
            for i in 0..3 {
                assert_eq!(row.0[STATE + i * CELL], 6);
            }
        }
        // The first cell holding the feat only.
        c.set_feat_state(2, 4);
        assert_eq!((c.rows[0].0[STATE + CELL], c.rows[1].0[STATE + CELL]), (4, 6));
        c.set_feat_state(99, 4);
        // : back to (0, 0), the old cell cleared, the first highlighted; its feat.
        c.select(5);
        assert_eq!(c.first(), 1);
        assert_eq!((c.row, c.col, lit(&c)), (0, 0, vec![(0, 0)]));
        assert_eq!(Chart::default().first(), NO_FEAT);
    }

    #[test]
    fn the_arrows_walk_the_chart() {
        let mut c = chart(&[[1, 2, 3], [4, NO_FEAT, NO_FEAT], [5, 6, NO_FEAT]]);
        let mut sounds = Vec::new();
        let mut s = |id: u32| sounds.push(id);
        assert_eq!(c.arrow(0x2f, &mut s), 1, "the first column: nothing");
        assert_eq!(c.arrow(0x30, &mut s), 2);
        assert_eq!(c.arrow(0x40, &mut s), 3);
        assert_eq!(c.arrow(0x30, &mut s), 3, "column 2 is the last");
        assert_eq!(c.arrow(0x32, &mut s), 4, "down to a row with one cell: the column walks left");
        assert_eq!((c.row, c.col), (1, 0));
        assert_eq!(c.arrow(0x30, &mut s), 4, "right onto an empty cell: nothing");
        assert_eq!(c.arrow(0x3e, &mut s), 5);
        assert_eq!(c.arrow(0x32, &mut s), 1, "from the last row to the first");
        assert_eq!(c.arrow(0x31, &mut s), 5, "from the first row to the last");
        assert_eq!(c.arrow(0x3d, &mut s), 4);
        assert_eq!(c.arrow(0x29, &mut s), 4, "another event: the cell");
        assert_eq!(sounds, vec![1, 1]);
        assert_eq!(lit(&c), vec![(1, 0)]);
    }

    #[test]
    fn the_constructor_calls() {
        let mut h = Quiet { events: Vec::new(), icon: None };
        let mut f = item();
        f.construct(0x2000, &mut h);
        assert_eq!(h.events.len(), 1 + 2 + 3 * 3 + 2 * 3);
        assert_eq!(h.events[0], Event::ControlCtor { block: 0x2000 });
        assert_eq!(h.events[1], Event::Vector { at: 0x60, size: 0xb4, count: 3, ctor: 0x899af0, dtor: 0x899b50 });
        assert_eq!(h.events[2], Event::Vector { at: 0x27c, size: 0x54, count: 2, ctor: 0x416290, dtor: 0x416410 });
        assert_eq!(h.events[3], Event::DrawStyle { at: 0x88, style: 0 });
        assert_eq!(h.events[5], Event::Image { at: 0xdc, resref: resref_of(b"UIBIT_ABI_BACK"), flag: 0 });
        assert_eq!(f.word(0), 0x9a6bac);
        assert_eq!(f.feat(1), 0xffff_ffff);
    }
}
