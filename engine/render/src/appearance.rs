use tsl_world::c2da::C2da;

/// OBJECT_INVALID.
pub const OBJECT_INVALID: u32 = 0x7f00_0000;

/// CSWCObject::GetModel's parts.
pub mod part {
    pub const BODY: u8 = 0xff;
    pub const HEAD: u8 = 0xfe;
    pub const TAIL: u8 = 0xfd;
    pub const WINGS: u8 = 0xfc;
    /// The hands' items' models (CSWCAnimBaseWield's GetModel : 0xf8..0xfb its hand 0's item's parts
    /// 0xfc..0xff, 0xf4..0xf7 hand 1's). SwitchWeaponEvent wields the left weapon slot (0x20) as
    /// hand 0 and the right weapon slot (0x10) as hand 1, and asks GetModel(0xf7) for the right weapon's model.
    pub const LEFT_ITEM: u8 = 0xfb;
    pub const RIGHT_ITEM: u8 = 0xf7;
}

/// CExoResMan resource types the dressing asks Exists about.
pub mod restype {
    pub const TGA: u16 = 3;
    pub const TPC: u16 = 0xbbf;
}

/// GetAnimType's answers: 2 F/L, 3 B, 0xb S or anything else.
pub mod anim_type {
    pub const FULL: u8 = 2;
    pub const B: u8 = 3;
    pub const SIMPLE: u8 = 0xb;
}

/// A CResRef: 16 bytes, NUL padded, lowercased by every assignment.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct ResRef(pub [u8; 16]);

impl ResRef {
    /// CResRef::operator=(CExoString const &) and CResRef(CExoString):
    /// strlen of the text, at most 16 bytes copied, each lowercased.
    pub fn from_exo(text: &[u8]) -> ResRef {
        let text = c_str(text);
        let mut out = [0u8; 16];
        for (o, &b) in out.iter_mut().zip(text.iter().take(16)) {
            *o = b.to_ascii_lowercase();
        }
        ResRef(out)
    }

    /// CResRef::operator=(char const *): up to 16 bytes or the NUL, lowercased.
    pub fn from_c(text: &[u8]) -> ResRef {
        ResRef::from_exo(text)
    }

    /// The text up to the first NUL (all 16 bytes when none).
    pub fn text(&self) -> &[u8] {
        c_str(&self.0)
    }

    /// `operator!=(char const *)` against "": the first byte isn't NUL.
    pub fn is_empty(&self) -> bool {
        self.0[0] == 0
    }

    pub fn as_string(&self) -> String {
        String::from_utf8_lossy(self.text()).into_owned()
    }

    /// CResRef::operator+=(CExoString): CopyToString, the text appended, LowerCase
    /// the first 16 bytes kept.
    pub fn append(&self, suffix: &[u8]) -> ResRef {
        let mut text = self.text().to_vec();
        text.extend_from_slice(c_str(suffix));
        ResRef::from_exo(&text)
    }
}

impl std::fmt::Debug for ResRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.as_string())
    }
}

/// The bytes up to the first NUL.
fn c_str(bytes: &[u8]) -> &[u8] {
    &bytes[..bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len())]
}

fn has(text: &[u8], letter: u8) -> bool {
    c_str(text).contains(&letter)
}

/// CSWCCreatureAppearance::GetAnimType over the bytes of a MODELTYPE (client_anim.rs has
/// the standalone flow; this reads the CExoString's text as the engine does, up to its NUL).
pub fn get_anim_type(model_type: &[u8]) -> u8 {
    crate::client_anim::anim_type(&String::from_utf8_lossy(c_str(model_type)))
}

/// CSWCCreatureAppearance, field for field at the game's offsets.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Appearance {
    /// : the armour's BodyVariation.
    pub body_variation: u8,
    /// : the armour's TextureVar.
    pub texture_variation: u8,
    pub armour_parts: [u16; 6],
    /// : the head slot's item (OBJECT_INVALID for none).
    pub head_item: u32,
    /// : an armour is worn.
    pub armour: u32,
    /// : the appearance.2da row.
    pub appearance: u16,
    /// : Appearance_Head.
    pub head: u8,
    /// : the gender.
    pub gender: u8,
    /// : the phenotype.
    pub phenotype: u8,
    pub colours: [u8; 4],
    pub tail: u8,
    pub wings: u8,
    /// : PERSPACE (float bits).
    pub perspace: u32,
    /// : HEIGHT (float bits).
    pub height: u32,
    /// : the alignment SetAppearanceAlignment last applied.
    pub alignment: i16,
    /// : UseBackupHead.
    pub use_backup_head: u32,
    /// : DuplicatingHead (0xff for none).
    pub duplicating_head: u8,
    /// : GROUNDTILT.
    pub ground_tilt: i32,
    /// : the creature (0 for none; the host is the creature, this only says whether there is one).
    pub creature: u32,
    /// : the head is to be rebuilt.
    pub head_dirty: u32,
    pub tail_dirty: u32,
    pub wings_dirty: u32,
    pub field_4c: u32,
    /// : the alignment is to be reapplied.
    pub alignment_dirty: u32,
    pub field_54: u32,
    pub drive: [u32; 4],
    /// : GetPausedByCombat when the body or head was last made.
    pub paused_by_combat: u32,
}

/// The block's size.
pub const SIZE: usize = 0x6c;

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

impl Appearance {
    /// CSWCCreatureAppearance::CSWCCreatureAppearance(creature).
    pub fn new(creature: u32) -> Appearance {
        Appearance {
            body_variation: 0,
            texture_variation: 1,
            armour_parts: [0; 6],
            head_item: OBJECT_INVALID,
            armour: 0,
            appearance: 0xffff,
            head: 0xff,
            gender: 0xff,
            phenotype: 0xff,
            colours: [0; 4],
            tail: 0,
            wings: 0,
            perspace: 0x3f19_999a,
            height: 0x3f00_0000,
            alignment: 0x32,
            use_backup_head: 0,
            duplicating_head: 0xff,
            ground_tilt: 0,
            creature,
            head_dirty: 0,
            tail_dirty: 0,
            wings_dirty: 0,
            field_4c: 0,
            alignment_dirty: 0,
            field_54: 0,
            drive: [0; 4],
            paused_by_combat: 0,
        }
    }

    pub fn construct(&mut self, creature: u32) {
        let drive = self.drive;
        *self = Appearance { drive, ..Appearance::new(creature) };
    }

    /// The fields from the block's bytes.
    pub fn from_bytes(b: &[u8; SIZE]) -> Appearance {
        let mut parts = [0u16; 6];
        for (i, p) in parts.iter_mut().enumerate() {
            *p = u16_at(b, 2 + 2 * i);
        }
        Appearance {
            body_variation: b[0],
            texture_variation: b[1],
            armour_parts: parts,
            head_item: u32_at(b, 0x10),
            armour: u32_at(b, 0x14),
            appearance: u16_at(b, 0x18),
            head: b[0x1a],
            gender: b[0x1b],
            phenotype: b[0x1c],
            colours: [b[0x1d], b[0x1e], b[0x1f], b[0x20]],
            tail: b[0x21],
            wings: b[0x22],
            perspace: u32_at(b, 0x24),
            height: u32_at(b, 0x28),
            alignment: u16_at(b, 0x2c) as i16,
            use_backup_head: u32_at(b, 0x30),
            duplicating_head: b[0x34],
            ground_tilt: u32_at(b, 0x38) as i32,
            creature: u32_at(b, 0x3c),
            head_dirty: u32_at(b, 0x40),
            tail_dirty: u32_at(b, 0x44),
            wings_dirty: u32_at(b, 0x48),
            field_4c: u32_at(b, 0x4c),
            alignment_dirty: u32_at(b, 0x50),
            field_54: u32_at(b, 0x54),
            drive: [u32_at(b, 0x58), u32_at(b, 0x5c), u32_at(b, 0x60), u32_at(b, 0x64)],
            paused_by_combat: u32_at(b, 0x68),
        }
    }

