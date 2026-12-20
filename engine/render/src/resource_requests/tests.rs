use super::*;

#[derive(Default)]
struct Fake {
    log: Vec<String>,
    found: bool,
    kind: i16,
    pack_text: Vec<u8>,
    unload_ok: bool,
    resident: bool,
    /// The helpers that are found (by kind), the block memory (halfwords and dwords by address), the model list's names.
    helpers: Vec<Helper>,
    mem: std::collections::HashMap<u32, u8>,
    names: std::collections::HashMap<u32, Vec<u8>>,
    header: Option<(u16, u32)>,
    new_ok: bool,
    next_model: u32,
    /// RequestModel's callee's answer, CAuroraModel::Load's demand and GetDemands'.
    model_answer: (u32, u32, u32),
    demand_ok: bool,
    demand_count: i32,
}

impl Helpers for Fake {
    fn helper(&mut self, kind: Helper, name: &[u8]) -> Option<u32> {
        self.log.push(format!("helper {kind:?} {}", String::from_utf8_lossy(name)));
        self.helpers.contains(&kind).then_some(0x100 + kind as u32)
    }
    fn helper_value(&mut self, value: HelperValue, helper: u32) -> u32 {
        self.log.push(format!("value {value:?} {helper:#x}"));
        // A size is 1000 + the helper, a datum 2000 + the helper.
        match value {
            HelperValue::Size2c | HelperValue::TextureSize | HelperValue::TpcSize => 1000 + helper,
            _ => 2000 + helper,
        }
    }
}

impl Aurora for Fake {
    fn tga_lookup(&mut self, name: &[u8]) -> u32 {
        self.log.push(format!("tga? {}", String::from_utf8_lossy(name)));
        if self.found { 0x51 } else { 0 }
    }
    fn tpc_lookup(&mut self, name: &[u8]) -> u32 {
        self.log.push(format!("tpc? {}", String::from_utf8_lossy(name)));
        if self.found { 0x52 } else { 0 }
    }
    fn tga_values(&mut self, helper: u32) -> (u32, u32, u32) {
        self.log.push(format!("tga values {helper:#x}"));
        (1, 2, 3)
    }
    fn tga_answer(&mut self, helper: u32) -> u32 {
        self.log.push(format!("tga answer {helper:#x}"));
        9
    }
    fn tpc_values(&mut self, helper: u32) -> (u32, u32, u8) {
        self.log.push(format!("tpc values {helper:#x}"));
        (256, 128, 0xff)
    }
    fn tpc_answer(&mut self, helper: u32) -> u32 {
        self.log.push(format!("tpc answer {helper:#x}"));
        7
    }
    fn resource_type(&mut self, _: &[u8], flags: [u32; 4]) -> u16 {
        self.log.push(format!("type {flags:?}"));
        self.kind as u16
    }
    fn txi_lookup(&mut self, _: &[u8]) -> u32 {
        self.log.push("txi?".into());
        if self.found { 0x53 } else { 0 }
    }
    fn txi_values(&mut self, helper: u32) -> (u32, u32, u32, u32) {
        self.log.push(format!("txi values {helper:#x}"));
        (4, 5, 0x7f80_0001, 6)
    }
    fn txi_answer(&mut self, helper: u32) -> u32 {
        self.log.push(format!("txi answer {helper:#x}"));
        5
    }
    fn load_texture(&mut self, kind: Loader, name: &[u8], args: &[u32]) -> u32 {
        self.log.push(format!("{kind:?} {} {args:?}", String::from_utf8_lossy(name)));
        11
    }
    fn release(&mut self, handler: u32, handle: u32) {
        self.log.push(format!("release {handler:#x} {handle}"));
    }
    fn current_texture_pack(&mut self, pack: u8) -> Vec<u8> {
        self.log.push(format!("current {pack}"));
        self.pack_text.clone()
    }
    fn unload_texture_pack(&mut self, pack: u8) -> bool {
        self.log.push(format!("unload {pack}"));
        self.unload_ok
    }
    fn load_texture_pack(&mut self, pack: u8, name: &[u8]) -> u32 {
        self.log.push(format!("load {pack} {}", String::from_utf8_lossy(name)));
        42
    }
    fn binary_search_model(&mut self, name: &[u8]) -> bool {
        self.log.push(format!("search {}", String::from_utf8_lossy(name)));
        self.resident
    }
    fn get_model_internal_call(&mut self, name: &[u8], flag: i32) -> (u32, u32, u32) {
        self.log.push(format!("get model {} {flag}", String::from_utf8_lossy(name)));
        self.model_answer
    }
    fn list_add_tail(&mut self, model: u32) {
        self.log.push(format!("add tail {model}"));
    }
    fn list_insert(&mut self, model: u32, position: u32) {
        self.log.push(format!("insert {model} at {position}"));
    }
    fn demand(&mut self, res: u32) -> bool {
        self.log.push(format!("demand {res:#x}"));
        self.demand_ok
    }
    fn property_30(&mut self, res: u32) -> u32 {
        self.log.push(format!("data {res:#x}"));
        0x2000
    }
    fn demands(&mut self, res: u32) -> i32 {
        self.log.push(format!("demands {res:#x}"));
        self.demand_count
    }
    fn write_u16(&mut self, address: u32, value: u16) {
        self.log.push(format!("store16 {address:#x} {value:#x}"));
    }
    fn write_u32(&mut self, address: u32, value: u32) {
        self.log.push(format!("store32 {address:#x} {value:#x}"));
    }
    fn model_res_helper(&mut self, name: &[u8], flag: i32, out_a: u32, out_b: u32) -> u32 {
        self.log.push(format!("helper {} {flag} {out_a:#x} {out_b:#x}", String::from_utf8_lossy(name)));
        self.next_model
    }
    fn model_load_call(&mut self, model: u32) -> bool {
        self.log.push(format!("load {model}"));
        self.demand_ok
    }
    fn read_u16(&mut self, address: u32) -> u16 {
        u16::from_le_bytes([0, 1].map(|i| self.mem.get(&(address + i)).copied().unwrap_or(0)))
    }
    fn read_u32(&mut self, address: u32) -> u32 {
        u32::from_le_bytes([0, 1, 2, 3].map(|i| self.mem.get(&(address + i)).copied().unwrap_or(0)))
    }
    fn model_name(&mut self, model: u32) -> Vec<u8> {
        self.names.get(&model).cloned().unwrap_or_default()
    }
    fn new_model(&mut self, name: &[u8], flag: i32) -> Option<u32> {
        self.log.push(format!("new {} {flag}", String::from_utf8_lossy(name)));
        self.new_ok.then(|| {
            self.next_model += 1;
            self.names.insert(self.next_model, name.to_vec());
            self.next_model
        })
    }
    fn model_header(&mut self, model: u32) -> Option<(u16, u32)> {
        self.log.push(format!("header {model}"));
        self.header
    }
    fn delete_model(&mut self, model: u32) {
        self.log.push(format!("delete {model}"));
    }
}

