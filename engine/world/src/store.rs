//! CSWSStore (0x298 bytes): a merchant's stock and prices. Loaded from a UTM or a GIT
//! "StoreList" struct by LoadStore.

use crate::gff::{Reader, Reads};
use crate::item::Item;
use crate::loc::{Loc, Talk};
use crate::object::{self, INVALID, Object, ObjectId, resref_text};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Store {
    pub object: Object,
    pub loc_name: Loc,
    pub mark_down: u32,
    pub mark_up: u32,
    /// The script's name as read (CResRef::CopyToString: not lowercased).
    pub on_open_store: Vec<u8>,
    pub buy_sell_flag: u8,
    /// and : the bonus mark-up and mark-down the script command OpenStore sets
    /// (clamped to -100..=100); the constructor makes them 0. The store screen adds them to
    /// MarkUp and MarkDown.
    pub bonus_mark_up: i32,
    pub bonus_mark_down: i32,
    /// : who opened the store last (the OpenStore event's caller). The constructor
    /// doesn't write it (heap leftovers), so it starts OBJECT_INVALID here.
    pub last_opener: ObjectId,
    /// The store's CItemRepository in list order: LoadStore sorts the ItemList's items
    /// by cost, highest first (`Item::cost`), then adds them from the cheapest, each in front
    /// each item's Infinite flag is its flags' bit 2.
    pub inventory: Vec<Item>,
}

impl Store {
    /// CSWSStore::CSWSStore: buys and sells (BuySellFlag 3), an empty inventory.
    pub fn new(id: ObjectId) -> Store {
        Store { object: Object::new(id), loc_name: Loc::default(), mark_down: 0, mark_up: 0, on_open_store: Vec::new(), buy_sell_flag: 3, bonus_mark_up: 0, bonus_mark_down: 0, last_opener: INVALID, inventory: Vec::new() }
    }

    pub fn load<R: Reader + ?Sized>(&mut self, r: &R, s: u32, talk: &dyn Talk) -> u32 {
        self.object.tag = object::read_tag(r, s, b"");
        self.loc_name = Loc::read(r, s, "LocName", &Loc::default(), talk).1;
        self.mark_down = r.int(s, "MarkDown", 0).1;
        self.mark_up = r.int(s, "MarkUp", 0).1;
        self.on_open_store = resref_text(&r.resref(s, b"OnOpenStore", [0; 16]).1);
        self.buy_sell_flag = r.byte(s, "BuySellFlag", self.buy_sell_flag).1;
        1
    }
}