    /// Writes the fields over `b` (the padding bytes are left as they are).
    pub fn write_to(&self, b: &mut [u8; SIZE]) {
        let put16 = |b: &mut [u8; SIZE], at: usize, v: u16| b[at..at + 2].copy_from_slice(&v.to_le_bytes());
        let put32 = |b: &mut [u8; SIZE], at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        b[0] = self.body_variation;
        b[1] = self.texture_variation;
        for (i, &p) in self.armour_parts.iter().enumerate() {
            put16(b, 2 + 2 * i, p);
        }
        put32(b, 0x10, self.head_item);
        put32(b, 0x14, self.armour);
        put16(b, 0x18, self.appearance);
        b[0x1a] = self.head;
        b[0x1b] = self.gender;
        b[0x1c] = self.phenotype;
        b[0x1d..0x21].copy_from_slice(&self.colours);
        b[0x21] = self.tail;
        b[0x22] = self.wings;
        put32(b, 0x24, self.perspace);
        put32(b, 0x28, self.height);
        put16(b, 0x2c, self.alignment as u16);
        put32(b, 0x30, self.use_backup_head);
        b[0x34] = self.duplicating_head;
        put32(b, 0x38, self.ground_tilt as u32);
        put32(b, 0x3c, self.creature);
        put32(b, 0x40, self.head_dirty);
        put32(b, 0x44, self.tail_dirty);
        put32(b, 0x48, self.wings_dirty);
        put32(b, 0x4c, self.field_4c);
        put32(b, 0x50, self.alignment_dirty);
        put32(b, 0x54, self.field_54);
        for (i, &d) in self.drive.iter().enumerate() {
            put32(b, 0x58 + 4 * i, d);
        }
        put32(b, 0x68, self.paused_by_combat);
    }

    fn copy_head_of(&mut self, new: &Appearance) {
        let creature = self.creature;
        self.body_variation = new.body_variation;
        self.texture_variation = new.texture_variation;
        self.armour_parts = new.armour_parts;
        self.head_item = new.head_item;
        self.armour = new.armour;
        self.appearance = new.appearance;
        self.head = new.head;
        self.gender = new.gender;
        self.phenotype = new.phenotype;
        self.colours = new.colours;
        self.tail = new.tail;
        self.wings = new.wings;
        self.perspace = new.perspace;
        self.height = new.height;
        self.alignment = new.alignment;
        self.use_backup_head = new.use_backup_head;
        self.duplicating_head = new.duplicating_head;
        self.ground_tilt = new.ground_tilt;
        // is the 16th dword: not copied.
        self.creature = creature;
    }
}

#[derive(Clone, Copy, Default)]
pub struct Tables<'a> {
    pub appearance: Option<&'a C2da>,
    pub gender: Option<&'a C2da>,
    pub heads: Option<&'a C2da>,
    pub portraits: Option<&'a C2da>,
}

/// C2DA::GetCExoStringEntry: the text the out
/// string is set to and whether the cell was found. A missing table reads as nothing found.
fn string(t: Option<&C2da>, row: i32, column: &[u8]) -> (Vec<u8>, bool) {
    t.map_or((Vec::new(), false), |t| t.string_entry(row, column))
}

/// C2DA::GetINTEntry: the value written (None: the out int is left as it was).
fn int(t: Option<&C2da>, row: i32, column: &[u8]) -> Option<i32> {
    t.and_then(|t| t.int_entry(row, column).0)
}

/// C2DA::GetFLOATEntry: the value written and whether found.
fn float(t: Option<&C2da>, row: i32, column: &[u8]) -> (f32, bool) {
    t.map_or((0.0, false), |t| t.float_entry(row, column))
}

/// Everything the engine asks outside the block, in the order it asks. Handles (Gobs, items, nodes, the
/// server creature) are the game's pointers: 0 is none.
pub trait Host {
    /// CSWCCreature::UnloadMonkVisuals.
    fn unload_monk_visuals(&mut self);
    fn unload_model(&mut self, part: u8);
    fn load_model(&mut self, model: &ResRef, part: u8, kind: u8) -> bool;
    fn model(&mut self, part: u8, flag: u8) -> u32;
    /// The creature's dispatch table : CSWCObject::SetEnvMap(part, on, flag, map).
    fn set_env_map(&mut self, part: u8, on: u8, flag: u8, map: &ResRef);
    fn clear_queued_animation_callback(&mut self) -> u32;
    fn set_queued_animation_callback(&mut self);
    fn request_model(&mut self, model: &ResRef, texture: &ResRef, kind: u8);
    /// CSWCObject::ReplaceTexture(part, old, new, flag).
    fn replace_texture(&mut self, part: u8, old: &ResRef, new: &ResRef, flag: u32);
    /// CSWCObject::ReplaceTexture(old, new, flag): on every part.
    fn replace_texture_all(&mut self, old: &ResRef, new: &ResRef, flag: u32);
    fn restore_texture(&mut self, part: u8);
    /// CSWCCreature::SetCreatureType.
    fn set_creature_type(&mut self, kind: u32);
    /// CSWCCreature::UpdateWeaponClass.
    fn update_weapon_class(&mut self);
    /// SwitchWeaponEvent(0, event, creature).
    fn switch_weapon_event(&mut self, event: &[u8]);
    /// CSWCCreature::GetServerCreature.
    fn server_creature(&mut self) -> u32;
    /// The server object's tag.
    fn server_tag(&mut self, server: u32) -> Option<Vec<u8>>;
    /// on the server creature: the server's appearance change.
    fn server_set_appearance(&mut self, server: u32, appearance: u32, a: u32, b: u32, c: u32);
    /// on the server creature: its movement factor (+0.1 with
    /// feat 0xc3, clamped to 0.125..1.5).
    fn server_movement_factor(&mut self, server: u32, with_feats: u32) -> f32;
    /// CSWCCreature::GetEquippedItemID(slot).
    fn equipped_item(&mut self, slot: u32) -> u32;
    /// GetProperty0x68: the creature's anim base (a field read).
    fn anim_base(&mut self) -> u32;
    fn anim_base_set_items_checked(&mut self, base: u32, on: u32);
    fn anim_base_set_head_item(&mut self, base: u32, item: u32);
    fn position(&mut self) -> [u32; 3];
    /// CClientExoApp::GetItemByGameObjectID.
    fn item(&mut self, id: u32) -> u32;
    /// The item's CSWCObject dispatch table : GetModel(part, flag).
    fn item_model(&mut self, item: u32, part: u8, flag: u8) -> u32;
    /// The item's (a field read): it is attached to a scene.
    fn item_in_scene(&mut self, item: u32) -> u32;
    /// The item's CSWCObject dispatch table : AttachToScene(scene).
    fn item_attach_to_scene(&mut self, item: u32, scene: u32);
    /// CClientExoApp::GetPlayerCreature == the creature.
    fn is_the_player_creature(&mut self) -> bool;
    /// CClientExoApp::IsPlayerCreature(creature).
    fn is_player_creature(&mut self) -> bool;
    /// g_pAppManager +8 (a field read): a server runs in this process.
    fn has_server(&mut self) -> bool;
    /// CClientExoApp::GetPausedByCombat.
    fn paused_by_combat(&mut self) -> u32;
    /// CExoResMan::Exists(name, type, 0).
    fn exists(&mut self, name: &ResRef, restype: u16) -> bool;
    /// CClientExoApp::GetClientOptions' (SetPortraitId: 0 reads LowGore first).
    fn options_gore(&mut self) -> u8;
    /// Gob dispatch table : attach to `parent` at the node `hook` (None: a
    /// NULL name), `mode`.
    fn gob_attach(&mut self, gob: u32, parent: u32, hook: Option<&[u8]>, mode: u32);
    fn gob_set_scene(&mut self, gob: u32, scene: u32);
    fn gob_set_behavior(&mut self, gob: u32, behavior: u32);
    fn gob_set_position(&mut self, gob: u32, at: [u32; 3]);
    fn gob_set_down_sampling(&mut self, gob: u32, on: u8);
    fn gob_set_scale(&mut self, gob: u32, scale: f32, relative: u8);
    fn gob_play_animation(&mut self, gob: u32, name: &[u8], speed: f32, flags: u32, start: f32);
    fn gob_find_node(&mut self, gob: u32, name: &[u8]) -> u32;
    /// A node's dispatch table : the part it belongs to.
    fn node_part(&mut self, node: u32) -> u32;
    /// Gob dispatch table : the node's world position and orientation, written
    /// into `at`/`orientation` when the node is found.
    fn gob_node_world(&mut self, gob: u32, name: &[u8], at: &mut [f32; 3], orientation: &mut [f32; 4]) -> u32;
    fn gob_node_local(&mut self, gob: u32, name: &[u8], at: &mut [f32; 3], orientation: &mut [f32; 4]) -> u32;
    fn gob_begin_external(&mut self, gob: u32);
    /// CAurObject::AnimateExternal(dt) on the Gob.
    fn gob_animate_external(&mut self, gob: u32, dt: f32);
    fn gob_end_external(&mut self, gob: u32);
}

