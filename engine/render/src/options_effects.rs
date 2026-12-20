//! The renderer state that wgpu cannot change under a running window (the anti-aliasing mode, the
//! texture pack, the anisotropy, v-sync) is held and printed; the engine applies those through
//! ReInitAurora, which the Graphics screen's back key asks for (`Request::Reinit`).

use tsl_render::options_setters::SetterCalls;

/// One renderer, sound or font call a setter made, in the game's words.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Effect {
    Shadows(bool),
    SoftShadows(bool),
    Grass(bool),
    FrameBuffer(bool),
    /// AurSetAntiAliasingMode.
    AntiAliasing(u32),
    /// SetTexturePack.
    TexturePack(u32),
    Anisotropy(u32),
    VSync(bool),
    /// CSWGuiManager::UpdateAllFonts.
    UpdateAllFonts,
    /// + 0x48.
    GuiScale(f32),
    /// : the mouse mode, true for the software cursor.
    MouseMode(bool),
    Music(f32),
    Voice(f32),
    SoundEffects(f32),
    ForceSpeedOff,
    /// : the party's members that can level up do (Auto Level Up NPCs turned on).
    PartyLevelUp,
    /// The party's frame buffer effect swap: the creature, the effect removed and the one added.
    PartySwap { creature: u32, removed: u32, added: u32 },
}

/// The `SetterCalls` of the options screens: every call recorded, the questions answered as the
/// standalone engine has it (a GUI manager, a client app and a sound engine; the party is the host's).
#[derive(Clone, Debug, Default)]
pub struct Fx {
    pub effects: Vec<Effect>,
    /// The party's creatures with the persistent effects they hold (the host fills it when a party exists).
    pub party: Vec<(u32, Vec<u32>)>,
    /// AurCheckFrameBufferModificationsAvailable.
    pub frame_buffer_available: bool,
    /// Nothing exists yet (the options read before the engine starts: LoadOptions at start-up).
    pub bare: bool,
}

impl Fx {
    /// The engine is up: the manager, the client and the sound engine answer.
    pub fn up() -> Fx {
        Fx { frame_buffer_available: true, ..Fx::default() }
    }

    /// Nothing is up (a bare `ClientOptions::default`, a load before the engine): every call is recorded
    /// but the guards (GUI manager, client app, sound engine) say no.
    pub fn bare() -> Fx {
        Fx { bare: true, ..Fx::default() }
    }
}

impl tsl_render::options_save::OptionsCalls for Fx {
    fn set_render_option_flag(&mut self, value: f32) {
        self.effects.push(Effect::GuiScale(value));
    }
    fn set_defaults(&mut self) {}
    fn set_global_option_flag(&mut self, _: u32) {}
    fn party_level_up(&mut self) {
        self.effects.push(Effect::PartyLevelUp);
    }
    fn server(&self) -> bool {
        !self.bare
    }
}

