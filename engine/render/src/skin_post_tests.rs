use super::*;
use crate::skin::{Bones, Part, bone_frames, layout, post_process_slots};
use std::collections::{BTreeMap, HashMap};

/// Byte memory, a bump allocator and the calls logged.
#[derive(Default)]
struct Mem {
    bytes: BTreeMap<u32, u8>,
    calls: Vec<PostCall>,
    names: HashMap<u32, u32>,
    next: u32,
    bump: bool,
    freed: Vec<u32>,
}

const MODEL: u32 = 0x7000;
const POOL: u32 = 0x7100;
const LOCK: u32 = 0x10_0000;

impl Mem {
    fn put(&mut self, at: u32, v: u32) {
        for (k, b) in v.to_le_bytes().into_iter().enumerate() {
            self.bytes.insert(at + k as u32, b);
        }
    }
    fn put_f(&mut self, at: u32, v: &[f32]) {
        for (k, x) in v.iter().enumerate() {
            self.put(at + 4 * k as u32, x.to_bits());
        }
    }
    fn text(&mut self, at: u32, s: &str) -> u32 {
        for (k, b) in s.bytes().chain([0]).enumerate() {
            self.bytes.insert(at + k as u32, b);
        }
        at
    }
    fn f(&mut self, at: u32) -> f32 {
        f32::from_bits(self.dword(at))
    }
}

impl PostHost for Mem {
    fn call(&mut self, c: PostCall) -> u32 {
        self.calls.push(c);
        match c {
            PostCall::MaterialNew(b) => b,
            PostCall::HasBumpMap(_) => self.bump as u32,
            PostCall::AsModel(_) => MODEL,
            PostCall::LockPool(_) => LOCK,
            PostCall::PartName(p) => self.names.get(&p).copied().unwrap_or(0),
            _ => 0,
        }
    }
    fn dword(&mut self, at: u32) -> u32 {
        u32::from_le_bytes([0, 1, 2, 3].map(|k| self.bytes.get(&at.wrapping_add(k)).copied().unwrap_or(0)))
    }
    fn word(&mut self, at: u32) -> u16 {
        u16::from_le_bytes([0, 1].map(|k| self.bytes.get(&at.wrapping_add(k)).copied().unwrap_or(0)))
    }
    fn byte(&mut self, at: u32) -> u8 {
        self.bytes.get(&at).copied().unwrap_or(0)
    }
    fn write_dword(&mut self, at: u32, value: u32) {
        self.put(at, value);
    }
    fn write_word(&mut self, at: u32, value: u16) {
        for (k, b) in value.to_le_bytes().into_iter().enumerate() {
            self.bytes.insert(at + k as u32, b);
        }
    }
    fn alloc(&mut self, size: u32) -> u32 {
        self.next += size.div_ceil(16) * 16 + 16;
        0x40_0000 + self.next
    }
    fn free(&mut self, at: u32) {
        self.freed.push(at);
    }
}

const PARTS: u32 = 0x1000;
const NODE: u32 = 0x3000;
const GEOMETRY: u32 = 0x3800;
const ENTRIES: u32 = 0x4000;
const VERTS: u32 = 0x5000;

fn part(k: u32) -> u32 {
    PARTS + 0x100 * k
}