#[test]
fn a_long_name_requests_nothing() {
    let mut a = Fake::default();
    assert_eq!(request_texture(&mut a, Loader::Texture, b"0123456789abcdef", &[1, 2, 3]), 11);
    assert_eq!(request_texture(&mut a, Loader::Texture, b"0123456789abcdefg", &[1, 2, 3]), 0);
    assert_eq!(request_texture(&mut a, Loader::Processed, b"0123456789abcdefg\0", &[1, 2, 3, 4, 5, 6, 7]), 0);
    request_texture(&mut a, Loader::Compressed, b"short\0trailing garbage beyond sixteen", &[5, 4, 3, 2, 1]);
    request_texture(&mut a, Loader::SixteenBit, b"", &[9, 8, 7, 6]);
    assert_eq!(a.log, ["Texture 0123456789abcdef [1, 2, 3]", "Compressed short\0trailing garbage beyond sixteen [5, 4, 3, 2, 1]", "SixteenBit  [9, 8, 7, 6]"]);
    assert_eq!([Loader::Texture, Loader::Processed, Loader::Compressed, Loader::SixteenBit].map(Loader::args), [3, 7, 5, 4]);
}

/// and : not found answers 0 and calls nothing else; found: the values, then the answer, both on the helper the
/// lookup gave. The TPC's third value is the byte shifted right by 3 (0xff gives 31).
#[test]
fn the_texture_infos_pass_the_values_through() {
    let mut a = Fake::default();
    assert_eq!(tga_info(&mut a, b"x"), (0, None));
    assert_eq!(tpc_info(&mut a, b"x"), (0, None));
    assert_eq!(a.log, ["tga? x", "tpc? x"]);
    a.found = true;
    a.log.clear();
    assert_eq!(tga_info(&mut a, b"x"), (9, Some((1, 2, 3))));
    assert_eq!(tpc_info(&mut a, b"x"), (7, Some((256, 128, 31))));
    assert_eq!(a.log, ["tga? x", "tga values 0x51", "tga answer 0x51", "tpc? x", "tpc values 0x52", "tpc answer 0x52"]);
}

