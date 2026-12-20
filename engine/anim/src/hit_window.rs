//! Phase 3B — Monotonic multi-`"hit"` & animation event cursor (`HitCursor`).
//!
//! Vanilla `tsl-render` (`combat_fx.rs::client_event`) only tracks the **first** `"hit"` event on
//! a clip (`events.iter.find(...)`), dropping all subsequent strikes on multi-hit flurries
//! (`f2a2a`, `f3a2a`, 2-hit spins like `rk_juyo_spin`).
//!
//! [`HitCursor`] tracks playback monotonically by **sorted event index + loop iteration** rather
//! than fragile floating-point `(t_prev, t_now]` window tests alone. This guarantees:
//! - **Multiple `"hit"` / `"hit:<n>"` events per clip** fire in exact chronological order, each
//! tagged with a monotonically increasing 1-based [`FiredAnimEvent::hit_ordinal`].
//! - **Zero dropped events** even across large frame spikes (`dt` spanning multiple hits or
//! multiple loop wraps).
//! - **Zero double-fires** across `dt == 0.0` ticks, hitstop freezes, floating-point rounding,
//! or clip-end clamping.
//! - **Live state tracking** for `evade_on` .. `evade_off` i-frames (`is_invulnerable`) and
//! `hit_on[:n]` .. `hit_off[:n]` active sweep windows (`active_hit_windows`).

use crate::catalog::ClipMeta;
use crate::event::{AnimEventToken, TimedEvent};

/// Tolerance applied at the end of a non-looping clip so events authored at `length_s` (within
/// floating-point rounding) still flush cleanly on clip completion.
const CLIP_END_EPS: f32 = 1e-4;

/// A single animation event emitted during [`HitCursor::advance`] / [`HitCursor::advance_to`].
#[derive(Clone, Debug, PartialEq)]
pub struct FiredAnimEvent {
    /// Lowercase name of the clip that emitted the event.
    pub clip_name: String,
    /// Index of this event inside the clip's time-sorted `events` slice.
    pub event_index: usize,
    /// Zero-based loop iteration on which this event fired (always `0` for one-shots).
    pub loop_iteration: u64,
    /// 1-based hit ordinal for discrete [`AnimEventToken::Hit`] events fired during this clip
    /// instance (`Some(1)` for the 1st hit, `Some(2)` for the 2nd hit, ...; `None` for non-hit
    /// events). Distinguishes multiple plain `"hit"` markers on the same clip.
    pub hit_ordinal: Option<u16>,
    /// Authored event timestamp in clip seconds (`0.0..=clip_length_s`).
    pub time_s: f32,
    /// Original MDL event string (e.g. `"hit"`, `"hit:2"`, `"snd_footstep"`, `"evade_on"`).
    pub raw: String,
    /// Parsed structured event token.
    pub token: AnimEventToken,
}

impl FiredAnimEvent {
    #[inline]
    pub fn is_hit(&self) -> bool {
        self.token.is_hit()
    }

    #[inline]
    pub fn is_footstep(&self) -> bool {
        matches!(&self.token, AnimEventToken::Sound(s) if s == "snd_footstep")
            || matches!(&self.token, AnimEventToken::VanillaCombat(s) if s == "footstep")
    }

    #[inline]
    pub fn is_evade_on(&self) -> bool {
        matches!(self.token, AnimEventToken::EvadeOn)
    }

    #[inline]
    pub fn is_evade_off(&self) -> bool {
        matches!(self.token, AnimEventToken::EvadeOff)
    }
}

