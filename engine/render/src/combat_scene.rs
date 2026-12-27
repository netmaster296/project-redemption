use std::rc::Rc;

use tsl_formats::twoda::TwoDA;

use crate::creature_combat::{Bits3, CombatHost, Column, Mem};
use crate::creature_equip::Block;
use crate::scene::Scene;

const THIS: u32 = 0x0001_0000;
const APPEARANCE: u32 = 0x0002_0000;
const AREA: u32 = 0x0003_0000;
const AREA_SCENE: u32 = 0x0004_0000;
const EFFECT: u32 = 0x0005_0000;

/// The scene for one creature instance.
pub(crate) struct SceneCombat<'a> {
    pub(crate) scene: &'a mut Scene,
    creature: usize,
    blocks: Vec<(u32, Vec<u8>)>,
    /// DoFootstepVisual's effect: its model instance and the effect, until SetAnimation hands it to the scene.
    effect: Option<(Option<usize>, crate::vfx_point::PointEffect)>,
}

fn block(size: usize) -> Vec<u8> {
    vec![0; size]
}

fn put(b: &mut [u8], offset: usize, v: u32) {
    b[offset..offset + 4].copy_from_slice(&v.to_le_bytes());
}

fn cell<'t>(t: &'t TwoDA, row: i32, column: &str) -> Option<&'t str> {
    if row < 0 || row as usize >= t.rows() {
        return None;
    }
    let c = t.column(column)?;
    let v = t.cell(row as usize, c).trim();
    (!v.is_empty() && v != "****").then_some(v)
}

impl<'a> SceneCombat<'a> {
    pub(crate) fn new(scene: &'a mut Scene, creature: usize) -> SceneCombat<'a> {
        let inst = &scene.instances[creature];
        let mut me = block(0x460);
        let position = inst.base.w_axis.truncate().to_array();
        let client = inst.client.as_ref();
        let facing = client.and_then(|c| c.facing).unwrap_or_else(|| inst.base.y_axis.truncate().normalize_or_zero().to_array());
        put(&mut me, 4, inst.placed.object.map_or(crate::creature_equip::INVALID, |o| o.0));
        put(&mut me, 0x20, AREA);
        for k in 0..3 {
            put(&mut me, 0x24 + 4 * k, position[k].to_bits());
            put(&mut me, 0x30 + 4 * k, facing[k].to_bits());
        }
        put(&mut me, 0x48, u32::from(client.map_or(0, |c| c.anim.current)));
        put(&mut me, 0x224, APPEARANCE);
        let (step, ground) = scene.combat_fx.steps.get(&creature).copied().unwrap_or((0, position[2].to_bits()));
        put(&mut me, 0x318, step);
        put(&mut me, 0x31c, ground);
        let mut appearance = block(0x40);
        put(&mut appearance, 0x18, client.and_then(|c| c.anim.appearance).unwrap_or(0) as u32);
        let mut area = block(0x200);
        put(&mut area, 0x188, AREA_SCENE);
        SceneCombat { scene, creature, blocks: vec![(THIS, me), (APPEARANCE, appearance), (AREA, area), (EFFECT, block(0x130))], effect: None }
    }

    fn table(&self, table: u32) -> Option<Rc<TwoDA>> {
        let fx = &self.scene.combat_fx;
        match table {
            crate::creature_combat::table::APPEARANCE => fx.appearance.clone(),
            crate::creature_combat::table::SURFACEMAT => fx.surfacemat.clone(),
            crate::creature_combat::table::FOOTSTEPSOUNDS => fx.footstepsounds.clone(),
            crate::creature_combat::table::VISUALEFFECTS => fx.visual_effects.clone(),
            _ => None,
        }
    }

    fn note(&mut self, line: String) {
        self.scene.combat_fx.note(line);
    }

    fn point_host(&mut self) -> crate::combat_fx::PointHost<'_> {
        let me = self.effect.as_ref().and_then(|e| e.0);
        crate::combat_fx::PointHost { scene: &mut *self.scene, me }
    }