/// : the type asked with the flags 0, 0, 1, 1; only 0x80b goes on; the float out comes through the x87 (a signalling NaN
/// quiet).
#[test]
fn only_a_txi_is_looked_up_as_one() {
    let mut a = Fake { kind: 0x80b, found: true, ..Default::default() };
    assert_eq!(txi_info(&mut a, b"t"), (5, Some((4, 5, 0x7fc0_0001, 6))));
    assert_eq!(a.log, ["type [0, 0, 1, 1]", "txi?", "txi values 0x53", "txi answer 0x53"]);
    let mut a = Fake { kind: 0x80b, found: false, ..Default::default() };
    assert_eq!(txi_info(&mut a, b"t"), (0, None));
    let mut a = Fake { kind: 0xbbf, found: true, ..Default::default() };
    assert_eq!(txi_info(&mut a, b"t"), (0, None));
    assert_eq!(a.log, ["type [0, 0, 1, 1]"]);
}

#[test]
fn the_release_handler_by_type() {
    let mut a = Fake::default();
    let mut table = Vec::new();
    for t in 0..0x1000u16 {
        put(&mut a, 0x1000 - 6, t, 77);
        if let Some(h) = release_resource(&mut a, 0x1000, 5) {
            table.push((t, h));
        }
    }
    assert_eq!(table, [(0x7d2, 0x93df20), (0x7e6, 0x93db10), (0xbb9, 0x93db50), (0xbc0, 0x93df60)]);
    let mut negative = Vec::new();
    for t in 0..0x1000u16 {
        put(&mut a, 0x1000 + 3 + 1, t, 78);
        if release_resource(&mut a, 0x1000, -1).is_some() {
            negative.push(t);
        }
    }
    assert_eq!(negative, [0xbbe, 0xbbf]);
    assert_eq!(a.log.last().unwrap(), "release 78");
    put(&mut a, 0x1000 - 6, 0xbb9, 3);
    assert_eq!(release_resource(&mut a, 0x1000, 0), Some(0x93db50), "a request of 0 is not negative");
    assert_eq!(a.log.last().unwrap(), "release 3");
}

/// : a pack of 4 or more fails (an unsigned byte); the current name answers 1; a failed unload fails; else the load's answer.
#[test]
fn the_texture_pack_is_loaded_only_when_it_differs() {
    let mut a = Fake { pack_text: b"swpc_tex_tpa".to_vec(), unload_ok: true, ..Default::default() };
    assert_eq!(set_texture_pack(&mut a, 4, b"x"), 0);
    assert_eq!(set_texture_pack(&mut a, 255, b"x"), 0);
    assert!(a.log.is_empty());
    assert_eq!(set_texture_pack(&mut a, 2, b"swpc_tex_tpa"), 1);
    assert_eq!(a.log, ["current 2"]);
    a.log.clear();
    assert_eq!(set_texture_pack(&mut a, 3, b"swpc_tex_tpb"), 42);
    assert_eq!(a.log, ["current 3", "unload 3", "load 3 swpc_tex_tpb"]);
    a.unload_ok = false;
    a.log.clear();
    assert_eq!(set_texture_pack(&mut a, 0, b"swpc_tex_tpb"), 0);
    assert_eq!(a.log, ["current 0", "unload 0"]);
}

