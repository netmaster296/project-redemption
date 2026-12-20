//! The bar's weights are CClientExoApp's five load steps (set by WinMain and
//! again by the load and the save: 0..4 = 10, 20, 23, 23, 23), whose sum, 99, is
//! the bar's last value before HideLoadScreen. A module change walks them in this order:
//!
//! then MainLoop calls HideLoadScreen(1, 1, 1) and starts the fade in.

/// The five load steps' weights.
#[allow(dead_code)]
pub const STEPS: [u8; 5] = [10, 20, 23, 23, 23];
/// SetLoadBarProgress calls UpdateLoadingScreenHint only below this.
pub const HINT_BELOW: i32 = 0x5f;
/// The label ShowLoadScreen sets (CSWGuiTextParams::SetStrRef(0xa5fd + 0x23 x saving)): "Loading"
/// and "Saving" of the talk table.
pub const LABEL_LOADING: u32 = 0xa5fd;
pub const LABEL_SAVING: u32 = 0xa620;
/// UpdateLoadingScreenHint picks a new hint after this many milliseconds of loading.
pub const HINT_EVERY_MS: u32 = 10_000;

/// ShowLoadScreen's arguments: (fade, music, saving).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Show {
    /// StartGlobalFade(0, 0, 0, black) before the panel is added.
    pub fade: bool,
    /// StartLoadMusic after it (the music is not played here).
    pub music: bool,
    /// The label's string: saving, else loading.
    pub saving: bool,
}

/// CSWCModule::LoadModule's call: `Statistics(this, 1, 1, 0)`.
pub const MODULE_CHANGE: Show = Show { fade: true, music: true, saving: false };
/// (the save writer's): `Statistics(this, 0, 1, 1)`.
pub const SAVE: Show = Show { fade: false, music: true, saving: true };
/// first call (a load from the list): `(1, 1, 0)`.
pub const LOAD: Show = Show { fade: true, music: true, saving: false };

impl Show {
    pub fn label(self) -> u32 {
        if self.saving { LABEL_SAVING } else { LABEL_LOADING }
    }
}

/// A StartGlobalFade (fade in?, wait, length, colour) the path asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fade {
    pub fade_in: bool,
    pub wait: f32,
    pub length: f32,
}

/// ShowLoadScreen's fade: StartGlobalFade(0, 0, 0, black), when its second argument is set and
/// the in-game GUI exists.
pub const SHOW_FADE: Fade = Fade { fade_in: false, wait: 0.0, length: 0.0 };
/// HideLoadScreen(1, ..)'s: the same, before the panel goes.
pub const HIDE_FADE: Fade = Fade { fade_in: false, wait: 0.0, length: 0.0 };
/// MainLoop's, once the module has loaded and no conversation holds it (the in-game GUI's
/// and clear): StartGlobalFade(1, 0.5, 1.0, black); with one up it only sets (the
/// world fade a conversation takes: `Cutscene::take_world_fade`).
pub const FADE_IN: Fade = Fade { fade_in: true, wait: 0.5, length: 1.0 };

/// The truncation does (toward zero).
fn trunc(v: f64) -> i32 {
    v as i32
}

/// The weights as the bar's arithmetic uses them (small integers read as bytes).
fn w(i: usize) -> f64 {
    f64::from(STEPS[i])
}

/// Step 1: AddModuleResources' first value, after `count` resources have been added, `counted`
/// of them hundreds: starts at step 0, `(steps 0 + 1 - step 0) / 15` more each time the counter
/// passes a hundred, never over steps 0 + 1.
pub fn add_resources(hundreds: u32) -> i32 {
    let (lo, hi) = (i32::from(STEPS[0]), i32::from(STEPS[0]) + i32::from(STEPS[1]));
    let delta = (hi - lo) / 15;
    (lo + delta * (hundreds as i32 + 1)).min(hi)
}

/// What AddModuleResources ends on (SetLoadBarProgress(steps 0 + 1)).
pub fn add_resources_end() -> i32 {
    i32::from(STEPS[0]) + i32::from(STEPS[1])
}

/// Step 2: LoadModule's value.
pub fn load_module() -> i32 {
    i32::from(STEPS[0]) + i32::from(STEPS[1])
}

/// Step 3: `k`th (0 to 4) value: the products in the game's order (x87 doubles).
pub fn client_part(k: u32) -> i32 {
    trunc(w(3) * (f64::from(k + 1) / 5.0) + w(1) + w(0))
}

/// Step 4: LoadArea's value for room `i` of `n`.
pub fn load_area(i: u32, n: u32) -> i32 {
    trunc(w(2) * (f64::from(i + 1) / f64::from(n.max(1))) + w(3) + w(1) + w(0))
}

/// Step 5: value for `a` of `b`.
pub fn last_part(a: u8, b: u8) -> i32 {
    trunc(w(4) * (f64::from(a) / f64::from(b.max(1))) + w(3) + w(2) + w(1) + w(0))
}

