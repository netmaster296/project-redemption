//! The GUI's 3D scene views standalone (CSWGui3DSceneView over a CSWGuiScene, "The 3D views
//! inside the screens"): the main menu's model, the class selection's six characters, the main panel's and the
//! level up's record view, the portrait screen's head, the character sheet's and the party selection's member
//! the upgrade screen's item and the galaxy map's star field and planet.

use glam::Vec3;
use tsl_gui::mem::MemWorld;
use tsl_render::appearance::Appearance;
use tsl_render::area::{Area, Lighting, ObjectKind, Placed};
use tsl_render::camera::Camera;
use tsl_render::gpu::{FogMode, Gpu, Options};
use tsl_render::resources::Resources;
use tsl_render::scene::Scene;

use crate::gui::ResHost;

/// The room every view is built in.
const ROOM: &str = "gui3d_room";

/// The field of view every view's camera gets: the float at (Setup3DScene, Update3DView, the main
/// menu's, the galaxy map's and DisplayPlanet's camera dispatch table ).
pub const FOV_BITS: u32 = 0x41b5_ced9;
pub const CAMERA_NEAR: f32 = 0.1;
pub const CAMERA_FAR: f32 = 10000.0;
/// : an alignment that replaces the creature's in Setup3DScene unless -1 (it is -1 in the image and
/// nothing writes it).
pub const NO_ALIGNMENT_OVERRIDE: i32 = -1;

/// The field of view as the engine stores it.
pub fn fov() -> f32 {
    f32::from_bits(FOV_BITS)
}

// CSWCCreature::Setup3DScene.

/// What Setup3DScene asks of the scene's model 0 (the lights model, a Gob).
pub trait LightsModel {
    /// Gob::virtual method answers a length other than -1.0: a channel of that name plays
    /// or the model (or its second model) has the animation.
    fn has_animation(&self, name: &str) -> bool;
    fn has_part(&self, name: &str) -> bool;
}

/// Setup3DScene's calls, in its order (and the portrait screen's, which are of the same kinds: [`portrait_calls`]).
#[derive(Clone, Debug, PartialEq)]
pub enum Setup {
    /// PlayAnimation(name, 1.0, 2, 0.0) on the creature's body part (GetProperty0x68's dispatch table +8
    /// with 0xff), when param_5 is set and the part exists.
    Body(String),
    /// The same on the head part (0xfe).
    Head(String),
    /// PlayAnimation(name, 1.0, 2, 0.0) on the lights model.
    Lights(String),
    /// The camera attached to the lights model's part of this name with kind 1 (CAurBehaviorAttachTranslate).
    Attach(String),
    /// The camera's field of view.
    Fov(f32),
    Offset(f32),
    Turned(f32),
}

pub fn portrait_calls(female: bool, head_height: f32) -> Vec<Setup> {
    vec![
        Setup::Lights("default".into()),
        Setup::Attach(portrait_hook(female).into()),
        Setup::Fov(fov()),
        Setup::Body("pause1".into()),
        Setup::Head("pause1".into()),
        Setup::Turned(head_height),
    ]
}

/// The portrait screen's camera hook: Format("camerahook%c", (-(gender!= 0) & 0xf9) + 0x6d) on the creature's
/// gender byte: 'm' (0x6d) for gender 0, 'f' (0x6d + 0xf9 = 0x66 in a byte) for any other.
pub fn portrait_hook(female: bool) -> &'static str {
    if female { "camerahookf" } else { "camerahookm" }
}

/// The pose by the alignment (both of Setup3DScene's threshold chains: `< 0x28`, `< 0x3c`).
pub fn pose_of(alignment: i32) -> &'static str {
    if alignment < 0x28 {
        "evil"
    } else if alignment < 0x3c {
        "neutral"
    } else {
        "good"
    }
}

/// The lights model's animation by the alignment: "evil" at 0, "good" at 100, else Format("align%d", alignment / 5
/// + 1) with the division truncating (idiv).
pub fn lights_animation(alignment: i32) -> String {
    match alignment {
        0 => "evil".into(),
        100 => "good".into(),
        a => format!("align{}", a / 5 + 1),
    }
}

/// The three droids whose body plays "pause1": CExoString::operator== against "t3m4", "hk47" and
/// "3cfd": case-sensitive, as the saves hold the tags.
pub fn droid(tag: &[u8]) -> bool {
    tag == b"t3m4" || tag == b"hk47" || tag == b"3cfd"
}

/// The camera's node by the server creature's tag, before the lights model is asked for it.
pub fn camera_hook(server_tag: Option<&[u8]>) -> &'static str {
    match server_tag {
        None => "camerahook",
        Some(b"t3m4" | b"3cfd") => "camerahookt",
        Some(b"hk47") => "camerahookh",
        Some(b"zaalbar") => "camerahookz",
        Some(_) => "camerahook",
    }
}

pub fn setup_3d_scene(good_evil: i16, alignment_override: i32, server_tag: Option<&[u8]>, play_body: bool, lights: Option<&dyn LightsModel>, head_height: f32) -> Vec<Setup> {
    let mut alignment = i32::from(good_evil);
    if alignment_override != NO_ALIGNMENT_OVERRIDE {
        alignment = alignment_override;
    }
    let mut lights_name = lights_animation(alignment);
    let pose = if server_tag.is_some_and(droid) { "pause1" } else { pose_of(alignment) };
    let mut out = Vec::new();
    if play_body {
        out.push(Setup::Body(pose.into()));
        out.push(Setup::Head(pose.into()));
    }
    let Some(l) = lights else { return out };
    if l.has_animation(&lights_name) {
        out.push(Setup::Lights(lights_name));
    } else if pose.eq_ignore_ascii_case("pause1") {
        // CompareNoCase answers true: the lights model gets the threshold pose ( overwritten).
        lights_name = pose_of(alignment).into();
        out.push(Setup::Lights(lights_name));
    } else {
        // The body's pose, the same threshold string.
        out.push(Setup::Lights(pose.into()));
    }
    let mut hook = camera_hook(server_tag);
    if !l.has_part(hook) {
        hook = "camerahook";
    }
    out.push(Setup::Attach(hook.into()));
    out.push(Setup::Fov(fov()));
    if l.has_part(hook) {
        out.push(Setup::Offset(head_height));
    }
    out
}

/// The Handmaiden's appearance the party selection's OnEnter swaps before it dresses its creature:
/// 0x27e (Party_NPC_Handmaiden_Head) becomes 0x1c6 (Party_NPC_Handmaiden).
pub fn party_view_appearance(appearance: u16) -> u16 {
    if appearance == 0x27e { 0x1c6 } else { appearance }
}

/// Who a member's view is made for, and so how its creature is dressed and posed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Member {
    /// CSWGuiPartySelection::OnEnter: the view creature's appearance block with the server's
    /// appearance (0x27e -> 0x1c6) and gender, an armour worn of BodyVariation 2 and TextureVar 1, no head item
    /// GoodEvil clamped to 0..100; Setup3DScene(view, 0, server, 1).
    Party,
    /// The character sheet's (LBL_3DCHAR) and the level up's main panel ( reuses the sheet's
    /// view creature): the member's own block with the head item OBJECT_INVALID, SetAppearanceAlignment
    /// at the origin facing (1, 0, 0); Setup3DScene(view, member, 0, 1).
    Sheet,
}

// ------------------------------------------------------------------------------------------------
// The views as the screens build them.

/// Where a view's camera is.
#[derive(Clone, Debug)]
pub enum Place {
    /// On a node of the lights model (its position and its orientation: local -Z forward), moved by the attach
    /// behaviour's translation when Setup3DScene set one.
    Hook(String),
}

/// A creature view: its lights model and that model's animation, the camera and its field of view (vertical
/// degrees), and which way the creature faces.
#[derive(Clone, Debug)]
pub struct View {
    pub lights: &'static str,
    pub animation: Option<String>,
    pub place: Place,
    pub fov: f32,
    /// The creature's facing (a direction in the XY plane).
    pub facing: [f32; 2],
    pub portrait: bool,
    /// The animation the creature's body (and head) play when Setup3DScene does not pose it. None: the idle
    /// ("pause1").
    pub body: Option<String>,
    /// The server creature's tag and the alignment Setup3DScene reads (None: no Setup3DScene).
    pub setup: Option<(Option<Vec<u8>>, i16, bool)>,
}

