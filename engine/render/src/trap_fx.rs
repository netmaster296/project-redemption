//! The 'D' with BYTE 2 (a disarmed mine) is the same without the sound: RemoveFromRenderList and
//! AddFireAndForgetAnimation(0x15d), the trigger kept (`trap_disarmed`).
//!
//! The model is an effects' instance (combat_fx.rs `fx_spawn`) at the trigger. Only the messages client has the
//! trigger's 'A'; the default client draws no trap model and gets the explosion's sound alone.

use glam::{Mat4, Vec3};

use crate::client_anim::AnimBase;
use crate::object_anim::Table;
use crate::scene::Scene;
use crate::trigger_client::{AiStep, TriggerClient};

/// The looping animation for a detected/friendly mine (`0x27a0` -> `0x15e` `"detect"`, which raises
/// and illuminates the `fx_static` detection-radius bubble dome).
pub const DETECT_ANIMATION: u16 = 0x15e;
/// The looping animation for an undetected/hidden mine (`0x279f` -> `0x15b` `"default"`).
pub const DEFAULT_ANIMATION: u16 = 0x15b;
/// The animation the blast queues (AddFireAndForgetAnimation(0x15c) in ).
pub const BLAST_ANIMATION: u16 = 0x15c;
/// The animation a disarm (the 'D' BYTE 2) queues (AddFireAndForgetAnimation(0x15d)).
pub const DISARM_ANIMATION: u16 = 0x15d;
/// Play3DOneShotSound's priority group for the explosion (`push 0x16`).
pub const EXPLOSION_GROUP: u8 = 0x16;
/// The model the trigger's 'A' loads when traps.2da's Model cell does not read.
pub const DEFAULT_MODEL: &str = "v_mnfrag";

/// A trap trigger the client holds a model for: its standalone client state and the model's instance.
#[derive(Clone, Debug)]
pub struct TrapModel {
    pub trigger: u32,
    pub trap_type: u8,
    pub client: TriggerClient,
    pub instance: Option<usize>,
    /// The 'D' with BYTE 1 came (the explosion's sound played and the blast queued).
    pub exploded: bool,
    /// The 'D' with BYTE 2 came (the disarm's animation 0x15d queued).
    pub disarmed: bool,
    /// What the last AIUpdate did, to say once when it changes.
    pub said: Option<&'static str>,
}

/// traps.2da's Model and ExplosionSound of a row (None for a cell that does not read; the row 0xff is none).
pub fn trap_row(table: Option<&tsl_formats::twoda::TwoDA>, trap_type: u8) -> (Option<String>, Option<String>) {
    let Some(t) = table.filter(|_| trap_type != 0xff) else { return (None, None) };
    let cell = |c: &str| t.get(trap_type as usize, c).map(str::trim).filter(|v| !v.is_empty() && *v != "****").map(str::to_string);
    (cell("Model"), cell("ExplosionSound"))
}

/// The trigger's model as its anim base plays it (CSWCAnimBaseTrigger: GetAnimationName is animations.2da's
/// name of the number ServerToClientAnimation maps it to; Gob::PlayAnimation on the instance).
struct Gob<'a> {
    scene: &'a mut Scene,
    instance: Option<usize>,
    table: &'a Table,
}

impl Gob<'_> {
    fn name(&self, id: u16) -> String {
        self.table.name(crate::trigger_client::server_to_client(id)).to_string()
    }
}

impl AnimBase for Gob<'_> {
    fn has(&self, id: u16) -> bool {
        self.instance.is_some_and(|i| crate::anim::find_animation(&self.scene.instances[i].chain, &self.name(id)).is_some())
    }
    fn length_ms(&self, id: u16) -> f32 {
        let Some(i) = self.instance else { return 0.0 };
        crate::anim::find_animation(&self.scene.instances[i].chain, &self.name(id)).map_or(0.0, |a| a.length * 1000.0)
    }
    fn time_ms(&self, id: u16) -> f32 {
        let Some(i) = self.instance else { return 0.0 };
        let inst = &self.scene.instances[i];
        if inst.animations.first().is_some_and(|a| a.eq_ignore_ascii_case(&self.name(id))) { inst.clock * 1000.0 } else { 0.0 }
    }
    fn play(&mut self, id: u16, speed: f32, flags: u32, start: f32) {
        let Some(i) = self.instance else { return };
        let name = self.name(id);
        self.scene.fx_play(i, &name, flags & 1 != 0);
        self.scene.instances[i].rate = speed;
        self.scene.instances[i].clock = start;
    }
    fn overlay(&mut self, _id: u16, _speed: f32, _flags: u32) {}
}

