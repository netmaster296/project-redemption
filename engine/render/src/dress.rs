//! How the client dresses a creature: the body model and texture of a "B" appearance, its head
//! (heads.2da) and the headgear on the head's GoggleHook, exactly as the game's rules say.
//!
//! The rules, with the game's addresses:
//! - `CSWCCreatureAppearance::GetBTypeModelAndTextureResRef` : the body letter is
//! 'A' + min(BodyVariation, 14) - 1 (0 counts as 1) when the creature wears armour, else 'A'
//! the model is appearance.2da's MODEL<letter> and the texture TEX<letter> + TextureVar as two
//! digits (0 counts as 1), or TEX<letter> + "01" when neither a TGA nor a TPC of that name
//! exists. A blank cell gives an empty resref.
//! - `CreateBTypeBody` replaces the model's textures only when the texture resref is
//! not empty (so a blank TEX<letter> keeps the model's own: Mira's P_MiraBB keeps P_MiraA).
//! - `CSWCCreatureAppearance::CreateHead` : a creature with Appearance_Head 0 and nothing
//! in the head slot has no head; the head row is the DuplicatingHead byte when it isn't 0xff
//! else BACKUPHEAD when UseBackupHead is set, else NORMALHEAD; heads.2da's HEAD names the model
//! (blank: no head) and ALTTEXTURE, when it is set and exists, replaces the head's textures
//! the head slot's item model hangs on the head's "GoggleHook", playing "default".
//! - `HandleServerToPlayerCreatureUpdate_Appearance` : the head item's model isn't
//! loaded for the tags kreia and visasmarr, nor handmaiden on appearance 454.
//! - `CSWBaseItem::GetModelResRef` and `CSWCMessage::CreateItem` : "%s_%03d"
//! (ItemClass, ModelVariation), "%s_%c_%03d" with 'M' (gender 0) or 'F' when the base item is
//! GenderSpecific, DefaultModel when that model doesn't exist; both cut to 16 characters
//! (CResRef).

use tsl_world::Creature;

use crate::appearance::{self, Appearance, ResRef, Tables};
use crate::area::{Wielded, err};
use crate::resources::{Resources, restype};
use tsl_formats::Result;

/// The hook node of a head model the headgear hangs on (CreateHead's "GoggleHook").
pub const GOGGLE_HOOK: &str = "GoggleHook";

/// Equipment slot ids (the Equip_ItemList struct ids): head and body.
pub const SLOT_HEAD: u32 = 0x1;
pub const SLOT_BODY: u32 = 0x2;

/// What a creature is drawn with.
#[derive(Clone, Debug, PartialEq)]
pub struct Dress {
    pub model: String,
    pub head: Option<String>,
    /// heads.2da ALTTEXTURE (when it exists), replacing the head's textures.
    pub head_texture: Option<String>,
    /// The body texture replacing the model's own; none keeps the model's.
    pub texture: Option<String>,
    /// The head slot's item, to hang on the head's GOGGLE_HOOK.
    pub headgear: Option<Wielded>,
    /// SetEnvMap's last (on, map) on the body and on the head: appearance.2da's ENVMAP, or (false, "default")
    /// for a blank cell. The scene doesn't override a creature's env map with it yet (the anim base's SetEnvMap
    /// CSWCAnimBase, is the vfx-onobject-animbase package's).
    pub env_map: Option<(bool, String)>,
    pub head_env_map: Option<(bool, String)>,
    /// The appearance.2da row the dressing settled on (the Handmaiden's follows her alignment).
    pub appearance: u16,
}

/// A resref as CResRef holds it: at most 16 characters.
fn resref16(s: &str) -> String {
    s.chars().take(16).collect()
}

/// The body letter and the texture number of an armour: ('a' + min(variation, 14) - 1, with 0
/// as 1; TextureVar 0 as 1).
pub fn body_letter(armour: Option<(u8, u8)>) -> (char, u8) {
    match armour {
        None => ('a', 1),
        Some((body, texture)) => ((b'a' + body.clamp(1, 14) - 1) as char, texture.max(1)),
    }
}