/// Monotonic per-clip event-index cursor guaranteeing zero drops and zero double-fires across
/// variable `dt`, frame spikes, hitstop pauses, and looping clip wraps.
#[derive(Clone, Debug, PartialEq)]
pub struct HitCursor {
    clip_name: String,
    clip_length_s: f32,
    looping: bool,
    /// Monotonic unwrapped playback clock (seconds since clip start, never decreases).
    elapsed_s: f32,
    /// Current loop iteration (`0` for non-looping clips).
    loop_iteration: u64,
    /// Next event index inside the time-sorted `events` slice to emit in `loop_iteration`.
    next_index: usize,
    /// Whether the cursor has executed at least one step (guards frame-0 events from double-firing).
    started: bool,
    /// Total discrete `Hit` events emitted across this clip playback.
    hits_fired: u16,
    /// Whether `evade_on` has opened an i-frame window that has not yet been closed by `evade_off`.
    evade_invulnerable: bool,
    /// Currently open `hit_on[:n]` window indices.
    active_hit_windows: Vec<u16>,
}

impl HitCursor {
    /// Creates a fresh cursor positioned at the beginning of a clip.
    pub fn new(clip_name: impl Into<String>, clip_length_s: f32, looping: bool) -> Self {
        Self {
            clip_name: clip_name.into().to_ascii_lowercase(),
            clip_length_s: clip_length_s.max(0.0),
            looping,
            elapsed_s: 0.0,
            loop_iteration: 0,
            next_index: 0,
            started: false,
            hits_fired: 0,
            evade_invulnerable: false,
            active_hit_windows: Vec::new(),
        }
    }

    /// Creates a cursor directly from a [`ClipMeta`].
    pub fn for_clip(meta: &ClipMeta, looping: bool) -> Self {
        Self::new(meta.name.clone(), meta.length_s, looping)
    }

    /// Resets this cursor cleanly for a new clip playback, clearing all i-frame & hitbox state.
    pub fn reset(&mut self, clip_name: impl Into<String>, clip_length_s: f32, looping: bool) {
        *self = Self::new(clip_name, clip_length_s, looping);
    }

    pub fn clip_name(&self) -> &str {
        &self.clip_name
    }

    pub fn clip_length_s(&self) -> f32 {
        self.clip_length_s
    }

    pub fn is_looping(&self) -> bool {
        self.looping
    }

    /// Unwrapped monotonic elapsed time (seconds) since clip start.
    pub fn elapsed_s(&self) -> f32 {
        self.elapsed_s
    }

    /// Current clip-local sample time in `[0.0, clip_length_s]`.
    pub fn clip_time_s(&self) -> f32 {
        if self.clip_length_s <= 0.0 {
            return 0.0;
        }
        if self.looping {
            self.elapsed_s.rem_euclid(self.clip_length_s)
        } else {
            self.elapsed_s.clamp(0.0, self.clip_length_s)
        }
    }

    pub fn loop_iteration(&self) -> u64 {
        self.loop_iteration
    }

    pub fn next_event_index(&self) -> usize {
        self.next_index
    }

    /// Total discrete `"hit"` / `"hit:<n>"` events emitted on this clip so far.
    pub fn hits_fired(&self) -> u16 {
        self.hits_fired
    }

    /// Whether an `evade_on` .. `evade_off` i-frame window is currently open.
    pub fn is_invulnerable(&self) -> bool {
        self.evade_invulnerable
    }

    /// Currently active `hit_on[:n]` .. `hit_off[:n]` sweep window indices.
    pub fn active_hit_windows(&self) -> &[u16] {
        &self.active_hit_windows
    }

    /// Whether any `hit_on` .. `hit_off` sweep window is currently active.
    pub fn is_hitbox_active(&self) -> bool {
        !self.active_hit_windows.is_empty()
    }

    /// Whether a non-looping clip has reached or passed `clip_length_s`.
    pub fn is_finished(&self) -> bool {
        !self.looping && self.elapsed_s >= self.clip_length_s
    }

    /// Advances the cursor by `dt` seconds (in clip time; caller scales by playback rate / tempo)
    /// and returns every event crossed in strict chronological order.
    ///
    /// `events` MUST be sorted ascending by `TimedEvent::time` (guaranteed by [`ClipMeta::from_animation`]).
    /// Negative or non-finite `dt` is treated as `0.0` (monotonic — never rewinds or double-fires).
    pub fn advance(&mut self, events: &[TimedEvent], dt: f32) -> Vec<FiredAnimEvent> {
        let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
        let target = self.elapsed_s + dt;
        self.advance_to(events, target)
    }

