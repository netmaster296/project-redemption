//! NWScript, KOTOR II's scripting language, rewritten: quests, dialogue conditions, AI and
//! combat triggers are all compiled NWScript (.ncs) run on a small stack machine.
//!
//! - `nss`: the engine function table, parsed from the game's nwscript.nss.
//! - `verify`: static checks over compiled scripts (decoding, jumps, engine calls, stack use).
//! - `vm`: the interpreter, matching the game's including its quirks.
//! - `builtins`: engine functions rewritten in Rust (so far the pure ones).
//! - `commands`: the rules of engine functions that read or change the server's state, over
//! traits (the global and local variables, rand, the module's tag table, the nearest-object
//! search): legacy-hook answers the traits from the game's memory, tsl-sim from its world.
//! - `selftest`: a generated script exercising them, for checking against the game.
//! - `registry`: InitializeCommands' table, pinned to the game's code
//! match/builtins.json and nwscript.nss.
//! - `scriptlog`: the script sessions legacy-hook records, read back.
//!
//! Engine functions themselves (GetIsPC, GiveXPToCreature,...) are the host's: the VM calls
//! out through `vm::Host` with the routine number, as the game calls its command implementer.

pub mod builtins;
pub mod commands;
pub mod ncs;
pub mod nss;
pub mod routine_names;
pub mod scriptlog;
pub mod verify;
pub mod vm;

use std::fmt;

/// A value type in NWScript.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Type {
    Void,
    Int,
    Float,
    String,
    Object,
    /// Three floats.
    Vector,
    /// A stored action (`DelayCommand`'s second argument): not on the stack.
    Action,
    /// An engine structure: 0 effect, 1 event, 2 location, 3 talent in KOTOR II.
    Engine(u8),
}

impl Type {
    /// Stack slots a value of this type takes.
    pub fn slots(self) -> usize {
        match self {
            Type::Void | Type::Action => 0,
            Type::Vector => 3,
            _ => 1,
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Void => f.write_str("void"),
            Type::Int => f.write_str("int"),
            Type::Float => f.write_str("float"),
            Type::String => f.write_str("string"),
            Type::Object => f.write_str("object"),
            Type::Vector => f.write_str("vector"),
            Type::Action => f.write_str("action"),
            Type::Engine(n) => write!(f, "engine{n}"),
        }
    }
}