#[test]
fn the_model_requests() {
    let mut a = Fake { resident: true, ..Default::default() };
    assert!(!is_resident(&mut a, None));
    assert!(!is_resident(&mut a, Some(b"null")));
    assert!(!is_resident(&mut a, Some(b"NULL")));
    assert!(a.log.is_empty());
    assert!(is_resident(&mut a, Some(b"p_bastilla")));
    a.resident = false;
    assert!(!is_resident(&mut a, Some(b"nothing")));
    // CAuroraModel::Load: the demand on +8, then the header six bytes before the data: 0x7d2 and the model.
    put(&mut a, 0x908, 0, 0x4444);
    a.mem.insert(0x908, 0x44);
    a.mem.insert(0x909, 0x44);
    a.mem.insert(0x90a, 0);
    a.mem.insert(0x90b, 0);
    a.log.clear();
    a.demand_ok = true;
    assert!(model_load(&mut a, 0x900));
    assert_eq!(a.log, ["demand 0x4444", "data 0x4444", "store16 0x1ffa 0x7d2", "store32 0x1ffc 0x900"]);
    a.demand_ok = false;
    a.log.clear();
    assert!(!model_load(&mut a, 0x900));
    assert_eq!(a.log, ["demand 0x4444"]);
    // RequestModel: the model and the first out set: the tail when the second is 0, else the insert at it.
    for (answer, want) in [((5, 1, 0), Some("add tail 5")), ((5, 1, 8), Some("insert 5 at 8")), ((5, 0, 8), None), ((0, 1, 0), None)] {
        a.model_answer = answer;
        a.log.clear();
        request_model(&mut a, b"p_atton");
        assert_eq!(a.log[0], "get model p_atton 1");
        assert_eq!(a.log.get(1).map(String::as_str), want);
    }
    // GetModelInternal: no model: 0; the flag set: not loaded; a load that fails deletes the model unless it is held.
    a.next_model = 0;
    a.log.clear();
    assert_eq!(get_model_internal(&mut a, b"m", 0, 1, 2), 0);
    assert_eq!(a.log, ["helper m 0 0x1 0x2"]);
    a.next_model = 0x900;
    assert_eq!(get_model_internal(&mut a, b"m", 1, 0, 0), 0x900);
    a.demand_ok = true;
    assert_eq!(get_model_internal(&mut a, b"m", 0, 0, 0), 0x900);
    a.demand_ok = false;
    for (demands, deleted) in [(0, true), (1, false), (5, false)] {
        a.demand_count = demands;
        a.log.clear();
        assert_eq!(get_model_internal(&mut a, b"m", 0, 0, 0), 0);
        assert_eq!(a.log.last().map(|l| l == "delete 2304"), Some(deleted), "{:?}", a.log);
    }
    // A model without a resource (+8 0) is deleted without asking for its demands.
    for i in 0..4 {
        a.mem.insert(0x908 + i, 0);
    }
    a.log.clear();
    assert_eq!(get_model_internal(&mut a, b"m", 0, 0, 0), 0);
    assert_eq!(a.log, ["helper m 0 0x0 0x0", "load 2304", "delete 2304"]);
}

#[test]
fn the_resource_data_goes_by_the_extension() {
    let all = vec![Helper::Model, Helper::Mdx, Helper::Txi, Helper::Tga, Helper::Tpc, Helper::Vis];
    let mut a = Fake { helpers: all.clone(), ..Default::default() };
    assert_eq!(resource_data(&mut a, b"P_Bastila", None, true), (0, None));
    assert_eq!(resource_data(&mut a, b"P_Bastila", Some(b"mdl"), false), (0, None));
    assert!(a.log.is_empty());
    // Each extension: its helper, then the size field, then the data field (MDL's helper is GetModelInternal's).
    let table: [(&[u8], Helper, HelperValue, HelperValue); 5] = [
        (b"mdl", Helper::Model, HelperValue::Size2c, HelperValue::Data30),
        (b".MdX", Helper::Mdx, HelperValue::Size2c, HelperValue::Data30),
        (b"tga", Helper::Tga, HelperValue::TextureSize, HelperValue::TextureData),
        (b"TPC", Helper::Tpc, HelperValue::TpcSize, HelperValue::TpcData),
        (b"vis", Helper::Vis, HelperValue::Size2c, HelperValue::Data30),
    ];
    for (ext, kind, size, data) in table {
        a.log.clear();
        let h = 0x100 + kind as u32;
        let size_of = |v: HelperValue| if matches!(v, HelperValue::Size2c | HelperValue::TextureSize | HelperValue::TpcSize) { 1000 + h } else { 2000 + h };
        assert_eq!(resource_data(&mut a, b"P_Bastila", Some(ext), true), (size_of(data), Some(size_of(size))), "{}", String::from_utf8_lossy(ext));
        assert_eq!(a.log, [format!("helper {kind:?} p_bastila"), format!("value {size:?} {h:#x}"), format!("value {data:?} {h:#x}")]);
    }
    // A TXI the TXI lookup finds: its size and data like the model's.
    a.log.clear();
    assert_eq!(resource_data(&mut a, b"LDA_Floor01", Some(b"txi"), true), (2000 + 0x102, Some(1000 + 0x102)));
    assert_eq!(a.log, ["helper Txi lda_floor01", "value Size2c 0x102", "value Data30 0x102"]);
}