/// A root with two children (the skin is child 2, "Skin"), each node turned and moved; two vertices weighted on
/// "Pelvis" (named) and node 0 ("root" by name: 0), one texture set.
fn skin(m: &mut Mem) -> Vec<Part> {
    let q = |a: f32| [(a / 2.0).cos(), 0.0, 0.0, (a / 2.0).sin()];
    let tree = vec![
        Part { position: [0.0, 0.0, 1.0], orientation: q(0.3), parent: None, children: vec![1, 2] },
        Part { position: [0.25, 0.5, 0.0], orientation: q(-0.5), parent: Some(0), children: vec![] },
        Part { position: [0.0, -0.5, 0.25], orientation: q(1.0), parent: Some(0), children: vec![] },
    ];
    let names = ["rootdummy", "Pelvis", "Skin"];
    for (k, p) in tree.iter().enumerate() {
        let a = part(k as u32);
        m.put_f(a + 8, &p.position);
        m.put_f(a + 0x14, &p.orientation);
        m.put(a + 0x3c, p.parent.map_or(0, |q| part(q as u32)));
        m.put(a + 0x30, a + 0x80);
        m.put(a + 0x34, p.children.len() as u32);
        for (j, &c) in p.children.iter().enumerate() {
            m.put(a + 0x80 + 4 * j as u32, part(c as u32));
        }
        let name = m.text(0x9000 + 0x40 * k as u32, names[k]);
        m.names.insert(a, name);
    }
    m.put(part(2) + 4, NODE);
    m.put(NODE + node::MAX_TREE, 0x6000);
    m.put(NODE + node::GEOMETRY, GEOMETRY);
    m.put(GEOMETRY + 0x60, GEOMETRY + 0x100);
    m.put(GEOMETRY + 0x64, 2);
    for v in 0..2u32 {
        let src = VERTS + 0x100 * v;
        m.put(GEOMETRY + 0x100 + 4 * v, src);
        m.put_f(src, &[v as f32, 1.0, 2.0]);
        m.put_f(src + 12, &[0.25, 0.75]);
        m.put_f(src + 0x3c, &[0.0, 0.0, 1.0]);
    }
    m.bytes.insert(VERTS + 0x54, 1);
    for uv in node::UV {
        m.put(NODE + uv, u32::MAX);
    }
    m.put(MODEL + 0xb0, 0x23);
    m.put(MODEL + 0xac, POOL);
    // The weights: vertex 0 all on "PELVIS", vertex 1 half "root", half "PELVIS" (by name), the rest 0.
    m.put(NODE + node::WEIGHTS, ENTRIES);
    m.put(NODE + node::WEIGHT_COUNT, 2);
    let pelvis = m.text(0x9800, "PELVIS");
    let root = m.text(0x9840, "root");
    let none = m.text(0x9880, "");
    let rows = [([pelvis, none, none, none], [1.0, 0.0, 0.0, 0.0]), ([root, pelvis, none, none], [0.5, 0.5, 0.0, 0.0])];
    for (v, (names, weights)) in rows.into_iter().enumerate() {
        let e = ENTRIES + ENTRY * v as u32;
        for (k, name) in names.iter().enumerate() {
            m.put(e + 4 * k as u32, *name);
            m.put(e + 0x20 + 4 * k as u32, u32::MAX);
        }
        m.put_f(e + 0x10, &weights);
    }
    tree
}

