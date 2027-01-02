//! Running scripts as the server does (CVirtualMachine::RunScript, through
//! ): a script by its resref, resolved through the module's resources, run for an
//! object (OBJECT_SELF, valid); an empty name or a missing script runs nothing. Engine
//! functions are answered by `host` over the server's state. Scripts an engine function runs
//! (ExecuteScript) run inside the caller's, sharing its instruction budget; stored actions
//! (DelayCommand, AssignCommand) go on the event queue as script situations and resume later
//! with the object they're for as OBJECT_SELF.
//!
//! What the simulation doesn't model stops the script with "not modelled" (the routine is
//! counted), unless an observer answers instead - the replay feeds the recorded answer, so a
//! script runs on to compare its other calls.
//!
//! The events the queue delivers (`Runner::deliver`) and the objects' AI updates (spawn and
//! heartbeat scripts) are here too; `Runner::frame` is one CServerAIMaster::UpdateState.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use tsl_formats::ResType;
use tsl_nwscript::commands::{INVALID, kind};
use tsl_nwscript::ncs::{CODE_START, Ncs};
use tsl_nwscript::nss::Definitions;
use tsl_nwscript::vm::{self, StoredAction, Value, Vm, VmError};

use crate::events::{self, Data, Event, ScriptEvent, Situation, script_event};
use crate::server::{Server, area_script, module_script};

/// A host error code for "not modelled" (the script stops as on an engine function failure).
pub const NOT_MODELLED: i32 = -0x7f00;

/// The compiled scripts, by resref (a missing one is remembered as missing).
pub struct Scripts {
    pub defs: Definitions,
    cache: HashMap<String, Option<Rc<Ncs>>>,
}

impl Scripts {
    pub fn new(defs: Definitions) -> Scripts {
        Scripts { defs, cache: HashMap::new() }
    }

    /// The script `name` (.ncs) as the module's resources have it.
    pub fn get(&mut self, server: &Server, name: &str) -> Option<Rc<Ncs>> {
        let name = name.to_ascii_lowercase();
        if let Some(found) = self.cache.get(&name) {
            return found.clone();
        }
        let ncs = server.resman.read(&name, ResType(2010)).ok().flatten().and_then(|bytes| Ncs::decode(&bytes).ok()).map(Rc::new);
        self.cache.insert(name, ncs.clone());
        ncs
    }

    /// Forgets the scripts (a new module's resources).
    pub fn clear(&mut self) {
        self.cache.clear();
    }

    pub fn name(&self, routine: u16) -> &str {
        self.defs.functions.get(routine as usize).map_or("?", |f| f.name.as_str())
    }
}

/// The definitions from the install's nwscript.nss (in its BIFs).
pub fn definitions(game: &std::path::Path) -> Result<Definitions, String> {
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<std::path::PathBuf, Definitions>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = game.to_path_buf();
    if let Ok(guard) = cache.lock()
        && let Some(defs) = guard.get(&key)
    {
        return Ok(defs.clone());
    }
    let install = tsl_formats::install::Install::open(game).map_err(|e| e.to_string())?;
    let source = install.bif_resource("nwscript", ResType(2009)).map_err(|e| e.to_string())?.ok_or("no nwscript.nss in the BIFs")?;
    let defs = Definitions::parse(&String::from_utf8_lossy(&source))?;
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, defs.clone());
    }
    Ok(defs)
}

/// An engine function's answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// The values it pushes (none for a void function).
    Push(Vec<Value>),
    /// The simulation doesn't model it (why).
    NotModelled(&'static str),
    /// The handler fails with this code (the script stops).
    Fail(i32),
}

/// A run starting: a script from its start or a stored action resuming.
#[derive(Clone, Debug)]
pub struct RunInfo {
    pub script: String,
    pub self_object: u32,
    /// The resume point (without the header): 0 for a script from its start.
    pub start: usize,
    pub depth: u32,
}

/// Something watching the runs (a log, the replay).
pub trait Observer {
    fn run_started(&mut self, _run: &RunInfo) {}
    fn run_ended(&mut self, _run: &RunInfo, _result: &Result<(), VmError>) {}
    /// An engine call the simulation answered `ours` (arguments in parameter order); the
    /// answer the script gets (the replay may give the recorded one instead).
    fn call(&mut self, _routine: u16, _name: &str, _args: &[Value], ours: Answer) -> Answer {
        ours
    }
    /// Whether to run a script ExecuteScript asks for (the replay follows the recording).
    fn nested(&mut self, _script: &str) -> bool {
        true
    }
    /// Before a call to `routine` that picks a talent with rand (GetCreatureTalentBest /
    /// Random): the talent the game's call returned, as (type, id), when the recording's later
    /// calls on it tell (the replay: GetTypeFromTalent / GetIdFromTalent on the returned value).
    fn recorded_talent(&mut self, _routine: u16) -> Option<(Option<i32>, Option<i32>)> {
        None
    }
}

/// No observer: not-modelled routines stop their scripts.
pub struct Quiet;

impl Observer for Quiet {}

/// For running the world without the game (redemption, the walk tests): a routine the
/// simulation doesn't model answers its return type's empty value (0, 0.0, "", OBJECT_INVALID
/// a new engine structure, nothing) instead of stopping the script, and is counted.
pub struct Lenient {
    returns: Vec<tsl_nwscript::Type>,
    pub answered: BTreeMap<String, u64>,
}

impl Lenient {
    pub fn new(defs: &Definitions) -> Lenient {
        Lenient { returns: defs.functions.iter().map(|f| f.returns).collect(), answered: BTreeMap::new() }
    }
}

impl Observer for Lenient {
    fn call(&mut self, routine: u16, name: &str, _args: &[Value], ours: Answer) -> Answer {
        use tsl_nwscript::Type;
        let Answer::NotModelled(_) = ours else { return ours };
        *self.answered.entry(name.to_string()).or_default() += 1;
        Answer::Push(match self.returns.get(routine as usize) {
            Some(Type::Int) => vec![Value::Int(0)],
            Some(Type::Float) => vec![Value::Float(0.0)],
            Some(Type::String) => vec![Value::String(String::new())],
            Some(Type::Object) => vec![Value::Object(INVALID)],
            Some(Type::Vector) => vec![Value::Float(0.0); 3],
            Some(Type::Engine(k)) => vec![Value::Engine(*k, 0)],
            _ => Vec::new(),
        })
    }
}

/// Engine structures the scripts hold (handles are 1-based; 0 is a new default one).
#[derive(Clone, Debug, PartialEq)]
pub enum Engine {
    /// An effect: a copy of a creature's (GetFirstEffect) or a new default one.
    Effect(Box<tsl_rules::game_effect::GameEffect>),
    Event(ScriptEvent),
    Location { position: [f32; 3], orientation: [f32; 3] },
    /// A talent (CScriptTalent): its type and id, and for a spell an item gave the item and the
    /// property's index in its active list (OBJECT_INVALID and -1 as constructed); MultiClass
    /// (+8: 0 as constructed, as TalentSpell leaves it; the talent choice's 0xff, 0xfe for a
    /// spell-like ability, a class slot for a power), CasterLevel and MetaType (
    /// 0xff).
    Talent { kind: i32, id: i32, item: u32, property: i32, class: u8, caster_level: u8, meta: u8 },
}

