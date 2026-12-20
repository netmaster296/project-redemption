//! Obstruction of sounds by the area's geometry: CExoSoundInternal::OcclusionRender
//! GetClosestRecentSound and the 3D voice start's obstruction.
//! "Obstruction".
//!
//! OcclusionRender is time-sliced: from a cursor kept between frames (in the list
//! names: 1 the playing samples, 2 the playing streams) it walks the sources until its budget
//! is spent or it comes back to where it started.
//! A source near (0.5) one whose factor was found for a listener near (0.5) the listener now
//! less than 175 ms *ahead* (the comparison is unsigned: an earlier record never matches, so in
//! practice only one found in the same millisecond does), takes that record instead.
//! As compiled, a walk that starts with no cursor ends when the sample list ends: the streams
//! are reached only after a frame whose budget ran out inside the sample list.

use crate::system::{SoundSystem, SourceId};

/// GetObstructionFactor: how much (0..1) lies between the sound and the listener.
pub trait Occluder {
    fn obstruction(&mut self, from: [f32; 3], to: [f32; 3]) -> f32;
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Obstruction {
    pub listener: [f32; 3],
    pub time: u32,
    pub factor: f32,
}

/// Which list the cursor is in.
pub const LIST_SAMPLES: u8 = 1;
pub const LIST_STREAMS: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OcclusionState {
    /// : the source the next walk starts at (None: the sample list's head).
    pub cursor: Option<SourceId>,
    pub list: u8,
    pub frames: u32,
    pub max_frames: u32,
    /// : the most of the budget a frame found already spent.
    pub max_used: u32,
    pub max_found: u32,
    pub found: u32,
    /// : the longest frame (Render's elapsed ms) that reused a record.
    pub max_frame_ms: u32,
    /// : the budget, ms (3).
    pub budget_ms: u32,
    /// : the budget spent (the 3D voice starts add to it too).
    pub used_ms: u32,
}

impl Default for OcclusionState {
    fn default() -> Self {
        OcclusionState { cursor: None, list: LIST_SAMPLES, frames: 0, max_frames: 0, max_used: 0, max_found: 0, found: 0, max_frame_ms: 0, budget_ms: 3, used_ms: 0 }
    }
}

/// vector_magnitude(a - b) < 0.5.
fn near(a: [f32; 3], b: [f32; 3]) -> bool {
    crate::levels::distance(a, b) < 0.5
}

/// A cursor position: the list and the source.
type Node = Option<(u8, SourceId)>;

impl SoundSystem {
    /// CExoSoundInternal::GetClosestRecentSound: the first 3D source on the playing
    /// sample list, then positional source on the playing stream list, within 0.5 of
    /// `position`, whose record's listener is within 0.5 of `listener` and whose record's time
    /// less `now` is below 175 as an unsigned number: that record.
    pub fn closest_recent_sound(&self, position: [f32; 3], listener: [f32; 3], now: u32) -> Option<Obstruction> {
        let matches = |at: [f32; 3], rec: &Obstruction| near(position, at) && near(listener, rec.listener) && rec.time.wrapping_sub(now) < 0xaf;
        for &id in &self.playing_samples {
            if let Some(s) = self.sample(id)
                && s.three_d
                && matches(s.position, &s.obstruction)
            {
                return Some(s.obstruction);
            }
        }
        for &id in &self.playing_streams {
            if let Some(s) = self.stream(id)
                && s.positional
                && matches(s.position, &s.obstruction)
            {
                return Some(s.obstruction);
            }
        }
        None
    }

    fn find_obstruction(&mut self, position: [f32; 3], frame_ms: Option<u32>, now: u32) -> Obstruction {
        let listener = self.listener.position;
        if let Some(rec) = self.closest_recent_sound(position, listener, now) {
            if let Some(f) = frame_ms
                && self.occlusion.max_frame_ms < f
            {
                self.occlusion.max_frame_ms = f;
            }
            return rec;
        }
        let factor = match self.occluder.as_mut() {
            Some(o) => o.obstruction(position, listener),
            None => 0.0,
        };
        self.occlusion.found += 1;
        if self.occlusion.max_found < self.occlusion.found {
            self.occlusion.max_found = self.occlusion.found;
        }
        Obstruction { listener, time: now, factor }
    }

    pub(crate) fn start_obstruction(&mut self, id: SourceId) {
        let Some(s) = self.sample(id) else { return };
        let position = s.position;
        let began = self.high_res();
        let rec = self.find_obstruction(position, None, began);
        let Some(s) = self.sample_mut(id) else { return };
        s.obstruction = rec;
        self.send_obstruction(id);
        let end = self.high_res();
        self.occlusion.used_ms = self.occlusion.used_ms.wrapping_add(end.wrapping_sub(began));
    }

