//! In the install no spell has a conjure visual or a conjure sound, and only casthandvisual is
//! filled (v_fpush_cas; v_con_dark and v_con_light don't exist in KOTOR II's models).

/// What the class asks of the scene: Gobs (NewCAurObject), attached to the creature's model's
/// nodes, animated, freed.
pub trait Host {
    type Gob: Copy + PartialEq;
    /// NewCAurObject(model, kind) ("conjurevisual", "conjuregroundvisual", "castvisual",
    /// "castgroundvisual"); None when it isn't made.
    fn new_gob(&mut self, model: &str, kind: &str) -> Option<Self::Gob>;
    /// The Gob attached to the creature's model's node (dispatch table with the model's
    /// lookup of the node).
    fn attach(&mut self, gob: Self::Gob, node: &str);
    /// Gob::PlayAnimation with speed 1: once (flag 1) or looping.
    fn play(&mut self, gob: Self::Gob, name: &str, once: bool);
    /// The Gob detached (dispatch table (0, 0, 0)) and deleted.
    fn remove(&mut self, gob: Self::Gob);
    /// The creature's "handconjure" node, else its position.
    fn hand(&self) -> [f32; 3];
    /// CExoSound::Play3DOneShotSound at a point raised 1.5, priority group 13.
    fn sound(&mut self, _resref: &str, _at: [f32; 3]) {}
}

/// The spell's visuals and sounds as the loaders take them (resrefs; empty: none).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Visuals {
    pub head: String,
    pub hand: String,
    pub ground: String,
}

/// A CSWCSpellCastVisual: the Gobs and the timers.
#[derive(Clone, Debug, PartialEq)]
pub struct CastVisual<G> {
    pub conjure: [Option<G>; 3],
    pub cast: [Option<G>; 3],
    pub conjure_ms: u32,
    pub cast_ms: u32,
    pub running: bool,
    pub faded: [bool; 3],
}

impl<G> Default for CastVisual<G> {
    fn default() -> CastVisual<G> {
        CastVisual { conjure: [None, None, None], cast: [None, None, None], conjure_ms: 0, cast_ms: 0, running: false, faded: [false; 3] }
    }
}

/// The nodes the head, hand and ground visuals hang on.
const NODES: [&str; 3] = ["headconjure", "handconjure", "root"];

impl<G: Copy + PartialEq> CastVisual<G> {
    /// CSWCSpellCastVisual::CSWCSpellCastVisual: all zero.
    pub fn new() -> CastVisual<G> {
        CastVisual::default()
    }

    /// UnloadConjureVisual: each conjure Gob detached and deleted.
    pub fn unload_conjure_visual<H: Host<Gob = G> + ?Sized>(&mut self, host: &mut H) {
        for slot in &mut self.conjure {
            if let Some(g) = slot.take() {
                host.remove(g);
            }
        }
    }

    /// UnloadCastVisual: each cast Gob detached and deleted.
    pub fn unload_cast_visual<H: Host<Gob = G> + ?Sized>(&mut self, host: &mut H) {
        for slot in &mut self.cast {
            if let Some(g) = slot.take() {
                host.remove(g);
            }
        }
    }

    /// (the creature's destructor): both unloaded.
    pub fn unload<H: Host<Gob = G> + ?Sized>(&mut self, host: &mut H) {
        self.unload_conjure_visual(host);
        self.unload_cast_visual(host);
    }

    /// LoadConjureVisual: the old conjure visuals unloaded; each visual named makes a
    /// "conjurevisual" Gob (the ground one "conjuregroundvisual") whose "donefade" event marks it
    /// attached to its node, "conjure01" looping; then the two sounds (the vfx
    /// sound and the gender's) once at the hand.
    pub fn load_conjure_visual<H: Host<Gob = G> + ?Sized>(&mut self, host: &mut H, visuals: &Visuals, sounds: [&str; 2]) {
        self.unload_conjure_visual(host);
        for (k, model) in [&visuals.head, &visuals.hand, &visuals.ground].into_iter().enumerate() {
            if model.is_empty() {
                continue;
            }
            let kind = if k == 2 { "conjuregroundvisual" } else { "conjurevisual" };
            if let Some(g) = host.new_gob(model, kind) {
                self.conjure[k] = Some(g);
                self.faded[k] = false;
                host.attach(g, NODES[k]);
                host.play(g, "conjure01", false);
            }
        }
        let at = host.hand();
        for s in sounds {
            if !s.is_empty() {
                host.sound(s, at);
            }
        }
    }

    /// LoadCastVisual: the old cast visuals unloaded; each visual named makes a
    /// "castvisual" Gob ("castgroundvisual" for the ground) on its node playing "cast01" once
    /// then the conjure Gobs (hand, head, ground) play "fade" once.
    pub fn load_cast_visual<H: Host<Gob = G> + ?Sized>(&mut self, host: &mut H, visuals: &Visuals) {
        self.unload_cast_visual(host);
        for (k, model) in [&visuals.head, &visuals.hand, &visuals.ground].into_iter().enumerate() {
            if model.is_empty() {
                continue;
            }
            let kind = if k == 2 { "castgroundvisual" } else { "castvisual" };
            if let Some(g) = host.new_gob(model, kind) {
                self.cast[k] = Some(g);
                host.attach(g, NODES[k]);
                host.play(g, "cast01", true);
            }
        }
        for k in [1, 0, 2] {
            if let Some(g) = self.conjure[k] {
                host.play(g, "fade", true);
            }
        }
    }