    /// Convenience helper advancing against a [`ClipMeta`].
    pub fn advance_clip(&mut self, meta: &ClipMeta, dt: f32) -> Vec<FiredAnimEvent> {
        self.advance(&meta.events, dt)
    }

    /// Advances the cursor monotonically to unwrapped clip clock `new_elapsed_s` (seconds since
    /// clip start) and returns all events fired along the way.
    ///
    /// If `new_elapsed_s < self.elapsed_s`, the cursor clamps monotonically (never double-fires).
    /// Frame-0 events (`event.time <= 0.0`) fire exactly once on the first call with
    /// `new_elapsed_s >= 0.0`.
    pub fn advance_to(&mut self, events: &[TimedEvent], new_elapsed_s: f32) -> Vec<FiredAnimEvent> {
        let target = if new_elapsed_s.is_finite() { new_elapsed_s.max(self.elapsed_s) } else { self.elapsed_s };
        let mut fired = Vec::new();

        // If already started and no time progressed, emit nothing (zero double-fires on hitstop/0-dt).
        if self.started && target <= self.elapsed_s {
            return fired;
        }
        self.started = true;

        if !self.looping || self.clip_length_s <= 0.0 {
            let clamped = if self.clip_length_s > 0.0 { target.min(self.clip_length_s) } else { target };
            let at_end = self.clip_length_s > 0.0 && target >= self.clip_length_s - CLIP_END_EPS;
            while self.next_index < events.len() {
                let ev = &events[self.next_index];
                let should_fire = ev.time <= clamped + 1e-6 || (at_end && ev.time <= self.clip_length_s + CLIP_END_EPS);
                if !should_fire {
                    break;
                }
                let idx = self.next_index;
                self.next_index += 1;
                fired.push(self.emit(idx, ev));
            }
            self.elapsed_s = target;
            if at_end {
                // Close any lingering unclosed hit windows or evade i-frames at clip end so they never leak.
                self.evade_invulnerable = false;
                self.active_hit_windows.clear();
            }
            return fired;
        }

        // Looping clip: advance loop-by-loop so even multi-loop frame spikes emit every event in order.
        let len = self.clip_length_s;
        let target_loop = (target / len).floor().max(0.0) as u64;
        // Guard against pathological giant dt values (e.g. 1e9 s) while still handling realistic spikes.
        let max_loops = self.loop_iteration.saturating_add(64);
        let end_loop = target_loop.min(max_loops);

        while self.loop_iteration < end_loop {
            // Flush all remaining events of the current iteration before wrapping.
            while self.next_index < events.len() {
                let idx = self.next_index;
                let ev = &events[idx];
                self.next_index += 1;
                fired.push(self.emit(idx, ev));
            }
            self.loop_iteration += 1;
            self.next_index = 0;
        }

        // Emit events in the final (current) iteration up to wrapped time.
        let wrapped_t = (target - (target_loop as f32) * len).clamp(0.0, len);
        // If we capped loops due to pathological dt, sync loop_iteration to target_loop.
        if target_loop > end_loop {
            self.loop_iteration = target_loop;
            self.next_index = 0;
        }
        while self.next_index < events.len() {
            let ev = &events[self.next_index];
            if ev.time > wrapped_t + 1e-6 {
                break;
            }
            let idx = self.next_index;
            self.next_index += 1;
            fired.push(self.emit(idx, ev));
        }

        self.elapsed_s = target;
        fired
    }