/// "DEFAULT", the env map SetEnvMap is given to turn it off.
fn default_map() -> ResRef {
    ResRef::from_c(b"DEFAULT")
}

/// CExoString::operator+ text concatenation helper.
fn cat(a: &[u8], b: &[u8]) -> Vec<u8> {
    let mut v = c_str(a).to_vec();
    v.extend_from_slice(c_str(b));
    v
}

/// The head row of `a` (CreateHead's and SetAppearanceAlignment's): DuplicatingHead when it isn't
/// 0xff (and the head marked to rebuild: `dirty` is the block to mark), else BACKUPHEAD when
/// UseBackupHead, else NORMALHEAD. `previous` is the out int when the read writes nothing.
fn head_row(t: &Tables, a: &Appearance, dirty: &mut u32, previous: u32) -> u32 {
    if a.duplicating_head != 0xff {
        *dirty = 1;
        a.duplicating_head as u32
    } else if a.use_backup_head != 0 {
        int(t.appearance, a.appearance as i32, b"BACKUPHEAD").map_or(previous, |v| v as u32)
    } else {
        int(t.appearance, a.appearance as i32, b"NORMALHEAD").map_or(previous, |v| v as u32)
    }
}

/// The "P" head names of a non-B creature: the model
/// "P" + GENDER + RACE + "%i" of the phenotype + "_HEAD" + "%03u" of Appearance_Head, and the texture
/// "P" + GENDER + RACE + "0_HEAD" + the same number.
fn player_head_names(t: &Tables, a: &Appearance) -> (ResRef, ResRef) {
    let gender_row = (a.gender == 1) as i32;
    let (gender, _) = string(t.gender, gender_row, b"GENDER");
    let mut model = cat(b"P", &gender);
    let (race, _) = string(t.appearance, a.appearance as i32, b"RACE");
    model = cat(&model, &race);
    let mut texture = model.clone();
    model = cat(&model, format!("{}", a.phenotype as i32).as_bytes());
    model = cat(&model, b"_HEAD");
    texture = cat(&texture, b"0_HEAD");
    let number = format!("{:03}", a.head as u32);
    model = cat(&model, number.as_bytes());
    texture = cat(&texture, number.as_bytes());
    (ResRef::from_exo(&model), ResRef::from_exo(&texture))
}

/// The texture is a TGA or a TPC.
fn texture_exists(host: &mut impl Host, name: &ResRef) -> bool {
    host.exists(name, restype::TGA) || host.exists(name, restype::TPC)
}

/// CSWCCreatureAppearance::GetBTypeModelAndTextureResRef of `a`: the body letter
/// 'A' + clamp(BodyVariation, 1, 14) - 1 when an armour is worn, else 'A'; the model is
/// appearance.2da's Model<letter> ("" when not found); the texture TEX<letter> + "%02d" of the
/// TextureVar (0 as 1), or TEX<letter> + "01" when neither a TGA nor a TPC of that exists, "" when
/// the cell isn't found. `want_model`/`want_texture` are the game's non-null out pointers.
pub fn get_b_type_model_and_texture_resref(
    t: &Tables,
    host: &mut impl Host,
    a: &Appearance,
    want_model: bool,
    want_texture: bool,
) -> (Option<ResRef>, Option<ResRef>) {
    let variation = a.body_variation.clamp(1, 14);
    let texture_variation = a.texture_variation.max(1) as i32;
    let mut model_column = *b"ModelA";
    let mut texture_column = *b"TEXA";
    if a.armour != 0 {
        let letter = variation + 0x40;
        model_column[5] = letter;
        texture_column[3] = letter;
    }
    let model = want_model.then(|| {
        let (cell, found) = string(t.appearance, a.appearance as i32, &model_column);
        ResRef::from_exo(if found { &cell } else { b"" })
    });
    let texture = want_texture.then(|| {
        let (cell, found) = string(t.appearance, a.appearance as i32, &texture_column);
        if !found {
            return ResRef::default();
        }
        // CExoString::Format("%s%02d", cell, TextureVar), then "%s%02d" with 1.
        let name = ResRef::from_exo(&cat(&cell, format!("{texture_variation:02}").as_bytes()));
        if !host.exists(&name, restype::TGA) && !host.exists(&name, restype::TPC) {
            return ResRef::from_exo(&cat(&cell, b"01"));
        }
        name
    });
    (model, texture)
}

/// CSWCCreatureAppearance::CreateHead(kind, new).
pub fn create_head(a: &mut Appearance, t: &Tables, host: &mut impl Host, kind: u8, new: &Appearance) -> u32 {
    if new.head == 0 && new.head_item == OBJECT_INVALID {
        host.unload_monk_visuals();
        host.unload_model(part::HEAD);
        a.head_item = new.head_item;
        a.head = new.head;
        return 1;
    }
    let (env, _) = string(t.appearance, new.appearance as i32, b"ENVMAP");
    let mut env_map = ResRef::default();
    let has_env = !c_str(&env).is_empty();
    if has_env {
        env_map = ResRef::from_exo(&env);
    }
    let mut alt = false;
    let (model, texture);
    if kind == anim_type::B {
        let row = head_row(t, new, &mut a.head_dirty, 0);
        let (head, _) = string(t.heads, row as i32, b"HEAD");
        if c_str(&head).is_empty() {
            return 0;
        }
        model = ResRef::from_exo(&head);
        let (alt_texture, _) = string(t.heads, row as i32, b"ALTTEXTURE");
        if c_str(&alt_texture).is_empty() {
            texture = ResRef::from_exo(&head);
        } else {
            texture = ResRef::from_exo(&alt_texture);
            alt = true;
        }
    } else {
        (model, texture) = player_head_names(t, new);
    }
    // (A 0x14-byte table of the colours and the armour's parts is filled here and never read.)
    let unchanged = a.head_dirty == 0
        && a.appearance == new.appearance
        && a.gender == new.gender
        && a.head == new.head
        && a.head_item == new.head_item
        && a.duplicating_head == new.duplicating_head
        && a.use_backup_head == new.use_backup_head;
    if unchanged {
        if alt && texture_exists(host, &texture) {
            host.replace_texture(part::HEAD, &ResRef::default(), &texture, 1);
        }
        if has_env {
            host.set_env_map(part::HEAD, 1, 1, &env_map);
        } else {
            host.set_env_map(part::HEAD, 0, 1, &default_map());
        }
        return 1;
    }
    host.unload_monk_visuals();
    host.unload_model(part::HEAD);
    a.head = new.head;
    a.duplicating_head = new.duplicating_head;
    a.use_backup_head = new.use_backup_head;
    if !host.load_model(&model, part::HEAD, kind) {
        return 0;
    }
    if kind == 1 || kind == anim_type::B {
        if a.head_dirty != 0 || a.head_item != new.head_item {
            let old = host.item(a.head_item);
            if old != 0 {
                let gob = host.item_model(old, part::BODY, 1);
                if gob != 0 {
                    host.gob_attach(gob, 0, None, 0);
                    host.gob_set_scale(gob, 1.0, 1);
                    host.gob_set_down_sampling(gob, 1);
                }
                if host.item_in_scene(old) != 0 {
                    host.item_attach_to_scene(old, 0);
                }
            }
            if new.head_item != OBJECT_INVALID {
                let item = host.item(new.head_item);
                if item == 0 {
                    return 0;
                }
                let head = host.model(part::HEAD, 1);
                let gob = host.item_model(item, part::BODY, 1);
                if gob != 0 {
                    host.gob_attach(gob, head, Some(b"GoggleHook"), 0);
                    host.gob_play_animation(gob, b"default", 1.0, 0, 0.0);
                }
            }
        }
        let base = host.anim_base();
        host.anim_base_set_head_item(base, new.head_item);
    }
    a.head_item = new.head_item;
    if alt && texture_exists(host, &texture) {
        host.replace_texture(part::HEAD, &ResRef::default(), &texture, 1);
    }
    if host.is_the_player_creature() {
        let head = host.model(part::HEAD, 1);
        host.gob_set_down_sampling(head, 0);
    }
    if has_env {
        host.set_env_map(part::HEAD, 1, 1, &env_map);
    } else {
        host.set_env_map(part::HEAD, 0, 1, &default_map());
    }
    a.alignment_dirty = 1;
    a.head_dirty = 0;
    a.paused_by_combat = host.paused_by_combat();
    1
}