/// The class selection's: cgbody_light, the camera on its "camerahook" with the field of view 22.726
pub fn class_selection() -> View {
    View { lights: "cgbody_light", animation: None, place: Place::Hook("camerahook".into()), fov: fov(), facing: [0.0, -1.0], portrait: false, body: None, setup: None }
}

/// The new game's main panel: charrec_light and Setup3DScene(view, 0, 0, 0) on the chargen creature
/// (no server creature: "camerahook"; the body's pose not played), the camera on the hook raised by the head
/// height, the field of view 22.726. camera (2.5 m out) is overwritten by the hook each frame.
pub fn record(good_evil: i16) -> View {
    View {
        lights: "charrec_light",
        animation: None,
        place: Place::Hook("camerahook".into()),
        fov: fov(),
        facing: [1.0, 0.0],
        portrait: false,
        body: None,
        setup: Some((None, good_evil, false)),
    }
}

pub fn head(female: bool) -> View {
    View {
        lights: "cghead_light",
        animation: Some("default".into()),
        place: Place::Hook(portrait_hook(female).into()),
        fov: fov(),
        facing: [1.0, 0.0],
        portrait: true,
        body: Some("pause1".into()),
        setup: None,
    }
}

/// A party member's view (the party selection's LBL_3D, the character sheet's LBL_3DCHAR, the level up's
/// MODEL_LBL): charrec_light, Setup3DScene with the body posed and the member's tag. The creature stands at the
/// origin facing +X.
pub fn member(creature: &tsl_world::Creature, kind: Member) -> View {
    let good_evil = creature.stats.good_evil as i16;
    let good_evil = if kind == Member::Party { good_evil.clamp(0, 100) } else { good_evil };
    View {
        lights: "charrec_light",
        animation: None,
        place: Place::Hook("camerahook".into()),
        fov: fov(),
        facing: [1.0, 0.0],
        portrait: false,
        body: None,
        setup: Some((Some(creature.object.tag.clone()), good_evil, true)),
    }
}

/// The lights model of a built scene as Setup3DScene asks it.
struct SceneLights<'a> {
    scene: &'a Scene,
    at: usize,
}

impl LightsModel for SceneLights<'_> {
    fn has_animation(&self, name: &str) -> bool {
        tsl_render::anim::find_animation(&self.scene.instances[self.at].chain, name).is_some()
    }
    fn has_part(&self, name: &str) -> bool {
        self.scene.instances[self.at].model.nodes.iter().any(|n| n.name.eq_ignore_ascii_case(name))
    }
}

/// CSWCCreatureAppearance::GetHeadHeightOffset of the body instance: its CAMERAHOOK part's local z
/// else GetHeight
/// 0 without a body.
fn head_height_offset(res: &mut Resources, scene: &Scene, body: Option<usize>, appearance: u16) -> f32 {
    let Some(b) = body else { return 0.0 };
    let inst = &scene.instances[b];
    let find = |name: &str| inst.model.nodes.iter().position(|n| n.name.eq_ignore_ascii_case(name));
    if let Some(n) = find("camerahook") {
        return inst.rest.local[n].0.z;
    }
    let z = find("head_g").and_then(|n| inst.rest_model.get(n)).map_or(0.0, |m| m.w_axis.z);
    if z <= 0.0 {
        return res.table("appearance").and_then(|t| t.get(appearance as usize, "height").and_then(|v| v.trim().parse::<f32>().ok())).unwrap_or(0.5);
    }
    z
}

// Live views: a scene kept from frame to frame.

/// How a live view's camera is placed each frame.
#[derive(Clone, Copy, Debug)]
pub enum Rig {
    /// Attached to `node` of `instance`: the node's world position plus `offset`, the node's
    /// orientation (-Z forward). `turned`: CAurBehaviorAttachTranslate's is 0 and Control turns the
    /// offset by the node's orientation first (the portrait screen's); else it is added as it is ( = 1:
    /// Setup3DScene's; zero for the plain attach).
    Hook { instance: usize, node: usize, offset: Vec3, turned: bool },
    /// Placed: at `eye` looking at `at` (a scene without the hook).
    Fixed { eye: Vec3, at: Vec3 },
}

/// One 3D scene view drawn every frame: its scene, its camera and the picture it fills its label with.
pub struct Live {
    /// The panel the label is on (the view is drawn only while the panel is) and the label.
    pub panel: u32,
    pub label: u32,
    /// The picture's name (the label's fill: a CResRef, at most 16 characters).
    pub name: String,
    pub size: (u32, u32),
    pub scene: Scene,
    pub rig: Rig,
    pub fov: f32,
    /// What it shows (the log).
    pub what: String,
    /// The frames it was drawn.
    pub drawn: u64,
    serial: u64,
}

impl Live {
    /// The camera for the scene as it stands.
    pub fn camera(&self) -> Camera {
        rig_camera(&self.scene, self.rig, self.fov)
    }

    /// The scene animated by `dt` seconds.
    pub fn step(&mut self, dt: f32) {
        let t = self.scene.time + dt;
        self.scene.update(t);
    }
}

pub fn rig_camera(scene: &Scene, rig: Rig, fov: f32) -> Camera {
    let mut camera = match rig {
        Rig::Hook { instance, node, offset, turned } => match scene.instances.get(instance).and_then(|i| i.world.get(node)) {
            Some(m) => {
                let (_, rot, at) = m.to_scale_rotation_translation();
                let eye = at + if turned { rot * offset } else { offset };
                let mut c = Camera::looking_at(eye, eye + rot * Vec3::NEG_Z);
                c.rotation = Some(hook_orientation(m));
                c
            }
            None => Camera::looking_at(Vec3::new(0.0, -4.0, 1.0), Vec3::new(0.0, 0.0, 1.0)),
        },
        Rig::Fixed { eye, at } => Camera::looking_at(eye, at),
    };
    camera.fov = fov;
    camera.near = CAMERA_NEAR;
    camera.far = CAMERA_FAR;
    camera
}

/// A hook node's world orientation as the camera Gob keeps it (w, x, y, z): the rotation of the node's world matrix in
/// tsl-render's scene (its scale taken out).
pub fn hook_orientation(world: &glam::Mat4) -> [f32; 4] {
    let (_, q, _) = world.to_scale_rotation_translation();
    [q.w, q.x, q.y, q.z]
}

/// How far a camera on a hook is turned about its own forward axis from the camera yaw and pitch alone would make
/// (whose up is the world's +Z as near as the forward allows), in degrees, signed about the forward direction.
pub fn hook_roll(camera: &Camera) -> f32 {
    let forward = camera.forward();
    let right = forward.cross(Vec3::Z).normalize_or(Vec3::X);
    let level = right.cross(forward);
    let up = camera.orientation() * Vec3::Y;
    level.cross(up).dot(forward).atan2(level.dot(up)).to_degrees()
}

/// The prefix of a live view's picture name (`live:` and the label's address): a ':' keeps it out of the install's
/// lookups, and the GUI renderer draws such a picture at full colour (gui.rs `tessellate`: the view is not the label's
/// border, see [`is_view_picture`]).
pub const VIEW_PICTURE: &str = "live:";

/// Whether a texture name is a live view's picture: CSWGui3DSceneView::Draw calls only the scene's draw
/// (CSWGuiScene::Draw : opens the viewport with the clear colour (-1, -1, -1), which draws no
/// quad, and alpha 1.0, then the camera's draw), so neither the label's border colour nor the panel's alpha touches it.
pub fn is_view_picture(name: &str) -> bool {
    name.len() > VIEW_PICTURE.len() && name.get(..VIEW_PICTURE.len()).is_some_and(|p| p.eq_ignore_ascii_case(VIEW_PICTURE))
}

/// The colour and alpha the GUI renderer draws an image with (gui.rs `tessellate`): the draw's own (a border's colour
/// and the control's alpha), except for a live view's picture, which is drawn as the scene made it (white, opaque):
/// the label's border is not the game's view (the party selection's LBL_3D has COLOR (0.102, 0.698, 0.549), which turned
/// the whole view teal-green and cut its red to a tenth).
pub fn picture_colour(name: &str, color: [f32; 3], alpha: f32) -> [f32; 4] {
    if is_view_picture(name) { [1.0; 4] } else { [color[0], color[1], color[2], alpha] }
}