impl SetterCalls for Fx {
    fn shadows_on(&mut self) {
        self.effects.push(Effect::Shadows(true));
    }
    fn shadows_off(&mut self) {
        self.effects.push(Effect::Shadows(false));
        self.effects.push(Effect::SoftShadows(false));
    }
    fn soft_shadows_on(&mut self) {
        self.effects.push(Effect::SoftShadows(true));
        self.effects.push(Effect::Shadows(true));
    }
    fn soft_shadows_off(&mut self) {
        self.effects.push(Effect::SoftShadows(false));
    }
    fn grass_on(&mut self) {
        self.effects.push(Effect::Grass(true));
    }
    fn grass_off(&mut self) {
        self.effects.push(Effect::Grass(false));
    }
    fn set_anti_aliasing_mode(&mut self, mode: u32) {
        self.effects.push(Effect::AntiAliasing(mode));
    }
    fn set_texture_pack(&mut self, quality: u32) {
        self.effects.push(Effect::TexturePack(quality));
    }
    fn set_anisotropy(&mut self, level: u32) {
        self.effects.push(Effect::Anisotropy(level));
    }
    fn set_vsync(&mut self, on: u32) {
        self.effects.push(Effect::VSync(on != 0));
    }
    fn frame_buffer_on(&mut self) {
        self.effects.push(Effect::FrameBuffer(true));
    }
    fn frame_buffer_off(&mut self) {
        self.effects.push(Effect::FrameBuffer(false));
    }
    fn get_party(&mut self) -> u32 {
        u32::from(!self.party.is_empty())
    }
    fn party_count(&mut self, _: u32) -> u32 {
        self.party.len() as u32
    }
    fn get_character(&mut self, _: u32, index: u32) -> u32 {
        self.party.get(index as usize).map_or(0, |p| p.0)
    }
    fn has_effect(&mut self, creature: u32, id: u32) -> bool {
        self.party.iter().any(|p| p.0 == creature && p.1.contains(&id))
    }
    fn frame_buffer_modifications_available(&mut self) -> bool {
        self.frame_buffer_available
    }
    fn remove_effect(&mut self, creature: u32, id: u32) {
        // Recorded with the add that follows it.
        self.effects.push(Effect::PartySwap { creature, removed: id, added: 0 });
    }
    fn add_effect(&mut self, creature: u32, id: u32) {
        if let Some(Effect::PartySwap { creature: c, added, .. }) = self.effects.last_mut()
            && *c == creature
            && *added == 0
        {
            *added = id;
        }
    }
    fn gui_manager(&self) -> bool {
        !self.bare
    }
    fn update_all_fonts(&mut self) {
        self.effects.push(Effect::UpdateAllFonts);
    }
    fn set_gui_manager_scale(&mut self, value: f32) {
        self.effects.push(Effect::GuiScale(value));
    }
    fn client_app(&self) -> bool {
        !self.bare
    }
    fn set_mouse_mode(&mut self, software: u32) {
        self.effects.push(Effect::MouseMode(software != 0));
    }
    fn sound_engine(&self) -> bool {
        !self.bare
    }
    fn music_volume(&mut self, volume: f32) {
        self.effects.push(Effect::Music(volume));
    }
    fn voice_volume(&mut self, volume: f32) {
        self.effects.push(Effect::Voice(volume));
    }
    fn effects_volume(&mut self, volume: f32) {
        self.effects.push(Effect::SoundEffects(volume));
    }
}

/// The renderer, sound and font state the effects set: the game's globals, as the viewer holds them.
#[derive(Clone, Debug, PartialEq)]
pub struct Applied {
    pub shadows: bool,
    pub soft_shadows: bool,
    pub grass: bool,
    pub frame_buffer: bool,
    /// AurSetAntiAliasingMode's mode, the texture pack, the anisotropy, v-sync: held for ReInitAurora.
    pub anti_aliasing: u32,
    pub texture_pack: u32,
    pub anisotropy: u32,
    pub vsync: bool,
    /// The sound engine's music, voiceover and effects volumes (0 .. 1).
    pub volumes: [f32; 3],
    /// The mouse mode: true for the software cursor (the game's own images drawn by the GUI).
    pub software_cursor: bool,
    /// CSWGuiManager::UpdateAllFonts calls so far (the small fonts switch).
    pub font_updates: u32,
    /// + 0x48.
    pub gui_scale: f32,
    pub render: tsl_render::render_options::RenderOptions,
}

impl Default for Applied {
    /// The globals at start-up (render_options.rs: the game's statics, soft shadows on until LoadOptions reads the
    /// ini's Shadows, AllowSoftShadows and Soft Shadows), the volumes full, the software cursor.
    fn default() -> Applied {
        let render = tsl_render::render_options::RenderOptions::default();
        let mut a = Applied {
            shadows: true,
            soft_shadows: true,
            grass: true,
            frame_buffer: true,
            anti_aliasing: 0,
            texture_pack: 0,
            anisotropy: 0,
            vsync: true,
            volumes: [1.0; 3],
            software_cursor: true,
            font_updates: 0,
            gui_scale: 1.0,
            render,
        };
        a.sync();
        a
    }
}

