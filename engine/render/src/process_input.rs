use crate::client_input::{ClientApp, EventEntry, INVALID};

/// CClientExoAppInternal's fields ProcessInput reads and writes besides
/// [`App`](crate::client_input::App)'s.
#[derive(Clone, Debug, PartialEq)]
pub struct Process {
    /// : ProcessInput does nothing while set.
    pub frozen: u32,
    pub history: [u32; 10],
    pub history_len: u8,
    /// : the drive's pad camera flag.
    pub f288: u32,
    /// : the blocked drive animation's wait.
    pub drive_wait: f32,
    pub drive_timer: f32,
    pub auto_pause_delay: f32,
    /// : the player's id (the hit check's ignore list).
    pub player_id: u32,
    /// : the passive list (12-byte entries: the id, the line of sight byte, the rest).
    pub passive: Vec<PassiveEntry>,
}

impl Default for Process {
    fn default() -> Process {
        Process { frozen: 0, history: [0; 10], history_len: 0, f288: 0, drive_wait: 0.0, drive_timer: 0.0, auto_pause_delay: 0.0, player_id: INVALID, passive: Vec::new() }
    }
}

/// One passive list entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PassiveEntry {
    pub id: u32,
    /// +4: line of sight, 0xff unknown.
    pub sight: u8,
}

/// The virtual method slots ProcessInput calls on the scene's objects.
pub mod slot {
    pub const AS_OBJECT: u32 = 0xc;
    pub const AS_DOOR: u32 = 0x14;
    pub const AS_CREATURE: u32 = 0x2c;
    pub const AS_ITEM: u32 = 0x34;
    pub const AS_TRIGGER: u32 = 0x3c;
    pub const AS_PLACEABLE: u32 = 0x4c;
    /// The Gob's object (its user data) and its kind.
    pub const GOB_OBJECT: u32 = 0x70;
    pub const GOB_KIND: u32 = 0x78;
    /// The server creature's dead test.
    pub const DEAD: u32 = 0x94;
    pub const IS_HOSTILE: u32 = 0x138;
}

/// What ProcessInput asks besides [`ClientApp`].
pub trait ProcessHost: ClientApp {
    fn process(&mut self) -> &mut Process;

    /// A zero-argument virtual method of a scene object (`slot` the byte offset) answering a dword.
    fn vcall(&mut self, object: u32, slot: u32) -> u32;
    /// A dword field of a scene object.
    fn field(&self, object: u32, offset: u32) -> u32;

    /// (the input events' handler): its "moved" bits.
    fn handle_event(&mut self, event: u32, value: u32) -> u32 {
        crate::client_input::input_event(self, event, value)
    }
    fn capture_playback(&self) -> bool;
    fn play_back(&mut self);
    /// The app timer's GetSnapshotTimeDifference, its low dword.
    fn snapshot_difference(&self) -> i32;
    fn input_frame_time(&mut self, seconds: f32);
    /// The client module's name is 107PER (GetModuleName and CompareNoCase): None for no module.
    fn module_is_107per(&self) -> Option<bool>;
    /// : CExoInput has events.
    fn events_pending(&self) -> bool;
    fn get_events(&mut self, class: i32) -> Vec<EventEntry>;
    /// The capture (GetCaptureEvents, GetCaptureEventFile) and WriteEventToFile.
    fn capturing(&self) -> bool;
    fn capture_event(&mut self, index: u32);
    /// The in-game GUI's.
    fn gui_f4(&self) -> u32;
    fn mouse_in_window(&self) -> bool;
    fn manager_mouse_move(&mut self, x: i32, y: i32);
    fn manager_global(&self) -> bool;
    fn reset_tooltip_timer(&mut self);

    // The pick.
    /// The GUI manager's +8: the control under the mouse.
    fn control_under_mouse(&self) -> u32;
    fn set_control_under_mouse(&mut self, control: u32);
    fn target_menu_part(&mut self, control: u32) -> u8;
    /// CClientExoAppInternal::HandleMouseOver: the object, the point, the flag.
    fn handle_mouse_over(&mut self, object: u32, point: [f32; 3], flag: u32);
    /// The main interface's (the object under the mouse).
    fn set_sticky_target(&mut self, id: u32);
    /// The GUI manager global's mouse x, y (+0, +4) and its height.
    fn manager_mouse(&self) -> (i32, i32, i16);
    fn empty_hit_ignore(&mut self);
    fn add_hit_ignore(&mut self, id: u32);
    fn set_hit_ignore(&mut self);
    /// The module camera's virtual method (x, y, &point, &hit info): the ray through (x, y). The
    /// camera writes the point (kept from the last ray where it doesn't) and the Gob hit (the
    /// CHitInfo's, 0 for none).
    fn camera_hit(&mut self, x: i32, y: i32, point: &mut [f32; 3]) -> u32;
    /// The module camera's virtual method : its position.
    fn camera_position(&mut self) -> [f32; 3];
    /// CSWCPlaceable::GetServerPlaceable.
    fn server_placeable(&self, placeable: u32) -> u32;
    /// placeables.2da's IgnoreStaticHitcheck
    /// for an appearance row: the value (0 when the reader leaves it).
    fn ignore_static_hitcheck(&self, row: u32) -> u32;
    /// CSWCObject::GetCurrentAnimation.
    fn current_animation(&self, object: u32) -> u16;
    /// CSWCCreature::GetServerCreature of a client creature handle.
    fn server_of(&self, creature: u32) -> u32;
    /// The server creature's virtual method (0): its current hit points.
    fn hit_points(&mut self, server: u32) -> i16;
    /// CSWCArea::GetIsObjectCorpse on the module's area.
    fn is_corpse(&self, id: u32) -> bool;
    /// : the client object of an id (0 for none).
    fn object_by_id(&self, id: u32) -> u32;
    /// CSWCItem::GetEquippedBy (0x7fd840).
    fn equipped_by(&self, item: u32) -> u32;
    /// CSWCModule::GetMiniGame (0x7fae30).
    fn module_minigame(&self) -> u32;
    fn party_character(&self, index: u32) -> u32;
    /// The game object of a passive list id (CGameObjectArray::GetGameObject): 0 for none.
    fn game_object(&self, id: u32) -> u32;
    fn line_of_sight(&mut self, object: u32) -> u8;
    fn reticle_point(&mut self, object: u32) -> [f32; 3];
    fn sticky_threshold(&mut self, object: u32) -> f32;
    fn position(&self, object: u32) -> [f32; 3];
    fn main_interface_7c(&self) -> (i32, u32);