/// CSWCCreatureAppearance::CreateSimple(kind, new): an S, F or L appearance's one model.
pub fn create_simple(a: &mut Appearance, t: &Tables, host: &mut impl Host, kind: u8, new: &Appearance) -> u32 {
    let row = new.appearance as i32;
    let (race, _) = string(t.appearance, row, b"RACE");
    let (env, _) = string(t.appearance, row, b"ENVMAP");
    let mut env_map = ResRef::default();
    let has_env = !c_str(&env).is_empty();
    if has_env {
        env_map = ResRef::from_exo(&env);
    }
    let model = ResRef::from_exo(&race);
    if a.appearance == new.appearance {
        return 1;
    }
    for hand in [part::LEFT_ITEM, part::RIGHT_ITEM] {
        let gob = host.model(hand, 1);
        if gob != 0 {
            host.gob_set_scene(gob, 0);
            host.gob_attach(gob, 0, None, 0);
        }
    }
    host.unload_monk_visuals();
    let queued = host.clear_queued_animation_callback();
    host.unload_model(part::BODY);
    if !host.load_model(&model, part::BODY, kind) {
        return 0;
    }
    if queued != 0 {
        host.set_queued_animation_callback();
    }
    if has_env {
        host.set_env_map(part::BODY, 1, 1, &env_map);
    } else {
        host.set_env_map(part::BODY, 0, 1, &default_map());
    }
    if host.is_the_player_creature() {
        let body = host.model(part::BODY, 1);
        host.gob_set_down_sampling(body, 0);
    }
    a.copy_head_of(new);
    a.head_dirty = 1;
    a.tail_dirty = 1;
    a.wings_dirty = 1;
    let (model_type, _) = string(t.appearance, row, b"MODELTYPE");
    let anim = get_anim_type(&model_type);
    if (anim == anim_type::FULL || anim == anim_type::B) && !has(&model_type, b'L') {
        let base = host.anim_base();
        if base != 0 {
            host.anim_base_set_items_checked(base, 0);
        }
        host.set_creature_type(1);
    } else {
        let base = host.anim_base();
        if base != 0 {
            host.anim_base_set_items_checked(base, 1);
        }
        host.set_creature_type(2);
    }
    if anim != anim_type::B {
        let (race_texture, found) = string(t.appearance, row, b"RaceTex");
        if found {
            let name = ResRef::from_exo(&race_texture);
            if texture_exists(host, &name) {
                host.replace_texture_all(&ResRef::default(), &ResRef::from_exo(&race_texture), 1);
            }
        }
    }
    host.update_weapon_class();
    host.switch_weapon_event(b"AppearanceForceUpdate");
    a.paused_by_combat = host.paused_by_combat();
    1
}

/// CSWCCreatureAppearance::CreateBTypeBody(kind, new): a B appearance's body.
pub fn create_b_type_body(a: &mut Appearance, t: &Tables, host: &mut impl Host, kind: u8, new: &Appearance) -> u32 {
    let row = new.appearance as i32;
    let _race = string(t.appearance, row, b"RACE");
    let (env, _) = string(t.appearance, row, b"ENVMAP");
    let mut env_map = ResRef::default();
    let has_env = !c_str(&env).is_empty();
    if has_env {
        env_map = ResRef::from_exo(&env);
    }
    let (model, texture) = get_b_type_model_and_texture_resref(t, host, new, true, true);
    let (model, texture) = (model.unwrap_or_default(), texture.unwrap_or_default());
    if a.appearance == new.appearance
        && a.armour == new.armour
        && a.body_variation == new.body_variation
        && a.texture_variation == new.texture_variation
        && a.gender == new.gender
    {
        return 1;
    }
    a.body_variation = new.body_variation;
    a.texture_variation = new.texture_variation;
    a.appearance = new.appearance;
    a.armour = new.armour;
    a.gender = new.gender;
    let head = host.model(part::HEAD, 1);
    if head != 0 {
        host.gob_set_behavior(head, 0);
    }
    let queued = host.clear_queued_animation_callback();
    host.unload_model(part::BODY);
    if !host.load_model(&model, part::BODY, kind) {
        // sprintf of "CSWCCreatureAppearance::CreateBTypeBody: Failed to load model '%s'." into a
        // buffer nothing reads.
        return 0;
    }
    let body = host.model(part::BODY, 1);
    if body != 0 {
        let at = host.position();
        host.gob_set_position(body, at);
    }
    if queued != 0 {
        host.set_queued_animation_callback();
    }
    if has_env {
        host.set_env_map(part::BODY, 1, 1, &env_map);
    } else {
        host.set_env_map(part::BODY, 0, 1, &default_map());
    }
    if !host.has_server() || host.is_player_creature() {
        let body = host.model(part::BODY, 1);
        host.gob_set_down_sampling(body, 0);
    }
    if !texture.is_empty() {
        host.replace_texture(part::BODY, &ResRef::default(), &texture, 1);
    }
    a.appearance = new.appearance;
    a.head_dirty = 1;
    a.tail_dirty = 1;
    a.wings_dirty = 1;
    host.switch_weapon_event(b"AppearanceForceUpdate");
    if head != 0 {
        let body = host.model(part::BODY, 1);
        host.gob_attach(head, body, Some(b"HeadHook"), 0);
    }
    a.alignment_dirty = 1;
    a.paused_by_combat = host.paused_by_combat();
    1
}

/// : the body. The drive columns, the server's movement factor on DriveMaxSpeed
/// PERSPACE, CreateSimple or CreateBTypeBody by MODELTYPE's anim type, HEIGHT, GROUNDTILT, then the
/// creature type and UpdateWeaponClass.
pub fn create_body(a: &mut Appearance, t: &Tables, host: &mut impl Host, new: &Appearance) -> u32 {
    let row = new.appearance as i32;
    for (i, column) in [&b"DRIVEACCl"[..], b"DriveMaxSpeed", b"DriveAnimWalk", b"DriveAnimRun_PC"].iter().enumerate() {
        a.drive[i] = float(t.appearance, row, column).0.to_bits();
    }
    for (i, default) in [25.0f32, 6.0, 2.0, 4.0].iter().enumerate() {
        if f32::from_bits(a.drive[i]) == 0.0 {
            a.drive[i] = default.to_bits();
        }
    }
    let server = host.server_creature();
    if server != 0 {
        let factor = host.server_movement_factor(server, 1);
        a.drive[1] = (f32::from_bits(a.drive[1]) * factor).to_bits();
    }
    a.perspace = float(t.appearance, row, b"PERSPACE").0.to_bits();
    let (model_type, _) = string(t.appearance, row, b"MODELTYPE");
    let anim = get_anim_type(&model_type);
    let made = match anim {
        anim_type::FULL | anim_type::SIMPLE => create_simple(a, t, host, anim, new),
        anim_type::B => create_b_type_body(a, t, host, anim, new),
        _ => 0,
    };
    a.height = float(t.appearance, row, b"HEIGHT").0.to_bits();
    if let Some(v) = int(t.appearance, row, b"GROUNDTILT") {
        a.ground_tilt = v;
    }
    if made == 0 {
        return 0;
    }
    let humanoid = (anim == anim_type::FULL || anim == anim_type::B) && !has(&model_type, b'L');
    let base = host.anim_base();
    if humanoid {
        if base != 0 {
            host.anim_base_set_items_checked(base, 0);
        }
        host.set_creature_type(1);
    } else {
        if base != 0 {
            host.anim_base_set_items_checked(base, 1);
        }
        host.set_creature_type(2);
    }
    host.update_weapon_class();
    made
}

/// : the head: CreateHead for a B appearance, else Appearance_Head copied and the
/// head part unloaded.
pub fn update_head(a: &mut Appearance, t: &Tables, host: &mut impl Host, new: &Appearance) -> u32 {
    let (model_type, _) = string(t.appearance, new.appearance as i32, b"MODELTYPE");
    let anim = get_anim_type(&model_type);
    if anim != anim_type::B {
        a.head = new.head;
        host.unload_model(part::HEAD);
        return 1;
    }
    create_head(a, t, host, anim, new)
}

/// and : the tail ('T' in MODELTYPE) and the wings ('W'). Without
/// the letter the byte is copied and the part unloaded; with it the engine calls, which only
/// returns 1.
pub fn update_tail_or_wings(a: &mut Appearance, t: &Tables, host: &mut impl Host, new: &Appearance, wings: bool) -> u32 {
    let (model_type, _) = string(t.appearance, new.appearance as i32, b"MODELTYPE");
    let _anim = get_anim_type(&model_type);
    if !has(&model_type, if wings { b'W' } else { b'T' }) {
        if wings {
            a.wings = new.wings;
            host.unload_model(part::WINGS);
        } else {
            a.tail = new.tail;
            host.unload_model(part::TAIL);
        }
        return 1;
    }
    1
}