    /// : the sample's factor to the handle of its 3D slot (whoever holds it).
    fn send_obstruction(&mut self, id: SourceId) {
        let Some(s) = self.sample(id) else { return };
        let (factor, slot) = (s.obstruction.factor, s.slot_3d);
        let Some(k) = slot else { return };
        let h = &self.slot(true, k).handle;
        if let Some(v) = h.voice
            && !h.dead
            && !h.done
        {
            self.backend.obstruction(v, factor);
        }
    }

    fn next_node(&self, list: u8, id: SourceId) -> Node {
        let l = if list == LIST_SAMPLES { &self.playing_samples } else { &self.playing_streams };
        let i = l.iter().position(|&p| p == id)?;
        l.get(i + 1).map(|&p| (list, p))
    }

    fn head(&self, list: u8) -> Node {
        let l = if list == LIST_SAMPLES { &self.playing_samples } else { &self.playing_streams };
        l.first().map(|&p| (list, p))
    }

    /// One source's visit: a playing 3D sample of its own (not fire-and-forget) or a playing
    /// positional stream gets its record; a sample's voice gets the factor, a
    /// stream's panner reads it at its next pan.
    fn visit(&mut self, list: u8, id: SourceId, frame_ms: u32) {
        if list == LIST_SAMPLES {
            let Some(s) = self.sample(id) else { return };
            if !(self.sample_playing(id) && s.three_d && !s.one_shot) {
                return;
            }
            let position = s.position;
            // The visit reads the timer before it asks (the record's time) and after (its own measure, unused).
            let now = self.high_res();
            let rec = self.find_obstruction(position, Some(frame_ms), now);
            let _ = self.high_res();
            let Some(s) = self.sample_mut(id) else { return };
            s.obstruction = rec;
            self.send_obstruction(id);
        } else {
            let Some(s) = self.stream(id) else { return };
            if !(self.stream_playing(id) && s.positional) {
                return;
            }
            let position = s.position;
            let now = self.high_res();
            let rec = self.find_obstruction(position, Some(frame_ms), now);
            let _ = self.high_res();
            if let Some(s) = self.stream_mut(id) {
                s.obstruction = rec;
            }
        }
    }

    /// CExoSoundInternal::OcclusionRender, `frame_ms` Render's elapsed time.
    pub(crate) fn occlusion_render(&mut self, frame_ms: u32) {
        // The cursor is a list node in the engine: the lists' removals move it on (RemoveFromPlayingList
        // RemoveFromStreamingList), so it is always on its list or none.
        let mut cursor: Node = self.occlusion.cursor.map(|id| (self.occlusion.list, id));
        let start = cursor;
        let mut first = true;
        let mut t0 = self.high_res();
        self.occlusion.frames += 1;
        if cursor.is_none() {
            cursor = self.head(LIST_SAMPLES);
            self.occlusion.list = LIST_SAMPLES;
        }
        if cursor.is_none() {
            self.occlusion.frames = 0;
        }
        if self.occlusion.max_used < self.occlusion.used_ms {
            self.occlusion.max_used = self.occlusion.used_ms;
        }
        'end: loop {
            if self.occlusion.budget_ms <= self.occlusion.used_ms {
                break 'end;
            }
            for list in [LIST_SAMPLES, LIST_STREAMS] {
                if self.occlusion.list == list {
                    let mut pos = cursor;
                    let mut done = false;
                    while let Some((l, id)) = pos {
                        if self.occlusion.budget_ms <= self.occlusion.used_ms {
                            break;
                        }
                        self.occlusion.frames = 0;
                        self.visit(l, id, frame_ms);
                        pos = self.next_node(l, id);
                        let now = self.high_res();
                        self.occlusion.used_ms = self.occlusion.used_ms.wrapping_add(now.wrapping_sub(t0));
                        t0 = now;
                        if start == pos {
                            done = true;
                            cursor = pos;
                            break;
                        }
                    }
                    if done {
                        self.occlusion.found = 0;
                        break 'end;
                    }
                    if pos.is_none() {
                        let other = if list == LIST_SAMPLES { LIST_STREAMS } else { LIST_SAMPLES };
                        self.occlusion.list = other;
                        cursor = self.head(other);
                    } else {
                        cursor = pos;
                    }
                    let now = self.high_res();
                    self.occlusion.used_ms = self.occlusion.used_ms.wrapping_add(now.wrapping_sub(t0));
                    t0 = now;
                }
                if list == LIST_SAMPLES && !first && start == cursor {
                    self.occlusion.found = 0;
                    break 'end;
                }
            }
            self.occlusion.found = 0;
            if start == cursor {
                break 'end;
            }
            first = false;
        }
        self.occlusion.cursor = cursor.map(|(_, id)| id);
        self.occlusion.used_ms = 0;
        if self.occlusion.max_frames < self.occlusion.frames {
            self.occlusion.max_frames = self.occlusion.frames;
        }
    }
}