impl Scene {
    fn anim_rows(&self) -> Table {
        self.animations.as_deref().map(Table::new).unwrap_or_else(|| Table::new(&tsl_formats::twoda::TwoDA::new(Vec::new())))
    }

    /// The 'A' of a trap trigger: traps.2da's Model of the row (v_mnfrag without one)
    /// loaded and attached to the scene at the middle of the outline's box. One log line.
    pub fn trap_model_add(&mut self, trigger: u32, trap_type: u8, corners: Vec<[f32; 3]>) {
        let traps = self.fx_res().and_then(|r| r.table("traps"));
        let (model, _) = trap_row(traps.as_deref(), trap_type);
        let model = model.unwrap_or_else(|| DEFAULT_MODEL.to_string());
        let mut client = TriggerClient::new(corners);
        client.update_position();
        let at = client.position;
        if let Some(old) = self.combat_fx.trap_models.iter().position(|t| t.trigger == trigger) {
            let t = self.combat_fx.trap_models.remove(old);
            if let Some(i) = t.instance {
                self.fx_release(i);
            }
        }
        let instance = self.fx_spawn(&model);
        client.anim.current = DEFAULT_ANIMATION;
        client.anim.looping = DEFAULT_ANIMATION;
        if let Some(i) = instance {
            self.instances[i].base = Mat4::from_translation(Vec3::from_array(at));
            self.instances[i].hidden = false;
            // Start undetected trap models in `"default"` (dome parked below floor at z = -7.004)
            // until the server sends `0x27a0` (`TRAP_SEEN` -> `"detect"`).
            self.fx_play(i, "default", false);
        }
        println!(
            "ui: trap: trigger {trigger:#x} (traps.2da row {trap_type}): model {model} {} at {:.2},{:.2},{:.2}",
            instance.map_or("did not load: nothing drawn".to_string(), |i| format!("drawn by instance {i}")),
            at[0],
            at[1],
            at[2]
        );
        self.combat_fx.trap_models.push(TrapModel { trigger, trap_type, client, instance, exploded: false, disarmed: false, said: None });
    }

    /// HandleServerToPlayerTriggerUpdate_Delete with BYTE 1 for the trap trigger `trigger` of traps.2da row
    /// `trap_type` at `at`: RemoveFromRenderList, the explosion's sound, the blast queued on the
    /// trigger's model when the client holds one (the default client holds none). One log line.
    pub fn trap_explodes(&mut self, trigger: u32, trap_type: u8, at: [f32; 3]) {
        let traps = self.fx_res().and_then(|r| r.table("traps"));
        let (_, sound) = trap_row(traps.as_deref(), trap_type);
        let held = self.combat_fx.trap_models.iter().position(|t| t.trigger == trigger);
        let at = held.map_or(at, |k| self.combat_fx.trap_models[k].client.position);
        let heard = match &sound {
            Some(s) if crate::sound_calls::enabled() => {
                crate::sound_calls::push(crate::sound_calls::Call::OneShot { sound: s.clone(), at, group: EXPLOSION_GROUP, pitch: 0.0 });
                format!("ExplosionSound {s} played at it (Play3DOneShotSound, group {EXPLOSION_GROUP:#x})")
            }
            Some(s) => format!("ExplosionSound {s}: the viewer's sound is off (no --sound), not played"),
            None => format!("traps.2da row {trap_type} has no ExplosionSound: none played"),
        };
        let shown = match held {
            Some(k) => {
                let table = self.anim_rows();
                let mut t = self.combat_fx.trap_models.remove(k);
                {
                    let mut gob = Gob { scene: self, instance: t.instance, table: &table };
                    // Ensure AnimationUpdate can pop BLAST_ANIMATION even on a mine that never played
                    // a looping "default"/"detect" clip (e.g. undetected floor mine or placeable mine).
                    if t.client.anim.current == 0 {
                        t.client.anim.current = DEFAULT_ANIMATION;
                        t.client.anim.looping = DEFAULT_ANIMATION;
                    }
                    t.client.anim.add_fire_forget(BLAST_ANIMATION, &mut gob);
                    t.client.animation_update(&mut gob, &table);
                }
                t.exploded = true;
                let queued = t.client.anim.queue.last().map_or(0, |q| q.time);
                let name = table.name(crate::trigger_client::server_to_client(BLAST_ANIMATION)).to_string();
                self.combat_fx.trap_models.push(t);
                format!("animation {BLAST_ANIMATION:#x} ({name}, {queued} ms) queued on its model")
            }
            None => "the client holds no model for it (the default client draws no trap model)".to_string(),
        };
        println!("ui: trap: trigger {trigger:#x} (traps.2da row {trap_type}) explodes at {:.2},{:.2},{:.2}: {heard}; {shown}", at[0], at[1], at[2]);
    }