pub const SAVE_VALUES: [i32; 8] = [0, 5, 10, 15, 20, 25, 30, 100];
/// The load's values, in code order; then 10 (the bar for the module
/// load that follows, the steps set again).
pub const LOAD_VALUES: [i32; 9] = [5, 10, 25, 30, 35, 40, 45, 50, 10];

/// SetLoadBarProgress(value, flag): whether it asks for a new hint (UpdateLoadingScreenHint).
pub fn updates_hint(value: i32, flag: bool) -> bool {
    flag && value < HINT_BELOW
}

/// UpdateLoadingScreenHint's timer: the milliseconds spent since the last hint, kept by
/// the low-resolution timer's differences.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HintTimer {
    spent: u32,
}

impl HintTimer {
    /// A call after `ms` milliseconds since the last: true when ten seconds are up (then the
    /// timer restarts at 0 and the next hint is chosen).
    pub fn update(&mut self, ms: u32) -> bool {
        self.spent += ms;
        if self.spent < HINT_EVERY_MS {
            return false;
        }
        self.spent = 0;
        true
    }
}

/// The bar the screen shows: SetCurValue's clamp to its maximum (100).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bar {
    pub value: i32,
    pub max: i32,
}

impl Default for Bar {
    fn default() -> Self {
        Bar { value: 0, max: 100 }
    }
}

impl Bar {
    pub fn set(&mut self, value: i32) {
        self.value = value.clamp(0, self.max);
    }

    /// The fraction filled.
    pub fn fraction(&self) -> f32 {
        self.value as f32 / self.max as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WinMain's and the load's calls: 10, 20, 23, 23, 23 (sum 99).
    #[test]
    fn the_steps_add_to_99() {
        assert_eq!(STEPS, [10, 20, 23, 23, 23]);
        assert_eq!(STEPS.iter().map(|&s| i32::from(s)).sum::<i32>(), 99);
    }

    /// The module change's bar, in the order the engine sets it: it only goes up, from 11 to 99.
    #[test]
    fn a_module_change_walks_the_bar_from_11_to_99() {
        assert_eq!(add_resources(0), 11);
        assert_eq!(add_resources(1000), 30, "never over steps 0 + 1");
        assert_eq!(add_resources_end(), 30);
        assert_eq!(load_module(), 30);
        let client: Vec<i32> = (0..5).map(client_part).collect();
        assert_eq!(client, [34, 39, 43, 48, 53]);
        assert_eq!(load_area(0, 10), 55);
        assert_eq!(load_area(9, 10), 76);
        assert_eq!(load_area(0, 1), 76);
        assert_eq!(last_part(0, 4), 76);
        assert_eq!(last_part(4, 4), 99);
        let walk = [add_resources(0), add_resources_end(), load_module(), client[0], client[4], load_area(0, 7), load_area(6, 7), last_part(1, 3), last_part(3, 3)];
        assert!(walk.windows(2).all(|p| p[0] <= p[1]), "{walk:?}");
    }

    /// The hint changes only while the bar is under 0x5f (95) and the call asks for it.
    #[test]
    fn the_hint_asks_below_95_with_the_flag() {
        assert!(updates_hint(30, true));
        assert!(updates_hint(94, true));
        assert!(!updates_hint(95, true));
        assert!(!updates_hint(99, true));
        assert!(!updates_hint(30, false));
        // The save's calls carry the flag 0, the load's and the module change's 1.
        assert!(SAVE_VALUES.iter().all(|&v| !updates_hint(v, false)));
    }

    /// ShowLoadScreen's arguments at the three callers, and the label each takes.
    #[test]
    fn the_callers_show_the_screen_as_game_calls_it() {
        assert_eq!(MODULE_CHANGE, Show { fade: true, music: true, saving: false });
        assert_eq!(SAVE, Show { fade: false, music: true, saving: true });
        assert_eq!(MODULE_CHANGE.label(), 0xa5fd);
        assert_eq!(SAVE.label(), 0xa620);
        assert_eq!(FADE_IN, Fade { fade_in: true, wait: 0.5, length: 1.0 });
    }

    /// The hint timer: ten seconds of loading, then the timer restarts.
    #[test]
    fn a_hint_comes_after_ten_seconds() {
        let mut t = HintTimer::default();
        assert!(!t.update(9_999));
        assert!(t.update(1));
        assert!(!t.update(5_000));
        assert!(t.update(5_000));
    }

    #[test]
    fn the_bar_is_clamped_to_its_maximum() {
        let mut b = Bar::default();
        b.set(40);
        assert_eq!(b.fraction(), 0.4);
        b.set(120);
        assert_eq!(b.value, 100);
        b.set(-3);
        assert_eq!(b.value, 0);
    }
}