/// CSWCCreatureAppearance::SetAppearanceAlignment(alignment): the alignment's head and body
/// textures. The Handmaiden (tag "handmaiden" with an armour) changes appearance instead: 0x29d at 40
/// or less and 0x1c6 above in her BodyVariation 2 robe, 0x27e otherwise.
pub fn set_appearance_alignment(a: &mut Appearance, t: &Tables, host: &mut impl Host, alignment: i16) {
    if a.alignment_dirty == 0 && a.alignment == alignment {
        return;
    }
    a.alignment = alignment;
    if a.creature != 0 {
        let server = host.server_creature();
        if server != 0 {
            let handmaiden = host.server_tag(server).is_some_and(|tag| c_str(&tag).eq_ignore_ascii_case(b"handmaiden"));
            if handmaiden && a.armour != 0 {
                if a.body_variation == 2 {
                    if alignment <= 0x28 {
                        if a.appearance != 0x29d {
                            host.server_set_appearance(server, 0x29d, 0, 0, 1);
                        }
                    } else if a.appearance != 0x1c6 {
                        host.server_set_appearance(server, 0x1c6, 0, 0, 1);
                    }
                    return;
                }
                if a.appearance != 0x27e {
                    host.server_set_appearance(server, 0x27e, 0, 0, 1);
                }
            }
        }
    }
    if a.creature == 0 || host.model(part::HEAD, 0) == 0 {
        return;
    }
    if t.appearance.is_none() {
        return;
    }
    a.alignment_dirty = 0;
    let mut head_dirty = a.head_dirty;
    let row = head_row(t, a, &mut head_dirty, 0);
    a.head_dirty = head_dirty;
    let head_column: Option<&[u8]> = match alignment {
        ..=10 => Some(b"HEADTEXVVVE"),
        11..=20 => Some(b"HEADTEXVVE"),
        21..=30 => Some(b"HEADTEXVE"),
        31..=40 => Some(b"HEADTEXE"),
        _ => None,
    };
    let (head_texture, head_found) = head_column.map_or((Vec::new(), false), |column| string(t.heads, row as i32, column));
    // The body's evil texture: TEXAEVIL without an armour, else TEXBEVIL, TEXIEVIL, TEXLEVIL or
    // TEXMEVIL for BodyVariation 2, 9, 12 and 14, all at 40 or less.
    let evil = alignment <= 0x28;
    let body_column: Option<&[u8]> = if a.armour == 0 {
        evil.then_some(b"TEXAEVIL")
    } else {
        match a.body_variation {
            2 => evil.then_some(b"TEXBEVIL"),
            9 => evil.then_some(b"TEXIEVIL"),
            12 => evil.then_some(b"TEXLEVIL"),
            14 => evil.then_some(b"TEXMEVIL"),
            _ => None,
        }
    };
    let (body_texture, body_found) = body_column.map_or((Vec::new(), false), |column| string(t.appearance, a.appearance as i32, column));
    if head_found {
        if texture_exists(host, &ResRef::from_exo(&head_texture)) {
            host.replace_texture(part::HEAD, &ResRef::default(), &ResRef::from_exo(&head_texture), 1);
        }
    } else {
        let (alt, _) = string(t.heads, row as i32, b"ALTTEXTURE");
        if c_str(&alt).is_empty() {
            host.restore_texture(part::HEAD);
        } else {
            host.replace_texture(part::HEAD, &ResRef::default(), &ResRef::from_exo(&alt), 1);
        }
    }
    if body_found {
        // sprintf("%s01") into a 32-byte buffer, then assigned back to the string.
        let body_texture = cat(&body_texture, b"01");
        let name = ResRef::from_exo(&body_texture);
        if texture_exists(host, &name) {
            host.replace_texture(part::BODY, &ResRef::default(), &name, 1);
        }
    } else {
        let (_, texture) = get_b_type_model_and_texture_resref(t, host, a, false, true);
        let texture = texture.unwrap_or_default();
        if !texture.is_empty() {
            host.replace_texture(part::BODY, &ResRef::default(), &texture, 1);
        }
        if !host.has_server() || host.is_player_creature() {
            let body = host.model(part::BODY, 1);
            host.gob_set_down_sampling(body, 0);
        }
    }
}

/// : with GetPausedByCombat set at the last change, every part's Gob (body, head, the head
/// item, the right and left hands' items) is posed once:, AnimateExternal(1),.
pub fn pose_parts(a: &Appearance, host: &mut impl Host) {
    if a.paused_by_combat == 0 {
        return;
    }
    let body = host.model(part::BODY, 1);
    if body != 0 {
        pose_one(host, body);
    }
    let head = host.model(part::HEAD, 1);
    if head != 0 {
        pose_one(host, head);
        let item = host.item(a.head_item);
        if item != 0 {
            let gob = host.item_model(item, part::BODY, 1);
            if gob != 0 {
                pose_one(host, gob);
            }
        }
    }
    for slot in [0x10, 0x20] {
        let id = host.equipped_item(slot);
        let item = host.item(id);
        if item != 0 {
            let gob = host.item_model(item, part::BODY, 1);
            if gob != 0 {
                pose_one(host, gob);
            }
        }
    }
}

fn pose_one(host: &mut impl Host, gob: u32) {
    host.gob_begin_external(gob);
    host.gob_animate_external(gob, 1.0);
    host.gob_end_external(gob);
}

/// : the first letter of gender.2da's GENDER at the block's gender (0 when empty).
pub fn gender_letter(a: &Appearance, t: &Tables) -> u8 {
    let (text, _) = string(t.gender, a.gender as i32, b"GENDER");
    c_str(&text).first().copied().unwrap_or(0)
}

/// : the body's model request (the area-not-ready path): for F, L and
/// S appearances, for B ones.
pub fn request_body(a: &Appearance, t: &Tables, host: &mut impl Host, new: &Appearance) -> u32 {
    let (model_type, _) = string(t.appearance, new.appearance as i32, b"MODELTYPE");
    match get_anim_type(&model_type) {
        anim_type::FULL | anim_type::SIMPLE => request_simple(a, t, host, new),
        anim_type::B => request_b_body(a, t, host, new),
        _ => 0,
    }
}

/// : RequestModel(RACE, "", the anim type).
pub fn request_simple(_a: &Appearance, t: &Tables, host: &mut impl Host, new: &Appearance) -> u32 {
    let row = new.appearance as i32;
    let (race, _) = string(t.appearance, row, b"RACE");
    let (model_type, _) = string(t.appearance, row, b"MODELTYPE");
    let anim = get_anim_type(&model_type);
    host.request_model(&ResRef::from_exo(&race), &ResRef::default(), anim);
    1
}

/// : RequestModel(GetBTypeModelAndTextureResRef's model, "", 3).
pub fn request_b_body(_a: &Appearance, t: &Tables, host: &mut impl Host, new: &Appearance) -> u32 {
    let (model, _) = get_b_type_model_and_texture_resref(t, host, new, true, false);
    host.request_model(&model.unwrap_or_default(), &ResRef::default(), anim_type::B);
    1
}

/// : the head's model request: for a B appearance with Appearance_Head set (or a head
/// item) and no head item, RequestModel of the "P" head names.
pub fn request_head(_a: &Appearance, t: &Tables, host: &mut impl Host, new: &Appearance) -> u32 {
    let row = new.appearance as i32;
    let (model_type, _) = string(t.appearance, row, b"MODELTYPE");
    if get_anim_type(&model_type) != anim_type::B {
        return 1;
    }
    if new.head == 0 && new.head_item == OBJECT_INVALID {
        return 1;
    }
    if new.head_item != OBJECT_INVALID {
        return 1;
    }
    let (model, texture) = player_head_names(t, new);
    let (model_type, _) = string(t.appearance, row, b"MODELTYPE");
    let anim = get_anim_type(&model_type);
    host.request_model(&model, &texture, anim);
    1
}

/// A float as the x87 holds it after : a signaling NaN comes out quiet (the functions here return
/// their floats in return value).
pub fn x87(v: f32) -> f32 {
    if v.is_nan() { f32::from_bits(v.to_bits() | 0x0040_0000) } else { v }
}

