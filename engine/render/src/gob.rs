//! Channel flags (Gob::PlayAnimation's third argument): 1 played once, 2 no blend in (weight 1 at
//! once), 4 "loop" events, 8 an overlay (the LookAt's, the talking layer), 0x10 keep the older
//! channel and take its time, 0x20 queued (waits under the others for its turn), 0x40 never reuse
//! a channel of the same name, 0x80 stop it, 0x100 report its keys ("ReportKey"), 0x200 a key
//! window, 0x400 let it end (fades out).

// The transcriptions keep the game's `* -1.0` and its compare order (they decide what a NaN or a
// signed zero gives).
#![allow(clippy::neg_multiply, clippy::neg_cmp_op_on_partial_ord)]

use crate::particles::x87::{self, Q4, V3, w};

/// (1 in the image, never written): a quaternion whose w is 1 or -1 turns nothing.
pub const UNIT_SHORTCUT: bool = true;

// ---------------------------------------------------------------------------------------------
// Part::GetWorld and Part::GetLocal.

/// A part's own transform: Part +8 position, orientation (w, x, y, z), scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartXf {
    pub position: V3,
    pub orientation: Q4,
    pub scale: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GobXf {
    pub position: V3,
    pub orientation: Q4,
    pub scale: f32,
}

/// The product GetWorld and GetLocal write out inline: `acc · q` with each component summed on
/// the stack in the game's order and stored (src/particles/x87.rs `turn_by`).
fn product(q: Q4, acc: Q4) -> Q4 {
    x87::turn_by(q, acc)
}

/// (-w, x, y, z): `w * -1.0`, stored.
fn negate_w(q: Q4) -> Q4 {
    [(w(q[0]) * -1.0) as f32, q[1], q[2], q[3]]
}

pub fn part_world(chain: &[PartXf], gob: Option<&GobXf>) -> (V3, Q4) {
    part_world_with(chain, gob, UNIT_SHORTCUT)
}

/// [`part_world`] with as given (`snap`: 1 in the game; the oracles run both).
pub fn part_world_with(chain: &[PartXf], gob: Option<&GobXf>, snap: bool) -> (V3, Q4) {
    let Some(first) = chain.first() else { return ([0.0; 3], [1.0, 0.0, 0.0, 0.0]) };
    let Some(gob) = gob else { return (first.position, first.orientation) };
    let mut p: V3 = [0.0; 3];
    let mut q: Q4 = [1.0, 0.0, 0.0, 0.0];
    for part in chain {
        p = x87::scale(part.scale, p);
        p = x87::rotate_unless_identity(snap, part.orientation, p);
        p = x87::add(p, part.position);
        q = product(part.orientation, q);
    }
    if gob.scale != 1.0 {
        p = x87::scale(gob.scale, p);
    }
    p = x87::rotate_unless_identity(snap, gob.orientation, p);
    p = x87::add(p, gob.position);
    q = product(gob.orientation, q);
    (p, q)
}

pub fn part_local(chain: &[PartXf], gob: Option<&GobXf>, position: V3, orientation: Q4) -> (V3, Q4) {
    let Some((part, parents)) = chain.split_first() else { return (position, orientation) };
    let (mut p, mut q) = (position, orientation);
    let mut divisor = 1.0f32;
    if let Some(parent) = parents.first() {
        (p, q) = part_local(parents, gob, p, q);
        divisor = parent.scale;
    } else if let Some(gob) = gob {
        let inverse = negate_w(gob.orientation);
        q = product(inverse, q);
        let inverse = negate_w(gob.orientation);
        p = x87::rotate_unless_identity(UNIT_SHORTCUT, inverse, x87::sub(p, gob.position));
        divisor = gob.scale;
    }
    let inverse = negate_w(part.orientation);
    q = product(inverse, q);
    p = x87::rotate_unless_identity(UNIT_SHORTCUT, inverse, x87::sub(p, part.position));
    let reciprocal = (1.0 / w(divisor)) as f32;
    (x87::scale(reciprocal, p), q)
}

// ---------------------------------------------------------------------------------------------
// Models and their animations.

/// An animation as the channel code reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimDesc {
    /// Animation +8.
    pub name: String,
    pub length: f32,
    pub transition: f32,
    pub events: Vec<(f32, String)>,
}

/// A model as the lookups read it.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelDesc {
    pub animations: Vec<AnimDesc>,
    /// : an index into the same list.
    pub supermodel: Option<usize>,
    /// : the animation scale.
    pub scale: f32,
}

/// An animation: (model, index in its list).
pub type AnimId = (usize, usize);

/// The models a Gob's channels come from (its model and supermodels, its second model).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Models(pub Vec<ModelDesc>);

/// `_stricmp` as the CRT runs it in the "C" locale: ASCII letters folded to lower case.
pub fn stricmp_eq(a: &str, b: &str) -> bool {
    a.as_bytes().eq_ignore_ascii_case(b.as_bytes())
}

impl Models {
    pub fn anim(&self, id: AnimId) -> &AnimDesc {
        &self.0[id.0].animations[id.1]
    }

    /// : the first animation of that name in the model's
    /// list, else the supermodel's search; a model without a supermodel falls back to its own
    /// "default" (only the last model of the chain does).
    pub fn find(&self, model: usize, name: &str) -> Option<AnimId> {
        let mut at = model;
        let mut steps = 0;
        loop {
            let m = self.0.get(at)?;
            if let Some(i) = m.animations.iter().position(|a| stricmp_eq(&a.name, name)) {
                return Some((at, i));
            }
            match m.supermodel {
                Some(s) => at = s,
                None => return m.animations.iter().position(|a| stricmp_eq(&a.name, "default")).map(|i| (at, i)),
            }
            steps += 1;
            if steps > self.0.len() {
                return None;
            }
        }
    }

    /// : 1 times the
    /// animation scale of each model up the chain before the one that holds it, each
    /// product stored.
    pub fn channel_scale(&self, model: usize, anim: AnimId) -> f32 {
        let mut scale = 1.0f32;
        let mut at = Some(model);
        let mut steps = 0;
        while let Some(m) = at {
            if m == anim.0 || steps > self.0.len() {
                break;
            }
            scale = (w(scale) * w(self.0[m].scale)) as f32;
            at = self.0[m].supermodel;
            steps += 1;
        }
        scale
    }
}

// ---------------------------------------------------------------------------------------------
// Channels.

/// Gob::virtual method's key window (the 0x34-byte record's tail).
#[derive(Clone, Debug, PartialEq)]
pub struct KeyWindow {
    pub length: f32,
    /// : the animation times AnimateHierarchy is given (each of virtual method's fourth
    /// argument times the animation's length, stored).
    pub times: Vec<f32>,
    /// : the marks Gob::Animate searches with `time / length` (virtual method's third
    /// argument, copied): the first mark not under it picks the pair of times, and its place
    /// between the two marks the weight.
    pub values: Vec<f32>,
}

/// One channel record.
#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    /// Whom it is, to follow it in a test.
    pub id: u32,
    /// +0.
    pub anim: AnimId,
    /// +4.
    pub speed: f32,
    /// +8.
    pub flags: u32,
    pub last: f32,
    pub time: f32,
    pub weight: f32,
    pub transition: f32,
    pub scale: f32,
    pub done: u32,
    pub window: Option<KeyWindow>,
}

impl Channel {
    /// : speed 1, weight 1, scale 1, the rest 0.
    pub fn new(id: u32, anim: AnimId) -> Channel {
        Channel { id, anim, speed: 1.0, flags: 0, last: 0.0, time: 0.0, weight: 1.0, transition: 0.0, scale: 1.0, done: 0, window: None }
    }