/// GetBTypeModelAndTextureResRef's texture: none for a blank cell, else the cell and
/// `texture_var` as "%s%02d" if a TGA or TPC of that name exists, else the cell and "01".
pub fn b_texture(cell: Option<&str>, texture_var: u8, exists: impl Fn(&str) -> bool) -> Option<String> {
    let cell = cell.map(str::trim).filter(|c| !c.is_empty())?;
    let wanted = resref16(&format!("{cell}{:02}", texture_var.max(1)));
    if exists(&wanted) { Some(wanted) } else { Some(resref16(&format!("{cell}01"))) }
}

/// CreateSimple's RaceTex: replaces the texture only when a TGA or TPC of that name
/// exists, else the model keeps its own.
pub fn race_texture(cell: Option<&str>, exists: impl Fn(&str) -> bool) -> Option<String> {
    let cell = resref16(cell.map(str::trim).filter(|c| !c.is_empty())?);
    exists(&cell).then_some(cell)
}

/// CSWBaseItem::GetModelResRef: "%s_%03d", or "%s_%c_%03d" for a GenderSpecific base item
/// ('M' for gender 0, else 'F').
pub fn item_model_name(item_class: &str, gender_specific: bool, gender: u8, variation: u8) -> String {
    let class = item_class.trim();
    let name = if gender_specific {
        format!("{class}_{}_{variation:03}", if gender == 0 { 'M' } else { 'F' })
    } else {
        format!("{class}_{variation:03}")
    };
    resref16(&name).to_ascii_lowercase()
}

/// The model of an item: GetModelResRef's, else the base item's
/// DefaultModel; none when neither exists.
pub fn item_model(res: &mut Resources, base_item: u32, variation: u8, gender: u8) -> Option<String> {
    item_model_of_letter(res, base_item, variation, if gender == 0 { b'M' } else { b'F' })
}

/// [`item_model`] for the gender letter CreateItem is given ( reads it from gender.2da's GENDER column: 'M', 'F'
/// 'B', 'O' or 'N'): CSWBaseItem::GetModelResRef formats `%s_%c_%03d` with that letter for a GenderSpecific base
/// item, and `%s_%03d` for a letter 0.
pub fn item_model_of_letter(res: &mut Resources, base_item: u32, variation: u8, letter: u8) -> Option<String> {
    let items = res.table("baseitems")?;
    let row = base_item as usize;
    let class = items.get(row, "itemclass")?;
    let generic = items.get(row, "genderspecific").is_some_and(|g| g.trim().parse::<i32>().unwrap_or(0) != 0);
    let class = class.trim();
    let model = resref16(&if generic && letter != 0 { format!("{class}_{}_{variation:03}", letter as char) } else { format!("{class}_{variation:03}") }).to_ascii_lowercase();
    if exists(res, &model, "mdl") {
        return Some(model);
    }
    let default = resref16(items.get(row, "defaultmodel")?.trim()).to_ascii_lowercase();
    exists(res, &default, "mdl").then_some(default)
}

/// Whether a resource is in any of the game's sources (CExoResMan::Exists) or a Project Redemption
/// runtime texture override (such as the Exile's Clone Wars Jedi General armored robe `pfbm99`/`pmbm99`).
pub fn exists(res: &Resources, name: &str, ext: &str) -> bool {
    if ext.eq_ignore_ascii_case("tga") && crate::resources::has_redemption_runtime_texture(name) {
        return true;
    }
    res.resman.lookup(&name.to_ascii_lowercase(), restype(ext), |_| true).is_some()
}

