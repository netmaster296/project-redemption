//! legacy-hook implements the traits over the game's memory and hooks the engine (shadow, then
//! replace); tsl-sim implements them over tsl-world's objects.

pub mod ai_update;
pub mod animation;
pub mod detect;
pub mod jump;
pub mod clear;
pub mod field;
pub mod heartbeat;
pub mod run;
pub mod dialog_object;
pub mod drop_item;
pub mod heal;
pub mod interact;
pub mod item_actions;
pub mod item_cast;
pub mod lock;
pub mod mines;
pub mod object_adders;
pub mod passive;
pub mod move_checks;
pub mod use_object;
pub mod object_ai;
pub mod door_actions;
pub mod adders;
pub mod equip_actions;
pub mod creature_ai;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod objects_tests;