/// The engine structure kinds.
pub const ENGINE_EFFECT: u8 = 0;
pub const ENGINE_EVENT: u8 = 1;
pub const ENGINE_LOCATION: u8 = 2;
pub const ENGINE_TALENT: u8 = 3;

impl Stats {
    /// A run of `script` on `object` stopped with error `code`: its name is kept (the first four distinct ones of the code).
    pub fn note_error_script(&mut self, code: i32, script: &str, object: u32) {
        let names = self.error_scripts.entry(code).or_default();
        let name = format!("{script} on {object:#x}");
        if names.len() < 4 && !names.contains(&name) {
            names.push(name);
        }
    }
}

/// Counts of what ran.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub runs: u64,
    pub calls: u64,
    /// Routines not modelled, by name: how many calls.
    pub not_modelled: BTreeMap<String, u64>,
    /// Why, by name: each distinct reason a routine answered "not modelled" with (the first four), for the viewer's
    /// "routines not modelled" line.
    pub not_modelled_why: BTreeMap<String, Vec<&'static str>>,
    /// Runs that stopped with an error, by code.
    pub errors: BTreeMap<i32, u64>,
    /// Which scripts those were, by code: the first four distinct "script on object" (the viewer's "script_error" line names them: -93 is
    /// the VM's instruction limit, MAX_INSTRUCTIONS, and a bare count says which script ran away).
    pub error_scripts: BTreeMap<i32, Vec<String>>,
    pub missing_scripts: BTreeMap<String, u64>,
    /// Actions run whose handler isn't modelled, by type.
    pub actions_not_modelled: BTreeMap<u32, u64>,
    /// Action* calls whose nodes the simulation doesn't plan (answered void, nothing added).
    pub unplanned_actions: BTreeMap<String, u64>,
    /// How moves to a point ended, by `walk::Stop`.
    pub move_stops: BTreeMap<String, u64>,
    /// The pathfinder refusing a request outright (`step` its Checked error): the game's
    /// has no such answer, so each one is a gap in our model, not a no-path.
    pub planner_refusals: u64,
    /// The path requests' steps: how many, how many ended the request
    /// in no path, how many path points' links they worked out and asked for again (walkmesh's `Planner::links`)
    /// and the wall time they took (the only figure here a machine decides).
    pub path_steps: u64,
    pub path_steps_failed: u64,
    pub path_links_computed: u64,
    pub path_links_replayed: u64,
    pub path_micros: u64,
    /// Engine calls the standalone engine functions make that the simulation doesn't model
    /// (AIUpdate's, ai_update.rs), by name.
    pub engine_not_modelled: BTreeMap<String, u64>,
    /// The reason the handler that just answered 3 gave (`InteractWorld::refused`), for
    /// `action_log::failed` to take.
    pub action_why: Option<String>,
    /// What a handler's call found before it refused (`InteractWorld::refused` adds it to the
    /// reason): RunUnequip's item taken off for a creature without a client.
    pub action_detail: Option<String>,
    /// How often each line of the action log has come (`action_log::note_keyed`).
    pub action_seen: BTreeMap<(u32, u32, u64), u32>,
    /// What each party member's queue was last seen doing (`action_log::watch`).
    pub action_watch: BTreeMap<u32, crate::action_log::Watch>,
    /// The scripts running now (name, self object), innermost last: the action log names the one
    /// that cleared a queue.
    pub scripts_running: Vec<(String, u32)>,
}

/// The server with its scripts, runs and engine structures.
pub struct Runner {
    pub server: Server,
    /// as the RunScript wrapper leaves it: 1.0 once a script whose name
    /// holds "a_createhk47" ran (tsl-render's client_input `Globals::hold`: ProcessInput does nothing
    /// while it is above 0); the viewer takes it.
    pub input_hold: f32,
    pub scripts: Scripts,
    pub engine: Vec<Engine>,
    pub stats: Stats,
    /// Each run, when logging: (depth, script, self, start, result).
    pub log: Option<Vec<String>>,
    pub(crate) depth: u32,
    /// creaturespeed.2da (SetMovementRate's table).
    pub speeds: Option<tsl_formats::twoda::TwoDA>,
    /// tsl-dialogue, when plugged in: what action 0x18 (start a conversation) does.
    pub conversations: Option<Box<dyn crate::run::Conversations>>,
    /// Doors whose open or close animation is playing, and when its "door" event comes (the
    /// door's walkmesh state follows then: `run::DOOR_SWING_MS`).
    pub swinging: Vec<(u32, (u32, u32))>,
    /// Replaying a recording: the scripts actions would run (ActionDoCommand's, a door's
    /// OnOpen, k_def_pathfail01) wait for the recording to run them, and conversations for its
    /// dialogue.
    pub hold_scripts: bool,
    /// Replaying a recording with `A` lines: the game's attacks the rounds follow (fight.rs).
    pub fights: Option<crate::fight::Fights>,
    /// Replaying: the scripts the simulation's own code asked to run for an object (its
    /// OnCombatRoundEnd, OnAttacked, ...) that wait for the recording's run of them, with when
    /// they were asked. The game runs them at once, inside the code that asked: until the
    /// recording's run comes, the object isn't idle (`run::update_actions`).
    pub held: Vec<(u32, String, (u32, u32))>,
    /// Replaying: the talent the game's GetCreatureTalentBest / Random returned, as (type, id),
    /// for the call being answered (`Observer::recorded_talent`): the pick is rand's, and
    /// rand's seed is the game's only at attacks, so the simulation picks the game's talent.
    pub talent_hint: Option<(Option<i32>, Option<i32>)>,
    /// Replaying: rand's seed the next top-level run starts on (the game's, found from the
    /// run's own draws: replay.rs `seed`).
    pub pending_seed: Option<u32>,
    /// When kept: every attack the rounds resolved, as a recording's `A` line has it (the
    /// attacker, target and rand's seed around ResolveAttack).
    pub attack_log: Option<Vec<tsl_nwscript::scriptlog::Attack>>,
    pub transitions: Vec<crate::transition::Destination>,
    /// The player and the party members count as steered by the client:
    /// their moves are WalkUpdateLocation_QuickWalk's, run by UpdateState's quick walks, as
    /// TestObjectVisible makes them in the game for the player's own creature and any
    /// party member. Off: only creatures `steer` set walk that way.
    pub steer_party: bool,
    /// Monotonic generation bumped when any creature's steered/party-member flag changes,
    /// letting `SimMaster::quick_walks` cache steered IDs per AI level without O(N^2) scans.
    pub(crate) steered_gen: u64,
    /// Cached `ranges.2da` `TrapRadius` (`PrimaryRange`) so walking steps don't re-parse 2DA tables.
    pub(crate) trap_radius: Option<f32>,
    /// Cached `appearance.2da` `DisableInjuredAnim` flag by `appearance_type`.
    pub(crate) injured_anim_disabled: HashMap<u16, bool>,
    /// The encounters run (`encounters.rs`): they join the AI lists and spawn their creatures.
    /// Off by default, so the recorded replays keep the AI lists they were calibrated on.
    pub encounters: bool,
    /// AIUpdate runs the creature's combat script (slot 6, ScriptEndRound) every 3 s of combat.
    /// None: it follows `live`, on in the standalone engine and off in a replay (the recorded fights keep their
    /// calibration); `TSL_SIM_COMBAT_SCRIPT` (0, off or false: off; anything else: on) or `enable_combat_script`
    /// and `disable_combat_script` decide. What the droids it sends after the player cost used to be what kept it
    /// off, each failing path search a quarter of a second a frame ("What a
    /// search that cannot finish costs").
    pub combat_script: Option<bool>,
}