    pub fn done_fade(&mut self, gob: G) {
        for k in 0..3 {
            if self.conjure[k] == Some(gob) {
                self.faded[k] = true;
            }
        }
    }

    /// each frame with its milliseconds: the faded conjure Gobs go; while the
    /// timers run, the conjure one counts down first and at 0 unloads the conjure visuals, then
    /// the cast one, which at 0 unloads the cast visuals and stops.
    pub fn frame<H: Host<Gob = G> + ?Sized>(&mut self, host: &mut H, ms: u32) {
        for k in 0..3 {
            if self.faded[k]
                && let Some(g) = self.conjure[k].take()
            {
                host.remove(g);
            }
        }
        if !self.running {
            return;
        }
        if self.conjure_ms == 0 && self.cast_ms == 0 {
            self.running = false;
        } else if self.conjure_ms == 0 {
            if ms < self.cast_ms {
                self.cast_ms -= ms;
            } else {
                self.unload_cast_visual(host);
                self.cast_ms = 0;
                self.running = false;
            }
        } else if ms < self.conjure_ms {
            self.conjure_ms -= ms;
        } else {
            self.unload_conjure_visual(host);
            self.conjure_ms = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Test {
        made: u32,
        log: Vec<String>,
    }

    impl Host for Test {
        type Gob = u32;
        fn new_gob(&mut self, model: &str, kind: &str) -> Option<u32> {
            self.made += 1;
            self.log.push(format!("new {} {model} {kind}", self.made));
            Some(self.made)
        }
        fn attach(&mut self, gob: u32, node: &str) {
            self.log.push(format!("attach {gob} {node}"));
        }
        fn play(&mut self, gob: u32, name: &str, once: bool) {
            self.log.push(format!("play {gob} {name} {once}"));
        }
        fn remove(&mut self, gob: u32) {
            self.log.push(format!("remove {gob}"));
        }
        fn hand(&self) -> [f32; 3] {
            [0.0; 3]
        }
        fn sound(&mut self, resref: &str, _at: [f32; 3]) {
            self.log.push(format!("sound {resref}"));
        }
    }

    #[test]
    fn the_cast_visual_lives_ten_seconds_after_the_cast() {
        // sets both timers to 5000 at the cast animation's start; the cast message
        // loads the visuals and starts them; spends the conjure's 5000 ms
        // then the cast's, and unloads the cast visuals at its end.
        let mut h = Test::default();
        let mut c: CastVisual<u32> = CastVisual::new();
        c.conjure_ms = 5000;
        c.cast_ms = 5000;
        c.load_cast_visual(&mut h, &Visuals { hand: "v_fpush_cas".to_string(), ..Default::default() });
        c.running = true;
        assert_eq!(h.log, ["new 1 v_fpush_cas castvisual", "attach 1 handconjure", "play 1 cast01 true"]);
        for _ in 0..4 {
            c.frame(&mut h, 1000);
        }
        assert_eq!((c.conjure_ms, c.cast_ms), (1000, 5000));
        c.frame(&mut h, 1200);
        assert_eq!((c.conjure_ms, c.cast_ms, c.cast[1]), (0, 5000, Some(1)));
        c.frame(&mut h, 4999);
        assert_eq!(c.cast_ms, 1);
        c.frame(&mut h, 16);
        assert_eq!((c.cast[1], c.running), (None, false));
        assert_eq!(h.log.last().unwrap(), "remove 1");
    }

    #[test]
    fn conjure_visuals_fade_at_the_cast() {
        // LoadConjureVisual: "conjure01" looping on each node, the sounds at the hand; the cast
        // fades them (hand, head, ground) and a faded one goes at the next frame.
        let mut h = Test::default();
        let mut c: CastVisual<u32> = CastVisual::new();
        let v = Visuals { head: "a".to_string(), hand: "b".to_string(), ground: "c".to_string() };
        c.load_conjure_visual(&mut h, &v, ["s1", ""]);
        assert_eq!(h.log[..4], ["new 1 a conjurevisual", "attach 1 headconjure", "play 1 conjure01 false", "new 2 b conjurevisual"]);
        assert!(h.log.contains(&"new 3 c conjuregroundvisual".to_string()));
        assert_eq!(h.log.last().unwrap(), "sound s1");
        h.log.clear();
        c.load_cast_visual(&mut h, &Visuals::default());
        assert_eq!(h.log, ["play 2 fade true", "play 1 fade true", "play 3 fade true"]);
        c.done_fade(2);
        h.log.clear();
        c.frame(&mut h, 16);
        assert_eq!(h.log, ["remove 2"]);
        assert_eq!(c.conjure, [Some(1), None, Some(3)]);
        // Not running: the timers stay.
        c.conjure_ms = 50;
        c.frame(&mut h, 16);
        assert_eq!(c.conjure_ms, 50);
        c.unload(&mut h);
        assert_eq!(c.conjure, [None, None, None]);
    }
}
