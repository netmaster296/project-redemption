//! Lip sync for a line's voice-over: the.lip
//! file named like the voice-over, from the module's lip archives (CSWSModule's constructor
//! adds `lips\<module>_loc.mod` and `lips\localization.mod`: AddModuleResources) or override/
//! turned by tsl-formats' `Lip::curve` into the head's viseme curve.

use std::path::Path;

use tsl_formats::ResType;
use tsl_formats::lip::{Curve, Lip};
use tsl_resman::{Kind, ResMan};

/// The lip files of a module.
pub struct Lips {
    resman: ResMan,
}

impl Lips {
    pub fn new(game: &Path, module: &str) -> Lips {
        let mut resman = ResMan::new(game);
        let lips = game.join("lips");
        for name in [format!("{module}_loc"), "localization".to_string()] {
            if lips.join(format!("{name}.mod")).is_file() {
                let _ = resman.add(&format!("LIPS:{name}"), Kind::Encapsulated, 2);
            }
        }
        let _ = resman.add("OVERRIDE:", Kind::Directory, 0);
        let _ = tsl_resman::add_overlay_overrides(&mut resman);
        Lips { resman }
    }

    /// The parsed file; None when there is none or the game would not use it (LoadLip declines
    /// anything without "LIP V1.0").
    pub fn load(&self, resref: &str) -> Option<Lip> {
        let data = self.resman.read(resref, ResType::from_extension("lip")?).ok().flatten()?;
        Lip::parse(&data).ok()
    }

    /// The curve LipSync would hand the head, with the ini's Lip Delay.
    pub fn curve(&self, resref: &str, delay: f32) -> Option<Curve> {
        self.load(resref)?.curve(delay)
    }
}

/// What the terminal says of a voice-over's lip file.
pub fn lip_summary(game: &Path, module: &str, resref: &str) -> String {
    match Lips::new(game, module).load(resref) {
        Some(l) => format!("; lip: {} keys over {:.2} s", l.keys.len(), l.length),
        None => "; no lip file".to_string(),
    }
}