/// `Runner::steer_party`'s default: on
/// because the game's TestObjectVisible steers the player and the party; the
/// tours, the arena and the slice replay the same both ways, which shows nothing got worse, not
/// that this is better.
pub const STEER_PARTY: bool = true;

impl Runner {
    /// Whether the simulation runs the world's fights itself (the standalone engine: the encounters
    /// are on and no recording of the game's fights is replayed). A creature's combat records
    /// (the last attacker, damager and hostile actor, the last weapon, the last force power's
    /// result) never written are then what the game's constructors leave: a replay's game had
    /// fights the simulation doesn't run, and there the answer is left to it.
    pub fn live(&self) -> bool {
        self.encounters && self.fights.is_none() && !self.hold_scripts
    }

    /// Whether AIUpdate runs the combat script: `combat_script` where it says, else
    /// whether the simulation runs the world's fights itself (`live`).
    pub fn combat_script_on(&self) -> bool {
        self.combat_script.unwrap_or_else(|| self.live())
    }

    pub fn new(server: Server, defs: Definitions) -> Runner {
        let speeds = server.resman.read("creaturespeed", tsl_formats::ResType(2017)).ok().flatten().and_then(|b| tsl_formats::twoda::TwoDA::parse(&b).ok());
        Runner {
            server,
            scripts: Scripts::new(defs),
            engine: Vec::new(),
            stats: Stats::default(),
            log: None,
            depth: 0,
            speeds,
            conversations: Some(Box::new(crate::dialogue::SimConversations)),
            swinging: Vec::new(),
            hold_scripts: false,
            fights: None,
            held: Vec::new(),
            talent_hint: None,
            pending_seed: None,
            attack_log: None,
            transitions: Vec::new(),
            steer_party: STEER_PARTY,
            steered_gen: 0,
            trap_radius: None,
            injured_anim_disabled: HashMap::new(),
            encounters: false,
            combat_script: std::env::var("TSL_SIM_COMBAT_SCRIPT").ok().map(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no")),
            input_hold: 0.0,
        }
    }

    pub fn engine_value(&self, handle: u32) -> Option<&Engine> {
        self.engine.get((handle as usize).checked_sub(1)?)
    }

    pub fn new_engine(&mut self, e: Engine) -> u32 {
        self.engine.push(e);
        self.engine.len() as u32
    }

    /// RunScript(name, self, 1): nothing for an empty name or a script that isn't there.
    /// Returns the script's int result if it left one (a StartingConditional).
    pub fn run_script(&mut self, name: &[u8], self_object: u32, observer: &mut dyn Observer) -> Option<Result<(), VmError>> {
        // : a name with "a_createhk47" in it holds the client's input off.
        if tsl_nwscript::commands::vm_structs::run_script_holds_input(name) {
            self.input_hold = 1.0;
        }
        let name = String::from_utf8_lossy(name).to_ascii_lowercase();
        if name.is_empty() {
            return None;
        }
        // Defer Visas Marr's `853NIH` Ravager cutscene (`k_align_movie`) until the Exile has
        // arrived on Telos (`201tel` or any post-Peragus planetary hub). Reaching >= 75 LS /
        // <= 25 DS during Peragus, Harbinger, or the initial `003ebo` hyperspace flight would
        // otherwise yank the player out mid-cutscene and interrupt Kreia's `003ebo` intro.
        // Leaving `000_Event_Movie == 0` ensures the cutscene triggers cleanly once on the very
        // next alignment shift after reaching Telos.
        if name == "k_align_movie" && !crate::load::has_arrived_on_telos(self) {
            crate::module_change::note(
                self,
                "visas-gate: deferred k_align_movie (853NIH) until after Telos arrival".into(),
            );
            return Some(Ok(()));
        }
        if matches!(name.as_str(), "pr_epi_use" | "pr_kmed_use") {
            let dlg = self
                .server
                .area
                .as_ref()
                .and_then(|a| a.get(tsl_world::ObjectId(self_object)))
                .and_then(|t| match t {
                    crate::area::Thing::Placeable(p) => {
                        let end = p.conversation.iter().position(|&b| b == 0).unwrap_or(16);
                        std::str::from_utf8(&p.conversation[..end])
                            .ok()
                            .map(|s| s.trim().to_ascii_lowercase())
                            .filter(|s| !s.is_empty())
                    }
                    _ => None,
                });
            let pc = self
                .server
                .state(self_object)
                .map(|s| s.records.used_by)
                .filter(|&id| id != INVALID)
                .or_else(|| crate::disturbances::exile_pc(self))
                .unwrap_or(INVALID);
            if let Some(dlg_resref) = dlg
                && pc != INVALID
            {
                let mut args = vec![
                    Value::Object(pc),
                    Value::String(dlg_resref),
                    Value::Int(0),
                    Value::Int(0),
                    Value::Int(0),
                ];
                args.extend((0..6).map(|_| Value::String(String::new())));
                args.extend([Value::Int(0), Value::Int(-1), Value::Int(-1), Value::Int(0)]);
                let _ = self.action_call(self_object, "ActionStartConversation", &args, None);
            }
            return Some(Ok(()));
        }
        if crate::disturbances::run_custom_object_script(self, &name, self_object, observer)
            || crate::phase_a::run_custom_object_script(self, &name, self_object)
            || crate::phase_b::run_custom_object_script(self, &name, self_object)
            || crate::phase_c::run_custom_object_script(self, &name, self_object)
            || crate::phase_d::run_custom_object_script(self, &name, self_object)
            || crate::telos_ambush::run_custom_object_script(self, &name, self_object)
            || crate::telos_tsf_dispatch::run_custom_object_script(self, &name, self_object)
            || crate::citadel_hangar_shop::run_custom_object_script(self, &name, self_object)
            || crate::citadel_offgrid_rooms::run_custom_object_script(self, &name, self_object)
            || crate::onderon_diplomat::run_custom_object_script(self, &name, self_object)
            || crate::polar_vision::run_custom_object_script(self, &name, self_object)
            || crate::telos_surface_politics::run_custom_object_script(self, &name, self_object)
            || crate::midgame_factions::run_custom_object_script(self, &name, self_object)
            || crate::korriban_echoes::run_custom_object_script(self, &name, self_object)
            || crate::dantooine_politics::run_custom_object_script(self, &name, self_object)
            || crate::resonance_cascades::run_custom_object_script(self, &name, self_object)
            || crate::telos_palindrome::run_custom_object_script(self, &name, self_object)
            || crate::kreia_telepathy::run_custom_object_script(self, &name, self_object)
            || crate::cycles_echoes::run_custom_object_script(self, &name, self_object)
            || crate::dual_companions::run_custom_object_script(self, &name, self_object)
            || crate::peragus_cafeteria::run_custom_object_script(self, &name, self_object)
        {
            return Some(Ok(()));
        }
        let Some(ncs) = self.scripts.get(&self.server, &name) else {
            *self.stats.missing_scripts.entry(name).or_default() += 1;
            return None;
        };
        if self.depth == 0 {
            crate::listen::top_level_run(self, name.as_bytes(), self_object);
        }
        // TSL_SCRIPT_TRACE: every script run by name, with its object and the world time.
        static SCRIPT_TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *SCRIPT_TRACE.get_or_init(|| std::env::var_os("TSL_SCRIPT_TRACE").is_some()) {
            eprintln!("script {name} on {self_object:#x} at {:?} (depth {})", self.server.clock.world_time(), self.depth);
        }
        let top_level = self.depth == 0;
        let t_script = top_level.then(std::time::Instant::now);
        let script_name_copy = if top_level { Some(name.clone()) } else { None };
        let info = RunInfo { script: name, self_object, start: 0, depth: self.depth };
        let res = self.execute(&ncs, info, None, observer, 0).0;
        if let Some(t0) = t_script {
            let ms = t0.elapsed().as_secs_f32() * 1000.0;
            crate::ai_update::update_sim_frame_telemetry(|t| {
                t.script_ms += ms;
                t.script_calls = t.script_calls.saturating_add(1);
                if ms >= 0.5
                    && let Some(ref sname) = script_name_copy
                {
                    t.record_slow_script(ms, sname);
                }
            });
        }
        Some(res)
    }

    /// Clears per-module transient runner caches/IDs on module transition so object IDs
    /// recycled in the next module never alias stale doors, script bytecode, or engine handles.
    pub fn clear_module_transient(&mut self) {
        self.scripts.clear();
        self.swinging.clear();
        self.held.clear();
        self.transitions.clear();
        self.engine.clear();
    }

    /// Resumes a stored script situation for `self_object` (RunScriptSituation).
    pub fn run_situation(&mut self, situation: &Situation, self_object: u32, observer: &mut dyn Observer) -> Option<Result<(), VmError>> {
        let ncs = match &situation.code {
            Some(code) => {
                let mut file = b"NCS V1.0\x42".to_vec();
                file.extend(((code.len() + CODE_START) as u32).to_be_bytes());
                file.extend_from_slice(code);
                Rc::new(Ncs::decode(&file).ok()?)
            }
            None => self.scripts.get(&self.server, &situation.script)?,
        };
        let start = situation.action.resume_at.checked_sub(CODE_START)?;
        let info = RunInfo { script: situation.script.clone(), self_object, start, depth: self.depth };
        Some(self.execute(&ncs, info, Some(&situation.action), observer, 0).0)
    }

    /// Runs code for an object: from its start, or from a stored action. `executed` is the
    /// instruction count it starts from (a script run inside another carries it on); the
    /// result and the count it ended at.
    pub(crate) fn execute(&mut self, ncs: &Rc<Ncs>, info: RunInfo, action: Option<&StoredAction>, observer: &mut dyn Observer, executed: u32) -> (Result<(), VmError>, u32) {
        observer.run_started(&info);
        if info.depth == 0
            && let Some(seed) = self.pending_seed.take()
        {
            self.server.rand_seed = seed;
        }
        self.stats.runs += 1;
        let line = self.log.as_mut().map(|log| {
            let start = if info.start == 0 { String::new() } else { format!(" from {}", info.start) };
            log.push(format!("{}{} for {:#x}{start}", "  ".repeat(info.depth as usize), info.script, info.self_object));
            log.len() - 1
        });
        if (self.depth as usize) >= tsl_nwscript::vm::MAX_RETURNS {
            let err = VmError::Overflow;
            *self.stats.errors.entry(err.code()).or_default() += 1;
            self.stats.note_error_script(err.code(), &info.script, info.self_object);
            observer.run_ended(&info, &Err(err));
            return (Err(err), executed);
        }
        let mut vm = Vm::new(ncs).with_self(info.self_object).with_return_depth(self.depth as usize);
        vm.set_instructions_executed(executed);
        self.depth += 1;
        self.stats.scripts_running.push((info.script.clone(), info.self_object));
        let mut host = crate::host::Host { runner: self, observer, script: info.script.clone(), self_object: info.self_object, ncs: ncs.clone() };
        let result = match action {
            Some(action) => vm.run_action(action, &mut host),
            None => vm.run(&mut host),
        };
        let count = vm.instructions_executed();
        self.stats.scripts_running.pop();
        self.depth -= 1;
        if let Err(e) = result {
            *self.stats.errors.entry(e.code()).or_default() += 1;
            self.stats.note_error_script(e.code(), &info.script, info.self_object);
        }
        if let (Some(log), Some(line), Err(e)) = (self.log.as_mut(), line, result) {
            let outcome = match e {
                VmError::Engine(NOT_MODELLED) => " (stopped: not modelled)".to_string(),
                e => format!(" ({e})"),
            };
            log[line].push_str(&outcome);
        }
        observer.run_ended(&info, &result);
        (result, count)
    }

    /// Queues a signal (a CScriptEvent) for an object, due now (SignalEvent's AddEventDeltaTime
    /// (0, 0, caller, object, 10, event)).
    pub fn signal(&mut self, caller: u32, object: u32, event: ScriptEvent) {
        let s = &mut self.server;
        s.events.add_delta(&s.clock, 0, 0, caller, object, events::kind::SIGNAL_EVENT, Data::Script(event));
    }

    /// A bullet of the minigame hit an object (107PER's turret: CScriptEvent of type 0xb, its integer 0 the
    /// bullet's damage, AddEventDeltaTime(0, 0, object, object, 10, event)): the object's user-defined script runs with the
    /// damage as the event number (107PER's k_sith_damage applies it as EffectDamage).
    pub fn signal_bullet_damage(&mut self, object: u32, damage: i32) {
        let event = ScriptEvent { integers: vec![damage], ..ScriptEvent::new(script_event::USER_DEFINED) };
        self.signal(object, object, event);
    }

    /// The script events a creature's subarea change posts (tsl-sim's `subarea`:
    /// AddEventDeltaTime(0, 0, the creature, the subarea, 10, a CScriptEvent of the type whose
    /// object 0 is the creature)), queued in order. An event whose type was never set (a
    /// creature outside the party at a door or transition trigger) does nothing here.
    pub fn post_subarea_events(&mut self, events: &[crate::subarea::SubareaEvent]) {
        for e in events {
            let Some(kind) = e.event.number() else { continue };
            let event = ScriptEvent { objects: vec![e.creature.0], ..ScriptEvent::new(kind) };
            self.signal(e.creature.0, e.subarea.0, event);
        }
    }

    /// Hands an event to its object, as UpdateState does: the module's and the area's own
    /// handlers, any other object's EventHandler. An object that no longer exists drops it.
    /// Every kind goes to its handler's lift (tsl-events): a creature's through
    /// creature_events.rs, every other object's through event_handlers.rs.
    pub fn deliver(&mut self, event: Event, observer: &mut dyn Observer) {
        let object = event.object;
        let is_dialogue_signal = matches!(&event.data, Data::Script(se) if se.kind == events::script_event::DIALOGUE);
        let Some(k) = self.object_kind(object) else {
            if is_dialogue_signal && self.server.dialogue.action_conversation && crate::dialogue::running(self).is_none() {
                self.server.dialogue.action_conversation = false;
                crate::dialogue::set_gui_state(self, 0, format!("dialogue event target {object:#x} gone before delivery"));
            }
            return;
        };
        if k != kind::CREATURE {
            crate::event_handlers::deliver(self, event, k, observer);
            if is_dialogue_signal && self.server.dialogue.action_conversation && crate::dialogue::running(self).is_none() {
                self.server.dialogue.action_conversation = false;
                crate::dialogue::set_gui_state(self, 0, format!("dialogue event on {object:#x} completed without BeginConversation"));
            }
            return;
        }
        // A creature's events go through CSWSCreature::EventHandler's lift (creature_events.rs);
        // the ones whose data it can't read come back.
        let Some(event) = crate::creature_events::deliver(self, event, observer) else {
            if is_dialogue_signal && self.server.dialogue.action_conversation && crate::dialogue::running(self).is_none() {
                self.server.dialogue.action_conversation = false;
                crate::dialogue::set_gui_state(self, 0, format!("creature dialogue event on {object:#x} completed without BeginConversation"));
            }
            return;
        };
        match (event.kind, event.data) {
            // The combat deliveries (combat.rs) the lift doesn't take: an on-hit effect on the
            // attacker itself (the simulation's AI event 19 carries an effect, not the game's
            // impact record).
            (events::kind::APPLY_EFFECT, Data::Effect(e)) => crate::combat::apply_effect_event(self, event.caller, object, *e, observer),
            (events::kind::ON_MELEE_ATTACKED, _) => crate::combat::attacked_event(self, event.caller, object, observer),
            (events::kind::REMOVE_EFFECT, Data::Effect(e)) => crate::script_misc::remove_effect_event(self, object, *e, observer),
            (crate::combat::EVENT_ITEM_ON_HIT, Data::Effect(e)) => crate::combat::apply_effect_event(self, event.caller, object, *e, observer),
            (events::kind::FEEDBACK_MESSAGE, Data::Message(m)) => crate::combat::deliver_combat_message(self, event.caller, object, &m),
            _ => {}
        }
    }

    /// The script a CScriptEvent would run on an object (nothing run, nothing set).
    pub fn signal_script(&self, object: u32, e: &ScriptEvent) -> Option<String> {
        let s = &self.server;
        let k = self.object_kind(object)?;
        let script = match k {
            kind::MODULE => s.module.scripts[match e.kind {
                script_event::HEARTBEAT => module_script::HEARTBEAT,
                script_event::USER_DEFINED => module_script::USER_DEFINED,
                script_event::MODULE_LOAD => module_script::MODULE_LOAD,
                script_event::MODULE_START => module_script::MODULE_START,
                script_event::CLIENT_ENTER => module_script::CLIENT_ENTER,
                script_event::CLIENT_LEAVE => module_script::CLIENT_LEAVE,
                script_event::ACQUIRE_ITEM => module_script::ACQUIRE_ITEM,
                script_event::LOSE_ITEM => module_script::LOSE_ITEM,
                _ => return None,
            }]
            .clone(),
            kind::AREA => s.area_header.scripts[match e.kind {
                script_event::HEARTBEAT => area_script::HEARTBEAT,
                script_event::USER_DEFINED => area_script::USER_DEFINED,
                script_event::ENTERED => area_script::ENTER,
                script_event::EXITED => area_script::EXIT,
                _ => return None,
            }]
            .clone(),
            _ => self.object_script_slot(object, k, e.kind)?,
        };
        Some(String::from_utf8_lossy(&script).to_ascii_lowercase())
    }

    /// An object's script for a CScriptEvent type, by its class.
    fn object_script_slot(&self, object: u32, k: u8, event: u16) -> Option<Vec<u8>> {
        use crate::area::Thing;
        let area = self.server.area.as_ref()?;
        let thing = area.get(tsl_world::ObjectId(object))?;
        let index = match (k, event) {
            // Creatures: ScriptHeartbeat, OnNotice, SpellAt, Attacked, Damaged, Disturbed,
            // EndRound, Dialogue, Spawn, Rested, Death, UserDefine, OnBlocked, EndDialogue.
            (kind::CREATURE, script_event::PERCEPTION) => 1,
            (kind::CREATURE, script_event::SPELL_CAST_AT) => 2,
            (kind::CREATURE, script_event::DIALOGUE) => 7,
            (kind::CREATURE, script_event::USER_DEFINED) => 11,
            (kind::CREATURE, script_event::DISTURBED) => 5,
            (kind::CREATURE, script_event::BLOCKED) => 12,
            (kind::TRIGGER, script_event::HEARTBEAT) => 0,
            (kind::TRIGGER, script_event::ENTERED) => 1,
            (kind::TRIGGER, script_event::EXITED) => 2,
            (kind::TRIGGER, script_event::USER_DEFINED) => 3,
            // Trigger: HeartbeatEnter, Exit, UserDefine, TrapTriggered, Disarm, OnClick.
            (kind::TRIGGER, script_event::CLICKED) => 6,
            (kind::STORE, script_event::OPEN_STORE) => {
                return match thing {
                    Thing::Store(st) => Some(st.on_open_store.clone()),
                    _ => None,
                };
            }
            _ => return self.user_defined_slot(thing, event),
        };
        match thing {
            Thing::Creature(c) => c.data.scripts.get(index).cloned(),
            Thing::Trigger(t) => t.scripts.get(index).cloned(),
            _ => None,
        }
    }

    /// Doors' and placeables' user-defined scripts (their OnUserDefined slot), a door's OnClick,
    /// OnFailToOpen, OnLock, OnUnlock and OnTrapTriggered.
    fn user_defined_slot(&self, thing: &crate::area::Thing, event: u16) -> Option<Vec<u8>> {
        use crate::area::Thing;
        let label = match event {
            script_event::USER_DEFINED => "OnUserDefined",
            script_event::CLICKED => "OnClick",
            script_event::FAIL_TO_OPEN => "OnFailToOpen",
            script_event::LOCK => "OnLock",
            script_event::UNLOCK => "OnUnlock",
            script_event::TRAP_TRIGGERED => "OnTrapTriggered",
            script_event::USED => "OnUsed",
            _ => return None,
        };
        match thing {
            Thing::Door(d) => tsl_world::door::SCRIPTS.iter().position(|&l| l == label).and_then(|i| d.scripts.get(i).cloned()),
            Thing::Placeable(p) => tsl_world::placeable::SCRIPTS.iter().position(|&l| l == label).and_then(|i| p.scripts.get(i).cloned()),
            _ => None,
        }
    }

    /// The object's type byte: the module, the area, an object of the area, an item anywhere.
    pub fn object_kind(&self, id: u32) -> Option<u8> {
        let s = &self.server;
        if s.state(id).is_some_and(|st| st.destroyed) {
            return None;
        }
        if id == s.module.id {
            return Some(kind::MODULE);
        }
        if id == s.area_id() && id != INVALID {
            return Some(kind::AREA);
        }
        let area = s.area.as_ref()?;
        if let Some(thing) = area.get(tsl_world::ObjectId(id)) {
            return Some(crate::host::thing_kind(thing));
        }
        crate::host::find_item(s, id).map(|_| kind::ITEM)
    }

    /// DestroyObject's event: gone from the area, the AI lists and the tag table. A door or placeable
    /// takes its static bounding box with it (CSWSPlaceable::RemoveFromArea, CSWSDoor::RemoveFromArea
    /// : RemoveStaticBoundingBox), or the box stays as an id with no object that every walk refuses.
    pub fn destroy(&mut self, id: u32) {
        // CSWSObject::~CSWSObject: delete m_pDialog (~CSWSDialog -> Cleanup ->
        // CloseDialog) before removing the object from the area so Cleanup sees the owner,
        // restores AI level, stops sound, leaves all participants, and closes the GUI dialog.
        crate::dialogue::destroy_object(self, id);
        let had_dialog_action = self
            .server
            .state(id)
            .is_some_and(|st| st.actions.nodes.iter().any(|n| n.kind == tsl_nwscript::commands::actions::kind::DIALOG_OBJECT));
        let s = &mut self.server;
        if let Some(area) = s.area.as_mut() {
            // A door's or placeable's RemoveFromArea takes its static box
            // and its walkmeshes go with the object. The box goes for any
            // id (a stale box names an id with no object, which every walk refuses).
            area.remove_static_box(tsl_world::ObjectId(id));
            area.walkmeshes.remove(&tsl_world::ObjectId(id));
            area.door_outlines.remove(&tsl_world::ObjectId(id));
            area.objects.remove(&tsl_world::ObjectId(id));
            area.list.retain(|&o| o.0 != id);
        }
        s.ai.remove(id);
        s.module.tags.remove(id);
        let st = s.state_mut(id);
        st.destroyed = true;
        st.actions.nodes.clear();
        if had_dialog_action && self.server.dialogue.gui_state != 0 && crate::dialogue::running(self).is_none() {
            crate::dialogue::set_gui_state(self, 0, format!("DestroyObject of caller {id:#x} with queued DIALOG_OBJECT"));
        }
    }

    /// A creature's OnSpawn before anything else happens to it (EventHandler's
    /// SpawnInHeartbeatPerception(0) for a creature not yet spawned).
    pub(crate) fn ensure_spawned(&mut self, id: u32, observer: &mut dyn Observer) {
        if self.server.state(id).is_some_and(|s| !s.spawned) {
            self.spawn_in(id, false, observer);
        }
    }

    /// CSWSCreature::SpawnInHeartbeatPerception: a creature not yet spawned runs
    /// OnSpawn, and then (as with `heartbeat`, when its interval has passed) its heartbeat
    /// unless dead; the next interval is 3000 + rand % 1200 ms. Then its perception
    /// (`perception::spawn_in`).
    pub fn spawn_in(&mut self, id: u32, heartbeat: bool, observer: &mut dyn Observer) {
        let now = self.server.clock.world_time().unwrap_or((0, 0));
        if self.server.area.as_ref().and_then(|a| a.creature(tsl_world::ObjectId(id))).is_none() {
            return;
        }
        let (spawned, last_heartbeat, heartbeat_interval) = {
            let st = self.server.state_mut(id);
            (st.spawned, st.last_heartbeat, st.heartbeat_interval)
        };
        let since = self.server.clock.since(last_heartbeat);
        let due_heartbeat = (heartbeat && heartbeat_interval <= since) || !spawned;
        let run_beat = due_heartbeat && (!spawned || last_heartbeat.1 != 0);
        // Capture dead state before OnSpawn (preserving exact original order).
        let dead = if run_beat { self.get_dead(id) } else { false };
        if !spawned {
            let spawn = self
                .server
                .area
                .as_ref()
                .and_then(|a| a.creature(tsl_world::ObjectId(id)))
                .map(|c| c.data.scripts[8].clone())
                .unwrap_or_default();
            crate::creature_stats::scale_at_spawn(self, id);
            if let Some(area) = self.server.area.as_mut()
                && let Some(crate::area::Thing::Creature(c)) = area.objects.get_mut(&tsl_world::ObjectId(id))
            {
                c.data.creation_script_fired = 1;
            }
            self.run_script(&spawn, id, observer);
        }
        if due_heartbeat {
            if run_beat && !dead {
                let beat = self
                    .server
                    .area
                    .as_ref()
                    .and_then(|a| a.creature(tsl_world::ObjectId(id)))
                    .map(|c| c.data.scripts[0].clone())
                    .unwrap_or_default();
                self.run_script(&beat, id, observer);
            }
            let (next, r) = tsl_nwscript::commands::random::rand_step(self.server.rand_seed);
            self.server.rand_seed = next;
            let st = self.server.state_mut(id);
            st.last_heartbeat = now;
            st.heartbeat_interval = (r % 0x4b0 + 3000) as u32;
        }
        // Then its perception (perception.rs).
        crate::perception::on_spawn_in(self, id, heartbeat, spawned);
        self.server.state_mut(id).spawned = true;
        if let Some(area) = self.server.area.as_mut()
            && let Some(crate::area::Thing::Creature(c)) = area.objects.get_mut(&tsl_world::ObjectId(id))
        {
            c.data.creation_script_fired = 1;
        }
    }

    pub fn force_heartbeat(&mut self, id: u32, observer: &mut dyn Observer) {
        let Some((_, beat, _)) = self.creature_scripts(id) else { return };
        let _ = self.run_script(&beat, id, observer);
        let now = self.server.clock.world_time().unwrap_or((0, 0));
        self.server.state_mut(id).last_heartbeat = now;
    }

    /// A creature's OnSpawn and heartbeat scripts, and whether it's dead.
    pub(crate) fn creature_scripts(&self, id: u32) -> Option<(Vec<u8>, Vec<u8>, bool)> {
        let area = self.server.area.as_ref()?;
        let c = area.creature(tsl_world::ObjectId(id))?;
        Some((c.data.scripts[8].clone(), c.data.scripts[0].clone(), self.get_dead(id)))
    }

    /// The events due now, each to its object (UpdateState's inner loop).
    pub fn run_due_events(&mut self, observer: &mut dyn Observer) {
        loop {
            let now = self.server.clock.world_time().unwrap_or((0, 0));
            let Some(event) = self.server.events.pop_due(&self.server.clock, now) else { break };
            self.deliver(event, observer);
        }
    }

    /// One server frame, CServerExoAppInternal::MainLoop's (tsl-app's `main_loop` over
    /// `app_frame::SimFrame`, call for call): the world timer moves on by `elapsed_us`, then
    /// UpdateState runs (`update_state`), and the rest of MainLoop's calls answer as the
    /// simulation has them (app_frame.rs). The doors that finished swinging are committed after.
    pub fn frame(&mut self, elapsed_us: u64, observer: &mut dyn Observer) {
        self.server.dialogue.frames += 1;
        crate::ai_update::reset_sim_frame_telemetry();
        let t_frame_start = std::time::Instant::now();
        let prof = crate::ai_update::walk_prof_enabled();
        if prof {
            crate::ai_update::walk_prof_reset();
        }
        let tf0 = prof.then(std::time::Instant::now);
        crate::client_update::real_time_passes(self, elapsed_us);
        crate::dialogue::close_finished(self, observer);
        tsl_app::mainloop::main_loop(&mut crate::app_frame::SimFrame::new(self, observer, elapsed_us));
        let tf1 = prof.then(std::time::Instant::now);
        self.commit_doors();
        crate::vfx::sync_area(self);
        crate::action_log::watch(self);
        // The client party's follow movement, when it is on (off unless a caller sets it), with
        // MainLoop's frame time.
        let _ = crate::party_world::client_party_frame(self, (elapsed_us as i32 as f64 / 1_000_000.0) as f32);
        // Not the game's: the log's answer to a dialog state nothing puts back.
        crate::dialogue::watch_gui_state(self);
        crate::dialogue::separate_dialogue_bystanders(self);
        // Fire deferred Post-Kreia True Sith Emperor conversation once Kreia's dialogue closes.
        crate::phase_c::poll_pending_emperor_dlg(self);
        // Keep `204tel` Ithorian Compound mercenary interrogation in position & spawn attack corpses.
        crate::ithorian_attack::tick_204tel_attack(self);
        // Fire deferred level-up cutscene once combat has fully ended and no dialog is up (R2-23).
        if self.server.pending_level_dlg
            && self.server.dialogue.gui_state == 0
            && !crate::kill_xp::party_in_active_combat(self)
        {
            self.server.pending_level_dlg = false;
            self.run_script(b"k_level_dlg", 0, observer);
        }
        let total_ms = t_frame_start.elapsed().as_secs_f32() * 1000.0;
        crate::ai_update::update_sim_frame_telemetry(|t| t.total_ms = total_ms);
        if let (Some(t0), Some(t1)) = (tf0, tf1) {
            let f = self.server.dialogue.frames;
            let ml_ms = (t1 - t0).as_secs_f64() * 1000.0;
            if ml_ms > 3.0 || matches!(f, 20 | 50 | 100 | 150 | 200 | 300 | 350) {
                let post_ms = t1.elapsed().as_secs_f64() * 1000.0;
                let of_day = self.server.clock.since((0, 0));
                crate::ai_update::walk_prof_dump(f, of_day, ml_ms, post_ms);
            }
        }
    }

    pub fn frame_paused(&mut self, elapsed_us: u64, observer: &mut dyn Observer) {
        self.server.dialogue.frames += 1;
        crate::client_update::real_time_passes(self, elapsed_us);
        let mut f = crate::app_frame::SimFrame::new(self, observer, elapsed_us);
        f.paused = true;
        tsl_app::mainloop::main_loop(&mut f);
    }

    /// One CServerAIMaster::UpdateState (tsl-events' `update_state` over `SimMaster`): the
    /// levels from 4 down to 0, each running the events due and then updating its objects
    /// round-robin (a creature's AIUpdate: its spawn and heartbeat) until it comes back to the
    /// first one it updated - or an event falls due, which ends the level (the event runs at the
    /// next level's start; the rest of this level waits for the next frame). Then the module's
    /// DoUpdate (its heartbeat every 6 s).
    pub fn update_state(&mut self, observer: &mut dyn Observer) {
        let mut master = SimMaster {
            runner: self,
            observer,
            ticks: 0,
            level: usize::MAX,
            round: 0,
            updates: 0,
            first: None,
            steered_level: usize::MAX,
            steered_sig: (0, 0, 0),
            steered_ids: Vec::new(),
        };
        tsl_events::update::update_state(&mut master);
    }

    /// CSWSModule::DoUpdate -> CSWSModule::AIUpdate & CSWSArea::AIUpdate heartbeats:
    /// 6 s after the last one, module OnHeartbeat and area OnHeartbeat run.
    fn module_update(&mut self, observer: &mut dyn Observer) {
        let since = self.server.clock.since(self.server.module.last_heartbeat);
        if since >= 6000 {
            self.server.module.last_heartbeat = self.server.clock.world_time().unwrap_or((0, 0));
            let script = self.server.module.scripts[module_script::HEARTBEAT].clone();
            let id = self.server.module.id;
            self.run_script(&script, id, observer);
        }
        let area_id = self.server.area_id();
        if area_id != 0 {
            let last = self.server.state(area_id).map_or((0, 0), |s| s.last_heartbeat);
            if self.server.clock.since(last) >= 6000 {
                let now = self.server.clock.world_time().unwrap_or((0, 0));
                self.server.state_mut(area_id).last_heartbeat = now;
                let script = self.server.area_header.scripts[area_script::HEARTBEAT].clone();
                if !script.is_empty() {
                    self.run_script(&script, area_id, observer);
                }
            }
        }
    }

    /// The events a module's load queues, in the game's order (`load::queue_load_events`).
    pub fn queue_load_events(&mut self) {
        crate::load::queue_load_events(self);
    }
}

/// The simulation as tsl-events' UpdateState sees it.
///
/// It has no frame budget of its own: its timer stands still while a level goes round its
/// list once, and jumps past any time share when a level has updated as many objects as its
/// list had and the first of them has left the list (the game would go on round the list until
/// its share of the frame's 10 ms ran out; the simulation stops there). The quick walks are
/// the steered creatures' (`walk::quick_walks`: none unless `Runner::steer` set one), and the
/// clients are told nothing.
pub struct SimMaster<'a> {
    pub runner: &'a mut Runner,
    pub observer: &'a mut dyn Observer,
    ticks: u64,
    level: usize,
    round: usize,
    updates: usize,
    first: Option<u32>,
    steered_level: usize,
    steered_sig: (usize, usize, u64),
    steered_ids: Vec<u32>,
}

