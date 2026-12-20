//! `tsl save write SAVE OUT`: a saved game loaded into tsl-world and written again as the game
//! writes one (tsl_world::save::env), into a new folder.

use std::error::Error;
use std::path::Path;

use tsl_world::save::env::{GameEnv, WriteOptions};

pub const USAGE: &str = "\
  write SAVE OUT [OPTIONS]  load SAVE into tsl-world and write it again, as the game saves, into
                           the new folder OUT:
      --all-modules          write every module state through tsl-world (the game copies those
                             it isn't in)
      --keep-times           keep the save's timestamp and archive dates (for comparing)
      --name TEXT            the save's name on the load screen
      --number N             the save's number";

pub fn write(game: Option<&Path>, args: &[String]) -> Result<(), Box<dyn Error>> {
    let (Some(save), Some(out)) = (args.first(), args.get(1)) else { return Err(USAGE.into()) };
    let (save, out) = (Path::new(save), Path::new(out));
    let mut options = WriteOptions::default();
    let mut it = args[2..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--all-modules" => options.all_modules = true,
            "--keep-times" => options.keep_times = true,
            "--name" => options.name = Some(it.next().ok_or("--name needs a text")?.as_bytes().to_vec()),
            "--number" => options.number = Some(it.next().ok_or("--number needs a number")?.parse()?),
            other => return Err(format!("unknown option {other}").into()),
        }
    }
    let root = game.ok_or("the game folder is needed (for its 2DAs and talk table): --game DIR or TSL_GAME_DIR")?;
    let env = GameEnv::open(root)?;
    let mut saved = env.load(save)?;
    let written = env.write(&mut saved, out, &options)?;
    println!(
        "wrote {} ({} files; module {} written by tsl-world{}, {} party members, {} GAMEINPROGRESS entries)",
        out.display(),
        written.files.len(),
        written.module.as_deref().unwrap_or("(none)"),
        if options.all_modules { " with every other module state" } else { "" },
        written.members,
        written.entries
    );
    Ok(())
}
