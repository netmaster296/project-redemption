//! Pops the type, the location, the detect DC base, the disarm DC base and the creator; any that
//! fails ends the call with -2001 (the location freed). Returns 0.

use super::presentation::{Done, POP_FAILED, Stack};
use super::script_routines::Handler;

pub const SPAWN_MINE: u16 = 788;

pub const HANDLERS: &[Handler] = &[Handler { address: 0x00694470, size: 1291, routines: &[788], pop_codes: 1, push_codes: 0, name: "SpawnMine" }];

/// The handler's arguments, popped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpawnMine {
    pub mine_type: i32,
    /// The location (an engine structure of type 2): its handle.
    pub location: u32,
    pub detect_base: i32,
    pub disarm_base: i32,
    pub creator: u32,
}

/// The pops, in the game's order; Err(-2001) for a failed one.
pub fn pop_spawn_mine(stack: &mut dyn Stack) -> Result<SpawnMine, Done> {
    let failed = || Done { code: POP_FAILED, push: None };
    let mine_type = stack.int().ok_or_else(failed)?;
    let location = stack.engine(2).ok_or_else(failed)?;
    let detect_base = stack.int().ok_or_else(failed)?;
    let disarm_base = stack.int().ok_or_else(failed)?;
    let creator = stack.object().ok_or_else(failed)?;
    Ok(SpawnMine { mine_type, location, detect_base, disarm_base, creator })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::presentation::Args;
    use crate::vm::Value;

    #[test]
    fn the_pops() {
        let args = [Value::Int(4), Value::Engine(2, 9), Value::Int(10), Value::Int(20), Value::Object(0x30)];
        assert_eq!(pop_spawn_mine(&mut Args::new(&args)), Ok(SpawnMine { mine_type: 4, location: 9, detect_base: 10, disarm_base: 20, creator: 0x30 }));
        assert_eq!(pop_spawn_mine(&mut Args::new(&args[..4])).unwrap_err().code, -2001);
        let wrong = [Value::Int(4), Value::Engine(0, 9)];
        assert_eq!(pop_spawn_mine(&mut Args::new(&wrong)).unwrap_err().code, -2001);
    }
}
