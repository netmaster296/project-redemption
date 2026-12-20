use std::collections::{BTreeMap, VecDeque};

use tsl_formats::ResType;
use tsl_formats::archive::Archive;
use tsl_formats::erf::Erf;
use tsl_objects::action_gff::{Effects, Pattern, Situations, load_action_list, load_effect_list, load_expression_list, save_action_list, save_effect_list, save_expression_list};
use tsl_objects::actions::{ActionNode, Groups, Value};
use tsl_world::gff::{File, Reader, Reads};
use tsl_world::save::gff::{F, Out, Raw};

const SAVES: &str = match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" };

/// Every GFF resource of every save: (where, bytes).
fn gffs() -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let Ok(folders) = std::fs::read_dir(SAVES) else { return out };
    let sav = ResType::from_extension("sav").expect("sav");
    let is_gff = |b: &[u8]| b.len() > 0x38 && &b[4..8] == b"V3.2";
    let mut folders: Vec<_> = folders.flatten().collect();
    folders.sort_by_key(|f| f.file_name());
    for folder in folders {
        let path = folder.path().join("SAVEGAME.sav");
        let Ok(archive) = Archive::open(&path) else { continue };
        let name = folder.file_name().to_string_lossy().into_owned();
        for entry in &archive.entries {
            let Ok(bytes) = archive.read(entry) else { continue };
            if entry.restype == sav {
                let Ok(module) = Erf::parse(bytes) else { continue };
                for e in &module.entries {
                    if let Ok(data) = module.read(e)
                        && is_gff(data)
                    {
                        out.push((format!("{name} {} {}", entry.file_name(), e.file_name()), data.to_vec()));
                    }
                }
            } else if is_gff(&bytes) {
                out.push((format!("{name} {}", entry.file_name()), bytes));
            }
        }
    }
    out
}

/// The VM's situations as the file stores them.
struct Carried<'a>(&'a Raw<'a>);

impl Situations<Out> for Carried<'_> {
    fn load(&mut self, _: &dyn Reader, s: u32) -> Out {
        self.0.read(s).expect("a situation struct")
    }
    fn save(&mut self, situation: &Out, out: &mut Out) {
        out.fields = situation.fields.clone();
    }
}

/// Effects as stored, kept where ApplyEffect puts them (after every effect of its type or lower).
struct StoredEffects<'a> {
    raw: &'a Raw<'a>,
    list: Vec<(u16, Out)>,
}

impl Effects<(u16, Out, u32, u16)> for StoredEffects<'_> {
    fn load_effect(&mut self, r: &dyn Reader, s: u32) -> (u16, Out, u32, u16) {
        let stored = self.raw.read(s).expect("an effect struct");
        (r.word(s, "Type", 0).1, stored, r.byte(s, "SkipOnLoad", 0).1 as u32, r.word(s, "SubType", 0).1)
    }
    fn load_flags(&self, e: &(u16, Out, u32, u16)) -> (u32, u16) {
        (e.2, e.3)
    }
    fn apply(&mut self, e: (u16, Out, u32, u16)) {
        let kinds: Vec<u16> = self.list.iter().map(|(k, _)| *k).collect();
        let at = tsl_rules::effect_list::insert_position(&kinds, e.0);
        self.list.insert(at, (e.0, e.1));
    }
    fn destroy(&mut self, _: (u16, Out, u32, u16)) {}
    fn count(&self) -> i32 {
        self.list.len() as i32
    }
    fn save_effect(&mut self, i: usize, out: &mut Out) {
        out.fields = self.list[i].1.fields.clone();
    }
}

fn struct_count(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes[0x0c..0x10].try_into().unwrap())
}

#[derive(Default, Debug)]
struct Tally {
    files: usize,
    states: usize,
    nodes: usize,
    params: BTreeMap<u32, usize>,
    effect_lists: usize,
    effects: usize,
    effects_dropped: usize,
    expression_lists: usize,
    expressions: usize,
    differences: Vec<String>,
}