    // Mouse look's release of the selected control.
    fn selectable_parent(&self, control: u32) -> u32;
    fn control_deselect(&mut self, control: u32);

    // The capture of the player's position (GetCaptureEventFile, the Format and CExoFile::Write).
    fn capture_position(&mut self, position: [f32; 3]);

    // The drive.
    /// CExoInput::PollInput: an axis (the value comes back in return value).
    fn poll(&mut self, event: u32, class: u32) -> f32;
    /// on GetInGameGui: the GUI holds the drive.
    fn gui_holds_drive(&mut self) -> bool;
    /// The player control's.
    fn control_c(&self) -> u32;
    /// The module camera's virtual method (0x106a, or -1 for the pad's camera): the behaviour.
    fn camera_behaviour(&mut self, kind: i32) -> u32;
    fn behaviour_kind(&mut self, behaviour: u32) -> u32;
    fn set_pad_camera(&mut self, behaviour: u32, targets: [f32; 5]);
    /// CSWCModule::AcclTiltCamera (0x7f3de0).
    fn accel_tilt_camera(&mut self, amount: f32);
    /// The player control's virtual methods: +0 the x axis, +8 the y axis, the walk, the
    /// speed (return value), the frame.
    fn control_x(&mut self, x: f32);
    fn control_y(&mut self, y: f32);
    fn control_walk(&mut self, walk: u32);
    fn control_speed(&mut self) -> f32;
    fn control_frame(&mut self, dt: f32);
    /// : the mouse's travel this frame.
    fn mouse_travel(&mut self) -> (f32, f32);
    /// : the camera aims.
    fn aiming(&self) -> bool;
    /// camerastyle.2da's row 0 by column: the value
    /// the reader writes (a missing column: the table's default).
    fn camera_style(&self, column: &str) -> f32;
    fn behaviour_190(&self, behaviour: u32) -> f32;
    fn behaviour_194(&self, behaviour: u32) -> f32;
    fn set_behaviour_190(&mut self, behaviour: u32, value: f32);
    fn set_behaviour_194(&mut self, behaviour: u32, value: f32);
    /// CSWCCreature::IsDriveAnimationBlocked.
    fn drive_animation_blocked(&self, creature: u32) -> u32;
    /// The drive's interruption: ClearAllActions, AbortFireForgetAnimation(0)
    /// SetLockOrientationToObject(INVALID, 0), SetEngagedState(0), ClearCombatCamera on the
    /// behaviour,.
    fn interrupt_actions(&mut self, creature: u32);
    fn clear_combat_camera(&mut self, behaviour: u32);
    fn creature_input_step(&mut self, creature: u32);
    fn party_index(&self, id: u32) -> i32;
    fn member_message(&self, index: i32) -> u32;
    fn set_combat_message(&mut self, index: i32, message: u32);

    // The minigame.
    /// CExoInput's : the mouse's position as the minigames read it.
    fn mouse_relative(&mut self) -> (f32, f32);
    fn minigame_kind(&self, minigame: u32) -> u32;
    fn minigame_axes(&mut self, minigame: u32, axes: [f32; 3], dt: f32);
    fn minigame_520(&mut self, minigame: u32, a: f32, b: f32, dt: f32);
    fn minigame_4e0(&mut self, minigame: u32, a: f32, b: f32, dt: f32);
    fn minigame_650(&mut self, minigame: u32, dt: f32);
    /// : the mouse axis' divisor.
    fn mouse_divisor(&self) -> f32;
    /// CClientExoApp::GetInputClass.
    fn input_class_now(&self) -> i32;
    fn manager_size(&self) -> (i16, i16);
    fn set_mouse_pos(&mut self, x: i32, y: i32, flag: u32);
}