/// The most views kept (the class selection's six, the record and head views, the main menu's, the character
/// sheet's, two party selections', the galaxy map's two, the upgrade item and a level up's come to 15).
pub const MAX_VIEWS: usize = 24;

/// The live views of a GUI world (gui.rs `ResHost::live`) and the offscreen renderer they share.
#[derive(Default)]
pub struct LiveViews {
    gpu: Option<Views>,
    /// The view whose scene the GPU holds.
    loaded: Option<u64>,
    next: u64,
    /// No GPU (or TSL_CHARGEN_VIEWS=0): no views.
    pub off: bool,
    pub list: Vec<Live>,
    /// Frames [`frame`] ran.
    pub frames: u64,
    /// Optional Force Sight Echo Map compositor bound to `3D_PlanetDisplay`.
    pub galaxy_echo: Option<crate::echo_map::EchoMapOverlay>,
}

impl LiveViews {
    /// Kicks off asynchronous background GPU device/pipeline pre-warming so opening the Galaxy
    /// Map or Character Sheet never stalls the main UI thread compiling WGSL pipelines.
    pub fn warm_up(&mut self) {
        if self.off || std::env::var("TSL_CHARGEN_VIEWS").is_ok_and(|v| v == "0") {
            return;
        }
        self.gpu.get_or_insert_with(Views::new).start_warmup();
    }

    fn render(&mut self, i: usize) -> Result<Vec<u8>, String> {
        let views = self.gpu.get_or_insert_with(Views::new);
        let v = &mut self.list[i];
        let camera = v.camera();
        v.scene.camera_at = Some(camera.position);
        let fresh = self.loaded != Some(v.serial);
        let mut rgba = views.render_keyed(Some(v.serial), &v.scene, &camera, v.size, fresh)?;
        if let Some(echo) = self.galaxy_echo.as_ref()
            && echo.label == v.label
        {
            echo.composite(&mut rgba, v.size.0, v.size.1, v.scene.time);
        }
        self.loaded = Some(v.serial);
        v.drawn += 1;
        Ok(rgba)
    }
}

/// The views are left out: TSL_CHARGEN_VIEWS=0, or a renderer that could not be made.
fn views_off(w: &MemWorld<ResHost>) -> bool {
    w.host.live.off || std::env::var("TSL_CHARGEN_VIEWS").is_ok_and(|v| v == "0")
}

/// Registers the view of `label` (replacing the label's last one), draws its first frame and returns the picture's
/// name for the caller to set as the label's fill. None when the views are off or the label is empty.
fn register(w: &mut MemWorld<ResHost>, panel: u32, label: u32, what: String, build: impl FnOnce(&mut Resources, (u32, u32)) -> Result<(Scene, Rig, f32), String>) -> Option<String> {
    use tsl_gui::obj::control;
    use tsl_gui::world::Mem as _;
    if views_off(w) {
        return None;
    }
    let e = w.rext(label + control::EXTENT).ok()?;
    if e.width <= 0 || e.height <= 0 {
        return None;
    }
    let size = (e.width as u32, e.height as u32);
    let (scene, rig, fov) = match build(&mut w.host.res, size) {
        Ok(b) => b,
        Err(err) => {
            eprintln!("view: {what}: {err}");
            return None;
        }
    };
    let name = format!("{VIEW_PICTURE}{label:08x}");
    let mut live = std::mem::take(&mut w.host.live);
    live.list.retain(|v| v.label != label);
    // Screens made again (a level up's panels each time) leave their old views behind: the oldest go past
    // MAX_VIEWS (more than any set of screens shows at once).
    while live.list.len() >= MAX_VIEWS {
        live.list.remove(0);
    }
    live.next += 1;
    let serial = live.next;
    live.list.push(Live { panel, label, name: name.clone(), size, scene, rig, fov, what: what.clone(), drawn: 0, serial });
    let i = live.list.len() - 1;
    let out = match live.render(i) {
        Ok(rgba) => {
            w.host.set_picture(&name, size.0, size.1, &rgba);
            if std::env::var_os("TSL_VIEW_DEBUG").is_some() {
                let lit = rgba.chunks(4).filter(|p| p[0] as u32 + p[1] as u32 + p[2] as u32 > 12).count();
                let c = live.list[i].camera();
                eprintln!("view {what}: eye {:?} yaw {} pitch {} roll {} fov {}: {lit} of {} pixels lit, {} instances", c.position, c.yaw, c.pitch, if c.rotation.is_some() { hook_roll(&c) } else { 0.0 }, c.fov, rgba.len() / 4, live.list[i].scene.instances.len());
                for line in light_lines(&live.list[i].scene) {
                    eprintln!("view {what}: lights: {line}");
                }
            }
            Some(name)
        }
        Err(err) => {
            eprintln!("view: the 3D views are off ({err})");
            live.off = true;
            live.list.clear();
            None
        }
    };
    w.host.live = live;
    out
}

/// CSWGui3DSceneView::Draw for every live view whose panel is in `drawn` and whose label is visible
/// (CSWGuiPanel::Draw draws only those): CSWGuiScene::Draw animates its scene by `dt` and draws it from
/// the camera; the picture is set again under the same name.
pub fn frame(w: &mut MemWorld<ResHost>, drawn: &[u32], dt: f32) {
    use tsl_gui::obj::control;
    use tsl_gui::world::Mem as _;
    if w.host.live.list.is_empty() {
        return;
    }
    let mut live = std::mem::take(&mut w.host.live);
    for i in 0..live.list.len() {
        let (panel, label) = (live.list[i].panel, live.list[i].label);
        if !drawn.contains(&panel) || w.r32(label + control::FLAGS).map_or(true, |f| f & control::VISIBLE == 0) {
            continue;
        }
        live.list[i].step(dt);
        match live.render(i) {
            Ok(rgba) => {
                let v = &live.list[i];
                if std::env::var_os("TSL_VIEW_DEBUG").is_some() && v.drawn % 30 == 1 {
                    eprintln!("view {}: frame {} at {:.2} s, eye {:?}", v.what, v.drawn, v.scene.time, v.camera().position);
                }
                w.host.set_picture(&v.name, v.size.0, v.size.1, &rgba);
            }
            Err(err) => {
                eprintln!("view: the 3D views are off ({err})");
                live.off = true;
                live.list.clear();
                break;
            }
        }
    }
    live.frames += 1;
    w.host.live = live;
}

/// The view of `label` run `seconds` at once (frames of 1/30 s, as the headless drive's `wait` makes them) and
/// drawn again: a screenshot of a scene further on without waiting (TSL_GALAXY_AT).
pub fn advance(w: &mut MemWorld<ResHost>, label: u32, seconds: f32) {
    let mut live = std::mem::take(&mut w.host.live);
    if let Some(i) = live.list.iter().position(|v| v.label == label) {
        for _ in 0..(seconds * 30.0).round() as u32 {
            live.list[i].step(1.0 / 30.0);
        }
        if let Ok(rgba) = live.render(i) {
            let v = &live.list[i];
            w.host.set_picture(&v.name, v.size.0, v.size.1, &rgba);
        }
    }
    w.host.live = live;
}

/// Installs or clears the Force Sight Echo Map compositor on `3D_PlanetDisplay` and refreshes its
/// live texture immediately so frame-0 renders and instant planet changes display the overlay.
pub fn set_galaxy_echo(w: &mut MemWorld<ResHost>, overlay: Option<crate::echo_map::EchoMapOverlay>) {
    let mut live = std::mem::take(&mut w.host.live);
    let target = overlay.as_ref().map(|o| o.label).or_else(|| live.galaxy_echo.as_ref().map(|o| o.label));
    live.galaxy_echo = overlay;
    if let Some(label) = target
        && !live.off
        && let Some(i) = live.list.iter().position(|v| v.label == label)
        && let Ok(rgba) = live.render(i)
    {
        let v = &live.list[i];
        w.host.set_picture(&v.name, v.size.0, v.size.1, &rgba);
    }
    w.host.live = live;
}