impl tsl_events::update::AiMaster for SimMaster<'_> {
    type Object = u32;
    type Data = Data;

    fn world_time(&mut self) -> (u32, u32) {
        self.runner.server.clock.world_time().unwrap_or((0, 0))
    }

    fn timer(&mut self) -> u64 {
        self.ticks
    }

    fn quick_walks(&mut self, level: usize) {
        let t0 = crate::ai_update::walk_prof_enabled().then(std::time::Instant::now);
        let list_len = self.runner.server.ai.lists[level].len();
        if list_len <= 8 {
            crate::walk::quick_walks(self.runner, level, self.observer);
        } else {
            let sig = (list_len, self.runner.server.party.creatures.len(), self.runner.steered_gen);
            if self.steered_level != level || self.steered_sig != sig {
                self.steered_ids.clear();
                for &id in &self.runner.server.ai.lists[level] {
                    if self.runner.object_kind(id).is_some_and(|k| k > tsl_events::update::AREA_TYPE)
                        && self.runner.creature_of(id).is_some()
                        && self.runner.steered(id)
                    {
                        self.steered_ids.push(id);
                    }
                }
                self.steered_level = level;
                self.steered_sig = sig;
            }
            if !self.steered_ids.is_empty() {
                let ids = std::mem::take(&mut self.steered_ids);
                crate::walk::quick_walks_subset(self.runner, level, &ids, self.observer);
                self.steered_ids = ids;
                let after = (
                    self.runner.server.ai.lists[level].len(),
                    self.runner.server.party.creatures.len(),
                    self.runner.steered_gen,
                );
                if after != self.steered_sig {
                    self.steered_level = usize::MAX;
                }
            }
        }
        if let Some(t0) = t0 {
            crate::ai_update::WALK_PROF_DATA.with(|d| d.borrow_mut().qwalk_ns += t0.elapsed().as_nanos() as u64);
        }
    }

    fn event_due(&mut self, now: (u32, u32)) -> bool {
        let s = &self.runner.server;
        s.events.due(&s.clock, now)
    }

    fn pop_event(&mut self) -> Option<tsl_events::update::Record<Data>> {
        let e = self.runner.server.events.pop()?;
        Some(tsl_events::update::Record { day: e.day, time: e.time, caller: e.caller, object: e.object, kind: e.kind, data: e.data })
    }

    fn game_object(&mut self, id: u32) -> Option<tsl_events::update::Found<u32>> {
        self.runner.object_kind(id).map(|kind| tsl_events::update::Found { kind, object: id })
    }

    fn object_event(&mut self, _object: u32, r: tsl_events::update::Record<Data>) {
        self.deliver(r);
    }

    fn area_event(&mut self, _object: u32, r: tsl_events::update::Record<Data>) {
        self.deliver(r);
    }

    fn module_event(&mut self, _object: u32, r: tsl_events::update::Record<Data>) {
        self.deliver(r);
    }

    fn drop_event(&mut self, _r: tsl_events::update::Record<Data>) {}

    fn next_object(&mut self, level: usize) -> Option<u32> {
        if level != self.level {
            self.level = level;
            self.round = self.runner.server.ai.lists[level].len();
            self.updates = 0;
            self.first = None;
        }
        // : an id that isn't an object any more, or the area or the module, is none.
        let id = self.runner.server.ai.next(level)?;
        self.runner.object_kind(id).filter(|&k| k > tsl_events::update::AREA_TYPE).map(|_| id)
    }

    fn clear_running_script(&mut self) {}

    fn ai_update(&mut self, id: u32) {
        self.first.get_or_insert(id);
        match self.runner.object_kind(id) {
            Some(kind::CREATURE) => self.runner.ai_update(id, self.observer),
            // CSWSPlaceable::AIUpdate: its heartbeat and its actions (placeable_update.rs).
            Some(kind::PLACEABLE) => {
                let t0 = crate::ai_update::walk_prof_enabled().then(std::time::Instant::now);
                self.runner.placeable_ai_update(id, self.observer);
                if let Some(t0) = t0 {
                    crate::ai_update::WALK_PROF_DATA.with(|d| d.borrow_mut().noncr_ns += t0.elapsed().as_nanos() as u64);
                }
            }
            // CSWSDoor::AIUpdate and CSWSTrigger::AIUpdate (object_life.rs): their heartbeats, a
            // trap's sight, their actions.
            Some(kind::DOOR) => {
                let t0 = crate::ai_update::walk_prof_enabled().then(std::time::Instant::now);
                self.runner.door_ai_update(id, self.observer);
                if let Some(t0) = t0 {
                    crate::ai_update::WALK_PROF_DATA.with(|d| d.borrow_mut().noncr_ns += t0.elapsed().as_nanos() as u64);
                }
            }
            Some(kind::TRIGGER) => {
                let t0 = crate::ai_update::walk_prof_enabled().then(std::time::Instant::now);
                self.runner.trigger_ai_update(id, self.observer);
                if let Some(t0) = t0 {
                    crate::ai_update::WALK_PROF_DATA.with(|d| d.borrow_mut().noncr_ns += t0.elapsed().as_nanos() as u64);
                }
            }
            // CSWSEncounter::AIUpdate (encounters.rs).
            Some(kind::ENCOUNTER) => {
                let t0 = crate::ai_update::walk_prof_enabled().then(std::time::Instant::now);
                self.runner.encounter_ai_update(id, self.observer);
                if let Some(t0) = t0 {
                    crate::ai_update::WALK_PROF_DATA.with(|d| d.borrow_mut().noncr_ns += t0.elapsed().as_nanos() as u64);
                }
            }
            // CSWSAreaOfEffectObject::AIUpdate (aoe.rs).
            Some(kind::AREA_OF_EFFECT) => {
                let t0 = crate::ai_update::walk_prof_enabled().then(std::time::Instant::now);
                self.runner.aoe_ai_update(id, self.observer);
                if let Some(t0) = t0 {
                    crate::ai_update::WALK_PROF_DATA.with(|d| d.borrow_mut().noncr_ns += t0.elapsed().as_nanos() as u64);
                }
            }
            _ => {}
        }
        self.updates += 1;
        let level = self.level;
        if self.updates >= self.round && self.first.is_some_and(|f| !self.runner.server.ai.lists[level].contains(&f)) {
            self.ticks += 1 << 40;
        }
    }

    fn report_overflow(&mut self, _object: u32, _ticks: u32) {}

    /// The clients told what changed. tsl-sim has no client; what it keeps is which objects the
    /// client has by now (the conversations' readiness checks, dialogue.rs).
    fn update_clients(&mut self) {
        self.runner.server.dialogue.client_known_below = self.runner.server.ids.next_object[0];
    }

    fn module_update(&mut self) {
        self.runner.module_update(self.observer);
    }
}

impl SimMaster<'_> {
    fn deliver(&mut self, r: tsl_events::update::Record<Data>) {
        let t0 = crate::ai_update::walk_prof_enabled().then(std::time::Instant::now);
        let event = Event { day: r.day, time: r.time, caller: r.caller, object: r.object, kind: r.kind, data: r.data };
        self.runner.deliver(event, self.observer);
        if let Some(t0) = t0 {
            crate::ai_update::WALK_PROF_DATA.with(|d| d.borrow_mut().events_ns += t0.elapsed().as_nanos() as u64);
        }
    }
}

/// A situation for an event: the running script's name, the action DelayCommand or
/// AssignCommand popped.
pub fn situation(script: &str, action: StoredAction) -> Situation {
    Situation { script: script.to_string(), action, code: None }
}

/// The VM's stack values kept by a stored action, as the game copies them.
pub fn stored(vm: &Vm<'_>) -> Option<StoredAction> {
    vm.stored_action()
}

pub use vm::Host as VmHost;