/// ProcessInput's clamp of an axis to -1..= 1, polling it again for each read of it as the engine
/// does: `v < -1? -1 : v`, then above 1 gives 1, else `v < -1? -1 : v` (each test an ordered
/// one: a NaN passes through).
pub(crate) fn clamped<C: ProcessHost + ?Sized>(c: &mut C, event: u32, class: u32) -> f32 {
    let first = c.poll(event, class);
    let low = if first < -1.0 { -1.0 } else { c.poll(event, class) };
    if low > 1.0 {
        1.0
    } else {
        let v = c.poll(event, class);
        if v < -1.0 { -1.0 } else { c.poll(event, class) }
    }
}

/// The minigames' clamp of two axes' sum (each sum `poll(b) + poll(a)` at 53 bits, polled again
/// for each read, the middle value kept as a double, as [`clamped`]).
fn clamped_sum<C: ProcessHost + ?Sized>(c: &mut C, a: u32, b: u32) -> f32 {
    let sum = |c: &mut C| {
        let x = c.poll(a, 1);
        let y = c.poll(b, 1);
        x87::add(x87::load(y), x87::load(x))
    };
    let first = sum(c);
    let low = if first < -1.0 { -1.0 } else { sum(c) };
    if low > 1.0 {
        1.0
    } else {
        let v = sum(c);
        if v < -1.0 { -1.0 } else { x87::store(sum(c)) }
    }
}

/// The same clamp of a value read once.
fn clamp_unit(v: f32) -> f32 {
    let low = if v < -1.0 { -1.0 } else { v };
    if low > 1.0 {
        1.0
    } else if v < -1.0 {
        -1.0
    } else {
        v
    }
}

/// CClientExoAppInternal::ProcessInput for a frame of `dt` seconds.
pub fn process_input<C: ProcessHost + ?Sized>(c: &mut C, dt: f32) {
    if c.globals().pad_event != 0 {
        c.globals().pad_event = 0;
        c.handle_event(1, 0x80);
    }
    // fcomp 0.0, test ah, 0x41, jne: only above 0 (not NaN) counts down.
    let hold = c.globals().hold;
    if hold > 0.0 {
        c.globals().hold = fsub(hold, dt);
        return;
    }
    if c.process().frozen != 0 {
        return;
    }
    let mut look = c.globals().mouse_look;
    let class = c.app().input_class;
    if c.options_game() >> 1 & 1 != 0 && class != 2 && class != 3 {
        look = u32::from(look == 0);
    }
    if c.capture_playback() {
        c.play_back();
        return;
    }
    let frame = (f64::from(c.snapshot_difference()) / 1e6) as f32;
    c.input_frame_time(frame);
    let force = c.module_is_107per() == Some(true) && c.app().input_class == 3;
    if c.events_pending() || force {
        events(c, look);
        pick(c, look);
    }
    // 5. Mouse look lets go of the GUI's selected control.
    if look != 0 {
        let control = c.control_under_mouse();
        if control != 0 {
            let parent = c.selectable_parent(control);
            c.control_deselect(control);
            if parent != 0 {
                c.control_deselect(parent);
            }
            c.set_control_under_mouse(0);
        }
    }
    if c.capturing()
        && let Some(p) = c.player_creature()
    {
        let at = c.position(p);
        c.capture_position(at);
    }
    // The party's character 0 (GetSWParty, GetCharacter(0)).
    let pc = c.party_character(0);
    if !c.controlled_character_dead() && c.player_control() {
        drive(c, pc, dt);
    }
    minigame(c, dt, force);
}

/// 2 and 3: the events.
fn events<C: ProcessHost + ?Sized>(c: &mut C, look: u32) {
    // local_38: "moved" bits, kept from one event to the next (a GUI event leaves it).
    let mut moved = 0u32;
    let class = c.app().input_class;
    let mut list = c.get_events(class);
    let mut count = list.len() as i32;
    if c.gui_mode() == 1 || c.app().input_class == 2 || c.app().input_class == 3 {
        let mut seen = false;
        let mut i = 0i32;
        while i < count {
            let e = list[i as usize];
            if e.value == 0 {
                i += 1;
                continue;
            }
            let p = c.process();
            if p.history_len < 10 {
                p.history[p.history_len as usize] = e.event;
                p.history_len += 1;
            } else {
                p.history.copy_within(1..10, 0);
                p.history[9] = e.event;
            }
            if matches!(e.event, 1 | 2 | 0xa | 0xb | 0x27..=0x2e | 0x35 | 0x36) {
                if seen {
                    crate::client_input::remove_event(&mut list, i as usize);
                    count -= 1;
                    // i - 1, then the loop's i + 1.
                    continue;
                }
                seen = true;
            }
            if matches!(e.event, 0x31 | 0x32) {
                let mut last = -1i32;
                for j in i + 1..count {
                    let f = list[j as usize];
                    if f.value != 0 && matches!(f.event, 0x2f | 0x30) {
                        last = j + 1;
                    }
                }
                if last != -1 {
                    if (last as usize) < list.len() {
                        crate::client_input::insert_event(&mut list, e, last as usize);
                    } else {
                        list.push(e);
                    }
                    crate::client_input::remove_event(&mut list, i as usize);
                }
            }
            i += 1;
        }
    }
    for i in 0..count {
        if c.capturing() {
            c.capture_event(i as u32);
        }
        let Some(&e) = list.get(i as usize) else { break };
        let (event, value) = (e.event, e.value);
        let gui_event = (0x27..=0x40).contains(&event)
            || (c.gui_mode() != 1 && ((0xb4..0xbc).contains(&event) || matches!(event, 0xce | 0xdf | 0xf3 | 0xf4) || (0xfe..0x107).contains(&event)));
        if !gui_event {
            moved = c.handle_event(event, value);
        } else {
            let mut done = false;
            if value != 0 && c.camera_mode() == 5 && c.gui_f4() == 0 {
                c.globals().reset_camera = 1;
                c.restore_camera();
                c.set_input_class(0, 1);
                done = true;
            }
            if !done && (c.gui_mode() == 1 || c.app().input_class == 2 || c.app().input_class == 3) {
                c.manager_event(event, value);
            }
        }
        let class = c.app().input_class;
        if c.mouse_in_window() && (look == 0 || class == 2) && class != 4 {
            moved = 0;
            let (x, y) = (c.app().mouse_x, c.app().mouse_y);
            c.manager_mouse_move(x, y);
        }
        if moved != 0 && c.manager_global() {
            c.reset_tooltip_timer();
        }
    }
}