    /// HandleServerToPlayerTriggerUpdate_Delete with BYTE 2 for the trap trigger `trigger` (a disarmed mine: the
    /// server's AIActionDisarmMine ends with SetFadeOutTime(2)): RemoveFromRenderList and
    /// AddFireAndForgetAnimation(0x15d) (animations.2da's "deactivate" for the mine), no sound, the trigger kept. The
    /// animation is queued where AnimationUpdate leaves it, as the blast is (`trap_explodes`). One log line.
    pub fn trap_disarmed(&mut self, trigger: u32) {
        let held = self.combat_fx.trap_models.iter().position(|t| t.trigger == trigger);
        if let Some(k) = held
            && (self.combat_fx.trap_models[k].disarmed || self.combat_fx.trap_models[k].exploded)
        {
            return;
        }
        let shown = match held {
            Some(k) => {
                let table = self.anim_rows();
                let mut t = self.combat_fx.trap_models.remove(k);
                {
                    let mut gob = Gob { scene: self, instance: t.instance, table: &table };
                    if t.client.anim.current == 0 {
                        t.client.anim.current = DEFAULT_ANIMATION;
                        t.client.anim.looping = DEFAULT_ANIMATION;
                    }
                    t.client.anim.add_fire_forget(DISARM_ANIMATION, &mut gob);
                    t.client.animation_update(&mut gob, &table);
                }
                t.disarmed = true;
                let queued = t.client.anim.queue.last().map_or(0, |q| q.time);
                let name = table.name(crate::trigger_client::server_to_client(DISARM_ANIMATION)).to_string();
                self.combat_fx.trap_models.push(t);
                format!("animation {DISARM_ANIMATION:#x} ({name}, {queued} ms) queued on its model")
            }
            None => "the client holds no model for it (the default client draws no trap model)".to_string(),
        };
        println!("ui: trap: trigger {trigger:#x} is disarmed: no sound; {shown}");
    }

    /// True if `trigger` is already playing its explosion or disarm animation.
    pub fn trap_is_finishing(&self, trigger: u32) -> bool {
        self.combat_fx
            .trap_models
            .iter()
            .any(|t| t.trigger == trigger && (t.exploded || t.disarmed))
    }

    /// The 'D' with any BYTE but 1 and 2: the trigger deleted from the game object array, its model with it. Whether
    /// the client held one.
    pub fn trap_model_delete(&mut self, trigger: u32) -> bool {
        let Some(k) = self.combat_fx.trap_models.iter().position(|t| t.trigger == trigger) else { return false };
        let t = self.combat_fx.trap_models.remove(k);
        if let Some(i) = t.instance {
            self.fx_release(i);
        }
        println!("ui: trap: trigger {trigger:#x}'s model removed with the trigger (its 'D': CGameObjectArray::Delete and the destructor)");
        true
    }