    /// Directly synchronizes `evade_invulnerable` and `active_hit_windows` when emitting `ev`.
    fn emit(&mut self, event_index: usize, ev: &TimedEvent) -> FiredAnimEvent {
        let hit_ordinal = match &ev.token {
            AnimEventToken::Hit { .. } => {
                self.hits_fired = self.hits_fired.saturating_add(1);
                Some(self.hits_fired)
            }
            AnimEventToken::HitOn { index } => {
                if !self.active_hit_windows.contains(index) {
                    self.active_hit_windows.push(*index);
                }
                None
            }
            AnimEventToken::HitOff { index } => {
                self.active_hit_windows.retain(|i| i != index);
                None
            }
            AnimEventToken::EvadeOn => {
                self.evade_invulnerable = true;
                None
            }
            AnimEventToken::EvadeOff => {
                self.evade_invulnerable = false;
                None
            }
            _ => None,
        };

        FiredAnimEvent {
            clip_name: self.clip_name.clone(),
            event_index,
            loop_iteration: self.loop_iteration,
            hit_ordinal,
            time_s: ev.time,
            raw: ev.raw.clone(),
            token: ev.token.clone(),
        }
    }
}

/// Converts raw MDL events into a time-sorted `Vec<TimedEvent>` suitable for [`HitCursor`].
pub fn sorted_timed_events(events: &[tsl_formats::mdl::Event]) -> Vec<TimedEvent> {
    let mut out: Vec<TimedEvent> = events
        .iter()
        .map(|e| TimedEvent { time: e.time, raw: e.name.clone(), token: AnimEventToken::parse(&e.name) })
        .collect();
    out.sort_by(|a, b| a.time.total_cmp(&b.time));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(time: f32, name: &str) -> TimedEvent {
        TimedEvent { time, raw: name.into(), token: AnimEventToken::parse(name) }
    }

    #[test]
    fn fires_multiple_hit_events_in_order_without_drops_or_duplicates() {
        // 2-hit 360-degree Juyo spin with footsteps and twin hit markers.
        let events = vec![
            ev(0.0, "swinglong"),
            ev(0.25, "snd_footstep"),
            ev(0.45, "hit_on:1"),
            ev(0.50, "hit"),
            ev(0.60, "hit_off:1"),
            ev(0.85, "hit_on:2"),
            ev(0.90, "hit:2"),
            ev(1.05, "hit_off:2"),
            ev(1.20, "snd_footstep"),
        ];

        let mut cursor = HitCursor::new("rk_juyo_spin", 1.4667, false);
        let mut all = Vec::new();

        // Step at irregular 60fps-like ticks including zero-dt pauses (hitstop).
        let steps = [0.0, 0.0, 0.20, 0.10, 0.0, 0.18, 0.05, 0.10, 0.25, 0.10, 0.15, 0.20, 0.30, 0.10];
        for dt in steps {
            let fired = cursor.advance(&events, dt);
            all.extend(fired);
        }

        assert_eq!(all.len(), events.len(), "every event must fire exactly once");
        assert_eq!(cursor.hits_fired(), 2);

        let hits: Vec<_> = all.iter().filter(|e| e.is_hit()).collect();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].hit_ordinal, Some(1));
        assert_eq!(hits[0].time_s, 0.50);
        assert_eq!(hits[1].hit_ordinal, Some(2));
        assert_eq!(hits[1].time_s, 0.90);

        let footsteps: Vec<_> = all.iter().filter(|e| e.is_footstep()).collect();
        assert_eq!(footsteps.len(), 2);

        // Repeated calls after clip completion never double-fire.
        assert!(cursor.advance(&events, 0.5).is_empty());
        assert!(cursor.advance(&events, 0.0).is_empty());
    }

    #[test]
    fn frame_spike_spanning_entire_multi_hit_clip_drops_nothing() {
        let events = vec![
            ev(0.20, "hit:1"),
            ev(0.5333, "hit:2"),
            ev(0.7667, "hit:3"),
        ];
        let mut cursor = HitCursor::new("f3a2a", 1.0, false);
        let fired = cursor.advance(&events, 2.5);
        assert_eq!(fired.len(), 3);
        assert_eq!(fired[0].hit_ordinal, Some(1));
        assert_eq!(fired[1].hit_ordinal, Some(2));
        assert_eq!(fired[2].hit_ordinal, Some(3));
        assert_eq!(cursor.hits_fired(), 3);
        assert!(cursor.is_finished());
        // Zero double-fires afterward.
        assert!(cursor.advance(&events, 0.1).is_empty());
    }

    #[test]
    fn tracks_evade_iframes_and_hitbox_windows_monotonically() {
        // Matches real rk_evade_l event timeline from s_redeemed_combat.mdl!
        let events = vec![
            ev(0.100, "evade_on"),
            ev(0.100, "snd_footstep"),
            ev(0.2667, "evade"),
            ev(0.3333, "snd_footstep"),
            ev(0.4333, "evade_off"),
            ev(0.4333, "snd_footstep"),
            ev(0.4667, "cc:combo"),
            ev(0.4667, "cc:dodge"),
        ];
        let mut cursor = HitCursor::new("rk_evade_l", 0.600, false);

        assert!(!cursor.is_invulnerable());
        let f1 = cursor.advance(&events, 0.05);
        assert!(f1.is_empty());
        assert!(!cursor.is_invulnerable());

        // Cross 0.100s -> evade_on opens i-frames!
        let f2 = cursor.advance(&events, 0.06);
        assert_eq!(f2.len(), 2);
        assert!(f2[0].is_evade_on());
        assert!(cursor.is_invulnerable());

        // Still inside i-frames at 0.35s.
        let _ = cursor.advance(&events, 0.24);
        assert!(cursor.is_invulnerable());

        // Cross 0.4333s -> evade_off closes i-frames!
        let f4 = cursor.advance(&events, 0.10);
        assert!(f4.iter().any(FiredAnimEvent::is_evade_off));
        assert!(!cursor.is_invulnerable());
    }

    #[test]
    fn looping_clip_wrap_and_multi_loop_spike_preserve_all_events() {
        let events = vec![ev(0.10, "snd_footstep"), ev(0.55, "snd_footstep"), ev(0.95, "hit")];
        let mut cursor = HitCursor::new("loop_flurry", 1.0, true);

        // Advance to 0.80 -> fires 0.10 and 0.55 (loop 0).
        let a = cursor.advance(&events, 0.80);
        assert_eq!(a.len(), 2);
        assert!(a.iter().all(|e| e.loop_iteration == 0));

        // Wrap across boundary: 0.80 -> 1.20 (fires 0.95 in loop 0, then 0.10 in loop 1).
        let b = cursor.advance(&events, 0.40);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].time_s, 0.95);
        assert_eq!(b[0].loop_iteration, 0);
        assert_eq!(b[0].hit_ordinal, Some(1));
        assert_eq!(b[1].time_s, 0.10);
        assert_eq!(b[1].loop_iteration, 1);

        // Multi-loop spike: 1.20 -> 3.60 (finishes loop 1: 0.55, 0.95; all of loop 2: 0.10, 0.55, 0.95; loop 3: 0.10, 0.55).
        let c = cursor.advance(&events, 2.40);
        assert_eq!(c.len(), 7);
        assert_eq!(cursor.loop_iteration(), 3);
        assert_eq!(cursor.hits_fired(), 3);
    }

    #[test]
    fn monotonic_advance_to_rejects_backward_jitter() {
        let events = vec![ev(0.0, "hit_on"), ev(0.2, "hit"), ev(0.4, "hit_off")];
        let mut cursor = HitCursor::new("rk_jab", 0.8, false);
        let f0 = cursor.advance_to(&events, 0.0);
        assert_eq!(f0.len(), 1);
        assert!(cursor.is_hitbox_active());
        // Calling 0.0 again does NOT re-emit frame-0 hit_on.
        assert!(cursor.advance_to(&events, 0.0).is_empty());
        // Advance to 0.30 emits hit once.
        let f1 = cursor.advance_to(&events, 0.30);
        assert_eq!(f1.len(), 1);
        assert!(f1[0].is_hit());
        // Backward jitter to 0.15 emits nothing.
        assert!(cursor.advance_to(&events, 0.15).is_empty());
        assert_eq!(cursor.hits_fired(), 1);
    }
}