    /// (the 0x34-byte record): the times are `fractions[i] * anim.length` (stored)
    /// the values copied, the window's length as given.
    pub fn with_window(id: u32, anim: AnimId, anim_length: f32, values: &[f32], fractions: &[f32], length: f32) -> Channel {
        let times = fractions.iter().map(|&f| (w(f) * w(anim_length)) as f32).collect();
        Channel { window: Some(KeyWindow { length, times, values: values.to_vec() }), ..Channel::new(id, anim) }
    }
}

/// What the channel code reaches outside the Gob's record.
pub trait ChannelHost {
    /// Gob::virtual method(name, 0): the event hooks of "start…", "done…"
    /// "loop…", and of the animation's own events as finds them.
    fn event(&mut self, name: &str);
    /// AnimateHierarchy(root part, the animation's root node, from, to, weight, 0) with the
    /// globals the controller readers take: (the channel's scale) and, for a
    /// channel with flag 0x100, the report.
    fn animate_hierarchy(&mut self, anim: AnimId, from: f32, to: f32, weight: f32, scale: f32, report: Option<(u32, f32)>);
    /// The LookAtAnimation is deleted (its scalar deleting destructor).
    fn look_at_deleted(&mut self) {}
    /// A channel record is freed.
    fn freed(&mut self, _id: u32) {}
    /// A key window channel's two arrays are freed
    /// before its record, when Gob::Animate drops it done.
    fn freed_window(&mut self, _id: u32) {}
    /// Whether the Gob is still there: Gob::Animate's guard (a safe pointer on the
    /// Gob that its destructor clears) asked before each channel, since an event hook or the
    /// behaviour may delete the Gob.
    fn alive(&mut self) -> bool {
        true
    }
}

/// What the Gob holds for its animation (the fields the channel code reads and writes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GobAnim {
    pub channels: Vec<Channel>,
    pub model: usize,
    /// (searched first).
    pub model2: Option<usize>,
    pub look_at: Option<Option<u32>>,
    /// The next channel id.
    pub next_id: u32,
    /// : seen last frame (Gob::Animate steps the channels only then, among others).
    pub seen: bool,
    /// : animated this frame.
    pub animated: bool,
    /// : has channels.
    pub has_channels: bool,
}

/// "%s%s" as the game's sprintf builds the event names.
fn named(prefix: &str, anim: &AnimDesc) -> String {
    format!("{prefix}{}", anim.name)
}

impl GobAnim {
    fn new_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    fn index_of(&self, id: u32) -> Option<usize> {
        self.channels.iter().rposition(|c| c.id == id)
    }

    /// : the last record that is this one leaves the list.
    fn remove(&mut self, id: u32) -> Option<Channel> {
        let i = self.index_of(id)?;
        Some(self.channels.remove(i))
    }

    /// The look-at's channel is this one: the look-at loses it and is deleted.
    fn drop_look_at_of(&mut self, id: u32, host: &mut impl ChannelHost) {
        if self.look_at == Some(Some(id)) {
            self.look_at = None;
            host.look_at_deleted();
        }
    }

    /// : the first channel from the bottom that is neither queued (0x20) nor an
    /// overlay (8).
    pub fn base_channel(&self) -> Option<usize> {
        self.channels.iter().position(|c| c.flags & 0x20 == 0 && c.flags & 8 == 0)
    }

    pub fn play_animation(&mut self, models: &Models, name: Option<&str>, speed: f32, flags: u32, start: f32, host: &mut impl ChannelHost) {
        let name = match name {
            Some(n) if !n.is_empty() && !stricmp_eq("NULL", n) => n,
            _ => {
                // Every channel freed from the top, the look-at deleted with its own.
                for i in (0..self.channels.len()).rev() {
                    let id = self.channels[i].id;
                    if self.look_at.is_some() && self.look_at == Some(Some(id)) {
                        self.look_at = None;
                        host.look_at_deleted();
                    }
                    host.freed(id);
                }
                self.channels.clear();
                return;
            }
        };
        let mut found: Option<Channel> = None;
        let mut found_index = None;
        if flags & 0x40 == 0
            && let Some(i) = self.channels.iter().rposition(|c| stricmp_eq(&models.anim(c.anim).name, name))
        {
            if flags & 0x400 != 0 {
                self.channels[i].flags |= 0x400;
                self.channels[i].flags |= 1;
                return;
            }
            found_index = Some(i);
        }
        if found_index.is_none() && stricmp_eq(name, "current") {
            found_index = self.base_channel();
        }
        if let Some(i) = found_index {
            let id = self.channels[i].id;
            found = self.remove(id);
        }
        if flags & 0x80 != 0 {
            if let Some(ch) = found {
                host.event(&named("done", models.anim(ch.anim)));
                self.drop_look_at_of(ch.id, host);
                host.freed(ch.id);
            }
            return;
        }
        let mut from = self.model;
        let mut anim = None;
        if let Some(m) = self.model2 {
            anim = models.find(m, name);
            from = m;
        }
        if anim.is_none() {
            anim = models.find(self.model, name);
            from = self.model;
        }
        let mut start = start;
        if start < 0.0 {
            start = 0.0;
        }
        if let Some(a) = anim {
            let length = models.anim(a).length;
            // the engine never leaves this loop for an animation of length 0 (or less) and a
            // start over it; this one stops there instead.
            while length < start && length > 0.0 {
                start = (w(start) - w(length)) as f32;
            }
        }
        let mut ch = match found {
            Some(ch) => ch,
            None => {
                let Some(a) = anim else { return };
                let id = self.new_id();
                let mut ch = Channel::new(id, a);
                let length = models.anim(a).length;
                if speed == 0.0 {
                    ch.time = 0.0;
                }
                if speed < 0.0 {
                    ch.time = (w(length) + 1e-7) as f32;
                }
                if 0.0 < speed {
                    ch.time = -1e-7f32;
                }
                if start != 0.0 {
                    ch.time = start;
                }
                if flags & 2 == 0 {
                    ch.weight = 0.0;
                    ch.transition = models.anim(a).transition;
                }
                ch
            }
        };
        // over the model the search found it from (an animation the search did
        // not find walks the whole chain: the engine would run off its end).
        ch.scale = models.channel_scale(from, anim.unwrap_or((usize::MAX, 0)));
        ch.done = 0;
        ch.speed = speed;
        ch.flags = flags;
        let mut at = 0;
        if ch.flags & 8 == 0 {
            while at < self.channels.len() && (self.channels[at].flags & 8 != 0 || (ch.flags & 0x20 == 0 && self.channels[at].flags & 0x20 != 0)) {
                at += 1;
            }
        } else {
            while at < self.channels.len() && self.channels[at].flags & 0x200 != 0 {
                at += 1;
            }
        }
        let anim_of = ch.anim;
        self.channels.insert(at, ch);
        if flags & 0x10 == 0 || self.channels.len() <= at + 1 {
            if flags & 8 == 0 && flags & 0x20 == 0 {
                while at + 1 < self.channels.len() {
                    let old = self.channels[at + 1].clone();
                    let text = named("done", models.anim(old.anim));
                    self.remove(old.id);
                    host.event(&text);
                    host.freed(old.id);
                }
                host.event(&named("start", models.anim(anim_of)));
            }
        } else {
            self.channels[at].time = self.channels[at + 1].time;
        }
    }