/// Whether the head item's model is loaded: the tags kreia and visasmarr, and handmaiden on
/// appearance 454 (0x1c6), never get one.
pub fn headgear_model_loaded(tag: &[u8], appearance: u16) -> bool {
    let tag = String::from_utf8_lossy(&tag[..tag.iter().position(|&b| b == 0).unwrap_or(tag.len())]).to_ascii_lowercase();
    !(tag == "kreia" || tag == "visasmarr" || (tag == "handmaiden" && appearance == 0x1c6))
}

/// CreateHead's head row: DuplicatingHead unless 0xff, else BACKUPHEAD when UseBackupHead,
/// else NORMALHEAD.
pub fn head_row(normal: Option<usize>, backup: Option<usize>, use_backup: bool, duplicating: u8) -> Option<usize> {
    if duplicating != 0xff {
        Some(duplicating as usize)
    } else if use_backup {
        backup
    } else {
        normal
    }
}

/// CreateHead's first test: Appearance_Head 0 with nothing in the head slot is no head.
pub fn has_head(appearance_head: u8, head_item: bool) -> bool {
    appearance_head != 0 || head_item
}

pub fn dress(res: &mut Resources, c: &Creature) -> Result<Dress> {
    let new = appearance_of(res, c);
    dress_as(res, c, new)
}

pub fn dress_as(res: &mut Resources, c: &Creature, new: Appearance) -> Result<Dress> {
    let wearer = Wearer::of(res, c);
    dress_look(res, &wearer, new)
}

/// Who the dressing dresses, beyond the look block it is handed: what [`DressHost`] asks of
/// the creature and its server creature. A creature of tsl-world gives it whole ([`Wearer::of`]); the render
/// client's creatures (client_appearance.rs) give it from the 'P' record's items and the server's direct reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wearer {
    pub tag: Vec<u8>,
    pub good_evil: i16,
    /// The head slot's item: its id and the model its Gob loaded, None
    /// when it loaded none (HandleServerToPlayerCreatureUpdate_Appearance loads none for Kreia, Visas and
    /// the Handmaiden on appearance 454; or neither GetModelResRef's nor DefaultModel's model exists).
    pub head_item: Option<(u32, Option<String>)>,
}

impl Wearer {
    /// A creature of tsl-world: its tag, its GoodEvil and its head slot's item, whose model is the item's (CreateItem's
    /// [`item_model`]) unless rule keeps it off the creature ([`headgear_model_loaded`], by the creature's
    /// own appearance).
    pub fn of(res: &mut Resources, c: &Creature) -> Wearer {
        let tag = c.object.tag[..c.object.tag.iter().position(|&b| b == 0).unwrap_or(c.object.tag.len())].to_vec();
        let head_item = c.equipment.iter().find(|(slot, _)| *slot == SLOT_HEAD).map(|(_, i)| {
            let model = if headgear_model_loaded(&c.object.tag, c.stats.appearance_type) { item_model(res, i.base_item, i.model_variation, c.stats.gender) } else { None };
            (i.object.id.0, model)
        });
        Wearer { tag, good_evil: c.stats.good_evil as i16, head_item }
    }
}

/// [`dress_as`] for a [`Wearer`]: builders over the look block `new` (the render client's creatures
/// client_appearance.rs, dress from the block their 'P' records made).
pub fn dress_look(res: &mut Resources, wearer: &Wearer, new: Appearance) -> Result<Dress> {
    dress_look_block(res, wearer, new).map(|(dress, _)| dress)
}