fn base_area(name: &str, model: &str) -> Area {
    let room = tsl_formats::lyt::Placement { model: tsl_formats::ResRef::new(ROOM), position: [0.0; 3] };
    Area {
        sim: None,
        module: String::new(),
        name: name.into(),
        layout: tsl_formats::lyt::Layout { rooms: vec![room], ..Default::default() },
        visibility: None,
        lighting: gui_lighting(),
        rooms: vec![placed(ObjectKind::Room, ROOM)],
        objects: vec![placed(ObjectKind::Placeable, model)],
        entry: None,
        warnings: Vec::new(),
        head_tracks: Default::default(),
        creature_audio: Default::default(),
    }
}

/// Material::SetBlendingMode gives a punch-through material (blend 2, 3) glAlphaFunc(GL_GREATER) with the
/// float at (0.35) while the dword at is set (1 in the image; no instruction writes either).
pub const PUNCH_THROUGH_REF_BITS: u32 = 0x3eb3_3333;

/// What lights a GUI scene, which no area is behind:
/// - **no sun**: gidy_sun is made by CSWCArea::LoadArea alone (NewCAurObject("gidy_sun"), added to the area's scene)
/// and coloured by the area's messages ("sun gidy_sun_amb color", "sun gidy_sun_diff color"); a GUI scene's lights
/// are its models' (the lights model's AuroraLight nodes, a creature's own), through its own LightManager (
/// made by Scene::Scene)
/// - **no fog**: scene dispatch table +4 is Scene::virtual method with 0, the fog switch
/// - the punch-through reference is [`PUNCH_THROUGH_REF_BITS`], not an area's AlphaTest.
///
/// Nothing of the module's area reaches these: the scene, its LightManager and its ambient are the GUI scene's own.
pub fn gui_lighting() -> Lighting {
    Lighting { alpha_test: f32::from_bits(PUNCH_THROUGH_REF_BITS), ..Default::default() }
}

/// Scene::build for a GUI scene: tsl-render puts the area's sun in every scene it builds (gidy_sun's two lights,
/// owned by no instance); a GUI scene has none (see [`gui_lighting`]), so they are taken out.
fn build_scene(res: &mut Resources, area: &Area) -> Scene {
    let mut scene = Scene::build(res, area, 0.0);
    scene.lights.retain(|l| l.owner != usize::MAX);
    scene
}

/// What lights a view's scene, for the log: the scene's ambient, its lights, and for every Gob with mesh parts
/// (the creature, its head, the item, the scene's model) the lights its vertex program takes (the first
/// VP_LIGHTS of its illumination list, src/gob_lights.rs) with their colours as drawn.
pub fn light_lines(scene: &Scene) -> Vec<String> {
    let name = |l: &tsl_render::scene::Light| match (scene.instances.get(l.owner), l.node) {
        (Some(i), Some(n)) => format!("{}.{}", i.placed.model, i.model.nodes[n].name),
        _ => "the sun".to_string(),
    };
    let a = scene.lighting.dyn_ambient;
    let mut out = vec![format!(
        "ambient {:.3},{:.3},{:.3}, {} lights ({}), {} candidates",
        a[0],
        a[1],
        a[2],
        scene.lights.len(),
        scene.lights.iter().map(&name).collect::<Vec<_>>().join(", "),
        scene.light_candidates().len()
    )];
    for (i, inst) in scene.instances.iter().enumerate() {
        if inst.placed.kind == ObjectKind::Room || !scene.items.iter().any(|it| it.instance == i && it.is_object) {
            continue;
        }
        let (at, radius) = scene.gob_place(i);
        let lit: Vec<String> = scene
            .gob_lights(at, radius)
            .into_iter()
            .take(tsl_render::gob_lights::VP_LIGHTS)
            .map(|(l, ratio)| {
                let c = l.plain;
                format!(
                    "{} {:.3},{:.3},{:.3} at {:.2},{:.2},{:.2} r {} ratio {ratio:.3} p{} t{}{}",
                    name(l),
                    c.x,
                    c.y,
                    c.z,
                    l.position.x,
                    l.position.y,
                    l.position.z,
                    l.radius,
                    l.priority,
                    l.dyn_type,
                    if l.ambient_only { " ambient-only" } else { "" }
                )
            })
            .collect();
        out.push(format!("{} at {:.2},{:.2},{:.2} radius {radius:.3}: {}", inst.placed.model, at.x, at.y, at.z, if lit.is_empty() { "no lights".to_string() } else { lit.join("; ") }));
    }
    out
}

/// The node `name` of instance `i` (case-insensitive), if it has one.
fn node_of(scene: &Scene, i: usize, name: &str) -> Option<usize> {
    scene.instances.get(i)?.model.nodes.iter().position(|n| n.name.eq_ignore_ascii_case(name))
}

/// PlayAnimation(name, 1.0, flags, 0.0) on an instance as the scene can: flag 2 (no blend in) puts the weight at 1.
/// False when the model has no such animation (Gob::PlayAnimation then plays nothing).
fn play(scene: &mut Scene, i: usize, name: &str, no_blend: bool) -> bool {
    if !scene.set_animation(i, &[name]) {
        return false;
    }
    if no_blend && let Some(inst) = scene.instances.get_mut(i) {
        inst.weight = 1.0;
    }
    true
}

/// The particles started again once the screen has set the scene's animations: Scene::build warms the emitters up
/// at once, which in the engine comes at the view's first
/// Draw, after the constructor and Setup3DScene played their animations (the aura's birth rates are the lights
/// model's align animation's, not its rest pose's).
fn restart_particles(scene: &mut Scene) {
    for e in &mut scene.emitters {
        e.emitter.particles.clear();
        e.anim_time = None;
    }
    let t = scene.time;
    scene.warm_up(t);
}

/// How the creature of a view is dressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dressing {
    /// As it stands in the world (its armour, headgear and weapons: the new game's character, the class selection).
    World,
    /// A party member's view creature (see [`Member`]).
    Member(Member),
}

/// The creature placed in `area` for a view: dressed by `dressing`, at the origin facing `facing`.
fn place_creature(area: &mut Area, res: &mut Resources, creature: &tsl_world::Creature, facing: [f32; 2], dressing: Dressing) -> Result<(), String> {
    let mut c = creature.clone();
    c.object.set_position([0.0f32; 3].map(f32::to_bits), false);
    c.object.set_orientation([facing[0], facing[1], 0.0].map(f32::to_bits));
    let appearance = match dressing {
        Dressing::World => {
            area.add_creature(res, &c);
            return area.objects.iter().any(|o| o.kind == ObjectKind::Creature).then_some(()).ok_or_else(|| area.warnings.join("; "));
        }
        Dressing::Member(Member::Party) => {
            let mut a = tsl_render::dress::appearance_of(res, &c);
            a.appearance = party_view_appearance(c.stats.appearance_type);
            a.armour = 1;
            a.body_variation = 2;
            a.texture_variation = 1;
            a.head_item = tsl_render::appearance::OBJECT_INVALID;
            a
        }
        Dressing::Member(Member::Sheet) => {
            let mut a = tsl_render::dress::appearance_of(res, &c);
            a.head_item = tsl_render::appearance::OBJECT_INVALID;
            a
        }
    };
    let dress = tsl_render::dress::dress_as(res, &c, appearance).map_err(|e| e.to_string())?;
    let facing = if facing == [0.0, 0.0] { 0.0 } else { facing[1].atan2(facing[0]) - std::f32::consts::FRAC_PI_2 };
    let template = String::from_utf8_lossy(&c.object.tag).into_owned();
    area.objects.push(Placed {
        kind: ObjectKind::Creature,
        object: Some(c.object.id),
        model: dress.model,
        position: [0.0; 3],
        facing,
        head: dress.head,
        head_texture: dress.head_texture,
        texture: dress.texture,
        tweak_colour: None,
        animation: None,
        template,
        // makes the body, head, tail and wings: no weapons in the view creature's hands.
        weapons: dress.headgear.into_iter().collect(),
        client: None,
    });
    Ok(())
}