/// The module camera present and mouse look off: the pick; else HandleMouseOver(INVALID).
fn pick<C: ProcessHost + ?Sized>(c: &mut C, look: u32) {
    if !(c.module() && c.module_camera() && look == 0) {
        if c.gui() && c.main_interface() {
            c.handle_mouse_over(INVALID, [0.0; 3], 0);
            c.set_sticky_target(INVALID);
        }
        return;
    }
    let control = c.control_under_mouse();
    let part = if control != 0 { c.target_menu_part(control) } else { 0 };
    if part != 0 {
        let target = c.app().target;
        if part == 1 {
            c.handle_mouse_over(target, [0.0; 3], 1);
        } else {
            c.handle_mouse_over(INVALID, [0.0; 3], 0);
        }
        let target = c.app().target;
        c.set_sticky_target(target);
        return;
    }
    let (mx, my, height) = c.manager_mouse();
    let ry = i32::from(height).wrapping_sub(my);
    c.empty_hit_ignore();
    let player = c.process().player_id;
    c.add_hit_ignore(player);
    let mut object = 0u32;
    let mut again = true;
    let mut point = [0.0f32; 3];
    while again {
        again = false;
        c.set_hit_ignore();
        let gob = c.camera_hit(mx, ry, &mut point);
        if gob == 0 {
            continue;
        }
        if c.vcall(gob, slot::GOB_OBJECT) == 0 {
            continue;
        }
        let kind = c.vcall(gob, slot::GOB_KIND);
        match kind {
            5 => {
                let o = c.vcall(gob, slot::GOB_OBJECT);
                object = c.vcall(o, slot::AS_OBJECT);
            }
            6 => {
                let o = c.vcall(gob, slot::GOB_OBJECT);
                object = c.vcall(o.wrapping_add(0x10), slot::AS_OBJECT);
            }
            7 => {
                let o = c.vcall(gob, slot::GOB_OBJECT);
                object = c.vcall(o, slot::AS_OBJECT);
                if object != 0 && c.vcall(object, slot::AS_TRIGGER) != 0 {
                    let t = c.vcall(object, slot::AS_TRIGGER);
                    if c.field(t, 0x108) != 0 {
                        let t = c.vcall(object, slot::AS_TRIGGER);
                        if c.current_animation(t) != 0x27a0 {
                            object = 0;
                        }
                    }
                }
            }
            9 => {
                let o = c.vcall(gob, slot::GOB_OBJECT);
                object = c.vcall(o, slot::AS_OBJECT);
                if object != 0 && c.vcall(object, slot::AS_PLACEABLE) != 0 {
                    let p = c.vcall(object, slot::AS_PLACEABLE);
                    let server = c.server_placeable(p);
                    if server == 0 {
                        object = 0;
                    } else if c.field(p, 0x12c) == 0 || c.field(server, 0x3f0) != 0 {
                        let row = c.field(p, 0x10c);
                        if c.ignore_static_hitcheck(row) != 0 {
                            again = true;
                            let id = c.field(p, 4);
                            c.add_hit_ignore(id);
                        }
                        object = 0;
                    }
                }
            }
            10 => {
                let o = c.vcall(gob, slot::GOB_OBJECT);
                object = c.vcall(o, slot::AS_OBJECT);
                if object != 0 && c.vcall(object, slot::AS_DOOR) != 0 {
                    let d = c.vcall(object, slot::AS_DOOR);
                    let drop = if c.field(d, 0x13c) == 0 {
                        let d = c.vcall(object, slot::AS_DOOR);
                        let a = c.current_animation(d);
                        a == 0x2742 || c.current_animation(d) == 0x2743
                    } else {
                        true
                    };
                    if drop {
                        object = 0;
                    }
                }
            }
            _ => {}
        }
        if object == 0 {
            continue;
        }
        if c.vcall(object, slot::AS_CREATURE) != 0 {
            let creature = c.vcall(object, slot::AS_CREATURE);
            let attacker = c.field(creature, 0x3f4);
            if attacker == INVALID {
                let keep = 'keep: {
                    if c.vcall(object, slot::AS_CREATURE) != 0 {
                        let cr = c.vcall(object, slot::AS_CREATURE);
                        if c.server_of(cr) != 0 {
                            let cr = c.vcall(object, slot::AS_CREATURE);
                            let server = c.server_of(cr);
                            if c.vcall(server, slot::DEAD) == 0 {
                                let cr = c.vcall(object, slot::AS_CREATURE);
                                let server = c.server_of(cr);
                                let down = if c.field(server, 0x11ac) == 0 { false } else { c.hit_points(server) < 1 };
                                if !down {
                                    break 'keep true;
                                }
                            }
                        }
                    }
                    false
                };
                if !keep {
                    let cr = c.vcall(object, slot::AS_CREATURE);
                    let id = c.field(cr, 4);
                    if c.is_corpse(id) {
                        object = 0;
                    }
                }
            } else {
                let cr = c.vcall(object, slot::AS_CREATURE);
                let id = c.field(cr, 0x3f4);
                let o = c.object_by_id(id);
                if o != 0 && c.vcall(o, slot::AS_OBJECT) != 0 {
                    object = c.vcall(o, slot::AS_OBJECT);
                }
            }
        }
        if object != 0 && c.vcall(object, slot::AS_ITEM) != 0 {
            let item = c.vcall(object, slot::AS_ITEM);
            let wielder = c.equipped_by(item);
            if wielder != 0 {
                object = c.vcall(wielder, slot::AS_OBJECT);
            }
        }
    }
    let player = c.player_creature();
    if object == 0 || player.is_none() {
        if c.module_minigame() == 0
            && let Some(pc) = c.player_creature()
        {
            sticky(c, pc, mx, my, point);
        } else {
            // : the ray's point.
            c.handle_mouse_over(INVALID, point, 0);
            c.set_sticky_target(INVALID);
        }
    } else {
        hovered_object(c, object, point);
    }
}