    pub fn current(&self, models: &Models, name: &str) -> (Option<u32>, f32, f32) {
        if let Some(c) = self.channels.iter().find(|c| stricmp_eq(&models.anim(c.anim).name, name)) {
            return (Some(c.id), c.time, models.anim(c.anim).length);
        }
        let mut anim = None;
        if let Some(m) = self.model2 {
            anim = models.find(m, name);
        }
        if anim.is_none() {
            anim = models.find(self.model, name);
        }
        (None, -1.0, anim.map_or(-1.0, |a| models.anim(a).length))
    }

    pub fn play_window(&mut self, models: &Models, name: &str, values: &[f32], fractions: &[f32], length: f32) -> Option<u32> {
        let a = models.find(self.model, name)?;
        let id = self.new_id();
        let anim = models.anim(a);
        let mut ch = Channel::with_window(id, a, anim.length, values, fractions, length);
        ch.time = 0.0;
        ch.weight = 0.0;
        ch.transition = anim.transition;
        ch.flags = 0x209;
        self.channels.insert(0, ch);
        Some(id)
    }

    /// Gob::virtual method: with a key window channel playing, PlayAnimation(name, 1
    /// 0x400, 0) lets the named one end.
    pub fn end_window(&mut self, models: &Models, name: Option<&str>, host: &mut impl ChannelHost) {
        if self.channels.iter().any(|c| c.flags & 0x200 != 0) {
            self.play_animation(models, name, 1.0, 0x400, 0.0, host);
        }
    }

    /// Gob::virtual method: flag bits set on the top channel.
    pub fn set_top_flags(&mut self, bits: u32) {
        if let Some(c) = self.channels.last_mut() {
            c.flags |= bits;
        }
    }

    /// Gob::virtual method: `bits` taken (subtracted) from the top channel's flags
    /// unless those are 0 or `bits` is.
    pub fn clear_top_flags(&mut self, bits: u32) {
        if let Some(c) = self.channels.last_mut()
            && c.flags != 0
            && bits != 0
        {
            c.flags = c.flags.wrapping_sub(bits);
        }
    }