/// The ASCII path: the node's tbones and qbones are the inverse of each walked node's rest frame (composed with the
/// walk they give the identity), the names looked up ("root" 0 without asking, the others by the parts' names in the
/// walk's order, case folded), the layout skin.rs `layout` gives, the pool rows, the vertex past the last, the slots
/// of `post_process_slots`, the calls in order.
#[test]
fn the_ascii_path() {
    let mut m = Mem::default();
    let tree = skin(&mut m);
    post_process(&mut m, part(2));
    // The rest frames: tbone and qbone undo the walk.
    let count = m.dword(NODE + node::TBONES + 4);
    assert_eq!((count, m.dword(NODE + node::QBONES + 4)), (3, 3));
    let tb = m.dword(NODE + node::TBONES);
    let qb = m.dword(NODE + node::QBONES);
    let bones = Bones {
        tbone: (0..3).map(|k| [m.f(tb + 12 * k), m.f(tb + 12 * k + 4), m.f(tb + 12 * k + 8)]).collect(),
        qbone: (0..3).map(|k| [m.f(qb + 16 * k), m.f(qb + 16 * k + 4), m.f(qb + 16 * k + 8), m.f(qb + 16 * k + 12)]).collect(),
    };
    let frames = bone_frames(&tree, 2, &bones);
    for (p, mat) in frames.positions.iter().zip(&frames.matrices) {
        assert!(p.iter().all(|x| x.abs() < 1e-6), "{p:?}");
        let id = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        assert!(mat.iter().zip(id).all(|(a, b)| (a - b).abs() < 1e-6), "{mat:?}");
    }
    // The names: vertex 0's "PELVIS" is part 1; vertex 1's "root" is 0 and its "PELVIS" 1; "" is none (-1).
    let idx = |m: &mut Mem, v: u32, k: u32| m.dword(ENTRIES + ENTRY * v + 0x20 + 4 * k) as i32;
    assert_eq!([idx(&mut m, 0, 0), idx(&mut m, 0, 1), idx(&mut m, 1, 0), idx(&mut m, 1, 1)], [1, -1, 0, 1]);
    // The names are freed and cleared.
    assert!(m.freed.contains(&0x9800) && m.dword(ENTRIES) == 0);
    // The layout.
    let l = layout(1, false);
    assert_eq!(m.dword(NODE + node::STRIDE), l.stride);
    assert_eq!(m.dword(NODE + node::FLAGS), l.flags);
    assert_eq!((m.dword(NODE + node::NORMAL), m.dword(NODE + node::UV[0]), m.dword(NODE + node::UV[1])), (0xc, 0x18, u32::MAX));
    assert_eq!((m.dword(NODE + node::WEIGHTS_AT), m.dword(NODE + node::SLOTS_AT)), (l.weights, l.slots));
    assert_eq!((m.word(NODE + node::VERTICES), m.word(NODE + node::SETS)), (2, 1));
    // The pool: offset 0x23 + 3, three rows of the stride; the model's moved past them.
    let offset = 0x23 + 3;
    assert_eq!(m.dword(NODE + node::POOL_OFFSET), offset);
    assert_eq!(m.dword(MODEL + 0xb0), 0x23 + 3 * l.stride + 3);
    let row = |v: u32| LOCK + offset + v * l.stride;
    assert_eq!([m.f(row(1)), m.f(row(1) + 4), m.f(row(1) + 8)], [1.0, 1.0, 2.0]);
    assert_eq!([m.f(row(1) + 0xc), m.f(row(1) + 0x14)], [0.0, 1.0]);
    assert_eq!([m.f(row(0) + 0x18), m.f(row(0) + 0x1c)], [0.25, 0.75]);
    assert_eq!([m.f(row(2)), m.f(row(2) + 4), m.f(row(2) + 8), m.f(row(2) + 0xc)], [FAR, FAR, FAR, 0.0]);
    let positions = m.dword(NODE + node::POSITIONS);
    assert_eq!([m.f(positions + 12), m.f(positions + 16)], [1.0, 1.0]);
    // The slots against post_process_slots.
    let s = post_process_slots(&[([1.0, 0.0, 0.0, 0.0], [1, -1, -1, -1]), ([0.5, 0.5, 0.0, 0.0], [0, 1, -1, -1])], 3);
    for v in 0..3 {
        let w: Vec<f32> = (0..4).map(|k| m.f(row(v) + l.weights + 4 * k)).collect();
        let sl: Vec<f32> = (0..4).map(|k| m.f(row(v) + l.slots + 4 * k)).collect();
        assert_eq!(w, s.weights[v as usize].to_vec(), "weights of {v}");
        assert_eq!(sl, s.slots[v as usize].to_vec(), "slots of {v}");
    }
    let map = m.dword(NODE + node::NODE_SLOTS);
    assert_eq!((0..3).map(|k| m.f(map + 4 * k)).collect::<Vec<_>>(), s.node_slot);
    assert_eq!((0..2).map(|k| m.word(NODE + node::TABLE + 2 * k) as i16).collect::<Vec<_>>(), s.table);
    assert_eq!((m.dword(NODE + node::NODE_COUNT), m.dword(NODE + node::CONSTANTS + 4)), (3, 3));
    // The weights list emptied.
    assert_eq!((m.dword(NODE + node::WEIGHTS), m.dword(NODE + node::WEIGHT_COUNT)), (0, 0));
    // The calls, in order: the names asked in the walk's order until one matches, the node's functions around the
    // build. Vertex 0: "PELVIS" (0, 1), "" three times (0, 1, 2 each); vertex 1: "root" (none), "PELVIS" (0, 1), ""
    // twice.
    use PostCall::*;
    let names: Vec<u32> = m.calls.iter().filter_map(|c| if let PartName(p) = c { Some((p - PARTS) / 0x100) } else { None }).collect();
    assert_eq!(names, [0, 1, 0, 1, 2, 0, 1, 2, 0, 1, 2, 0, 1, 0, 1, 2, 0, 1, 2]);
    let rest: Vec<PostCall> = m.calls.iter().copied().filter(|c| !matches!(c, PartName(_))).collect();
    let material = match rest[3] {
        MaterialNew(b) => b,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        rest,
        [
            NodeFunction(0x50, NODE),
            IndexLists(NODE),
            IndexLists2(NODE),
            MaterialNew(material),
            InitializeTextures(material, NODE + 0xa8),
            HasBumpMap(material),
            MaterialDrop(material),
            AsModel(0x6000),
            AsModel(0x6000),
            AsModel(0x6000),
            ResizePool(POOL, 0x23 + 3 * l.stride + 3),
            AsModel(0x6000),
            LockPool(POOL),
            AsModel(0x6000),
            AsModel(0x6000),
            AsModel(0x6000),
            UnlockPool(POOL),
            NodeFunction(0x54, NODE),
        ]
    );
}

