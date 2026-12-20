//! The one-liners and barks: what is said without a conversation
//! window, over the steps' `Host` and a `BarkWorld` for what only they read.
//!
//! - `clear_hostile`: CSWSDialog::ClearAllPlayerHostileActions: every
//! creature of the module's area outside the party whose reputation towards the player's
//! creature is 10 or less has its actions cleared (and its client creature's).

use tsl_world::loc::Loc;

use crate::flow::{At, Call, Class, Field, Host, LinkAt, NodeAt, Nodes, condition};
use crate::model::{INVALID_OBJECT, LocText, Res, Which, res_empty, res_from_text};

/// What AIActionBarkString answers.
pub const ACTION_DONE: u32 = 2;

/// What the barks read of the world besides the steps' `Host`.
pub trait BarkWorld {
    /// The CExoLocString LoadDialogBase leaves for a node's Text (`text::loc` over the host's
    /// talk table): what CExoLocString::operator= copies.
    fn loc(&mut self, text: Option<&LocText>) -> Loc;
    /// CTlkTable::Fetch(strref, out, alternate) into a fresh { CExoString, CResRef }: the text
    /// and the sound it leaves (the sound's zeros when the entry has none or there is none).
    fn fetch(&mut self, strref: u32, alternate: u8) -> (Vec<u8>, Res);
    /// rand on the game's thread (MSVC's, 0..=0x7fff).
    fn rand(&mut self) -> i32;
    /// : barks also go to the message log.
    fn log_barks(&mut self) -> bool {
        false
    }
    fn client_creature_name(&mut self, client: u32) -> Option<Vec<u8>> {
        let _ = client;
        None
    }
    /// CGuiInGame : the GUI shows a conversation (BarkString barks nothing then).
    fn gui_in_conversation(&mut self) -> bool {
        false
    }
    /// The module's current area's objects.
    fn module_area_objects(&mut self) -> Vec<u32> {
        Vec::new()
    }
    /// A creature's : in the player's party.
    fn party_member(&mut self, id: u32) -> u32 {
        let _ = id;
        0
    }
    /// CSWSObject::GetReputation(of, 0) on `id`.
    fn reputation(&mut self, id: u32, of: u32) -> i32 {
        let _ = (id, of);
        50
    }
    /// CSWSCreature::GetClientCreature is non-null.
    fn has_client_creature(&mut self, id: u32) -> bool {
        let _ = id;
        false
    }
}

/// CResRef::operator+= of a CExoString: the resref's text with the suffix
/// lowercased, cut to 16.
pub fn res_append(r: &Res, suffix: &[u8]) -> Res {
    let mut text: Vec<u8> = r[..r.iter().position(|&b| b == 0).unwrap_or(16)].to_vec();
    text.extend_from_slice(suffix);
    let mut out = [0u8; 16];
    for (o, b) in out.iter_mut().zip(text.iter()) {
        *o = b.to_ascii_lowercase();
    }
    out
}

/// : the entry SpeakOneLinerConversation says, or None. Starting links in order:
/// an entry with a Speaker of its own (CExoString!= "": not empty) is skipped before its
/// conditions run; a link whose conditions pass and whose entry has no replies
/// is the one. The entry index isn't checked against the entries (the game reads past them).
pub fn one_liner_entry(h: &mut dyn Host, d: &dyn Nodes) -> Option<u32> {
    for i in 0..d.start_count() {
        let at = LinkAt::Start(i);
        let entry = d.link_index(at);
        if !d.speaker(entry).is_empty() {
            continue;
        }
        if condition(h, d, at) && d.link_count(NodeAt::Entry(entry)) == 0 {
            return Some(entry);
        }
    }
    None
}

/// The DLG loads: the one named (CResRef = CExoString), else (a "" or null name)
/// the object's own conversation. Empty: it answers 0 at once.
pub fn one_liner_resref(h: &mut dyn Host, resref: &[u8]) -> Res {
    let named = &resref[..resref.iter().position(|&b| b == 0).unwrap_or(resref.len())];
    if named.is_empty() { h.own_conversation() } else { res_from_text(named) }
}

/// on the step's object (SpeakOneLinerConversation(resref, target)): `load` is
/// the CResGFF and LoadDialog(gff, 0) on a fresh dialogue (None: no such DLG, or the load
/// failed). Answers 1 when a line went out, else 0.
pub fn speak_one_liner(h: &mut dyn Host, w: &mut dyn BarkWorld, resref: &[u8], target: u32, load: &mut dyn FnMut(&Res) -> Option<Box<dyn Nodes>>) -> u32 {
    let name = one_liner_resref(h, resref);
    if res_empty(&name) {
        return 0;
    }
    let Some(d) = load(&name) else { return 0 };
    speak_loaded(h, w, &*d, target)
}