#[test]
fn every_saved_object_state_round_trips_through_flow() {
    let files = gffs();
    if files.is_empty() {
        return;
    }
    let mut t = Tally::default();
    for (place, bytes) in &files {
        let (Some(raw), Some(f)) = (Raw::new(bytes), File::new(bytes)) else { continue };
        t.files += 1;
        for s in 0..struct_count(bytes) {
            let Some(stored) = raw.read(s) else { continue };
            if stored.get("Commandable").is_none() {
                continue;
            }
            let id = stored.value("ObjectId").map_or(String::from("-"), |v| format!("{v:#x}"));
            if let Some(F::List(want)) = stored.get("ActionList") {
                t.states += 1;
                let mut vm = Carried(&raw);
                let (mut groups, mut queue) = (Groups::default(), VecDeque::<ActionNode<Out>>::new());
                load_action_list(&f, s, &mut vm, &mut groups, &mut queue).expect("a saved ActionList loads");
                t.nodes += queue.len();
                for n in &queue {
                    for (k, _) in n.params() {
                        *t.params.entry(k).or_default() += 1;
                    }
                    if n.params().any(|(k, v)| k == 5 && !matches!(v, Value::Situation(_))) {
                        t.differences.push(format!("{place} {id}: a situation parameter without its struct"));
                    }
                }
                let mut out = Out::new(stored.id);
                save_action_list(&queue, &mut vm, &mut out).expect("a loaded queue saves");
                match out.get("ActionList") {
                    Some(F::List(got)) if got == want => {}
                    got => t.differences.push(format!("{place} struct {s} object {id}: ActionList written {got:?}, the game's {want:?}")),
                }
            }
            if let Some(F::List(want)) = stored.get("EffectList") {
                t.effect_lists += 1;
                t.effects += want.len();
                let mut fx = StoredEffects { raw: &raw, list: Vec::new() };
                load_effect_list(&f, s, &mut fx).expect("a saved EffectList loads");
                let kept: Vec<Out> = want
                    .iter()
                    .filter(|e| e.value("SkipOnLoad").map_or(0, |v| v & 0xff) != 1 && e.value("SubType").map_or(0, |v| v & 7) != 3)
                    .cloned()
                    .collect();
                t.effects_dropped += want.len() - kept.len();
                let mut out = Out::new(stored.id);
                save_effect_list(&mut fx, &mut out);
                let got: Vec<Out> = match out.get("EffectList") {
                    Some(F::List(l)) => l.clone(),
                    None => Vec::new(),
                    other => panic!("{other:?}"),
                };
                if got != kept {
                    t.differences.push(format!("{place} struct {s} object {id}: EffectList of {} written, the game's {} less the dropped {}", got.len(), want.len(), want.len() - kept.len()));
                }
            }
            if let Some(F::List(want)) = stored.get("ExpressionList") {
                t.expression_lists += 1;
                t.expressions += want.len();
                let mut patterns: Vec<Pattern> = Vec::new();
                load_expression_list(&f, s, |text, id| match patterns.iter_mut().find(|p| p.id == id) {
                    Some(p) => p.text = text.to_vec(),
                    None => patterns.push(Pattern { id, text: text.to_vec() }),
                })
                .expect("a saved ExpressionList loads");
                let mut out = Out::new(stored.id);
                save_expression_list(&patterns, &mut out);
                match out.get("ExpressionList") {
                    Some(F::List(got)) if got == want => {}
                    got => t.differences.push(format!("{place} struct {s} object {id}: ExpressionList written {got:?}, the game's {want:?}")),
                }
            }
        }
    }
    eprintln!(
        "{} GFFs: {} object states, {} queued actions (parameters by type {:?}); {} effect lists with {} effects ({} dropped); {} expression lists with {} patterns; {} different",
        t.files,
        t.states,
        t.nodes,
        t.params,
        t.effect_lists,
        t.effects,
        t.effects_dropped,
        t.expression_lists,
        t.expressions,
        t.differences.len()
    );
    for d in t.differences.iter().take(12) {
        eprintln!("  {d}");
    }
    assert!(t.differences.is_empty(), "{} object states differ from the game's", t.differences.len());
}