/// A bump map: the tangent basis after the texture sets, CalculateTangentSpaceBasis before the node's.
#[test]
fn a_bump_map_adds_the_tangent_basis() {
    let mut m = Mem { bump: true, ..Mem::default() };
    skin(&mut m);
    post_process(&mut m, part(2));
    let l = layout(1, true);
    assert_eq!((m.dword(NODE + node::STRIDE), m.dword(NODE + node::TANGENT), m.dword(NODE + node::FLAGS)), (l.stride, l.tangent.unwrap(), l.flags));
    let n = m.calls.len();
    assert_eq!(m.calls[n - 2..], [PostCall::TangentSpace(NODE), PostCall::NodeFunction(0x54, NODE)]);
}

/// A node with vertices (the binary loader's): the function only. With tbones from the file: nothing.
#[test]
fn a_filled_node_or_given_tbones() {
    let mut m = Mem::default();
    skin(&mut m);
    m.put(NODE + node::VERTICES, 5);
    post_process(&mut m, part(2));
    assert_eq!(m.calls, [PostCall::NodeFunction(0x54, NODE)]);
    let mut m = Mem::default();
    skin(&mut m);
    m.put(NODE + node::TBONES + 4, 1);
    post_process(&mut m, part(2));
    assert!(m.calls.is_empty());
    assert_eq!(m.dword(NODE + node::STRIDE), 0);
}

/// The lists grow to 16 then double, the new block filled, the counted entries copied, the old block freed.
#[test]
fn the_lists_grow_as_expected() {
    let mut m = Mem::default();
    let list = 0x8000;
    for k in 0..17u32 {
        list_add(&mut m, list, [k, k, k], [0; 3]);
    }
    assert_eq!((m.dword(list + 4), m.dword(list + 8)), (17, 32));
    let data = m.dword(list);
    assert_eq!((m.dword(data + 12 * 16), m.dword(data + 12 * 31)), (16, 0));
    assert_eq!(m.freed.len(), 1);
    assert!(stricmp_eq(b"Pelvis", b"pELVIS") && !stricmp_eq(b"a", b"ab"));
}

/// operator new's size for n entries: the product, or 0xffffffff past 32 bits (`seto; neg; or`). Run in release too:
/// the rustc 1.99.0 clamp miscompile drops upper bounds at opt-level 1 and above.
#[test]
fn the_sizes_saturate_as_expected() {
    assert_eq!(byte_size(3, 12), 36);
    assert_eq!(byte_size(0, 12), 0);
    assert_eq!(byte_size(0x1555_5555, 12), 0xffff_fffc);
    assert_eq!(byte_size(0x1555_5556, 12), u32::MAX, "above the bound");
    assert_eq!(byte_size(u32::MAX, 4), u32::MAX, "far above the bound");
    assert_eq!(byte_size(std::hint::black_box(0x4000_0000), std::hint::black_box(4)), u32::MAX);
}