/// The sticky mouse: the passive list's objects in sight whose reticle point
/// is within their threshold of the mouse, nearest first, in range and on the camera's side.
fn sticky<C: ProcessHost + ?Sized>(c: &mut C, pc: u32, mx: i32, my: i32, point: [f32; 3]) {
    let mouse = [mx as f32, my as f32, 0.0f32];
    let mut best = f32::MAX;
    let mut found = 0u32;
    let mut i = 0usize;
    while i < c.process().passive.len() {
        let entry = c.process().passive[i];
        let o = c.game_object(entry.id);
        if o != 0 && c.vcall(o, slot::AS_OBJECT) != 0 {
            if c.process().passive[i].sight == 0xff {
                let target = c.vcall(o, slot::AS_OBJECT);
                let s = c.line_of_sight(target);
                c.process().passive[i].sight = s;
            }
            if c.process().passive[i].sight != 0 {
                let object = c.vcall(o, slot::AS_OBJECT);
                let r = c.reticle_point(object);
                let d = [fsub(r[0], mouse[0]), fsub(r[1], mouse[1]), fsub(r[2], mouse[2])];
                let distance = (f64::from(d[0]) * f64::from(d[0]) + f64::from(d[1]) * f64::from(d[1]) + f64::from(d[2]) * f64::from(d[2])) as f32;
                let camera = c.camera_position();
                let at = c.position(pc);
                let object = c.vcall(o, slot::AS_OBJECT);
                let there = c.position(object);
                // The three Vector::operator- (out = a - b) with each z zeroed after.
                let mut cam_player = sub(at, camera);
                cam_player[2] = 0.0;
                let mut cam_object = sub(there, camera);
                cam_object[2] = 0.0;
                let mut player_object = sub(there, at);
                player_object[2] = 0.0;
                let object = c.vcall(o, slot::AS_OBJECT);
                let range: f32 = if c.vcall(object, slot::IS_HOSTILE) == 0 { 10.0 } else { 30.0 };
                let far = ((f64::from(range) * f64::from(range)) as f32) < sum_squares(player_object);
                let side = 0.0 <= dot(cam_object, cam_player);
                let object = c.vcall(o, slot::AS_OBJECT);
                let threshold = c.sticky_threshold(object);
                if distance <= threshold && distance < best && side && !far {
                    found = c.vcall(o, slot::AS_OBJECT);
                    best = distance;
                }
            }
        }
        i += 1;
    }
    let target = c.app().target;
    let found_id = if found == 0 { INVALID } else { c.field(found, 4) };
    if found == 0 || found_id != target {
        if c.control_under_mouse() == 0 {
            c.set_sticky_target(found_id);
        } else {
            c.set_sticky_target(INVALID);
        }
    } else {
        let (count, held) = c.main_interface_7c();
        let held = if count > 0 { held } else { 0 };
        if held == 0 || c.control_under_mouse() != 0 {
            c.set_sticky_target(INVALID);
        } else {
            c.set_sticky_target(found_id);
        }
    }
    c.handle_mouse_over(found_id, point, 0);
}