/// : an unknown extension answers 0 and leaves the size; a helper that is not made answers 0 (and a name past the NUL is cut).
#[test]
fn the_resource_data_answers_nothing_for_what_is_not_there() {
    let mut a = Fake::default();
    for ext in [&b"wav"[..], b"", b".", b"MDLX", b"MD", b"2da"] {
        assert_eq!(resource_data(&mut a, b"x", Some(ext), true), (0, None), "{}", String::from_utf8_lossy(ext));
    }
    assert!(a.log.is_empty(), "no helper is made for an unknown extension");
    for ext in [&b"mdl"[..], b"mdx", b"tga", b"tpc", b"vis"] {
        assert_eq!(resource_data(&mut a, b"nothing\0junk", Some(ext), true), (0, None));
    }
    assert_eq!(a.log.len(), 5);
    assert!(a.log.iter().all(|l| l.starts_with("helper ") && l.ends_with(" nothing")), "{:?}", a.log);
    // A TXI with neither a TXI nor a TPC.
    a.log.clear();
    assert_eq!(resource_data(&mut a, b"nothing", Some(b"txi"), true), (0, None));
    assert_eq!(a.log, ["helper Txi nothing", "helper Tpc nothing"]);
}

/// TXI branch: not found as a TXI, the TPC of that name answers with its texture fields and the
/// size is `-1 - size`.
#[test]
fn a_txi_without_its_own_file_comes_from_the_tpc() {
    let mut a = Fake { helpers: vec![Helper::Tpc], ..Default::default() };
    let h = 0x100 + Helper::Tpc as u32;
    let (data, size) = resource_data(&mut a, b"W_Ripple", Some(b"TXI"), true);
    assert_eq!(data, 2000 + h);
    assert_eq!(size, Some(!(1000 + h)), "-1 - size");
    assert_eq!(size, Some(0xffff_ffff - (1000 + h)));
    assert_eq!(a.log, ["helper Txi w_ripple", "helper Tpc w_ripple", "value TextureSize 0x104", "value TextureData 0x104"]);
}

fn put(a: &mut Fake, at: u32, tag: u16, handle: u32) {
    for (i, b) in tag.to_le_bytes().into_iter().chain(handle.to_le_bytes()).enumerate() {
        a.mem.insert(at + i as u32, b);
    }
}

/// : the halfword is read and never tested; the handle two bytes on goes to whatever the tag.
#[test]
fn the_texture_handle_is_released_whatever_its_tag() {
    for tag in [0u16, 3, 0xbbf, 0xffff] {
        let mut a = Fake::default();
        // block 0x1000, 5 * 7 * 2 + 4 = 74 bytes in.
        put(&mut a, 0x1000 + 74, tag, 0xdead_beef);
        release_texture_handle(&mut a, 0x1000, 5, 7);
        assert_eq!(a.log, ["release 3735928559"]);
    }
}

#[test]
fn the_release_by_tag_follows_the_arguments() {
    let block = 0x4000u32;
    // flag set: (p5 or p6) + p7 + 4, tag 0xbbf.
    for (p5, p6, expect_at) in [(0u32, 0x30u32, 0x30u32), (0x10, 0x30, 0x10), (0x10, 0, 0x10)] {
        let mut a = Fake::default();
        put(&mut a, block + expect_at + 0x8 + 4, 0xbbf, 77);
        assert_eq!(release_by_tag(&mut a, block, 9, 9, 9, p5, p6, 0x8, true), Some(0x93dad0));
        assert_eq!(a.log, ["release 77"]);
        let mut wrong = Fake::default();
        put(&mut wrong, block + expect_at + 0x8 + 4, 0x7f1, 77);
        assert_eq!(release_by_tag(&mut wrong, block, 9, 9, 9, p5, p6, 0x8, true), None);
        assert!(wrong.log.is_empty());
    }
    // flag clear, p5 set: block - 0x1a, tag 0x7f1.
    let mut a = Fake::default();
    put(&mut a, block - 0x1a, 0x7f1, 5);
    assert_eq!(release_by_tag(&mut a, block, 1, 2, 3, 1, 0, 0, false), Some(0x93da90));
    assert_eq!(a.log, ["release 5"]);
    // flag clear, p5 clear, p4 2: block - 0x16, tag 0x80b.
    let mut a = Fake::default();
    put(&mut a, block - 0x16, 0x80b, 6);
    assert_eq!(release_by_tag(&mut a, block, 1, 2, 2, 0, 0, 0, false), Some(0x93da10));
    assert_eq!(a.log, ["release 6"]);
    // The rest: block + p2 * p3 * p4 + 4, tag 3.
    let mut a = Fake::default();
    put(&mut a, block + 2 * 3 * 4 + 4, 3, 7);
    assert_eq!(release_by_tag(&mut a, block, 2, 3, 4, 0, 0, 0, false), Some(0x93d9d0));
    assert_eq!(a.log, ["release 7"]);
    // The other tags are not released, and p4 == 2 is checked only after p5.
    let mut a = Fake::default();
    put(&mut a, block + 2 * 3 * 4 + 4, 0x80b, 7);
    assert_eq!(release_by_tag(&mut a, block, 2, 3, 4, 0, 0, 0, false), None);
    put(&mut a, block - 0x1a, 0x7f1, 8);
    put(&mut a, block - 0x16, 0x80b, 9);
    assert_eq!(release_by_tag(&mut a, block, 2, 3, 2, 4, 0, 0, false), Some(0x93da90), "p5 before p4");
}