    /// The step state back into the scene.
    fn finish(mut self) {
        let step = self.dword(0x318);
        let ground = self.dword(0x31c);
        self.scene.combat_fx.steps.insert(self.creature, (step, ground));
        if let Some((Some(i), _)) = self.effect.take() {
            // An effect DoFootstepVisual left (no area, or the load failed after the model came): the engine leaks it.
            self.scene.fx_release(i);
        }
    }
}

impl Block for SceneCombat<'_> {
    fn dword(&self, offset: usize) -> u32 {
        self.peek(THIS, offset as u32)
    }
    fn set_dword(&mut self, offset: usize, value: u32) {
        self.poke(THIS, offset as u32, value);
    }
}

impl Mem for SceneCombat<'_> {
    fn this(&self) -> u32 {
        THIS
    }
    fn peek(&self, object: u32, offset: u32) -> u32 {
        let at = object.wrapping_add(offset);
        self.blocks
            .iter()
            .find(|(b, v)| at >= *b && (at - b) as usize + 4 <= v.len())
            .map_or(0, |(b, v)| u32::from_le_bytes(v[(at - b) as usize..(at - b) as usize + 4].try_into().unwrap()))
    }
    fn poke(&mut self, object: u32, offset: u32, value: u32) {
        let at = object.wrapping_add(offset);
        if object == EFFECT
            && let Some((_, e)) = self.effect.as_mut()
        {
            match offset {
                0x118 => e.once = value != 0,
                0x11c => e.delete_at_end = value != 0,
                _ => {}
            }
        }
        if let Some((b, v)) = self.blocks.iter_mut().find(|(b, v)| at >= *b && (at - *b) as usize + 4 <= v.len()) {
            let o = (at - *b) as usize;
            v[o..o + 4].copy_from_slice(&value.to_le_bytes());
        }
    }
    fn global(&self, _address: u32) -> u32 {
        0
    }
    fn exo_text(&self, _address: u32) -> String {
        String::new()
    }
}

impl crate::creature_events::FootstepAudioHost for SceneCombat<'_> {
    fn player_creature_id(&mut self) -> u32 {
        self.scene.combat_fx.player
    }
    fn rand(&mut self) -> i32 {
        crate::client_anim::Rand::rand(&mut self.scene.rand)
    }
    fn play_one_shot(&mut self, sound: &str, at: [u32; 3], group: u32) {
        CombatHost::play_one_shot(self, sound, at, 0.0, group as u8, 0, 0, 0.0, 0.0);
    }
}