/// The ray's object: in range and on the camera's side it is.
fn hovered_object<C: ProcessHost + ?Sized>(c: &mut C, object: u32, point: [f32; 3]) {
    let camera = c.camera_position();
    let at = match c.player_creature() {
        Some(p) => c.position(p),
        None => {
            let mut at = [0.0; 3];
            if c.party_character(0) != 0 {
                let p = c.party_character(0);
                at = c.position(p);
            }
            at
        }
    };
    let o = c.vcall(object, slot::AS_OBJECT);
    let there = c.position(o);
    let mut camera_player = sub(at, camera);
    camera_player[2] = 0.0;
    let mut camera_object = sub(there, camera);
    camera_object[2] = 0.0;
    let mut player_object = sub(there, at);
    player_object[2] = 0.0;
    let range: f32 = if c.vcall(object, slot::IS_HOSTILE) == 0 { 10.0 } else { 30.0 };
    let far = ((f64::from(range) * f64::from(range)) as f32) < sum_squares(player_object);
    let side = 0.0 <= dot(camera_object, camera_player);
    let id = c.field(object, 4);
    if !side || far {
        c.set_sticky_target(INVALID);
    } else if c.control_under_mouse() == 0 {
        c.set_sticky_target(id);
    } else {
        c.set_sticky_target(INVALID);
    }
    c.handle_mouse_over(id, point, 0);
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [fsub(a[0], b[0]), fsub(a[1], b[1]), fsub(a[2], b[2])]
}

fn sum_squares(v: [f32; 3]) -> f32 {
    let w = v.map(x87::load);
    x87::store(x87::add(x87::add(x87::mul(w[0], w[0]), x87::mul(w[1], w[1])), x87::mul(w[2], w[2])))
}

/// The dot product as the game's x87 sums it (z*z' + (y*y' + x*x'), stored as a float).
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (a, b) = (a.map(x87::load), b.map(x87::load));
    x87::store(x87::add(x87::mul(a[2], b[2]), x87::add(x87::mul(a[1], b[1]), x87::mul(a[0], b[0]))))
}

/// a - b as the game's x87 evaluates it (53-bit precision, then stored as a float).
fn fsub(a: f32, b: f32) -> f32 {
    x87::store(x87::sub(x87::load(a), x87::load(b)))
}

/// The x87 unit's results where a NaN comes in (Intel SDM vol. 1, table 4-7, "Rules for
/// generating QNaNs"): a NaN operand is the result, quieted; of two, the one with the larger
/// significand, the positive one when they are equal; an invalid operation on two numbers (0 x
/// inf, inf - inf) gives the real indefinite, the negative quiet NaN. `fld` / `fstp` keep a NaN's
/// sign and its significand's top bits. Plain Rust leaves a NaN's sign to the compiler (LLVM
/// turns `x * -1.0` into `-x` and `-a * c` into `a * -c`), so the steps an axis can bring a NaN
/// to go through these. With no NaN they are the plain operations at 53 bits (the game's control
/// word 0x027f).
pub mod x87 {
    const QUIET: u64 = 1 << 51;
    const FRACTION: u64 = (1 << 52) - 1;
    const INDEFINITE: u64 = 0xfff8_0000_0000_0000;

    fn quiet(v: f64) -> f64 {
        f64::from_bits(v.to_bits() | QUIET)
    }

    /// The NaN an operation on `a` and `b` gives when either is one.
    fn nan_of(a: f64, b: f64) -> Option<f64> {
        match (a.is_nan(), b.is_nan()) {
            (false, false) => None,
            (true, false) => Some(quiet(a)),
            (false, true) => Some(quiet(b)),
            (true, true) => {
                let (fa, fb) = (a.to_bits() & FRACTION | QUIET, b.to_bits() & FRACTION | QUIET);
                Some(quiet(if fa != fb {
                    if fa > fb { a } else { b }
                } else if a.is_sign_negative() {
                    b
                } else {
                    a
                }))
            }
        }
    }

    fn result(r: f64) -> f64 {
        if r.is_nan() { f64::from_bits(INDEFINITE) } else { r }
    }

    /// `fld dword`.
    pub fn load(v: f32) -> f64 {
        if v.is_nan() {
            let b = v.to_bits();
            f64::from_bits(u64::from(b >> 31) << 63 | 0x7ff8_0000_0000_0000 | u64::from(b & 0x007f_ffff) << 29)
        } else {
            f64::from(v)
        }
    }

    /// `fstp dword`.
    pub fn store(v: f64) -> f32 {
        if v.is_nan() {
            let b = v.to_bits();
            f32::from_bits(((b >> 63) as u32) << 31 | 0x7fc0_0000 | ((b >> 29) as u32 & 0x007f_ffff))
        } else {
            v as f32
        }
    }

    /// `fchs`: the sign flipped, a NaN's too.
    pub fn neg(v: f64) -> f64 {
        f64::from_bits(v.to_bits() ^ (1 << 63))
    }

    pub fn add(a: f64, b: f64) -> f64 {
        nan_of(a, b).unwrap_or_else(|| result(a + b))
    }

    pub fn sub(a: f64, b: f64) -> f64 {
        nan_of(a, b).unwrap_or_else(|| result(a - b))
    }

    pub fn mul(a: f64, b: f64) -> f64 {
        nan_of(a, b).unwrap_or_else(|| result(a * b))
    }

    pub fn div(a: f64, b: f64) -> f64 {
        nan_of(a, b).unwrap_or_else(|| result(a / b))
    }
}