fn list_of(a: &mut Fake, names: &[&str]) -> ModelList {
    ModelList(
        names
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let id = 10 + i as u32;
                a.names.insert(id, n.as_bytes().to_vec());
                id
            })
            .collect(),
    )
}

/// : the walk of the sorted list. Found: both outs 0 and, with the flag, the listed model (nothing else asked of it).
#[test]
fn a_listed_model_is_found_by_its_lower_case_name() {
    let mut a = Fake::default();
    let mut list = list_of(&mut a, &["c_a", "p_bastila", "p_hk47"]);
    let got = get_model_res_helper(&mut a, &mut list, b"P_HK47", 1, true, true);
    assert_eq!(got, ModelAnswer { model: Some(12), out_a: Some(0), out_b: Some(0) });
    assert_eq!(list.0, [10, 11, 12]);
    assert!(a.log.is_empty(), "no model made, no header read");
    // A listed name in capitals is found too (the list's text is lower-cased as it is read).
    let mut a = Fake::default();
    let mut list = list_of(&mut a, &["C_A", "P_Bastila"]);
    assert_eq!(get_model_res_helper(&mut a, &mut list, b"p_bastila", 1, false, false).model, Some(11));
}

/// : found without the flag: the node is removed and the model goes through the header check like a new one. A header of 0x7d2 with
/// a pointer: the wrapper is deleted, `out_a` 0 and the pointer answers; any other header or none, the model itself.
#[test]
fn a_found_model_without_the_flag_is_taken_off_the_list_and_its_header_read() {
    let mut a = Fake { header: Some((0x7d2, 500)), ..Default::default() };
    let mut list = list_of(&mut a, &["c_a", "p_bastila", "p_hk47"]);
    let got = get_model_res_helper(&mut a, &mut list, b"p_bastila", 0, true, true);
    assert_eq!(got, ModelAnswer { model: Some(500), out_a: Some(0), out_b: Some(0) });
    assert_eq!(list.0, [10, 12], "the node is gone");
    assert_eq!(a.log, ["header 11", "delete 11"]);
    for header in [None, Some((0x7d3, 500)), Some((0x7d2, 0))] {
        let mut a = Fake { header, ..Default::default() };
        let mut list = list_of(&mut a, &["p_bastila"]);
        let got = get_model_res_helper(&mut a, &mut list, b"p_bastila", 0, true, true);
        assert_eq!(got.model, Some(10), "{header:?}");
        assert_eq!(list.0, Vec::<u32>::new());
        assert_eq!(a.log, ["header 10"]);
    }
}

/// : the walk stops at the first greater name: `out_a` 1 and `out_b` the node, then a model is made (its flag passed on, its name
/// lower-cased and cut to 16) and given the header check. A name after the last one: nothing written but the start's 0.
#[test]
fn a_missing_model_is_made_where_the_walk_stopped() {
    let mut a = Fake { new_ok: true, next_model: 99, ..Default::default() };
    let mut list = list_of(&mut a, &["c_a", "p_hk47"]);
    let got = get_model_res_helper(&mut a, &mut list, b"P_Bastila_With_A_Long_Name", 7, true, true);
    assert_eq!(got, ModelAnswer { model: Some(100), out_a: Some(1), out_b: Some(2) });
    assert_eq!(a.log, ["new p_bastila_with_a 7", "header 100"]);
    assert_eq!(list.0, [10, 11], "the caller inserts the new model at the node (the walk does not)");
    let mut a = Fake { new_ok: true, ..Default::default() };
    let mut list = list_of(&mut a, &["c_a", "p_bastila"]);
    let got = get_model_res_helper(&mut a, &mut list, b"z_last", 0, true, true);
    assert_eq!(got, ModelAnswer { model: Some(1), out_a: None, out_b: Some(0) });
    // An empty list; the outs not asked for are not written; a failed allocation answers none.
    let mut a = Fake { new_ok: false, ..Default::default() };
    let mut list = ModelList::default();
    let got = get_model_res_helper(&mut a, &mut list, b"x", 0, false, false);
    assert_eq!(got, ModelAnswer { model: None, out_a: None, out_b: None });
    assert_eq!(a.log, ["new x 0"]);
}