/// A creature view's scene (`creature` in `view`'s), its camera and field of view, and what Setup3DScene did.
pub fn creature_scene(res: &mut Resources, creature: &tsl_world::Creature, view: &View, dressing: Dressing) -> Result<(Scene, Rig, f32, Vec<Setup>), String> {
    let mut area = base_area("gui view", view.lights);
    // The creature faces the camera: toward the hook (found in the lights model alone), else the view's facing. The
    // portrait screen's creature keeps its own facing (+X).
    let mut facing = view.facing;
    if let Place::Hook(hook) = &view.place
        && view.setup.is_none()
        && !view.portrait
    {
        let lights_only = build_scene(res, &area);
        if let Some(m) = lights_only.instances.iter().position(|i| i.placed.model.eq_ignore_ascii_case(view.lights)).and_then(|i| node_of(&lights_only, i, hook).and_then(|n| lights_only.instances[i].world.get(n).copied())) {
            let d = glam::Vec2::new(m.w_axis.x, m.w_axis.y);
            if d.length() > 0.01 {
                let d = d.normalize();
                facing = [d.x, d.y];
            }
        }
    }
    place_creature(&mut area, res, creature, facing, dressing)?;
    let mut scene = build_scene(res, &area);
    let body = scene.instances.iter().position(|i| i.placed.kind == ObjectKind::Creature && i.attach.is_none());
    let lights = scene.instances.iter().position(|i| i.placed.model.eq_ignore_ascii_case(view.lights));
    let mut calls = Vec::new();
    let Place::Hook(h) = &view.place;
    let mut hook = h.clone();
    let mut offset = Vec3::ZERO;
    let mut turned = false;
    if view.portrait {
        let height = head_height_offset(res, &scene, body, creature.stats.appearance_type);
        calls = portrait_calls(hook.eq_ignore_ascii_case("camerahookf"), height);
        for c in &calls {
            match c {
                // The constructor's PlayAnimation("default", 1.0, 0, 0): blended in.
                Setup::Lights(name) => {
                    if let Some(l) = lights {
                        play(&mut scene, l, name, false);
                    }
                }
                // "pause1" (1.0, 2, 0) on the body; the head follows the body (Scene::sync_heads plays
                // the name on the head, else its "default").
                Setup::Body(name) => {
                    if let Some(b) = body {
                        play(&mut scene, b, name, true);
                    }
                }
                Setup::Attach(h) => hook = h.clone(),
                Setup::Turned(y) => {
                    offset = Vec3::new(0.0, *y, 0.0);
                    turned = true;
                }
                Setup::Head(_) | Setup::Fov(_) | Setup::Offset(_) => {}
            }
        }
    } else if let Some((tag, good_evil, play_body)) = &view.setup {
        let height = head_height_offset(res, &scene, body, creature.stats.appearance_type);
        calls = setup_3d_scene(*good_evil, NO_ALIGNMENT_OVERRIDE, tag.as_deref(), *play_body, lights.map(|at| SceneLights { scene: &scene, at }).as_ref().map(|l| l as &dyn LightsModel), height);
        for c in &calls {
            match c {
                // The body's pose; the head follows the body here (Scene::set_animation plays the name on the head
                // or its "default").
                Setup::Body(name) => {
                    if let Some(b) = body {
                        play(&mut scene, b, name, true);
                    }
                }
                Setup::Head(_) => {}
                Setup::Lights(name) => {
                    if let Some(l) = lights {
                        play(&mut scene, l, name, true);
                    }
                }
                Setup::Attach(h) => hook = h.clone(),
                Setup::Fov(_) | Setup::Turned(_) => {}
                Setup::Offset(z) => offset = Vec3::new(0.0, 0.0, *z),
            }
        }
    }
    // A creature without Setup3DScene's pose plays its idle.
    if !calls.iter().any(|c| matches!(c, Setup::Body(_)))
        && let Some(b) = body
    {
        let names: Vec<&str> = view.body.iter().map(String::as_str).chain(["pause1", "cpause1"]).collect();
        scene.set_animation(b, &names);
    }
    if let (Some(l), Some(a), false) = (lights, view.animation.as_deref(), view.portrait) {
        play(&mut scene, l, a, false);
    }
    scene.update(0.0);
    restart_particles(&mut scene);
    // The camera on the hook (camerahook when the lights model lacks the named one); a lights model with neither
    // leaves the camera where it was made: placed here in front of the creature.
    let rig = match lights.and_then(|l| node_of(&scene, l, &hook).or_else(|| node_of(&scene, l, "camerahook")).map(|n| (l, n))) {
        Some((instance, node)) => Rig::Hook { instance, node, offset, turned },
        None => Rig::Fixed { eye: Vec3::new(0.0, -4.0, 1.0), at: Vec3::new(0.0, 0.0, 1.0) },
    };
    Ok((scene, rig, view.fov, calls))
}

/// `creature` in `view`'s scene drawn every frame into the label `label` of the panel `panel`; the picture's
/// name (the caller sets the label's fill), Setup3DScene's (or the portrait screen's) calls and a line for the log
/// ([`scene_line`]).
pub fn show_creature(w: &mut MemWorld<ResHost>, panel: u32, label: u32, creature: &tsl_world::Creature, view: &View, dressing: Dressing) -> Option<(String, Vec<Setup>, String)> {
    let what = format!("{} in {}", String::from_utf8_lossy(&creature.object.tag), view.lights);
    let mut calls = Vec::new();
    let mut line = String::new();
    let name = register(w, panel, label, what, |res, _| {
        let (scene, rig, fov, c) = creature_scene(res, creature, view, dressing)?;
        calls = c;
        line = scene_line(&scene, rig, fov);
        Ok((scene, rig, fov))
    })?;
    Some((name, calls, line))
}

/// A creature view as built, for the log: each creature model (the body, the head on its hook) with its texture and
/// what it plays, and the camera's eye and the way it looks.
pub fn scene_line(scene: &Scene, rig: Rig, fov: f32) -> String {
    let mut parts: Vec<String> = scene
        .instances
        .iter()
        .filter(|i| i.placed.kind == ObjectKind::Creature)
        .map(|i| {
            let p = i.placed.position;
            format!(
                "{} {}{}{} playing {}",
                if i.attach.is_some() { "head" } else { "body" },
                i.placed.model,
                i.placed.texture.as_deref().map(|t| format!(" ({t})")).unwrap_or_default(),
                if i.attach.is_some() { String::new() } else { format!(" at {:.3},{:.3},{:.3} facing {:.3}", p[0], p[1], p[2], i.placed.facing) },
                if i.animations.is_empty() { "nothing".to_string() } else { i.animations.join("+") }
            )
        })
        .collect();
    let c = rig_camera(scene, rig, fov);
    let at = c.position;
    let d = c.forward();
    parts.push(format!("eye {:.3},{:.3},{:.3} looking {:.3},{:.3},{:.3}", at.x, at.y, at.z, d.x, d.y, d.z));
    parts.join("; ")
}

/// A party member's view (Member) in the label `tag` of the panel `p`, its picture the label's fill; a line for the log.
pub fn show_member(w: &mut MemWorld<ResHost>, p: &crate::gui_menu::Panel, tag: &str, creature: &tsl_world::Creature, kind: Member) -> tsl_gui::world::Res<Option<String>> {
    show_member_undivided(w, p, tag, creature, kind, 0)
}

