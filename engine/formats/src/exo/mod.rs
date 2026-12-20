pub mod locstring;
pub mod printf;
pub mod resref;
pub mod string;
pub mod tlk_table;

pub use locstring::{ExoLocString, ExoLocStringInternal, TalkFetch};
pub use printf::Arg;
pub use resref::ExoResRef;
pub use string::ExoString;
pub use tlk_table::{TlkEntryOut, TlkOpen, TlkTable};
