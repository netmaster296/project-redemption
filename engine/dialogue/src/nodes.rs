//! A loaded dialogue (`model::Dlg`) as the steps read it (`flow::Nodes`). Indexes past the
//! arrays answer defaults: the game reads whatever follows its array there (a link Index equal
//! to its list's length loads), which only a host over the game's memory can reproduce.

use crate::flow::{CameraFields, FadeFields, LinkAt, NodeAt, Nodes, Params};
use crate::model::{Dlg, Link, Node, Res, Which};

impl Dlg {
    pub fn node(&self, n: NodeAt) -> Option<&Node> {
        match n {
            NodeAt::Entry(i) => self.entries.get(i as usize),
            NodeAt::Reply(i) => self.replies.get(i as usize),
        }
    }

    pub fn link(&self, at: LinkAt) -> Option<&Link> {
        match at {
            LinkAt::Start(i) => self.starting.get(i as usize),
            LinkAt::Entry(e, i) => self.entries.get(e as usize)?.links.get(i as usize),
            LinkAt::Reply(r, i) => self.replies.get(r as usize)?.links.get(i as usize),
        }
    }
}

impl Nodes for Dlg {
    fn entry_count(&self) -> u32 {
        // +4 is EntryList's count, also for a load that failed part way.
        self.entry_count
    }

    fn start_count(&self) -> u32 {
        self.starting_count
    }

    fn link_count(&self, n: NodeAt) -> u32 {
        self.node(n).map_or(0, |n| n.link_count)
    }

    fn link_index(&self, at: LinkAt) -> u32 {
        self.link(at).map_or(0, |l| l.index)
    }

    fn link_script(&self, at: LinkAt, which: Which) -> Res {
        self.link(at).map_or([0; 16], |l| if which == Which::Active { l.active } else { l.active2 })
    }

    fn link_params(&self, at: LinkAt, which: Which) -> Params {
        self.link(at).map_or_else(Params::default, |l| match which {
            Which::Active => Params { ints: l.params, text: l.param_str.clone() },
            Which::Active2 => Params { ints: l.params2, text: l.param_str2.clone() },
        })
    }

    fn link_not(&self, at: LinkAt, which: Which) -> bool {
        self.link(at).is_some_and(|l| if which == Which::Active { l.not != 0 } else { l.not2 != 0 })
    }

    fn link_logic(&self, at: LinkAt) -> i32 {
        self.link(at).map_or(0, |l| l.logic)
    }

    fn display_inactive(&self, at: LinkAt) -> bool {
        self.link(at).is_some_and(|l| l.display_inactive == Some(true))
    }

    fn speaker(&self, entry: u32) -> Vec<u8> {
        self.entries.get(entry as usize).map_or_else(Vec::new, |n| n.speaker.clone())
    }

    fn listener(&self, n: NodeAt) -> Vec<u8> {
        self.node(n).map_or_else(Vec::new, |n| n.camera.listener.clone())
    }

    fn node_script(&self, n: NodeAt, which: Which) -> Res {
        self.node(n).map_or([0; 16], |n| if which == Which::Active { n.script } else { n.script2 })
    }

    fn node_params(&self, n: NodeAt, which: Which) -> Params {
        self.node(n).map_or_else(Params::default, |n| match which {
            Which::Active => Params { ints: n.params, text: n.param_str.clone() },
            Which::Active2 => Params { ints: n.params2, text: n.param_str2.clone() },
        })
    }

    fn quest(&self, n: NodeAt) -> (Vec<u8>, u32) {
        self.node(n).map_or((Vec::new(), 0), |n| (n.quest.clone(), n.quest_entry))
    }

    fn plot(&self, n: NodeAt) -> (i32, u32) {
        self.node(n).map_or((0, 0), |n| (n.plot_index, n.plot_xp))
    }

    fn wait_flags(&self, n: NodeAt) -> u32 {
        self.node(n).map_or(0, |n| n.wait_flags)
    }

    fn delay(&self, n: NodeAt) -> u32 {
        self.node(n).map_or(0, |n| n.delay)
    }

    fn delay_source(&self, n: NodeAt) -> u32 {
        self.node(n).map_or(u32::MAX, |n| n.delay_source)
    }

    fn unskippable(&self, n: NodeAt) -> u32 {
        self.node(n).map_or(0, |n| n.unskippable as u32)
    }

    fn sound_exists(&self, n: NodeAt) -> u8 {
        self.node(n).map_or(0, |n| n.sound_exists)
    }

    fn end_script(&self, abort: bool) -> Res {
        if abort { self.end_abort } else { self.end_conversation }
    }

    fn anims(&self, n: NodeAt) -> Vec<(Vec<u8>, u16)> {
        self.node(n).map_or_else(Vec::new, |n| n.anims.iter().map(|a| (a.participant.clone(), a.animation)).collect())
    }

    fn camera(&self, n: NodeAt) -> CameraFields {
        let Some(node) = self.node(n) else { return crate::entry::Row::constructed_camera() };
        let c = &node.camera;
        CameraFields {
            angle: c.angle,
            id: c.id as u32,
            cam_height: c.cam_height,
            target_height: c.target_height,
            animation: c.animation,
            fov: c.fov,
            video_effect: c.video_effect as u32,
        }
    }

    fn fade(&self, n: NodeAt) -> FadeFields {
        self.node(n).map_or_else(FadeFields::default, |n| FadeFields { kind: n.fade_type, color: n.fade_color, length: n.fade_length, delay: n.fade_delay })
    }

    fn no_vo(&self, n: NodeAt) -> u32 {
        self.node(n).map_or(0, |n| n.no_vo)
    }

    fn skippable(&self) -> u32 {
        self.skippable
    }

    fn unequip(&self) -> (u32, u32) {
        (self.unequip_items, self.unequip_head_item)
    }

    fn text(&self, n: NodeAt) -> Option<crate::model::LocText> {
        self.node(n).and_then(|n| n.text.clone())
    }

    fn sound(&self, n: NodeAt) -> Res {
        self.node(n).map_or([0; 16], |n| n.sound)
    }
}