/// Like [`show_member`], but when `undivided_tier >= 1`, renders the Character Sheet 3D view
/// with an uncorrupted serene pose and royal amethyst/violet aura lighting + smoke tint.
pub fn show_member_undivided(
    w: &mut MemWorld<ResHost>,
    p: &crate::gui_menu::Panel,
    tag: &str,
    creature: &tsl_world::Creature,
    kind: Member,
    undivided_tier: u8,
) -> tsl_gui::world::Res<Option<String>> {
    let Some(label) = p.get(tag) else { return Ok(None) };
    let mut preview = creature.clone();
    if undivided_tier >= 1 {
        // Keep Undivided characters free of Dark Side skin corruption in the 3D sheet preview.
        preview.stats.good_evil = 50;
    }
    let view = member(&preview, kind);
    let Some((name, calls, _)) = show_creature(w, p.panel, label, &preview, &view, Dressing::Member(kind)) else { return Ok(None) };
    if undivided_tier >= 1 {
        if let Some(live) = w.host.live.list.iter_mut().find(|v| v.label == label) {
            let tint = if undivided_tier >= 2 { [0.68, 0.26, 0.98] } else { [0.58, 0.24, 0.90] };
            live.scene.room_emitter_tint = Some(("charrec_light".to_string(), tint));
            live.scene.lighting.dyn_ambient = [
                (live.scene.lighting.dyn_ambient[0] + 0.14).min(1.0),
                (live.scene.lighting.dyn_ambient[1] + 0.05).min(1.0),
                (live.scene.lighting.dyn_ambient[2] + 0.22).min(1.0),
            ];
            let col = Vec3::from(tint);
            live.scene.lights.push(tsl_render::scene::Light {
                position: Vec3::new(0.0, -1.35, 1.35),
                colour: col,
                plain: col,
                radius: if undivided_tier >= 2 { 6.0 } else { 4.5 },
                ambient_only: false,
                lights_objects: true,
                affect_dynamic: true,
                dynamic_type: true,
                shadow: false,
                dyn_type: 1,
                priority: 5,
                fading: false,
                shadow_radius: 0.0,
                vertical: 0.0,
                owner: usize::MAX,
                node: None,
                base: (col, 5.0, 1.0),
                ..Default::default()
            });
            live.scene.update(0.0);
        }
    }
    crate::gui_menu::set_fill(w, p, tag, &name)?;
    Ok(Some(setup_line(&calls)))
}

/// Setup3DScene's calls as a log line: `pose evil, lights align3, camera camerahook + 1.73`.
pub fn setup_line(calls: &[Setup]) -> String {
    let mut parts = Vec::new();
    for c in calls {
        match c {
            Setup::Body(n) => parts.push(format!("pose {n}")),
            Setup::Lights(n) => parts.push(format!("lights {n}")),
            Setup::Attach(h) => parts.push(format!("camera {h}")),
            Setup::Fov(f) => parts.push(format!("fov {f}")),
            Setup::Offset(z) => parts.push(format!("+ {z:.3}")),
            Setup::Turned(y) => parts.push(format!("+ (0, {y:.3}, 0) turned by the hook")),
            Setup::Head(_) => {}
        }
    }
    parts.join(", ")
}

// Model views: the main menu's, the galaxy map's star field and its planet (DisplayPlanet).

/// A model's animation as a screen starts it.
#[derive(Clone, Debug, PartialEq)]
pub enum Play {
    /// PlayAnimation(name, 1.0, 0, 0): looped, blended in over its transition.
    Loop(String),
    /// PlayAnimation(first, 1.0, 1, 0) then PlayAnimation(then, 1.0, 0x20, 0): the first once (its end held), the
    /// second queued after it (DisplayPlanet's "zoomin" and "rotate").
    OnceThen(String, String),
}

/// A model view's scene: `model` at the origin in gui3D_room, playing `play`, animated `advance` seconds at once
/// (the main menu's Gob::Animate(1.0), dispatch table ), the camera on its "camerahook" (the plain attach, kind 0).
pub fn model_scene(res: &mut Resources, model: &str, play_as: Option<&Play>, advance: f32) -> Result<(Scene, Rig, f32), String> {
    let area = base_area("gui model", model);
    let mut scene = build_scene(res, &area);
    let m = scene.instances.iter().position(|i| i.placed.model.eq_ignore_ascii_case(model)).ok_or_else(|| format!("no model {model}"))?;
    match play_as {
        Some(Play::Loop(a)) => {
            play(&mut scene, m, a, false);
        }
        Some(Play::OnceThen(a, b)) => {
            scene.play_once(m, &[a.as_str()], &[b.as_str()], &[]);
        }
        None => {}
    }
    scene.update(0.0);
    if advance > 0.0 {
        scene.update(advance);
    }
    restart_particles(&mut scene);
    let node = node_of(&scene, m, "camerahook").ok_or_else(|| format!("{model} has no camerahook"))?;
    Ok((scene, Rig::Hook { instance: m, node, offset: Vec3::ZERO, turned: false }, fov()))
}