/// The Rust model cache is a map by name (resources.rs); the game's list is walked by name. Over a set of names, the walk finds exactly the names a
/// map would, and the list stays sorted when the caller inserts where the walk says.
#[test]
fn the_walk_agrees_with_a_map_by_name() {
    let names = ["w_blaster_01", "c_hk47", "p_bastila", "c_a", "p_hk47", "w_blaster_01", "C_HK47", "zz", "p_atton", "c_a"];
    let mut a = Fake { new_ok: true, header: None, next_model: 1000, ..Default::default() };
    let mut list = ModelList::default();
    let mut map = std::collections::HashMap::new();
    for n in names {
        let lower = n.to_ascii_lowercase();
        let known = map.contains_key(&lower);
        let got = get_model_res_helper(&mut a, &mut list, n.as_bytes(), 1, true, true);
        let model = got.model.expect("a model");
        if known {
            assert_eq!(got.out_a, Some(0), "{n}");
            assert_eq!(map[&lower], model, "{n}");
        } else {
            // Made at the walk's stop: out_b is the node of the first greater name (0: the end).
            let at = match got.out_b {
                Some(node) if node > 0 => node as usize - 1,
                _ => list.0.len(),
            };
            list.0.insert(at, model);
            map.insert(lower, model);
        }
        let mut sorted: Vec<Vec<u8>> = list.0.iter().map(|m| a.names[m].clone()).collect();
        let before = sorted.clone();
        sorted.sort();
        assert_eq!(sorted, before, "the list is sorted after {n}");
    }
    assert_eq!(list.0.len(), map.len());
}

/// The helpers over the install's resource manager: a helper exists when the resource does (the key file, the texture packs and
/// override/, as `Resources` registers them), a size is the resource's byte length and a datum its helper's handle with the top bit set.
struct OverInstall<'a> {
    resman: &'a tsl_resman::ResMan,
    made: Vec<(Helper, String, u32)>,
}

impl OverInstall<'_> {
    fn extension(kind: Helper) -> &'static str {
        match kind {
            Helper::Model => "mdl",
            Helper::Mdx => "mdx",
            Helper::Txi => "txi",
            Helper::Tga => "tga",
            Helper::Tpc => "tpc",
            Helper::Vis => "vis",
        }
    }
}

impl Helpers for OverInstall<'_> {
    fn helper(&mut self, kind: Helper, name: &[u8]) -> Option<u32> {
        let name = String::from_utf8_lossy(name).into_owned();
        let location = self.resman.locate(&name, crate::resources::restype(Self::extension(kind)))?;
        let size = location.size.unwrap_or_else(|| std::fs::metadata(&location.path).map_or(0, |m| m.len() as u32));
        self.made.push((kind, name, size));
        Some(self.made.len() as u32)
    }
    fn helper_value(&mut self, value: HelperValue, helper: u32) -> u32 {
        let size = self.made[helper as usize - 1].2;
        match value {
            HelperValue::Size2c | HelperValue::TextureSize | HelperValue::TpcSize => size,
            _ => 0x8000_0000 | helper,
        }
    }
}