fn drive<C: ProcessHost + ?Sized>(c: &mut C, pc: u32, dt: f32) {
    let (mut x, mut y);
    if c.control_c() == 0 || c.app().input_class != 0 || c.process().f288 != 0 || c.camera_mode() == 7 {
        if c.camera_mode() == 7 {
            x = c.poll(7, 0);
            y = c.poll(8, 0);
            if x == 0.0 && y == 0.0 {
                y = c.poll(0x119, 0);
                x = c.poll(0x118, 0);
            }
            if c.gui_holds_drive() {
                x = 0.0;
                y = 0.0;
            }
            let a = c.poll(0xc, 0);
            let b = c.poll(0xd, 0);
            let behaviour = c.camera_behaviour(-1);
            if behaviour != 0 && c.behaviour_kind(behaviour) == 0x1071 {
                // Each `fld; [fchs;] fmul qword; fstp dword` (the last `fmul dword` first).
                use x87::{load, mul, neg, store};
                let targets = [
                    store(mul(neg(load(b)), 60.0)),
                    store(mul(neg(load(a)), 30.0)),
                    store(mul(load(x), 10.0)),
                    store(mul(load(y), 10.0)),
                    store(mul(mul(neg(load(x)), load(b)), 90.0)),
                ];
                c.set_pad_camera(behaviour, targets);
            }
        }
        if c.camera_mode() == 5 {
            x = c.poll(7, 0);
            y = c.poll(8, 0);
            if x == 0.0 && y == 0.0 {
                y = c.poll(0x119, 4);
                x = c.poll(0x118, 4);
            }
            if x != 0.0 || y != 0.0 {
                c.accel_tilt_camera(x);
            }
        }
        c.control_x(0.0);
        c.control_y(0.0);
        return;
    }
    x = c.poll(7, 0);
    y = c.poll(8, 0);
    let _z = c.poll(0xd, 0);
    if x == 0.0 && y == 0.0 {
        y = clamped(c, 0x119, 0);
        x = clamped(c, 0x118, 0);
    }
    if c.gui_holds_drive() {
        x = 0.0;
        y = 0.0;
    }
    let mut look = c.globals().mouse_look;
    if c.options_game() >> 1 & 1 != 0 {
        look = u32::from(look == 0);
    }
    let (tx, ty) = c.mouse_travel();
    let tilt_up = c.globals().tilt_up;
    let free = c.aiming() || (look != 0 && c.globals().left_held == 0 && (0.05 < ty || ty < -0.05 || 0.0 < tilt_up) && (tx < 0.05 || -0.05 < tx));
    if free {
        let b = c.camera_behaviour(0x106a);
        if b != 0 {
            let up = c.camera_style("FL_LOOKUP");
            c.globals().tilt_up = up;
            let down = c.camera_style("FL_LOOKDOWN");
            c.globals().tilt_down = down;
            let f190 = c.behaviour_190(b);
            c.set_behaviour_194(b, f190);
            c.set_behaviour_190(b, 300.0);
        }
    } else {
        let up = c.camera_style("TILTUP");
        let down = c.camera_style("TILTDOWN");
        let speed = c.camera_style("TILTSPEED");
        let b = c.camera_behaviour(0x106a);
        let t = c.globals().tilt_up;
        if up < t {
            let mut t = fsub(t, 3.0);
            if up > t {
                t = up;
            }
            c.globals().tilt_up = t;
        } else if b != 0 {
            let f194 = c.behaviour_194(b);
            c.set_behaviour_190(b, f194);
        }
        let t = c.globals().tilt_down;
        if down < t {
            let mut t = fsub(t, 3.0);
            if down > t {
                t = down;
            }
            c.globals().tilt_down = t;
        } else if b != 0 {
            c.set_behaviour_190(b, speed);
        }
    }
    if look != 0 && c.globals().left_held != 0 && x <= 0.0 {
        let b = c.camera_behaviour(0x106a);
        // `fcomp 0.0; test ah, 0x41; jne`: the subtraction only above 0.
        let t = c.globals().tilt_up;
        if t > 0.0 {
            let mut t = fsub(t, 3.0);
            if t < 0.0 {
                t = 0.0;
            }
            c.globals().tilt_up = t;
        } else if b != 0 {
            let f194 = c.behaviour_194(b);
            c.set_behaviour_190(b, f194);
        }
        let t = c.globals().tilt_down;
        if t > 0.0 {
            let mut t = fsub(t, 3.0);
            if t < 0.0 {
                t = 0.0;
            }
            c.globals().tilt_down = t;
        } else if b != 0 {
            let f194 = c.behaviour_194(b);
            c.set_behaviour_190(b, f194);
        }
        x = -1.0;
    }
    let walk = c.poll(0x10c, 0);
    c.control_walk(u32::from(walk != 0.0));
    if pc != 0 && c.drive_animation_blocked(pc) == 1 {
        if c.field(pc, 0x458) & 1 != 0 && c.options_game() >> 5 & 1 == 0 {
            x = 0.0;
            y = 0.0;
        }
        let p = c.process();
        if x == 0.0 && y == 0.0 {
            p.drive_wait = -1.0;
        } else if p.drive_wait <= 0.0 {
            p.drive_wait = 0.3;
        }
        if 0.0 < c.process().drive_wait {
            let w = fsub(c.process().drive_wait, dt);
            c.process().drive_wait = w;
            let server = c.server_of(pc);
            let flag = if server != 0 { c.field(server, 0xec) } else { 1 };
            let w = c.process().drive_wait;
            if w > 0.0 || w.is_nan() {
                x = 0.0;
                y = 0.0;
            } else if flag != 0 {
                // `fcomp 0.25; test ah, 0x41; jne`: only above 0.25 (not NaN) interrupts.
                let speed = c.control_speed();
                if speed <= 0.25 || speed.is_nan() {
                    c.process().drive_wait = 0.1;
                } else {
                    c.interrupt_actions(pc);
                    let b = c.camera_behaviour(0x106a);
                    if b != 0 {
                        c.clear_combat_camera(b);
                    }
                    c.creature_input_step(pc);
                }
            }
        }
    }
    if pc != 0 {
        let id = c.field(pc, 4);
        let index = c.party_index(id);
        if index >= 0 && c.field(pc, 0x458) & 1 != 0 {
            // `fcomp 0.25; test ah, 5; jp`: below 0.25 (ordered) or else (NaN too).
            if c.control_speed() < 0.25 {
                if c.member_message(index) == 0xa5ec {
                    c.set_combat_message(index, 0x1b2c7);
                }
            } else {
                c.set_combat_message(index, 0xa5ec);
            }
        }
    }
    // at most 0 (`test ah, 0x41; jp`: NaN fails), then the speed at least
    // 0.25 (`test ah, 1; jne`: NaN fails).
    let (combat, delay, target) = (c.app().combat_mode, c.process().auto_pause_delay, c.app().target);
    let drop = combat == 0 && delay <= 0.0 && target != INVALID && 0.25 <= c.control_speed();
    if !drop {
        c.process().drive_timer = 0.0;
    } else {
        let t = x87::store(x87::add(x87::load(c.process().drive_timer), x87::load(dt)));
        c.process().drive_timer = t;
        if 0.5 <= t {
            c.process().drive_timer = 0.0;
            c.app().target = INVALID;
        }
    }
    c.control_x(x);
    c.control_y(y);
}