/// What the renderer setters call out for the standalone renderer: wgpu has a present mode for every swap interval
/// the interval itself is applied at the renderer's next start (`Applied::vsync`).
struct SwapControl;

impl tsl_render::render_options::RenderOptionCalls for SwapControl {
    fn init_extensions(&mut self) {}
    fn swap_control(&mut self) -> bool {
        true
    }
    fn swap_interval(&mut self, _: u32) {}
}

impl Applied {
    /// The switches from the renderer's globals.
    fn sync(&mut self) {
        let r = &self.render;
        self.shadows = r.shadows != 0;
        self.soft_shadows = r.soft_shadows != 0;
        self.grass = r.grass != 0;
        self.frame_buffer = r.frame_buffer != 0;
        self.anisotropy = r.anisotropy;
        self.vsync = r.vsync != 0;
    }

    /// One effect applied (the renderer's through its setter: also clears soft shadows
    /// also sets shadows, keeps a level above the ceiling out); the log line for the ones the viewer
    /// can't change live.
    pub fn apply(&mut self, e: Effect) -> Option<String> {
        let line = self.apply_one(e);
        self.sync();
        line
    }

    fn apply_one(&mut self, e: Effect) -> Option<String> {
        let r = &mut self.render;
        match e {
            Effect::Shadows(true) => r.render_opt_step_02(),
            Effect::Shadows(false) => r.render_opt_step_03(),
            Effect::SoftShadows(true) => r.render_opt_step_06(),
            Effect::SoftShadows(false) => r.render_opt_step_07(),
            Effect::Grass(true) => r.render_opt_step_04(),
            Effect::Grass(false) => r.render_opt_step_05(),
            Effect::FrameBuffer(true) => r.render_opt_step_08(),
            Effect::FrameBuffer(false) => r.render_opt_step_09(),
            Effect::AntiAliasing(m) => {
                self.anti_aliasing = m;
                return Some(format!("anti-aliasing {m} (the next start of the renderer)"));
            }
            Effect::TexturePack(q) => {
                self.texture_pack = q;
                return Some(format!("texture pack {q} (the next start of the renderer)"));
            }
            Effect::Anisotropy(a) => {
                let kept = r.render_opt_step_11(a) == a;
                return Some(if kept {
                    format!("anisotropy {a} (the next start of the renderer)")
                } else {
                    format!("anisotropy {a} above the ceiling {}: kept {}", r.max_anisotropy, r.anisotropy)
                });
            }
            Effect::VSync(on) => {
                r.render_opt_step_12(&mut SwapControl, u8::from(on));
                return Some(format!("v-sync {} (the next start of the renderer)", if on { "on" } else { "off" }));
            }
            Effect::UpdateAllFonts => self.font_updates += 1,
            Effect::GuiScale(v) => self.gui_scale = v,
            Effect::MouseMode(software) => self.software_cursor = software,
            Effect::Music(v) => {
                self.volumes[0] = v;
                crate::ui_audio::with(|a| a.music_slider(v));
                tsl_render::sound_calls::push(tsl_render::sound_calls::Call::MusicSlider(v));
            }
            Effect::Voice(v) => {
                self.volumes[1] = v;
                crate::ui_audio::with(|a| a.voice_slider(v));
                tsl_render::sound_calls::push(tsl_render::sound_calls::Call::VoiceSlider(v));
            }
            Effect::SoundEffects(v) => {
                self.volumes[2] = v;
                crate::ui_audio::with(|a| a.effects_slider(v));
                tsl_render::sound_calls::push(tsl_render::sound_calls::Call::EffectsSlider(v));
            }
            Effect::PartySwap { .. } | Effect::PartyLevelUp | Effect::ForceSpeedOff => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_render::options_save::Fields;
    use tsl_render::options_setters as os;

    #[test]
    fn the_shadow_calls_chain_as_expected_leaf_functions_do() {
        let mut o = Fields::default();
        let mut fx = Fx::up();
        os::set_shadows(&mut o, &mut fx, 0);
        os::set_soft_shadows(&mut o, &mut fx, 1);
        assert_eq!(fx.effects, [Effect::Shadows(false), Effect::SoftShadows(false), Effect::SoftShadows(true), Effect::Shadows(true)]);
        let mut a = Applied { shadows: true, ..Applied::default() };
        for e in &fx.effects[..2] {
            a.apply(*e);
        }
        assert!(!a.shadows && !a.soft_shadows);
        a.apply(fx.effects[2]);
        a.apply(fx.effects[3]);
        assert!(a.shadows && a.soft_shadows);
    }

    /// The effects go through the renderer's setters (render_options.rs): the statics have soft shadows on
    /// clears them by itself; keeps a level above the ceiling (16.0) out; stores the byte.
    #[test]
    fn the_effects_go_through_the_renderers_setters() {
        let mut a = Applied::default();
        assert!(a.shadows && a.soft_shadows && a.grass && a.frame_buffer && a.vsync);
        assert_eq!((a.anisotropy, a.render.anisotropy_returned), (1, 0));
        a.apply(Effect::Shadows(false));
        assert!(!a.shadows && !a.soft_shadows, "calls");
        a.apply(Effect::SoftShadows(true));
        assert!(a.shadows && a.soft_shadows, "calls");
        assert_eq!(a.apply(Effect::Anisotropy(8)).as_deref(), Some("anisotropy 8 (the next start of the renderer)"));
        assert_eq!(a.anisotropy, 8);
        assert_eq!(a.apply(Effect::Anisotropy(32)).as_deref(), Some("anisotropy 32 above the ceiling 16: kept 8"));
        assert_eq!((a.anisotropy, a.render.anisotropy_returned), (8, 8));
        a.apply(Effect::VSync(false));
        assert!(!a.vsync);
        assert_eq!(a.render.vsync, 0);
        a.apply(Effect::FrameBuffer(false));
        a.apply(Effect::Grass(false));
        assert!(!a.frame_buffer && !a.grass);
        assert_eq!((a.render.frame_buffer, a.render.grass), (0, 0));
    }

    /// The frame buffer setter swaps the persistent effect of the party's members that hold the other form.
    #[test]
    fn the_frame_buffer_swaps_the_partys_effects() {
        let mut o = Fields::default();
        let mut fx = Fx { party: vec![(7, vec![os::VFX_FRAME_BUFFER_ON]), (8, vec![])], frame_buffer_available: true, ..Fx::default() };
        os::set_frame_buffer(&mut o, &mut fx, 0);
        assert_eq!(fx.effects, [Effect::FrameBuffer(false)]);
        let mut fx = Fx { party: vec![(7, vec![os::VFX_FRAME_BUFFER_ON]), (8, vec![])], frame_buffer_available: true, ..Fx::default() };
        os::set_frame_buffer(&mut o, &mut fx, 1);
        assert_eq!(fx.effects, [Effect::FrameBuffer(true), Effect::PartySwap { creature: 7, removed: os::VFX_FRAME_BUFFER_ON, added: os::VFX_FRAME_BUFFER_OFF }]);
    }

    /// Nothing is up while the options are read before the engine: the guards say no.
    #[test]
    fn a_bare_start_makes_no_font_volume_or_cursor_calls() {
        let mut o = Fields::default();
        let mut fx = Fx::bare();
        os::set_small_fonts(&mut o, &mut fx, 1);
        os::sound_volumes(&o, &mut fx);
        os::set_hardware_cursor(&mut o, &mut fx, 0);
        assert!(fx.effects.is_empty());
        let mut fx = Fx::up();
        os::set_hardware_cursor(&mut o, &mut fx, 0);
        os::set_small_fonts(&mut o, &mut fx, 1);
        assert_eq!(fx.effects, [Effect::MouseMode(true), Effect::UpdateAllFonts]);
    }
}