/// Every MDL, MDX, TXI, TGA, TPC and VIS resource of the install answered by its extension: the size out and the data of the
/// resource itself, in the case of the extension in any letters and a leading dot; a TXI that has no file of its own but has a TPC answers
/// that TPC's data with `-1 - size`.
#[test]
fn every_resource_of_the_install_is_answered_by_its_extension() {
    let Some(game) = crate::steam_install() else {
        eprintln!("skipped: no KOTOR II install");
        return;
    };
    let Ok(res) = crate::resources::Resources::new(&game, None, crate::resources::DEFAULT_TEXTURE_PACK) else {
        eprintln!("skipped: the install does not open");
        return;
    };
    let resman = &res.resman;
    let mut host = OverInstall { resman, made: Vec::new() };
    let mut counts = std::collections::BTreeMap::new();
    for kind in [Helper::Model, Helper::Mdx, Helper::Tga, Helper::Tpc, Helper::Vis] {
        let ext = OverInstall::extension(kind);
        let names = resman.names_of(crate::resources::restype(ext));
        assert!(!names.is_empty() || kind == Helper::Tga, "{ext}: the install has some");
        for (i, name) in names.iter().enumerate() {
            // The extension in capitals, with a dot, on some; the name in capitals on others: the answer is the same.
            let spelled: Vec<u8> = match i % 3 {
                0 => ext.to_ascii_uppercase().into_bytes(),
                1 => format!(".{ext}").into_bytes(),
                _ => ext.as_bytes().to_vec(),
            };
            let asked = if i % 2 == 0 { name.to_ascii_uppercase() } else { name.clone() };
            let before = host.made.len();
            let (data, size) = resource_data(&mut host, asked.as_bytes(), Some(&spelled), true);
            assert_eq!(host.made.len(), before + 1, "{name}.{ext}: one helper");
            let (made_kind, made_name, made_size) = host.made[before].clone();
            assert_eq!((made_kind, &made_name), (kind, name), "{name}.{ext}: the helper of its extension, the lower-case name");
            assert_eq!(size, Some(made_size), "{name}.{ext}");
            assert_eq!(data, 0x8000_0000 | (before as u32 + 1), "{name}.{ext}");
        }
        counts.insert(ext, names.len());
    }
    // The TXI: its own file, else the TPC's.
    let txis: std::collections::BTreeSet<String> = resman.names_of(crate::resources::restype("txi")).into_iter().collect();
    let tpcs: std::collections::BTreeSet<String> = resman.names_of(crate::resources::restype("tpc")).into_iter().collect();
    let (mut own, mut from_tpc) = (0, 0);
    for name in txis.union(&tpcs) {
        host.made.clear();
        let (data, size) = resource_data(&mut host, name.as_bytes(), Some(b"txi"), true);
        if txis.contains(name) {
            own += 1;
            assert_eq!(host.made.len(), 1, "{name}");
            assert_eq!((host.made[0].0, size), (Helper::Txi, Some(host.made[0].2)), "{name}");
            assert_eq!(data, 0x8000_0001, "{name}");
        } else {
            from_tpc += 1;
            assert_eq!(host.made.len(), 1, "{name}: only the TPC is made");
            let tpc_size = host.made[0].2;
            assert_eq!(host.made[0].0, Helper::Tpc, "{name}");
            assert_eq!(size, Some(0xffff_ffff - tpc_size), "{name}: -1 - size");
            assert_eq!(data, 0x8000_0001, "{name}");
        }
    }
    assert!(own > 0 && from_tpc > 0, "the install has TXI files of their own ({own}) and TPCs that bring theirs ({from_tpc})");
    // A name nothing has, and an extension nothing is: 0 and nothing out.
    host.made.clear();
    for ext in ["mdl", "mdx", "tga", "tpc", "vis", "txi"] {
        assert_eq!(resource_data(&mut host, b"no_such_resource_here", Some(ext.as_bytes()), true), (0, None), "{ext}");
    }
    assert_eq!(resource_data(&mut host, b"no_such_resource_here", Some(b"wav"), true), (0, None));
    eprintln!("resource_data over the install: {counts:?}; {own} TXI of their own, {from_tpc} from a TPC");
}

/// LoadItems' list: over the install's own key tables, the game's merged list is every UTI
/// once in byte order, and is what the standalone's `names_of` answers (the order the developer item menus now take from `res_of_type`).
#[test]
fn the_install_s_blueprints_come_in_get_res_of_type_s_order() {
    let Some(game) = crate::steam_install() else {
        eprintln!("skipped: no KOTOR II install");
        return;
    };
    let Ok(res) = crate::resources::Resources::new(&game, None, crate::resources::DEFAULT_TEXTURE_PACK) else {
        eprintln!("skipped: the install does not open");
        return;
    };
    let uti = crate::resources::restype("uti");
    let exe_order = res.resman.res_of_type(uti);
    assert!(exe_order.len() > 500, "the install has hundreds of blueprints: {}", exe_order.len());
    assert_eq!(exe_order, res.resman.names_of(uti));
    assert!(exe_order.windows(2).all(|w| w[0].as_bytes() < w[1].as_bytes()), "sorted, each once");
}