    /// The channel stepping of Gob::Animate, once the Gob's gates
    /// let it run (see [`animate_gate`]): `apply` is local_19 (whether AnimateHierarchy runs).
    /// From the top channel down: a queued channel waits; the time moves by `dt * speed`; a loop
    /// wraps (a "loop…" event with flag 4), a channel played once holds its end and, ended or
    /// told to end, fades out at its transition's rate (2·dt/transition off, then dt/transition back on in the
    /// same frame; the channel under it, if queued, starts) until
    /// it is done, and goes the next frame with a "done…" event; a channel whose weight reaches 1
    /// drops every channel above it (unless an overlay). Each channel is then applied
    /// (AnimateHierarchy) and its events between the last time and this one fired.
    pub fn step_channels(&mut self, models: &Models, dt: f32, apply: bool, host: &mut impl ChannelHost) {
        self.seen = false;
        let mut i = self.channels.len();
        self.has_channels = !self.channels.is_empty();
        if i != 0 && self.channels[i - 1].flags & 0x20 != 0 {
            self.channels[i - 1].flags = self.channels[i - 1].flags.wrapping_sub(0x20);
            host.event(&named("start", models.anim(self.channels[i - 1].anim)));
        }
        loop {
            // : the guard, then the next channel down.
            if i == 0 || !host.alive() {
                return;
            }
            i -= 1;
            if i >= self.channels.len() {
                // The list shrank under the walk.
                continue;
            }
            if self.channels[i].flags & 0x20 != 0 {
                continue;
            }
            let mut ended_window = false;
            {
                let ch = &mut self.channels[i];
                ch.last = ch.time;
                ch.time = (w(dt) * w(ch.speed) + w(ch.time)) as f32;
            }
            let anim = models.anim(self.channels[i].anim).clone();
            // The compares as the game's `fcomp; test ah, mask; jp/jne` make them: a NaN takes the
            // branch an ordered "not less" (or "greater") would.
            if self.channels[i].flags & 1 == 0 {
                let ch = &mut self.channels[i];
                if ch.time < 0.0 && ch.speed <= 0.0 {
                    if ch.flags & 4 != 0 {
                        host.event(&named("loop", &anim));
                    }
                    let ch = &mut self.channels[i];
                    ch.time = (w(ch.time) + w(anim.length)) as f32;
                    if ch.time < 0.0 {
                        ch.time = 0.0;
                    }
                }
                let ch = &mut self.channels[i];
                if anim.length < ch.time && 0.0 <= ch.speed {
                    if ch.flags & 4 != 0 {
                        host.event(&named("loop", &anim));
                    }
                    let ch = &mut self.channels[i];
                    ch.time = (w(ch.time) - w(anim.length)) as f32;
                    if anim.length < ch.time {
                        ch.time = anim.length;
                    }
                }
            } else {
                if self.channels[i].done != 0 {
                    let ch = self.channels[i].clone();
                    let text = named("done", &anim);
                    self.remove(ch.id);
                    host.event(&text);
                    if ch.flags & 0x200 != 0 {
                        host.freed_window(ch.id);
                    }
                    host.freed(ch.id);
                    continue;
                }
                let mut ended;
                {
                    let ch = &mut self.channels[i];
                    if !(ch.time < 0.0) {
                        if ch.flags & 0x200 == 0 {
                            ended = false;
                            if anim.length < ch.time {
                                ch.time = anim.length;
                                ended = true;
                            }
                        } else {
                            let length = ch.window.as_ref().map_or(0.0, |k| k.length);
                            ended_window = length < ch.time;
                            if ended_window {
                                ch.transition = 0.5;
                                ch.time = length;
                            }
                            ended = ended_window;
                        }
                    } else {
                        ch.time = 0.0;
                        ended = true;
                    }
                    if ch.flags & 0x400 != 0 {
                        ended = true;
                    }
                }
                if ended {
                    if i > 0 && self.channels[i - 1].flags & 0x20 != 0 {
                        self.channels[i - 1].flags = self.channels[i - 1].flags.wrapping_sub(0x20);
                        host.event(&named("start", models.anim(self.channels[i - 1].anim)));
                    }
                    let ch = &mut self.channels[i];
                    let fall = if ch.transition <= 0.0 { 2.0 } else { w(dt) * 2.0 / w(ch.transition) };
                    ch.weight = (w(ch.weight) - fall) as f32;
                    if ch.weight <= 0.0 {
                        ch.weight = 0.0;
                        ch.done = 1;
                        if ch.transition == 0.0 {
                            ch.weight = 1.0;
                        }
                    }
                }
            }
            let (done, weight) = (self.channels[i].done, self.channels[i].weight);
            if done == 0 && weight < 1.0 {
                let ch = &mut self.channels[i];
                let rise = if ch.transition <= 0.0 { 1.0 } else { w(dt) / w(ch.transition) };
                ch.weight = (w(ch.weight) + rise) as f32;
                if 1.0 < ch.weight {
                    ch.weight = 1.0;
                    if ch.flags & 8 == 0 {
                        while i + 1 < self.channels.len() {
                            let id = self.channels[i + 1].id;
                            self.remove(id);
                            host.freed(id);
                        }
                    }
                }
            }
            let ch = self.channels[i].clone();
            let reverse = u32::from(ch.speed < 0.0);
            let report = (ch.flags & 0x100 != 0).then_some((reverse, anim.length));
            if ch.flags & 0x200 == 0 {
                if apply {
                    let from = (-100.0 - w(ch.last)) as f32;
                    host.animate_hierarchy(ch.anim, from, ch.time, ch.weight, ch.scale, report);
                    self.animated = true;
                }
            } else {
                let window = ch.window.clone().unwrap_or(KeyWindow { length: 0.0, times: Vec::new(), values: Vec::new() });
                let t = (w(ch.time) / w(window.length)) as f32;
                let n = window.values.len();
                let mut k = 0;
                while k < n && window.values[k] < t {
                    k += 1;
                }
                let fraction = if k == n {
                    0.0
                } else {
                    let before = |v: &[f32]| if k == 0 { f32::NAN } else { v[k - 1] };
                    ((w(t) - w(before(&window.values))) / (w(window.values[k]) - w(before(&window.values)))) as f32
                };
                if apply {
                    let at = |v: &[f32], j: usize| v.get(j).copied().unwrap_or(f32::NAN);
                    if !ended_window {
                        let from = if k == 0 { f32::NAN } else { at(&window.times, k - 1) };
                        host.animate_hierarchy(ch.anim, from, at(&window.times, k), fraction, ch.scale, report);
                    } else {
                        host.animate_hierarchy(ch.anim, -100.0, at(&window.times, k), ch.weight, ch.scale, report);
                    }
                    self.animated = true;
                }
            }
            for name in key_events(&anim.events, ch.last, ch.time, reverse) {
                host.event(&anim.events[name].1);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn animate_gate(dt: f32, model: bool, model_flags: u16, cutscene: bool, seen: bool, e8: u32, vf119: bool, vf115: bool, f8: u32) -> Option<bool> {
    let mut apply = true;
    // `fcomp 0.0; test ah, 0x41; jp`: a NaN frame time goes on like a positive one (`<=` is
    // false for a NaN).
    if dt <= 0.0 && model_flags & 0x10 == 0 {
        return None;
    }
    let go = !model
        || cutscene
        || seen
        || e8 != 0
        || model_flags & 1 != 0
        || model_flags & 0x40 != 0
        || vf119
        || model_flags & 8 != 0
        || vf115
        || model_flags & 0x10 != 0;
    if !go {
        if !vf115 && model_flags & 4 != 0 {
            apply = false;
        } else {
            return None;
        }
    }
    if f8 != 0 {
        apply = false;
    }
    Some(apply)
}

// ---------------------------------------------------------------------------------------------
// Gob::Animate whole.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnimateGlobals {
    pub on: bool,
    pub no_distance: bool,
    pub root_needs_channels: bool,
    pub box_after: bool,
    pub sphere_after: bool,
}

impl Default for AnimateGlobals {
    fn default() -> AnimateGlobals {
        AnimateGlobals { on: true, no_distance: false, root_needs_channels: true, box_after: false, sphere_after: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimScene {
    pub frame: u32,
    pub wind: bool,
    pub camera: [f32; 2],
}

/// The Gob's fields Gob::Animate reads and writes besides its channels ([`GobAnim`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnimateState {
    pub scene: Option<AnimScene>,
    /// : the scene frame the Gob last animated in (once a frame).
    pub frame: u32,
    pub wind_push: bool,
    pub wind_radius: f32,
    pub wind_third: f32,
    pub wind_strength: f32,
    pub position: V3,
    pub previous: V3,
    /// : a behaviour.
    pub behaviour: bool,
    pub model_flags: Option<u16>,
    /// (written): the camera distance the LOD reads, the larger of |dx| and |dy|.
    pub distance: f32,
    /// : a root part.
    pub root: bool,
    /// : 1 runs ProceduralAnimateHierarchy on the root (scrolling and jittered UVs).
    pub procedural: u8,
    /// The look-at's animation (its +8): Gob::Animate takes every channel playing it
    /// off the list when the look-at is done ([`GobAnim::look_at`] is the look-at and its
    /// channel).
    pub look_at_anim: Option<AnimId>,
    pub cutscene: bool,
    pub e8: u32,
    pub hidden: u32,
}

/// What Gob::Animate reaches outside the Gob, besides the channels' calls ([`ChannelHost`])
/// each in the game's order.
pub trait AnimateHost: ChannelHost {
    /// : the part flags the first frame computes ( set
    /// its own row).
    fn first_frame(&mut self);
    fn point_wind(&mut self, at: V3, radius: f32, strength: f32, third: f32);
    /// The behaviour's Control with the frame time (its answer is not read).
    fn behaviour_control(&mut self, dt: f32);
    /// The scene's dispatch table (a byte).
    fn scene_a8(&mut self) -> bool;
    fn vf111(&mut self) -> bool;
    fn vf115(&mut self) -> bool;
    fn vf119(&mut self) -> bool;
    fn procedural(&mut self);
    /// The look-at's dispatch table +4: still running.
    fn look_at_running(&mut self) -> bool;
    /// The look-at's Control.
    fn look_at_control(&mut self);
    /// The root part's Animate with the frame time.
    fn root_animate(&mut self, dt: f32);
    fn vf116(&mut self);
    fn vf117(&mut self);
}

impl GobAnim {
    /// - the wind push: AddPointSourceWind at the
    /// position with the radius and the strength (or for 0 the
    /// distance moved since last frame, `vector_magnitude(pos - prev)`, 1 unless under 1)
    /// - the behaviour's Control; a Gob it deleted stops there
    /// - a frame time of 0 or less stops a Gob whose model lacks flag 0x10
    /// - the camera distance, `max(|x - cx|, |y - cy|)` (0 without a scene or with
    /// - in a scene whose says no: without virtual method only model flag 0x10 goes on, and
    /// with flag 0x10 and virtual method false (asked again) nothing is applied
    /// - ProceduralAnimateHierarchy when is 1
    /// - the look-at: its Control while it runs; once done every channel playing its animation
    /// leaves the list (not freed), its own channel is freed and it is deleted
    /// - the gates of [`animate_gate`] (the virtuals asked in their order), the channels
    /// ([`GobAnim::step_channels`])
    /// - a Gob still there with a root part: outside a scene, or without channels
    /// only with model flag 0x10: the root's Animate, virtual method with
    /// virtual method with.
    pub fn animate(&mut self, st: &mut AnimateState, models: &Models, dt: f32, globals: &AnimateGlobals, host: &mut impl AnimateHost) {
        host.first_frame();
        if !globals.on {
            return;
        }
        if let Some(s) = st.scene {
            if st.frame == s.frame {
                return;
            }
            st.frame = s.frame;
        }
        if st.wind_push && st.scene.is_some_and(|s| s.wind) {
            // `fcomp 0.0; test ah, 0x44; jp`: only an exact zero takes the default.
            let radius = if st.wind_radius == 0.0 { 1.2f32 } else { st.wind_radius };
            let strength = if st.wind_strength == 0.0 {
                let moved = x87::magnitude(x87::sub(st.position, st.previous));
                // `test ah, 5; jp`: 1 unless under 1 (a NaN gives 1).
                if moved < 1.0 { moved } else { 1.0 }
            } else {
                st.wind_strength
            };
            host.point_wind(st.position, radius, strength, st.wind_third);
        }
        if st.behaviour {
            host.behaviour_control(dt);
            if !host.alive() {
                return;
            }
        }
        let flag = |bit: u16| st.model_flags.is_some_and(|f| f & bit != 0);
        // `test ah, 0x41; jp`: a NaN goes on (`<=` is false for a NaN).
        if dt <= 0.0 && !flag(0x10) {
            return;
        }
        st.distance = match st.scene {
            Some(s) if !globals.no_distance => {
                let dx = (w(st.position[0]) - w(s.camera[0])) as f32;
                let dx = if dx < 0.0 { -dx } else { dx };
                let dy = (w(st.position[1]) - w(s.camera[1])) as f32;
                let dy = if dy < 0.0 { -dy } else { dy };
                if dy < dx { dx } else { dy }
            }
            _ => 0.0,
        };
        let mut apply = true;
        if st.scene.is_some() && !host.scene_a8() {
            if !host.vf111() && !flag(0x10) {
                return;
            }
            if flag(0x10) && !host.vf111() {
                apply = false;
            }
        }
        if st.root && st.procedural == 1 {
            host.procedural();
        }
        if let Some(channel) = self.look_at {
            if host.look_at_running() {
                host.look_at_control();
            } else {
                let mut i = self.channels.len();
                while i != 0 {
                    i -= 1;
                    if st.look_at_anim.is_some_and(|a| self.channels[i].anim == a) {
                        self.channels.remove(i);
                    }
                }
                if let Some(id) = channel {
                    host.freed(id);
                }
                host.look_at_deleted();
                self.look_at = None;
            }
        }
        if let Some(flags) = st.model_flags {
            let go = st.cutscene
                || self.seen
                || st.e8 != 0
                || flags & 1 != 0
                || flags & 0x40 != 0
                || host.vf119()
                || flags & 8 != 0
                || host.vf115()
                || flags & 0x10 != 0;
            if !go {
                if !host.vf115() && flags & 4 != 0 {
                    apply = false;
                } else {
                    return;
                }
            }
        }
        if st.hidden != 0 {
            apply = false;
        }
        self.step_channels(models, dt, apply, host);
        if !host.alive() || !st.root {
            return;
        }
        if (st.scene.is_none() || (!self.has_channels && globals.root_needs_channels)) && !flag(0x10) {
            return;
        }
        host.root_animate(dt);
        if globals.box_after {
            host.vf116();
        }
        if globals.sphere_after {
            host.vf117();
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CustomAnimation {
    pub flag: u8,
    pub anim: u32,
    pub channel: u32,
}

impl CustomAnimation {
    pub fn new() -> CustomAnimation {
        CustomAnimation { flag: 0, anim: 0, channel: 0 }
    }
}

pub fn update_lights(lights: &[(Vec<PartXf>, Option<GobXf>)]) -> Vec<Option<V3>> {
    lights.iter().map(|(chain, gob)| gob.as_ref().map(|g| part_world(chain, Some(g)).0)).collect()
}

pub fn part_animate<T>(children: &[T], dt: f32, mut animate: impl FnMut(&T, f32)) {
    for child in children {
        animate(child, dt);
    }
}

/// : the indices of the animation's
/// events between two times, in the order the engine fires them (Gob::virtual method, dispatch table
/// with the event record's name and 0). Forwards (bit 0 clear) `from < t <= to`, low to high, and a wrap (`to < from`)
/// is (from, 1e9] then (-1e9, to]; backwards `to <= t < from`, high to low, a wrap [-1e9, from)
/// then [to, 1e9). Bit 1 asks for every event (from -1e9 to 1e9, bit 1 cleared).
pub fn key_events(events: &[(f32, String)], from: f32, to: f32, flags: u32) -> Vec<usize> {
    let mut out = Vec::new();
    key_events_into(events, from, to, flags, &mut out);
    out
}

const BIG: f32 = 1e9;

fn key_events_into(events: &[(f32, String)], from: f32, to: f32, flags: u32, out: &mut Vec<usize>) {
    if flags & 2 != 0 {
        key_events_into(events, -BIG, BIG, flags & !2, out);
        return;
    }
    if flags & 1 == 0 {
        if to < from {
            key_events_into(events, from, BIG, flags, out);
            key_events_into(events, -BIG, to, flags, out);
            return;
        }
    } else if from < to {
        key_events_into(events, from, -BIG, flags, out);
        key_events_into(events, BIG, to, flags, out);
        return;
    }
    if flags & 1 == 0 {
        for (i, (t, _)) in events.iter().enumerate() {
            if *t <= to && from < *t {
                out.push(i);
            }
        }
    } else {
        for i in (0..events.len()).rev() {
            let t = events[i].0;
            // `(to < t) != (to == t)`: to <= t.
            if (to < t) != (to == t) && t < from {
                out.push(i);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The event hooks.

#[derive(Clone, Debug, PartialEq)]
pub struct EventHook {
    pub name: String,
    pub function: u32,
    pub argument: u32,
    pub range: f32,
    pub when_seen: bool,
}

pub fn add_hook(hooks: &mut Vec<EventHook>, function: u32, name: Option<&str>, argument: u32, range: f32, when_seen: bool) {
    hooks.push(EventHook { name: name.unwrap_or("").to_string(), function, argument, range, when_seen });
}

pub fn fire_hooks(hooks: &[EventHook], name: &str, argument: u32, distance_on: bool, distance: f32, vf115: &mut impl FnMut() -> bool) -> Vec<(usize, u32)> {
    let mut out = Vec::new();
    for (i, h) in hooks.iter().enumerate().rev() {
        let matches = h.name.is_empty() || h.name.starts_with('*') || stricmp_eq(&h.name, name);
        if !matches {
            continue;
        }
        let lets = !distance_on || distance < h.range || (h.when_seen && vf115());
        if lets {
            out.push((i, if argument == 0 { h.argument } else { argument }));
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// AnimateHierarchy and ControlDispatch.

/// A part as AnimateHierarchy reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct HierPart {
    /// +4: its node.
    pub node: usize,
    /// : the node id the animation's nodes are matched by (-1: none).
    pub id: i32,
    pub children: Vec<usize>,
    /// not 0: no controllers.
    pub still: bool,
    /// : its Gob, as an index into [`HierGob`]s.
    pub gob: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HierNode {
    pub id: i16,
    pub children: Vec<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HierGob {
    pub cutscene: bool,
    pub animated: bool,
    pub sphere: f32,
    pub distance: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lod {
    pub max_depth: i32,
    pub on: bool,
    pub far: f32,
    pub near: f32,
    pub far_depth: i32,
    pub near_depth: i32,
}

impl Default for Lod {
    fn default() -> Lod {
        Lod { max_depth: 1000, on: true, far: 30.0, near: 12.0, far_depth: 8, near_depth: 12 }
    }
}

/// What AnimateHierarchy calls: MdlNode::ControlDispatch on the animation node with the part.
pub trait HierarchyHost {
    fn control(&mut self, node: usize, part: usize, from: f32, to: f32, weight: f32);
}

/// The depth limit the LOD gives a part of `gob` (100 without).
pub fn lod_limit(gob: Option<&HierGob>, lod: &Lod) -> i32 {
    let Some(g) = gob else { return 100 };
    if !lod.on || g.cutscene || !g.animated {
        return 100;
    }
    let r = if g.sphere < 0.5 { 0.5 } else { g.sphere };
    let s = (w(r) / 1.600_000_023_841_858) as f32;
    if !(w(g.distance) <= w(lod.far) * w(s)) {
        lod.far_depth
    } else if !(w(g.distance) <= w(lod.near) * w(s)) {
        lod.near_depth
    } else {
        100
    }
}

#[allow(clippy::too_many_arguments)]
pub fn animate_hierarchy(
    parts: &[HierPart],
    nodes: &[HierNode],
    gobs: &[HierGob],
    gate_node: Option<usize>,
    lod: &Lod,
    part: usize,
    node: usize,
    from: f32,
    to: f32,
    weight: f32,
    gate: bool,
    host: &mut impl HierarchyHost,
) {
    walk(parts, nodes, gobs, gate_node, lod, part, node, from, to, weight, gate, 0, host);
}

#[allow(clippy::too_many_arguments)]
fn walk(
    parts: &[HierPart],
    nodes: &[HierNode],
    gobs: &[HierGob],
    gate_node: Option<usize>,
    lod: &Lod,
    part: usize,
    node: usize,
    from: f32,
    to: f32,
    weight: f32,
    gate: bool,
    depth: i32,
    host: &mut impl HierarchyHost,
) {
    let depth = depth + 1;
    let p = &parts[part];
    let gate = gate || gate_node == Some(p.node);
    if !p.still && gate {
        host.control(node, part, from, to, weight);
    }
    let limit = lod_limit(p.gob.and_then(|g| gobs.get(g)), lod);
    if depth < lod.max_depth && depth < limit {
        let children = &nodes[node].children;
        for (i, &child) in p.children.iter().enumerate() {
            let id = parts[child].id;
            if id == -1 {
                continue;
            }
            let count = children.len();
            for j in 0..count {
                let k = (j + i) % count;
                if id == i32::from(nodes[children[k]].id) {
                    walk(parts, nodes, gobs, gate_node, lod, child, children[k], from, to, weight, gate, depth, host);
                    break;
                }
            }
        }
    }
}

pub fn control_function(node_type: i16) -> Option<u32> {
    Some(match node_type {
        1 | 0x401 => 0x004d_ef00,
        3 => 0x004d_f010,
        5 => 0x004d_f050,
        9 => 0x004d_f0a0,
        0x11 => 0x004d_f0e0,
        0x21 | 0x61 | 0x121 | 0x221 | 0x821 => 0x004d_f120,
        0xa1 => 0x004d_f160,
        _ => return None,
    })
}

/// The cast ControlDispatch calls before the type's function, when there is one (as the engine
/// names it): the casts only adjust the pointer for the controller function's `this`.
pub fn control_cast(node_type: i16) -> Option<u32> {
    Some(match node_type {
        0x61 => 0x0045_4540,
        3 => 0x0045_44e0,
        5 => 0x0045_44b0,
        9 => 0x0045_4420,
        0x11 => 0x0045_4510,
        0x21 => 0x0045_45a0,
        0x221 => 0x0045_43c0,
        0xa1 => 0x0045_43f0,
        0x121 => 0x0045_4450,
        0x401 => 0x0045_4570,
        0x821 => 0x0045_4480,
        _ => return None,
    })
}

// The node ids an added animation's nodes get.

/// A node of the remap: its name (the model's or the animation's name table at
/// the node's +4), its id (+2) and its children.
#[derive(Clone, Debug, PartialEq)]
pub struct IdNode {
    pub name: String,
    pub id: i16,
    pub children: Vec<usize>,
}

pub fn largest_id(nodes: &[IdNode], node: usize, largest: i32) -> i32 {
    let mut largest = largest;
    if largest < i32::from(nodes[node].id) {
        largest = i32::from(nodes[node].id);
    }
    for &c in &nodes[node].children {
        largest = largest_id(nodes, c, largest);
    }
    largest
}

/// : the
/// animation node takes the model node's id; each animation child matched by name (the first
/// model child of that name, `_stricmp`) is walked with it, any other takes the next free id
/// (its own children keep theirs).
pub fn remap_ids(anim: &mut [IdNode], a: usize, model: &[IdNode], m: usize, next: &mut i32) {
    anim[a].id = model[m].id;
    let children = anim[a].children.clone();
    for c in children {
        let found = model[m].children.iter().copied().find(|&mc| stricmp_eq(&model[mc].name, &anim[c].name));
        match found {
            Some(mc) => remap_ids(anim, c, model, mc, next),
            None => {
                anim[c].id = *next as i16;
                *next += 1;
            }
        }
    }
}

/// : the ids past the model's largest, then
/// the remap from the two roots.
pub fn adopt_animation(anim: &mut [IdNode], anim_root: usize, model: &[IdNode], model_root: usize) {
    let mut next = largest_id(model, model_root, -1) + 1;
    remap_ids(anim, anim_root, model, model_root, &mut next);
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: Q4 = [1.0, 0.0, 0.0, 0.0];

    fn part(position: V3, orientation: Q4, scale: f32) -> PartXf {
        PartXf { position, orientation, scale }
    }

    #[test]
    fn get_world_without_a_gob_is_the_parts_own() {
        let p = part([1.0, 2.0, 3.0], [0.5, 0.5, 0.5, 0.5], 3.0);
        let parent = part([9.0, 9.0, 9.0], ID, 1.0);
        assert_eq!(part_world(&[p, parent], None), ([1.0, 2.0, 3.0], [0.5, 0.5, 0.5, 0.5]));
    }

    #[test]
    fn get_world_scales_turns_and_moves_up_the_chain() {
        // A quarter turn about z (w = cos 45°, z = sin 45°) on the parent: the child's (1, 0, 0)
        // goes to (0, 1, 0), scaled by the parent's 2, then the Gob's position.
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let child = part([1.0, 0.0, 0.0], ID, 5.0);
        let parent = part([0.0, 0.0, 1.0], [half, 0.0, 0.0, half], 2.0);
        let gob = GobXf { position: [10.0, 20.0, 30.0], orientation: ID, scale: 1.0 };
        let (p, q) = part_world(&[child, parent], Some(&gob));
        assert!((p[0] - 10.0).abs() < 1e-5 && (p[1] - 22.0).abs() < 1e-5 && (p[2] - 31.0).abs() < 1e-5, "{p:?}");
        assert_eq!(q, [half, 0.0, 0.0, half]);
        // The child's own scale scales only what is below it: nothing here.
        let (p2, _) = part_world(&[part([1.0, 0.0, 0.0], ID, 1.0), parent], Some(&gob));
        assert_eq!(p, p2);
    }

    #[test]
    fn get_local_undoes_get_world() {
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let chain = [part([0.5, 0.25, 0.0], [half, half, 0.0, 0.0], 1.0), part([0.0, 0.0, 1.0], [half, 0.0, 0.0, half], 1.0)];
        let gob = GobXf { position: [3.0, 4.0, 5.0], orientation: [half, 0.0, half, 0.0], scale: 1.0 };
        let (p, q) = part_world(&chain, Some(&gob));
        let (lp, lq) = part_local(&chain, Some(&gob), p, q);
        assert!(lp.iter().all(|v| v.abs() < 1e-5), "{lp:?}");
        assert!((lq[0].abs() - 1.0).abs() < 1e-5, "{lq:?}");
    }

    #[test]
    fn get_local_divides_by_the_gob_scale_at_the_root() {
        let chain = [part([0.0, 0.0, 0.0], ID, 1.0)];
        let gob = GobXf { position: [0.0; 3], orientation: ID, scale: 2.0 };
        let (p, _) = part_local(&chain, Some(&gob), [4.0, 6.0, 8.0], ID);
        assert_eq!(p, [2.0, 3.0, 4.0]);
        let (p, _) = part_local(&chain, None, [4.0, 6.0, 8.0], ID);
        assert_eq!(p, [4.0, 6.0, 8.0]);
    }

    fn anim(name: &str, length: f32, transition: f32) -> AnimDesc {
        AnimDesc { name: name.into(), length, transition, events: Vec::new() }
    }

    fn models() -> Models {
        Models(vec![
            ModelDesc { animations: vec![anim("pause1", 2.0, 0.25)], supermodel: Some(1), scale: 0.5 },
            ModelDesc { animations: vec![anim("walk", 1.0, 0.2), anim("default", 0.5, 0.0)], supermodel: Some(2), scale: 0.8 },
            ModelDesc { animations: vec![anim("run", 0.8, 0.1), anim("default", 3.0, 0.0)], supermodel: None, scale: 1.0 },
        ])
    }

    #[test]
    fn find_walks_the_chain_and_only_the_last_model_has_a_default() {
        let m = models();
        assert_eq!(m.find(0, "PAUSE1"), Some((0, 0)));
        assert_eq!(m.find(0, "walk"), Some((1, 0)));
        assert_eq!(m.find(0, "run"), Some((2, 0)));
        // Model 1's own "default" is never the answer from model 0: the search falls to the
        // root's.
        assert_eq!(m.find(0, "nothing"), Some((2, 1)));
        assert_eq!(m.find(1, "nothing"), Some((2, 1)));
    }

    #[test]
    fn channel_scale_multiplies_the_models_before_the_holder() {
        let m = models();
        assert_eq!(m.channel_scale(0, (0, 0)), 1.0);
        assert_eq!(m.channel_scale(0, (1, 0)), 0.5);
        assert_eq!(m.channel_scale(0, (2, 0)), 0.4);
    }

    #[derive(Default)]
    struct Log(Vec<String>);

    impl ChannelHost for Log {
        fn event(&mut self, name: &str) {
            self.0.push(format!("event {name}"));
        }
        fn animate_hierarchy(&mut self, anim: AnimId, from: f32, to: f32, weight: f32, scale: f32, _report: Option<(u32, f32)>) {
            self.0.push(format!("animate {anim:?} {from} {to} {weight} {scale}"));
        }
        fn freed(&mut self, id: u32) {
            self.0.push(format!("free {id}"));
        }
    }

    #[test]
    fn play_animation_starts_a_channel_and_drops_the_older() {
        let m = models();
        let mut g = GobAnim::default();
        let mut log = Log::default();
        g.play_animation(&m, Some("pause1"), 1.0, 0, 0.0, &mut log);
        assert_eq!(g.channels.len(), 1);
        let c = &g.channels[0];
        // Positive speed: -1e-7, the weight 0 rising over the transition, the scale 1 (own).
        assert_eq!((c.time, c.weight, c.transition, c.scale), (-1e-7, 0.0, 0.25, 1.0));
        assert_eq!(log.0, ["event startpause1"]);
        log.0.clear();
        g.play_animation(&m, Some("walk"), -1.0, 2, 0.0, &mut log);
        // Backwards: the length plus 1e-7; flag 2: weight 1 at once; the older is done.
        let c = &g.channels[0];
        assert_eq!((c.time, c.weight, c.transition, c.scale), ((1.0f64 + 1e-7) as f32, 1.0, 0.0, 0.5));
        assert_eq!(g.channels.len(), 1);
        assert_eq!(log.0, ["event donepause1", "free 1", "event startwalk"]);
        // The same name again keeps its record and its time.
        log.0.clear();
        g.channels[0].time = 0.3;
        g.play_animation(&m, Some("WALK"), 1.0, 0, 0.0, &mut log);
        assert_eq!((g.channels.len(), g.channels[0].id, g.channels[0].time), (1, 2, 0.3));
        // NULL clears every channel.
        g.play_animation(&m, Some("null"), 1.0, 0, 0.0, &mut log);
        assert!(g.channels.is_empty());
    }

    #[test]
    fn overlays_sit_under_the_base_and_keep_it() {
        let m = models();
        let mut g = GobAnim::default();
        let mut log = Log::default();
        g.play_animation(&m, Some("pause1"), 1.0, 0, 0.0, &mut log);
        g.play_animation(&m, Some("walk"), 1.0, 9, 0.0, &mut log);
        assert_eq!(g.channels.iter().map(|c| c.id).collect::<Vec<_>>(), [2, 1]);
        // A new base goes above the overlay and drops the old base above it.
        log.0.clear();
        g.play_animation(&m, Some("run"), 1.0, 0, 0.0, &mut log);
        assert_eq!(g.channels.iter().map(|c| c.id).collect::<Vec<_>>(), [2, 3]);
        assert_eq!(log.0, ["event donepause1", "free 1", "event startrun"]);
        // Flag 0x400 on the overlay's name: it is told to end (0x401 added).
        g.play_animation(&m, Some("walk"), 1.0, 0x400, 0.0, &mut log);
        assert_eq!(g.channels[0].flags, 9 | 0x400);
    }

    #[test]
    fn a_loop_wraps_and_a_one_shot_fades_out() {
        let m = models();
        let mut g = GobAnim::default();
        let mut log = Log::default();
        g.play_animation(&m, Some("walk"), 1.0, 2 | 4, 0.0, &mut log);
        g.channels[0].time = 0.9;
        log.0.clear();
        g.step_channels(&m, 0.25, true, &mut log);
        let moved = (0.25f64 + f64::from(0.9f32)) as f32;
        assert_eq!(g.channels[0].time, (f64::from(moved) - 1.0) as f32);
        assert_eq!(log.0[0], "event loopwalk");
        // Played once: held at its end, the weight falls at 2 dt / transition.
        let mut g = GobAnim::default();
        g.play_animation(&m, Some("walk"), 1.0, 1 | 2, 0.0, &mut log);
        g.channels[0].time = 0.95;
        g.channels[0].transition = 0.5;
        g.step_channels(&m, 0.1, true, &mut log);
        assert_eq!(g.channels[0].time, 1.0);
        // The fall (2 dt / transition), then the rise every channel under 1 takes (dt / transition):
        // a channel fades out at its transition's rate.
        let fallen = (1.0 - f64::from(0.1f32) * 2.0 / 0.5) as f32;
        assert_eq!(g.channels[0].weight, (f64::from(fallen) + f64::from(0.1f32) / 0.5) as f32);
    }

    #[test]
    fn hooks_are_added_at_the_end_and_answer_from_the_last() {
        let mut hooks = Vec::new();
        add_hook(&mut hooks, 1, None, 5, 10.0, false);
        add_hook(&mut hooks, 2, Some("startwalk"), 0, 1.0, true);
        assert_eq!(hooks[0].name, "");
        // "" answers every name; the second needs the Gob nearer than 1 or virtual method.
        assert_eq!(fire_hooks(&hooks, "STARTWALK", 0, true, 5.0, &mut || true), [(1, 0), (0, 5)]);
        assert_eq!(fire_hooks(&hooks, "startwalk", 9, true, 5.0, &mut || false), [(0, 9)]);
        assert_eq!(fire_hooks(&hooks, "x", 0, false, 50.0, &mut || false), [(0, 5)]);
    }

    #[test]
    fn end_window_lets_the_named_channel_end_only_with_a_window_playing() {
        let m = models();
        let mut g = GobAnim::default();
        let mut log = Log::default();
        g.play_animation(&m, Some("walk"), 1.0, 0, 0.0, &mut log);
        g.end_window(&m, Some("walk"), &mut log);
        assert_eq!(g.channels[0].flags, 0);
        g.play_window(&m, "pause1", &[0.0, 1.0], &[0.0, 1.0], 1.0);
        assert_eq!(g.channels[0].flags, 0x209);
        g.end_window(&m, Some("walk"), &mut log);
        assert_eq!(g.channels[1].flags, 0x401);
    }

    #[test]
    fn key_events_between_two_times() {
        let ev: Vec<(f32, String)> = [0.0, 0.5, 1.0].iter().map(|&t| (t, format!("e{t}"))).collect();
        assert_eq!(key_events(&ev, 0.0, 0.5, 0), [1]);
        assert_eq!(key_events(&ev, -1e-7, 0.5, 0), [0, 1]);
        // Wrapped: past the last, then from the start.
        assert_eq!(key_events(&ev, 0.75, 0.25, 0), [2, 0]);
        // Backwards: high to low, [to, from).
        assert_eq!(key_events(&ev, 1.0, 0.0, 1), [1, 0]);
        assert_eq!(key_events(&ev, 0.25, 0.75, 1), [0, 2]);
        assert_eq!(key_events(&ev, 5.0, 5.0, 2), [0, 1, 2]);
    }

    #[test]
    fn the_lod_limits_the_depth_far_away() {
        let lod = Lod::default();
        let g = |distance: f32, sphere: f32| HierGob { cutscene: false, animated: true, sphere, distance };
        assert_eq!(lod_limit(Some(&g(5.0, 1.6)), &lod), 100);
        assert_eq!(lod_limit(Some(&g(20.0, 1.6)), &lod), 12);
        assert_eq!(lod_limit(Some(&g(40.0, 1.6)), &lod), 8);
        // A sphere under 0.5 counts as 0.5.
        assert_eq!(lod_limit(Some(&g(5.0, 0.1)), &lod), 12);
        assert_eq!(lod_limit(Some(&HierGob { animated: false, ..g(40.0, 1.6) }), &lod), 100);
        assert_eq!(lod_limit(None, &lod), 100);
    }

    struct Controls(Vec<(usize, usize)>);

    impl HierarchyHost for Controls {
        fn control(&mut self, node: usize, part: usize, _from: f32, _to: f32, _weight: f32) {
            self.0.push((node, part));
        }
    }

    #[test]
    fn the_hierarchy_matches_children_by_id_and_opens_its_gate() {
        let parts = vec![
            HierPart { node: 10, id: 0, children: vec![1, 2], still: false, gob: None },
            HierPart { node: 11, id: 1, children: vec![], still: false, gob: None },
            HierPart { node: 12, id: 2, children: vec![], still: false, gob: None },
        ];
        let nodes = vec![HierNode { id: 0, children: vec![1, 2] }, HierNode { id: 2, children: vec![] }, HierNode { id: 1, children: vec![] }];
        let mut c = Controls(Vec::new());
        animate_hierarchy(&parts, &nodes, &[], None, &Lod::default(), 0, 0, 0.0, 0.0, 1.0, true, &mut c);
        assert_eq!(c.0, [(0, 0), (2, 1), (1, 2)]);
        // The gate shut until the part on node 11.
        let mut c = Controls(Vec::new());
        animate_hierarchy(&parts, &nodes, &[], Some(11), &Lod::default(), 0, 0, 0.0, 0.0, 1.0, false, &mut c);
        assert_eq!(c.0, [(2, 1)]);
    }

    #[derive(Default)]
    struct Whole(Vec<String>);

    impl ChannelHost for Whole {
        fn event(&mut self, name: &str) {
            self.0.push(format!("event {name}"));
        }
        fn animate_hierarchy(&mut self, _anim: AnimId, _from: f32, _to: f32, _weight: f32, _scale: f32, _report: Option<(u32, f32)>) {
            self.0.push("hierarchy".into());
        }
    }

    impl AnimateHost for Whole {
        fn first_frame(&mut self) {
            self.0.push("first".into());
        }
        fn point_wind(&mut self, at: V3, radius: f32, strength: f32, third: f32) {
            self.0.push(format!("wind {at:?} {radius} {strength} {third}"));
        }
        fn behaviour_control(&mut self, _dt: f32) {
            self.0.push("behaviour".into());
        }
        fn scene_a8(&mut self) -> bool {
            true
        }
        fn vf111(&mut self) -> bool {
            false
        }
        fn vf115(&mut self) -> bool {
            false
        }
        fn vf119(&mut self) -> bool {
            false
        }
        fn procedural(&mut self) {
            self.0.push("procedural".into());
        }
        fn look_at_running(&mut self) -> bool {
            false
        }
        fn look_at_control(&mut self) {}
        fn root_animate(&mut self, _dt: f32) {
            self.0.push("root".into());
        }
        fn vf116(&mut self) {}
        fn vf117(&mut self) {
            self.0.push("sphere".into());
        }
    }

    #[test]
    fn animate_runs_once_a_scene_frame_and_pushes_the_wind() {
        let m = models();
        let mut g = GobAnim { model: 0, ..GobAnim::default() };
        let scene = AnimScene { frame: 7, wind: true, camera: [1.0, 1.0] };
        let mut st = AnimateState { scene: Some(scene), frame: 6, wind_push: true, position: [4.0, -2.0, 0.0], previous: [0.0, 0.0, 0.0], model_flags: Some(0), root: true, ..AnimateState::default() };
        let mut host = Whole::default();
        g.animate(&mut st, &m, 0.1, &AnimateGlobals::default(), &mut host);
        assert_eq!(st.frame, 7);
        assert_eq!(host.0[0], "first");
        assert_eq!(host.0[1], "wind [4.0, -2.0, 0.0] 1.2 1 0");
        assert_eq!(st.distance, 3.0);
        // Without channels in a scene the root runs only with model flag 0x10.
        assert!(!host.0.iter().any(|l| l == "root"));
        // The same frame again: nothing past.
        let mut host = Whole::default();
        g.animate(&mut st, &m, 0.1, &AnimateGlobals::default(), &mut host);
        assert_eq!(host.0, ["first"]);
        // A frame time of 0 stops a model without flag 0x10 after the wind and the behaviour.
        st.scene = Some(AnimScene { frame: 8, ..scene });
        st.model_flags = Some(0x10);
        let mut host = Whole::default();
        g.animate(&mut st, &m, 0.0, &AnimateGlobals::default(), &mut host);
        assert!(host.0.iter().any(|l| l == "root") && host.0.last().map(String::as_str) == Some("sphere"), "{:?}", host.0);
    }

    #[test]
    fn update_lights_moves_only_lights_on_a_gob() {
        let chain = vec![part([1.0, 0.0, 0.0], ID, 1.0)];
        let gob = GobXf { position: [10.0, 0.0, 0.0], orientation: ID, scale: 1.0 };
        assert_eq!(update_lights(&[(chain.clone(), Some(gob)), (chain, None)]), [Some([11.0, 0.0, 0.0]), None]);
    }

    #[test]
    fn control_dispatch_by_type() {
        assert_eq!(control_function(1), Some(0x4def00));
        assert_eq!(control_function(0x401), Some(0x4def00));
        assert_eq!(control_function(0x21), Some(0x4df120));
        assert_eq!(control_function(0xa1), Some(0x4df160));
        assert_eq!(control_function(0x81), None);
    }

    #[test]
    fn an_added_animation_takes_the_models_ids() {
        let model = vec![
            IdNode { name: "root".into(), id: 0, children: vec![1, 2] },
            IdNode { name: "Torso".into(), id: 4, children: vec![] },
            IdNode { name: "head".into(), id: 7, children: vec![] },
        ];
        let mut anim = vec![
            IdNode { name: "root".into(), id: 99, children: vec![1, 2] },
            IdNode { name: "torso".into(), id: 99, children: vec![] },
            IdNode { name: "tail".into(), id: 99, children: vec![] },
        ];
        adopt_animation(&mut anim, 0, &model, 0);
        assert_eq!(anim.iter().map(|n| n.id).collect::<Vec<_>>(), [0, 4, 8]);
    }
}