/// The calls the footstep chain makes; the rest of the package's functions are not run over the scene yet (their
/// answers here are none).
impl CombatHost for SceneCombat<'_> {
    fn game_object(&mut self, _id: u32) -> u32 {
        0
    }
    fn creature_by_id(&mut self, _id: u32) -> u32 {
        0
    }
    fn item_by_id(&mut self, _id: u32) -> u32 {
        0
    }
    fn player_creature(&mut self) -> u32 {
        0
    }
    fn player_creature_id(&mut self) -> u32 {
        self.scene.combat_fx.player
    }
    fn player_character(&mut self) -> u32 {
        0
    }
    fn rand(&mut self) -> i32 {
        crate::client_anim::Rand::rand(&mut self.scene.rand)
    }
    fn as_object(&mut self, object: u32) -> u32 {
        object
    }
    fn as_door(&mut self, _object: u32) -> u32 {
        0
    }
    fn as_creature(&mut self, object: u32) -> u32 {
        object
    }
    fn as_placeable(&mut self, _object: u32) -> u32 {
        0
    }
    /// The creature's model: there when the instance has one.
    fn object_gob(&mut self, object: u32, _part: u32, _flag: u32) -> u32 {
        u32::from(object == THIS && !self.scene.instances[self.creature].model.nodes.is_empty())
    }
    fn set_animation_now(&mut self, _object: u32, _animation: u16, _a: u32, _b: u32) {}
    fn has_visual_effect(&mut self, _object: u32, _visual: u32) -> u32 {
        0
    }
    fn part_item(&mut self, _part: u32) -> u32 {
        0
    }
    fn anim_base_gob(&mut self, _base: u32, _part: u32) -> u32 {
        0
    }
    fn anim_base_overlay(&mut self, _base: u32, _animation: u16, _flag: u32) {}
    fn anim_base_play(&mut self, _base: u32, _animation: u16, _speed: f32, _mode: u32, _blend: f32) {}
    fn anim_base_orientation(&mut self, _base: u32, _q: [u32; 4]) {}
    fn anim_base_direction(&mut self, _base: u32, _v: Bits3) {}
    fn anim_base_position(&mut self, _base: u32, _p: Bits3) {}
    fn anim_base_6c(&mut self, _base: u32, _flag: u32) {}
    fn anim_base_70(&mut self, _base: u32, _flag: u32) {}
    fn anim_base_attach(&mut self, _base: u32, _model: u32, _node: &str, _right: u32, _scale: f32) {}
    fn gob_add_event_handler(&mut self, _gob: u32, _callback: u32, _name: &str, _data: u32, _delay: f32, _last: u32) -> u32 {
        0
    }
    fn gob_remove_event_handler(&mut self, _gob: u32, _handle: u32) {}
    fn gob_node_position(&mut self, _gob: u32, _node: &str) -> (u32, Bits3) {
        (0, [0; 3])
    }
    fn gob_play(&mut self, _gob: u32, _animation: &str, _speed: f32, _once: u32, _blend: f32) {}
    fn gob_event_time(&mut self, _gob: u32, _animation: &str) -> u32 {
        0
    }
    fn gob_delete(&mut self, _gob: u32) {}
    fn gob_attach(&mut self, _gob: u32, _parent: u32, _node: &str, _mode: u32) {}
    fn gob_orient(&mut self, _gob: u32, _q: [u32; 4]) {}
    fn gob_c4(&mut self, _gob: u32, _value: u32) {}
    fn new_aur_object(&mut self, _model: &str, _kind: &str) -> u32 {
        0
    }
    fn animation_looping(&mut self, _object: u32, _animation: u16) -> u32 {
        0
    }
    fn animation_parry(&mut self, _object: u32, _animation: u16) -> u32 {
        0
    }
    fn animation_fire_and_forget(&mut self, _object: u32, _animation: u16) -> u32 {
        0
    }
    fn animation_overlay(&mut self, _object: u32, _animation: u16) -> u32 {
        0
    }
    fn animation_attack(&mut self, _object: u32, _animation: u16) -> u32 {
        0
    }
    fn animation_hide_equipped_items(&mut self, _object: u32, _animation: u16) -> u32 {
        0
    }
    fn animation_play_out_of_place(&mut self, _object: u32, _animation: u16) -> u32 {
        0
    }
    fn animation_length(&mut self, _object: u32, _animation: u16) -> f64 {
        1.0
    }
    fn insert_fire_forget(&mut self, _object: u32, _animation: u16, _ms: u32, _speed: f32, _data: u32, _last: u32) {}
    fn abort_fire_forget(&mut self, _object: u32, _arg: u32) {}
    fn top_fire_forget(&mut self, _object: u32) -> (u32, u16, u32, u32, u32) {
        (0, 0, 0, 0, 0)
    }
    fn remove_top_fire_forget(&mut self, _object: u32) {}
    fn test_and_re_equip_weapons(&mut self, _object: u32, _old: u16, _new: u16) {}
    fn hide_equipped_items(&mut self, _creature: u32) {}
    fn copy_attack_data(&mut self, _to: u32, _from: u32) {}
    fn void_return(&mut self, _object: u32) {}
    fn operator_delete(&mut self, _block: u32) {}
    fn play_hit_sound(&mut self, _creature: u32, _data: u32, _flag: u32) -> u32 {
        0
    }
    fn spawn_hit_visuals(&mut self, _creature: u32, _flag: u32, _data: u32, _direction: Bits3, _node: &str) -> u32 {
        0
    }
    fn play_sound_set_sound(&mut self, _creature: u32, _entry: u16, _flag: u32) {}
    fn sized(&mut self, _creature: u32) -> u32 {
        0
    }
    /// No server creature behind the scene's (the stealth gate reads none).
    fn server_creature(&mut self, _creature: u32) -> u32 {
        0
    }
    fn debilitated(&mut self, _server: u32) -> u32 {
        0
    }
    fn face_state(&mut self, _creature: u32, _value: u32) {}
    fn footstep(&mut self, _creature: u32) {
        crate::footstep_fx::footstep(self);
    }
    fn footstep_visual(&mut self, _creature: u32, kind: u8, flag: u32) {
        crate::footstep_fx::do_footstep_visual(self, kind, flag);
    }
    fn footstep_audio(&mut self, _creature: u32, flag: u32) {
        crate::creature_events::do_footstep_audio(self, flag as u8);
    }
    /// The pad's rumble for the step: no pad here.
    fn rumble(&mut self, _creature: u32, _row: u32) {}
    fn compute_weapon_overlays(&mut self, _creature: u32, _mode: u32, _b: u32) {}
    fn set_engaged_state(&mut self, _creature: u32, _value: u32) {}
    fn pick_reaction(&mut self, _creature: u32, _row: &mut u16, _data: u32) -> u32 {
        0
    }
    fn creature_combat_notify(&mut self, _creature: u32) {}
    fn attack_row_special(&mut self, _creature: u32, _special: u32, _stance: u8) -> u32 {
        0
    }
    fn weapon_kind(&mut self, _creature: u32, _target: u32) -> u32 {
        0
    }
    fn attack_row(&mut self, _creature: u32, _row: u16, _special: u16, _kind: u32, _stance: u8) -> u32 {
        0
    }
    fn reaction_row(&mut self, _creature: u32, _row: u16, _reaction: u16, _class: u8) -> u16 {
        0
    }
    fn special_attack(&mut self, _creature: u32, _special: u16, _stance: u8, _ranged: u32) {}
    fn force_shield(&mut self, _creature: u32) -> u32 {
        0
    }
    fn area_fire_and_forget(&mut self, _area: u32, _visual: u32, _at: Bits3) {}
    /// : the surfacemat.2da row of the highest walkmesh face at or below a metre above the point.
    fn surface_at(&mut self, _area: u32, at: Bits3) -> i32 {
        let [x, y, z] = at.map(f32::from_bits);
        let faces = self.scene.ground_faces();
        let mut best: Option<(f32, u32)> = None;
        for &(t, material) in faces.iter() {
            if let Some(h) = crate::combat_fx::vertical_hit(t, x, y)
                && h <= z + 1.0
                && best.is_none_or(|(b, _)| h > b)
            {
                best = Some((h, material));
            }
        }
        best.map_or(0, |(_, m)| m as i32)
    }
    fn int_at(&mut self, table: u32, row: i32, column: Column) -> i32 {
        let Some(t) = self.table(table) else { return 0 };
        cell(&t, row, column.name).and_then(|v| v.parse::<i32>().ok()).unwrap_or(0)
    }
    fn string_at(&mut self, table: u32, row: i32, column: Column) -> (u32, String) {
        let Some(t) = self.table(table) else { return (0, String::new()) };
        match cell(&t, row, column.name) {
            Some(v) => (1, v.to_string()),
            None => (0, String::new()),
        }
    }
    fn string_named(&mut self, table: u32, row: i32, column: &str) -> String {
        let Some(t) = self.table(table) else { return String::new() };
        cell(&t, row, column).unwrap_or("").to_string()
    }
    fn string_labelled(&mut self, table: u32, row: &str, column: &str) -> String {
        let Some(t) = self.table(table) else { return String::new() };
        let Some(r) = t.row_labels.iter().position(|l| l.eq_ignore_ascii_case(row)) else { return String::new() };
        cell(&t, r as i32, column).unwrap_or("").to_string()
    }
    fn float_at(&mut self, table: u32, row: i32, column: Column) -> f32 {
        let Some(t) = self.table(table) else { return 0.0 };
        cell(&t, row, column.name).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0)
    }
    fn float_named(&mut self, table: u32, row: i32, column: &str) -> (u32, f32) {
        let Some(t) = self.table(table) else { return (0, 0.0) };
        match cell(&t, row, column).and_then(|v| v.parse::<f32>().ok()) {
            Some(v) => (1, v),
            None => (0, 0.0),
        }
    }
    fn int_named(&mut self, table: u32, row: i32, column: &str) -> i32 {
        let Some(t) = self.table(table) else { return 0 };
        cell(&t, row, column).and_then(|v| v.parse::<i32>().ok()).unwrap_or(0)
    }
    fn base_item(&mut self, _base: u32) -> u32 {
        0
    }
    fn item_base_item(&mut self, _item: u32) -> u32 {
        0
    }
    fn play_one_shot(&mut self, resref: &str, at: Bits3, height: f32, group: u8, _a: u32, _b: u32, _c: f32, pitch: f32) {
        if resref.is_empty() {
            return;
        }
        let at = [f32::from_bits(at[0]), f32::from_bits(at[1]), (f64::from(f32::from_bits(at[2])) + f64::from(height)) as f32];
        self.note(format!("sound: {resref} at {at:?} (group {group:#x}, pitch {pitch})"));
        crate::sound_calls::push(crate::sound_calls::Call::OneShot { sound: resref.to_string(), at, group, pitch });
    }
    fn group_range(&mut self, _group: u8) -> (f32, f32) {
        (0.0, 0.0)
    }
    fn listener(&mut self) -> Bits3 {
        [self.dword(0x24), self.dword(0x28), self.dword(0x2c)]
    }
    fn spell(&mut self, _id: u32) -> u32 {
        0
    }
    fn unload_conjure_visual(&mut self, _cast: u32) {}
    fn unload_cast_visual(&mut self, _cast: u32) {}
    fn load_conjure_visual(&mut self, _cast: u32, _resrefs: [u32; 20], _creature: u32) {}
    fn cast_visual_frame(&mut self, _cast: u32, _ms: u32) {}
    fn item_possessor(&mut self, _item: u32, _creature: u32) {}
    fn power_item(&mut self, _item: u32, _a: u32, _b: u32, _c: u32, _d: u32) {}
    fn item_hide(&mut self, _object: u32) {}
    fn item_show(&mut self, _object: u32) {}
    fn hang_on_item(&mut self, _item: u32, _model: &str, _node: &str) {}
    fn operator_new(&mut self, _size: u32) -> u32 {
        EFFECT
    }
    /// CSWCVisualEffect's constructor (1): vfx_point.rs's effect.
    fn visual_effect(&mut self, block: u32, _arg: u32) -> u32 {
        self.effect = Some((None, crate::vfx_point::PointEffect::new()));
        block
    }
    /// LoadModel by resref: the model as an effects' instance.
    fn effect_load(&mut self, _effect: u32, resref: &str, _part: u32, _flags: u32) -> u32 {
        let mut host = crate::combat_fx::PointHost { scene: &mut *self.scene, me: None };
        let loaded = crate::vfx_point::Host::load_model(&mut host, resref);
        let me = host.me;
        if let Some((m, _)) = self.effect.as_mut() {
            *m = me;
        }
        u32::from(loaded)
    }
    fn effect_scene(&mut self, _effect: u32, _scene: u32) {}
    fn effect_position(&mut self, _effect: u32, at: Bits3) {
        let Some((me, mut e)) = self.effect.take() else { return };
        // The model put at the point first (the orientation SetPosition gives it keeps the translation).
        if let Some(i) = me {
            let t = glam::Vec3::from(at.map(f32::from_bits));
            let (s, r, _) = self.scene.instances[i].base.to_scale_rotation_translation();
            self.scene.instances[i].base = glam::Mat4::from_scale_rotation_translation(s, r, t);
        }
        let mut host = crate::combat_fx::PointHost { scene: &mut *self.scene, me };
        e.set_position(&mut host, at.map(f32::from_bits));
        self.effect = Some((me, e));
    }
    /// The effect turned as the creature faces (CSWCObject::SetOrientation's yaw and pitch of the vector).
    fn effect_orientation(&mut self, _effect: u32, v: Bits3) {
        let Some(q) = crate::combat_fx::bolt_orientation(v.map(f32::from_bits)) else { return };
        let mut host = self.point_host();
        crate::vfx_point::Host::orient(&mut host, q);
    }
    /// SetAnimation(1): the impact once; the effect joins the scene's effects at a point.
    fn effect_set_animation(&mut self, _effect: u32, arg: u32) {
        let Some((me, mut e)) = self.effect.take() else { return };
        let mut host = crate::combat_fx::PointHost { scene: &mut *self.scene, me };
        e.set_animation(&mut host, arg as u16);
        let at = e.position;
        self.note(format!("footstep visual (model instance {me:?}) at {at:?}, impact {} ms", e.timer));
        self.scene.combat_fx.points.push((me, e));
    }
    fn ignore_object(&mut self, _id: u32) {}
    /// The area scene's ray down the metre above the creature (rooms only): the highest walkmesh face between.
    fn scene_ray(&mut self, _scene: u32, from: Bits3, to: Bits3) -> (u32, Bits3) {
        let [x, y, top] = from.map(f32::from_bits);
        let bottom = f32::from_bits(to[2]);
        let faces = self.scene.ground_faces();
        let mut best: Option<f32> = None;
        for &(t, _) in faces.iter() {
            if let Some(h) = crate::combat_fx::vertical_hit(t, x, y)
                && (bottom..=top).contains(&h)
                && best.is_none_or(|b| h > b)
            {
                best = Some(h);
            }
        }
        match best {
            Some(z) => (1, [x.to_bits(), y.to_bits(), z.to_bits()]),
            None => (0, [0; 3]),
        }
    }
    fn internal_id(&mut self, _internal: u32, _a: u32) -> u32 {
        0
    }
    fn internal_creature(&mut self, _internal: u32, _id: u32) -> u32 {
        0
    }
}