/// [`dress_look`], with the creature's CSWCCreatureAppearance as the builders leave it: what the creature
/// holds from then on.
pub fn dress_look_block(res: &mut Resources, wearer: &Wearer, new: Appearance) -> Result<(Dress, Appearance)> {
    let appearance_table = res.c2da("appearance").ok_or_else(|| err("no appearance.2da"))?;
    let (heads, gender) = (res.c2da("heads"), res.c2da("gender"));
    let t = Tables { appearance: Some(&appearance_table), heads: heads.as_deref(), gender: gender.as_deref(), portraits: None };
    let mut new = new;
    let mut host = DressHost::new(res, wearer);
    let mut a = Appearance::new(1);
    let mut made = 0;
    for _ in 0..2 {
        made = appearance::create_body(&mut a, &t, &mut host, &new);
        if made == 0 {
            break;
        }
        appearance::update_head(&mut a, &t, &mut host, &new);
        appearance::update_tail_or_wings(&mut a, &t, &mut host, &new, false);
        appearance::update_tail_or_wings(&mut a, &t, &mut host, &new, true);
        appearance::set_appearance_alignment(&mut a, &t, &mut host, wearer.good_evil);
        match host.server_appearance.take() {
            Some(changed) if changed as u16 != new.appearance => new.appearance = changed as u16,
            _ => break,
        }
    }
    let model = match (made, host.body.take()) {
        (0, _) | (_, None) => return Err(err(format!("appearance.2da row {} has no body that loads", new.appearance))),
        (_, Some(model)) => model,
    };
    let dress = Dress {
        model,
        head: host.head,
        head_texture: host.head_texture,
        texture: host.texture,
        headgear: host.headgear,
        env_map: host.env_map,
        head_env_map: host.head_env_map,
        appearance: new.appearance,
    };
    Ok((dress, a))
}

/// The appearance block HandleServerToPlayerCreatureUpdate_Appearance builds for a creature from
/// what the server sends: the appearance row, gender, phenotype, Appearance_Head, the colours, UseBackupHead
/// and DuplicatingHead; the armour slot's item (armour worn, and its BodyVariation and TextureVar when its
/// baseitems.2da ModelType is 1, else the constructed 0 and 1); the head slot's item id.
pub fn appearance_of(res: &mut Resources, c: &Creature) -> Appearance {
    let mut a = Appearance::new(1);
    let s = &c.stats;
    a.appearance = s.appearance_type;
    a.gender = s.gender;
    a.phenotype = s.phenotype;
    a.head = s.head;
    a.colours = s.colors;
    a.use_backup_head = s.use_backup_head;
    a.duplicating_head = s.duplicating_head;
    let slot = |n: u32| c.equipment.iter().find(|(slot, _)| *slot == n).map(|(_, item)| item);
    if let Some(armour) = slot(SLOT_BODY) {
        a.armour = 1;
        let model_type = res.table("baseitems").and_then(|t| t.get(armour.base_item as usize, "modeltype").and_then(|v| v.trim().parse::<i32>().ok()));
        if model_type == Some(1) {
            a.body_variation = armour.body_variation;
            a.texture_variation = armour.texture_variation;
        }
    }
    if let Some(item) = slot(SLOT_HEAD) {
        a.head_item = item.object.id.0;
    }
    a
}

/// The handles DressHost answers with: the body's and the head's Gobs, the head item and its
/// model's Gob, the server creature and the anim base.
const BODY_GOB: u32 = 1;
const HEAD_GOB: u32 = 2;
const HEAD_ITEM: u32 = 3;
const HEAD_ITEM_GOB: u32 = 4;
const SERVER: u32 = 5;
const ANIM_BASE: u32 = 6;

/// The creature as the dressing sees it in redemption: the models it loads, the textures it replaces, the env maps
/// it sets and where the head item hangs, kept for the scene (area.rs, scene.rs).
pub struct DressHost<'a> {
    res: &'a mut Resources,
    wearer: &'a Wearer,
    pub body: Option<String>,
    pub head: Option<String>,
    pub texture: Option<String>,
    pub head_texture: Option<String>,
    pub env_map: Option<(bool, String)>,
    pub head_env_map: Option<(bool, String)>,
    pub headgear: Option<Wielded>,
    headgear_model: Option<String>,
    /// appearance, when SetAppearanceAlignment asked the server for one.
    pub server_appearance: Option<u32>,
}

impl<'a> DressHost<'a> {
    pub fn new(res: &'a mut Resources, wearer: &'a Wearer) -> DressHost<'a> {
        DressHost {
            res,
            wearer,
            body: None,
            head: None,
            texture: None,
            head_texture: None,
            env_map: None,
            head_env_map: None,
            headgear: None,
            headgear_model: None,
            server_appearance: None,
        }
    }
}