pub fn speak_loaded(h: &mut dyn Host, w: &mut dyn BarkWorld, d: &dyn Nodes, target: u32) -> u32 {
    let Some(entry) = one_liner_entry(h, d) else { return 0 };
    let n = NodeAt::Entry(entry);
    let text = w.loc(d.text(n).as_ref());
    let sound = d.sound(n);
    let script = d.node_script(n, Which::Active);
    let language = match h.gender(target) {
        Some(g) => g,
        None => h.default_language(),
    };
    let speaker = h.object_id();
    h.call(Call::OneLinerChat { speaker, text, target, language, sound }, At::None);
    // CSWSDialog::RunScript(obj, &script): no first, so the VM keeps the last
    // condition's parameters (left open: None).
    h.call(Call::RunScript { obj: speaker, script, params: None }, At::Node(n, Which::Active));
    1
}

/// on the step's dialogue (the step's object its owner): the bark of `entry`.
pub fn bark(h: &mut dyn Host, w: &mut dyn BarkWorld, d: &dyn Nodes, entry: u32) {
    let pc = h.player_creature();
    let n = NodeAt::Entry(entry);
    // CExoLocString::GetString(GetPlayerLanguage) as GetExoStringFromLocString asks it.
    let gender = h.get(Field::Language) as u8;
    let text = h.node_text(n, gender);
    let mut sound = d.sound(n);
    h.call(Call::BarkFade, At::None);
    if res_empty(&sound) {
        // !CResRef::IsValid: the talk table's sound for the text's strref, fetched with
        // as the alternate.
        let alternate = h.default_language();
        sound = w.fetch(d.text_strref(n), alternate).1;
    } else if h.sound_exists(entry) & 2 != 0 {
        // An alien voice-over: one of its three variants, Format("%d", rand % 3 + 1).
        let r = w.rand();
        sound = res_append(&sound, (r % 3 + 1).to_string().as_bytes());
    }
    // CExoString::CompareNoCase(text, "") answers 1 only for a non-null empty text, which never
    // happens: GetString assigns through CExoString::operator=, which leaves an empty string
    // null, and CompareNoCase(null, "") is 0. So the bark always goes on here.
    if h.object_class(pc) == Class::Missing {
        return;
    }
    // Entry 0's Speaker, not the barked entry's (the dialogue's +8 read as a CExoString).
    let first = d.speaker(0);
    let speaker = if first.is_empty() { h.get(Field::Owner) } else { h.nearest_by_name(pc, &first, 0.0) };
    let client = h.client_id(speaker);
    h.call(Call::ClientBark { client, text: text.clone(), sound }, At::None);
    if w.log_barks()
        && pc != INVALID_OBJECT
        && let Some(name) = w.client_creature_name(client)
    {
        let line = [name, b": ".to_vec(), text].concat();
        h.call(Call::BarkLog { line }, At::None);
    }
    let owner = h.get(Field::Owner);
    if h.object_class(owner) == Class::Missing || h.as_object(owner).is_none() {
        return;
    }
    h.set(Field::Ended, 1);
    h.call(Call::EndScript { obj: owner, flag: 1 }, At::None);
}

/// CSWSObject::AIActionBarkString on the step's object: the strref (the action's first
/// parameter) fetched with as the alternate and barked over the object's client
/// object. Answers `ACTION_DONE`.
pub fn action_bark_string(h: &mut dyn Host, w: &mut dyn BarkWorld, strref: u32) -> u32 {
    let alternate = h.default_language();
    let (text, sound) = w.fetch(strref, alternate);
    let obj = h.object_id();
    let client = h.client_id(obj);
    h.call(Call::ClientBark { client, text, sound }, At::None);
    ACTION_DONE
}

/// BarkString(object, strref, x, y)'s handler once it popped its arguments (x and
/// y -1 when it was given two): the position into the GUI manager, then, while the GUI shows no
/// conversation, the strref's text and sound in the GUI's own bubble
/// for OBJECT_INVALID, else over the object's client object (its id not checked). Answers 0.
pub fn bark_string(h: &mut dyn Host, w: &mut dyn BarkWorld, object: u32, strref: u32, x: i32, y: i32) -> i32 {
    h.call(Call::BarkPosition { x, y }, At::None);
    if w.gui_in_conversation() {
        return 0;
    }
    let alternate = h.default_language();
    let (text, sound) = w.fetch(strref, alternate);
    if object == INVALID_OBJECT {
        h.call(Call::BarkBubble { text, sound }, At::None);
    } else {
        let client = h.client_id(object);
        h.call(Call::ClientBark { client, text, sound }, At::None);
    }
    0
}

/// CSWSDialog::ClearAllPlayerHostileActions: the player's creature (GetPlayerCreatureId, then
/// its CSWSPlayer's; the game reads that without a check, so a missing player would end
/// it there), then each object of the module's area that is a creature, not in the party
/// with GetReputation(the player's creature) <= 10: ClearAllActions(1), and its
/// client creature's.
pub fn clear_hostile(h: &mut dyn Host, w: &mut dyn BarkWorld) {
    let pc = h.player_creature();
    let Some((_, creature)) = h.player_of(pc) else { return };
    for id in w.module_area_objects() {
        if h.object_class(id) != Class::Creature || w.party_member(id) != 0 {
            continue;
        }
        if w.reputation(id, creature) > 10 {
            continue;
        }
        h.call(Call::ClearActions { obj: id }, At::None);
        if w.has_client_creature(id) {
            h.call(Call::ClientClearActions { obj: id }, At::None);
        }
    }
}

#[cfg(test)]
mod tests;