/// `model` drawn every frame in the label `tag` of the panel `p` (its picture the label's fill).
pub fn show_model(w: &mut MemWorld<ResHost>, p: &crate::gui_menu::Panel, tag: &str, model: &str, play_as: Option<&Play>) -> tsl_gui::world::Res<bool> {
    let Some(label) = p.get(tag) else { return Ok(false) };
    let Some(name) = register(w, p.panel, label, model.to_string(), |res, _| model_scene(res, model, play_as, 0.0)) else { return Ok(false) };
    crate::gui_menu::set_fill(w, p, tag, &name)?;
    Ok(true)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LastCharacter {
    pub gender: u8,
    pub appearance: u16,
    pub body_variation: u8,
    pub texture_variation: u8,
}

impl LastCharacter {
    /// The appearance block the constructor gives.
    pub fn block(&self) -> Appearance {
        let mut a = Appearance::new(1);
        a.body_variation = self.body_variation;
        a.texture_variation = self.texture_variation;
        a.armour = 1;
        a.appearance = self.appearance;
        a.gender = self.gender;
        a
    }
}

/// The main menu's scene: gui3D_room, the model by CurSithLord playing
/// "default" (1.0, 0, 0) and animated 1.0 s at once, the camera attached (kind 0) to its "camerahook", the field of
/// view 22.726; with option 4 the last character (see [`LastCharacter`]).
pub fn main_menu_scene(res: &mut Resources, option: u8, last: LastCharacter) -> Result<(Scene, Rig, f32), String> {
    let model = crate::gui_mainmenu::scene_model(option);
    let mut area = base_area("main menu", model);
    let mut creature = None;
    if option == crate::gui_mainmenu::CREATURE_OPTION {
        // The model's cutscenedummy, at rest (the model is placed before the creature is).
        let at = {
            let probe = build_scene(res, &area);
            probe.instances.iter().position(|i| i.placed.model.eq_ignore_ascii_case(model)).and_then(|m| node_of(&probe, m, "cutscenedummy").map(|n| probe.instances[m].world[n].w_axis.truncate())).unwrap_or(Vec3::ZERO)
        };
        let mut c = tsl_world::Creature::new(tsl_world::ObjectId(1));
        c.stats.appearance_type = last.appearance;
        c.stats.gender = last.gender;
        c.object.tag = b"mainmenu".to_vec();
        match tsl_render::dress::dress_as(res, &c, last.block()) {
            Ok(dress) => {
                area.objects.push(Placed {
                    kind: ObjectKind::Creature,
                    object: Some(c.object.id),
                    model: dress.model,
                    position: at.to_array(),
                    // (0, -1, 0): models face +Y, so a half turn.
                    facing: std::f32::consts::PI,
                    head: dress.head,
                    head_texture: dress.head_texture,
                    texture: dress.texture,
                    tweak_colour: None,
                    animation: None,
                    template: "mainmenu".into(),
                    weapons: Vec::new(),
                    client: None,
                });
                creature = Some(());
            }
            Err(e) => eprintln!("mainmenu: the last character (appearance {}) is not dressed: {e}", last.appearance),
        }
    }
    let mut scene = build_scene(res, &area);
    let m = scene.instances.iter().position(|i| i.placed.model.eq_ignore_ascii_case(model)).ok_or_else(|| format!("no model {model}"))?;
    play(&mut scene, m, crate::gui_mainmenu::SCENE_ANIMATION, false);
    if creature.is_some()
        && let Some(b) = scene.instances.iter().position(|i| i.placed.kind == ObjectKind::Creature && i.attach.is_none())
    {
        play(&mut scene, b, "evil", true);
    }
    scene.update(0.0);
    // Gob::Animate(1.0) on the model, right after its PlayAnimation.
    scene.update(1.0);
    restart_particles(&mut scene);
    let node = node_of(&scene, m, crate::gui_mainmenu::SCENE_CAMERA_HOOK).ok_or_else(|| format!("{model} has no camerahook"))?;
    Ok((scene, Rig::Hook { instance: m, node, offset: Vec3::ZERO, turned: false }, fov()))
}

/// The main menu's scene drawn every frame in LBL_3DVIEW of the panel `p`.
pub fn show_main_menu(w: &mut MemWorld<ResHost>, p: &crate::gui_menu::Panel, option: u8, last: LastCharacter) -> tsl_gui::world::Res<bool> {
    let Some(label) = p.get("LBL_3DVIEW") else { return Ok(false) };
    let what = crate::gui_mainmenu::scene_model(option).to_string();
    let Some(name) = register(w, p.panel, label, what, |res, _| main_menu_scene(res, option, last)) else { return Ok(false) };
    crate::gui_menu::set_fill(w, p, "LBL_3DVIEW", &name)?;
    Ok(true)
}

/// CSWGuiInGameGalaxyMap::DisplayPlanet's scene calls for a planet different from the one shown (the
/// caller tests that: -1 and the shown planet do nothing), in order.
#[derive(Clone, Debug, PartialEq)]
pub enum PlanetCall {
    /// CSWGuiScene::RemoveModel(0, 1): the planet before.
    Remove,
    /// CSWGuiScene::AddModel(model, -1) when the row's model resref is valid (and the 3D views are on).
    Add(String),
    /// PlayAnimation(name, 1.0, flags, 0) on the new model.
    Play(&'static str, u32),
    /// The camera attached (kind 0) to the model's node.
    Attach(&'static str),
    Fov(f32),
}

/// DisplayPlanet's scene part: `had_model`, `model` the row's resref (empty: not valid), `animate` its
/// second argument (every caller passes 1).
pub fn display_planet_calls(had_model: bool, model: &str, animate: bool) -> Vec<PlanetCall> {
    let mut out = Vec::new();
    if had_model {
        out.push(PlanetCall::Remove);
    }
    if !model.is_empty() {
        out.push(PlanetCall::Add(model.to_string()));
        if animate {
            out.push(PlanetCall::Play("zoomin", 1));
            out.push(PlanetCall::Play("rotate", 0x20));
        }
        out.push(PlanetCall::Attach("camerahook"));
        out.push(PlanetCall::Fov(fov()));
    }
    out
}

/// The galaxy map's planet view: `model` playing "zoomin" once and then "rotate", drawn every frame in
/// 3D_PlanetModel (its scene started over for a new planet, as RemoveModel and AddModel make it).
pub fn show_planet(w: &mut MemWorld<ResHost>, p: &crate::gui_menu::Panel, tag: &str, model: &str) -> tsl_gui::world::Res<bool> {
    let calls = display_planet_calls(false, model, true);
    let play_as = match (calls.iter().find_map(|c| if let PlanetCall::Play(a, 1) = c { Some(*a) } else { None }), calls.iter().find_map(|c| if let PlanetCall::Play(a, 0x20) = c { Some(*a) } else { None })) {
        (Some(a), Some(b)) => Some(Play::OnceThen(a.into(), b.into())),
        _ => None,
    };
    show_model(w, p, tag, model, play_as.as_ref())
}

// ------------------------------------------------------------------------------------------------
// The offscreen renderer, and the upgrade screen's item view (drawn again only when its yaw step changes).

/// The offscreen renderer the views share (one GPU device).
pub struct Views {
    instance: wgpu::Instance,
    gpu: Option<Gpu>,
    warmup: Option<std::sync::mpsc::Receiver<Result<Gpu, String>>>,
    /// Pictures made so far.
    pub made: u32,
}

impl Default for Views {
    fn default() -> Views {
        Views::new()
    }
}

impl Views {
    pub fn new() -> Views {
        Views { instance: tsl_render::gpu::preferred_wgpu_instance(), gpu: None, warmup: None, made: 0 }
    }

    /// Spawns a background thread to initialize the single-sampled offscreen `Gpu` and compile
    /// its pipelines ahead of time so opening Galaxy Map / Character Sheet is near-instant.
    pub fn start_warmup(&mut self) {
        if self.gpu.is_some() || self.warmup.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let spawned = std::thread::Builder::new()
            .name("gui-views-gpu".into())
            .spawn(move || {
                let instance = tsl_render::gpu::preferred_wgpu_instance();
                let res = pollster::block_on(Gpu::new(&instance, None, 1));
                let _ = tx.send(res);
            });
        if spawned.is_ok() {
            self.warmup = Some(rx);
        }
    }

    /// `scene` from `camera` at `size`: the frame's RGBA rows, top first. `fresh` uploads the whole scene (another
    /// scene was drawn last), else only what was added to it since.
    pub fn render(&mut self, scene: &Scene, camera: &Camera, size: (u32, u32), fresh: bool) -> Result<Vec<u8>, String> {
        self.render_keyed(None, scene, camera, size, fresh)
    }

    /// Renders a live GUI view using single-sample offscreen targets (`samples = 1`) and per-view
    /// cached GPU buffers (`key`) so multi-view panels like Galaxy Map (`3D_PlanetDisplay` +
    /// `3D_PlanetModel`) never re-upload geometry every frame.
    pub fn render_keyed(&mut self, key: Option<u64>, scene: &Scene, camera: &Camera, size: (u32, u32), fresh: bool) -> Result<Vec<u8>, String> {
        let options = Options { width: size.0.max(1), height: size.1.max(1), samples: 1, fog: FogMode::Off, gamma: 1.0, clear: [0.0; 3], glow: false, soft_shadows: false };
        if self.gpu.is_none() {
            let created = match self.warmup.take() {
                Some(rx) => rx.recv().unwrap_or_else(|_| pollster::block_on(Gpu::new(&self.instance, None, 1)))?,
                None => pollster::block_on(Gpu::new(&self.instance, None, 1))?,
            };
            self.gpu = Some(created);
        }
        let gpu = self.gpu.as_mut().ok_or("no GPU")?;
        if let Some(k) = key {
            gpu.load_cached_scene(k, scene);
        } else if fresh {
            gpu.load_scene(scene);
        } else {
            gpu.load_new_items(scene);
        }
        self.made += 1;
        gpu.render_rgba(scene, camera, &options, &mut |_, _, _, _| {})
    }
}

/// The upgrade screen's item view: gui3D_room with the lights model
/// `upgitem_light`, the item's model in the scene, the camera on the lights model's `camerahook{ItemType}`
/// (`rotatehook{ItemType}` for the model, each with an `a` after the digits for the item types 0 of base item 1 and
/// 4 of base item 0x14, and `camerahook31` for the types 0x24-0x26; `camerahook` when the lights model has no such
/// hook), the field of view 22.726.
pub const ITEM_LIGHTS: &str = "upgitem_light";

/// The hook names of an item view: (camera, rotate).
pub fn item_hooks(item_type: u8, base_item: u32) -> (String, String) {
    match item_type {
        0x24..=0x26 => ("camerahook31".into(), "rotatehook31".into()),
        0 if base_item == 1 => (format!("camerahook{item_type}a"), format!("rotatehook{item_type}a")),
        4 if base_item == 0x14 => (format!("camerahook{item_type}a"), format!("rotatehook{item_type}a")),
        _ => (format!("camerahook{item_type}"), format!("rotatehook{item_type}")),
    }
}

/// What the upgrade screen's item view shows: the
/// model and the texture that replaces its own (an armour's: GetArmorModelAndTextureResRef), the
/// hooks of the lights model, and the animations the item plays ("powered" when the base item's
/// PoweredItem is set, "neutral" for an armour).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemShot {
    pub model: String,
    pub texture: Option<String>,
    pub hooks: (String, String),
    pub powered: bool,
    pub neutral: bool,
}

pub fn item_spins(hung_on_rotate_hook: bool) -> bool {
    !hung_on_rotate_hook
}

/// Update3DView's scene: the lights model; the item model (AddModel) with its texture, attached to the
/// rotate hook and the lights model playing "rotate" only when the lights
/// model has that hook, else at the origin; the item playing "powered" (the base item's
/// PoweredItem) and then, for an armour, "neutral"; the camera attached to the camera hook, `camerahook` when the
/// lights model has no such node; the field of view 22.726. Also answers whether the item hangs on the rotate hook.
pub fn item_scene(res: &mut Resources, shot: &ItemShot) -> Result<(Scene, Rig, f32, bool), String> {
    let area = base_area("item view", ITEM_LIGHTS);
    let mut scene = build_scene(res, &area);
    let lights = scene.instances.iter().position(|i| i.placed.model.eq_ignore_ascii_case(ITEM_LIGHTS)).ok_or("no upgitem_light")?;
    let rotate = node_of(&scene, lights, &shot.hooks.1);
    let mut item = placed(ObjectKind::Placeable, &shot.model);
    item.texture = shot.texture.clone();
    let i = scene.add(res, item, rotate.map(|n| (lights, n))).ok_or_else(|| format!("no model {}", shot.model))?;
    if rotate.is_some() {
        play(&mut scene, lights, "rotate", false);
    }
    let has = |scene: &Scene, a: &str| tsl_render::anim::find_animation(&scene.instances[i].chain, a).is_some();
    if shot.powered && has(&scene, "powered") {
        play(&mut scene, i, "powered", false);
    }
    if shot.neutral && has(&scene, "neutral") {
        play(&mut scene, i, "neutral", false);
    }
    scene.update(0.0);
    restart_particles(&mut scene);
    let camera = node_of(&scene, lights, &shot.hooks.0).or_else(|| node_of(&scene, lights, "camerahook"));
    let rig = match camera {
        Some(node) => Rig::Hook { instance: lights, node, offset: Vec3::ZERO, turned: false },
        None => Rig::Fixed { eye: Vec3::new(0.0, -3.0, 1.0), at: Vec3::new(0.0, 0.0, 0.8) },
    };
    Ok((scene, rig, fov(), rotate.is_some()))
}

/// An item's view in the label `tag` (the upgrade screen's 3D_MODEL / 3D_MODEL_LS), drawn every frame; answers
/// whether the item hangs on the rotate hook (None: no view).
pub fn show_item(w: &mut MemWorld<ResHost>, p: &crate::gui_menu::Panel, tag: &str, shot: &ItemShot) -> tsl_gui::world::Res<Option<bool>> {
    let Some(label) = p.get(tag) else { return Ok(None) };
    let mut hooked = false;
    let Some(name) = register(w, p.panel, label, shot.model.clone(), |res, _| {
        let (scene, rig, fov, h) = item_scene(res, shot)?;
        hooked = h;
        Ok((scene, rig, fov))
    }) else {
        return Ok(None);
    };
    crate::gui_menu::set_fill(w, p, tag, &name)?;
    Ok(Some(hooked))
}

/// CSWGuiUpgrade::virtual method's turn on the view of `label`: the item model (the instance of `model`
/// not attached to anything) turned by YawPitchRoll(`degrees`, 0, 0) about the up axis, before the panel draws it.
pub fn turn_item(w: &mut MemWorld<ResHost>, label: u32, model: &str, degrees: f32) {
    let Some(v) = w.host.live.list.iter_mut().find(|v| v.label == label) else { return };
    let Some(i) = v.scene.instances.iter().position(|i| i.placed.kind == ObjectKind::Placeable && i.attach.is_none() && i.placed.model.eq_ignore_ascii_case(model)) else { return };
    let (at, facing) = (Vec3::from(v.scene.instances[i].placed.position), v.scene.instances[i].placed.facing);
    v.scene.set_transform(i, at, facing + degrees.to_radians());
}

fn placed(kind: ObjectKind, model: &str) -> Placed {
    Placed {
        kind,
        object: None,
        model: model.to_string(),
        position: [0.0; 3],
        facing: 0.0,
        head: None,
        head_texture: None,
        texture: None,
        tweak_colour: None,
        animation: None,
        template: model.to_string(),
        weapons: Vec::new(),
        client: None,
    }
}
// --- the character generation creature's idle (CSWCCreature::CGPauseCycle) and poses -------------------------------------

/// A chargen creature's pause cycle fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CgState {
    pub elapsed: u32,
    pub due: u32,
}

impl CgState {
    /// The fields as CSWCCreature's constructor leaves them: 0 elapsed, the first fidget due
    /// `(rand % 4) * 30000 + 60000` ms away (C's remainder: the sign of a negative rand stays).
    pub fn constructed(rand: i32) -> CgState {
        CgState { elapsed: 0, due: (rand.wrapping_rem(4) as u32).wrapping_mul(0x7530).wrapping_add(0xea60) }
    }
}

/// `creature_motion::CgModel` over a live view's creature: the body Gob is the creature instance with no attach, the head
/// follows it (Scene::set_animation plays the name on the head, else its "default"). the game's channel queue is the
/// scene's one-shot with a successor: a fidget (flags 0x21) with the pause (0x60) after it is `Scene::play_once`.
struct LiveCg<'a> {
    scene: &'a mut Scene,
    body: usize,
    state: &'a mut CgState,
    rand: &'a mut tsl_world::chargen::Rand,
    fidget: Option<String>,
}