impl appearance::Host for DressHost<'_> {
    fn unload_monk_visuals(&mut self) {}
    fn unload_model(&mut self, part: u8) {
        match part {
            appearance::part::BODY => (self.body, self.texture) = (None, None),
            appearance::part::HEAD => (self.head, self.head_texture, self.headgear) = (None, None, None),
            _ => {}
        }
    }
    fn load_model(&mut self, model: &ResRef, part: u8, _kind: u8) -> bool {
        let name = model.as_string();
        let ok = !name.is_empty() && exists(self.res, &name, "mdl");
        if ok {
            match part {
                appearance::part::BODY => self.body = Some(name),
                appearance::part::HEAD => self.head = Some(name),
                _ => {}
            }
        }
        ok
    }
    fn model(&mut self, part: u8, _flag: u8) -> u32 {
        match part {
            appearance::part::BODY if self.body.is_some() => BODY_GOB,
            appearance::part::HEAD if self.head.is_some() => HEAD_GOB,
            _ => 0,
        }
    }
    fn set_env_map(&mut self, part: u8, on: u8, _flag: u8, map: &ResRef) {
        let map = Some((on != 0, map.as_string()));
        match part {
            appearance::part::BODY => self.env_map = map,
            appearance::part::HEAD => self.head_env_map = map,
            _ => {}
        }
    }
    fn clear_queued_animation_callback(&mut self) -> u32 {
        0
    }
    fn set_queued_animation_callback(&mut self) {}
    fn request_model(&mut self, _model: &ResRef, _texture: &ResRef, _kind: u8) {}
    fn replace_texture(&mut self, part: u8, _old: &ResRef, new: &ResRef, _flag: u32) {
        match part {
            appearance::part::BODY => self.texture = Some(new.as_string()),
            appearance::part::HEAD => self.head_texture = Some(new.as_string()),
            _ => {}
        }
    }
    fn replace_texture_all(&mut self, _old: &ResRef, new: &ResRef, _flag: u32) {
        self.texture = Some(new.as_string());
        if self.head.is_some() {
            self.head_texture = Some(new.as_string());
        }
    }
    fn restore_texture(&mut self, part: u8) {
        match part {
            appearance::part::BODY => self.texture = None,
            appearance::part::HEAD => self.head_texture = None,
            _ => {}
        }
    }
    fn set_creature_type(&mut self, _kind: u32) {}
    fn update_weapon_class(&mut self) {}
    fn switch_weapon_event(&mut self, _event: &[u8]) {}
    fn server_creature(&mut self) -> u32 {
        SERVER
    }
    fn server_tag(&mut self, _server: u32) -> Option<Vec<u8>> {
        Some(self.wearer.tag.clone())
    }
    fn server_set_appearance(&mut self, _server: u32, appearance: u32, _a: u32, _b: u32, _c: u32) {
        self.server_appearance = Some(appearance);
    }
    fn server_movement_factor(&mut self, _server: u32, _with_feats: u32) -> f32 {
        1.0
    }
    fn equipped_item(&mut self, _slot: u32) -> u32 {
        appearance::OBJECT_INVALID
    }
    fn anim_base(&mut self) -> u32 {
        ANIM_BASE
    }
    fn anim_base_set_items_checked(&mut self, _base: u32, _on: u32) {}
    fn anim_base_set_head_item(&mut self, _base: u32, _item: u32) {}
    fn position(&mut self) -> [u32; 3] {
        [0; 3]
    }
    fn item(&mut self, id: u32) -> u32 {
        if self.wearer.head_item.as_ref().is_some_and(|(item, _)| *item == id) { HEAD_ITEM } else { 0 }
    }
    fn item_model(&mut self, item: u32, part: u8, _flag: u8) -> u32 {
        if item != HEAD_ITEM || part != appearance::part::BODY {
            return 0;
        }
        // The head item's model, unless HandleServerToPlayerCreatureUpdate_Appearance didn't load it (
        // Kreia, Visas, the Handmaiden on appearance 454; `Wearer::head_item`).
        self.headgear_model = self.wearer.head_item.as_ref().and_then(|(_, model)| model.clone());
        if self.headgear_model.is_some() { HEAD_ITEM_GOB } else { 0 }
    }
    fn item_in_scene(&mut self, _item: u32) -> u32 {
        0
    }
    fn item_attach_to_scene(&mut self, _item: u32, _scene: u32) {}
    fn is_the_player_creature(&mut self) -> bool {
        false
    }
    fn is_player_creature(&mut self) -> bool {
        false
    }
    fn has_server(&mut self) -> bool {
        true
    }
    fn paused_by_combat(&mut self) -> u32 {
        0
    }
    fn exists(&mut self, name: &ResRef, restype: u16) -> bool {
        let ext = match restype {
            appearance::restype::TGA => "tga",
            appearance::restype::TPC => "tpc",
            _ => return false,
        };
        let s = name.as_string();
        exists(self.res, &s, ext) || exists(self.res, &s, "dds")
    }
    fn options_gore(&mut self) -> u8 {
        1
    }
    fn gob_attach(&mut self, gob: u32, parent: u32, hook: Option<&[u8]>, _mode: u32) {
        if gob != HEAD_ITEM_GOB {
            return;
        }
        self.headgear = match (parent, hook, &self.headgear_model) {
            (HEAD_GOB, Some(hook), Some(model)) if hook.eq_ignore_ascii_case(GOGGLE_HOOK.as_bytes()) => {
                Some(Wielded { hook: GOGGLE_HOOK.to_string(), model: model.clone(), scale: 1.0 })
            }
            _ => None,
        };
    }
    fn gob_set_scene(&mut self, _gob: u32, _scene: u32) {}
    fn gob_set_behavior(&mut self, _gob: u32, _behavior: u32) {}
    fn gob_set_position(&mut self, _gob: u32, _at: [u32; 3]) {}
    fn gob_set_down_sampling(&mut self, _gob: u32, _on: u8) {}
    fn gob_set_scale(&mut self, gob: u32, scale: f32, _relative: u8) {
        if let (HEAD_ITEM_GOB, Some(gear)) = (gob, self.headgear.as_mut()) {
            gear.scale = scale;
        }
    }
    fn gob_play_animation(&mut self, _gob: u32, _name: &[u8], _speed: f32, _flags: u32, _start: f32) {}
    fn gob_find_node(&mut self, _gob: u32, _name: &[u8]) -> u32 {
        0
    }
    fn node_part(&mut self, _node: u32) -> u32 {
        0
    }
    fn gob_node_world(&mut self, _gob: u32, _name: &[u8], _at: &mut [f32; 3], _orientation: &mut [f32; 4]) -> u32 {
        0
    }
    fn gob_node_local(&mut self, _gob: u32, _name: &[u8], _at: &mut [f32; 3], _orientation: &mut [f32; 4]) -> u32 {
        0
    }
    fn gob_begin_external(&mut self, _gob: u32) {}
    fn gob_animate_external(&mut self, _gob: u32, _dt: f32) {}
    fn gob_end_external(&mut self, _gob: u32) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_letters_follow_the_variation() {
        // : no armour 'A'; BodyVariation 0 counts as 1; min(variation, 14).
        assert_eq!(body_letter(None), ('a', 1));
        assert_eq!(body_letter(Some((0, 0))), ('a', 1));
        assert_eq!(body_letter(Some((1, 1))), ('a', 1));
        assert_eq!(body_letter(Some((2, 1))), ('b', 1));
        assert_eq!(body_letter(Some((14, 3))), ('n', 3));
        assert_eq!(body_letter(Some((200, 3))), ('n', 3));
    }

    #[test]
    fn a_blank_texture_cell_replaces_nothing() {
        // Mira (appearance 456): TEXB blank, so P_MiraBB keeps the textures of its own meshes.
        assert_eq!(b_texture(None, 1, |_| true), None);
        assert_eq!(b_texture(Some(""), 1, |_| true), None);
    }

    #[test]
    fn texture_numbers_and_the_01_fallback() {
        let has = |n: &str| n == "PFBAMC02" || n == "PFBAMC01";
        assert_eq!(b_texture(Some("PFBAMC"), 2, has).as_deref(), Some("PFBAMC02"));
        // TextureVar 0 counts as 1.
        assert_eq!(b_texture(Some("PFBAMC"), 0, has).as_deref(), Some("PFBAMC01"));
        // Neither a TGA nor a TPC of TEX+03: the 01 variant, existing or not.
        assert_eq!(b_texture(Some("PFBAMC"), 3, has).as_deref(), Some("PFBAMC01"));
        assert_eq!(b_texture(Some("PFBAMC"), 3, |_| false).as_deref(), Some("PFBAMC01"));
        // CResRef keeps 16 characters.
        assert_eq!(b_texture(Some("abcdefghijklmnop"), 2, |_| true).as_deref(), Some("abcdefghijklmnop"));
    }

    #[test]
    fn race_texture_only_when_it_exists() {
        // : ReplaceTexture only if Exists(name, TGA) or Exists(name, TPC).
        assert_eq!(race_texture(Some("N_Talia"), |_| false), None);
        assert_eq!(race_texture(Some("N_Talia"), |n| n == "N_Talia").as_deref(), Some("N_Talia"));
        assert_eq!(race_texture(Some(""), |_| true), None);
        assert_eq!(race_texture(None, |_| true), None);
    }

    #[test]
    fn item_model_names() {
        // Bindo's Band and the Combat Sensor: I_Mask, ModelVariation 8 and 9.
        assert_eq!(item_model_name("I_Mask", false, 0, 8), "i_mask_008");
        assert_eq!(item_model_name("I_Mask", false, 1, 9), "i_mask_009");
        // GenderSpecific: 'M' for gender 0, else 'F'.
        assert_eq!(item_model_name("I_Mask", true, 0, 8), "i_mask_m_008");
        assert_eq!(item_model_name("I_Mask", true, 1, 8), "i_mask_f_008");
        assert_eq!(item_model_name("w_Dblsbr", false, 0, 10), "w_dblsbr_010");
        // A name past 16 characters is cut by CResRef.
        assert_eq!(item_model_name("w_Averylongclass", false, 0, 10), "w_averylongclass");
    }

    #[test]
    fn the_tags_without_headgear() {
        assert!(!headgear_model_loaded(b"kreia\0\0\0", 100));
        assert!(!headgear_model_loaded(b"Kreia", 100));
        assert!(!headgear_model_loaded(b"visasmarr", 100));
        assert!(!headgear_model_loaded(b"handmaiden", 454));
        assert!(headgear_model_loaded(b"handmaiden", 453));
        assert!(headgear_model_loaded(b"atton", 452));
        assert!(headgear_model_loaded(b"", 546));
    }

    #[test]
    fn the_head_row() {
        // : DuplicatingHead (unless 0xff) over BACKUPHEAD (UseBackupHead) over NORMALHEAD.
        assert_eq!(head_row(Some(96), Some(97), false, 0xff), Some(96));
        assert_eq!(head_row(Some(96), Some(97), true, 0xff), Some(97));
        assert_eq!(head_row(Some(96), Some(97), true, 5), Some(5));
        assert_eq!(head_row(Some(96), None, true, 0xff), None);
    }

    #[test]
    fn appearance_head_zero_without_headgear_is_headless() {
        assert!(!has_head(0, false));
        assert!(has_head(0, true));
        assert!(has_head(3, false));
    }
}