/// GetHeight: the body's HEAD_G node's height above the creature (world z minus the
/// creature's ), HEIGHT when the node's z is 0 or the difference negative, 0 without a body.
pub fn get_height(a: &Appearance, host: &mut impl Host) -> f32 {
    let mut at = [0f32; 3];
    let mut orientation = [1.0f32, 0.0, 0.0, 0.0];
    let body = host.model(part::BODY, 1);
    if body == 0 {
        return 0.0;
    }
    host.gob_node_world(body, b"HEAD_G", &mut at, &mut orientation);
    if at[2] == 0.0 {
        return x87(f32::from_bits(a.height));
    }
    // fld; fsub; fstp dword: the x87 at double precision, then the float store.
    let z = f32::from_bits(host.position()[2]);
    let d = x87((x87(at[2]) as f64 - x87(z) as f64) as f32);
    if d < 0.0 { x87(f32::from_bits(a.height)) } else { d }
}

/// GetCameraFollowPart: the part of the body's CAMERAHOOK node, else the body.
pub fn get_camera_follow_part(host: &mut impl Host) -> u32 {
    let body = host.model(part::BODY, 1);
    let node = host.gob_find_node(body, b"CAMERAHOOK");
    if node != 0 { host.node_part(node) } else { body }
}

/// GetFollowingBody: the body has a CAMERAHOOK node.
pub fn get_following_body(host: &mut impl Host) -> bool {
    let body = host.model(part::BODY, 1);
    host.gob_find_node(body, b"CAMERAHOOK") != 0
}

/// GetHeadHeightOffset: the body's CAMERAHOOK node's local z, GetHeight without the node
/// 0 without a body.
pub fn get_head_height_offset(a: &Appearance, host: &mut impl Host) -> f32 {
    let body = host.model(part::BODY, 1);
    if body == 0 {
        return 0.0;
    }
    if host.gob_find_node(body, b"CAMERAHOOK") == 0 {
        return get_height(a, host);
    }
    let mut at = [0f32; 3];
    let mut orientation = [1.0f32, 0.0, 0.0, 0.0];
    host.gob_node_local(body, b"CAMERAHOOK", &mut at, &mut orientation);
    x87(at[2])
}

/// : appearance.2da's CameraHeightOffset, 0 when not found.
pub fn camera_height_offset(a: &Appearance, t: &Tables) -> f32 {
    let (v, found) = float(t.appearance, a.appearance as i32, b"CameraHeightOffset");
    if found { x87(v) } else { 0.0 }
}

const RUN_SCALE: f64 = 0.37f32 as f64;

/// : RUNDIST * 1000.0 * RUN_SCALE, each product stored as a float (the x87 at double
/// precision: a double product, then the float store).
pub fn run_rate(a: &Appearance, t: &Tables) -> f32 {
    let (v, _) = float(t.appearance, a.appearance as i32, b"RUNDIST");
    let v = x87((x87(v) as f64 * 1000.0) as f32);
    x87((v as f64 * RUN_SCALE) as f32)
}

/// CSWPortrait::CSWPortrait: CResRef::CResRef on its one field (the 16 bytes zeroed), then
/// `operator=("")`: an empty portrait whatever the block held.
pub fn construct_portrait() -> ResRef {
    ResRef::default()
}

/// CSWPortrait::SetPortraitId(id) into `portrait`: portraits.2da's LowGore (the gore option
/// 0) else BaseResRef, "" when neither is found; ids 0xfffe and up are refused.
pub fn set_portrait_id(portrait: &mut ResRef, t: &Tables, host: &mut impl Host, id: u16) -> u32 {
    if id >= 0xfffe {
        return 0;
    }
    let row = id as i32;
    // the engine builds `prefix + name` with a prefix that is only ever "" (KOTOR's "po_" is gone).
    let mut name = Vec::new();
    let mut found = false;
    if host.options_gore() == 0 {
        (name, found) = string(t.portraits, row, b"LowGore");
    }
    if !found {
        (name, found) = string(t.portraits, row, b"BaseResRef");
        if !found {
            name = Vec::new();
        }
    }
    *portrait = ResRef::from_exo(&cat(b"", &name));
    1
}