    /// Each trap trigger's AIUpdate with the frame's whole milliseconds: AnimationUpdate over the
    /// standalone client state, and the deletion it flags. One line when what it does changes.
    pub(crate) fn trap_models_frame(&mut self, ms: u32) {
        if self.combat_fx.trap_models.is_empty() {
            return;
        }
        let table = self.anim_rows();
        let mut models = std::mem::take(&mut self.combat_fx.trap_models);
        models.retain_mut(|t| {
            let step = t.client.ai_update(ms);
            let said: &'static str = match step {
                AiStep::Update => {
                    let mut gob = Gob { scene: self, instance: t.instance, table: &table };
                    t.client.animation_update(&mut gob, &table);
                    if !t.exploded && !t.disarmed {
                        "updated"
                    } else if t.client.anim.queue.is_empty() {
                        if t.disarmed { "the disarm plays" } else { "the blast plays" }
                    } else if t.disarmed && !t.exploded {
                        "the disarm stays queued: AnimationUpdate takes the queue only while the animation shown loops, and the trigger shows animation 0, animations.2da's \"walk\", neither Looping nor FireForget; the model keeps its pose"
                    } else {
                        "the blast stays queued: AnimationUpdate takes the queue only while the animation shown loops, and the trigger shows animation 0, animations.2da's \"walk\", neither Looping nor FireForget; the model keeps its pose"
                    }
                }
                AiStep::Wait => "flagged for deletion, its 500 ms counting down",
                AiStep::Delete => {
                    if let Some(i) = t.instance.take() {
                        self.fx_release(i);
                    }
                    println!("ui: trap: trigger {:#x} deleted after its animation", t.trigger);
                    return false;
                }
            };
            if (t.exploded || t.disarmed) && t.said != Some(said) {
                println!("ui: trap: trigger {:#x}: {said}", t.trigger);
            }
            t.said = Some(said);
            true
        });
        models.append(&mut self.combat_fx.trap_models);
        self.combat_fx.trap_models = models;
    }

    /// Mirrors the server trigger's visibility animation (`TRAP_SEEN = 0x27a0 -> 0x15e "detect"`
    /// `TRAP_HIDDEN = 0x279f -> 0x15b "default"`) onto the held trap model instance, matching
    /// `CSWCTrigger::AIUpdate`'s `ClientServerSync`. Playing `"detect"` lifts
    /// the mine's `fx_static` dome meshes from `z = -7.004` to `z = 0` with `alpha = 1.0` and
    /// orange-red `selfillumcolor`, showing the vanilla mine bubble.
    pub fn trap_model_sync_animation(&mut self, trigger: u32, server_anim: u16) -> bool {
        let client_anim = crate::trigger_client::server_to_client(server_anim);
        let clip = match client_anim {
            DETECT_ANIMATION => "detect",
            DEFAULT_ANIMATION => "default",
            _ => return false,
        };
        let Some(k) = self.combat_fx.trap_models.iter().position(|t| t.trigger == trigger) else {
            return false;
        };
        if self.combat_fx.trap_models[k].exploded || self.combat_fx.trap_models[k].disarmed {
            return false;
        }
        if self.combat_fx.trap_models[k].client.anim.current == client_anim {
            return false;
        }
        self.combat_fx.trap_models[k].client.anim.current = client_anim;
        self.combat_fx.trap_models[k].client.anim.looping = client_anim;
        if let Some(i) = self.combat_fx.trap_models[k].instance {
            self.fx_play(i, clip, false);
        }
        true
    }

    /// The held trap trigger's position and trap type, when the client holds a model for it.
    pub fn trap_model_position(&self, trigger: u32) -> Option<[f32; 3]> {
        self.combat_fx.trap_models.iter().find(|t| t.trigger == trigger).map(|t| t.client.position)
    }

    pub fn trap_model_type(&self, trigger: u32) -> Option<u8> {
        self.combat_fx.trap_models.iter().find(|t| t.trigger == trigger).map(|t| t.trap_type)
    }

    /// The trap models' instances (their "detonate" events fire the Explosion emitters: combat_fx.rs `fx_events`).
    pub(crate) fn trap_model_instances(&self) -> Vec<usize> {
        self.combat_fx.trap_models.iter().filter_map(|t| t.instance).collect()
    }

    /// Resolves a rendered trap model scene instance back to its trigger `ObjectId` for ray picking.
    pub fn trap_trigger_of_instance(&self, instance: usize) -> Option<u32> {
        self.combat_fx
            .trap_models
            .iter()
            .find(|t| t.instance == Some(instance) && !t.exploded && !t.disarmed)
            .map(|t| t.trigger)
    }

    /// Returns the rendered scene instance of a live trap trigger, if present.
    pub fn trap_instance_of(&self, trigger: u32) -> Option<usize> {
        self.combat_fx
            .trap_models
            .iter()
            .find(|t| t.trigger == trigger && !t.exploded && !t.disarmed)
            .and_then(|t| t.instance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn res() -> Option<crate::resources::Resources> {
        let game = crate::steam_install()?;
        crate::resources::Resources::new(&game, None, "swpc_tex_tpa").ok()
    }

    /// traps.2da as the install has it: row 3 (TRAP_FRAGMENTATION_MINE_MINOR, the prologue's mine) is v_mnfrag with
    /// cb_gr_fragment, row 0 (flash stun) v_mnstun with cb_gr_stun; 0xff names no row.
    #[test]
    fn the_trap_rows_give_the_model_and_the_explosion_sound() {
        let Some(mut res) = res() else { return };
        let t = res.table("traps").expect("traps.2da");
        assert_eq!(trap_row(Some(&t), 3), (Some("v_mnfrag".into()), Some("cb_gr_fragment".into())));
        assert_eq!(trap_row(Some(&t), 0), (Some("v_mnstun".into()), Some("cb_gr_stun".into())));
        assert_eq!(trap_row(Some(&t), 0xff), (None, None));
        assert_eq!(trap_row(None, 3), (None, None));
    }

    /// A Gob with v_mnfrag's lengths ("activate" 8.967 s), recording what it is asked to play.
    struct G(Vec<(u16, f32, u32)>);

    impl AnimBase for G {
        fn has(&self, _id: u16) -> bool {
            true
        }
        fn length_ms(&self, id: u16) -> f32 {
            if id == BLAST_ANIMATION { 8966.667 } else { 633.333 }
        }
        fn time_ms(&self, _id: u16) -> f32 {
            0.0
        }
        fn play(&mut self, id: u16, speed: f32, flags: u32, _start: f32) {
            self.0.push((id, speed, flags));
        }
        fn overlay(&mut self, _id: u16, _speed: f32, _flags: u32) {}
    }

    #[test]
    fn the_blast_queued_on_a_fresh_trap_model_is_never_taken() {
        let Some(mut res) = res() else { return };
        let animations = res.table("animations").expect("animations.2da");
        let table = Table::new(&animations);
        let map = crate::trigger_client::server_to_client;
        assert_eq!(table.name(map(BLAST_ANIMATION)), "activate");
        assert!(table.fire_and_forget(crate::object_anim::Kind::Trigger, BLAST_ANIMATION, map));
        assert_eq!(table.name(0), "walk");
        assert!(!table.looping(0, map) && !table.fire_and_forget(crate::object_anim::Kind::Trigger, 0, map));
        let mut gob = G(Vec::new());
        let mut c = TriggerClient::new(vec![[1.0, 1.0, 0.0], [3.0, 3.0, 0.0]]);
        assert_eq!(c.anim.current, 0);
        c.anim.add_fire_forget(BLAST_ANIMATION, &mut gob);
        assert_eq!(c.anim.queue.first().map(|q| (q.id, q.time, q.speed)), Some((BLAST_ANIMATION, 8966, 1.0)));
        // R2-50: fresh triggers at anim.current == 0 immediately pop queued blast animations so
        // undetected floor mines visually detonate and schedule deletion instead of hanging forever.
        assert_eq!(c.ai_update(33), AiStep::Update);
        c.animation_update(&mut gob, &table);
        assert_eq!(gob.0, vec![(BLAST_ANIMATION, 1.0, 1)]);
        assert!(c.anim.queue.is_empty());
        assert_eq!(c.anim.current, BLAST_ANIMATION);
        let mut deleted = false;
        for _ in 0..600 {
            if c.ai_update(33) == AiStep::Delete {
                deleted = true;
                break;
            }
            c.animation_update(&mut gob, &table);
        }
        assert!(c.deleting && deleted, "blast must finish and delete the trigger");
    }

    /// The disarm's animation is queued the way the blast is: a fire-and-forget row of the
    /// install's animations.2da, popped immediately on a fresh trigger (R2-50).
    #[test]
    fn the_disarm_queued_on_a_fresh_trap_model_is_never_taken() {
        let Some(mut res) = res() else { return };
        let animations = res.table("animations").expect("animations.2da");
        let table = Table::new(&animations);
        let map = crate::trigger_client::server_to_client;
        assert_eq!(table.name(map(DISARM_ANIMATION)), "deactivate");
        assert!(table.fire_and_forget(crate::object_anim::Kind::Trigger, DISARM_ANIMATION, map));
        let mut gob = G(Vec::new());
        let mut c = TriggerClient::new(vec![[1.0, 1.0, 0.0], [3.0, 3.0, 0.0]]);
        c.anim.add_fire_forget(DISARM_ANIMATION, &mut gob);
        assert_eq!(c.anim.queue.first().map(|q| (q.id, q.speed)), Some((DISARM_ANIMATION, 1.0)));
        assert_eq!(c.ai_update(33), AiStep::Update);
        c.animation_update(&mut gob, &table);
        assert_eq!(gob.0, vec![(DISARM_ANIMATION, 1.0, 1)]);
        assert!(c.anim.queue.is_empty());
        let mut deleted = false;
        for _ in 0..600 {
            if c.ai_update(33) == AiStep::Delete {
                deleted = true;
                break;
            }
            c.animation_update(&mut gob, &table);
        }
        assert!(c.deleting && deleted, "disarm must finish and delete the trigger");
    }

    #[test]
    fn trap_sync_animation_switches_detect_and_default_without_overriding_blast() {
        let mut scene = Scene::blank();
        scene.combat_fx.trap_models.push(TrapModel {
            trigger: 0x42,
            trap_type: 16,
            client: TriggerClient::new(vec![[0.0; 3]]),
            instance: None,
            exploded: false,
            disarmed: false,
            said: None,
        });
        // Server TRAP_SEEN (0x27a0) maps to client 0x15e ("detect", looping).
        assert!(scene.trap_model_sync_animation(0x42, 0x27a0));
        assert_eq!(scene.combat_fx.trap_models[0].client.anim.current, DETECT_ANIMATION);
        assert_eq!(scene.combat_fx.trap_models[0].client.anim.looping, DETECT_ANIMATION);
        // Repeating the same animation is a no-op.
        assert!(!scene.trap_model_sync_animation(0x42, 0x27a0));
        // Server TRAP_HIDDEN (0x279f) maps back to 0x15b ("default", looping).
        assert!(scene.trap_model_sync_animation(0x42, 0x279f));
        assert_eq!(scene.combat_fx.trap_models[0].client.anim.current, DEFAULT_ANIMATION);
        // Unrelated animations (e.g., PAUSE 0x2711) are ignored.
        assert!(!scene.trap_model_sync_animation(0x42, 0x2711));
        // Once exploded or disarmed, sync does not overwrite the fire-and-forget animation.
        scene.combat_fx.trap_models[0].exploded = true;
        assert!(!scene.trap_model_sync_animation(0x42, 0x27a0));
    }

    #[test]
    fn trap_trigger_of_instance_maps_only_live_traps() {
        let mut scene = Scene::blank();
        scene.combat_fx.trap_models.push(TrapModel {
            trigger: 0x78,
            trap_type: 0,
            client: TriggerClient::new(vec![[0.0; 3]]),
            instance: Some(9),
            exploded: false,
            disarmed: false,
            said: None,
        });
        assert_eq!(scene.trap_trigger_of_instance(9), Some(0x78));
        assert_eq!(scene.trap_instance_of(0x78), Some(9));
        scene.combat_fx.trap_models[0].disarmed = true;
        assert_eq!(scene.trap_trigger_of_instance(9), None);
        assert_eq!(scene.trap_instance_of(0x78), None);
    }
}