impl tsl_render::creature_motion::CgModel for LiveCg<'_> {
    fn humanoid_byte(&self) -> Option<u8> {
        Some(1)
    }
    fn elapsed(&self) -> u32 {
        self.state.elapsed
    }
    fn set_elapsed(&mut self, ms: u32) {
        self.state.elapsed = ms;
    }
    fn due(&self) -> u32 {
        self.state.due
    }
    fn set_due(&mut self, ms: u32) {
        self.state.due = ms;
    }
    fn has_gob(&mut self, _part: u8) -> bool {
        self.scene.instances.get(self.body).is_some()
    }
    fn animation_times(&mut self, _part: u8, name: &str) -> (f32, f32) {
        let length = self.scene.instances.get(self.body).and_then(|i| tsl_render::anim::find_animation(&i.chain, name)).map_or(0.0, |a| a.length);
        (0.0, length)
    }
    fn mark_last(&mut self, _part: u8, _flags: u32) {}
    fn play(&mut self, part: u8, name: &str, _speed: f32, flags: u32, start: f32) {
        // The head plays what the body does.
        if part != 0xff {
            return;
        }
        match flags {
            // A fidget played once, the pause queued after it (0x60 follows the 0x21 in CGPauseCycle).
            0x21 => self.fidget = Some(name.to_string()),
            0x60 => match self.fidget.take() {
                Some(f) => {
                    // A fidget the model lacks plays nothing: the pause goes on.
                    if self.scene.play_once(self.body, &[f.as_str()], &[name], &[]).is_none() {
                        self.scene.set_animation(self.body, &[name]);
                    }
                }
                None => {
                    self.scene.set_animation(self.body, &[name]);
                }
            },
            // The set-up's pause at a random point of it (flag 2, no blend).
            _ => {
                if self.scene.set_animation(self.body, &[name])
                    && let Some(i) = self.scene.instances.get_mut(self.body)
                {
                    i.weight = 1.0;
                    i.clock = start;
                }
            }
        }
    }
    fn rand(&mut self) -> i32 {
        self.rand.rand()
    }
}

/// CSWCCreature::CGPauseCycle(dt, 0) on the creature the view of `label` shows. True when there is such a view.
pub fn pause_cycle(w: &mut MemWorld<ResHost>, label: u32, state: &mut CgState, rand: &mut tsl_world::chargen::Rand, dt: f32) -> bool {
    let Some(v) = w.host.live.list.iter_mut().find(|v| v.label == label) else { return false };
    let Some(body) = v.scene.instances.iter().position(|i| i.placed.kind == ObjectKind::Creature && i.attach.is_none()) else { return false };
    let mut model = LiveCg { scene: &mut v.scene, body, state, rand, fidget: None };
    tsl_render::creature_motion::cg_pause_cycle(&mut model, dt, false);
    true
}

/// Gob::PlayAnimation(name, 1.0, 0, 0) on the creature the view of `label` shows (the body; the head follows it): the portrait
/// screens play "pause2" on the main panel's creature as they are added. False without the view or the animation.
pub fn play_pose(w: &mut MemWorld<ResHost>, label: u32, name: &str) -> bool {
    let Some(v) = w.host.live.list.iter_mut().find(|v| v.label == label) else { return false };
    let Some(body) = v.scene.instances.iter().position(|i| i.placed.kind == ObjectKind::Creature && i.attach.is_none()) else { return false };
    v.scene.set_animation(body, &[name])
}