/// The last step: with no player creature, the minigame's controls (not while 107PER's
/// conversation forces the events); else the control's frame and the
/// minigame's.
fn minigame<C: ProcessHost + ?Sized>(c: &mut C, dt: f32, force: bool) {
    if c.player_creature().is_some() {
        c.control_frame(dt);
        if let Some(m) = minigame_object(c) {
            c.minigame_650(m, dt);
        }
        return;
    }
    let Some(m) = minigame_object(c) else { return };
    if force {
        return;
    }
    let reversed = |c: &C| c.options_game() >> 3 & 1 != 0;
    match c.minigame_kind(m) {
        1 => {
            // The swoop: the mouse's x plus the mouse
            // axis, else the pad's; gets the same value.
            let (rx, _ry) = c.mouse_relative();
            let divisor = c.mouse_divisor();
            let first = c.poll(0x17, 1);
            let v = x87::store(x87::add(x87::div(x87::load(first), x87::load(divisor)), x87::load(rx)));
            let mut axis = clamp_unit(v);
            if axis == 0.0 {
                axis = clamped_sum(c, 0x11e, 0x11b);
            }
            c.minigame_axes(m, [axis, 0.0, 0.0], dt);
            c.minigame_520(m, axis, 0.0, dt);
            recentre(c);
        }
        2 => {
            let (rx, mut ry) = c.mouse_relative();
            if reversed(c) {
                // `fmul qword -1.0`: a NaN keeps its sign (no `fchs` here).
                ry = x87::store(x87::mul(x87::load(ry), -1.0));
            }
            c.minigame_4e0(m, rx, ry, dt);
            let a = clamped_sum(c, 0x11e, 0x11b);
            let mut b = clamped_sum(c, 0x11d, 0x11a);
            if reversed(c) {
                b = -b;
            }
            c.minigame_axes(m, [a, 0.0, b], dt);
            let divisor = c.mouse_divisor();
            let mx = x87::store(x87::div(x87::load(c.poll(0x17, 1)), x87::load(divisor)));
            let my = x87::store(x87::div(x87::neg(x87::load(c.poll(0x18, 1))), x87::load(divisor)));
            let mx = clamp_unit(mx);
            let mut my = clamp_unit(my);
            if reversed(c) {
                my = -my;
            }
            c.minigame_520(m, mx, my, dt);
            recentre(c);
        }
        _ => {}
    }
    c.minigame_650(m, dt);
}

/// Outside the combat pause and with an input class, the mouse back to the GUI manager's middle.
fn recentre<C: ProcessHost + ?Sized>(c: &mut C) {
    if !c.paused_by_combat() && c.input_class_now() != 0 {
        let (w, h) = c.manager_size();
        c.set_mouse_pos(i32::from(w) / 2, i32::from(h) / 2, 1);
    }
}

fn minigame_object<C: ProcessHost + ?Sized>(c: &mut C) -> Option<u32> {
    if !c.module() || !c.area() {
        return None;
    }
    let m = c.module_minigame();
    (m != 0).then_some(m)
}

#[cfg(test)]
#[path = "process_input_tests.rs"]
mod tests;