/// CSWPortrait::GetPortrait(size): "" for an empty portrait, else the resref with "t", "s"
/// "m", "l" or "h" appended for the sizes 1..5 (CResRef::operator+=: lowercased, 16 bytes).
pub fn get_portrait(portrait: &ResRef, size: u8) -> ResRef {
    if portrait.0[0] == 0 {
        return ResRef::default();
    }
    match size {
        1 => portrait.append(b"T"),
        2 => portrait.append(b"S"),
        3 => portrait.append(b"M"),
        4 => portrait.append(b"L"),
        5 => portrait.append(b"H"),
        _ => *portrait,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host that records the calls and answers from fixed sets.
    #[derive(Default)]
    pub struct Log {
        pub calls: Vec<String>,
        pub textures: Vec<&'static str>,
        pub gobs: std::collections::HashMap<u8, u32>,
        pub loads: bool,
        pub player: bool,
        pub server: u32,
        pub tag: Option<Vec<u8>>,
    }

    impl Host for Log {
        fn unload_monk_visuals(&mut self) {
            self.calls.push("unload_monk_visuals".into());
        }
        fn unload_model(&mut self, part: u8) {
            self.calls.push(format!("unload_model {part:#x}"));
            self.gobs.remove(&part);
        }
        fn load_model(&mut self, model: &ResRef, part: u8, kind: u8) -> bool {
            self.calls.push(format!("load_model {model:?} {part:#x} {kind}"));
            if self.loads {
                self.gobs.insert(part, 0x100 + part as u32);
            }
            self.loads
        }
        fn model(&mut self, part: u8, flag: u8) -> u32 {
            self.calls.push(format!("model {part:#x} {flag}"));
            self.gobs.get(&part).copied().unwrap_or(0)
        }
        fn set_env_map(&mut self, part: u8, on: u8, flag: u8, map: &ResRef) {
            self.calls.push(format!("set_env_map {part:#x} {on} {flag} {map:?}"));
        }
        fn clear_queued_animation_callback(&mut self) -> u32 {
            self.calls.push("clear_queued".into());
            0
        }
        fn set_queued_animation_callback(&mut self) {
            self.calls.push("set_queued".into());
        }
        fn request_model(&mut self, model: &ResRef, texture: &ResRef, kind: u8) {
            self.calls.push(format!("request_model {model:?} {texture:?} {kind}"));
        }
        fn replace_texture(&mut self, part: u8, old: &ResRef, new: &ResRef, flag: u32) {
            self.calls.push(format!("replace_texture {part:#x} {old:?} {new:?} {flag}"));
        }
        fn replace_texture_all(&mut self, old: &ResRef, new: &ResRef, flag: u32) {
            self.calls.push(format!("replace_texture_all {old:?} {new:?} {flag}"));
        }
        fn restore_texture(&mut self, part: u8) {
            self.calls.push(format!("restore_texture {part:#x}"));
        }
        fn set_creature_type(&mut self, kind: u32) {
            self.calls.push(format!("set_creature_type {kind}"));
        }
        fn update_weapon_class(&mut self) {
            self.calls.push("update_weapon_class".into());
        }
        fn switch_weapon_event(&mut self, event: &[u8]) {
            self.calls.push(format!("switch_weapon_event {}", String::from_utf8_lossy(event)));
        }
        fn server_creature(&mut self) -> u32 {
            self.calls.push("server_creature".into());
            self.server
        }
        fn server_tag(&mut self, _server: u32) -> Option<Vec<u8>> {
            self.tag.clone()
        }
        fn server_set_appearance(&mut self, _server: u32, appearance: u32, a: u32, b: u32, c: u32) {
            self.calls.push(format!("server_set_appearance {appearance:#x} {a} {b} {c}"));
        }
        fn server_movement_factor(&mut self, _server: u32, with_feats: u32) -> f32 {
            self.calls.push(format!("server_movement_factor {with_feats}"));
            0.5
        }
        fn equipped_item(&mut self, slot: u32) -> u32 {
            self.calls.push(format!("equipped_item {slot:#x}"));
            0
        }
        fn anim_base(&mut self) -> u32 {
            0x77
        }
        fn anim_base_set_items_checked(&mut self, _base: u32, on: u32) {
            self.calls.push(format!("items_checked {on}"));
        }
        fn anim_base_set_head_item(&mut self, _base: u32, item: u32) {
            self.calls.push(format!("head_item {item:#x}"));
        }
        fn position(&mut self) -> [u32; 3] {
            [0; 3]
        }
        fn item(&mut self, id: u32) -> u32 {
            self.calls.push(format!("item {id:#x}"));
            if id == OBJECT_INVALID { 0 } else { id }
        }
        fn item_model(&mut self, item: u32, part: u8, flag: u8) -> u32 {
            self.calls.push(format!("item_model {item:#x} {part:#x} {flag}"));
            item + 1
        }
        fn item_in_scene(&mut self, _item: u32) -> u32 {
            0
        }
        fn item_attach_to_scene(&mut self, item: u32, scene: u32) {
            self.calls.push(format!("item_attach_to_scene {item:#x} {scene}"));
        }
        fn is_the_player_creature(&mut self) -> bool {
            self.calls.push("get_player_creature".into());
            self.player
        }
        fn is_player_creature(&mut self) -> bool {
            self.calls.push("is_player_creature".into());
            self.player
        }
        fn has_server(&mut self) -> bool {
            true
        }
        fn paused_by_combat(&mut self) -> u32 {
            self.calls.push("paused_by_combat".into());
            0
        }
        fn exists(&mut self, name: &ResRef, restype: u16) -> bool {
            self.calls.push(format!("exists {name:?} {restype:#x}"));
            self.textures.iter().any(|t| t.as_bytes() == name.text())
        }
        fn options_gore(&mut self) -> u8 {
            0
        }
        fn gob_attach(&mut self, gob: u32, parent: u32, hook: Option<&[u8]>, mode: u32) {
            self.calls.push(format!("attach {gob:#x} {parent:#x} {:?} {mode}", hook.map(String::from_utf8_lossy)));
        }
        fn gob_set_scene(&mut self, gob: u32, scene: u32) {
            self.calls.push(format!("set_scene {gob:#x} {scene}"));
        }
        fn gob_set_behavior(&mut self, gob: u32, behavior: u32) {
            self.calls.push(format!("set_behavior {gob:#x} {behavior}"));
        }
        fn gob_set_position(&mut self, gob: u32, _at: [u32; 3]) {
            self.calls.push(format!("set_position {gob:#x}"));
        }
        fn gob_set_down_sampling(&mut self, gob: u32, on: u8) {
            self.calls.push(format!("down_sampling {gob:#x} {on}"));
        }
        fn gob_set_scale(&mut self, gob: u32, scale: f32, relative: u8) {
            self.calls.push(format!("scale {gob:#x} {scale} {relative}"));
        }
        fn gob_play_animation(&mut self, gob: u32, name: &[u8], speed: f32, flags: u32, start: f32) {
            self.calls.push(format!("play {gob:#x} {} {speed} {flags} {start}", String::from_utf8_lossy(name)));
        }
        fn gob_find_node(&mut self, gob: u32, name: &[u8]) -> u32 {
            self.calls.push(format!("find_node {gob:#x} {}", String::from_utf8_lossy(name)));
            0
        }
        fn node_part(&mut self, node: u32) -> u32 {
            node
        }
        fn gob_node_world(&mut self, gob: u32, name: &[u8], _at: &mut [f32; 3], _o: &mut [f32; 4]) -> u32 {
            self.calls.push(format!("node_world {gob:#x} {}", String::from_utf8_lossy(name)));
            0
        }
        fn gob_node_local(&mut self, gob: u32, name: &[u8], _at: &mut [f32; 3], _o: &mut [f32; 4]) -> u32 {
            self.calls.push(format!("node_local {gob:#x} {}", String::from_utf8_lossy(name)));
            0
        }
        fn gob_begin_external(&mut self, gob: u32) {
            self.calls.push(format!("begin_external {gob:#x}"));
        }
        fn gob_animate_external(&mut self, gob: u32, dt: f32) {
            self.calls.push(format!("animate_external {gob:#x} {dt}"));
        }
        fn gob_end_external(&mut self, gob: u32) {
            self.calls.push(format!("end_external {gob:#x}"));
        }
    }

    fn table(text: &str) -> C2da {
        C2da::load(text.as_bytes()).unwrap()
    }

    fn appearance_table() -> C2da {
        // Rows: 0 a B appearance with letters A and B and evil textures, 1 an S appearance.
        table(concat!(
            "2DA V2.0\n\n",
            " label MODELTYPE RACE ENVMAP NORMALHEAD BACKUPHEAD ModelA ModelB TEXA TEXB TEXAEVIL TEXBEVIL RaceTex HEIGHT PERSPACE GROUNDTILT DRIVEACCl DriveMaxSpeed DriveAnimWalk DriveAnimRun_PC RUNDIST CameraHeightOffset\n",
            "0 PFB B PFB **** 3 4 PFBAM PFBBM PFBAM PFBBM PFBAMEV PFBBMEV **** 1.5 0.5 1 **** 8.5 **** **** 2.25 0.25\n",
            "1 Droid S C_Droid CM_Baremetal **** **** **** **** **** **** **** **** C_DroidTex 1.2 0.6 0 1 2 3 4 3.5 ****\n",
        ))
    }

    fn heads_table() -> C2da {
        // The first column is "label" (the row's label cell); HEAD is the second.
        table(concat!(
            "2DA V2.0\n\n",
            " label HEAD ALTTEXTURE HEADTEXVVVE HEADTEXVVE HEADTEXVE HEADTEXE\n",
            "0 none **** **** **** **** **** ****\n",
            "1 a **** **** **** **** **** ****\n",
            "2 b **** **** **** **** **** ****\n",
            "3 h3 PMHH01 PMHH01A PMHH01VVVE PMHH01VVE PMHH01VE PMHH01E\n",
            "4 h4 PMHH02 **** **** **** **** ****\n",
        ))
    }

    fn gender_table() -> C2da {
        table("2DA V2.0\n\n label GENDER\n0 M M\n1 F F\n")
    }

    #[test]
    fn the_constructor() {
        // writes.
        let a = Appearance::new(0x1234);
        assert_eq!((a.head_item, a.appearance, a.head, a.gender, a.phenotype, a.duplicating_head), (OBJECT_INVALID, 0xffff, 0xff, 0xff, 0xff, 0xff));
        assert_eq!((a.perspace, a.height, a.alignment, a.texture_variation, a.creature), (0x3f19_999a, 0x3f00_0000, 50, 1, 0x1234));
        let mut b = [0u8; SIZE];
        a.write_to(&mut b);
        assert_eq!(Appearance::from_bytes(&b), a);
    }

    #[test]
    fn the_b_body_letter_and_its_textures() {
        // : no armour 'A'; with one 'A' + clamp(BodyVariation, 1, 14) - 1; TEX<letter> +
        // "%02d" of TextureVar (0 as 1), the "01" one when neither TGA nor TPC exists.
        let appearance = appearance_table();
        let t = Tables { appearance: Some(&appearance), ..Tables::default() };
        let mut host = Log { textures: vec!["pfbbm02"], ..Log::default() };
        let mut a = Appearance::new(1);
        a.appearance = 0;
        a.armour = 1;
        a.body_variation = 2;
        a.texture_variation = 2;
        let (model, texture) = get_b_type_model_and_texture_resref(&t, &mut host, &a, true, true);
        assert_eq!((model.unwrap().as_string(), texture.unwrap().as_string()), ("pfbbm".to_string(), "pfbbm02".to_string()));
        assert_eq!(host.calls, ["exists \"pfbbm02\" 0x3"]);
        a.texture_variation = 3;
        let (_, texture) = get_b_type_model_and_texture_resref(&t, &mut host, &a, false, true);
        assert_eq!(texture.unwrap().as_string(), "pfbbm01");
        a.armour = 0;
        let (model, _) = get_b_type_model_and_texture_resref(&t, &mut host, &a, true, false);
        assert_eq!(model.unwrap().as_string(), "pfbam");
        // A letter without a column (C) finds nothing: "" for both.
        a.armour = 1;
        a.body_variation = 3;
        let (model, texture) = get_b_type_model_and_texture_resref(&t, &mut host, &a, true, true);
        assert_eq!((model.unwrap(), texture.unwrap()), (ResRef::default(), ResRef::default()));
    }

    #[test]
    fn create_head_picks_the_row_and_hangs_the_headgear() {
        let (appearance, heads) = (appearance_table(), heads_table());
        let t = Tables { appearance: Some(&appearance), heads: Some(&heads), ..Tables::default() };
        let mut host = Log { loads: true, textures: vec!["pmhh01a"], ..Log::default() };
        let mut a = Appearance::new(1);
        // The body (CreateBTypeBody) writes first; CreateHead never does.
        a.appearance = 0;
        let mut new = a;
        new.head = 1;
        new.head_item = 0x55;
        assert_eq!(create_head(&mut a, &t, &mut host, anim_type::B, &new), 1);
        // NORMALHEAD 3: HEAD PMHH01, ALTTEXTURE PMHH01A.
        assert_eq!(
            host.calls,
            [
                "unload_monk_visuals",
                "unload_model 0xfe",
                "load_model \"pmhh01\" 0xfe 3",
                "item 0x7f000000",
                "item 0x55",
                "model 0xfe 1",
                "item_model 0x55 0xff 1",
                "attach 0x56 0x1fe Some(\"GoggleHook\") 0",
                "play 0x56 default 1 0 0",
                "head_item 0x55",
                "exists \"pmhh01a\" 0x3",
                "replace_texture 0xfe \"\" \"pmhh01a\" 1",
                "get_player_creature",
                "set_env_map 0xfe 0 1 \"default\"",
                "paused_by_combat",
            ]
        );
        assert_eq!((a.head, a.head_item, a.alignment_dirty, a.head_dirty), (1, 0x55, 1, 0));
        // Unchanged: only the texture and the env map again.
        host.calls.clear();
        assert_eq!(create_head(&mut a, &t, &mut host, anim_type::B, &new), 1);
        assert_eq!(host.calls, ["exists \"pmhh01a\" 0x3", "replace_texture 0xfe \"\" \"pmhh01a\" 1", "set_env_map 0xfe 0 1 \"default\""]);
        // DuplicatingHead 4 marks the head and picks row 4 (no ALTTEXTURE: the HEAD as texture).
        host.calls.clear();
        new.duplicating_head = 4;
        assert_eq!(create_head(&mut a, &t, &mut host, anim_type::B, &new), 1);
        assert!(host.calls.contains(&"load_model \"pmhh02\" 0xfe 3".to_string()), "{:?}", host.calls);
        // A head of nothing (row 0's HEAD is "none" here, but a blank HEAD would return 0).
        new.duplicating_head = 0xff;
        new.head = 0;
        new.head_item = OBJECT_INVALID;
        host.calls.clear();
        assert_eq!(create_head(&mut a, &t, &mut host, anim_type::B, &new), 1);
        assert_eq!(host.calls, ["unload_monk_visuals", "unload_model 0xfe"]);
    }

    #[test]
    fn the_non_b_head_is_named_from_gender_race_and_numbers() {
        // CreateHead's other branch: "P" + GENDER + RACE + "%i" phenotype + "_HEAD" + "%03u" head; the
        // texture with "0_HEAD".
        let (appearance, gender) = (appearance_table(), gender_table());
        let t = Tables { appearance: Some(&appearance), gender: Some(&gender), ..Tables::default() };
        let mut new = Appearance::new(1);
        new.appearance = 0;
        new.gender = 1;
        new.phenotype = 2;
        new.head = 7;
        let (model, texture) = player_head_names(&t, &new);
        assert_eq!((model.as_string(), texture.as_string()), ("pfpfb2_head007".to_string(), "pfpfb0_head007".to_string()));
        // Gender 0 and anything not 1 read row 0.
        new.gender = 5;
        assert_eq!(player_head_names(&t, &new).0.as_string(), "pmpfb2_head007");
    }

    #[test]
    fn the_alignment_textures() {
        // : HEADTEXVVVE at 10 or less, VVE to 20, VE to 30, E to 40, else the ALTTEXTURE; the
        // body's TEX<letter>EVIL + "01" at 40 or less, else GetBType's texture.
        let (appearance, heads) = (appearance_table(), heads_table());
        let t = Tables { appearance: Some(&appearance), heads: Some(&heads), ..Tables::default() };
        let mut host = Log { textures: vec!["pmhh01vvve", "pfbamev01", "pmhh01e", "pfbam01"], ..Log::default() };
        host.gobs.insert(part::HEAD, 0x1fe);
        let mut a = Appearance::new(1);
        a.appearance = 0;
        a.alignment_dirty = 1;
        set_appearance_alignment(&mut a, &t, &mut host, 5);
        assert_eq!(
            host.calls,
            [
                "server_creature",
                "model 0xfe 0",
                "exists \"pmhh01vvve\" 0x3",
                "replace_texture 0xfe \"\" \"pmhh01vvve\" 1",
                "exists \"pfbamev01\" 0x3",
                "replace_texture 0xff \"\" \"pfbamev01\" 1",
            ]
        );
        assert_eq!((a.alignment, a.alignment_dirty), (5, 0));
        // The same alignment again does nothing.
        host.calls.clear();
        set_appearance_alignment(&mut a, &t, &mut host, 5);
        assert!(host.calls.is_empty());
        // 41 is good: the ALTTEXTURE and the plain body texture.
        set_appearance_alignment(&mut a, &t, &mut host, 41);
        assert_eq!(
            host.calls,
            [
                "server_creature",
                "model 0xfe 0",
                "replace_texture 0xfe \"\" \"pmhh01a\" 1",
                "exists \"pfbam01\" 0x3",
                "replace_texture 0xff \"\" \"pfbam01\" 1",
                "is_player_creature",
            ]
        );
    }

    #[test]
    fn the_handmaiden_changes_appearance() {
        let appearance = appearance_table();
        let t = Tables { appearance: Some(&appearance), ..Tables::default() };
        let mut host = Log { server: 9, tag: Some(b"HandMaiden".to_vec()), ..Log::default() };
        let mut a = Appearance::new(1);
        a.armour = 1;
        a.body_variation = 2;
        a.appearance = 0x1c6;
        a.alignment_dirty = 1;
        set_appearance_alignment(&mut a, &t, &mut host, 40);
        assert_eq!(host.calls, ["server_creature", "server_set_appearance 0x29d 0 0 1"]);
        host.calls.clear();
        set_appearance_alignment(&mut a, &t, &mut host, 41);
        assert_eq!(host.calls, ["server_creature"], "already 0x1c6");
        a.body_variation = 1;
        host.calls.clear();
        set_appearance_alignment(&mut a, &t, &mut host, 60);
        assert_eq!(host.calls, ["server_creature", "server_set_appearance 0x27e 0 0 1", "model 0xfe 0"]);
    }

    #[test]
    fn the_portraits() {
        // : "" for an empty portrait; the size letters lowercased, 16 bytes.
        let p = ResRef::from_c(b"po_pkreia");
        assert_eq!(get_portrait(&p, 1).as_string(), "po_pkreiat");
        assert_eq!(get_portrait(&p, 5).as_string(), "po_pkreiah");
        assert_eq!(get_portrait(&p, 0).as_string(), "po_pkreia");
        assert_eq!(get_portrait(&ResRef::default(), 3), ResRef::default());
        assert_eq!(get_portrait(&ResRef::from_c(b"abcdefghijklmnop"), 2).as_string(), "abcdefghijklmnop");
        // : LowGore first with the option at 0.
        let portraits = table("2DA V2.0\n\n label BaseResRef LowGore\n0 a po_a ****\n1 b po_b po_b_low\n");
        let t = Tables { portraits: Some(&portraits), ..Tables::default() };
        let mut host = Log::default();
        let mut p = ResRef::default();
        assert_eq!(set_portrait_id(&mut p, &t, &mut host, 1), 1);
        assert_eq!(p.as_string(), "po_b_low");
        assert_eq!(set_portrait_id(&mut p, &t, &mut host, 0), 1);
        assert_eq!(p.as_string(), "po_a");
        assert_eq!(set_portrait_id(&mut p, &t, &mut host, 9), 1);
        assert_eq!(p, ResRef::default());
        assert_eq!(set_portrait_id(&mut p, &t, &mut host, 0xfffe), 0);
        // : CResRef::CResRef zeroes the 16 bytes, operator=("") leaves them so.
        assert_eq!(construct_portrait(), ResRef([0; 16]));
    }

    #[test]
    fn the_run_rate_rounds_like_the_x87() {
        let appearance = appearance_table();
        let t = Tables { appearance: Some(&appearance), ..Tables::default() };
        let mut a = Appearance::new(1);
        a.appearance = 0;
        // 2.25 * 1000 = 2250 (a float), * 0.37 = 832.5.
        let v = run_rate(&a, &t);
        assert_eq!(v.to_bits(), ((2250.0f64 * f64::from_bits(0x3fd7_ae14_8000_0000)) as f32).to_bits());
        assert_eq!(RUN_SCALE.to_bits(), 0x3fd7_ae14_8000_0000, "the qword at");
    }
}