impl Scene {
    /// Every creature's walk or run animation passing a "snd_Footstep" event (RegisterCallbacks hangs on
    /// it, whose work is ): the footstep, over the scene. Looked at each frame like the swing sounds.
    pub(crate) fn footstep_events(&mut self) {
        let creatures: Vec<usize> = (0..self.instances.len())
            .filter(|&i| self.instances[i].client.is_some() && self.instances[i].placed.object.is_some())
            .collect();
        for i in creatures {
            let inst = &self.instances[i];
            if inst.hidden {
                self.combat_fx.step_time.remove(&i);
                continue;
            }
            let Some(name) = inst.animations.first().cloned() else { continue };
            let Some(a) = crate::anim::find_animation(&inst.chain, &name) else { continue };
            if !a.events.iter().any(|e| e.name.eq_ignore_ascii_case("snd_footstep")) {
                self.combat_fx.step_time.remove(&i);
                continue;
            }
            let t = crate::scene::channel_time(inst.clock, a.length, inst.once);
            let last = self.combat_fx.step_time.get(&i).filter(|(n, _)| n.eq_ignore_ascii_case(&name)).map(|&(_, l)| l);
            let passed = |e: f32| match last {
                None => false,
                Some(l) if l <= t => e > l && e <= t,
                Some(l) => e > l || e <= t,
            };
            let steps = a.events.iter().filter(|e| e.name.eq_ignore_ascii_case("snd_footstep") && passed(e.time)).count();
            self.combat_fx.step_time.insert(i, (name, t));
            for _ in 0..steps {
                let mut host = SceneCombat::new(self, i);
                crate::footstep_fx::footstep(&mut host);
                host.finish();
            }
        }
    }
}
